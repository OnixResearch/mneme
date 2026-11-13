//! Versioned fixture and required-capability manifests.
#![allow(unknown_lints, module_file_count)] // documented boundary allowance
// Octet structural exception: domain-qualified names and macro-only imports are intentional
use serde::{Deserialize, Serialize};
/// Fixture-file format name.
pub const FIXTURE_FORMAT: &str = "mneme.fixture-file";
/// Fixture-manifest format name.
pub const MANIFEST_FORMAT: &str = "mneme.evaluation-fixtures";
/// Required-capability manifest format name.
pub const REQUIRED_FORMAT: &str = "mneme.required-capabilities";
/// Fixture schema version implemented by this build.
pub const FIXTURE_SCHEMA_VERSION: u32 = 1;
/// One fixture file registered in the manifest.
#[derive(Clone, Debug, Deserialize)]
pub struct FixtureEntry {
    pub id: String,
    pub suite: String,
    pub path: String,
    #[serde(default = "String::new")]
    pub description: String,
}
/// The fixture manifest.
#[derive(Clone, Debug, Deserialize)]
pub struct FixtureManifest {
    pub format: String,
    pub version: u32,
    pub fixtures: Vec<FixtureEntry>,
}
impl FixtureManifest {
    /// Validate the manifest envelope and every entry.
    ///
    /// Entries must name canonical relative paths inside the fixture root, and
    /// ids and paths must be unique: a result may never depend on a file
    /// outside the recorded fixture tree, and per-case records must be
    /// unambiguous.
    pub fn validate(&self) -> Result<(), String> {
        if self.format != MANIFEST_FORMAT {
            return Err(format!(
                "unsupported fixture manifest format {:?}",
                self.format
            ));
        }
        if self.version != FIXTURE_SCHEMA_VERSION {
            return Err(format!(
                "unsupported fixture manifest version {}; this build reads {FIXTURE_SCHEMA_VERSION}",
                self.version
            ));
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut paths = std::collections::BTreeSet::new();
        for entry in &self.fixtures {
            if entry.id.trim().is_empty() {
                return Err("fixture entry id must not be empty".to_owned());
            }
            if entry.suite.trim().is_empty() {
                return Err(format!("fixture entry {} has an empty suite id", entry.id));
            }
            if !mneme_kernel::text::is_canonical_relative_path(entry.path.as_bytes()) {
                return Err(format!(
                    "fixture entry {} path {:?} must be a canonical relative path inside the fixture root",
                    entry.id, entry.path
                ));
            }
            if !ids.insert(entry.id.clone()) {
                return Err(format!("duplicate fixture entry id {}", entry.id));
            }
            if !paths.insert(entry.path.clone()) {
                return Err(format!("duplicate fixture path {:?}", entry.path));
            }
        }
        Ok(())
    }
}
/// One capability and the suites that must pass for it.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RequiredCapability {
    pub capability: String,
    pub change: String,
    pub suites: Vec<String>,
    /// The case identifiers each listed suite's fixtures must contain.
    ///
    /// A required suite that loses a case from its fixture is a defect the
    /// runner may not notice, so the required file names the evidence it holds.
    pub cases: std::collections::BTreeMap<String, Vec<String>>,
}
/// The required-capability manifest.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RequiredCapabilities {
    pub format: String,
    pub version: u32,
    pub capabilities: Vec<RequiredCapability>,
}
impl RequiredCapabilities {
    /// Validate the manifest envelope and its capability entries.
    pub fn validate(&self) -> Result<(), String> {
        if self.format != REQUIRED_FORMAT {
            return Err(format!(
                "unsupported required-capability format {:?}",
                self.format
            ));
        }
        if self.version != FIXTURE_SCHEMA_VERSION {
            return Err(format!(
                "unsupported required-capability version {}",
                self.version
            ));
        }
        let mut names = std::collections::BTreeSet::new();
        for capability in &self.capabilities {
            if capability.capability.trim().is_empty() {
                return Err("required capability name must not be empty".to_owned());
            }
            if capability.change.trim().is_empty() {
                return Err(format!(
                    "capability {} must name the change it evidences",
                    capability.capability
                ));
            }
            for suite in &capability.suites {
                if suite.trim().is_empty() {
                    return Err(format!(
                        "capability {} lists an empty suite id",
                        capability.capability
                    ));
                }
            }
            validate_declarations(capability)?;
            if !names.insert(capability.capability.clone()) {
                return Err(format!(
                    "duplicate required capability {}",
                    capability.capability
                ));
            }
        }
        Ok(())
    }
}

