//! Acceptance cases for daily-note creation, date navigation and paths.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Moment {
    year: i64,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Creation {
    date: String,
    folder: String,
    date_format: String,
    title: String,
    source: String,
    expected_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TemplateCreation {
    date: String,
    folder: String,
    date_format: String,
    template: String,
    moment: Moment,
    expected_source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Adjacent {
    anchor: String,
    folder: String,
    date_format: String,
    dates: Vec<String>,
    expected_previous: String,
    expected_next: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Link {
    date: String,
    source: String,
    expected_target_title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SettingsExpectation {
    folder: String,
    date_format: String,
    date: String,
    expected_path: String,
    unsafe_folder: String,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "open-today-twice-opens-one-daily-note" => creation_case(case),
        "daily-notes-fill-the-daily-template" => template_case(case),
        "previous-and-next-skip-missing-days" => adjacent_case(case),
        "date-only-links-resolve-to-journal-notes" => link_case(case),
        "daily-settings-name-safe-vault-relative-paths" => settings_case(case),
        other => Err(format!("unknown daily note acceptance case {other}")),
    }
}

/// Daily-note behavior over the production calendar, vault and link index.
pub fn notes(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/daily", "daily-notes", run_case)
}

fn parse_date(text: &str) -> Result<mneme_notes::vault::calendar::Date, String> {
    mneme_notes::vault::templates::parse_date("YYYY-MM-DD", text)
        .ok_or_else(|| format!("fixture date {text:?} is invalid"))
}

fn make_settings(folder: String, date_format: String) -> mneme_desktop::notes::daily::Settings {
    mneme_desktop::notes::daily::Settings {
        folder,
        date_format,
    }
}

/// Borrowed inputs for one dated note fixture.
#[derive(Clone, Copy)]
struct JournalNote<'a> {
    title: &'a str,
    path: &'a str,
    text: &'a str,
}

fn journal_path(
    settings: &mneme_desktop::notes::daily::Settings,
    date: mneme_notes::vault::calendar::Date,
    refusal: &str,
) -> Result<String, String> {
    settings.date_path(date).ok_or_else(|| refusal.to_owned())
}

fn open_journal(
    vault: &mneme_desktop::notes::Vault,
    note: JournalNote<'_>,
) -> Result<(mneme_core::RecordId, bool), String> {
    vault
        .open_or_create_daily(mneme_desktop::notes::creation::SourceAtPath {
            title: note.title,
            path: note.path,
            text: note.text,
        })
        .map_err(|error| error.to_string())
}

fn open_journal_twice(
    vault: &mneme_desktop::notes::Vault,
    note: JournalNote<'_>,
) -> Result<(), String> {
    let (first, is_created) = open_journal(vault, note)?;
    let (second, was_created) = open_journal(
        vault,
        JournalNote {
            title: note.title,
            path: note.path,
            text: "must not replace the first source",
        },
    )?;
    let index = vault.index().map_err(|error| error.to_string())?;
    if !is_created || was_created {
        return Err("opening one daily path twice did not preserve its first note".to_owned());
    }
    if first != second || index.total() != 1 || index.source(first) != Some(note.text) {
        return Err("opening one daily path twice did not preserve its first note".to_owned());
    }
    Ok(())
}

fn creation_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: Creation = super::ui::decode(case)?;
    let settings = make_settings(expectation.folder, expectation.date_format);
    let date = parse_date(&expectation.date)?;
    let path = journal_path(&settings, date, "daily settings refused the fixture path")?;
    if path != expectation.expected_path {
        return Err(format!("daily path was {path}"));
    }
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    open_journal_twice(
        &vault,
        JournalNote {
            title: &expectation.title,
            path: &path,
            text: &expectation.source,
        },
    )?;
    Ok(())
}

fn template_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: TemplateCreation = super::ui::decode(case)?;
    let date = parse_date(&expectation.date)?;
    let date_time = template_clock(&expectation, date)?;
    let settings = make_settings(expectation.folder, expectation.date_format);
    let path = journal_path(&settings, date, "daily settings refused the fixture path")?;
    let filled = filled_date_template(&expectation.template, date, date_time)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    require_dated_template_created(&vault, date, &path, &filled, expectation.expected_source)?;
    Ok(())
}

fn template_clock(
    expectation: &TemplateCreation,
    date: mneme_notes::vault::calendar::Date,
) -> Result<mneme_notes::vault::calendar::DateTime, String> {
    let date_time = mneme_notes::vault::calendar::DateTime {
        date,
        hour: expectation.moment.hour,
        minute: expectation.moment.minute,
    };
    if expectation.moment.year != date.year
        || expectation.moment.month != date.month
        || expectation.moment.day != date.day
        || date_time.hour > 23
        || date_time.minute > 59
    {
        return Err("template fixture time does not match its date".to_owned());
    }
    Ok(date_time)
}

fn filled_date_template(
    template: &str,
    date: mneme_notes::vault::calendar::Date,
    date_time: mneme_notes::vault::calendar::DateTime,
) -> Result<mneme_notes::vault::templates::Filled, String> {
    let filled = mneme_notes::vault::templates::fill(template, &date.iso(), date_time);
    if !filled.unknown.is_empty() {
        return Err(format!(
            "daily template has unknown variables {:?}",
            filled.unknown
        ));
    }
    Ok(filled)
}

