//! Aware-style read-only provenance bindings linking engineering-decision notes,
//! claims, and figures to live repository code (`mneme code`) and typed
//! [`mneme_core::ReproducibilityReceipt`] run receipts (`#77`, `#20`, `#21`).
//!
//! All verification operations open workspaces strictly read-only and never
//! mutate vault state or auto-promote observations.

use std::collections::BTreeMap;

/// Schema identifier for Aware-style provenance binding manifests.
pub const PROVENANCE_BINDING_SCHEMA: &str = "mneme.provenance-binding.v1";
/// Schema identifier for read-only provenance binding verification reports.
pub const PROVENANCE_VERIFICATION_SCHEMA: &str = "mneme.provenance-binding-verification.v1";

const MAX_BINDINGS: usize = 2_048;
const MAX_LIVE_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// Errors returned while parsing or verifying provenance bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProvenanceError {
    /// Binding manifest failed schema or field validation.
    InvalidManifest(String),
    /// Read-only workspace or filesystem inspection error.
    Verification(String),
}

impl std::fmt::Display for ProvenanceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidManifest(msg) => write!(f, "invalid provenance binding manifest: {msg}"),
            Self::Verification(msg) => write!(f, "provenance binding verification error: {msg}"),
        }
    }
}

impl std::error::Error for ProvenanceError {}

/// Artifact class inside an engineering-decision note or report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum BindingKind {
    Claim,
    Figure,
    Decision,
    Table,
}

/// Code target pin referencing a repository, file, or symbol indexed by `mneme code`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeBinding {
    pub repo: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub symbol: Option<String>,
    #[serde(default)]
    pub symbol_kind: Option<String>,
    #[serde(default)]
    pub expected_git_rev: Option<String>,
    #[serde(default)]
    pub expected_content_digest: Option<String>,
}

/// Run-receipt pin referencing an ingested [`mneme_core::ReproducibilityReceipt`].
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptBinding {
    #[serde(default)]
    pub episode_id: Option<String>,
    #[serde(default)]
    pub tool: Option<String>,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub expected_receipt_digest: Option<String>,
    #[serde(default)]
    pub expected_subject_digest: Option<String>,
    #[serde(default)]
    pub expected_git_rev: Option<String>,
    #[serde(default)]
    pub expected_flake_lock_digest: Option<String>,
    #[serde(default)]
    pub expected_outcome: Option<String>,
}

/// One provenance link from a note claim/figure to code and/or a run receipt.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProvenanceBinding {
    pub id: String,
    pub kind: BindingKind,
    #[serde(default)]
    pub anchor: Option<String>,
    #[serde(default)]
    pub note_id: Option<String>,
    #[serde(default)]
    pub code: Option<CodeBinding>,
    #[serde(default)]
    pub receipt: Option<ReceiptBinding>,
}

/// Versioned manifest of Aware-style provenance bindings for a decision note.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BindingManifest {
    pub schema: String,
    #[serde(default)]
    pub note_id: Option<String>,
    #[serde(default)]
    pub note_path: Option<String>,
    pub bindings: Vec<ProvenanceBinding>,
}

/// Overall freshness status of a single provenance binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum BindingStatus {
    Intact,
    Stale,
    Missing,
}

/// Specific freshness or presence finding detected during read-only verification.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum DriftFinding {
    MissingNote {
        record_id: String,
    },
    MissingCodeRepo {
        repo: String,
    },
    MissingCodeFile {
        repo: String,
        path: String,
    },
    MissingCodeSymbol {
        repo: String,
        symbol: String,
    },
    CodeGitRevDrifted {
        expected: String,
        observed: String,
    },
    CodeContentDigestDrifted {
        expected: String,
        observed: String,
    },
    LiveRepoGitRevDrifted {
        expected: String,
        observed: String,
    },
    LiveFileMissing {
        path: String,
    },
    LiveFileDigestDrifted {
        path: String,
        expected: String,
        observed: String,
    },
    MissingReceipt {
        selector: String,
    },
    ReceiptDigestDrifted {
        expected: String,
        observed: String,
    },
    ReceiptSubjectDigestDrifted {
        expected: String,
        observed: String,
    },
    ReceiptGitRevDrifted {
        expected: String,
        observed: String,
    },
    ReceiptToolchainDrifted {
        expected: String,
        observed: String,
    },
    ReceiptOutcomeMismatch {
        expected: String,
        observed: String,
    },
    ReceiptCodeRevMismatch {
        code_git_rev: String,
        receipt_git_rev: String,
    },
}

