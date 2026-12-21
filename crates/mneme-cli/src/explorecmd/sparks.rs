//! Automatic Spark & Link Discovery, Swanson ABC Structural-Hole Bridges,
//! IDF-Weighted Tension-Resolution Bridges, Delta-Only Spark Inbox, and
//! Vault-Materializing Triage (`mneme explore sparks ...`).
//!
//! Strictly preserves Mneme's epistemic boundaries:
//! - Scanning vaults is strictly read-only; triage state and optional AsciiDoc
//!   inbox files live outside vault custody (`$XDG_STATE_HOME/mneme/`).
//! - Dismissed sparks are suppressed until the vault revision advances,
//!   enabling deterministic reinstatement when new evidence arrives.
//! - `triage accept --workspace <ROOT>` explicitly commits an accepted
//!   `spark_bridge` relation (and cross-vault stub when needed) into the vault.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::Digest as _;

use super::frontier::{
    FrontierArgs, NearBridgeSpark, PeerDocLite, PeerSnapshot, SparkEndpoint, TensionHotspot,
    compute_frontier, insert_stronger_spark,
};
use super::{DEFAULT_LIMIT, ExploreError, is_stop_word, parse_scope_id, round4, store_error};

const STATE_SCHEMA: &str = "mneme.sparks-state.v1";
const DEFAULT_COOLDOWN_HOURS: u64 = 72;
const MAX_SWANSON_MEDIATOR_DEGREE: usize = 24;
const MAX_SWANSON_NEIGHBORS_PAIR: usize = 16;
const MAX_SWANSON_SPARKS: usize = 64;
const MAX_TENSION_SPARKS: usize = 32;
const MAX_TENSION_PER_PEER_VAULT: usize = 2;
const MAX_TENSION_PEER_DF_RATIO: f64 = 0.15;
const MIN_TENSION_TERM_IDF: f64 = 1.6;
const MAX_STATE_ENTRIES: usize = 4096;
const MAX_SPARK_SCAN_LIMIT: u32 = 64;
const DEFAULT_MAX_PER_KEY: u32 = 2;
const MAX_PER_KEY_CEILING: u32 = 16;

/// High-frequency boilerplate words excluded from tension-bridge matching.
const TENSION_BOILERPLATE: &[&str] = &[
    "agent",
    "agents",
    "benchmark",
    "check",
    "cluster",
    "code",
    "final",
    "model",
    "note",
    "notes",
    "repo",
    "report",
    "result",
    "results",
    "run",
    "spark",
    "sparks",
    "status",
    "summary",
    "test",
    "tests",
    "verdict",
    "wave",
];

/// Top-level `mneme explore sparks` subcommands.
#[derive(Debug, clap::Subcommand)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum SparksCommand {
    /// Scan a vault (and Vault Atlas peers) for net-new sparks, filtering seen/triaged items.
    Scan(SparksScanArgs),
    /// Triage one spark (`accept`, `defer`, or `dismiss`) and optionally commit accepted links.
    Triage(SparksTriageArgs),
    /// Inspect persisted spark triage and inbox counters.
    Status(SparksStatusArgs),
}

/// CLI options for `mneme explore sparks scan`.
#[derive(Clone, Debug, clap::Args)]
pub struct SparksScanArgs {
    /// Primary workspace root directory to inspect strictly read-only.
    pub root: PathBuf,
    /// Optional scope filter (`class:local`).
    #[arg(long, value_name = "SCOPE")]
    pub scope: Option<String>,
    /// Explicit path to a Vault Atlas JSON file.
    #[arg(long, value_name = "PATH")]
    pub atlas: Option<PathBuf>,
    /// Override or add a named peer vault as `<NAME=PATH>`.
    #[arg(long = "vault", value_name = "NAME=PATH")]
    pub vaults: Vec<String>,
    /// Maximum net-new sparks surfaced per scan (capped at 64).
    #[arg(long, default_value_t = DEFAULT_LIMIT)]
    pub limit: u32,
    /// Maximum sparks emitted per `(kind, bridge_key)` to enforce inbox diversity (default 2).
    #[arg(long, default_value_t = DEFAULT_MAX_PER_KEY)]
    pub max_per_key: u32,
    /// Optional code-graph vault (e.g. `.runtime/dogfood-vault`) to merge Platonic bug-contagion and theory<->code sparks.
    #[arg(long, value_name = "PATH")]
    pub code_vault: Option<PathBuf>,
    /// Path to persistent spark triage/seen JSON state.
    #[arg(long, value_name = "PATH")]
    pub state_file: Option<PathBuf>,
    /// Optional path to write/update a living AsciiDoc Spark Inbox file.
    #[arg(long, value_name = "PATH")]
    pub inbox_adoc: Option<PathBuf>,
    /// Include previously seen (untriaged) sparks instead of delta-only net-new sparks.
    #[arg(long)]
    pub include_seen: bool,
    /// Record surfaced sparks into the persistent seen-set after scanning.
    #[arg(long)]
    pub record_seen: bool,
    /// Optional RFC 3339 evaluation timestamp for deterministic belief/cooldown checks.
    #[arg(long, value_name = "RFC3339")]
    pub at: Option<String>,
}

/// Triage decision recorded for a spark ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum TriageDecision {
    Accept,
    Defer,
    Dismiss,
}

/// CLI options for `mneme explore sparks triage`.
#[derive(Clone, Debug, clap::Args)]
pub struct SparksTriageArgs {
    /// Decision to record (`accept`, `defer`, or `dismiss`).
    #[arg(value_enum)]
    pub decision: TriageDecision,
    /// Stable spark identifier (`spk_...`) emitted by `mneme explore sparks scan`.
    pub spark_id: String,
    /// Path to persistent spark triage/seen JSON state.
    #[arg(long, value_name = "PATH")]
    pub state_file: Option<PathBuf>,
    /// Cooldown window in hours when decision is `defer` (default 72h).
    #[arg(long, default_value_t = DEFAULT_COOLDOWN_HOURS)]
    pub cooldown_hours: u64,
    /// Optional rationale note stored alongside the triage record.
    #[arg(long)]
    pub note: Option<String>,
    /// Optional workspace root: when `decision == accept`, commits the accepted link into this vault.
    #[arg(long, value_name = "ROOT")]
    pub workspace: Option<PathBuf>,
    /// Actor name recorded when committing an accepted link into `--workspace`.
    #[arg(long, default_value = "spark-triage")]
    pub actor: String,
}

