//! Automatic Spark & Link Discovery, Swanson ABC Structural-Hole Bridges,
//! Tension-Resolution Bridges, Delta-Only Spark Inbox, and Triage State
//! (`mneme explore sparks ...`).
//!
//! Strictly preserves Mneme's epistemic boundaries:
//! - Scanning vaults is read-only; triage state and optional AsciiDoc inbox
//!   files live outside vault custody (default `$XDG_STATE_HOME/mneme/`).
//! - Dismissed sparks are suppressed until either endpoint's vault revision
//!   changes, enabling deterministic reinstatement when new evidence arrives.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::frontier::{
    FrontierArgs, FrontierReport, NearBridgeSpark, PeerSnapshot, SparkEndpoint, TensionHotspot,
    compute_frontier, insert_stronger_spark,
};
use super::{DEFAULT_LIMIT, ExploreError, is_stop_word, round4};

const STATE_SCHEMA: &str = "mneme.sparks-state.v1";
const DEFAULT_COOLDOWN_HOURS: u64 = 72;
const MAX_SWANSON_MEDIATOR_DEGREE: usize = 24;
const MAX_SWANSON_NEIGHBORS_PAIR: usize = 16;
const MAX_SWANSON_SPARKS: usize = 64;
const MAX_TENSION_SPARKS: usize = 32;
const MAX_STATE_ENTRIES: usize = 4096;
const MAX_SPARK_SCAN_LIMIT: u32 = 64;

/// Top-level `mneme explore sparks` subcommands.
#[derive(Debug, clap::Subcommand)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum SparksCommand {
    /// Scan a vault (and Vault Atlas peers) for net-new sparks, filtering seen/triaged items.
    Scan(SparksScanArgs),
    /// Triage one spark (`accept`, `defer`, or `dismiss`) in the persistent spark state.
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
    /// Explicit path to a Vault Atlas JSON file (defaults to `~/.config/mneme/vaults.json` when present).
    #[arg(long, value_name = "PATH")]
    pub atlas: Option<PathBuf>,
    /// Override or add a named peer vault as `<NAME=PATH>`.
    #[arg(long = "vault", value_name = "NAME=PATH")]
    pub vaults: Vec<String>,
    /// Maximum net-new sparks surfaced per scan (capped at 64).
    #[arg(long, default_value_t = DEFAULT_LIMIT)]
    pub limit: u32,
    /// Path to persistent spark triage/seen JSON state (default `$XDG_STATE_HOME/mneme/sparks-state.json`).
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
    use sha2::Digest as _;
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
                let cross_scope = left.scope != right.scope;
                let base_score = if cross_scope { 5.2 } else { 3.6 };
                let specificity = 1.0 / (neighbors.len() as f64).sqrt();
                let score = round4(base_score + specificity);
                let dedup_key = format!(
                    "swanson-abc:{}:{}:{}",
                    mediator.record_id.to_hex(),
                    left.record_id.to_hex(),
                    right.record_id.to_hex()
                );
                insert_stronger_spark(
                    out,
                    dedup_key,
                    NearBridgeSpark {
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
                            "2-hop structural hole via mediator '{}' (degree {}); no direct link yet",
                            mediator.label,
                            neighbors.len()
                        ),
                    },
                );
                emitted = emitted.saturating_add(1);
            }
        }
    }
}

/// Extract salient lowercase query tokens from a tension hotspot.
fn tension_tokens(hotspot: &TensionHotspot) -> BTreeSet<String> {
    let mut tokens = BTreeSet::new();
    let label = hotspot.subject_label.as_deref().unwrap_or(&hotspot.subject);
    for raw in [label, hotspot.predicate.as_str()] {
        for piece in raw.split(|ch: char| !ch.is_ascii_alphanumeric()) {
            let lowered = piece.to_ascii_lowercase();
            if lowered.len() >= 4 && !is_stop_word(&lowered) {
                tokens.insert(lowered);
            }
        }
    }
    tokens
}