impl DriftFinding {
    const fn is_missing(&self) -> bool {
        matches!(
            self,
            Self::MissingNote { .. }
                | Self::MissingCodeRepo { .. }
                | Self::MissingCodeFile { .. }
                | Self::MissingCodeSymbol { .. }
                | Self::LiveFileMissing { .. }
                | Self::MissingReceipt { .. }
        )
    }
}

/// Observed live/indexed target metadata recorded in a verification outcome.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObservedTarget {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_record_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indexed_git_rev: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indexed_content_digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live_git_rev: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live_content_digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receipt_episode_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receipt_digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receipt_git_rev: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receipt_outcome: Option<String>,
}

/// Verification result for one provenance binding.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BindingVerification {
    pub id: String,
    pub kind: BindingKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
    pub status: BindingStatus,
    pub observed: ObservedTarget,
    pub findings: Vec<DriftFinding>,
}

/// Complete read-only provenance binding verification report.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationReport {
    pub schema: String,
    pub workspace_revision: String,
    pub scope: String,
    pub code_scope: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note_path: Option<String>,
    pub total_bindings: usize,
    pub intact_count: usize,
    pub stale_count: usize,
    pub missing_count: usize,
    pub all_intact: bool,
    pub bindings: Vec<BindingVerification>,
}

/// Options for read-only provenance binding verification.
#[derive(Clone, Debug)]
pub struct VerifyBindingsOptions<'a> {
    pub scope: &'a mneme_core::ScopeId,
    pub code_scope: &'a mneme_core::ScopeId,
    pub repo_root: Option<&'a std::path::Path>,
}

/// Parse and validate a [`BindingManifest`] JSON document.
pub fn parse_binding_manifest(text: &str) -> Result<BindingManifest, ProvenanceError> {
    let manifest: BindingManifest = serde_json::from_str(text)
        .map_err(|err| ProvenanceError::InvalidManifest(format!("malformed JSON: {err}")))?;
    validate_manifest(&manifest)?;
    Ok(manifest)
}

/// Verify every binding in `manifest` strictly read-only against a Mneme
/// workspace and optional live repository checkout.
pub fn verify_bindings(
    workspace: &mneme_store::Workspace,
    manifest: &BindingManifest,
    options: &VerifyBindingsOptions<'_>,
) -> Result<VerificationReport, ProvenanceError> {
    validate_manifest(manifest)?;
    let snapshot = workspace
        .snapshot()
        .map_err(|err| ProvenanceError::Verification(err.to_string()))?;
    let index = VaultIndex::build(&snapshot.records, options.scope, options.code_scope);
    let live_repo_head = match options.repo_root {
        Some(root) => Some(read_live_git_head(root)?),
        None => None,
    };

    let mut results = Vec::with_capacity(manifest.bindings.len());
    let mut intact_count = 0_usize;
    let mut stale_count = 0_usize;
    let mut missing_count = 0_usize;

    for binding in &manifest.bindings {
        let verified = verify_one_binding(
            binding,
            manifest.note_id.as_deref(),
            &index,
            options.repo_root,
            live_repo_head.as_deref(),
        )?;
        match verified.status {
            BindingStatus::Intact => intact_count = intact_count.saturating_add(1),
            BindingStatus::Stale => stale_count = stale_count.saturating_add(1),
            BindingStatus::Missing => missing_count = missing_count.saturating_add(1),
        }
        results.push(verified);
    }

    let total_bindings = results.len();
    let all_intact = stale_count == 0 && missing_count == 0;
    Ok(VerificationReport {
        schema: PROVENANCE_VERIFICATION_SCHEMA.to_owned(),
        workspace_revision: snapshot.revision.to_hex(),
        scope: options.scope.to_string(),
        code_scope: options.code_scope.to_string(),
        note_id: manifest.note_id.clone(),
        note_path: manifest.note_path.clone(),
        total_bindings,
        intact_count,
        stale_count,
        missing_count,
        all_intact,
        bindings: results,
    })
}

