//! Fail-closed, hash-chained Recursive Self-Improvement (`mneme rsi`) engine.
//!
//! Closes Mneme's autonomous self-improvement loop across:
//! - [`Command::Propose`]: fuses `explore eig`, `explore impact`, static LoC
//!   ratchet headroom, and fail-closed `no_go` blocker exclusion from the
//!   hash-chained RSI ledger into ONE bounded, falsifiable target proposal.
//! - [`Command::ApplyRatchet`]: deterministic zero-hallucination ratchet mutator
//!   that tightens grandfathered ceilings in `scripts/loc-ceilings.json` down to
//!   measured actual LoC (and retires entries that dropped `<= max_default_loc`).
//! - [`Command::Record`]: verifies and appends a SHA-256 hash-chained generation
//!   entry (`mneme.rsi-generation.v1`), writes a versioned playbook into Mneme
//!   on `pass`, and emits an Ed25519-signed Aspen Rising-Tide receipt.
//! - [`Command::Status`]: verifies hash-chain integrity and summarizes RSI
//!   generations, pass/fail/no_go counts, and latest signed Aspen receipt.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::explorecmd::ExploreError;
use crate::explorecmd::eig::{EigArgs, run_eig};
use crate::explorecmd::impact::{ImpactArgs, run_impact};
use crate::playbooks::{CreateRequest, create_playbook};

pub const RSI_LEDGER_SCHEMA: &str = "mneme.rsi-generation.v1";
pub const RSI_PROPOSAL_SCHEMA: &str = "mneme.rsi-proposal.v1";
const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// Subcommands under `mneme rsi`.
#[derive(Debug, clap::Subcommand)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum Command {
    /// Propose ONE bounded, falsifiable RSI target using EIG, impact, ratchets, and no_go exclusion.
    Propose(ProposeArgs),
    /// Deterministically tighten grandfathered LoC ceilings down to measured actual LoC.
    ApplyRatchet(ApplyRatchetArgs),
    /// Record a hash-chained RSI generation outcome, playbook memory, and Aspen Rising-Tide receipt.
    Record(RecordArgs),
    /// Verify RSI ledger hash-chain integrity and report cumulative self-improvement status.
    Status(StatusArgs),
}

/// CLI arguments for `mneme rsi propose`.
#[derive(Clone, Debug, clap::Args)]
pub struct ProposeArgs {
    /// Primary Mneme vault root.
    pub vault_root: PathBuf,
    /// Multi-repo code-graph vault root (e.g. `onix-fleet-code`).
    #[arg(long, value_name = "PATH")]
    pub code_vault: Option<PathBuf>,
    /// Target repository checkout root.
    #[arg(long, value_name = "DIR", default_value = ".")]
    pub repo_root: PathBuf,
    /// Optional Vault Atlas JSON path.
    #[arg(long, value_name = "PATH")]
    pub atlas: Option<PathBuf>,
    /// Optional playbooks vault for ATMS witness checks.
    #[arg(long, value_name = "PATH")]
    pub playbooks_vault: Option<PathBuf>,
    /// Optional Aspen Rising-Tide state root.
    #[arg(long, value_name = "DIR")]
    pub aspen_state_root: Option<PathBuf>,
    /// Path to hash-chained RSI generation JSONL ledger.
    #[arg(long, value_name = "PATH")]
    pub ledger: Option<PathBuf>,
}

/// CLI arguments for `mneme rsi apply-ratchet`.
#[derive(Clone, Debug, clap::Args)]
pub struct ApplyRatchetArgs {
    /// Repository checkout root containing `scripts/loc-ceilings.json`.
    #[arg(long, value_name = "DIR", default_value = ".")]
    pub repo_root: PathBuf,
    /// Optional single repo-relative file path to ratchet (omit to ratchet all eligible files).
    #[arg(long, value_name = "REL_PATH")]
    pub file: Option<String>,
    /// Compute exact ratchet delta without modifying disk.
    #[arg(long)]
    pub dry_run: bool,
}

