//! Versioned fixture and required-capability manifests.
#![allow(unknown_lints, module_file_count)] // documented boundary allowance
// Octet structural exception: domain-qualified names and macro-only imports are intentional
use serde::Deserialize;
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
    /// Validate the manifest envelope.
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
        Ok(())
    }
}
/// One capability and the suites that must pass for it.
#[derive(Clone, Debug, Deserialize)]
pub struct RequiredCapability {
    pub capability: String,
    pub change: String,
    pub suites: Vec<String>,
}
/// The required-capability manifest.
#[derive(Clone, Debug, Deserialize)]
pub struct RequiredCapabilities {
    pub format: String,
    pub version: u32,
    pub capabilities: Vec<RequiredCapability>,
}
impl RequiredCapabilities {
    /// Validate the manifest envelope.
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
        Ok(())
    }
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
    /// Validate the file envelope and its declared suite.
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
        Ok(())
    }
}
/// A resolved fixture path.
#[derive(Clone, Debug)]
pub struct ResolvedFixture {
    pub entry: FixtureEntry,
    pub path: std::path::PathBuf,
}