/// CLI options for `mneme explore sparks status`.
#[derive(Clone, Debug, clap::Args)]
pub struct SparksStatusArgs {
    /// Path to persistent spark triage/seen JSON state.
    #[arg(long, value_name = "PATH")]
    pub state_file: Option<PathBuf>,
}

/// Persisted triage state for one spark ID.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SparkTriageEntry {
    pub spark_id: String,
    pub status: String,
    pub vault_revision: String,
    pub bridge_key: String,
    pub kind: String,
    pub left_label: String,
    pub right_label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub left_vault: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub left_scope: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub left_record_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub right_vault: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub right_scope: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub right_record_id: String,
    pub updated_epoch_secs: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub defer_until_epoch_secs: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Persisted spark inbox & triage state file (`mneme.sparks-state.v1`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SparksStateFile {
    pub schema: String,
    pub last_vault_revision: Option<String>,
    pub entries: BTreeMap<String, SparkTriageEntry>,
}

impl Default for SparksStateFile {
    fn default() -> Self {
        Self {
            schema: STATE_SCHEMA.to_owned(),
            last_vault_revision: None,
            entries: BTreeMap::new(),
        }
    }
}

/// One surfaced spark annotated with its deterministic `spark_id` and novelty flag.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SurfacedSpark {
    pub spark_id: String,
    pub is_new: bool,
    pub kind: String,
    pub bridge_key: String,
    pub score: f64,
    pub left: SparkEndpoint,
    pub right: SparkEndpoint,
    pub reason: String,
}

/// Structured JSON report returned by `mneme explore sparks scan`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SparksScanReport {
    pub vault: String,
    pub revision: String,
    pub state_file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inbox_adoc: Option<String>,
    pub total_candidates: usize,
    pub suppressed_count: usize,
    pub new_count: usize,
    pub sparks: Vec<SurfacedSpark>,
    pub tension_hotspot_count: usize,
    pub unbound_gold_count: usize,
}

fn sha256_bytes_16(material: &str) -> [u8; 16] {
    let digest = sha2::Sha256::digest(material.as_bytes());
    let mut out = [0u8; 16];
    out.copy_from_slice(&digest[..16]);
    out
}

/// Compute a stable, order-independent deterministic spark ID (`spk_<16hex>`).
#[must_use]
pub fn deterministic_spark_id(spark: &NearBridgeSpark) -> String {
    let left_key = format!(
        "{}:{}:{}",
        spark.left.vault, spark.left.scope, spark.left.record_id
    );
    let right_key = format!(
        "{}:{}:{}",
        spark.right.vault, spark.right.scope, spark.right.record_id
    );
    let (a, b) = if left_key <= right_key {
        (left_key, right_key)
    } else {
        (right_key, left_key)
    };
    let material = format!(
        "mneme.spark.v1|{}|{}|{}|{}",
        spark.kind, spark.bridge_key, a, b
    );
    let digest = sha2::Sha256::digest(material.as_bytes());
    let mut prefix = String::with_capacity(16);
    for byte in digest.iter().take(8) {
        let _ = std::fmt::Write::write_fmt(&mut prefix, format_args!("{byte:02x}"));
    }
    format!("spk_{prefix}")
}

fn build_entity_adjacency(
    entity_by_id: &BTreeMap<mneme_core::RecordId, &mneme_store::EntityMetadata>,
    relations: &[mneme_store::RelationMetadata],
) -> BTreeMap<mneme_core::RecordId, BTreeSet<mneme_core::RecordId>> {
    let mut adj = BTreeMap::<mneme_core::RecordId, BTreeSet<mneme_core::RecordId>>::new();
    for rel in relations {
        if let (Some(from_id), Some(to_id)) = (rel.from_id, rel.to_id)
            && from_id != to_id
            && entity_by_id.contains_key(&from_id)
            && entity_by_id.contains_key(&to_id)
        {
            adj.entry(from_id).or_default().insert(to_id);
            adj.entry(to_id).or_default().insert(from_id);
        }
    }
    adj
}

fn make_swanson_spark(
    vault_name: &str,
    mediator: &mneme_store::EntityMetadata,
    degree: usize,
    left: &mneme_store::EntityMetadata,
    right: &mneme_store::EntityMetadata,
) -> (String, NearBridgeSpark) {
    let base_score = if left.scope != right.scope { 5.2 } else { 3.6 };
    let score = round4(base_score + 1.0 / (degree as f64).sqrt());
    let dedup_key = format!(
        "swanson-abc:{}:{}:{}",
        mediator.record_id.to_hex(),
        left.record_id.to_hex(),
        right.record_id.to_hex()
    );
    let spark = NearBridgeSpark {
        kind: "swanson_abc_bridge",
        bridge_key: mediator.label.clone(),
        score,
        left: SparkEndpoint {
            vault: vault_name.to_owned(),
            scope: left.scope.to_string(),
            record_id: left.record_id.to_hex(),
            label: left.label.clone(),
        },
        right: SparkEndpoint {
            vault: vault_name.to_owned(),
            scope: right.scope.to_string(),
            record_id: right.record_id.to_hex(),
            label: right.label.clone(),
        },
        reason: format!(
            "2-hop structural hole via mediator '{}' (degree {degree}); no direct link yet",
            mediator.label
        ),
    };
    (dedup_key, spark)
}

/// Collect Swanson ABC (2-hop structural-hole) sparks `A -- B -- C` where `A`
/// and `C` lack a direct link and share a bounded-degree mediator `B`.
pub(super) fn collect_swanson_abc_sparks(
    vault_name: &str,
    scope_filter: Option<&mneme_core::ScopeId>,
    entities: &[mneme_store::EntityMetadata],
    relations: &[mneme_store::RelationMetadata],
    linked_pairs: &BTreeSet<(mneme_core::RecordId, mneme_core::RecordId)>,
    out: &mut BTreeMap<String, NearBridgeSpark>,
) {
    let entity_by_id: BTreeMap<mneme_core::RecordId, &mneme_store::EntityMetadata> = entities
        .iter()
        .map(|entity| (entity.record_id, entity))
        .collect();
    let adj = build_entity_adjacency(&entity_by_id, relations);
    let mut emitted = 0usize;
    for (mediator_id, neighbors) in &adj {
        if neighbors.len() < 2 || neighbors.len() > MAX_SWANSON_MEDIATOR_DEGREE {
            continue;
        }
        let Some(mediator) = entity_by_id.get(mediator_id) else {
            continue;
        };
        let list: Vec<mneme_core::RecordId> = neighbors
            .iter()
            .copied()
            .take(MAX_SWANSON_NEIGHBORS_PAIR)
            .collect();
        for (idx, left_id) in list.iter().enumerate() {
            let Some(left) = entity_by_id.get(left_id) else {
                continue;
            };
            for right_id in list.iter().skip(idx.saturating_add(1)) {
                if emitted >= MAX_SWANSON_SPARKS {
                    return;
                }
                if linked_pairs.contains(&(*left_id, *right_id)) {
                    continue;
                }
                let Some(right) = entity_by_id.get(right_id) else {
                    continue;
                };
                if scope_filter.is_some_and(|scope| &left.scope != scope && &right.scope != scope) {
                    continue;
                }
                let (key, spark) =
                    make_swanson_spark(vault_name, mediator, neighbors.len(), left, right);
                insert_stronger_spark(out, key, spark);
                emitted = emitted.saturating_add(1);
            }
        }
    }
}

