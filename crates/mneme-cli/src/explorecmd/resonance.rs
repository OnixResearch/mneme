//! Federated Cross-Vault Resonance Rail (`mneme explore resonance`).
//!
//! Opens all configured Vault Atlas peers strictly read-only simultaneously,
//! extracts salient keywords, title tokens, entity labels, and external IDs
//! from a target document (or free-text query), and ranks cross-vault document
//! and entity resonances deterministically.

use serde::Serialize;

use super::atlas::{AtlasVaultConfig, load_atlas_config};
use super::{
    DEFAULT_LIMIT, ExploreError, MAX_DOCUMENTS_PER_VAULT, MAX_ENTITIES_PER_VAULT,
    MAX_RELATIONS_PER_VAULT, MIN_MENTION_LEN, count_u64, extract_external_identifiers,
    extract_snippet, find_word_boundary_match, is_stop_word, limit_usize, lookup_current_record,
    merge_weighted_terms, normalize_label, normalized_path, open_read_only, parse_record_id,
    parse_scope_id, query_documents_bounded, query_entities_bounded, query_relations_bounded,
    read_document_text, resolve_document_binding, round4, term_frequencies,
};

const BM25_K1: f64 = 1.2;
const BM25_B: f64 = 0.75;
const MAX_TARGET_SALIENT_TERMS: usize = 32;
const MAX_SNIPPET_CHARS: usize = 220;
const EXTERNAL_ID_BOOST: f64 = 4.5;
const EXTERNAL_ID_CAP: f64 = 13.5;
const SHARED_ENTITY_BOOST: f64 = 3.0;
const SHARED_ENTITY_CAP: f64 = 12.0;
const UNLINKED_MENTION_BOOST: f64 = 2.75;
const ENTITY_EXACT_EXT_ID_BOOST: f64 = 5.0;
const ENTITY_EXACT_LABEL_BOOST: f64 = 4.0;
const ENTITY_TARGET_MENTION_BOOST: f64 = 3.2;

/// CLI arguments for `mneme explore resonance`.
#[derive(Clone, Debug, clap::Args)]
pub struct ResonanceArgs {
    /// Source vault directory (required when using `--document`, optional with `--query`).
    #[arg(long, value_name = "DIR")]
    pub root: Option<std::path::PathBuf>,
    /// Target committed document RecordId (32-hex) or logical path inside `--root`.
    #[arg(long, value_name = "DOC_ID_OR_PATH")]
    pub document: Option<String>,
    /// Free-text query to resonate across configured vaults (alternative to `--document`).
    #[arg(long, value_name = "TEXT")]
    pub query: Option<String>,
    /// Optional scope filter (`class:local`) applied to target lookup and peer scanning.
    #[arg(long, value_name = "SCOPE")]
    pub scope: Option<String>,
    /// Explicit path to a Vault Atlas JSON file (defaults to `~/.config/mneme/vaults.json`).
    #[arg(long, value_name = "PATH")]
    pub atlas: Option<std::path::PathBuf>,
    /// Override or add a named peer vault as `<NAME=PATH>`. Repeat as needed.
    #[arg(long = "vault", value_name = "NAME=PATH")]
    pub vaults: Vec<String>,
    /// Maximum number of ranked resonance items to return.
    #[arg(long, default_value_t = DEFAULT_LIMIT)]
    pub limit: u32,
}

/// Summary of the resolved target document or query.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetSummary {
    pub mode: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vault: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    pub salient_terms: Vec<String>,
    pub external_ids: Vec<String>,
    pub entities: Vec<String>,
}

/// One peer vault scanned during a federated resonance pass.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScannedVault {
    pub name: String,
    pub path: String,
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_revision: Option<String>,
    pub documents_scanned: u64,
    pub entities_scanned: u64,
}

/// One ranked cross-vault resonance candidate (document or entity).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResonanceHit {
    pub vault: String,
    pub scope: String,
    pub kind: &'static str,
    pub record_id: String,
    pub path: Option<String>,
    pub title: String,
    pub score: f64,
    pub reasons: Vec<String>,
    pub shared_entities: Vec<String>,
    pub snippet: String,
}

/// Top-level JSON report returned by [`run_resonance`].
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResonanceReport {
    pub target: TargetSummary,
    pub vaults_scanned: Vec<ScannedVault>,
    pub resonances: Vec<ResonanceHit>,
}