/// Require one non-empty, unique case list for every listed suite, and none for
/// a suite the capability does not list.
fn validate_declarations(capability: &RequiredCapability) -> Result<(), String> {
    for suite in capability.cases.keys() {
        if !capability.suites.contains(suite) {
            return Err(format!(
                "capability {} declares cases for suite {suite} that it does not list",
                capability.capability
            ));
        }
    }
    for suite in &capability.suites {
        let Some(ids) = capability.cases.get(suite) else {
            return Err(format!(
                "capability {} lists suite {suite} without declaring its cases",
                capability.capability
            ));
        };
        if ids.is_empty() {
            return Err(format!(
                "capability {} suite {suite} must declare at least one case identifier",
                capability.capability
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        for id in ids {
            if id.trim().is_empty() {
                return Err(format!(
                    "capability {} suite {suite} declares an empty case identifier",
                    capability.capability
                ));
            }
            if !seen.insert(id) {
                return Err(format!(
                    "capability {} suite {suite} declares case identifier {id} twice",
                    capability.capability
                ));
            }
        }
    }
    Ok(())
}
/// One authored case in a fixture file.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Case {
    pub id: String,
    pub expect: String,
    pub value: Option<serde_json::Value>,
    pub value_file: Option<String>,
    pub document: Option<serde_json::Value>,
    pub left: Option<serde_json::Value>,
    pub left_file: Option<String>,
    pub right: Option<serde_json::Value>,
    pub right_file: Option<String>,
    pub records: Option<Vec<serde_json::Value>>,
    pub records_file: Option<String>,
    pub record_files: Option<Vec<String>>,
    pub before: Option<Vec<serde_json::Value>>,
    pub before_file: Option<String>,
    pub before_files: Option<Vec<String>>,
    pub after: Option<Vec<serde_json::Value>>,
    pub after_file: Option<String>,
    pub after_files: Option<Vec<String>>,
    pub record: Option<serde_json::Value>,
    pub record_file: Option<String>,
    pub source_files: Option<Vec<String>>,
    pub publications: Option<Vec<serde_json::Value>>,
    pub mode: Option<String>,
    pub extension: Option<String>,
    pub supported: Option<Vec<String>>,
    pub target_revision: Option<String>,
    #[serde(default = "default_target_version")]
    pub target_version: u32,
    pub lifecycle: Option<LifecycleExpectation>,
    pub error_code: Option<String>,
    pub error_path: Option<String>,
    pub skip: Option<String>,
}

impl Case {
    /// The declared skip reason, when the case is declared skipped.
    pub fn declared_skip(&self) -> Option<&str> {
        self.skip.as_deref()
    }
}

fn default_target_version() -> u32 {
    2
}
/// An expected assertion lifecycle at a record index.
#[derive(Clone, Debug, Deserialize)]
pub struct LifecycleExpectation {
    pub index: usize,
    pub value: String,
}
/// A loaded fixture file.
#[derive(Clone, Debug, Deserialize)]
pub struct FixtureFile {
    pub format: String,
    pub version: u32,
    pub suite: String,
    pub cases: Vec<Case>,
}
impl FixtureFile {
    /// Validate the file envelope, its declared suite and its case ids.
    ///
    /// Case ids must be unique inside a file so per-case records stay
    /// unambiguous.
    pub fn validate(&self, expected_suite: &str) -> Result<(), String> {
        if self.format != FIXTURE_FORMAT {
            return Err(format!("unsupported fixture file format {:?}", self.format));
        }
        if self.version != FIXTURE_SCHEMA_VERSION {
            return Err(format!("unsupported fixture file version {}", self.version));
        }
        if self.suite != expected_suite {
            return Err(format!(
                "fixture file declares suite {:?} but the manifest says {:?}",
                self.suite, expected_suite
            ));
        }
        let mut ids = std::collections::BTreeSet::new();
        for case in &self.cases {
            if case.id.trim().is_empty() {
                return Err("case id must not be empty".to_owned());
            }
            if !ids.insert(case.id.clone()) {
                return Err(format!("duplicate case id {}", case.id));
            }
        }
        Ok(())
    }
}
/// A resolved fixture path.
#[derive(Clone, Debug)]
pub struct ResolvedFixture {
    pub entry: FixtureEntry,
    pub path: std::path::PathBuf,
}
