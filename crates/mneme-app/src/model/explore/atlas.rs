//! Capability #1: Vault Atlas loader & Federated Cross-Vault Resonance Rail.
//!
//! Opens every configured peer vault strictly read-only
//! (`Workspace::open_read_only`), tolerates missing or unreachable vaults with
//! structured `VaultStatusKind::Unavailable` summaries, and computes bounded,
//! deterministic cross-vault resonance hits combining lexical TF/overlap
//! matching, exact entity/external-id bridge overlap, and unlinked mentions.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read as _;
use std::path::{Path, PathBuf};

use super::{bounded_snippet, bounded_usize, count_u32, extract_terms, len_u32, open_read_only};
use crate::model::UiError;

/// Maximum serialized byte size admitted when reading an atlas JSON file.
pub const MAX_ATLAS_FILE_BYTES: u64 = 256 * 1024;
/// Maximum vaults allowed in one atlas.
pub const MAX_ATLAS_VAULTS: u32 = 32;
/// Maximum documents scanned per vault during one resonance or atlas pass.
pub const MAX_DOCS_PER_VAULT: u32 = 512;
/// Maximum entities scanned per vault during one resonance or atlas pass.
pub const MAX_ENTITIES_PER_VAULT: u32 = 1024;
/// Maximum relations counted per vault during one atlas inspection pass.
pub const MAX_RELATIONS_PER_VAULT: u32 = 2048;
/// Maximum source bytes decoded per document during resonance scoring.
pub const MAX_SOURCE_READ_BYTES: u32 = 64 * 1024;
/// Default resonance result limit.
pub const DEFAULT_RESONANCE_LIMIT: u32 = 12;
/// Hard ceiling on resonance results returned by one query.
pub const MAX_RESONANCE_LIMIT: u32 = 64;

const MAX_TARGET_TERMS: usize = 96;
const MAX_DOC_TERMS: usize = 256;
const MAX_REASONS: usize = 6;
const MAX_SHARED_ENTITIES: usize = 8;
const MAX_SHARED_TERMS: usize = 8;
const SNIPPET_CHARS: usize = 180;

/// One named vault entry in a [`VaultAtlas`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultEntry {
    pub name: String,
    pub path: PathBuf,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default)]
    pub role: Option<String>,
}

/// Collection of named peer vaults (`~/.config/mneme/vaults.json` schema).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultAtlas {
    #[serde(default)]
    pub vaults: Vec<VaultEntry>,
}

impl VaultAtlas {
    /// Resolve the default atlas path (`$XDG_CONFIG_HOME/mneme/vaults.json` or
    /// `$HOME/.config/mneme/vaults.json`) without reading ambient environment.
    #[must_use]
    pub fn default_path(xdg_config_home: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
        if let Some(xdg) = xdg_config_home.filter(|path| !path.as_os_str().is_empty()) {
            return Some(xdg.join("mneme").join("vaults.json"));
        }
        home.filter(|path| !path.as_os_str().is_empty())
            .map(|dir| dir.join(".config").join("mneme").join("vaults.json"))
    }

    /// Load and validate a vault atlas JSON file under [`MAX_ATLAS_FILE_BYTES`].
    pub fn load_from_path(path: &Path) -> Result<Self, UiError> {
        let file = std::fs::File::open(path).map_err(|error| UiError::Io(error.to_string()))?;
        let mut bytes = Vec::with_capacity(4096);
        file.take(MAX_ATLAS_FILE_BYTES.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|error| UiError::Io(error.to_string()))?;
        let byte_len = u64::try_from(bytes.len())
            .map_err(|_| UiError::State("vault atlas exceeds size bound".to_owned()))?;
        if byte_len > MAX_ATLAS_FILE_BYTES {
            return Err(UiError::State(format!(
                "vault atlas exceeds {MAX_ATLAS_FILE_BYTES}-byte limit"
            )));
        }
        let atlas: Self = serde_json::from_slice(&bytes)?;
        atlas.validate()?;
        Ok(atlas)
    }

    /// Load a vault atlas file when present, returning an empty atlas when
    /// `path` does not exist.
    pub fn load_optional(path: &Path) -> Result<Self, UiError> {
        match std::fs::metadata(path) {
            Ok(_) => Self::load_from_path(path),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(UiError::Io(error.to_string())),
        }
    }