fn is_tension_boilerplate(token: &str) -> bool {
    TENSION_BOILERPLATE.binary_search(&token).is_ok()
}

fn tension_tokens(hotspot: &TensionHotspot) -> BTreeSet<String> {
    let mut tokens = BTreeSet::new();
    let label = hotspot.subject_label.as_deref().unwrap_or(&hotspot.subject);
    for raw in [label, hotspot.predicate.as_str()] {
        for piece in raw.split(|ch: char| !ch.is_ascii_alphanumeric()) {
            let lowered = piece.to_ascii_lowercase();
            if lowered.len() >= 4
                && !lowered.chars().all(|c| c.is_ascii_digit())
                && !is_stop_word(&lowered)
                && !is_tension_boilerplate(&lowered)
            {
                tokens.insert(lowered);
            }
        }
    }
    tokens
}

fn peer_term_idf_table(peers: &[PeerSnapshot]) -> (BTreeMap<String, usize>, f64) {
    let mut df = BTreeMap::<String, usize>::new();
    let mut total_docs = 0usize;
    for peer in peers {
        total_docs = total_docs.saturating_add(peer.docs.len());
        for doc in &peer.docs {
            for term in doc.terms.keys() {
                let entry = df.entry(term.clone()).or_insert(0);
                *entry = entry.saturating_add(1);
            }
        }
    }
    (df, total_docs.max(1) as f64)
}

fn rare_matched_terms(
    tokens: &BTreeSet<String>,
    peer_doc: &PeerDocLite,
    df: &BTreeMap<String, usize>,
    total_docs: f64,
) -> Vec<(f64, String)> {
    let mut matched = Vec::new();
    for token in tokens {
        if !peer_doc.terms.contains_key(token.as_str()) {
            continue;
        }
        let doc_freq = df.get(token.as_str()).copied().unwrap_or(1) as f64;
        if total_docs >= 10.0 && (doc_freq / total_docs) > MAX_TENSION_PEER_DF_RATIO {
            continue;
        }
        let idf = ((total_docs + 1.0) / (doc_freq + 1.0)).ln() + 1.0;
        if idf >= MIN_TENSION_TERM_IDF {
            matched.push((idf, token.clone()));
        }
    }
    matched.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    matched.truncate(4);
    matched
}

struct TensionBridgeSpec<'a> {
    vault_name: &'a str,
    hotspot: &'a TensionHotspot,
    subject_label: &'a str,
    peer_name: &'a str,
    score: f64,
    bridge_key: String,
    peer_doc: &'a PeerDocLite,
}

fn insert_tension_bridge(spec: TensionBridgeSpec<'_>, out: &mut BTreeMap<String, NearBridgeSpark>) {
    let TensionBridgeSpec {
        vault_name,
        hotspot,
        subject_label,
        peer_name,
        score,
        bridge_key,
        peer_doc,
    } = spec;
    let dedup_key = format!(
        "tension-bridge:{}:{}:{}",
        hotspot.record_id,
        peer_name,
        peer_doc.record_id.to_hex()
    );
    insert_stronger_spark(
        out,
        dedup_key,
        NearBridgeSpark {
            kind: "tension_bridge",
            bridge_key: bridge_key.clone(),
            score,
            left: SparkEndpoint {
                vault: vault_name.to_owned(),
                scope: hotspot.scope.clone(),
                record_id: hotspot.record_id.clone(),
                label: format!("{subject_label} [{}]", hotspot.predicate),
            },
            right: SparkEndpoint {
                vault: peer_name.to_owned(),
                scope: peer_doc.scope.to_string(),
                record_id: peer_doc.record_id.to_hex(),
                label: peer_doc.title.clone(),
            },
            reason: format!(
                "peer vault '{peer_name}' matches open tension ({}) on rare terms [{bridge_key}]",
                hotspot.argumentation_status
            ),
        },
    );
}

/// Collect IDF-filtered cross-vault tension-resolution bridges matching open
/// tension hotspots against peer-vault documents in the Vault Atlas.
pub(super) fn collect_tension_bridge_sparks(
    vault_name: &str,
    hotspots: &[TensionHotspot],
    peers: &[PeerSnapshot],
    out: &mut BTreeMap<String, NearBridgeSpark>,
) {
    let (df, total_docs) = peer_term_idf_table(peers);
    let mut emitted = 0usize;
    for hotspot in hotspots {
        let tokens = tension_tokens(hotspot);
        if tokens.len() < 2 {
            continue;
        }
        let subject_label = hotspot
            .subject_label
            .clone()
            .unwrap_or_else(|| hotspot.subject.clone());
        for peer in peers {
            let mut ranked: Vec<(f64, String, &PeerDocLite)> = peer
                .docs
                .iter()
                .filter_map(|peer_doc| {
                    let matched = rare_matched_terms(&tokens, peer_doc, &df, total_docs);
                    if matched.len() < 2 {
                        return None;
                    }
                    let idf_sum: f64 = matched.iter().map(|(w, _)| *w).sum();
                    let bridge_key = matched
                        .iter()
                        .map(|(_, t)| t.as_str())
                        .collect::<Vec<_>>()
                        .join("+");
                    let score = round4(3.0 + (idf_sum * 0.45).min(2.6) + hotspot.score.min(0.6));
                    Some((score, bridge_key, peer_doc))
                })
                .collect();
            ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            for (score, bridge_key, peer_doc) in ranked.into_iter().take(MAX_TENSION_PER_PEER_VAULT)
            {
                if emitted >= MAX_TENSION_SPARKS {
                    return;
                }
                insert_tension_bridge(
                    TensionBridgeSpec {
                        vault_name,
                        hotspot,
                        subject_label: &subject_label,
                        peer_name: &peer.name,
                        score,
                        bridge_key,
                        peer_doc,
                    },
                    out,
                );
                emitted = emitted.saturating_add(1);
            }
        }
    }
}