struct ExtractedTarget {
    summary: TargetSummary,
    source_root: Option<std::path::PathBuf>,
    target_doc_id: Option<mneme_core::RecordId>,
    terms: std::collections::BTreeMap<String, u32>,
    external_ids: std::collections::BTreeSet<String>,
    entity_labels: std::collections::BTreeMap<String, String>,
    raw_lower_text: String,
}

struct OpenedPeer {
    config: AtlasVaultConfig,
    workspace: mneme_store::Workspace,
    head_revision: String,
}

struct PeerDocument {
    vault: String,
    scope: String,
    record_id: String,
    path: Option<String>,
    title: String,
    text: String,
    lower_text: String,
    terms: std::collections::BTreeMap<String, u32>,
    title_terms: std::collections::BTreeSet<String>,
    doc_len: usize,
    external_ids: std::collections::BTreeSet<String>,
    bound_entity_label: Option<(String, String)>,
}

struct PeerEntity {
    vault: String,
    scope: String,
    record_id: String,
    entity_type: String,
    label: String,
    normalized_label: String,
    external_id: Option<String>,
    terms: std::collections::BTreeMap<String, u32>,
    doc_len: usize,
}

struct CorpusStats {
    doc_count: usize,
    avg_doc_len: f64,
    doc_freq: std::collections::BTreeMap<String, usize>,
}

/// Execute `mneme explore resonance` and return deterministic JSON.
pub fn run_resonance(args: ResonanceArgs) -> Result<serde_json::Value, ExploreError> {
    let report = compute_resonance(&args)?;
    serde_json::to_value(report).map_err(|error| ExploreError::Message(error.to_string()))
}

/// Compute the typed Federated Cross-Vault Resonance report strictly read-only.
pub fn compute_resonance(args: &ResonanceArgs) -> Result<ResonanceReport, ExploreError> {
    let scope_filter = args.scope.as_deref().map(parse_scope_id).transpose()?;
    let target = extract_target(args, scope_filter.as_ref())?;
    let loaded = load_atlas_config(args.atlas.as_deref(), &args.vaults)?;

    // Build peer vault list; in document mode exclude the source vault itself so
    // results reflect true cross-vault resonance across peer vaults.
    let mut peer_configs = select_peer_configs(&loaded.vaults, &target, args);

    // Open all peer vaults strictly read-only simultaneously before collecting
    // candidates and scoring.
    let mut opened_peers: Vec<OpenedPeer> = Vec::with_capacity(peer_configs.len());
    let mut unavailable_scans: Vec<ScannedVault> = Vec::new();
    for config in peer_configs.drain(..) {
        match open_read_only(&config.path) {
            Ok(workspace) => match workspace.current_revision() {
                Ok(revision) => opened_peers.push(OpenedPeer {
                    config,
                    workspace,
                    head_revision: revision.to_hex(),
                }),
                Err(error) => unavailable_scans.push(unavailable_scan(&config, error.to_string())),
            },
            Err(error) => unavailable_scans.push(unavailable_scan(&config, error.to_string())),
        }
    }

    let mut peer_docs: Vec<PeerDocument> = Vec::new();
    let mut peer_entities: Vec<PeerEntity> = Vec::new();
    let mut vaults_scanned: Vec<ScannedVault> = unavailable_scans;

    for peer in &opened_peers {
        let (docs, entities) = collect_peer_items(peer, scope_filter.as_ref(), &target);
        vaults_scanned.push(ScannedVault {
            name: peer.config.name.clone(),
            path: peer.config.path.display().to_string(),
            status: "available",
            error: None,
            head_revision: Some(peer.head_revision.clone()),
            documents_scanned: count_u64(docs.len()),
            entities_scanned: count_u64(entities.len()),
        });
        peer_docs.extend(docs);
        peer_entities.extend(entities);
    }

    vaults_scanned.sort_by(|left, right| left.name.cmp(&right.name));

    let corpus = build_corpus_stats(&target, &peer_docs, &peer_entities);
    let mut hits = Vec::new();

    // Index peer entities per vault for unlinked mention matching inside peer docs.
    let entities_by_vault = group_peer_entities_by_vault(&peer_entities);

    for doc in &peer_docs {
        let vault_entities = entities_by_vault
            .get(&doc.vault)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if let Some(hit) = score_peer_document(&target, doc, vault_entities, &corpus) {
            hits.push(hit);
        }
    }

    for entity in &peer_entities {
        if let Some(hit) = score_peer_entity(&target, entity, &corpus) {
            hits.push(hit);
        }
    }

    hits.sort_by(|left, right| {
        right
            .score
            .total_cmp(&left.score)
            .then_with(|| left.vault.cmp(&right.vault))
            .then_with(|| left.record_id.cmp(&right.record_id))
    });
    let max_results = limit_usize(args.limit);
    hits.truncate(max_results);

    Ok(ResonanceReport {
        target: target.summary,
        vaults_scanned,
        resonances: hits,
    })
}