    /// Merge explicit vault overrides into this atlas by vault name.
    pub fn with_overrides(mut self, overrides: Vec<VaultEntry>) -> Result<Self, UiError> {
        for entry in overrides {
            if let Some(existing) = self.vaults.iter_mut().find(|v| v.name == entry.name) {
                *existing = entry;
            } else {
                self.vaults.push(entry);
            }
        }
        self.validate()?;
        Ok(self)
    }

    /// Validate bounds and entry invariants.
    pub fn validate(&self) -> Result<(), UiError> {
        if len_u32(self.vaults.len()) > MAX_ATLAS_VAULTS {
            return Err(UiError::State(format!(
                "vault atlas exceeds maximum of {MAX_ATLAS_VAULTS} vaults"
            )));
        }
        let mut names = BTreeSet::new();
        for entry in &self.vaults {
            let trimmed = entry.name.trim();
            if trimmed.is_empty() || trimmed.len() > 128 {
                return Err(UiError::State(
                    "vault atlas entry name must contain 1–128 bytes".to_owned(),
                ));
            }
            if entry.path.as_os_str().is_empty() {
                return Err(UiError::State(format!(
                    "vault atlas entry {trimmed:?} has an empty path"
                )));
            }
            if !names.insert(trimmed.to_owned()) {
                return Err(UiError::State(format!(
                    "duplicate vault name {trimmed:?} in atlas"
                )));
            }
            for scope in &entry.scopes {
                super::parse_scope(scope)?;
            }
        }
        Ok(())
    }
}

/// Reachability status of one vault in [`inspect_atlas`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VaultStatusKind {
    Available,
    Unavailable,
}

/// Read-only inspection summary for one vault in a [`VaultAtlas`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultSummary {
    pub name: String,
    pub path: PathBuf,
    pub role: Option<String>,
    pub status: VaultStatusKind,
    pub unavailable_reason: Option<String>,
    pub sequence: Option<u64>,
    pub head_revision: Option<String>,
    pub scopes: Vec<String>,
    pub record_count: u32,
    pub blob_count: u32,
    pub document_count: u32,
    pub entity_count: u32,
    pub relation_count: u32,
    pub truncated: bool,
}

/// Inspect every vault in `atlas` strictly read-only, tolerating missing or
/// unreachable paths without failing the entire atlas pass.
#[must_use]
pub fn inspect_atlas(atlas: &VaultAtlas) -> Vec<VaultSummary> {
    let mut entries: Vec<&VaultEntry> = atlas.vaults.iter().collect();
    entries.sort_by(|left, right| left.name.cmp(&right.name));
    entries
        .into_iter()
        .take(bounded_usize(
            MAX_ATLAS_VAULTS,
            MAX_ATLAS_VAULTS,
            MAX_ATLAS_VAULTS,
        ))
        .map(inspect_single_vault)
        .collect()
}

fn inspect_single_vault(entry: &VaultEntry) -> VaultSummary {
    let workspace = match open_read_only(&entry.path) {
        Ok(ws) => ws,
        Err(error) => return unavailable_summary(entry, error.to_string()),
    };
    let status = match workspace.status() {
        Ok(status) => status,
        Err(error) => return unavailable_summary(entry, error.to_string()),
    };
    let (docs, docs_cut) = collect_document_metadata(&workspace, None, MAX_DOCS_PER_VAULT);
    let (entities, entities_cut) =
        collect_entity_metadata(&workspace, None, MAX_ENTITIES_PER_VAULT);
    let (relations, rels_cut) =
        collect_relation_metadata(&workspace, None, MAX_RELATIONS_PER_VAULT);

    let mut scope_set: BTreeSet<String> = entry.scopes.iter().cloned().collect();
    for doc in &docs {
        scope_set.insert(doc.scope.to_string());
    }
    for entity in &entities {
        scope_set.insert(entity.scope.to_string());
    }
    for relation in &relations {
        scope_set.insert(relation.scope.to_string());
    }

    VaultSummary {
        name: entry.name.clone(),
        path: entry.path.clone(),
        role: entry.role.clone(),
        status: VaultStatusKind::Available,
        unavailable_reason: None,
        sequence: Some(status.sequence),
        head_revision: Some(status.revision.to_hex()),
        scopes: scope_set.into_iter().collect(),
        record_count: len_u32(status.record_count),
        blob_count: len_u32(status.blob_count),
        document_count: len_u32(docs.len()),
        entity_count: len_u32(entities.len()),
        relation_count: len_u32(relations.len()),
        truncated: docs_cut || entities_cut || rels_cut,
    }
}