/// Dispatch `mneme explore sparks <scan|triage|status>`.
pub fn run_sparks(command: SparksCommand) -> Result<serde_json::Value, ExploreError> {
    match command {
        SparksCommand::Scan(args) => run_sparks_scan(args),
        SparksCommand::Triage(args) => run_sparks_triage(args),
        SparksCommand::Status(args) => run_sparks_status(args),
    }
}

fn default_state_path() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_STATE_HOME")
        && !xdg.trim().is_empty()
    {
        return PathBuf::from(xdg).join("mneme").join("sparks-state.json");
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_owned());
    PathBuf::from(home)
        .join(".local")
        .join("state")
        .join("mneme")
        .join("sparks-state.json")
}

fn load_state(path: &Path) -> Result<SparksStateFile, ExploreError> {
    if !path.is_file() {
        return Ok(SparksStateFile::default());
    }
    let raw = std::fs::read_to_string(path)
        .map_err(|err| ExploreError::Message(format!("failed to read sparks state: {err}")))?;
    serde_json::from_str(&raw)
        .map_err(|err| ExploreError::Message(format!("invalid sparks state JSON: {err}")))
}

fn save_state(path: &Path, state: &SparksStateFile) -> Result<(), ExploreError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| {
            ExploreError::Message(format!("failed to create sparks state directory: {err}"))
        })?;
    }
    let bytes = serde_json::to_vec_pretty(state)
        .map_err(|err| ExploreError::Message(format!("failed to serialize sparks state: {err}")))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes).map_err(|err| {
        ExploreError::Message(format!("failed to write temp sparks state: {err}"))
    })?;
    std::fs::rename(&tmp, path)
        .map_err(|err| ExploreError::Message(format!("failed to persist sparks state: {err}")))?;
    Ok(())
}

fn now_epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |dur| dur.as_secs())
}

fn should_suppress(
    entry: &SparkTriageEntry,
    current_revision: &str,
    now_secs: u64,
    include_seen: bool,
) -> bool {
    match entry.status.as_str() {
        "accepted" => true,
        "dismissed" => entry.vault_revision == current_revision,
        "deferred" => entry
            .defer_until_epoch_secs
            .is_some_and(|until| now_secs < until),
        "seen" => !include_seen,
        _ => false,
    }
}

fn collect_platonic_sparks(
    code_vault: &Path,
    atlas: Option<&Path>,
    limit: usize,
) -> Vec<NearBridgeSpark> {
    let Ok(report) = super::platonic::analyze_platonic(code_vault, None, atlas, 1.0, limit) else {
        return Vec::new();
    };
    let vault_name = code_vault
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("code-vault")
        .to_owned();
    let mut out = Vec::new();
    for bug in report.bug_contagion_sparks {
        out.push(NearBridgeSpark {
            kind: "platonic_bug_contagion",
            bridge_key: bug.link_kind.clone(),
            score: if bug.cross_repo { 6.2 } else { 5.1 },
            left: SparkEndpoint {
                vault: vault_name.clone(),
                scope: bug.failing_unit.repo,
                record_id: bug.failing_unit.record_id,
                label: format!("{} ({})", bug.failing_unit.symbol, bug.failing_unit.path),
            },
            right: SparkEndpoint {
                vault: vault_name.clone(),
                scope: bug.sibling_unit.repo,
                record_id: bug.sibling_unit.record_id,
                label: format!("{} ({})", bug.sibling_unit.symbol, bug.sibling_unit.path),
            },
            reason: format!(
                "structural sibling contagion risk ({}) via {}",
                bug.failure_signals.join(", "),
                bug.link_context
            ),
        });
    }
    for res in report.theory_code_resonance {
        let key = if res.matched_terms.is_empty() {
            res.cluster_kind.clone()
        } else {
            res.matched_terms.join("+")
        };
        out.push(NearBridgeSpark {
            kind: "platonic_theory_code",
            bridge_key: key,
            score: round4(4.8 + res.score.min(1.6)),
            left: SparkEndpoint {
                vault: vault_name.clone(),
                scope: res.cluster_kind,
                record_id: res.cluster_id,
                label: res.cluster_label,
            },
            right: SparkEndpoint {
                vault: res.peer_vault.clone(),
                scope: res.peer_scope,
                record_id: res.peer_record_id,
                label: res.peer_title,
            },
            reason: format!(
                "theory<->code homology with peer vault '{}': {}",
                res.peer_vault, res.snippet
            ),
        });
    }
    out
}

fn filter_delta_sparks(
    candidates: &[NearBridgeSpark],
    current_revision: &str,
    state: &SparksStateFile,
    now_secs: u64,
    include_seen: bool,
    limit: usize,
    max_per_key: usize,
) -> (Vec<SurfacedSpark>, usize) {
    let mut surfaced = Vec::new();
    let mut suppressed = 0usize;
    let mut key_counts = BTreeMap::<(&str, &str), usize>::new();
    for spark in candidates {
        let spark_id = deterministic_spark_id(spark);
        let existing = state.entries.get(&spark_id);
        if let Some(entry) = existing
            && should_suppress(entry, current_revision, now_secs, include_seen)
        {
            suppressed = suppressed.saturating_add(1);
            continue;
        }
        let count_entry = key_counts
            .entry((spark.kind, spark.bridge_key.as_str()))
            .or_insert(0);
        if *count_entry >= max_per_key {
            continue;
        }
        *count_entry = count_entry.saturating_add(1);
        let is_new = existing.is_none_or(|entry| entry.status != "seen");
        surfaced.push(SurfacedSpark {
            spark_id,
            is_new,
            kind: spark.kind.to_owned(),
            bridge_key: spark.bridge_key.clone(),
            score: spark.score,
            left: spark.left.clone(),
            right: spark.right.clone(),
            reason: spark.reason.clone(),
        });
        if surfaced.len() >= limit {
            break;
        }
    }
    (surfaced, suppressed)
}