fn select_peer_configs(
    atlas_vaults: &[AtlasVaultConfig],
    target: &ExtractedTarget,
    args: &ResonanceArgs,
) -> Vec<AtlasVaultConfig> {
    let mut configs = Vec::new();
    let mut seen_paths = std::collections::BTreeSet::<std::path::PathBuf>::new();

    for entry in atlas_vaults {
        let canonical = normalized_path(&entry.path);
        if let Some(source_root) = target.source_root.as_ref()
            && canonical == *source_root
        {
            continue;
        }
        if seen_paths.insert(canonical) {
            configs.push(entry.clone());
        }
    }

    // In query mode, if the caller also supplied `--root` and it was not already
    // present in the atlas, include it as a scanned vault.
    if target.source_root.is_none()
        && let Some(root) = args.root.as_ref()
    {
        let canonical = normalized_path(root);
        if seen_paths.insert(canonical) {
            configs.push(AtlasVaultConfig {
                name: root
                    .file_name()
                    .and_then(|value| value.to_str())
                    .filter(|value| !value.is_empty())
                    .unwrap_or("root")
                    .to_owned(),
                path: root.clone(),
                scopes: Vec::new(),
                role: Some("primary".to_owned()),
            });
        }
    }

    configs
}

fn unavailable_scan(config: &AtlasVaultConfig, error: String) -> ScannedVault {
    ScannedVault {
        name: config.name.clone(),
        path: config.path.display().to_string(),
        status: "unavailable",
        error: Some(error),
        head_revision: None,
        documents_scanned: 0,
        entities_scanned: 0,
    }
}

fn extract_target(
    args: &ResonanceArgs,
    scope_filter: Option<&mneme_core::ScopeId>,
) -> Result<ExtractedTarget, ExploreError> {
    match (&args.document, &args.query) {
        (Some(doc_spec), None) => {
            let root = args.root.as_deref().ok_or_else(|| {
                ExploreError::Message("--document requires --root <DIR>".to_owned())
            })?;
            extract_document_target(root, doc_spec, scope_filter)
        }
        (None, Some(query_text)) => extract_query_target(query_text, scope_filter),
        (Some(_), Some(_)) => Err(ExploreError::Message(
            "provide either --document or --query, not both".to_owned(),
        )),
        (None, None) => Err(ExploreError::Message(
            "resonance requires either --root <DIR> --document <DOC_ID_OR_PATH> or --query <TEXT>"
                .to_owned(),
        )),
    }
}