fn require_dated_template_created(
    vault: &mneme_desktop::notes::Vault,
    date: mneme_notes::vault::calendar::Date,
    path: &str,
    filled: &mneme_notes::vault::templates::Filled,
    expected_source: String,
) -> Result<(), String> {
    let (document, is_created) = open_journal(
        vault,
        JournalNote {
            title: &date.iso(),
            path,
            text: &filled.text,
        },
    )?;
    let index = vault.index().map_err(|error| error.to_string())?;
    if !is_created || index.source(document) != Some(expected_source.as_str()) {
        return Err(format!(
            "daily template created {:?}",
            index.source(document)
        ));
    }
    Ok(())
}

fn adjacent_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: Adjacent = super::ui::decode(case)?;
    let settings = make_settings(expectation.folder, expectation.date_format);
    let anchor = parse_date(&expectation.anchor)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    seed_journal_notes(&vault, &settings, &expectation.dates)?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let previous = previous_journal_title(&index, &settings, anchor);
    let next = next_journal_title(&index, &settings, anchor);
    if previous != Some(expectation.expected_previous.as_str())
        || next != Some(expectation.expected_next.as_str())
    {
        return Err(format!(
            "adjacent daily notes were {previous:?} and {next:?}"
        ));
    }
    Ok(())
}

fn create_markdown_note(
    vault: &mneme_desktop::notes::Vault,
    path: &str,
    note: mneme_desktop::notes::creation::AuthoredNote<'_>,
) -> Result<mneme_core::RecordId, String> {
    vault
        .create_note_at_path(path, note)
        .map_err(|error| error.to_string())
}

fn seed_journal_notes(
    vault: &mneme_desktop::notes::Vault,
    settings: &mneme_desktop::notes::daily::Settings,
    dates: &[String],
) -> Result<(), String> {
    for date_text in dates {
        let date = parse_date(date_text)?;
        let path = journal_path(settings, date, "daily settings refused a listed date")?;
        create_markdown_note(
            vault,
            &path,
            mneme_desktop::notes::creation::AuthoredNote {
                title: &date.iso(),
                format: mneme_notes::Format::Markdown,
                source: &date.iso(),
            },
        )?;
    }
    Ok(())
}

fn adjacent_title<'a>(
    index: &'a mneme_notes::vault::NoteIndex,
    settings: &mneme_desktop::notes::daily::Settings,
    anchor: mneme_notes::vault::calendar::Date,
    direction: mneme_desktop::notes::daily::Direction,
) -> Option<&'a str> {
    mneme_desktop::notes::daily::adjacent(index, settings, anchor, direction)
        .and_then(|document| index.note(document))
        .map(|note| note.title.as_str())
}

fn previous_journal_title<'a>(
    index: &'a mneme_notes::vault::NoteIndex,
    settings: &mneme_desktop::notes::daily::Settings,
    anchor: mneme_notes::vault::calendar::Date,
) -> Option<&'a str> {
    adjacent_title(
        index,
        settings,
        anchor,
        mneme_desktop::notes::daily::Direction::Previous,
    )
}

fn next_journal_title<'a>(
    index: &'a mneme_notes::vault::NoteIndex,
    settings: &mneme_desktop::notes::daily::Settings,
    anchor: mneme_notes::vault::calendar::Date,
) -> Option<&'a str> {
    adjacent_title(
        index,
        settings,
        anchor,
        mneme_desktop::notes::daily::Direction::Next,
    )
}

fn link_notes(
    vault: &mneme_desktop::notes::Vault,
    expectation: &Link,
    date: mneme_notes::vault::calendar::Date,
    path: &str,
) -> Result<(mneme_core::RecordId, mneme_core::RecordId), String> {
    let source = create_link_source(vault, expectation)?;
    let daily = create_link_target(vault, date, path)?;
    Ok((source, daily))
}

fn create_link_source(
    vault: &mneme_desktop::notes::Vault,
    expectation: &Link,
) -> Result<mneme_core::RecordId, String> {
    create_markdown_note(
        vault,
        "source.md",
        mneme_desktop::notes::creation::AuthoredNote {
            title: "Source",
            format: mneme_notes::Format::Markdown,
            source: &expectation.source,
        },
    )
}

fn create_link_target(
    vault: &mneme_desktop::notes::Vault,
    date: mneme_notes::vault::calendar::Date,
    path: &str,
) -> Result<mneme_core::RecordId, String> {
    create_markdown_note(
        vault,
        path,
        mneme_desktop::notes::creation::AuthoredNote {
            title: &date.iso(),
            format: mneme_notes::Format::Markdown,
            source: &date.iso(),
        },
    )
}

fn link_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: Link = super::ui::decode(case)?;
    let date = parse_date(&expectation.date)?;
    let path = format!("journal/{}.md", date.iso());
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let (source, daily) = link_notes(&vault, &expectation, date, &path)?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let resolved = outgoing_title(&index, source);
    if resolved != Some(expectation.expected_target_title.as_str()) || index.note(daily).is_none() {
        return Err(format!("date-only link resolved to {resolved:?}"));
    }
    Ok(())
}

fn outgoing_title(
    index: &mneme_notes::vault::NoteIndex,
    source: mneme_core::RecordId,
) -> Option<&str> {
    index
        .links(source)
        .and_then(|report| report.outgoing.first().and_then(|link| link.resolved))
        .and_then(|document| index.note(document))
        .map(|note| note.title.as_str())
}

fn settings_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: SettingsExpectation = super::ui::decode(case)?;
    let settings = make_settings(expectation.folder, expectation.date_format);
    let path = settings
        .date_path(parse_date(&expectation.date)?)
        .ok_or_else(|| "daily settings refused a safe path".to_owned())?;
    if path != expectation.expected_path
        || !settings.is_valid()
        || make_settings(expectation.unsafe_folder, "YYYY-MM-DD".to_owned()).is_valid()
    {
        return Err(format!("daily settings produced or accepted {path}"));
    }
    Ok(())
}