fn validate_manifest(manifest: &BindingManifest) -> Result<(), ProvenanceError> {
    if manifest.schema != PROVENANCE_BINDING_SCHEMA {
        return Err(ProvenanceError::InvalidManifest(format!(
            "unsupported schema {:?}; expected {:?}",
            manifest.schema, PROVENANCE_BINDING_SCHEMA
        )));
    }
    if manifest.bindings.len() > MAX_BINDINGS {
        return Err(ProvenanceError::InvalidManifest(format!(
            "binding count {} exceeds bound {MAX_BINDINGS}",
            manifest.bindings.len()
        )));
    }
    if let Some(note_id) = manifest.note_id.as_deref() {
        validate_record_id_hex("noteId", note_id)?;
    }
    for binding in &manifest.bindings {
        validate_binding(binding)?;
    }
    Ok(())
}

fn validate_binding(binding: &ProvenanceBinding) -> Result<(), ProvenanceError> {
    if binding.id.trim().is_empty() {
        return Err(ProvenanceError::InvalidManifest(
            "binding id must not be empty".to_owned(),
        ));
    }
    if binding.code.is_none() && binding.receipt.is_none() {
        return Err(ProvenanceError::InvalidManifest(format!(
            "binding {:?} must declare at least one of 'code' or 'receipt'",
            binding.id
        )));
    }
    if let Some(note_id) = binding.note_id.as_deref() {
        validate_record_id_hex("noteId", note_id)?;
    }
    if let Some(code) = &binding.code {
        if code.repo.trim().is_empty() {
            return Err(ProvenanceError::InvalidManifest(format!(
                "binding {:?} has empty code.repo",
                binding.id
            )));
        }
        if let Some(path) = code.path.as_deref() {
            validate_relative_repo_path(path)?;
        }
    }
    if let Some(receipt) = &binding.receipt {
        if let Some(ep_id) = receipt.episode_id.as_deref() {
            validate_record_id_hex("episodeId", ep_id)?;
        }
        if receipt.episode_id.is_none() && receipt.tool.is_none() && receipt.target.is_none() {
            return Err(ProvenanceError::InvalidManifest(format!(
                "binding {:?} receipt must specify episodeId, tool, or target",
                binding.id
            )));
        }
    }
    Ok(())
}

fn validate_record_id_hex(field: &str, hex: &str) -> Result<(), ProvenanceError> {
    mneme_core::RecordId::from_hex(hex)
        .map(|_| ())
        .map_err(|err| ProvenanceError::InvalidManifest(format!("invalid {field} {hex:?}: {err}")))
}

fn validate_relative_repo_path(path: &str) -> Result<(), ProvenanceError> {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.contains('\\') {
        return Err(ProvenanceError::InvalidManifest(format!(
            "code.path {path:?} must be a clean relative POSIX path"
        )));
    }
    let candidate = std::path::Path::new(trimmed);
    for component in candidate.components() {
        if !matches!(component, std::path::Component::Normal(_)) {
            return Err(ProvenanceError::InvalidManifest(format!(
                "code.path {path:?} must not contain traversal or prefix components"
            )));
        }
    }
    Ok(())
}

struct IndexedCodeRecord {
    record_id: String,
    git_rev: Option<String>,
    content_digest: Option<String>,
    file_path: Option<String>,
}

struct IndexedReceiptRecord {
    episode_id: String,
    tool: Option<String>,
    target: Option<String>,
    receipt: mneme_core::ReproducibilityReceipt,
    receipt_digest_hex: String,
}

struct VaultIndex {
    note_records: BTreeMap<String, mneme_core::RecordKind>,
    repos: BTreeMap<String, IndexedCodeRecord>,
    files: BTreeMap<(String, String), IndexedCodeRecord>,
    symbols: Vec<(String, String, String, IndexedCodeRecord)>,
    receipts_by_episode: BTreeMap<String, IndexedReceiptRecord>,
    receipts_ordered: Vec<IndexedReceiptRecord>,
}