fn extract_document_target(
    root: &std::path::Path,
    doc_spec: &str,
    scope_filter: Option<&mneme_core::ScopeId>,
) -> Result<ExtractedTarget, ExploreError> {
    let workspace = open_read_only(root)?;
    let docs = query_documents_bounded(&workspace, scope_filter, MAX_DOCUMENTS_PER_VAULT)?;
    let target_doc = resolve_target_document(&docs, doc_spec)?;
    let text = read_document_text(&workspace, &target_doc).unwrap_or_default();
    let lower_text = format!(
        "{}\n{}",
        target_doc.title.to_ascii_lowercase(),
        text.to_ascii_lowercase()
    );

    let scope_entities =
        query_entities_bounded(&workspace, Some(&target_doc.scope), MAX_ENTITIES_PER_VAULT)?;
    let scope_relations =
        query_relations_bounded(&workspace, Some(&target_doc.scope), MAX_RELATIONS_PER_VAULT)?;

    let mut by_external_id = std::collections::BTreeMap::new();
    let mut by_id = std::collections::BTreeMap::new();
    for entity in &scope_entities {
        if let Some(ext) = entity
            .external_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            by_external_id
                .entry(ext.to_owned())
                .or_insert(entity.record_id);
        }
        by_id.insert(entity.record_id, entity);
    }

    let doc_record = lookup_current_record(&workspace, target_doc.record_id);
    let bound_entity_id =
        resolve_document_binding(&target_doc, doc_record.as_ref(), &text, &by_external_id);

    let mut entity_labels = std::collections::BTreeMap::<String, String>::new();
    let mut external_ids = extract_external_identifiers(&format!("{}\n{}", target_doc.title, text));

    // Add bound entity and directly connected entities.
    let mut connected_ids = std::collections::BTreeSet::new();
    connected_ids.insert(target_doc.record_id);
    if let Some(bound_id) = bound_entity_id {
        connected_ids.insert(bound_id);
    }
    for relation in &scope_relations {
        if let (Some(from_id), Some(to_id)) = (relation.from_id, relation.to_id) {
            if connected_ids.contains(&from_id) {
                connected_ids.insert(to_id);
            } else if connected_ids.contains(&to_id) {
                connected_ids.insert(from_id);
            }
        }
    }

    for entity in &scope_entities {
        if is_proxy_entity_type(&entity.entity_type) {
            continue;
        }
        let norm = normalize_label(&entity.label);
        let is_connected = connected_ids.contains(&entity.record_id);
        let is_mentioned = norm.len() >= MIN_MENTION_LEN
            && !is_stop_word(&norm)
            && find_word_boundary_match(&lower_text, &norm).is_some();
        if is_connected || is_mentioned {
            if norm.len() >= MIN_MENTION_LEN && !is_stop_word(&norm) {
                entity_labels
                    .entry(norm)
                    .or_insert_with(|| entity.label.clone());
            }
            if let Some(ext) = usable_external_id(entity.external_id.as_deref()) {
                external_ids.insert(ext);
            }
        }
    }

    let mut terms = term_frequencies(&text);
    let title_terms = term_frequencies(&target_doc.title);
    merge_weighted_terms(&mut terms, &title_terms, 2);
    for label in entity_labels.values() {
        let label_terms = term_frequencies(label);
        merge_weighted_terms(&mut terms, &label_terms, 1);
    }

    let salient_terms = top_terms(&terms, MAX_TARGET_SALIENT_TERMS);
    let entities_list: Vec<String> = entity_labels.values().cloned().collect();
    let external_ids_list: Vec<String> = external_ids.iter().cloned().collect();

    Ok(ExtractedTarget {
        summary: TargetSummary {
            mode: "document",
            vault: Some(root.display().to_string()),
            scope: Some(target_doc.scope.to_string()),
            record_id: Some(target_doc.record_id.to_hex()),
            path: target_doc.path.clone(),
            title: Some(target_doc.title),
            query: None,
            salient_terms,
            external_ids: external_ids_list,
            entities: entities_list,
        },
        source_root: Some(normalized_path(root)),
        target_doc_id: Some(target_doc.record_id),
        terms,
        external_ids,
        entity_labels,
        raw_lower_text: lower_text,
    })
}

fn extract_query_target(
    query_text: &str,
    scope_filter: Option<&mneme_core::ScopeId>,
) -> Result<ExtractedTarget, ExploreError> {
    let trimmed = query_text.trim();
    if trimmed.is_empty() {
        return Err(ExploreError::Message(
            "--query text must not be empty".to_owned(),
        ));
    }
    let terms = term_frequencies(trimmed);
    let external_ids = extract_external_identifiers(trimmed);
    let salient_terms = top_terms(&terms, MAX_TARGET_SALIENT_TERMS);
    let lower = trimmed.to_ascii_lowercase();
    let mut entity_labels = std::collections::BTreeMap::new();
    let normalized_query = normalize_label(trimmed);
    if normalized_query.len() >= MIN_MENTION_LEN && !is_stop_word(&normalized_query) {
        entity_labels.insert(normalized_query, trimmed.to_owned());
    }

    Ok(ExtractedTarget {
        summary: TargetSummary {
            mode: "query",
            vault: None,
            scope: scope_filter.map(|scope| scope.to_string()),
            record_id: None,
            path: None,
            title: None,
            query: Some(trimmed.to_owned()),
            salient_terms,
            external_ids: external_ids.iter().cloned().collect(),
            entities: Vec::new(),
        },
        source_root: None,
        target_doc_id: None,
        terms,
        external_ids,
        entity_labels,
        raw_lower_text: lower,
    })
}

