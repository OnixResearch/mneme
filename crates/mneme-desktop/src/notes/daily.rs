//! Per-vault daily-note paths and the operating system's local clock.

/// Per-vault daily-note location and date pattern.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub folder: String,
    pub date_format: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            folder: "journal".to_owned(),
            date_format: "YYYY-MM-DD".to_owned(),
        }
    }
}

impl Settings {
    /// Whether the folder and date format name safe, unique daily paths.
    pub fn is_valid(&self) -> bool {
        if self.folder.is_empty()
            || self.folder.trim() != self.folder
            || self.folder == "templates"
            || self.folder.starts_with("templates/")
            || self.folder == "archive"
            || self.folder.starts_with("archive/")
            || mneme_store::payload::validate_relative_path(&self.folder).is_err()
        {
            return false;
        }
        let Some(date) = mneme_notes::vault::calendar::Date::new(2000, 2, 29) else {
            return false;
        };
        let sample = mneme_notes::vault::calendar::DateTime {
            date,
            hour: 23,
            minute: 59,
        };
        let Some(text) = mneme_notes::vault::templates::format_date(sample, &self.date_format)
        else {
            return false;
        };
        mneme_notes::vault::templates::parse_date(&self.date_format, &text) == Some(date)
            && mneme_store::payload::validate_relative_path(&format!("{}/{}.md", self.folder, text))
                .is_ok()
    }

    /// The relative Markdown path for one date, when settings are valid.
    pub fn date_path(&self, date: mneme_notes::vault::calendar::Date) -> Option<String> {
        if !self.is_valid() {
            return None;
        }
        let date_time = mneme_notes::vault::calendar::DateTime {
            date,
            hour: 0,
            minute: 0,
        };
        let rendered = mneme_notes::vault::templates::format_date(date_time, &self.date_format)?;
        let path = format!("{}/{}.md", self.folder, rendered);
        mneme_store::payload::validate_relative_path(&path).ok()?;
        Some(path)
    }

    /// The date named by a note path under this daily folder.
    pub fn date_in_path(&self, path: &str) -> Option<mneme_notes::vault::calendar::Date> {
        let remainder = path
            .strip_prefix(&self.folder)?
            .strip_prefix('/')?
            .strip_suffix(".md")?;
        mneme_notes::vault::templates::parse_date(&self.date_format, remainder)
    }
}

/// The nearest existing daily note before or after `anchor`.
pub fn adjacent(
    index: &mneme_notes::vault::NoteIndex,
    settings: &Settings,
    anchor: mneme_notes::vault::calendar::Date,
    direction: Direction,
) -> Option<mneme_core::RecordId> {
    if !settings.is_valid() {
        return None;
    }
    let candidates = index.notes().filter_map(|note| {
        let date = settings.date_in_path(&note.path)?;
        (if direction == Direction::Next {
            date > anchor
        } else {
            date < anchor
        })
        .then_some((date, note.document))
    });
    if direction == Direction::Next {
        candidates
            .min_by_key(|(date, _)| *date)
            .map(|(_, document)| document)
    } else {
        candidates
            .max_by_key(|(date, _)| *date)
            .map(|(_, document)| document)
    }
}

/// Which side of the anchor to search for an existing daily note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Previous,
    Next,
}

/// One local date and clock reading; `is_utc_fallback` marks a missing zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Local {
    pub date_time: mneme_notes::vault::calendar::DateTime,
    pub is_utc_fallback: bool,
}

/// Read the current instant in the configured local zone, or UTC when no
/// readable TZif zone can provide an offset.
pub fn now() -> Option<Local> {
    let timestamp = timestamp()?;
    if let Some(bytes) = zone_bytes()
        && let Some(date_time) =
            mneme_notes::vault::calendar::DateTime::from_tzif(&bytes, timestamp)
    {
        return Some(Local {
            date_time,
            is_utc_fallback: false,
        });
    }
    Some(Local {
        date_time: mneme_notes::vault::calendar::DateTime::utc(timestamp)?,
        is_utc_fallback: true,
    })
}

#[allow(unknown_lints, ambient_env)] // local time-zone selection boundary
fn zone_bytes() -> Option<Vec<u8>> {
    if let Some(name) = std::env::var_os("TZ").filter(|value| !value.is_empty())
        && let Some(bytes) = named_zone(&name)
    {
        return Some(bytes);
    }
    read_zone_file(std::path::Path::new("/etc/localtime"))
}

fn named_zone(name: &std::ffi::OsStr) -> Option<Vec<u8>> {
    let name = name.to_str()?;
    let name = name.strip_prefix(':').unwrap_or(name);
    let path = std::path::Path::new(name);
    if name.is_empty()
        || path.is_absolute()
        || path
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        return None;
    }
    ["/etc/zoneinfo", "/usr/share/zoneinfo"]
        .into_iter()
        .find_map(|root| read_zone_file(&std::path::Path::new(root).join(path)))
}

fn read_zone_file(path: &std::path::Path) -> Option<Vec<u8>> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > 4 * 1024 * 1024 {
        return None;
    }
    std::fs::read(path).ok()
}

#[allow(unknown_lints, ambient_clock)] // system clock boundary
fn timestamp() -> Option<i64> {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(duration) => i64::try_from(duration.as_secs()).ok(),
        Err(error) => {
            let duration = error.duration();
            let seconds = i64::try_from(duration.as_secs()).ok()?.checked_neg()?;
            if duration.subsec_nanos() == 0 {
                Some(seconds)
            } else {
                seconds.checked_sub(1)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_resolve_iso_dates_under_journal() {
        let settings = Settings::default();
        let date = mneme_notes::vault::calendar::Date::new(2026, 11, 15).expect("date");
        assert!(settings.is_valid());
        assert_eq!(
            settings.date_path(date).as_deref(),
            Some("journal/2026-11-15.md")
        );
        assert_eq!(settings.date_in_path("journal/2026-11-15.md"), Some(date));
        assert_eq!(
            settings.date_in_path("journal/2026-11-14.md"),
            Some(date.add_days(-1).expect("day"))
        );
    }

    #[test]
    fn custom_nested_date_patterns_roundtrip_and_unsafe_settings_refuse() {
        let settings = Settings {
            folder: "journal".to_owned(),
            date_format: "YYYY/MM/DD".to_owned(),
        };
        let date = mneme_notes::vault::calendar::Date::new(2026, 11, 15).expect("date");
        assert_eq!(
            settings.date_path(date).as_deref(),
            Some("journal/2026/11/15.md")
        );
        assert_eq!(settings.date_in_path("journal/2026/11/15.md"), Some(date));
        assert!(
            !Settings {
                folder: "../outside".to_owned(),
                date_format: "YYYY-MM-DD".to_owned(),
            }
            .is_valid()
        );
        assert!(
            !Settings {
                folder: "templates".to_owned(),
                date_format: "YYYY-MM-DD".to_owned(),
            }
            .is_valid()
        );
        assert!(
            !Settings {
                folder: "journal".to_owned(),
                date_format: "MM-DD".to_owned(),
            }
            .is_valid()
        );
    }
}