fn unavailable_summary(entry: &VaultEntry, reason: String) -> VaultSummary {
    VaultSummary {
        name: entry.name.clone(),
        path: entry.path.clone(),
        role: entry.role.clone(),
        status: VaultStatusKind::Unavailable,
        unavailable_reason: Some(reason),
        sequence: None,
        head_revision: None,
        scopes: entry.scopes.clone(),
        record_count: 0,
        blob_count: 0,
        document_count: 0,
        entity_count: 0,
        relation_count: 0,
        truncated: false,
    }
}

/// Target seed for a cross-vault resonance query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResonanceTarget {
    /// Seed resonance from one committed document in a source vault.
    Document {
        root: PathBuf,
        scope: mneme_core::ScopeId,
        document: mneme_core::RecordId,
    },
    /// Seed resonance from free text plus optional entity labels / external IDs.
    Query {
        text: String,
        entity_labels: Vec<String>,
        external_ids: Vec<String>,
    },
}

/// Request for [`query_resonance`].
#[derive(Clone, Debug)]
pub struct ResonanceRequest {
    pub target: ResonanceTarget,
    pub atlas: VaultAtlas,
    pub scope_filter: Option<mneme_core::ScopeId>,
    pub limit: u32,
    /// Optional vault name to skip (e.g. the currently open vault).
    pub exclude_vault_name: Option<String>,
}

/// Whether a resonance hit points to a document or an entity record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResonanceKind {
    Document,
    Entity,
}

/// One ranked cross-vault resonance hit for the desktop Resonance Rail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResonanceHit {
    pub vault: String,
    pub vault_path: PathBuf,
    pub scope: mneme_core::ScopeId,
    pub kind: ResonanceKind,
    pub record_id: mneme_core::RecordId,
    pub path: Option<String>,
    pub title: String,
    /// Deterministic integer relevance score (higher is more resonant).
    pub score_milli: u32,
    pub reasons: Vec<String>,
    pub shared_entities: Vec<String>,
    pub shared_terms: Vec<String>,
    pub snippet: String,
}

/// Result of [`query_resonance`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResonanceReport {
    pub target_label: String,
    pub target_terms: Vec<String>,
    pub vaults_scanned: u32,
    pub vaults_unavailable: Vec<String>,
    pub hits: Vec<ResonanceHit>,
    pub truncated: bool,
}

struct TargetProfile {
    label: String,
    terms: BTreeMap<String, u32>,
    entity_labels: BTreeSet<String>,
    external_ids: BTreeSet<String>,
    origin_document: Option<(PathBuf, mneme_core::RecordId)>,
}

/// Query every reachable vault in `request.atlas` strictly read-only and rank
/// cross-vault resonances deterministically.
pub fn query_resonance(request: &ResonanceRequest) -> Result<ResonanceReport, UiError> {
    request.atlas.validate()?;
    let limit = bounded_usize(request.limit, DEFAULT_RESONANCE_LIMIT, MAX_RESONANCE_LIMIT);
    let profile = build_target_profile(&request.target)?;

    let mut entries: Vec<&VaultEntry> = request.atlas.vaults.iter().collect();
    entries.sort_by(|left, right| left.name.cmp(&right.name));

    let mut vaults_scanned = 0_u32;
    let mut vaults_unavailable = Vec::new();
    let mut hits = Vec::new();
    let mut truncated = false;

    for entry in entries {
        if request
            .exclude_vault_name
            .as_deref()
            .is_some_and(|excluded| excluded == entry.name)
        {
            continue;
        }
        match scan_peer_vault(entry, &profile, request.scope_filter.as_ref()) {
            Ok((peer_hits, peer_truncated)) => {
                vaults_scanned = vaults_scanned.saturating_add(1);
                truncated = truncated || peer_truncated;
                hits.extend(peer_hits);
            }
            Err(_) => {
                vaults_unavailable.push(entry.name.clone());
            }
        }
    }

    hits.sort_by(|left, right| {
        right
            .score_milli
            .cmp(&left.score_milli)
            .then_with(|| left.vault.cmp(&right.vault))
            .then_with(|| left.record_id.to_hex().cmp(&right.record_id.to_hex()))
    });
    if hits.len() > limit {
        truncated = true;
        hits.truncate(limit);
    }

    let target_terms: Vec<String> = ranked_terms(&profile.terms, 16);
    Ok(ResonanceReport {
        target_label: profile.label,
        target_terms,
        vaults_scanned,
        vaults_unavailable,
        hits,
        truncated,
    })
}

