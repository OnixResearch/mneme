//! Versioned backend-adapter and run-manifest contracts for evaluation runs.
//!
//! These documents describe what was compared; they are not benchmark results.
//! A missing, unavailable, or unlicensed adapter maps to an explicit non-pass
//! status, never to a successful evaluation.

use serde::{Deserialize, Serialize};

/// Backend-adapter document format.
pub const BACKEND_ADAPTER_FORMAT: &str = "mneme.backend-adapter";
/// Run-manifest document format.
pub const RUN_MANIFEST_FORMAT: &str = "mneme.run-manifest";
/// Current schema version for both contracts.
pub const RUN_SCHEMA_VERSION: u32 = 1;

/// Whether an adapter can be used in a run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum BackendAvailability {
    /// The adapter is present and may be invoked.
    Available,
    /// The adapter is absent or not runnable in this environment.
    Unavailable { reason: String },
    /// The adapter exists but its data or code license is unresolved.
    Unlicensed { reason: String },
}

impl BackendAvailability {
    /// The status to report when a required adapter is not available.
    ///
    /// `Available` returns `None`: presence alone is not a passing result.
    pub fn non_pass_status(&self) -> Option<crate::summary::Status> {
        match self {
            BackendAvailability::Available => None,
            BackendAvailability::Unavailable { .. } => Some(crate::summary::Status::Skipped),
            BackendAvailability::Unlicensed { .. } => Some(crate::summary::Status::Unimplemented),
        }
    }
}

/// Explicit limits and versions for one backend adapter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendAdapterDescriptor {
    pub format: String,
    pub version: u32,
    /// Stable adapter name, for example `mneme-lexical`.
    pub adapter: String,
    /// Exact source revision or release identity.
    pub source_revision: String,
    /// License expression or `unresolved`.
    pub license: String,
    pub availability: BackendAvailability,
    /// Capabilities the adapter claims. Claims are not evidence of results.
    pub capabilities: Vec<String>,
    pub max_items: usize,
    pub max_context_bytes: usize,
    pub max_time_ms: u128,
}

impl BackendAdapterDescriptor {
    /// Validate the contract envelope and declared bounds.
    pub fn validate(&self) -> Result<(), String> {
        if self.format != BACKEND_ADAPTER_FORMAT {
            return Err(format!(
                "unsupported backend adapter format {:?}",
                self.format
            ));
        }
        if self.version != RUN_SCHEMA_VERSION {
            return Err(format!(
                "unsupported backend adapter version {}; this build reads {RUN_SCHEMA_VERSION}",
                self.version
            ));
        }
        if self.adapter.trim().is_empty() {
            return Err("backend adapter name must not be empty".to_owned());
        }
        if self.source_revision.trim().is_empty() {
            return Err("backend adapter source revision must not be empty".to_owned());
        }
        if self.license.trim().is_empty() {
            return Err("backend adapter license must not be empty".to_owned());
        }
        if self.max_items == 0 || self.max_context_bytes == 0 || self.max_time_ms == 0 {
            return Err("backend adapter bounds must be positive".to_owned());
        }
        if let BackendAvailability::Unavailable { reason }
        | BackendAvailability::Unlicensed { reason } = &self.availability
            && reason.trim().is_empty()
        {
            return Err("unavailable/unlicensed adapter needs a reason".to_owned());
        }
        Ok(())
    }
}

/// Reader identity and context condition for one controlled comparison.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReaderDescriptor {
    pub identity: String,
    pub source_revision: String,
    pub instructions_digest: String,
    /// Exact configured model-worker identity for model-backed readers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_configuration_digest: Option<String>,
    pub context_budget_bytes: usize,
    pub temperature: String,
}

/// Which ingestion/evaluation path produced one executed run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RunKind {
    /// The established executed-history harness writes fixture-authored claims.
    #[default]
    AuthoredIngestion,
    /// An experiment invokes a bounded reader/extractor adapter on visible inputs.
    ModelExperiment,
}

impl RunKind {
    /// Stable report identity.
    pub const fn name(self) -> &'static str {
        match self {
            RunKind::AuthoredIngestion => "authored-ingestion",
            RunKind::ModelExperiment => "model-experiment",
        }
    }
}

impl ReaderDescriptor {
    /// Validate the reader identity, revision, instructions digest and context
    /// budget.
    pub fn validate(&self) -> Result<(), String> {
        if self.identity.trim().is_empty()
            || self.source_revision.trim().is_empty()
            || self.instructions_digest.trim().is_empty()
        {
            return Err(
                "reader identity, revision, and instructions digest are required".to_owned(),
            );
        }
        if let Some(digest) = &self.model_configuration_digest
            && !is_sha256_digest(digest)
        {
            return Err("reader model configuration digest must be canonical SHA-256".to_owned());
        }
        if self.context_budget_bytes == 0 {
            return Err("reader context budget must be positive".to_owned());
        }
        Ok(())
    }
}