fn resolve_target_document(
    docs: &[mneme_store::DocumentMetadata],
    spec: &str,
) -> Result<mneme_store::DocumentMetadata, ExploreError> {
    let trimmed = spec.trim();
    if let Ok(record_id) = parse_record_id(trimmed) {
        if let Some(found) = docs.iter().find(|doc| doc.record_id == record_id) {
            return Ok(found.clone());
        }
        return Err(ExploreError::Message(format!(
            "document {trimmed} was not found"
        )));
    }

    let normalized = trimmed.trim_start_matches("./");
    if let Some(found) = docs.iter().find(|doc| {
        doc.path
            .as_deref()
            .is_some_and(|path| path == trimmed || path.trim_start_matches("./") == normalized)
    }) {
        return Ok(found.clone());
    }

    let lower = trimmed.to_ascii_lowercase();
    let title_matches: Vec<&mneme_store::DocumentMetadata> = docs
        .iter()
        .filter(|doc| doc.title.to_ascii_lowercase() == lower)
        .collect();
    if title_matches.len() == 1 {
        return Ok(title_matches[0].clone());
    }
    Err(ExploreError::Message(format!(
        "document {trimmed:?} was not found by id, path, or unique title"
    )))
}

fn collect_peer_items(
    peer: &OpenedPeer,
    cli_scope: Option<&mneme_core::ScopeId>,
    target: &ExtractedTarget,
) -> (Vec<PeerDocument>, Vec<PeerEntity>) {
    let allowed_scopes = resolve_allowed_scopes(&peer.config, cli_scope);

    let raw_entities = query_entities_bounded(&peer.workspace, cli_scope, MAX_ENTITIES_PER_VAULT)
        .unwrap_or_default();
    let raw_docs = query_documents_bounded(&peer.workspace, cli_scope, MAX_DOCUMENTS_PER_VAULT)
        .unwrap_or_default();

    let mut by_external_id = std::collections::BTreeMap::new();
    let mut entity_label_by_id = std::collections::BTreeMap::new();
    let mut entities = Vec::new();

    for entity in raw_entities {
        if !scope_matches(&entity.scope, allowed_scopes.as_ref()) {
            continue;
        }
        if let Some(ext) = entity
            .external_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            by_external_id
                .entry(ext.to_owned())
                .or_insert(entity.record_id);
        }
        let norm_label = normalize_label(&entity.label);
        entity_label_by_id.insert(entity.record_id, (norm_label.clone(), entity.label.clone()));

        if is_proxy_entity_type(&entity.entity_type) {
            continue;
        }
        let mut terms = term_frequencies(&entity.label);
        let type_terms = term_frequencies(&entity.entity_type);
        merge_weighted_terms(&mut terms, &type_terms, 1);
        let doc_len: usize = terms.values().map(|&count| count as usize).sum();
        entities.push(PeerEntity {
            vault: peer.config.name.clone(),
            scope: entity.scope.to_string(),
            record_id: entity.record_id.to_hex(),
            entity_type: entity.entity_type,
            label: entity.label,
            normalized_label: norm_label,
            external_id: usable_external_id(entity.external_id.as_deref()),
            terms,
            doc_len,
        });
    }

    let mut docs = Vec::new();
    for doc in raw_docs {
        if !scope_matches(&doc.scope, allowed_scopes.as_ref()) {
            continue;
        }
        if target.target_doc_id == Some(doc.record_id)
            && target
                .source_root
                .as_ref()
                .is_some_and(|root| *root == normalized_path(&peer.config.path))
        {
            continue;
        }
        let text = read_document_text(&peer.workspace, &doc).unwrap_or_default();
        let lower_text = format!(
            "{}\n{}",
            doc.title.to_ascii_lowercase(),
            text.to_ascii_lowercase()
        );
        let title_tf = term_frequencies(&doc.title);
        let title_terms: std::collections::BTreeSet<String> = title_tf.keys().cloned().collect();
        let mut terms = term_frequencies(&text);
        merge_weighted_terms(&mut terms, &title_tf, 2);
        let doc_len: usize = terms.values().map(|&count| count as usize).sum();

        let doc_record = lookup_current_record(&peer.workspace, doc.record_id);
        let bound_id = resolve_document_binding(&doc, doc_record.as_ref(), &text, &by_external_id);
        let bound_entity_label = bound_id.and_then(|id| entity_label_by_id.get(&id).cloned());
        let mut external_ids = extract_external_identifiers(&format!("{}\n{}", doc.title, text));
        if let Some(bound_id) = bound_id
            && let Some(bound_entity) = entities
                .iter()
                .find(|entry| entry.record_id == bound_id.to_hex())
            && let Some(ext) = bound_entity.external_id.as_ref()
        {
            external_ids.insert(ext.clone());
        }

        docs.push(PeerDocument {
            vault: peer.config.name.clone(),
            scope: doc.scope.to_string(),
            record_id: doc.record_id.to_hex(),
            path: doc.path,
            title: doc.title,
            text,
            lower_text,
            terms,
            title_terms,
            doc_len,
            external_ids,
            bound_entity_label,
        });
    }

    (docs, entities)
}