fn build_target_profile(target: &ResonanceTarget) -> Result<TargetProfile, UiError> {
    match target {
        ResonanceTarget::Query {
            text,
            entity_labels,
            external_ids,
        } => {
            let trimmed = text.trim();
            if trimmed.is_empty() && entity_labels.is_empty() && external_ids.is_empty() {
                return Err(UiError::State(
                    "resonance query requires non-empty text, entity labels, or external IDs"
                        .to_owned(),
                ));
            }
            let terms = extract_terms(trimmed, MAX_TARGET_TERMS);
            let normalized_labels = entity_labels
                .iter()
                .map(|label| normalize_label(label))
                .filter(|label| label.len() >= 3)
                .collect();
            let normalized_ext = external_ids
                .iter()
                .map(|ext| ext.trim().to_ascii_lowercase())
                .filter(|ext| !ext.is_empty())
                .collect();
            Ok(TargetProfile {
                label: bounded_snippet(trimmed, 80),
                terms,
                entity_labels: normalized_labels,
                external_ids: normalized_ext,
                origin_document: None,
            })
        }
        ResonanceTarget::Document {
            root,
            scope,
            document,
        } => build_document_profile(root, scope, *document),
    }
}

fn build_document_profile(
    root: &Path,
    scope: &mneme_core::ScopeId,
    document_id: mneme_core::RecordId,
) -> Result<TargetProfile, UiError> {
    let workspace = open_read_only(root)?;
    let view = super::load_scoped_view_at(&workspace, scope, None)?;
    let record = view.record(document_id).map_err(|_| UiError::Denied)?;
    if record.scope != *scope {
        return Err(UiError::Denied);
    }
    let doc = mneme_doc::DocumentView::parse(record.clone())?;
    let source_pin = mneme_core::SourcePin::new(doc.source.source, doc.source.revision);
    let source_text = super::read_bounded_source_text(
        &view,
        scope,
        source_pin,
        bounded_usize(
            MAX_SOURCE_READ_BYTES,
            MAX_SOURCE_READ_BYTES,
            MAX_SOURCE_READ_BYTES,
        ),
    )
    .unwrap_or_default();

    let combined = format!("{}\n{}", doc.title, source_text);
    let mut terms = extract_terms(&combined, MAX_TARGET_TERMS);
    // Boost document title terms so title concepts dominate tie-breaking.
    for (term, count) in extract_terms(&doc.title, 24) {
        let entry = terms.entry(term).or_insert(0);
        *entry = entry.saturating_add(count.saturating_mul(2));
    }

    let mut entity_labels = BTreeSet::new();
    let mut external_ids = BTreeSet::new();
    let title_norm = normalize_label(&doc.title);
    if title_norm.len() >= 3 {
        entity_labels.insert(title_norm);
    }
    if let Some(bound_entity) = doc.entity
        && let Ok(entity_record) = view.record(bound_entity)
    {
        collect_entity_markers(entity_record, &mut entity_labels, &mut external_ids);
    }
    // Also collect external IDs / labels of entities mentioned in this document.
    let (entities, _) = collect_entity_metadata(&workspace, Some(scope), MAX_ENTITIES_PER_VAULT);
    let lower_body = combined.to_ascii_lowercase();
    for entity in entities {
        let label_norm = normalize_label(&entity.label);
        if label_norm.len() >= 4 && lower_body.contains(&label_norm) {
            entity_labels.insert(label_norm);
            if let Some(ext) = entity.external_id.as_deref() {
                let ext_norm = ext.trim().to_ascii_lowercase();
                if !ext_norm.is_empty() {
                    external_ids.insert(ext_norm);
                }
            }
        }
    }

    let canonical_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    Ok(TargetProfile {
        label: doc.title,
        terms,
        entity_labels,
        external_ids,
        origin_document: Some((canonical_root, document_id)),
    })
}