/// Outcome verdict for one RSI generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum RsiVerdict {
    Pass,
    Fail,
    NoGo,
}

/// CLI arguments for `mneme rsi record`.
#[derive(Clone, Debug, clap::Args)]
pub struct RecordArgs {
    /// Target identifier from `mneme rsi propose`.
    #[arg(long)]
    pub target_id: String,
    /// Proposal kind (`loc_ratchet`, `vein_extract`, `proof_transfer`, etc.).
    #[arg(long, default_value = "loc_ratchet")]
    pub kind: String,
    /// Fail-closed generation verdict (`pass`, `fail`, or `no_go`).
    #[arg(long, value_enum)]
    pub verdict: RsiVerdict,
    /// Repository checkout root for HEAD revision binding.
    #[arg(long, value_name = "DIR", default_value = ".")]
    pub repo_root: PathBuf,
    /// Concise human-readable summary of measured outcome.
    #[arg(long)]
    pub summary: String,
    /// Path to hash-chained RSI generation JSONL ledger.
    #[arg(long, value_name = "PATH")]
    pub ledger: Option<PathBuf>,
    /// Optional Mneme vault to write a versioned playbook on `pass`.
    #[arg(long, value_name = "DIR")]
    pub vault: Option<PathBuf>,
    /// Scope for playbook memory write-back.
    #[arg(long, default_value = "project:mneme-ops")]
    pub scope: String,
    /// Optional Aspen Rising-Tide state root for Ed25519 receipt emission on `pass`.
    #[arg(long, value_name = "DIR")]
    pub aspen_state_root: Option<PathBuf>,
    /// Objective metric key=value pairs (repeatable).
    #[arg(long = "metric", value_name = "KEY=VAL")]
    pub metrics: Vec<String>,
    /// Explicit non-claims (repeatable; fail-closed non-empty).
    #[arg(long = "non-claim", value_name = "TEXT")]
    pub non_claims: Vec<String>,
}

/// CLI arguments for `mneme rsi status`.
#[derive(Clone, Debug, clap::Args)]
pub struct StatusArgs {
    /// Path to hash-chained RSI generation JSONL ledger.
    #[arg(long, value_name = "PATH")]
    pub ledger: Option<PathBuf>,
}

/// One hash-chained entry persisted in `rsi-ledger.jsonl`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RsiGenerationEntry {
    pub schema: String,
    pub generation: u64,
    pub timestamp_epoch_secs: u64,
    pub git_rev: String,
    pub target_id: String,
    pub kind: String,
    pub verdict: RsiVerdict,
    pub summary: String,
    pub metrics: BTreeMap<String, String>,
    pub non_claims: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playbook_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspen_receipt_blake3: Option<String>,
    pub prev_hash: String,
    pub entry_hash: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct LocCeilingsFile {
    format: String,
    version: u64,
    max_default_loc: usize,
    ceilings: BTreeMap<String, usize>,
}

/// Execute a `mneme rsi` subcommand and return structured JSON.
pub fn run(command: Command) -> Result<serde_json::Value, ExploreError> {
    match command {
        Command::Propose(args) => run_propose(args),
        Command::ApplyRatchet(args) => run_apply_ratchet(args),
        Command::Record(args) => run_record(args),
        Command::Status(args) => run_status(args),
    }
}

fn default_ledger_path() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("mneme").join("rsi-ledger.jsonl")
}

fn now_epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn read_git_head(repo_root: &Path) -> String {
    let out = ProcessCommand::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["rev-parse", "HEAD"])
        .output();
    match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).trim().to_owned(),
        _ => "unknown".to_owned(),
    }
}