fn render_inbox_adoc(report: &SparksScanReport) -> String {
    let mut out = String::new();
    out.push_str("= Mneme Spark Inbox\n");
    out.push_str(":toc: preamble\n\n");
    out.push_str(&format!(
        "Vault:: `{}`\nRevision:: `{}`\nNet-new sparks:: {} (suppressed: {}, open tensions: {}, unbound gold: {})\n\n",
        report.vault,
        report.revision,
        report.new_count,
        report.suppressed_count,
        report.tension_hotspot_count,
        report.unbound_gold_count,
    ));
    if report.sparks.is_empty() {
        out.push_str("_No net-new sparks pending triage._\n");
        return out;
    }
    for spark in &report.sparks {
        out.push_str(&format!(
            "== [{}] {} (`{}`)\n\n",
            spark.kind, spark.bridge_key, spark.spark_id
        ));
        out.push_str(&format!(
            "* *Score:* {:.2}\n* *Left:* `{}/{}` — {}\n* *Right:* `{}/{}` — {}\n* *Why:* {}\n* *Triage:* `mneme explore sparks triage accept {} --workspace {}` | `defer {}` | `dismiss {}`\n\n",
            spark.score,
            spark.left.vault,
            spark.left.scope,
            spark.left.label,
            spark.right.vault,
            spark.right.scope,
            spark.right.label,
            spark.reason,
            spark.spark_id,
            report.vault,
            spark.spark_id,
            spark.spark_id,
        ));
    }
    out
}

fn write_inbox_adoc(path: &Path, report: &SparksScanReport) -> Result<(), ExploreError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| {
            ExploreError::Message(format!("failed to create inbox directory: {err}"))
        })?;
    }
    let tmp = path.with_extension("adoc.tmp");
    std::fs::write(&tmp, render_inbox_adoc(report))
        .map_err(|err| ExploreError::Message(format!("failed to write inbox file: {err}")))?;
    std::fs::rename(&tmp, path)
        .map_err(|err| ExploreError::Message(format!("failed to finalize inbox file: {err}")))?;
    Ok(())
}

fn entry_from_surfaced(
    spark: &SurfacedSpark,
    vault_revision: &str,
    now_secs: u64,
) -> SparkTriageEntry {
    SparkTriageEntry {
        spark_id: spark.spark_id.clone(),
        status: "seen".to_owned(),
        vault_revision: vault_revision.to_owned(),
        bridge_key: spark.bridge_key.clone(),
        kind: spark.kind.clone(),
        left_label: spark.left.label.clone(),
        right_label: spark.right.label.clone(),
        left_vault: spark.left.vault.clone(),
        left_scope: spark.left.scope.clone(),
        left_record_id: spark.left.record_id.clone(),
        right_vault: spark.right.vault.clone(),
        right_scope: spark.right.scope.clone(),
        right_record_id: spark.right.record_id.clone(),
        updated_epoch_secs: now_secs,
        defer_until_epoch_secs: None,
        note: None,
    }
}

fn run_sparks_scan(args: SparksScanArgs) -> Result<serde_json::Value, ExploreError> {
    let limit = args.limit.clamp(1, MAX_SPARK_SCAN_LIMIT) as usize;
    let max_per_key = args.max_per_key.clamp(1, MAX_PER_KEY_CEILING) as usize;
    let frontier_limit = args.limit.saturating_mul(6).clamp(32, 192);
    let frontier_args = FrontierArgs {
        root: args.root.clone(),
        scope: args.scope.clone(),
        atlas: args.atlas.clone(),
        vaults: args.vaults.clone(),
        limit: frontier_limit,
        at: args.at.clone(),
    };
    let frontier = compute_frontier(&frontier_args)?;
    let mut all_candidates = frontier.near_bridge_sparks.clone();
    if let Some(code_vault) = args.code_vault.as_deref() {
        all_candidates.extend(collect_platonic_sparks(
            code_vault,
            args.atlas.as_deref(),
            limit.saturating_mul(2),
        ));
        all_candidates.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.bridge_key.cmp(&b.bridge_key))
                .then_with(|| a.left.record_id.cmp(&b.left.record_id))
        });
    }
    let state_path = args.state_file.unwrap_or_else(default_state_path);
    let mut state = load_state(&state_path)?;
    let now_secs = now_epoch_secs();

    let (sparks, suppressed_count) = filter_delta_sparks(
        &all_candidates,
        &frontier.revision,
        &state,
        now_secs,
        args.include_seen,
        limit,
        max_per_key,
    );
    let new_count = sparks.iter().filter(|s| s.is_new).count();

    if args.record_seen {
        state.last_vault_revision = Some(frontier.revision.clone());
        for spark in &sparks {
            if state.entries.len() >= MAX_STATE_ENTRIES
                && !state.entries.contains_key(&spark.spark_id)
            {
                break;
            }
            state
                .entries
                .entry(spark.spark_id.clone())
                .or_insert_with(|| entry_from_surfaced(spark, &frontier.revision, now_secs));
        }
        save_state(&state_path, &state)?;
    }

    let report = SparksScanReport {
        vault: frontier.vault,
        revision: frontier.revision,
        state_file: state_path.display().to_string(),
        inbox_adoc: args.inbox_adoc.as_ref().map(|p| p.display().to_string()),
        total_candidates: all_candidates.len(),
        suppressed_count,
        new_count,
        sparks,
        tension_hotspot_count: frontier.tension_hotspots.len(),
        unbound_gold_count: frontier.unbound_gold.len(),
    };
    if let Some(inbox_path) = args.inbox_adoc.as_deref() {
        write_inbox_adoc(inbox_path, &report)?;
    }
    serde_json::to_value(report).map_err(|err| ExploreError::Message(err.to_string()))
}

fn build_stub_entity_draft(
    entity_id: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
    locator: &str,
    label: &str,
) -> mneme_store::RecordDraft {
    let rev =
        mneme_core::RevisionId::from_bytes(sha256_bytes_16(&format!("spark-stub-rev:{locator}:1")));
    let props = mneme_core::Value::symbol_dictionary([(
        mneme_core::Symbol::from("external-id"),
        mneme_core::Value::string(locator.to_owned()),
    )]);
    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol("external_document".to_owned()),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(label.to_owned()),
        ),
        (mneme_core::Symbol::from("properties"), props),
    ]);
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: entity_id,
        revision_id: rev,
        predecessor: None,
        scope: scope.clone(),
        payload,
    }
}