impl VaultIndex {
    fn build(
        records: &[mneme_core::RecordEnvelope],
        note_scope: &mneme_core::ScopeId,
        code_scope: &mneme_core::ScopeId,
    ) -> Self {
        let mut index = Self {
            note_records: BTreeMap::new(),
            repos: BTreeMap::new(),
            files: BTreeMap::new(),
            symbols: Vec::new(),
            receipts_by_episode: BTreeMap::new(),
            receipts_ordered: Vec::new(),
        };
        for record in records {
            if record.scope == *note_scope {
                index
                    .note_records
                    .insert(record.record_id.to_hex(), record.kind);
            }
            if record.scope == *code_scope {
                index.index_code_or_receipt(record);
            } else if record.scope == *note_scope && record.kind == mneme_core::RecordKind::Episode
            {
                index.index_episode_receipt(record);
            }
        }
        index
    }

    fn index_code_or_receipt(&mut self, record: &mneme_core::RecordEnvelope) {
        match record.kind {
            mneme_core::RecordKind::Entity => self.index_entity(record),
            mneme_core::RecordKind::Episode => self.index_episode_receipt(record),
            _ => {}
        }
    }

    fn index_entity(&mut self, record: &mneme_core::RecordEnvelope) {
        let Some(entity_type) = record
            .payload
            .get("entity-type")
            .and_then(mneme_core::Value::as_symbol)
            .map(mneme_core::Symbol::as_str)
        else {
            return;
        };
        let Some(repo) = prop_string(record, "repo").map(str::to_owned) else {
            return;
        };
        let info = IndexedCodeRecord {
            record_id: record.record_id.to_hex(),
            git_rev: prop_string(record, "git-rev").map(str::to_owned),
            content_digest: prop_string(record, "content-digest").map(str::to_owned),
            file_path: prop_string(record, "file")
                .or_else(|| prop_string(record, "path"))
                .map(str::to_owned),
        };
        if entity_type == "repo" {
            self.repos.insert(repo, info);
        } else if entity_type == "file" {
            if let Some(path) = prop_string(record, "path").map(str::to_owned) {
                self.files.insert((repo, path), info);
            }
        } else if let Some(label) = record
            .payload
            .get("label")
            .and_then(mneme_core::Value::as_string)
        {
            self.symbols
                .push((repo, entity_type.to_owned(), label.to_owned(), info));
        }
    }

    fn index_episode_receipt(&mut self, record: &mneme_core::RecordEnvelope) {
        let receipt = record
            .payload
            .get("reproducibility-receipt")
            .and_then(|val| mneme_core::ReproducibilityReceipt::from_value(val).ok());
        let verdict = record
            .payload
            .get("oracle-verdict")
            .and_then(|val| mneme_core::OracleVerdict::from_value(val).ok());
        let Some(receipt) = receipt.or_else(|| verdict.as_ref().and_then(|v| v.receipt.clone()))
        else {
            return;
        };
        let episode_id = record.record_id.to_hex();
        let receipt_digest_hex = receipt.digest().to_hex();
        let entry = IndexedReceiptRecord {
            episode_id: episode_id.clone(),
            tool: verdict.as_ref().map(|v| v.tool.clone()),
            target: verdict.as_ref().map(|v| v.target.clone()),
            receipt,
            receipt_digest_hex,
        };
        self.receipts_ordered.push(IndexedReceiptRecord {
            episode_id: entry.episode_id.clone(),
            tool: entry.tool.clone(),
            target: entry.target.clone(),
            receipt: entry.receipt.clone(),
            receipt_digest_hex: entry.receipt_digest_hex.clone(),
        });
        self.receipts_by_episode.insert(episode_id, entry);
    }