fn resolve_allowed_scopes(
    config: &AtlasVaultConfig,
    cli_scope: Option<&mneme_core::ScopeId>,
) -> Option<std::collections::BTreeSet<String>> {
    if let Some(scope) = cli_scope {
        return Some(std::collections::BTreeSet::from([scope.to_string()]));
    }
    if config.scopes.is_empty() {
        return None;
    }
    Some(config.scopes.iter().cloned().collect())
}

fn scope_matches(
    scope: &mneme_core::ScopeId,
    allowed: Option<&std::collections::BTreeSet<String>>,
) -> bool {
    match allowed {
        Some(set) => set.contains(&scope.to_string()),
        None => true,
    }
}

fn build_corpus_stats(
    target: &ExtractedTarget,
    docs: &[PeerDocument],
    entities: &[PeerEntity],
) -> CorpusStats {
    let mut doc_freq = std::collections::BTreeMap::<String, usize>::new();
    let mut total_len: usize = 0;
    let mut doc_count: usize = 0;

    if !target.terms.is_empty() {
        doc_count = doc_count.saturating_add(1);
        let target_len: usize = target.terms.values().map(|&count| count as usize).sum();
        total_len = total_len.saturating_add(target_len);
        for term in target.terms.keys() {
            let entry = doc_freq.entry(term.clone()).or_insert(0);
            *entry = entry.saturating_add(1);
        }
    }

    for doc in docs {
        doc_count = doc_count.saturating_add(1);
        total_len = total_len.saturating_add(doc.doc_len);
        for term in doc.terms.keys() {
            let entry = doc_freq.entry(term.clone()).or_insert(0);
            *entry = entry.saturating_add(1);
        }
    }

    for entity in entities {
        doc_count = doc_count.saturating_add(1);
        total_len = total_len.saturating_add(entity.doc_len);
        for term in entity.terms.keys() {
            let entry = doc_freq.entry(term.clone()).or_insert(0);
            *entry = entry.saturating_add(1);
        }
    }

    let avg_doc_len = if doc_count == 0 {
        1.0
    } else {
        (total_len as f64 / doc_count as f64).max(1.0)
    };

    CorpusStats {
        doc_count: doc_count.max(1),
        avg_doc_len,
        doc_freq,
    }
}

fn bm25_score(
    query_terms: &std::collections::BTreeMap<String, u32>,
    candidate_terms: &std::collections::BTreeMap<String, u32>,
    title_terms: Option<&std::collections::BTreeSet<String>>,
    candidate_len: usize,
    corpus: &CorpusStats,
) -> (f64, Vec<(f64, String)>) {
    let n = corpus.doc_count as f64;
    let dl = candidate_len.max(1) as f64;
    let mut total = 0.0;
    let mut matched = Vec::new();

    for (term, &q_tf) in query_terms {
        let Some(&tf_raw) = candidate_terms.get(term) else {
            continue;
        };
        if tf_raw == 0 {
            continue;
        }
        let df = corpus.doc_freq.get(term).copied().unwrap_or(1) as f64;
        let idf = ((n - df + 0.5) / (df + 0.5) + 1.0).ln().max(0.15);
        let tf = tf_raw as f64;
        let denom = tf + BM25_K1 * (1.0 - BM25_B + BM25_B * (dl / corpus.avg_doc_len));
        let query_weight = 1.0 + (q_tf as f64).ln();
        let title_boost = if title_terms.is_some_and(|set| set.contains(term)) {
            1.35
        } else {
            1.0
        };
        let contrib = idf * ((tf * (BM25_K1 + 1.0)) / denom) * query_weight * title_boost;
        total += contrib;
        matched.push((contrib, term.clone()));
    }

    matched.sort_by(|left, right| {
        right
            .0
            .total_cmp(&left.0)
            .then_with(|| left.1.cmp(&right.1))
    });
    (total, matched)
}