fn build_accepted_spark_relation(
    entry: &SparkTriageEntry,
    scope: &mneme_core::ScopeId,
    from_ref: mneme_core::Reference,
    to_ref: mneme_core::Reference,
    actor: &str,
) -> mneme_store::RecordDraft {
    let rel_id = mneme_core::RecordId::from_bytes(sha256_bytes_16(&format!(
        "spark-accept-rel:{}",
        entry.spark_id
    )));
    let rel_rev = mneme_core::RevisionId::from_bytes(sha256_bytes_16(&format!(
        "spark-accept-rel-rev:{}:1",
        entry.spark_id
    )));
    let props = mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("status"),
            mneme_core::Value::symbol("accepted".to_owned()),
        ),
        (
            mneme_core::Symbol::from("spark-id"),
            mneme_core::Value::string(entry.spark_id.clone()),
        ),
        (
            mneme_core::Symbol::from("spark-kind"),
            mneme_core::Value::string(entry.kind.clone()),
        ),
        (
            mneme_core::Symbol::from("bridge-key"),
            mneme_core::Value::string(entry.bridge_key.clone()),
        ),
        (
            mneme_core::Symbol::from("accepted-by"),
            mneme_core::Value::string(actor.to_owned()),
        ),
    ]);
    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("relation-type"),
            mneme_core::Value::symbol("spark_bridge".to_owned()),
        ),
        (mneme_core::Symbol::from("from"), from_ref.to_value()),
        (mneme_core::Symbol::from("to"), to_ref.to_value()),
        (mneme_core::Symbol::from("properties"), props),
    ]);
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Relation,
        record_id: rel_id,
        revision_id: rel_rev,
        predecessor: None,
        scope: scope.clone(),
        payload,
    }
}