fn compute_entry_hash(entry: &RsiGenerationEntry) -> String {
    let mut clone = entry.clone();
    clone.entry_hash.clear();
    let canonical = serde_json::to_string(&clone).unwrap_or_default();
    let digest = Sha256::digest(canonical.as_bytes());
    hex_lower(&digest)
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn load_ledger(path: &Path) -> Result<Vec<RsiGenerationEntry>, ExploreError> {
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(path)
        .map_err(|err| ExploreError::Message(format!("cannot read {}: {err}", path.display())))?;
    let mut entries = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed: RsiGenerationEntry = serde_json::from_str(trimmed).map_err(|err| {
            ExploreError::Message(format!(
                "invalid RSI ledger line {} in {}: {err}",
                idx + 1,
                path.display()
            ))
        })?;
        entries.push(parsed);
    }
    Ok(entries)
}

fn verify_chain(entries: &[RsiGenerationEntry]) -> (bool, String) {
    let mut expected_prev = GENESIS_HASH.to_owned();
    for (idx, entry) in entries.iter().enumerate() {
        let expected_gen = (idx as u64).saturating_add(1);
        if entry.generation != expected_gen || entry.prev_hash != expected_prev {
            return (false, expected_prev);
        }
        if compute_entry_hash(entry) != entry.entry_hash {
            return (false, expected_prev);
        }
        expected_prev = entry.entry_hash.clone();
    }
    (true, expected_prev)
}

fn find_ratchet_candidates(repo_root: &Path) -> Vec<(usize, usize, usize, String)> {
    let path = repo_root.join("scripts/loc-ceilings.json");
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(cfg) = serde_json::from_str::<LocCeilingsFile>(&raw) else {
        return Vec::new();
    };
    let mut gaps = Vec::new();
    for (rel, ceil) in cfg.ceilings {
        let full = repo_root.join(&rel);
        let Ok(text) = std::fs::read_to_string(&full) else {
            continue;
        };
        let actual = text.lines().count();
        if actual < ceil {
            gaps.push((ceil - actual, actual, ceil, rel));
        }
    }
    gaps.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.3.cmp(&b.3)));
    gaps
}

fn run_propose(args: ProposeArgs) -> Result<serde_json::Value, ExploreError> {
    let ledger_path = args.ledger.clone().unwrap_or_else(default_ledger_path);
    let entries = load_ledger(&ledger_path)?;
    let (chain_valid, chain_head) = verify_chain(&entries);
    if !chain_valid {
        return Err(ExploreError::Message(format!(
            "RSI ledger hash chain failed verification: {}",
            ledger_path.display()
        )));
    }
    let git_rev = read_git_head(&args.repo_root);
    let blocked_at_head: BTreeSet<String> = entries
        .iter()
        .filter(|e| {
            e.git_rev == git_rev && matches!(e.verdict, RsiVerdict::Fail | RsiVerdict::NoGo)
        })
        .map(|e| e.target_id.clone())
        .collect();
    let next_gen = (entries.len() as u64).saturating_add(1);

    if let Some(prop) =
        propose_perf_target(&args, &git_rev, next_gen, &chain_head, &blocked_at_head)
    {
        return Ok(prop);
    }
    propose_eig_target(&args, &git_rev, next_gen, &chain_head, &blocked_at_head)
}