    fn find_symbol(
        &self,
        repo: &str,
        symbol: &str,
        path: Option<&str>,
        symbol_kind: Option<&str>,
    ) -> Option<&IndexedCodeRecord> {
        self.symbols.iter().find_map(|(r, kind, label, rec)| {
            if r != repo || label != symbol {
                return None;
            }
            if let Some(expected_kind) = symbol_kind
                && kind != expected_kind
            {
                return None;
            }
            if let Some(expected_path) = path
                && rec.file_path.as_deref() != Some(expected_path)
            {
                return None;
            }
            Some(rec)
        })
    }

    fn find_receipt(&self, binding: &ReceiptBinding) -> Option<&IndexedReceiptRecord> {
        if let Some(ep_id) = binding.episode_id.as_deref() {
            return self.receipts_by_episode.get(ep_id);
        }
        self.receipts_ordered.iter().rev().find(|entry| {
            let tool_ok = binding
                .tool
                .as_deref()
                .is_none_or(|tool| entry.tool.as_deref() == Some(tool));
            let target_ok = binding
                .target
                .as_deref()
                .is_none_or(|target| entry.target.as_deref() == Some(target));
            tool_ok && target_ok
        })
    }
}

fn prop_string<'a>(record: &'a mneme_core::RecordEnvelope, key: &str) -> Option<&'a str> {
    record
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
        .and_then(|dict| dict.get(&mneme_core::Value::symbol(key)))
        .and_then(mneme_core::Value::as_string)
}

fn verify_one_binding(
    binding: &ProvenanceBinding,
    manifest_note_id: Option<&str>,
    index: &VaultIndex,
    repo_root: Option<&std::path::Path>,
    live_repo_head: Option<&str>,
) -> Result<BindingVerification, ProvenanceError> {
    let mut findings = Vec::new();
    let mut observed = ObservedTarget::default();

    if let Some(note_id) = binding.note_id.as_deref().or(manifest_note_id)
        && !index.note_records.contains_key(note_id)
    {
        findings.push(DriftFinding::MissingNote {
            record_id: note_id.to_owned(),
        });
    }

    if let Some(code) = &binding.code {
        verify_code_binding(
            code,
            index,
            repo_root,
            live_repo_head,
            &mut observed,
            &mut findings,
        )?;
    }

    if let Some(receipt_binding) = &binding.receipt {
        verify_receipt_binding(receipt_binding, index, &mut observed, &mut findings);
    }

    check_code_receipt_alignment(&observed, &mut findings);

    let status = classify_findings(&findings);
    Ok(BindingVerification {
        id: binding.id.clone(),
        kind: binding.kind,
        anchor: binding.anchor.clone(),
        status,
        observed,
        findings,
    })
}

fn verify_code_binding(
    code: &CodeBinding,
    index: &VaultIndex,
    repo_root: Option<&std::path::Path>,
    live_repo_head: Option<&str>,
    observed: &mut ObservedTarget,
    findings: &mut Vec<DriftFinding>,
) -> Result<(), ProvenanceError> {
    let target_record = resolve_indexed_code_target(code, index, findings);
    let file_digest = code
        .path
        .as_deref()
        .and_then(|path| index.files.get(&(code.repo.clone(), path.to_owned())))
        .and_then(|rec| rec.content_digest.clone());

    if let Some(record) = target_record {
        observed.code_record_id = Some(record.record_id.clone());
        observed.indexed_git_rev = record.git_rev.clone();
        observed.indexed_content_digest = record.content_digest.clone().or(file_digest);
        check_expected_code_pins(code, observed, findings);
    }

    if let Some(root) = repo_root {
        check_live_repo_state(code, root, live_repo_head, observed, findings)?;
    }
    Ok(())
}

fn resolve_indexed_code_target<'a>(
    code: &CodeBinding,
    index: &'a VaultIndex,
    findings: &mut Vec<DriftFinding>,
) -> Option<&'a IndexedCodeRecord> {
    if let Some(symbol) = code.symbol.as_deref() {
        let found = index.find_symbol(
            &code.repo,
            symbol,
            code.path.as_deref(),
            code.symbol_kind.as_deref(),
        );
        if found.is_none() {
            findings.push(DriftFinding::MissingCodeSymbol {
                repo: code.repo.clone(),
                symbol: symbol.to_owned(),
            });
        }
        return found;
    }
    if let Some(path) = code.path.as_deref() {
        let found = index.files.get(&(code.repo.clone(), path.to_owned()));
        if found.is_none() {
            findings.push(DriftFinding::MissingCodeFile {
                repo: code.repo.clone(),
                path: path.to_owned(),
            });
        }
        return found;
    }
    let found = index.repos.get(&code.repo);
    if found.is_none() {
        findings.push(DriftFinding::MissingCodeRepo {
            repo: code.repo.clone(),
        });
    }
    found
}