/// Collect cross-vault tension-resolution bridges matching open tension hotspots
/// against peer-vault documents in the Vault Atlas.
pub(super) fn collect_tension_bridge_sparks(
    vault_name: &str,
    hotspots: &[TensionHotspot],
    peers: &[PeerSnapshot],
    out: &mut BTreeMap<String, NearBridgeSpark>,
) {
    let mut emitted = 0usize;
    for hotspot in hotspots {
        let tokens = tension_tokens(hotspot);
        if tokens.is_empty() {
            continue;
        }
        let subject_label = hotspot
            .subject_label
            .clone()
            .unwrap_or_else(|| hotspot.subject.clone());
        for peer in peers {
            for peer_doc in &peer.docs {
                if emitted >= MAX_TENSION_SPARKS {
                    return;
                }
                let matched: Vec<&String> = tokens
                    .iter()
                    .filter(|token| peer_doc.terms.contains_key(token.as_str()))
                    .take(4)
                    .collect();
                if matched.len() < 2 {
                    continue;
                }
                let bridge_key = matched
                    .iter()
                    .map(|t| t.as_str())
                    .collect::<Vec<_>>()
                    .join("+");
                let score = round4(5.4 + hotspot.score.min(2.0) + (matched.len() as f64) * 0.35);
                let dedup_key = format!(
                    "tension-bridge:{}:{}:{}",
                    hotspot.record_id,
                    peer.name,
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
                            label: format!("{} [{}]", subject_label, hotspot.predicate),
                        },
                        right: SparkEndpoint {
                            vault: peer.name.clone(),
                            scope: peer_doc.scope.to_string(),
                            record_id: peer_doc.record_id.to_hex(),
                            label: peer_doc.title.clone(),
                        },
                        reason: format!(
                            "peer vault '{}' matches open tension ({}) on terms [{}]",
                            peer.name, hotspot.argumentation_status, bridge_key
                        ),
                    },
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

fn filter_delta_sparks(
    frontier: &FrontierReport,
    state: &SparksStateFile,
    now_secs: u64,
    include_seen: bool,
    limit: usize,
) -> (Vec<SurfacedSpark>, usize) {
    let mut surfaced = Vec::new();
    let mut suppressed = 0usize;
    for spark in &frontier.near_bridge_sparks {
        let spark_id = deterministic_spark_id(spark);
        let existing = state.entries.get(&spark_id);
        if let Some(entry) = existing
            && should_suppress(entry, &frontier.revision, now_secs, include_seen)
        {
            suppressed = suppressed.saturating_add(1);
            continue;
        }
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
            "* *Score:* {:.2}\n* *Left:* `{}/{}` — {}\n* *Right:* `{}/{}` — {}\n* *Why:* {}\n* *Triage:* `mneme explore sparks triage accept {}` | `defer {}` | `dismiss {}`\n\n",
            spark.score,
            spark.left.vault,
            spark.left.scope,
            spark.left.label,
            spark.right.vault,
            spark.right.scope,
            spark.right.label,
            spark.reason,
            spark.spark_id,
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

fn run_sparks_scan(args: SparksScanArgs) -> Result<serde_json::Value, ExploreError> {
    let limit = args.limit.clamp(1, MAX_SPARK_SCAN_LIMIT) as usize;
    let frontier_limit = args.limit.saturating_mul(4).clamp(24, 128);
    let frontier_args = FrontierArgs {
        root: args.root.clone(),
        scope: args.scope.clone(),
        atlas: args.atlas.clone(),
        vaults: args.vaults.clone(),
        limit: frontier_limit,
        at: args.at.clone(),
    };
    let frontier = compute_frontier(&frontier_args)?;
    let state_path = args.state_file.unwrap_or_else(default_state_path);
    let mut state = load_state(&state_path)?;
    let now_secs = now_epoch_secs();

    let (sparks, suppressed_count) =
        filter_delta_sparks(&frontier, &state, now_secs, args.include_seen, limit);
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
                .or_insert_with(|| SparkTriageEntry {
                    spark_id: spark.spark_id.clone(),
                    status: "seen".to_owned(),
                    vault_revision: frontier.revision.clone(),
                    bridge_key: spark.bridge_key.clone(),
                    kind: spark.kind.clone(),
                    left_label: spark.left.label.clone(),
                    right_label: spark.right.label.clone(),
                    updated_epoch_secs: now_secs,
                    defer_until_epoch_secs: None,
                    note: None,
                });
        }
        save_state(&state_path, &state)?;
    }

    let report = SparksScanReport {
        vault: frontier.vault,
        revision: frontier.revision,
        state_file: state_path.display().to_string(),
        inbox_adoc: args.inbox_adoc.as_ref().map(|p| p.display().to_string()),
        total_candidates: frontier.near_bridge_sparks.len(),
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
    save_state(&state_path, &state)?;
    Ok(serde_json::json!({
        "stateFile": state_path.display().to_string(),
        "triaged": updated,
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
        let id = deterministic_spark_id(&spark);
        let entry = SparkTriageEntry {
            spark_id: id,
            status: "dismissed".to_owned(),
            vault_revision: "rev-1".to_owned(),
            bridge_key: spark.bridge_key,
            kind: spark.kind.to_owned(),
            left_label: spark.left.label,
            right_label: spark.right.label,
            updated_epoch_secs: 1000,
            defer_until_epoch_secs: None,
            note: None,
        };
        assert!(should_suppress(&entry, "rev-1", 1010, false));
        assert!(!should_suppress(&entry, "rev-2", 1010, false));
    }

    #[test]
    fn defer_respects_cooldown_window_and_inbox_renders_triage_commands() {
        let spark = sample_spark("tension_bridge", "memory+sssm", "111", "222");
        let id = deterministic_spark_id(&spark);
        let entry = SparkTriageEntry {
            spark_id: id.clone(),
            status: "deferred".to_owned(),
            vault_revision: "rev-1".to_owned(),
            bridge_key: spark.bridge_key.clone(),
            kind: spark.kind.to_owned(),
            left_label: spark.left.label.clone(),
            right_label: spark.right.label.clone(),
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
        assert!(adoc.contains(&format!("mneme explore sparks triage accept {id}")));
        assert!(adoc.contains("tension_bridge"));
    }

    #[test]
    fn swanson_abc_discovers_unlinked_two_hop_bridge() -> Result<(), Box<dyn std::error::Error>> {
        let scope_a = super::super::parse_scope_id("project:alpha")?;
        let scope_b = super::super::parse_scope_id("project:beta")?;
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
}