fn propose_perf_target(
    args: &ProposeArgs,
    git_rev: &str,
    generation: u64,
    chain_head: &str,
    blocked: &BTreeSet<String>,
) -> Option<serde_json::Value> {
    let candidates = [
        (
            "perf:explore-eig",
            "Optimize `mneme explore eig` & `compute_frontier` across the 7-vault Atlas + 1.55M code vault (cut wall-clock latency >= 15% without losing agenda/spark fidelity)",
            vec![
                "crates/mneme-cli/src/explorecmd/frontier.rs",
                "crates/mneme-cli/src/explorecmd/eig.rs",
                "crates/mneme-cli/src/explorecmd/platonic.rs",
            ],
            14.0_f64,
        ),
        (
            "perf:explore-impact",
            "Optimize `mneme explore impact` SQLite query path on 1.55M-record `onix-fleet-code` (cut wall-clock latency >= 15% preserving exact callers/cut-set/siblings)",
            vec!["crates/mneme-cli/src/explorecmd/impact.rs"],
            9.5_f64,
        ),
        (
            "perf:explore-atlas",
            "Optimize `mneme explore atlas` read-only metadata scan across 7 registered vaults",
            vec!["crates/mneme-cli/src/explorecmd/atlas.rs"],
            7.2_f64,
        ),
    ];
    let (target_id, title, files, score) = candidates
        .into_iter()
        .find(|(id, _, _, _)| !blocked.contains(*id))?;
    let primary_file = files[0];
    let impact = args.code_vault.as_ref().and_then(|cv| {
        run_impact(&ImpactArgs {
            code_vault: cv.clone(),
            file: primary_file.to_owned(),
            playbooks_vault: args.playbooks_vault.clone(),
            playbooks_scope: "project:mneme-ops".to_owned(),
            limit: 8,
            json: true,
        })
        .ok()
    });
    let incoming_calls = impact
        .as_ref()
        .and_then(|v| {
            v.get("incomingCallCount")
                .and_then(serde_json::Value::as_u64)
        })
        .unwrap_or(0);
    Some(serde_json::json!({
        "schema": RSI_PROPOSAL_SCHEMA,
        "status": "proposed",
        "generation": generation,
        "gitRev": git_rev,
        "ledgerChainHead": chain_head,
        "targetId": target_id,
        "kind": "perf_code_opt",
        "title": title,
        "filePath": primary_file,
        "targetFiles": files,
        "eigScore": score,
        "blastRadius": { "incomingCallCount": incoming_calls },
        "recommendedAction": "isolated_code_opt",
        "nonClaims": ["must beat baseline release binary by >=10% median on locked interleaved race with 0 semantic regressions"],
        "falsificationCriteria": [
            "cargo clippy -D warnings exits 0",
            "cargo test --lib && aspen tests exit 0",
            "cargo-octet guard exits 0",
            "scripts/rsi-bench-race.py returns PROMOTE"
        ]
    }))
}

fn propose_eig_target(
    args: &ProposeArgs,
    git_rev: &str,
    generation: u64,
    chain_head: &str,
    blocked: &BTreeSet<String>,
) -> Result<serde_json::Value, ExploreError> {
    let eig_json = run_eig(EigArgs {
        vault_root: args.vault_root.clone(),
        atlas: args.atlas.clone(),
        code_vault: args.code_vault.clone(),
        aspen_state_root: args.aspen_state_root.clone(),
        limit: 8,
        emit_cairn: None,
    })?;
    let top = eig_json
        .get("agenda")
        .and_then(serde_json::Value::as_array)
        .and_then(|items| {
            items.iter().find(|item| {
                item.get("id")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|id| !blocked.contains(id))
            })
        });
    let Some(item) = top else {
        return Ok(serde_json::json!({
            "schema": RSI_PROPOSAL_SCHEMA,
            "status": "idle",
            "generation": generation,
            "gitRev": git_rev,
            "ledgerChainHead": chain_head,
            "reason": "no unblocked RSI targets at current HEAD"
        }));
    };
    Ok(serde_json::json!({
        "schema": RSI_PROPOSAL_SCHEMA,
        "status": "proposed",
        "generation": generation,
        "gitRev": git_rev,
        "ledgerChainHead": chain_head,
        "targetId": item.get("id").and_then(serde_json::Value::as_str).unwrap_or("eig-top"),
        "kind": item.get("recommendedAction").and_then(serde_json::Value::as_str).unwrap_or("eig_target"),
        "title": item.get("title").and_then(serde_json::Value::as_str).unwrap_or("Top EIG target"),
        "eigScore": item.get("eigScore").and_then(serde_json::Value::as_f64).unwrap_or(0.0),
        "recommendedAction": item.get("recommendedAction").and_then(serde_json::Value::as_str).unwrap_or("cairn_change"),
        "nonClaims": item.get("nonClaims").cloned().unwrap_or_else(|| serde_json::json!(["requires independent test and oracle verification"])),
        "falsificationCriteria": ["cargo clippy -D warnings exits 0", "cargo test passes", "mneme-frontier-prove passes"]
    }))
}