fn score_peer_document(
    target: &ExtractedTarget,
    doc: &PeerDocument,
    vault_entities: &[&PeerEntity],
    corpus: &CorpusStats,
) -> Option<ResonanceHit> {
    let mut score = 0.0;
    let mut reasons = Vec::new();
    let mut shared_entities = std::collections::BTreeSet::<String>::new();
    let mut focus_offset: Option<usize> = None;

    // 1. Exact external-ID bridge overlap (arXiv, DOI, GitHub repo, entity external-id).
    let shared_ids: Vec<&String> = target
        .external_ids
        .intersection(&doc.external_ids)
        .collect();
    if !shared_ids.is_empty() {
        let boost = (shared_ids.len() as f64 * EXTERNAL_ID_BOOST).min(EXTERNAL_ID_CAP);
        score += boost;
        for id in shared_ids.iter().take(4) {
            reasons.push(format!("shared identifier: {id}"));
            if focus_offset.is_none() {
                focus_offset = find_identifier_offset(&doc.text, id);
            }
        }
    }

    // 2. Entity label & unlinked mention bridge matching.
    let mut entity_boost = 0.0;
    for (norm, display) in &target.entity_labels {
        if let Some((bound_norm, _)) = doc.bound_entity_label.as_ref()
            && bound_norm == norm
        {
            shared_entities.insert(display.clone());
            entity_boost += SHARED_ENTITY_BOOST;
            reasons.push(format!("shared bound entity: {display}"));
            continue;
        }
        if let Some(offset) = find_word_boundary_match(&doc.lower_text, norm) {
            shared_entities.insert(display.clone());
            entity_boost += UNLINKED_MENTION_BOOST;
            reasons.push(format!("unlinked entity mention: {display}"));
            if focus_offset.is_none() {
                focus_offset = offset.checked_sub(doc.title.len().saturating_add(1));
            }
        }
    }

    // Also detect peer vault entities mentioned in BOTH the peer document and the target!
    for peer_entity in vault_entities {
        if peer_entity.normalized_label.len() < MIN_MENTION_LEN
            || is_stop_word(&peer_entity.normalized_label)
            || shared_entities.contains(&peer_entity.label)
        {
            continue;
        }
        let in_target =
            find_word_boundary_match(&target.raw_lower_text, &peer_entity.normalized_label)
                .is_some();
        if !in_target {
            continue;
        }
        if let Some(offset) =
            find_word_boundary_match(&doc.lower_text, &peer_entity.normalized_label)
        {
            shared_entities.insert(peer_entity.label.clone());
            entity_boost += UNLINKED_MENTION_BOOST;
            reasons.push(format!("shared peer entity: {}", peer_entity.label));
            if focus_offset.is_none() {
                focus_offset = offset.checked_sub(doc.title.len().saturating_add(1));
            }
        }
    }
    score += entity_boost.min(SHARED_ENTITY_CAP);

    // 3. Bounded BM25-style lexical overlap.
    let (lex_score, matched_terms) = bm25_score(
        &target.terms,
        &doc.terms,
        Some(&doc.title_terms),
        doc.doc_len,
        corpus,
    );
    if lex_score > 0.0 && !matched_terms.is_empty() {
        score += lex_score;
        let preview_terms: Vec<&str> = matched_terms
            .iter()
            .take(5)
            .map(|(_, term)| term.as_str())
            .collect();
        reasons.push(format!(
            "lexical match: {} (bm25={:.2})",
            preview_terms.join(", "),
            lex_score
        ));
        if focus_offset.is_none()
            && let Some((_, top_term)) = matched_terms.first()
        {
            focus_offset = doc.text.to_ascii_lowercase().find(top_term.as_str());
        }
    }

    if score <= 0.0 {
        return None;
    }

    Some(ResonanceHit {
        vault: doc.vault.clone(),
        scope: doc.scope.clone(),
        kind: "document",
        record_id: doc.record_id.clone(),
        path: doc.path.clone(),
        title: doc.title.clone(),
        score: round4(score),
        reasons,
        shared_entities: shared_entities.into_iter().collect(),
        snippet: extract_snippet(&doc.text, focus_offset, MAX_SNIPPET_CHARS),
    })
}