fn collect_entity_markers(
    record: &mneme_core::RecordEnvelope,
    labels: &mut BTreeSet<String>,
    external_ids: &mut BTreeSet<String>,
) {
    if let Some(label) = record
        .payload
        .get("label")
        .and_then(mneme_core::Value::as_string)
    {
        let norm = normalize_label(label);
        if norm.len() >= 3 {
            labels.insert(norm);
        }
    }
    if let Some(ext) = record
        .payload
        .get("external-id")
        .and_then(mneme_core::Value::as_string)
    {
        let norm = ext.trim().to_ascii_lowercase();
        if !norm.is_empty() {
            external_ids.insert(norm);
        }
    }
    if let Some(props) = record
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
        && let Some(ext) = props
            .get(&mneme_core::Value::symbol("external-id"))
            .or_else(|| props.get(&mneme_core::Value::string("external-id")))
            .and_then(mneme_core::Value::as_string)
    {
        let norm = ext.trim().to_ascii_lowercase();
        if !norm.is_empty() {
            external_ids.insert(norm);
        }
    }
}

fn scan_peer_vault(
    entry: &VaultEntry,
    profile: &TargetProfile,
    scope_filter: Option<&mneme_core::ScopeId>,
) -> Result<(Vec<ResonanceHit>, bool), UiError> {
    let workspace = open_read_only(&entry.path)?;
    let allowed_scopes = allowed_peer_scopes(entry, scope_filter)?;
    let (docs, docs_cut) = collect_document_metadata(&workspace, scope_filter, MAX_DOCS_PER_VAULT);
    let (entities, entities_cut) =
        collect_entity_metadata(&workspace, scope_filter, MAX_ENTITIES_PER_VAULT);

    let canonical_peer = std::fs::canonicalize(&entry.path).unwrap_or_else(|_| entry.path.clone());
    let suppressed = forgotten_record_ids(&workspace);

    let mut entity_by_id: BTreeMap<mneme_core::RecordId, &mneme_store::EntityMetadata> =
        BTreeMap::new();
    for entity in &entities {
        entity_by_id.insert(entity.record_id, entity);
    }

    let mut hits = Vec::new();

    for entity in &entities {
        if !scope_is_allowed(&entity.scope, &allowed_scopes)
            || suppressed.contains(&entity.record_id)
        {
            continue;
        }
        if let Some(hit) = score_entity(entry, entity, profile) {
            hits.push(hit);
        }
    }

    let max_source_bytes = bounded_usize(
        MAX_SOURCE_READ_BYTES,
        MAX_SOURCE_READ_BYTES,
        MAX_SOURCE_READ_BYTES,
    );
    for doc in &docs {
        if !scope_is_allowed(&doc.scope, &allowed_scopes) || suppressed.contains(&doc.record_id) {
            continue;
        }
        if let Some((origin_root, origin_doc)) = &profile.origin_document
            && *origin_root == canonical_peer
            && *origin_doc == doc.record_id
        {
            continue;
        }
        if let Some(hit) = score_document(
            &workspace,
            entry,
            doc,
            &entity_by_id,
            &suppressed,
            profile,
            max_source_bytes,
        ) {
            hits.push(hit);
        }
    }

    Ok((hits, docs_cut || entities_cut))
}

