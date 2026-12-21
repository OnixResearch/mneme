//! Settings kept in the user's configuration directory.
//!
//! The store never writes inside a workspace directory. Each vault has one
//! JSON file under `<configuration directory>/vaults/`, named by a digest of
//! the vault's root path, and the window's own settings, which hold for every
//! vault, are in `<configuration directory>/window.json`. A file holds named
//! sections that features read and replace independently. A section that does
//! not decode as the feature's shape reads as absent, so an older or newer
//! layout never blocks the window.

/// The file's format name, checked on reading.
const FORMAT: &str = "mneme.vault-settings";

/// Per-vault spelling preference and the words the user has allowed.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Spelling {
    pub is_enabled: bool,
    pub words: Vec<String>,
}

/// Per-vault outliner view state: for each note, by its id, the texts of the
/// list items whose collapsed state the reader turned.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Outline {
    pub toggled: std::collections::BTreeMap<String, Vec<String>>,
}

/// Window-wide Vim mode preference.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Vim {
    pub is_enabled: bool,
}

/// One settings file: named JSON sections, written whole on every change.
#[derive(Debug, Clone)]
pub struct Store {
    file: std::path::PathBuf,
    sections: serde_json::Map<String, serde_json::Value>,
}

impl Store {
    /// Mneme's configuration directory: `$XDG_CONFIG_HOME/mneme`, else
    /// `$HOME/.config/mneme`, or `None` when neither variable is set.
    #[allow(unknown_lints, ambient_env)] // the launcher's configuration boundary
    pub fn directory() -> Option<std::path::PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|value| !value.is_empty())
                    .map(|home| std::path::PathBuf::from(home).join(".config"))
            })?;
        Some(base.join("mneme"))
    }

    /// Open the settings of the vault rooted at `root` under `directory`.
    ///
    /// A missing file is an empty store; a file that cannot be read or is not
    /// a settings file is an error naming it, and is left untouched.
    pub fn open(directory: &std::path::Path, root: &std::path::Path) -> Result<Store, String> {
        let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let digest =
            mneme_core::ContentDigest::of_source_bytes(root.as_os_str().as_encoded_bytes());
        Store::read(
            directory
                .join("vaults")
                .join(format!("{}.json", digest.to_hex())),
        )
    }

    /// Open the window's own settings under `directory`, which hold for every
    /// vault; missing and damaged files are handled as [`Store::open`] does.
    pub fn window(directory: &std::path::Path) -> Result<Store, String> {
        Store::read(directory.join("window.json"))
    }

    /// Read the settings file `file`: missing is empty, damaged is an error.
    fn read(file: std::path::PathBuf) -> Result<Store, String> {
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Store {
                    file,
                    sections: serde_json::Map::new(),
                });
            }
            Err(error) => return Err(format!("settings {}: {error}", file.display())),
        };
        let mut value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|error| format!("settings {}: {error}", file.display()))?;
        if value.get("format").and_then(serde_json::Value::as_str) != Some(FORMAT) {
            return Err(format!(
                "settings {}: not a Mneme settings file",
                file.display()
            ));
        }
        let sections = match value.get_mut("sections").map(serde_json::Value::take) {
            Some(serde_json::Value::Object(sections)) => sections,
            Some(_) | None => {
                return Err(format!("settings {}: no settings sections", file.display()));
            }
        };
        Ok(Store { file, sections })
    }

    /// The file the settings are written to.
    pub fn file(&self) -> &std::path::Path {
        &self.file
    }

    /// The section `name` decoded as `T`, or `None` when it is absent or has
    /// another shape.
    pub fn section<T: serde::de::DeserializeOwned>(&self, name: &str) -> Option<T> {
        let value = self.sections.get(name)?;
        serde_json::from_value(value.clone()).ok()
    }

    /// Replace the section `name` with `value` and write the store.
    ///
    /// The file is written beside its final name and renamed over it, so a
    /// failed write leaves the previous settings; the section stays changed in
    /// memory only when the write succeeded.
    pub fn put<T: serde::Serialize>(&mut self, name: &str, value: &T) -> Result<(), String> {
        let value = serde_json::to_value(value).map_err(|error| error.to_string())?;
        let mut sections = self.sections.clone();
        sections.insert(name.to_owned(), value);
        let document = serde_json::json!({ "format": FORMAT, "version": 1, "sections": sections });
        let text = serde_json::to_string_pretty(&document).map_err(|error| error.to_string())?;
        let parent = self
            .file
            .parent()
            .ok_or_else(|| format!("settings {} has no directory", self.file.display()))?;
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("settings {}: {error}", parent.display()))?;
        let staged = self.file.with_extension("json.tmp");
        std::fs::write(&staged, text.as_bytes())
            .and_then(|()| std::fs::rename(&staged, &self.file))
            .map_err(|error| format!("settings {}: {error}", self.file.display()))?;
        self.sections = sections;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
    struct Daily {
        folder: String,
    }

    #[test]
    fn sections_survive_reopening_and_stay_apart_per_vault() {
        let config = tempfile::tempdir().expect("config directory");
        let first = tempfile::tempdir().expect("first vault");
        let second = tempfile::tempdir().expect("second vault");
        let mut store = super::Store::open(config.path(), first.path()).expect("open");
        assert_eq!(store.section::<Daily>("daily"), None);
        let daily = Daily {
            folder: "journal".to_owned(),
        };
        store.put("daily", &daily).expect("write");
        store
            .put("other", &vec![1, 2])
            .expect("write another section");
        let reopened = super::Store::open(config.path(), first.path()).expect("reopen");
        assert_eq!(reopened.section::<Daily>("daily"), Some(daily));
        assert_eq!(reopened.section::<Vec<u8>>("other"), Some(vec![1, 2]));
        assert_eq!(
            reopened.section::<Daily>("other"),
            None,
            "a section of another shape reads as absent"
        );
        let elsewhere = super::Store::open(config.path(), second.path()).expect("second");
        assert_eq!(elsewhere.section::<Daily>("daily"), None);
        assert!(!reopened.file().starts_with(first.path()));
    }

    #[test]
    fn a_damaged_settings_file_is_reported_and_left_alone() {
        let config = tempfile::tempdir().expect("config directory");
        let vault = tempfile::tempdir().expect("vault");
        let store = super::Store::open(config.path(), vault.path()).expect("open");
        std::fs::create_dir_all(store.file().parent().expect("parent")).expect("directory");
        std::fs::write(store.file(), "{\"format\": \"something else\"}").expect("write");
        let error = super::Store::open(config.path(), vault.path()).expect_err("refused");
        assert!(error.contains("not a Mneme settings file"), "{error}");
        let kept = std::fs::read_to_string(store.file()).expect("read");
        assert_eq!(kept, "{\"format\": \"something else\"}");
    }
}