/// A pinned evaluation run description. The fixture digest binds the run to the
/// exact fixture manifest that was loaded; it is a real `sha256:` digest of the
/// manifest bytes, never a placeholder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunManifest {
    pub format: String,
    pub version: u32,
    pub run_id: String,
    /// Separates fixture-authored ingestion from executed model experiments.
    #[serde(default)]
    pub run_kind: RunKind,
    pub fixture_manifest_digest: String,
    pub backend: BackendAdapterDescriptor,
    pub reader: ReaderDescriptor,
    pub split: String,
    pub seed: u64,
    pub max_time_ms: u128,
    pub notes: Option<String>,
}

impl RunManifest {
    pub fn validate(&self) -> Result<(), String> {
        if self.format != RUN_MANIFEST_FORMAT {
            return Err(format!("unsupported run manifest format {:?}", self.format));
        }
        if self.version != RUN_SCHEMA_VERSION {
            return Err(format!(
                "unsupported run manifest version {}; this build reads {RUN_SCHEMA_VERSION}",
                self.version
            ));
        }
        if self.run_id.trim().is_empty() {
            return Err("run id must not be empty".to_owned());
        }
        if !is_sha256_digest(&self.fixture_manifest_digest) {
            return Err(format!(
                "fixture manifest digest {:?} must be sha256: followed by 64 lowercase hex digits",
                self.fixture_manifest_digest
            ));
        }
        if self.split.trim().is_empty() {
            return Err("run split must not be empty".to_owned());
        }
        if self.max_time_ms == 0 {
            return Err("run time bound must be positive".to_owned());
        }
        self.backend.validate()?;
        self.reader.validate()?;
        Ok(())
    }

    /// Encode as versioned JSON for a run record.
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|error| error.to_string())
    }

    /// Decode and validate a run record.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let manifest: RunManifest =
            serde_json::from_str(text).map_err(|error| format!("invalid run manifest: {error}"))?;
        manifest.validate()?;
        Ok(manifest)
    }
}

/// Whether text is `sha256:` followed by 64 lowercase hex digits.
fn is_sha256_digest(text: &str) -> bool {
    text.strip_prefix("sha256:")
        .is_some_and(|hex| hex.len() == 64 && mneme_kernel::text::is_lower_hex(hex.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(availability: BackendAvailability) -> BackendAdapterDescriptor {
        BackendAdapterDescriptor {
            format: BACKEND_ADAPTER_FORMAT.to_owned(),
            version: RUN_SCHEMA_VERSION,
            adapter: "mneme-lexical".to_owned(),
            source_revision: "fixture-rev".to_owned(),
            license: "AGPL-3.0-or-later".to_owned(),
            availability,
            capabilities: vec!["lexical".to_owned()],
            max_items: 8,
            max_context_bytes: 4096,
            max_time_ms: 500,
        }
    }

    fn manifest(availability: BackendAvailability) -> RunManifest {
        RunManifest {
            format: RUN_MANIFEST_FORMAT.to_owned(),
            version: RUN_SCHEMA_VERSION,
            run_id: "run-1".to_owned(),
            run_kind: RunKind::AuthoredIngestion,
            fixture_manifest_digest: format!("sha256:{}", "ab".repeat(32)),
            backend: adapter(availability),
            reader: ReaderDescriptor {
                identity: "reader".to_owned(),
                source_revision: "reader-rev".to_owned(),
                instructions_digest: "sha256:instructions".to_owned(),
                model_configuration_digest: None,
                context_budget_bytes: 4096,
                temperature: "0".to_owned(),
            },
            split: "held-out".to_owned(),
            seed: 7,
            max_time_ms: 1_000,
            notes: None,
        }
    }

    #[test]
    fn absent_or_unlicensed_backend_is_never_a_pass() {
        assert_eq!(
            BackendAvailability::Unavailable {
                reason: "adapter not installed".to_owned()
            }
            .non_pass_status(),
            Some(crate::summary::Status::Skipped)
        );
        assert_eq!(
            BackendAvailability::Unlicensed {
                reason: "data license unresolved".to_owned()
            }
            .non_pass_status(),
            Some(crate::summary::Status::Unimplemented)
        );
        assert_eq!(BackendAvailability::Available.non_pass_status(), None);
    }

    #[test]
    fn run_manifest_roundtrips_and_rejects_bad_bounds() {
        let manifest = manifest(BackendAvailability::Available);
        manifest.validate().expect("valid manifest");
        let encoded = manifest.to_json().expect("encode");
        let decoded = RunManifest::from_json(&encoded).expect("decode");
        assert_eq!(decoded, manifest);

        let mut invalid = manifest;
        invalid.backend.max_context_bytes = 0;
        assert!(invalid.validate().is_err());
        invalid.backend.max_context_bytes = 1;
        invalid.fixture_manifest_digest = "not-a-digest".to_owned();
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn placeholder_fixture_manifest_digests_are_refused() {
        for placeholder in ["sha256:", "sha256:fixtures", "sha256:not-a-digest-at-all"] {
            let mut manifest = manifest(BackendAvailability::Available);
            manifest.fixture_manifest_digest = placeholder.to_owned();
            assert!(
                manifest.validate().is_err(),
                "{placeholder:?} must not bind a run"
            );
        }
        let mut uppercase = manifest(BackendAvailability::Available);
        uppercase.fixture_manifest_digest = format!("sha256:{}", "AB".repeat(32));
        assert!(uppercase.validate().is_err());
    }
}