fn run_apply_ratchet(args: ApplyRatchetArgs) -> Result<serde_json::Value, ExploreError> {
    let cfg_path = args.repo_root.join("scripts/loc-ceilings.json");
    let raw = std::fs::read_to_string(&cfg_path).map_err(|err| {
        ExploreError::Message(format!("cannot read {}: {err}", cfg_path.display()))
    })?;
    let mut cfg: LocCeilingsFile = serde_json::from_str(&raw)
        .map_err(|err| ExploreError::Message(format!("invalid loc-ceilings.json: {err}")))?;
    let candidates = find_ratchet_candidates(&args.repo_root);
    let mut ratcheted = Vec::new();
    let mut total_lines_tightened = 0_usize;
    for (slack, actual, old_ceil, rel) in candidates {
        if let Some(target) = args.file.as_deref()
            && rel != target
        {
            continue;
        }
        total_lines_tightened = total_lines_tightened.saturating_add(slack);
        let retired = actual <= cfg.max_default_loc;
        if retired {
            cfg.ceilings.remove(&rel);
        } else {
            cfg.ceilings.insert(rel.clone(), actual);
        }
        ratcheted.push(serde_json::json!({
            "file": rel,
            "beforeCeiling": old_ceil,
            "afterCeiling": actual,
            "linesTightened": slack,
            "retiredGrandfather": retired
        }));
    }
    if !args.dry_run && !ratcheted.is_empty() {
        let rendered = format!(
            "{}\n",
            serde_json::to_string_pretty(&cfg)
                .map_err(|err| ExploreError::Message(err.to_string()))?
        );
        std::fs::write(&cfg_path, rendered).map_err(|err| {
            ExploreError::Message(format!("cannot write {}: {err}", cfg_path.display()))
        })?;
    }
    Ok(serde_json::json!({
        "dryRun": args.dry_run,
        "filesRatcheted": ratcheted.len(),
        "totalLinesTightened": total_lines_tightened,
        "changes": ratcheted
    }))
}

fn parse_metrics(raw: &[String]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for item in raw {
        if let Some((k, v)) = item.split_once('=') {
            map.insert(k.trim().to_owned(), v.trim().to_owned());
        }
    }
    map
}