fn score_entity(
    entry: &VaultEntry,
    entity: &mneme_store::EntityMetadata,
    profile: &TargetProfile,
) -> Option<ResonanceHit> {
    let mut score_milli = 0_u32;
    let mut reasons = Vec::new();
    let mut shared_entities = Vec::new();
    let mut shared_terms = Vec::new();

    if let Some(ext) = entity.external_id.as_deref() {
        let ext_norm = ext.trim().to_ascii_lowercase();
        if !ext_norm.is_empty() && profile.external_ids.contains(&ext_norm) {
            score_milli = score_milli.saturating_add(5000);
            push_bounded(
                &mut reasons,
                format!("shared external id: {ext}"),
                MAX_REASONS,
            );
            push_bounded(
                &mut shared_entities,
                entity.label.clone(),
                MAX_SHARED_ENTITIES,
            );
        }
    }

    let label_norm = normalize_label(&entity.label);
    if label_norm.len() >= 3 && profile.entity_labels.contains(&label_norm) {
        score_milli = score_milli.saturating_add(3200);
        push_bounded(
            &mut reasons,
            format!("shared entity: {}", entity.label),
            MAX_REASONS,
        );
        push_bounded(
            &mut shared_entities,
            entity.label.clone(),
            MAX_SHARED_ENTITIES,
        );
    }

    let entity_terms = extract_terms(&entity.label, 32);
    let lexical = score_lexical_overlap(&profile.terms, &entity_terms, &mut shared_terms);
    if lexical > 0 {
        score_milli = score_milli.saturating_add(lexical);
        push_bounded(
            &mut reasons,
            format!("lexical overlap: {}", shared_terms.join(", ")),
            MAX_REASONS,
        );
    }

    if score_milli == 0 {
        return None;
    }

    let snippet = match entity.external_id.as_deref() {
        Some(ext) if !ext.trim().is_empty() => {
            format!("{} ({}, {})", entity.label, entity.entity_type, ext)
        }
        _ => format!("{} ({})", entity.label, entity.entity_type),
    };

    Some(ResonanceHit {
        vault: entry.name.clone(),
        vault_path: entry.path.clone(),
        scope: entity.scope.clone(),
        kind: ResonanceKind::Entity,
        record_id: entity.record_id,
        path: None,
        title: entity.label.clone(),
        score_milli,
        reasons,
        shared_entities,
        shared_terms,
        snippet: bounded_snippet(&snippet, SNIPPET_CHARS),
    })
}

fn score_document(
    workspace: &mneme_store::Workspace,
    entry: &VaultEntry,
    doc: &mneme_store::DocumentMetadata,
    entity_by_id: &BTreeMap<mneme_core::RecordId, &mneme_store::EntityMetadata>,
    suppressed: &BTreeSet<mneme_core::RecordId>,
    profile: &TargetProfile,
    max_source_bytes: usize,
) -> Option<ResonanceHit> {
    let source_text =
        read_peer_document_text(workspace, doc, suppressed, max_source_bytes).unwrap_or_default();
    let combined = format!("{}\n{}", doc.title, source_text);
    let doc_terms = extract_terms(&combined, MAX_DOC_TERMS);
    let lower_combined = combined.to_ascii_lowercase();

    let mut score_milli = 0_u32;
    let mut reasons = Vec::new();
    let mut shared_entities = Vec::new();
    let mut shared_terms = Vec::new();

    // Check bound entity bridge (external-id and label).
    if let Ok(Some(record)) = workspace.current_record(doc.record_id)
        && let Ok(parsed) = mneme_doc::DocumentView::parse(record)
        && let Some(entity_id) = parsed.entity
        && let Some(entity) = entity_by_id.get(&entity_id)
    {
        if let Some(ext) = entity.external_id.as_deref() {
            let ext_norm = ext.trim().to_ascii_lowercase();
            if !ext_norm.is_empty() && profile.external_ids.contains(&ext_norm) {
                score_milli = score_milli.saturating_add(5000);
                push_bounded(
                    &mut reasons,
                    format!("shared external id: {ext}"),
                    MAX_REASONS,
                );
                push_bounded(
                    &mut shared_entities,
                    entity.label.clone(),
                    MAX_SHARED_ENTITIES,
                );
            }
        }
        let label_norm = normalize_label(&entity.label);
        if label_norm.len() >= 3 && profile.entity_labels.contains(&label_norm) {
            score_milli = score_milli.saturating_add(3000);
            push_bounded(
                &mut reasons,
                format!("shared entity: {}", entity.label),
                MAX_REASONS,
            );
            push_bounded(
                &mut shared_entities,
                entity.label.clone(),
                MAX_SHARED_ENTITIES,
            );
        }
    }

    // Unlinked mentions of target entity labels inside peer document text.
    for label in &profile.entity_labels {
        if label.len() >= 4 && lower_combined.contains(label.as_str()) {
            score_milli = score_milli.saturating_add(1400);
            push_bounded(
                &mut reasons,
                format!("unlinked mention: {label}"),
                MAX_REASONS,
            );
            push_bounded(&mut shared_entities, label.clone(), MAX_SHARED_ENTITIES);
        }
    }

    // Title-specific lexical boost + body BM25-style TF overlap.
    let title_terms = extract_terms(&doc.title, 24);
    let mut title_shared = Vec::new();
    let title_score = score_lexical_overlap(&profile.terms, &title_terms, &mut title_shared);
    if title_score > 0 {
        score_milli = score_milli.saturating_add(title_score.saturating_mul(2));
    }

    let body_score = score_lexical_overlap(&profile.terms, &doc_terms, &mut shared_terms);
    if body_score > 0 {
        score_milli = score_milli.saturating_add(body_score);
        if !shared_terms.is_empty() {
            push_bounded(
                &mut reasons,
                format!("lexical match: {}", shared_terms.join(", ")),
                MAX_REASONS,
            );
        }
    }

    if score_milli == 0 {
        return None;
    }

    let snippet_source = if source_text.trim().is_empty() {
        doc.title.as_str()
    } else {
        source_text.as_str()
    };

    Some(ResonanceHit {
        vault: entry.name.clone(),
        vault_path: entry.path.clone(),
        scope: doc.scope.clone(),
        kind: ResonanceKind::Document,
        record_id: doc.record_id,
        path: doc.path.clone(),
        title: doc.title.clone(),
        score_milli,
        reasons,
        shared_entities,
        shared_terms,
        snippet: bounded_snippet(snippet_source, SNIPPET_CHARS),
    })
}