fn check_expected_code_pins(
    code: &CodeBinding,
    observed: &ObservedTarget,
    findings: &mut Vec<DriftFinding>,
) {
    if let Some(expected_rev) = code.expected_git_rev.as_deref()
        && let Some(obs_rev) = observed.indexed_git_rev.as_deref()
        && obs_rev != expected_rev
    {
        findings.push(DriftFinding::CodeGitRevDrifted {
            expected: expected_rev.to_owned(),
            observed: obs_rev.to_owned(),
        });
    }
    if let Some(expected_digest) = code.expected_content_digest.as_deref()
        && let Some(obs_digest) = observed.indexed_content_digest.as_deref()
        && obs_digest != expected_digest
    {
        findings.push(DriftFinding::CodeContentDigestDrifted {
            expected: expected_digest.to_owned(),
            observed: obs_digest.to_owned(),
        });
    }
}

fn check_live_repo_state(
    code: &CodeBinding,
    repo_root: &std::path::Path,
    live_repo_head: Option<&str>,
    observed: &mut ObservedTarget,
    findings: &mut Vec<DriftFinding>,
) -> Result<(), ProvenanceError> {
    if let Some(head) = live_repo_head {
        observed.live_git_rev = Some(head.to_owned());
        let expected = code
            .expected_git_rev
            .as_deref()
            .or(observed.indexed_git_rev.as_deref());
        if let Some(expected_rev) = expected
            && head != expected_rev
        {
            findings.push(DriftFinding::LiveRepoGitRevDrifted {
                expected: expected_rev.to_owned(),
                observed: head.to_owned(),
            });
        }
    }
    if let Some(rel_path) = code.path.as_deref() {
        let full_path = repo_root.join(rel_path);
        if !full_path.is_file() {
            findings.push(DriftFinding::LiveFileMissing {
                path: rel_path.to_owned(),
            });
            return Ok(());
        }
        let digest = hash_live_file(&full_path)?;
        let expected = code
            .expected_content_digest
            .as_deref()
            .or(observed.indexed_content_digest.as_deref());
        if let Some(expected_digest) = expected
            && digest != expected_digest
        {
            findings.push(DriftFinding::LiveFileDigestDrifted {
                path: rel_path.to_owned(),
                expected: expected_digest.to_owned(),
                observed: digest.clone(),
            });
        }
        observed.live_content_digest = Some(digest);
    }
    Ok(())
}