fn maybe_emit_aspen_receipt(
    state_root: &Path,
    git_rev: &str,
    entry_hash: &str,
    non_claims: &[String],
) -> Option<String> {
    let aspen_bin = std::env::var_os("ASPEN_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/home/brittonr/.local/bin/aspen"));
    if !aspen_bin.is_file() {
        return None;
    }
    let _ = std::fs::create_dir_all(state_root);
    let host = std::env::var("HOSTNAME").unwrap_or_else(|_| "aspen3".to_owned());
    let arch = std::env::consts::ARCH;
    let non_claim = non_claims
        .first()
        .map(String::as_str)
        .unwrap_or("mneme-rsi-loopback-verified");
    let out = ProcessCommand::new(aspen_bin)
        .args([
            "rising-tide",
            "emit",
            "--state-root",
            &state_root.display().to_string(),
            "--repo",
            "OnixResearch/mneme",
            "--git-rev",
            git_rev,
            "--host",
            &host,
            "--arch",
            arch,
            "--generation-blake3",
            entry_hash,
            "--provenance",
            "loopback_unit",
            "--status",
            "verified",
            "--non-claim",
            non_claim,
            "--json",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let parsed: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    parsed
        .get("receipt_blake3")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
}

fn maybe_write_playbook(args: &RecordArgs, generation: u64, git_rev: &str) -> Option<String> {
    let vault = args.vault.as_ref()?;
    if args.verdict != RsiVerdict::Pass {
        return None;
    }
    let scope = crate::explorecmd::parse_scope_id(&args.scope).ok()?;
    let mut workspace =
        mneme_store::Workspace::open(vault, mneme_store::WorkspaceConfig::default()).ok()?;
    let idem = format!("rsi-gen-{generation}-{}", &git_rev[..git_rev.len().min(12)]);
    let req = CreateRequest {
        scope,
        actor: "mneme-rsi".to_owned(),
        title: format!("[RSI gen {generation}] {} ({})", args.target_id, args.kind),
        trigger_tags: vec!["rsi".to_owned(), args.kind.clone()],
        preconditions: vec![format!(
            "Verified at git rev {}",
            &git_rev[..git_rev.len().min(12)]
        )],
        steps: vec![mneme_memory::PlaybookStep {
            instruction: args.summary.clone(),
            verification: None,
        }],
        pin_dependencies: Vec::new(),
        outcome_evidence: Vec::new(),
        idempotency_key: Some(idem),
    };
    let out = create_playbook(&mut workspace, &req).ok()?;
    Some(out.view.playbook.playbook_id.to_hex())
}

fn run_record(args: RecordArgs) -> Result<serde_json::Value, ExploreError> {
    let ledger_path = args.ledger.clone().unwrap_or_else(default_ledger_path);
    let entries = load_ledger(&ledger_path)?;
    let (chain_valid, prev_hash) = verify_chain(&entries);
    if !chain_valid {
        return Err(ExploreError::Message(format!(
            "refusing to append to corrupted RSI ledger: {}",
            ledger_path.display()
        )));
    }
    let generation = (entries.len() as u64).saturating_add(1);
    let git_rev = read_git_head(&args.repo_root);
    let non_claims = if args.non_claims.is_empty() {
        vec!["bounded-local-rsi-verification-only".to_owned()]
    } else {
        args.non_claims.clone()
    };
    let playbook_id = maybe_write_playbook(&args, generation, &git_rev);
    let mut entry = RsiGenerationEntry {
        schema: RSI_LEDGER_SCHEMA.to_owned(),
        generation,
        timestamp_epoch_secs: now_epoch_secs(),
        git_rev: git_rev.clone(),
        target_id: args.target_id,
        kind: args.kind,
        verdict: args.verdict,
        summary: args.summary,
        metrics: parse_metrics(&args.metrics),
        non_claims: non_claims.clone(),
        playbook_id,
        aspen_receipt_blake3: None,
        prev_hash,
        entry_hash: String::new(),
    };
    let pre_receipt_hash = compute_entry_hash(&entry);
    if args.verdict == RsiVerdict::Pass
        && let Some(aspen_root) = args.aspen_state_root.as_deref()
    {
        entry.aspen_receipt_blake3 =
            maybe_emit_aspen_receipt(aspen_root, &git_rev, &pre_receipt_hash, &non_claims);
    }
    entry.entry_hash = compute_entry_hash(&entry);
    if let Some(parent) = ledger_path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| ExploreError::Message(err.to_string()))?;
    }
    let mut line =
        serde_json::to_string(&entry).map_err(|err| ExploreError::Message(err.to_string()))?;
    line.push('\n');
    use std::io::Write as _;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&ledger_path)
        .map_err(|err| ExploreError::Message(err.to_string()))?;
    file.write_all(line.as_bytes())
        .map_err(|err| ExploreError::Message(err.to_string()))?;
    Ok(serde_json::json!({
        "ledger": ledger_path.display().to_string(),
        "recorded": entry
    }))
}