fn score_peer_entity(
    target: &ExtractedTarget,
    entity: &PeerEntity,
    corpus: &CorpusStats,
) -> Option<ResonanceHit> {
    let mut score = 0.0;
    let mut reasons = Vec::new();
    let mut shared_entities = std::collections::BTreeSet::<String>::new();

    // 1. Exact external-ID match.
    if let Some(ext) = entity.external_id.as_ref()
        && target.external_ids.contains(ext)
    {
        score += ENTITY_EXACT_EXT_ID_BOOST;
        shared_entities.insert(entity.label.clone());
        reasons.push(format!("exact external-id bridge: {ext}"));
    }

    // 2. Exact entity label match with target entities.
    if target.entity_labels.contains_key(&entity.normalized_label) {
        score += ENTITY_EXACT_LABEL_BOOST;
        shared_entities.insert(entity.label.clone());
        reasons.push(format!("matching entity label: {}", entity.label));
    } else if entity.normalized_label.len() >= MIN_MENTION_LEN
        && !is_stop_word(&entity.normalized_label)
        && find_word_boundary_match(&target.raw_lower_text, &entity.normalized_label).is_some()
    {
        score += ENTITY_TARGET_MENTION_BOOST;
        shared_entities.insert(entity.label.clone());
        reasons.push(format!("unlinked mention in target: {}", entity.label));
    }

    // 3. Lexical BM25-style match on entity label terms.
    let (lex_score, matched_terms) =
        bm25_score(&target.terms, &entity.terms, None, entity.doc_len, corpus);
    if lex_score > 0.0 && !matched_terms.is_empty() {
        score += lex_score * 0.85;
        let preview_terms: Vec<&str> = matched_terms
            .iter()
            .take(4)
            .map(|(_, term)| term.as_str())
            .collect();
        reasons.push(format!("entity term overlap: {}", preview_terms.join(", ")));
    }

    if score <= 0.0 {
        return None;
    }

    let snippet = match entity.external_id.as_deref() {
        Some(ext) => format!(
            "{} ({}, external-id: {ext})",
            entity.label, entity.entity_type
        ),
        None => format!("{} ({})", entity.label, entity.entity_type),
    };

    Some(ResonanceHit {
        vault: entity.vault.clone(),
        scope: entity.scope.clone(),
        kind: "entity",
        record_id: entity.record_id.clone(),
        path: None,
        title: entity.label.clone(),
        score: round4(score),
        reasons,
        shared_entities: shared_entities.into_iter().collect(),
        snippet,
    })
}

fn group_peer_entities_by_vault<'a>(
    entities: &'a [PeerEntity],
) -> std::collections::BTreeMap<String, Vec<&'a PeerEntity>> {
    let mut grouped = std::collections::BTreeMap::<String, Vec<&'a PeerEntity>>::new();
    for entity in entities {
        grouped
            .entry(entity.vault.clone())
            .or_default()
            .push(entity);
    }
    grouped
}

fn find_identifier_offset(text: &str, identifier: &str) -> Option<usize> {
    let lower = text.to_ascii_lowercase();
    let needle = identifier
        .strip_prefix("arXiv:")
        .or_else(|| identifier.strip_prefix("doi:"))
        .unwrap_or(identifier)
        .to_ascii_lowercase();
    lower.find(&needle)
}

fn is_proxy_entity_type(entity_type: &str) -> bool {
    matches!(entity_type, "external_document" | "external_entity")
}

fn usable_external_id(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() || trimmed.starts_with("document:") || trimmed.starts_with("mneme-vault:")
    {
        return None;
    }
    Some(trimmed.to_owned())
}

fn top_terms(terms: &std::collections::BTreeMap<String, u32>, max_terms: usize) -> Vec<String> {
    let mut pairs: Vec<(u32, &str)> = terms
        .iter()
        .map(|(term, &count)| (count, term.as_str()))
        .collect();
    pairs.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(right.1)));
    pairs
        .into_iter()
        .take(max_terms)
        .map(|(_, term)| term.to_owned())
        .collect()
}