/// Deterministic integer BM25-inspired lexical overlap score.
fn score_lexical_overlap(
    target: &BTreeMap<String, u32>,
    candidate: &BTreeMap<String, u32>,
    shared_out: &mut Vec<String>,
) -> u32 {
    if target.is_empty() || candidate.is_empty() {
        return 0;
    }
    let doc_len = count_u32(candidate.values().copied()).max(1);
    let mut total = 0_u32;
    for (term, &target_tf) in target {
        let Some(&cand_tf) = candidate.get(term) else {
            continue;
        };
        // Saturated TF term contribution normalized gently by document length.
        let tf_num = cand_tf
            .min(8)
            .saturating_mul(target_tf.min(4))
            .saturating_mul(400);
        let denom = cand_tf
            .min(8)
            .saturating_add(doc_len / 24)
            .saturating_add(1);
        if let Some(term_score) = tf_num.checked_div(denom) {
            total = total.saturating_add(term_score);
        }
        push_bounded(shared_out, term.clone(), MAX_SHARED_TERMS);
    }
    total
}

fn read_peer_document_text(
    workspace: &mneme_store::Workspace,
    doc: &mneme_store::DocumentMetadata,
    suppressed: &BTreeSet<mneme_core::RecordId>,
    max_bytes: usize,
) -> Option<String> {
    let source_id = doc.source_revision_id?;
    if suppressed.contains(&source_id) {
        return None;
    }
    let source_record = workspace.current_record(source_id).ok()??;
    let content_val = source_record.payload.get("content")?;
    let mneme_core::SourceContent::Retained(retained) =
        mneme_core::SourceContent::from_value(content_val, &mneme_core::Path::root()).ok()?
    else {
        return None;
    };
    let bytes = mneme_store::payload::read(workspace.root(), retained.digest()).ok()?;
    if bytes.len() <= max_bytes {
        String::from_utf8(bytes).ok()
    } else {
        let prefix = bytes.get(..max_bytes)?;
        Some(String::from_utf8_lossy(prefix).into_owned())
    }
}

fn forgotten_record_ids(workspace: &mneme_store::Workspace) -> BTreeSet<mneme_core::RecordId> {
    workspace
        .active_suppressions()
        .map(|list| {
            list.into_iter()
                .filter(|item| item.mode == mneme_store::SuppressionMode::Forgotten)
                .map(|item| item.target)
                .collect()
        })
        .unwrap_or_default()
}