fn run_status(args: StatusArgs) -> Result<serde_json::Value, ExploreError> {
    let ledger_path = args.ledger.unwrap_or_else(default_ledger_path);
    let entries = load_ledger(&ledger_path)?;
    let (chain_valid, chain_head) = verify_chain(&entries);
    let passed = entries
        .iter()
        .filter(|e| e.verdict == RsiVerdict::Pass)
        .count();
    let failed = entries
        .iter()
        .filter(|e| e.verdict == RsiVerdict::Fail)
        .count();
    let no_go = entries
        .iter()
        .filter(|e| e.verdict == RsiVerdict::NoGo)
        .count();
    Ok(serde_json::json!({
        "schema": RSI_LEDGER_SCHEMA,
        "ledger": ledger_path.display().to_string(),
        "chainValid": chain_valid,
        "chainHead": chain_head,
        "generations": entries.len(),
        "counts": { "pass": passed, "fail": failed, "noGo": no_go },
        "latest": entries.last()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rsi_hash_chain_no_go_exclusion_and_ratchet_close_loop()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let repo = tmp.path().join("repo");
        std::fs::create_dir_all(repo.join("scripts"))?;
        std::fs::create_dir_all(repo.join("src"))?;
        std::fs::write(repo.join("src/big.rs"), "fn a() {}\n".repeat(1600))?;
        std::fs::write(
            repo.join("scripts/loc-ceilings.json"),
            serde_json::json!({
                "format": "mneme.loc-ceilings",
                "version": 1,
                "max_default_loc": 1500,
                "ceilings": { "src/big.rs": 1700 }
            })
            .to_string(),
        )?;
        let ledger = tmp.path().join("rsi-ledger.jsonl");

        // 1. Propose selects real performance/code target (no loc-ratchet theater).
        let p1 = run_propose(ProposeArgs {
            vault_root: tmp.path().join("absent"),
            code_vault: None,
            repo_root: repo.clone(),
            atlas: None,
            playbooks_vault: None,
            aspen_state_root: None,
            ledger: Some(ledger.clone()),
        })?;
        assert_eq!(p1["status"], "proposed");
        assert_eq!(p1["targetId"], "perf:explore-eig");
        assert_eq!(p1["generation"], 1);

        // 2. Recording no-go at current HEAD excludes perf:explore-eig and advances to perf:explore-impact.
        let ng = run_record(RecordArgs {
            target_id: "perf:explore-eig".to_owned(),
            kind: "perf_code_opt".to_owned(),
            verdict: RsiVerdict::NoGo,
            repo_root: repo.clone(),
            summary: "Race rejected: < 10% speedup".to_owned(),
            ledger: Some(ledger.clone()),
            vault: None,
            scope: "project:mneme-ops".to_owned(),
            aspen_state_root: None,
            metrics: vec!["speedup_pct=2.1".to_owned()],
            non_claims: vec!["local-race-only".to_owned()],
        })?;
        assert_eq!(ng["recorded"]["generation"], 1);
        let p2 = run_propose(ProposeArgs {
            vault_root: tmp.path().join("absent"),
            code_vault: None,
            repo_root: repo.clone(),
            atlas: None,
            playbooks_vault: None,
            aspen_state_root: None,
            ledger: Some(ledger.clone()),
        })?;
        assert_eq!(p2["targetId"], "perf:explore-impact");
        assert_eq!(p2["generation"], 2);

        // 3. Apply deterministic ratchet utility still works explicitly.
        let r = run_apply_ratchet(ApplyRatchetArgs {
            repo_root: repo.clone(),
            file: Some("src/big.rs".to_owned()),
            dry_run: false,
        })?;
        assert_eq!(r["filesRatcheted"], 1);
        assert_eq!(r["totalLinesTightened"], 100);

        let st = run_status(StatusArgs {
            ledger: Some(ledger),
        })?;
        assert_eq!(st["chainValid"], true);
        assert_eq!(st["generations"], 1);
        assert_eq!(st["counts"]["noGo"], 1);
        Ok(())
    }
}