fn materialize_accepted_spark(
    root: &Path,
    entry: &SparkTriageEntry,
    actor: &str,
) -> Result<serde_json::Value, ExploreError> {
    if entry.left_record_id.is_empty() || entry.right_record_id.is_empty() {
        return Err(ExploreError::Message(
            "spark entry lacks endpoint metadata; run `mneme explore sparks scan --record-seen` first"
                .to_owned(),
        ));
    }
    let scope = parse_scope_id(&entry.left_scope)?;
    let from_id = mneme_core::RecordId::from_hex(&entry.left_record_id)
        .map_err(|err| ExploreError::Message(format!("invalid left record id: {err}")))?;
    let mut workspace = mneme_store::Workspace::open(root, mneme_store::WorkspaceConfig::default())
        .map_err(store_error)?;
    let base_rev = workspace.current_revision().map_err(store_error)?;
    let from_kind = workspace
        .current_record(from_id)
        .map_err(store_error)?
        .map_or(mneme_core::RecordKind::Entity, |rec| rec.kind);

    let mut drafts = Vec::new();
    let cross_vault = entry.left_vault != entry.right_vault;
    let to_ref = if cross_vault {
        let locator = format!(
            "mneme-vault:{}:{}",
            entry.right_scope, entry.right_record_id
        );
        let stub_id =
            mneme_core::RecordId::from_bytes(sha256_bytes_16(&format!("spark-stub:{locator}")));
        if workspace
            .current_record(stub_id)
            .map_err(store_error)?
            .is_none()
        {
            let label = format!("[{}] {}", entry.right_vault, entry.right_label);
            drafts.push(build_stub_entity_draft(stub_id, &scope, &locator, &label));
        }
        mneme_core::Reference::local(stub_id, mneme_core::RecordKind::Entity)
    } else {
        let right_id = mneme_core::RecordId::from_hex(&entry.right_record_id)
            .map_err(|err| ExploreError::Message(format!("invalid right record id: {err}")))?;
        let to_kind = workspace
            .current_record(right_id)
            .map_err(store_error)?
            .map_or(mneme_core::RecordKind::Entity, |rec| rec.kind);
        mneme_core::Reference::local(right_id, to_kind)
    };

    let rel_draft = build_accepted_spark_relation(
        entry,
        &scope,
        mneme_core::Reference::local(from_id, from_kind),
        to_ref,
        actor,
    );
    let rel_id = rel_draft.record_id;
    let already_exists = workspace
        .current_record(rel_id)
        .map_err(store_error)?
        .is_some();
    if already_exists {
        return Ok(serde_json::json!({
            "committed": false,
            "alreadyExists": true,
            "relationId": rel_id.to_hex(),
            "revision": base_rev.to_hex(),
        }));
    }
    drafts.push(rel_draft);
    let idempotency = format!("spark-accept:{}", entry.spark_id);
    let commit = workspace
        .commit(mneme_store::CommitCommand {
            base: base_rev,
            actor: actor.to_owned(),
            scope,
            idempotency_key: idempotency,
            records: drafts,
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(store_error)?;
    Ok(serde_json::json!({
        "committed": true,
        "alreadyExists": false,
        "relationId": rel_id.to_hex(),
        "revision": commit.revision.to_hex(),
    }))
}

fn run_sparks_triage(args: SparksTriageArgs) -> Result<serde_json::Value, ExploreError> {
    if !args.spark_id.starts_with("spk_") || args.spark_id.len() < 8 {
        return Err(ExploreError::Message(format!(
            "invalid spark ID '{}'; expected `spk_<hex>` from `mneme explore sparks scan`",
            args.spark_id
        )));
    }
    let state_path = args.state_file.unwrap_or_else(default_state_path);
    let mut state = load_state(&state_path)?;
    let now_secs = now_epoch_secs();
    let (status_label, defer_until) = match args.decision {
        TriageDecision::Accept => ("accepted", None),
        TriageDecision::Dismiss => ("dismissed", None),
        TriageDecision::Defer => (
            "deferred",
            Some(now_secs.saturating_add(args.cooldown_hours.saturating_mul(3600))),
        ),
    };
    let rev = state
        .last_vault_revision
        .clone()
        .unwrap_or_else(|| "unknown".to_owned());
    let entry = state
        .entries
        .entry(args.spark_id.clone())
        .or_insert_with(|| SparkTriageEntry {
            spark_id: args.spark_id.clone(),
            status: status_label.to_owned(),
            vault_revision: rev.clone(),
            bridge_key: String::new(),
            kind: String::new(),
            left_label: String::new(),
            right_label: String::new(),
            left_vault: String::new(),
            left_scope: String::new(),
            left_record_id: String::new(),
            right_vault: String::new(),
            right_scope: String::new(),
            right_record_id: String::new(),
            updated_epoch_secs: now_secs,
            defer_until_epoch_secs: defer_until,
            note: args.note.clone(),
        });
    entry.status = status_label.to_owned();
    entry.updated_epoch_secs = now_secs;
    entry.defer_until_epoch_secs = defer_until;
    if args.note.is_some() {
        entry.note = args.note.clone();
    }
    let updated = entry.clone();
    let materialized = if args.decision == TriageDecision::Accept
        && let Some(ws_root) = args.workspace.as_deref()
    {
        Some(materialize_accepted_spark(ws_root, &updated, &args.actor)?)
    } else {
        None
    };
    save_state(&state_path, &state)?;
    Ok(serde_json::json!({
        "stateFile": state_path.display().to_string(),
        "triaged": updated,
        "materialized": materialized,
    }))
}

fn run_sparks_status(args: SparksStatusArgs) -> Result<serde_json::Value, ExploreError> {
    let state_path = args.state_file.unwrap_or_else(default_state_path);
    let state = load_state(&state_path)?;
    let mut seen = 0usize;
    let mut accepted = 0usize;
    let mut deferred = 0usize;
    let mut dismissed = 0usize;
    for entry in state.entries.values() {
        match entry.status.as_str() {
            "seen" => seen = seen.saturating_add(1),
            "accepted" => accepted = accepted.saturating_add(1),
            "deferred" => deferred = deferred.saturating_add(1),
            "dismissed" => dismissed = dismissed.saturating_add(1),
            _ => {}
        }
    }
    Ok(serde_json::json!({
        "schema": state.schema,
        "stateFile": state_path.display().to_string(),
        "lastVaultRevision": state.last_vault_revision,
        "totalEntries": state.entries.len(),
        "counts": {
            "seen": seen,
            "accepted": accepted,
            "deferred": deferred,
            "dismissed": dismissed,
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_spark(kind: &'static str, key: &str, left: &str, right: &str) -> NearBridgeSpark {
        NearBridgeSpark {
            kind,
            bridge_key: key.to_owned(),
            score: 5.5,
            left: SparkEndpoint {
                vault: "primary".to_owned(),
                scope: "project:a".to_owned(),
                record_id: left.to_owned(),
                label: format!("Left {left}"),
            },
            right: SparkEndpoint {
                vault: "peer".to_owned(),
                scope: "project:b".to_owned(),
                record_id: right.to_owned(),
                label: format!("Right {right}"),
            },
            reason: "test bridge".to_owned(),
        }
    }

    #[test]
    fn diversity_cap_prevents_single_bridge_key_monopoly() {
        let candidates = vec![
            sample_spark("cross_vault_identifier", "arXiv:1111", "a1", "b1"),
            sample_spark("cross_vault_identifier", "arXiv:1111", "a2", "b2"),
            sample_spark("cross_vault_identifier", "arXiv:1111", "a3", "b3"),
            sample_spark("cross_vault_identifier", "arXiv:2222", "a4", "b4"),
            sample_spark("platonic_theory_code", "semiring", "c1", "d1"),
        ];
        let state = SparksStateFile::default();
        let (surfaced, _) = filter_delta_sparks(&candidates, "rev-1", &state, 1000, false, 8, 2);
        let key1_count = surfaced
            .iter()
            .filter(|s| s.bridge_key == "arXiv:1111")
            .count();
        assert_eq!(key1_count, 2);
        assert_eq!(surfaced.len(), 4);
    }

    #[test]
    fn spark_id_is_symmetric_and_deterministic() {
        let s1 = sample_spark("cross_vault_term", "datalog", "aaa", "bbb");
        let mut s2 = s1.clone();
        std::mem::swap(&mut s2.left, &mut s2.right);
        assert_eq!(deterministic_spark_id(&s1), deterministic_spark_id(&s2));
        assert!(deterministic_spark_id(&s1).starts_with("spk_"));
    }

    #[test]
    fn dismiss_suppresses_at_same_revision_and_reinstates_on_new_revision() {
        let spark = sample_spark("swanson_abc_bridge", "mediator-x", "111", "222");
        let entry = SparkTriageEntry {
            spark_id: deterministic_spark_id(&spark),
            status: "dismissed".to_owned(),
            vault_revision: "rev-1".to_owned(),
            bridge_key: spark.bridge_key,
            kind: spark.kind.to_owned(),
            left_label: spark.left.label,
            right_label: spark.right.label,
            left_vault: "primary".to_owned(),
            left_scope: "project:a".to_owned(),
            left_record_id: "111".to_owned(),
            right_vault: "peer".to_owned(),
            right_scope: "project:b".to_owned(),
            right_record_id: "222".to_owned(),
            updated_epoch_secs: 1000,
            defer_until_epoch_secs: None,
            note: None,
        };
        assert!(should_suppress(&entry, "rev-1", 1010, false));
        assert!(!should_suppress(&entry, "rev-2", 1010, false));
    }

    #[test]
    fn defer_respects_cooldown_window_and_inbox_renders_triage_commands() {
        let spark = sample_spark("tension_bridge", "semiring+datalog", "111", "222");
        let id = deterministic_spark_id(&spark);
        let entry = SparkTriageEntry {
            spark_id: id.clone(),
            status: "deferred".to_owned(),
            vault_revision: "rev-1".to_owned(),
            bridge_key: spark.bridge_key.clone(),
            kind: spark.kind.to_owned(),
            left_label: spark.left.label.clone(),
            right_label: spark.right.label.clone(),
            left_vault: "primary".to_owned(),
            left_scope: "project:a".to_owned(),
            left_record_id: "111".to_owned(),
            right_vault: "peer".to_owned(),
            right_scope: "project:b".to_owned(),
            right_record_id: "222".to_owned(),
            updated_epoch_secs: 1000,
            defer_until_epoch_secs: Some(2000),
            note: None,
        };
        assert!(should_suppress(&entry, "rev-1", 1500, false));
        assert!(!should_suppress(&entry, "rev-1", 2500, false));

        let report = SparksScanReport {
            vault: "/tmp/v".to_owned(),
            revision: "rev-1".to_owned(),
            state_file: "/tmp/s.json".to_owned(),
            inbox_adoc: None,
            total_candidates: 1,
            suppressed_count: 0,
            new_count: 1,
            sparks: vec![SurfacedSpark {
                spark_id: id.clone(),
                is_new: true,
                kind: spark.kind.to_owned(),
                bridge_key: spark.bridge_key,
                score: spark.score,
                left: spark.left,
                right: spark.right,
                reason: spark.reason,
            }],
            tension_hotspot_count: 1,
            unbound_gold_count: 2,
        };
        let adoc = render_inbox_adoc(&report);
        assert!(adoc.contains(&format!(
            "mneme explore sparks triage accept {id} --workspace /tmp/v"
        )));
        assert!(adoc.contains("tension_bridge"));
    }

    #[test]
    fn tension_bridge_filters_generic_boilerplate_and_admits_rare_terms()
    -> Result<(), Box<dyn std::error::Error>> {
        let scope = parse_scope_id("user:bookmarks")?;
        let make_doc = |id: u8, title: &str, terms: &[&str]| PeerDocLite {
            record_id: mneme_core::RecordId::from_bytes([id; 16]),
            scope: scope.clone(),
            title: title.to_owned(),
            terms: terms.iter().map(|t| ((*t).to_owned(), 1u32)).collect(),
            external_ids: BTreeSet::new(),
        };
        let mut docs: Vec<PeerDocLite> = (1..=12)
            .map(|i| make_doc(i, "Generic Agent Note", &["agent", "final", "spark"]))
            .collect();
        docs.push(make_doc(
            99,
            "Provenance Semiring Contraction",
            &["hansson", "semiring", "contraction"],
        ));
        let peers = vec![PeerSnapshot {
            name: "x-bookmarks".to_owned(),
            entities: Vec::new(),
            docs,
        }];
        let hotspots = vec![
            TensionHotspot {
                record_id: "01".repeat(16),
                scope: "project:rsi".to_owned(),
                subject: "s1".to_owned(),
                subject_label: Some("Wave S3 Agent Spark".to_owned()),
                predicate: "final-verdict".to_owned(),
                lifecycle: "accepted".to_owned(),
                argumentation_status: "in".to_owned(),
                independent_supports: 1,
                shared_ancestry: false,
                defeater_count: 0,
                conflict_group_size: 1,
                score: 1.5,
                kinds: vec!["low_corroboration"],
                reasons: vec!["low corroboration".to_owned()],
            },
            TensionHotspot {
                record_id: "02".repeat(16),
                scope: "project:rsi".to_owned(),
                subject: "s2".to_owned(),
                subject_label: Some("Hansson Semiring Contraction".to_owned()),
                predicate: "soundness".to_owned(),
                lifecycle: "accepted".to_owned(),
                argumentation_status: "contested".to_owned(),
                independent_supports: 1,
                shared_ancestry: false,
                defeater_count: 1,
                conflict_group_size: 2,
                score: 2.0,
                kinds: vec!["disputed"],
                reasons: vec!["open defeater".to_owned()],
            },
        ];
        let mut out = BTreeMap::new();
        collect_tension_bridge_sparks("primary", &hotspots, &peers, &mut out);
        assert_eq!(out.len(), 1, "boilerplate tension should be filtered out");
        let spark = out.values().next().ok_or("missing rare tension bridge")?;
        assert_eq!(spark.right.label, "Provenance Semiring Contraction");
        Ok(())
    }

    #[test]
    fn swanson_abc_discovers_unlinked_two_hop_bridge() -> Result<(), Box<dyn std::error::Error>> {
        let scope_a = parse_scope_id("project:alpha")?;
        let scope_b = parse_scope_id("project:beta")?;
        let id_a = mneme_core::RecordId::from_bytes([1u8; 16]);
        let id_m = mneme_core::RecordId::from_bytes([2u8; 16]);
        let id_c = mneme_core::RecordId::from_bytes([3u8; 16]);
        let rev = mneme_core::RevisionId::from_bytes([9u8; 16]);
        let ent =
            |record_id, scope: &mneme_core::ScopeId, label: &str| mneme_store::EntityMetadata {
                record_id,
                revision_id: rev,
                scope: scope.clone(),
                entity_type: "concept".to_owned(),
                label: label.to_owned(),
                external_id: None,
            };
        let entities = vec![
            ent(id_a, &scope_a, "Alpha Theorem"),
            ent(id_m, &scope_a, "Shared Mediator"),
            ent(id_c, &scope_b, "Beta Kernel"),
        ];
        let rel = |rid: u8, from_id, to_id| mneme_store::RelationMetadata {
            record_id: mneme_core::RecordId::from_bytes([rid; 16]),
            revision_id: rev,
            scope: scope_a.clone(),
            relation_type: "relates".to_owned(),
            from_id: Some(from_id),
            to_id: Some(to_id),
        };
        let relations = vec![rel(10, id_a, id_m), rel(11, id_m, id_c)];
        let mut linked = BTreeSet::new();
        linked.insert((id_a, id_m));
        linked.insert((id_m, id_a));
        linked.insert((id_m, id_c));
        linked.insert((id_c, id_m));

        let mut out = BTreeMap::new();
        collect_swanson_abc_sparks("primary", None, &entities, &relations, &linked, &mut out);
        assert_eq!(out.len(), 1);
        let spark = out.values().next().ok_or("missing swanson spark")?;
        assert_eq!(spark.kind, "swanson_abc_bridge");
        assert_eq!(spark.bridge_key, "Shared Mediator");
        Ok(())
    }

    #[test]
    fn materialize_accepted_spark_commits_durable_relation_idempotently()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let scope = parse_scope_id("project:demo")?;
        let left_id = mneme_core::RecordId::from_bytes([7u8; 16]);
        let mut ws =
            mneme_store::Workspace::create(tmp.path(), mneme_store::WorkspaceConfig::default())?;
        let base = ws.current_revision()?;
        ws.commit(mneme_store::CommitCommand {
            base,
            actor: "test".to_owned(),
            scope: scope.clone(),
            idempotency_key: "seed-left".to_owned(),
            records: vec![build_stub_entity_draft(
                left_id,
                &scope,
                "local:doc1",
                "Local Doc",
            )],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })?;
        drop(ws);

        let entry = SparkTriageEntry {
            spark_id: "spk_1122334455667788".to_owned(),
            status: "accepted".to_owned(),
            vault_revision: base.to_hex(),
            bridge_key: "arXiv:2605.15156".to_owned(),
            kind: "cross_vault_identifier".to_owned(),
            left_label: "Local Doc".to_owned(),
            right_label: "MeMo Paper".to_owned(),
            left_vault: "primary".to_owned(),
            left_scope: "project:demo".to_owned(),
            left_record_id: left_id.to_hex(),
            right_vault: "x-bookmarks".to_owned(),
            right_scope: "user:bookmarks".to_owned(),
            right_record_id: "0a".repeat(16),
            updated_epoch_secs: 1000,
            defer_until_epoch_secs: None,
            note: None,
        };
        let first = materialize_accepted_spark(tmp.path(), &entry, "human")?;
        assert_eq!(first["committed"], true);
        let second = materialize_accepted_spark(tmp.path(), &entry, "human")?;
        assert_eq!(second["committed"], false);
        assert_eq!(second["alreadyExists"], true);
        Ok(())
    }
}