fn verify_receipt_binding(
    binding: &ReceiptBinding,
    index: &VaultIndex,
    observed: &mut ObservedTarget,
    findings: &mut Vec<DriftFinding>,
) {
    let Some(entry) = index.find_receipt(binding) else {
        let selector = binding
            .episode_id
            .clone()
            .or_else(|| {
                Some(format!(
                    "tool={} target={}",
                    binding.tool.as_deref().unwrap_or("*"),
                    binding.target.as_deref().unwrap_or("*")
                ))
            })
            .unwrap_or_else(|| "receipt".to_owned());
        findings.push(DriftFinding::MissingReceipt { selector });
        return;
    };

    observed.receipt_episode_id = Some(entry.episode_id.clone());
    observed.receipt_digest = Some(entry.receipt_digest_hex.clone());
    observed.receipt_git_rev = Some(entry.receipt.git_rev.clone());
    observed.receipt_outcome = Some(entry.receipt.outcome.clone());

    if let Some(expected) = binding.expected_receipt_digest.as_deref()
        && entry.receipt_digest_hex != expected
    {
        findings.push(DriftFinding::ReceiptDigestDrifted {
            expected: expected.to_owned(),
            observed: entry.receipt_digest_hex.clone(),
        });
    }
    if let Some(expected) = binding.expected_subject_digest.as_deref()
        && entry.receipt.subject_digest != expected
    {
        findings.push(DriftFinding::ReceiptSubjectDigestDrifted {
            expected: expected.to_owned(),
            observed: entry.receipt.subject_digest.clone(),
        });
    }
    if let Some(expected) = binding.expected_git_rev.as_deref()
        && entry.receipt.git_rev != expected
    {
        findings.push(DriftFinding::ReceiptGitRevDrifted {
            expected: expected.to_owned(),
            observed: entry.receipt.git_rev.clone(),
        });
    }
    if let Some(expected) = binding.expected_flake_lock_digest.as_deref()
        && entry.receipt.flake_lock_digest != expected
    {
        findings.push(DriftFinding::ReceiptToolchainDrifted {
            expected: expected.to_owned(),
            observed: entry.receipt.flake_lock_digest.clone(),
        });
    }
    if let Some(expected) = binding.expected_outcome.as_deref()
        && entry.receipt.outcome != expected
    {
        findings.push(DriftFinding::ReceiptOutcomeMismatch {
            expected: expected.to_owned(),
            observed: entry.receipt.outcome.clone(),
        });
    }
}

fn check_code_receipt_alignment(observed: &ObservedTarget, findings: &mut Vec<DriftFinding>) {
    let code_rev = observed
        .live_git_rev
        .as_deref()
        .or(observed.indexed_git_rev.as_deref());
    let Some(code_rev) = code_rev else {
        return;
    };
    let Some(receipt_rev) = observed.receipt_git_rev.as_deref() else {
        return;
    };
    if receipt_rev != "unpinned" && receipt_rev != code_rev {
        findings.push(DriftFinding::ReceiptCodeRevMismatch {
            code_git_rev: code_rev.to_owned(),
            receipt_git_rev: receipt_rev.to_owned(),
        });
    }
}

fn classify_findings(findings: &[DriftFinding]) -> BindingStatus {
    if findings.is_empty() {
        return BindingStatus::Intact;
    }
    if findings.iter().any(DriftFinding::is_missing) {
        return BindingStatus::Missing;
    }
    BindingStatus::Stale
}

fn read_live_git_head(repo_root: &std::path::Path) -> Result<String, ProvenanceError> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["rev-parse", "HEAD"])
        .output()
        .map_err(|err| {
            ProvenanceError::Verification(format!(
                "failed to run git rev-parse HEAD in {}: {err}",
                repo_root.display()
            ))
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(ProvenanceError::Verification(format!(
            "git rev-parse HEAD failed in {}: {}",
            repo_root.display(),
            stderr.trim()
        )));
    }
    let rev = String::from_utf8(output.stdout)
        .map_err(|err| ProvenanceError::Verification(format!("non-UTF-8 git HEAD output: {err}")))?
        .trim()
        .to_owned();
    if rev.is_empty() {
        return Err(ProvenanceError::Verification(format!(
            "empty git HEAD revision in {}",
            repo_root.display()
        )));
    }
    Ok(rev)
}

fn hash_live_file(path: &std::path::Path) -> Result<String, ProvenanceError> {
    let file = std::fs::File::open(path).map_err(|err| {
        ProvenanceError::Verification(format!("cannot open {}: {err}", path.display()))
    })?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(file, MAX_LIVE_FILE_BYTES.saturating_add(1)),
        &mut bytes,
    )
    .map_err(|err| {
        ProvenanceError::Verification(format!("cannot read {}: {err}", path.display()))
    })?;
    let byte_len = u64::try_from(bytes.len()).map_err(|_| {
        ProvenanceError::Verification(format!(
            "live file {} byte length overflows u64",
            path.display()
        ))
    })?;
    if byte_len > MAX_LIVE_FILE_BYTES {
        return Err(ProvenanceError::Verification(format!(
            "live file {} exceeds {MAX_LIVE_FILE_BYTES}-byte verification bound",
            path.display()
        )));
    }
    Ok(mneme_core::ContentDigest::of_source_bytes(&bytes).to_hex())
}