fn allowed_peer_scopes(
    entry: &VaultEntry,
    scope_filter: Option<&mneme_core::ScopeId>,
) -> Result<Option<BTreeSet<mneme_core::ScopeId>>, UiError> {
    if let Some(explicit) = scope_filter {
        if !entry.scopes.is_empty() {
            let mut configured = BTreeSet::new();
            for raw in &entry.scopes {
                configured.insert(super::parse_scope(raw)?);
            }
            if !configured.contains(explicit) {
                return Ok(Some(BTreeSet::new()));
            }
        }
        return Ok(Some(BTreeSet::from([explicit.clone()])));
    }
    if entry.scopes.is_empty() {
        return Ok(None);
    }
    let mut configured = BTreeSet::new();
    for raw in &entry.scopes {
        configured.insert(super::parse_scope(raw)?);
    }
    Ok(Some(configured))
}

fn scope_is_allowed(
    scope: &mneme_core::ScopeId,
    allowed: &Option<BTreeSet<mneme_core::ScopeId>>,
) -> bool {
    match allowed {
        Some(set) => set.contains(scope),
        None => true,
    }
}

pub(super) fn collect_document_metadata(
    workspace: &mneme_store::Workspace,
    scope: Option<&mneme_core::ScopeId>,
    max_items: u32,
) -> (Vec<mneme_store::DocumentMetadata>, bool) {
    let cap = bounded_usize(max_items, MAX_DOCS_PER_VAULT, MAX_DOCS_PER_VAULT);
    let mut out = Vec::new();
    let mut query = mneme_store::DocumentQuery {
        scope: scope.cloned(),
        path: None,
        after: None,
        limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
    };
    let mut truncated = false;
    loop {
        let Ok(page) = workspace.query_documents(&query) else {
            break;
        };
        for item in page.items {
            if out.len() >= cap {
                truncated = true;
                return (out, truncated);
            }
            out.push(item);
        }
        if !page.has_more {
            break;
        }
        query.after = page.next_after;
    }
    (out, truncated)
}

pub(super) fn collect_entity_metadata(
    workspace: &mneme_store::Workspace,
    scope: Option<&mneme_core::ScopeId>,
    max_items: u32,
) -> (Vec<mneme_store::EntityMetadata>, bool) {
    let cap = bounded_usize(max_items, MAX_ENTITIES_PER_VAULT, MAX_ENTITIES_PER_VAULT);
    let mut out = Vec::new();
    let mut query = mneme_store::EntityQuery {
        scope: scope.cloned(),
        entity_type: None,
        external_id: None,
        after: None,
        limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
    };
    let mut truncated = false;
    loop {
        let Ok(page) = workspace.query_entities(&query) else {
            break;
        };
        for item in page.items {
            if out.len() >= cap {
                truncated = true;
                return (out, truncated);
            }
            out.push(item);
        }
        if !page.has_more {
            break;
        }
        query.after = page.next_after;
    }
    (out, truncated)
}

pub(super) fn collect_relation_metadata(
    workspace: &mneme_store::Workspace,
    scope: Option<&mneme_core::ScopeId>,
    max_items: u32,
) -> (Vec<mneme_store::RelationMetadata>, bool) {
    let cap = bounded_usize(max_items, MAX_RELATIONS_PER_VAULT, MAX_RELATIONS_PER_VAULT);
    let mut out = Vec::new();
    let mut query = mneme_store::RelationQuery {
        scope: scope.cloned(),
        relation_type: None,
        from_id: None,
        to_id: None,
        after: None,
        limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
    };
    let mut truncated = false;
    loop {
        let Ok(page) = workspace.query_relations(&query) else {
            break;
        };
        for item in page.items {
            if out.len() >= cap {
                truncated = true;
                return (out, truncated);
            }
            out.push(item);
        }
        if !page.has_more {
            break;
        }
        query.after = page.next_after;
    }
    (out, truncated)
}

fn ranked_terms(terms: &BTreeMap<String, u32>, limit: usize) -> Vec<String> {
    let mut pairs: Vec<(&String, u32)> = terms.iter().map(|(k, v)| (k, *v)).collect();
    pairs.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(right.0)));
    pairs
        .into_iter()
        .take(limit)
        .map(|(term, _)| term.clone())
        .collect()
}

fn normalize_label(raw: &str) -> String {
    raw.trim().to_ascii_lowercase()
}

fn push_bounded(list: &mut Vec<String>, item: String, max_len: usize) {
    if list.len() < max_len && !list.iter().any(|existing| existing == &item) {
        list.push(item);
    }
}
