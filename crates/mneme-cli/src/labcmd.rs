//! Universal Onix lab-run receipt ingestor (`mneme.lab-run.v1`) and read-only
//! Datalog frontier query (`mneme.labs-knowledge-loop`).
//!
//! All `OnixResearch/*-lab` repositories publish completed experiment runs to a
//! directory ending with an empty `COMPLETE` marker file. `mneme lab ingest`
//! fails closed when `COMPLETE` is absent, JSON is malformed, or any artifact
//! symlink escapes the run directory. Committed `denied_because` blockers and
//! `oracle_verdict` receipts remain strictly `proposed` observations and never
//! silently promote product beliefs or mutate code.

use std::collections::{BTreeMap, BTreeSet};

const LAB_RUN_SCHEMA: &str = "mneme.lab-run.v1";
const LAB_FRONTIER_SCHEMA: &str = "mneme.lab-frontier.v1";
const DEFAULT_SCOPE: &str = "workspace:onix-labs";
const DEFAULT_ACTOR: &str = "lab-ingestor";
const DEFAULT_FRONTIER_LIMIT: usize = 1_000;
const MAX_ARTIFACT_BYTES: u64 = 64 * 1024 * 1024;
const RECORD_ID_LEN: usize = 16;
const SOURCE_REVISION_SCHEMA_VERSION: u32 = 5;
const ENTITY_SCHEMA_VERSION: u32 = 1;
const RELATION_SCHEMA_VERSION: u32 = 1;
const PROPOSAL_SCHEMA_VERSION: u32 = 1;
const PRIORITY_UNBLOCKED_RETEST: u8 = 1;
const PRIORITY_STALE_VERDICT_RETEST: u8 = 2;
const PRIORITY_ACTIVE_NO_GO_BLOCKER: u8 = 3;
const DEFAULT_RULES_JSON: &str = include_str!("../../../examples/labs-knowledge-loop-rules.json");

#[derive(clap::Subcommand)]
pub(crate) enum Command {
    /// Atomically ingest one completed Onix lab run directory (`mneme.lab-run.v1`).
    Ingest(IngestArgs),
    /// Run read-only Datalog frontier queries over ingested lab verdicts and blockers.
    Frontier(FrontierArgs),
}

#[derive(clap::Args)]
pub(crate) struct IngestArgs {
    /// Path to the Mneme workspace root.
    pub(crate) vault_root: std::path::PathBuf,
    /// Path to one completed lab run directory containing `COMPLETE`.
    pub(crate) run_dir: std::path::PathBuf,
    /// Owning lab repository name (e.g. `memory-lab`, `security-lab`, `data-lab`).
    #[arg(long)]
    pub(crate) lab: String,
    /// Benchmark or qualification suite identifier (auto-inferred when omitted).
    #[arg(long)]
    pub(crate) suite: Option<String>,
    /// Target repository under test as `OWNER/REPO` (auto-inferred when present).
    #[arg(long)]
    pub(crate) target_repo: Option<String>,
    /// Target commit revision SHA under test (auto-inferred when present).
    #[arg(long)]
    pub(crate) target_rev: Option<String>,
    /// Optional `flake.lock` file hashed with BLAKE3 as `toolchain_digest`.
    #[arg(long)]
    pub(crate) flake_lock: Option<std::path::PathBuf>,
    /// Target Mneme scope (`class:local`).
    #[arg(long, default_value = DEFAULT_SCOPE)]
    pub(crate) scope: String,
    /// Actor recorded as the committer.
    #[arg(long, default_value = DEFAULT_ACTOR)]
    pub(crate) actor: String,
    /// Optional idempotency key; defaults to a deterministic BLAKE3 run digest.
    #[arg(long)]
    pub(crate) idempotency_key: Option<String>,
}

#[derive(clap::Args)]
pub(crate) struct FrontierArgs {
    /// Path to the Mneme workspace root (opened strictly read-only).
    pub(crate) vault_root: std::path::PathBuf,
    /// Scope to evaluate (`class:local`).
    #[arg(long, default_value = DEFAULT_SCOPE)]
    pub(crate) scope: String,
    /// Optional path to a standing rule bundle JSON; defaults to checked-in `mneme.labs-knowledge-loop`.
    #[arg(long)]
    pub(crate) rules: Option<std::path::PathBuf>,
    /// Optional pinned workspace revision hex.
    #[arg(long)]
    pub(crate) at: Option<String>,
    /// Maximum rows returned per derived frontier relation.
    #[arg(long, default_value_t = DEFAULT_FRONTIER_LIMIT)]
    pub(crate) limit: usize,
    #[command(flatten)]
    pub(crate) limits: crate::DatalogLimits,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LabLayout {
    Standard,
    Qualification,
    Trace,
}

impl LabLayout {
    fn name(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Qualification => "qualification",
            Self::Trace => "trace",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LabOutcome {
    Verified,
    Falsified,
    Inconclusive,
    NoGo,
}

impl LabOutcome {
    fn symbol(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Falsified => "falsified",
            Self::Inconclusive => "inconclusive",
            Self::NoGo => "no_go",
        }
    }

    fn relation_type(self) -> &'static str {
        match self {
            Self::Verified => "verifies",
            Self::Falsified => "falsifies",
            Self::Inconclusive => "inconclusive_for",
            Self::NoGo => "no_go_for",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StalenessPolicy {
    RejectStale,
    AllowPinnedRevision,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BlockerSeverity {
    Falsified,
    NoGo,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DetectedBlocker {
    key: String,
    reason: String,
    severity: BlockerSeverity,
}

struct LoadedArtifact {
    filename: String,
    media_type: &'static str,
    bytes: Vec<u8>,
    digest: mneme_core::ContentDigest,
}

struct LoadedLabRun {
    layout: LabLayout,
    inputs_json: serde_json::Value,
    results_json: serde_json::Value,
    inputs_digest: mneme_core::ContentDigest,
    results_digest: mneme_core::ContentDigest,
    summary_digest: Option<mneme_core::ContentDigest>,
    artifacts: Vec<LoadedArtifact>,
}

/// Dispatch `mneme lab <subcommand>`.
pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Ingest(args) => run_ingest(args),
        Command::Frontier(args) => run_frontier(args),
    }
}

fn run_ingest(args: IngestArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let lab_name = validate_non_empty("--lab", &args.lab)?;
    let scope = crate::parse_scope_id(&args.scope)?;
    let actor = validate_non_empty("--actor", &args.actor)?;

    // Fail closed on all filesystem, COMPLETE-marker, symlink, and JSON checks
    // before opening or touching the Mneme workspace.
    let loaded = load_and_validate_run_dir(&args.run_dir)?;
    let toolchain_digest = match &args.flake_lock {
        Some(path) => Some(hash_flake_lock(path)?),
        None => None,
    };

    let suite = match args.suite {
        Some(explicit) => validate_non_empty("--suite", &explicit)?,
        None => infer_suite(&loaded.inputs_json, &loaded.results_json, &args.run_dir),
    };
    let target_repo = match args.target_repo {
        Some(explicit) => Some(validate_non_empty("--target-repo", &explicit)?),
        None => infer_target_repo(&loaded.inputs_json, &loaded.results_json),
    };
    let target_rev = match args.target_rev {
        Some(explicit) => Some(validate_non_empty("--target-rev", &explicit)?),
        None => infer_target_rev(&loaded.inputs_json, &loaded.results_json),
    };

    let (outcome, blockers) = analyze_results(&loaded.results_json);
    let metrics_digest = compute_metrics_digest(&loaded.inputs_digest, &loaded.results_digest);
    let idempotency_key = match args.idempotency_key {
        Some(explicit) => validate_non_empty("--idempotency-key", &explicit)?,
        None => format!("lab-run:{lab_name}:{suite}:{}", metrics_digest.to_hex()),
    };

    let mut workspace = crate::open_workspace(&args.vault_root)?;
    let snapshot = workspace
        .snapshot()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;

    let existing_by_id: BTreeMap<mneme_core::RecordId, &mneme_core::RecordEnvelope> = snapshot
        .records
        .iter()
        .filter(|record| record.scope == scope)
        .map(|record| (record.record_id, record))
        .collect();

    let next_sequence = snapshot.sequence.saturating_add(1);
    let mut drafts: Vec<mneme_store::RecordDraft> = Vec::new();
    let mut source_blobs = Vec::with_capacity(loaded.artifacts.len());
    let mut staged_blob_digests: BTreeSet<mneme_core::ContentDigest> = BTreeSet::new();
    let mut emitted_ids: BTreeSet<mneme_core::RecordId> = BTreeSet::new();

    // 1. Lab Entity (`lab`)
    let lab_id = det_record_id(&format!("lab:entity:{lab_name}"));
    if should_emit(lab_id, &existing_by_id, &mut emitted_ids) {
        let props = mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("external-id"),
                mneme_core::Value::string(format!("lab:entity:{lab_name}")),
            ),
            (
                mneme_core::Symbol::from("lab"),
                mneme_core::Value::string(lab_name.clone()),
            ),
        ]);
        drafts.push(build_entity_draft(
            lab_id,
            det_revision_id(&format!("lab:rev:{lab_id}:v1")),
            None,
            &scope,
            "lab",
            &lab_name,
            props,
        ));
    }

    // 2. Target / Suite Entity (`lab_target`)
    let target_id = det_record_id(&format!("lab:target:{lab_name}:{suite}"));
    let target_label = match &target_repo {
        Some(repo) => format!("{lab_name}/{suite} ({repo})"),
        None => format!("{lab_name}/{suite}"),
    };
    if should_emit(target_id, &existing_by_id, &mut emitted_ids) {
        let mut prop_entries = vec![
            (
                mneme_core::Symbol::from("external-id"),
                mneme_core::Value::string(format!("lab:target:{lab_name}:{suite}")),
            ),
            (
                mneme_core::Symbol::from("lab"),
                mneme_core::Value::string(lab_name.clone()),
            ),
            (
                mneme_core::Symbol::from("suite"),
                mneme_core::Value::string(suite.clone()),
            ),
        ];
        if let Some(repo) = &target_repo {
            prop_entries.push((
                mneme_core::Symbol::from("target-repo"),
                mneme_core::Value::string(repo.clone()),
            ));
        }
        drafts.push(build_entity_draft(
            target_id,
            det_revision_id(&format!("lab:rev:{target_id}:v1")),
            None,
            &scope,
            "lab_target",
            &target_label,
            mneme_core::Value::symbol_dictionary(prop_entries),
        ));
    }

    // `owned_by_lab(TargetId, LabId)`
    let owned_rel_id = det_record_id(&format!("lab:rel:owned_by_lab:{target_id}:{lab_id}"));
    if should_emit(owned_rel_id, &existing_by_id, &mut emitted_ids) {
        drafts.push(build_relation_draft(
            owned_rel_id,
            det_revision_id(&format!("lab:rev:{owned_rel_id}:v1")),
            None,
            &scope,
            "owned_by_lab",
            target_id,
            lab_id,
            mneme_core::Value::symbol_dictionary([]),
        ));
    }

    // 3. Optional Repo Entity (`repo`) and `targets_repo(TargetId, RepoId)`
    let repo_id = if let Some(repo) = &target_repo {
        let rid = find_existing_repo_entity(&snapshot.records, &scope, repo)
            .unwrap_or_else(|| det_record_id(&format!("lab:repo:{repo}")));
        if should_emit(rid, &existing_by_id, &mut emitted_ids) {
            let props = mneme_core::Value::symbol_dictionary([
                (
                    mneme_core::Symbol::from("external-id"),
                    mneme_core::Value::string(format!("lab:repo:{repo}")),
                ),
                (
                    mneme_core::Symbol::from("repo"),
                    mneme_core::Value::string(repo.clone()),
                ),
            ]);
            drafts.push(build_entity_draft(
                rid,
                det_revision_id(&format!("lab:rev:{rid}:v1")),
                None,
                &scope,
                "repo",
                repo,
                props,
            ));
        }
        let targets_repo_id = det_record_id(&format!("lab:rel:targets_repo:{target_id}:{rid}"));
        if should_emit(targets_repo_id, &existing_by_id, &mut emitted_ids) {
            drafts.push(build_relation_draft(
                targets_repo_id,
                det_revision_id(&format!("lab:rev:{targets_repo_id}:v1")),
                None,
                &scope,
                "targets_repo",
                target_id,
                rid,
                mneme_core::Value::symbol_dictionary([]),
            ));
        }
        Some(rid)
    } else {
        None
    };

    // 4. Optional Target Revision Entity (`target_revision`)
    let rev_entity_id = if let Some(rev) = &target_rev {
        let rev_scope_key = target_repo.as_deref().unwrap_or(lab_name.as_str());
        let rid = det_record_id(&format!("lab:revision:{rev_scope_key}:{rev}"));
        let rev_label = format!("{rev_scope_key}@{rev}");
        if should_emit(rid, &existing_by_id, &mut emitted_ids) {
            let mut prop_entries = vec![
                (
                    mneme_core::Symbol::from("external-id"),
                    mneme_core::Value::string(format!("lab:revision:{rev_scope_key}:{rev}")),
                ),
                (
                    mneme_core::Symbol::from("target-rev"),
                    mneme_core::Value::string(rev.clone()),
                ),
            ];
            if let Some(repo) = &target_repo {
                prop_entries.push((
                    mneme_core::Symbol::from("target-repo"),
                    mneme_core::Value::string(repo.clone()),
                ));
            }
            drafts.push(build_entity_draft(
                rid,
                det_revision_id(&format!("lab:rev:{rid}:v1")),
                None,
                &scope,
                "target_revision",
                &rev_label,
                mneme_core::Value::symbol_dictionary(prop_entries),
            ));
        }
        Some(rid)
    } else {
        None
    };

    // 5. Verdict / Run Receipt Entity (`oracle_verdict`)
    let verdict_id = det_record_id(&format!(
        "lab:verdict:{lab_name}:{suite}:{}",
        metrics_digest.to_hex()
    ));
    let verdict_rev_tag = target_rev.as_deref().unwrap_or("unpinned");
    let verdict_label = format!(
        "{lab_name}/{suite}@{verdict_rev_tag} [{}]",
        outcome.symbol()
    );
    let mut source_pins_json = Vec::with_capacity(loaded.artifacts.len());

    // 6. Immutable BLAKE3 `SourceRevision` blobs for inputs, results, optional public_tasks & summary.md
    for artifact in loaded.artifacts {
        let src_id = det_record_id(&format!(
            "lab:source:{lab_name}:{suite}:{}:{}",
            metrics_digest.to_hex(),
            artifact.filename
        ));
        let src_rev = det_revision_id(&format!(
            "lab:source-rev:{src_id}:{}",
            artifact.digest.to_hex()
        ));
        source_pins_json.push(serde_json::json!({
            "filename": artifact.filename,
            "mediaType": artifact.media_type,
            "recordId": src_id.to_hex(),
            "revisionId": src_rev.to_hex(),
            "digest": artifact.digest.to_hex(),
            "algorithm": artifact.digest.algorithm().symbol(),
            "bytes": artifact.bytes.len(),
        }));
        if should_emit(src_id, &existing_by_id, &mut emitted_ids) {
            let media_sym = mneme_core::Symbol::from(artifact.media_type);
            let byte_len = u64::try_from(artifact.bytes.len()).map_err(|_| {
                crate::CliError::Message(format!(
                    "artifact {} length exceeds u64",
                    artifact.filename
                ))
            })?;
            let retained =
                mneme_core::RetainedSource::new(artifact.digest, byte_len, media_sym.clone())
                    .map_err(|message| crate::CliError::Message(message.to_owned()))?;
            let src_payload = mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("content"),
                    mneme_core::SourceContent::Retained(retained).to_value(),
                ),
                (
                    mneme_core::Symbol::from("acquisition"),
                    mneme_core::Acquisition::Imported.to_value(),
                ),
                (
                    mneme_core::Symbol::from("entity"),
                    local_entity_ref(verdict_id),
                ),
                (
                    mneme_core::Symbol::from("path-hint"),
                    mneme_core::Value::string(format!(
                        "{lab_name}/{suite}/{}/{}",
                        metrics_digest.to_hex(),
                        artifact.filename
                    )),
                ),
            ]);
            drafts.push(mneme_store::RecordDraft {
                schema_version: SOURCE_REVISION_SCHEMA_VERSION,
                kind: mneme_core::RecordKind::SourceRevision,
                record_id: src_id,
                revision_id: src_rev,
                predecessor: None,
                scope: scope.clone(),
                payload: src_payload,
            });
            if staged_blob_digests.insert(artifact.digest) {
                source_blobs.push(mneme_store::SourceBlobDraft::inline(
                    artifact.bytes,
                    media_sym,
                ));
            }
        }
    }

    if should_emit(verdict_id, &existing_by_id, &mut emitted_ids) {
        let blocker_count = i64::try_from(blockers.len()).map_err(|_| {
            crate::CliError::Message("detected blocker count exceeds i64".to_owned())
        })?;
        let mut prop_entries = vec![
            (
                mneme_core::Symbol::from("schema"),
                mneme_core::Value::string(LAB_RUN_SCHEMA),
            ),
            (
                mneme_core::Symbol::from("receipt-kind"),
                mneme_core::Value::symbol("lab_run"),
            ),
            (
                mneme_core::Symbol::from("oracle-kind"),
                mneme_core::Value::symbol("lab_run"),
            ),
            (
                mneme_core::Symbol::from("lab"),
                mneme_core::Value::string(lab_name.clone()),
            ),
            (
                mneme_core::Symbol::from("suite"),
                mneme_core::Value::string(suite.clone()),
            ),
            (
                mneme_core::Symbol::from("layout"),
                mneme_core::Value::string(loaded.layout.name()),
            ),
            (
                mneme_core::Symbol::from("outcome"),
                mneme_core::Value::symbol(outcome.symbol()),
            ),
            (
                mneme_core::Symbol::from("metrics-digest"),
                mneme_core::Value::string(metrics_digest.to_hex()),
            ),
            (
                mneme_core::Symbol::from("inputs-digest"),
                mneme_core::Value::string(loaded.inputs_digest.to_hex()),
            ),
            (
                mneme_core::Symbol::from("results-digest"),
                mneme_core::Value::string(loaded.results_digest.to_hex()),
            ),
            (
                mneme_core::Symbol::from("blocker-count"),
                mneme_core::Value::integer(blocker_count),
            ),
            (
                mneme_core::Symbol::from("status"),
                mneme_core::Value::symbol("proposed"),
            ),
        ];
        if let Some(summary_digest) = &loaded.summary_digest {
            prop_entries.push((
                mneme_core::Symbol::from("summary-digest"),
                mneme_core::Value::string(summary_digest.to_hex()),
            ));
        }
        if let Some(repo) = &target_repo {
            prop_entries.push((
                mneme_core::Symbol::from("target-repo"),
                mneme_core::Value::string(repo.clone()),
            ));
        }
        if let Some(rev) = &target_rev {
            prop_entries.push((
                mneme_core::Symbol::from("target-rev"),
                mneme_core::Value::string(rev.clone()),
            ));
        }
        if let Some(toolchain) = &toolchain_digest {
            prop_entries.push((
                mneme_core::Symbol::from("toolchain-digest"),
                mneme_core::Value::string(toolchain.clone()),
            ));
        }
        drafts.push(build_entity_draft(
            verdict_id,
            det_revision_id(&format!("lab:rev:{verdict_id}:v1")),
            None,
            &scope,
            "oracle_verdict",
            &verdict_label,
            mneme_core::Value::symbol_dictionary(prop_entries),
        ));
    }

    // 7. Relations linking Verdict -> Lab, Verdict -> Target, and Revision lineage
    let published_rel_id = det_record_id(&format!("lab:rel:published_by:{verdict_id}:{lab_id}"));
    if should_emit(published_rel_id, &existing_by_id, &mut emitted_ids) {
        drafts.push(build_relation_draft(
            published_rel_id,
            det_revision_id(&format!("lab:rev:{published_rel_id}:v1")),
            None,
            &scope,
            "published_by",
            verdict_id,
            lab_id,
            mneme_core::Value::symbol_dictionary([]),
        ));
    }

    let outcome_rel_type = outcome.relation_type();
    let verdict_rel_id = det_record_id(&format!(
        "lab:rel:{outcome_rel_type}:{verdict_id}:{target_id}"
    ));
    if should_emit(verdict_rel_id, &existing_by_id, &mut emitted_ids) {
        let props = mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("metrics-digest"),
                mneme_core::Value::string(metrics_digest.to_hex()),
            ),
            (
                mneme_core::Symbol::from("outcome"),
                mneme_core::Value::symbol(outcome.symbol()),
            ),
            (
                mneme_core::Symbol::from("status"),
                mneme_core::Value::symbol("proposed"),
            ),
        ]);
        drafts.push(build_relation_draft(
            verdict_rel_id,
            det_revision_id(&format!("lab:rev:{verdict_rel_id}:v1")),
            None,
            &scope,
            outcome_rel_type,
            verdict_id,
            target_id,
            props,
        ));
    }

    if let Some(rev_id) = rev_entity_id {
        let tested_at_id = det_record_id(&format!("lab:rel:tested_at_rev:{verdict_id}:{rev_id}"));
        if should_emit(tested_at_id, &existing_by_id, &mut emitted_ids) {
            drafts.push(build_relation_draft(
                tested_at_id,
                det_revision_id(&format!("lab:rev:{tested_at_id}:v1")),
                None,
                &scope,
                "tested_at_rev",
                verdict_id,
                rev_id,
                mneme_core::Value::symbol_dictionary([]),
            ));
        }

        // Advance `current_rev(TargetId, RevId)` only when target has no current_rev yet
        // or its recorded current_rev points to a different revision.
        let current_rev_rel_id = det_record_id(&format!("lab:rel:current_rev:{target_id}"));
        let existing_current_rev = existing_by_id.get(&current_rev_rel_id).copied();
        let previous_rev_target = existing_current_rev.and_then(|env| extract_local_ref(env, "to"));
        let needs_current_rev_update = previous_rev_target != Some(rev_id);
        if needs_current_rev_update && emitted_ids.insert(current_rev_rel_id) {
            let revision_id = det_revision_id(&format!(
                "lab:rev:{current_rev_rel_id}:to:{rev_id}:seq:{next_sequence}"
            ));
            drafts.push(build_relation_draft(
                current_rev_rel_id,
                revision_id,
                existing_current_rev.map(|env| env.revision_id),
                &scope,
                "current_rev",
                target_id,
                rev_id,
                mneme_core::Value::symbol_dictionary([]),
            ));
            if let Some(prev_rev_id) = previous_rev_target
                && prev_rev_id != rev_id
            {
                let supersedes_id =
                    det_record_id(&format!("lab:rel:supersedes_rev:{rev_id}:{prev_rev_id}"));
                if should_emit(supersedes_id, &existing_by_id, &mut emitted_ids) {
                    drafts.push(build_relation_draft(
                        supersedes_id,
                        det_revision_id(&format!("lab:rev:{supersedes_id}:v1")),
                        None,
                        &scope,
                        "supersedes_rev",
                        rev_id,
                        prev_rev_id,
                        mneme_core::Value::symbol_dictionary([]),
                    ));
                }
            }
        }
    }

    // 8. Strictly `proposed` `denied_because(TargetId, BlockerId)` + `Proposal` records
    let mut blockers_json = Vec::new();
    for blocker in &blockers {
        let blocker_id = det_record_id(&format!("lab:blocker:{lab_name}:{suite}:{}", blocker.key));
        let blocker_label = format!("{lab_name}/{suite}: {} ({})", blocker.key, blocker.reason);
        if should_emit(blocker_id, &existing_by_id, &mut emitted_ids) {
            let severity_sym = match blocker.severity {
                BlockerSeverity::NoGo => "no_go",
                BlockerSeverity::Falsified => "falsified",
            };
            let props = mneme_core::Value::symbol_dictionary([
                (
                    mneme_core::Symbol::from("blocker-key"),
                    mneme_core::Value::string(blocker.key.clone()),
                ),
                (
                    mneme_core::Symbol::from("lab"),
                    mneme_core::Value::string(lab_name.clone()),
                ),
                (
                    mneme_core::Symbol::from("reason"),
                    mneme_core::Value::string(blocker.reason.clone()),
                ),
                (
                    mneme_core::Symbol::from("severity"),
                    mneme_core::Value::symbol(severity_sym),
                ),
                (
                    mneme_core::Symbol::from("status"),
                    mneme_core::Value::symbol("proposed"),
                ),
                (
                    mneme_core::Symbol::from("suite"),
                    mneme_core::Value::string(suite.clone()),
                ),
            ]);
            drafts.push(build_entity_draft(
                blocker_id,
                det_revision_id(&format!("lab:rev:{blocker_id}:v1")),
                None,
                &scope,
                "blocker",
                &blocker_label,
                props,
            ));
        }

        let denied_rel_id =
            det_record_id(&format!("lab:rel:denied_because:{target_id}:{blocker_id}"));
        if should_emit(denied_rel_id, &existing_by_id, &mut emitted_ids) {
            let props = mneme_core::Value::symbol_dictionary([
                (
                    mneme_core::Symbol::from("metrics-digest"),
                    mneme_core::Value::string(metrics_digest.to_hex()),
                ),
                (
                    mneme_core::Symbol::from("reason"),
                    mneme_core::Value::string(blocker.reason.clone()),
                ),
                // Non-promotion invariant: lab blockers are strictly proposed.
                (
                    mneme_core::Symbol::from("status"),
                    mneme_core::Value::symbol("proposed"),
                ),
                (
                    mneme_core::Symbol::from("verdict"),
                    mneme_core::Value::string(verdict_id.to_hex()),
                ),
            ]);
            drafts.push(build_relation_draft(
                denied_rel_id,
                det_revision_id(&format!("lab:rev:{denied_rel_id}:v1")),
                None,
                &scope,
                "denied_because",
                target_id,
                blocker_id,
                props,
            ));
        }

        let evidenced_rel_id = det_record_id(&format!(
            "lab:rel:blocker_evidenced_by:{blocker_id}:{verdict_id}"
        ));
        if should_emit(evidenced_rel_id, &existing_by_id, &mut emitted_ids) {
            let props = mneme_core::Value::symbol_dictionary([(
                mneme_core::Symbol::from("status"),
                mneme_core::Value::symbol("proposed"),
            )]);
            drafts.push(build_relation_draft(
                evidenced_rel_id,
                det_revision_id(&format!("lab:rev:{evidenced_rel_id}:v1")),
                None,
                &scope,
                "blocker_evidenced_by",
                blocker_id,
                verdict_id,
                props,
            ));
        }

        let proposal_id = det_record_id(&format!("lab:proposal:denied_because:{denied_rel_id}"));
        if should_emit(proposal_id, &existing_by_id, &mut emitted_ids) {
            let rationale = format!(
                "lab run {lab_name}/{suite} ({}) detected blocker {}: {}",
                metrics_digest.to_hex(),
                blocker.key,
                blocker.reason
            );
            let payload = mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("proposal-kind"),
                    mneme_core::Value::symbol("denied_because"),
                ),
                (
                    mneme_core::Symbol::from("candidate"),
                    local_relation_ref(denied_rel_id),
                ),
                (
                    mneme_core::Symbol::from("rationale"),
                    mneme_core::Value::string(rationale),
                ),
                (
                    mneme_core::Symbol::from("status"),
                    mneme_core::Value::symbol("proposed"),
                ),
            ]);
            drafts.push(mneme_store::RecordDraft {
                schema_version: PROPOSAL_SCHEMA_VERSION,
                kind: mneme_core::RecordKind::Proposal,
                record_id: proposal_id,
                revision_id: det_revision_id(&format!("lab:rev:{proposal_id}:v1")),
                predecessor: None,
                scope: scope.clone(),
                payload,
            });
        }

        blockers_json.push(serde_json::json!({
            "key": blocker.key,
            "reason": blocker.reason,
            "blockerId": blocker_id.to_hex(),
            "deniedRelationId": denied_rel_id.to_hex(),
            "proposalId": proposal_id.to_hex(),
            "status": "proposed",
        }));
    }

    let records_written = drafts.len();
    let blobs_written = source_blobs.len();
    let (committed, replayed, final_revision) = if drafts.is_empty() {
        (false, true, snapshot.revision)
    } else {
        let outcome_commit = workspace
            .commit(mneme_store::CommitCommand {
                base: snapshot.revision,
                actor: actor.clone(),
                scope: scope.clone(),
                idempotency_key: idempotency_key.clone(),
                records: drafts,
                source_blobs,
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        let is_replay = outcome_commit.sequence <= snapshot.sequence;
        (!is_replay, is_replay, outcome_commit.revision)
    };

    let report = serde_json::json!({
        "schema": LAB_RUN_SCHEMA,
        "lab": lab_name,
        "suite": suite,
        "layout": loaded.layout.name(),
        "scope": scope.to_string(),
        "actor": actor,
        "idempotencyKey": idempotency_key,
        "targetRepo": target_repo,
        "targetRev": target_rev,
        "toolchainDigest": toolchain_digest,
        "metricsDigest": metrics_digest.to_hex(),
        "inputsDigest": loaded.inputs_digest.to_hex(),
        "resultsDigest": loaded.results_digest.to_hex(),
        "summaryDigest": loaded.summary_digest.map(|d| d.to_hex()),
        "outcome": outcome.symbol(),
        "verdictRelation": outcome_rel_type,
        "committed": committed,
        "replayed": replayed,
        "baseRevision": snapshot.revision.to_hex(),
        "revision": final_revision.to_hex(),
        "recordsWritten": records_written,
        "blobsWritten": blobs_written,
        "entities": {
            "labId": lab_id.to_hex(),
            "targetId": target_id.to_hex(),
            "repoId": repo_id.map(|id| id.to_hex()),
            "targetRevisionId": rev_entity_id.map(|id| id.to_hex()),
            "verdictId": verdict_id.to_hex(),
        },
        "sources": source_pins_json,
        "proposedBlockers": blockers_json,
    });
    crate::print_json(&report)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_frontier(args: FrontierArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let scope = crate::parse_scope_id(&args.scope)?;
    let bundle = match &args.rules {
        Some(path) => crate::datalogcmd::read_bundle(path)?,
        None => crate::datalogcmd::parse_bundle_text(DEFAULT_RULES_JSON)?,
    };
    let pinned_revision = match args.at.as_deref() {
        Some(hex) => Some(
            mneme_core::WorkspaceRevisionId::from_hex(hex)
                .map_err(|message| crate::CliError::Message(message.to_owned()))?,
        ),
        None => None,
    };

    // Strictly read-only workspace access: zero writes, zero lock contention.
    let mut workspace =
        mneme_store::Workspace::open_read_only(&args.vault_root, crate::workspace_config())
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let revision = match pinned_revision {
        Some(rev) => rev,
        None => workspace
            .current_revision()
            .map_err(|error| crate::CliError::Message(error.to_string()))?,
    };

    let limits = args.limits.limits();
    let mut service = mneme_datalog::Service::new(&mut workspace);
    let build = service
        .build(mneme_datalog::BuildRequest {
            actor: "lab-frontier".to_owned(),
            scope: scope.clone(),
            revision,
            bundle,
            limits,
            publish: false,
            incomplete_extents: BTreeSet::new(),
            cancellation: None,
            access: mneme_memory::Access::Operator,
            at: None,
        })
        .map_err(crate::datalogcmd::structured_error)?;

    let staleness = if pinned_revision.is_some() {
        StalenessPolicy::AllowPinnedRevision
    } else {
        StalenessPolicy::RejectStale
    };
    let relations = read_frontier_relations(&mut service, &build, args.limit, staleness)?;
    let snapshot = workspace
        .snapshot_at(relations.stale_result.served_revision, None)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let entity_index = index_scope_entities(&snapshot.records, &scope);
    crate::print_json(&frontier_json(&scope, &build, relations, &entity_index))?;
    Ok(std::process::ExitCode::SUCCESS)
}

struct FrontierRelations {
    stale_result: mneme_datalog::QueryResult,
    unblocked_result: mneme_datalog::QueryResult,
    blockers_result: mneme_datalog::QueryResult,
    open_retests_result: mneme_datalog::QueryResult,
}

fn read_frontier_relations(
    service: &mut mneme_datalog::Service<'_>,
    build: &mneme_datalog::Build,
    max_rows: usize,
    staleness: StalenessPolicy,
) -> Result<FrontierRelations, crate::CliError> {
    Ok(FrontierRelations {
        stale_result: query_relation(service, build, "stale_lab_verdict", max_rows, staleness)?,
        unblocked_result: query_relation(
            service,
            build,
            "unblocked_lab_retest",
            max_rows,
            staleness,
        )?,
        blockers_result: query_relation(service, build, "lab_no_go_blocker", max_rows, staleness)?,
        open_retests_result: query_relation(
            service,
            build,
            "open_lab_target_retest",
            max_rows,
            staleness,
        )?,
    })
}

fn frontier_json(
    scope: &mneme_core::ScopeId,
    build: &mneme_datalog::Build,
    relations: FrontierRelations,
    entity_index: &BTreeMap<mneme_core::RecordId, EntityMeta<'_>>,
) -> serde_json::Value {
    let FrontierRelations {
        stale_result,
        unblocked_result,
        blockers_result,
        open_retests_result,
    } = relations;
    let stale_rows = format_stale_verdicts(&stale_result, entity_index);
    let unblocked_rows = format_unblocked_retests(&unblocked_result, entity_index);
    let blocker_rows = format_active_blockers(&blockers_result, entity_index);
    let open_retest_targets = collect_open_retest_pairs(&open_retests_result);

    let campaign_candidates = build_campaign_candidates(
        &stale_rows,
        &unblocked_rows,
        &blocker_rows,
        &open_retest_targets,
        entity_index,
    );

    let is_exhaustive = stale_result.exhaustive
        && unblocked_result.exhaustive
        && blockers_result.exhaustive
        && open_retests_result.exhaustive;
    let is_truncated = stale_result.truncated
        || unblocked_result.truncated
        || blockers_result.truncated
        || open_retests_result.truncated;
    let overall_status = combine_status(&[
        stale_result.status.name(),
        unblocked_result.status.name(),
        blockers_result.status.name(),
        open_retests_result.status.name(),
    ]);
    let build_work = build.work();
    let total_query_work = stale_result
        .work
        .saturating_add(unblocked_result.work)
        .saturating_add(blockers_result.work)
        .saturating_add(open_retests_result.work);

    serde_json::json!({
        "schema": LAB_FRONTIER_SCHEMA,
        "scope": scope.to_string(),
        "requestedRevision": stale_result.requested_revision.to_hex(),
        "servedRevision": stale_result.served_revision.to_hex(),
        "stale": stale_result.stale,
        "generation": stale_result.context.eligibility_generation,
        "ruleBundle": {
            "id": stale_result.context.rule_bundle_id,
            "version": stale_result.context.rule_bundle_version,
        },
        "status": overall_status,
        "exhaustive": is_exhaustive,
        "truncated": is_truncated,
        "work": {
            "build": build_work,
            "queries": {
                "stale_lab_verdict": stale_result.work,
                "unblocked_lab_retest": unblocked_result.work,
                "lab_no_go_blocker": blockers_result.work,
                "open_lab_target_retest": open_retests_result.work,
            },
            "total": build_work.saturating_add(total_query_work),
        },
        "coverage": crate::datalogcmd::coverage_json(&stale_result.coverage),
        "relations": {
            "stale_lab_verdict": relation_honesty_json(&stale_result),
            "unblocked_lab_retest": relation_honesty_json(&unblocked_result),
            "lab_no_go_blocker": relation_honesty_json(&blockers_result),
            "open_lab_target_retest": relation_honesty_json(&open_retests_result),
        },
        "staleLabVerdicts": stale_rows,
        "unblockedLabRetests": unblocked_rows,
        "activeNoGoBlockers": blocker_rows,
        "campaignCandidates": campaign_candidates,
    })
}

fn query_relation(
    service: &mut mneme_datalog::Service<'_>,
    build: &mneme_datalog::Build,
    relation: &str,
    limit: usize,
    staleness: StalenessPolicy,
) -> Result<mneme_datalog::QueryResult, crate::CliError> {
    let mut query = mneme_datalog::Query::all(relation.to_owned(), limit);
    query.allow_stale = staleness == StalenessPolicy::AllowPinnedRevision;
    service
        .query_build(build, query)
        .map_err(crate::datalogcmd::structured_error)
}

fn relation_honesty_json(result: &mneme_datalog::QueryResult) -> serde_json::Value {
    serde_json::json!({
        "status": result.status.name(),
        "exhaustive": result.exhaustive,
        "truncated": result.truncated,
        "absenceEstablished": result.absence_established,
        "reason": result.reason,
        "work": result.work,
        "rowCount": result.rows.len(),
    })
}

fn combine_status(statuses: &[&'static str]) -> &'static str {
    for &status in statuses {
        if status != "complete" {
            return status;
        }
    }
    "complete"
}

struct EntityMeta<'a> {
    label: &'a str,
    lab: Option<&'a str>,
    suite: Option<&'a str>,
    target_repo: Option<&'a str>,
    target_rev: Option<&'a str>,
}

fn index_scope_entities<'a>(
    records: &'a [mneme_core::RecordEnvelope],
    scope: &mneme_core::ScopeId,
) -> BTreeMap<mneme_core::RecordId, EntityMeta<'a>> {
    let keys = ["lab", "suite", "target-repo", "target-rev"].map(mneme_core::Value::symbol);
    records
        .iter()
        .filter(|record| record.scope == *scope && record.kind == mneme_core::RecordKind::Entity)
        .map(|record| (record.record_id, entity_metadata(record, &keys)))
        .collect()
}

fn entity_metadata<'a>(
    record: &'a mneme_core::RecordEnvelope,
    keys: &[mneme_core::Value; 4],
) -> EntityMeta<'a> {
    let props = record
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary);
    let [lab, suite, target_repo, target_rev] = keys.each_ref().map(|key| {
        props
            .and_then(|dict| dict.get(key))
            .and_then(mneme_core::Value::as_string)
    });
    EntityMeta {
        label: record
            .payload
            .get("label")
            .and_then(mneme_core::Value::as_string)
            .unwrap_or(""),
        lab,
        suite,
        target_repo,
        target_rev,
    }
}

fn format_stale_verdicts(
    result: &mneme_datalog::QueryResult,
    entities: &BTreeMap<mneme_core::RecordId, EntityMeta<'_>>,
) -> Vec<serde_json::Value> {
    let mut rows = Vec::with_capacity(result.rows.len());
    for row in &result.rows {
        let Some(verdict_id) = row.values.first().and_then(record_id_from_value) else {
            continue;
        };
        let Some(target_id) = row.values.get(1).and_then(record_id_from_value) else {
            continue;
        };
        let Some(tested_rev_id) = row.values.get(2).and_then(record_id_from_value) else {
            continue;
        };
        let Some(head_rev_id) = row.values.get(3).and_then(record_id_from_value) else {
            continue;
        };
        let verdict_meta = entities.get(&verdict_id);
        let target_meta = entities.get(&target_id);
        let tested_meta = entities.get(&tested_rev_id);
        let head_meta = entities.get(&head_rev_id);
        rows.push((
            (
                target_id.to_hex(),
                verdict_id.to_hex(),
                tested_rev_id.to_hex(),
                head_rev_id.to_hex(),
            ),
            serde_json::json!({
                "verdictId": verdict_id.to_hex(),
                "verdictLabel": verdict_meta.map(|m| m.label),
                "targetId": target_id.to_hex(),
                "targetLabel": target_meta.map(|m| m.label),
                "lab": target_meta.and_then(|m| m.lab).or_else(|| verdict_meta.and_then(|m| m.lab)),
                "suite": target_meta.and_then(|m| m.suite).or_else(|| verdict_meta.and_then(|m| m.suite)),
                "targetRepo": target_meta.and_then(|m| m.target_repo),
                "testedRevId": tested_rev_id.to_hex(),
                "testedRev": tested_meta.and_then(|m| m.target_rev).or_else(|| tested_meta.map(|m| m.label)),
                "testedRevLabel": tested_meta.map(|m| m.label),
                "headRevId": head_rev_id.to_hex(),
                "headRev": head_meta.and_then(|m| m.target_rev).or_else(|| head_meta.map(|m| m.label)),
                "headRevLabel": head_meta.map(|m| m.label),
                "epistemic": row.epistemic.name(),
                "supports": row.supports.iter().map(crate::datalogcmd::support_summary_json).collect::<Vec<_>>(),
                "supportTruncated": row.support_truncated,
            }),
        ));
    }
    rows.sort_by(|left, right| left.0.cmp(&right.0));
    rows.into_iter().map(|(_, value)| value).collect()
}

fn format_unblocked_retests(
    result: &mneme_datalog::QueryResult,
    entities: &BTreeMap<mneme_core::RecordId, EntityMeta<'_>>,
) -> Vec<serde_json::Value> {
    let mut rows = Vec::with_capacity(result.rows.len());
    for row in &result.rows {
        let Some(target_id) = row.values.first().and_then(record_id_from_value) else {
            continue;
        };
        let Some(blocker_id) = row.values.get(1).and_then(record_id_from_value) else {
            continue;
        };
        let Some(unblocker_id) = row.values.get(2).and_then(record_id_from_value) else {
            continue;
        };
        let target_meta = entities.get(&target_id);
        let blocker_meta = entities.get(&blocker_id);
        let unblocker_meta = entities.get(&unblocker_id);
        rows.push((
            (
                target_id.to_hex(),
                blocker_id.to_hex(),
                unblocker_id.to_hex(),
            ),
            serde_json::json!({
                "targetId": target_id.to_hex(),
                "targetLabel": target_meta.map(|m| m.label),
                "lab": target_meta.and_then(|m| m.lab),
                "suite": target_meta.and_then(|m| m.suite),
                "targetRepo": target_meta.and_then(|m| m.target_repo),
                "blockerId": blocker_id.to_hex(),
                "blockerLabel": blocker_meta.map(|m| m.label),
                "unblockerId": unblocker_id.to_hex(),
                "unblockerLabel": unblocker_meta.map(|m| m.label),
                "epistemic": row.epistemic.name(),
                "supports": row.supports.iter().map(crate::datalogcmd::support_summary_json).collect::<Vec<_>>(),
                "supportTruncated": row.support_truncated,
            }),
        ));
    }
    rows.sort_by(|left, right| left.0.cmp(&right.0));
    rows.into_iter().map(|(_, value)| value).collect()
}

fn format_active_blockers(
    result: &mneme_datalog::QueryResult,
    entities: &BTreeMap<mneme_core::RecordId, EntityMeta<'_>>,
) -> Vec<serde_json::Value> {
    let mut rows = Vec::with_capacity(result.rows.len());
    for row in &result.rows {
        let Some(target_id) = row.values.first().and_then(record_id_from_value) else {
            continue;
        };
        let Some(blocker_id) = row.values.get(1).and_then(record_id_from_value) else {
            continue;
        };
        let Some(verdict_id) = row.values.get(2).and_then(record_id_from_value) else {
            continue;
        };
        let target_meta = entities.get(&target_id);
        let blocker_meta = entities.get(&blocker_id);
        let verdict_meta = entities.get(&verdict_id);
        rows.push((
            (target_id.to_hex(), blocker_id.to_hex(), verdict_id.to_hex()),
            serde_json::json!({
                "targetId": target_id.to_hex(),
                "targetLabel": target_meta.map(|m| m.label),
                "lab": target_meta.and_then(|m| m.lab),
                "suite": target_meta.and_then(|m| m.suite),
                "targetRepo": target_meta.and_then(|m| m.target_repo),
                "blockerId": blocker_id.to_hex(),
                "blockerLabel": blocker_meta.map(|m| m.label),
                "verdictId": verdict_id.to_hex(),
                "verdictLabel": verdict_meta.map(|m| m.label),
                "epistemic": row.epistemic.name(),
                "supports": row.supports.iter().map(crate::datalogcmd::support_summary_json).collect::<Vec<_>>(),
                "supportTruncated": row.support_truncated,
            }),
        ));
    }
    rows.sort_by(|left, right| left.0.cmp(&right.0));
    rows.into_iter().map(|(_, value)| value).collect()
}

fn collect_open_retest_pairs(
    result: &mneme_datalog::QueryResult,
) -> BTreeSet<(mneme_core::RecordId, mneme_core::RecordId)> {
    let mut pairs = BTreeSet::new();
    for row in &result.rows {
        if let (Some(target_id), Some(head_rev_id)) = (
            row.values.first().and_then(record_id_from_value),
            row.values.get(1).and_then(record_id_from_value),
        ) {
            pairs.insert((target_id, head_rev_id));
        }
    }
    pairs
}

fn build_campaign_candidates(
    stale_rows: &[serde_json::Value],
    unblocked_rows: &[serde_json::Value],
    blocker_rows: &[serde_json::Value],
    open_retest_targets: &BTreeSet<(mneme_core::RecordId, mneme_core::RecordId)>,
    entities: &BTreeMap<mneme_core::RecordId, EntityMeta<'_>>,
) -> Vec<serde_json::Value> {
    let mut candidates = Vec::with_capacity(
        unblocked_rows
            .len()
            .saturating_add(open_retest_targets.len()),
    );
    let mut seen_stale_pairs: BTreeSet<(String, String)> = BTreeSet::new();

    // Priority 1: Unblocked retests where a mitigator exists and has not been retested.
    candidates.extend(unblocked_rows.iter().map(unblocked_candidate));

    // Priority 2: Targets with a newer head revision lacking a verdict at that head revision.
    for (target_id, head_rev_id) in open_retest_targets {
        let target_hex = target_id.to_hex();
        let head_hex = head_rev_id.to_hex();
        seen_stale_pairs.insert((target_hex.clone(), head_hex.clone()));
        let target_meta = entities.get(target_id);
        let head_meta = entities.get(head_rev_id);
        candidates.push(serde_json::json!({
            "kind": "stale_verdict_retest",
            "priority": PRIORITY_STALE_VERDICT_RETEST,
            "lab": target_meta.and_then(|m| m.lab),
            "suite": target_meta.and_then(|m| m.suite),
            "targetId": target_hex,
            "targetLabel": target_meta.map(|m| m.label),
            "targetRepo": target_meta.and_then(|m| m.target_repo),
            "targetRev": head_meta.and_then(|m| m.target_rev).or_else(|| head_meta.map(|m| m.label)),
            "reason": "target head revision has no committed lab verdict yet",
            "evidence": {
                "headRevId": head_hex,
                "headRevLabel": head_meta.map(|m| m.label),
            },
            "nonPromotion": "proposed_only",
        }));
    }

    // Also surface stale verdicts whose (target, headRev) was not already emitted above.
    for row in stale_rows {
        let target_hex = row["targetId"].as_str().unwrap_or("").to_owned();
        let head_hex = row["headRevId"].as_str().unwrap_or("").to_owned();
        if !seen_stale_pairs.insert((target_hex, head_hex)) {
            continue;
        }
        candidates.push(stale_candidate(row));
    }

    // Priority 3: Active unmitigated/unretested no-go blockers needing investigation or mitigation.
    let mut seen_blockers = BTreeSet::new();
    for row in blocker_rows {
        let target_hex = row["targetId"].as_str().unwrap_or("");
        let blocker_hex = row["blockerId"].as_str().unwrap_or("");
        if !seen_blockers.insert((target_hex, blocker_hex)) {
            continue;
        }
        candidates.push(blocker_candidate(row));
    }

    candidates
}

fn unblocked_candidate(row: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "kind": "unblocked_retest",
        "priority": PRIORITY_UNBLOCKED_RETEST,
        "lab": row["lab"],
        "suite": row["suite"],
        "targetId": row["targetId"],
        "targetLabel": row["targetLabel"],
        "targetRepo": row["targetRepo"],
        "reason": "mitigation available for active denied_because blocker without retested_with receipt",
        "evidence": {
            "blockerId": row["blockerId"],
            "blockerLabel": row["blockerLabel"],
            "unblockerId": row["unblockerId"],
            "unblockerLabel": row["unblockerLabel"],
        },
        "nonPromotion": "proposed_only",
    })
}

fn stale_candidate(row: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "kind": "stale_verdict_retest",
        "priority": PRIORITY_STALE_VERDICT_RETEST,
        "lab": row["lab"],
        "suite": row["suite"],
        "targetId": row["targetId"],
        "targetLabel": row["targetLabel"],
        "targetRepo": row["targetRepo"],
        "targetRev": row["headRev"],
        "reason": "prior lab verdict disagrees with current head or superseding revision",
        "evidence": {
            "verdictId": row["verdictId"],
            "testedRevId": row["testedRevId"],
            "testedRev": row["testedRev"],
            "headRevId": row["headRevId"],
            "headRev": row["headRev"],
        },
        "nonPromotion": "proposed_only",
    })
}

fn blocker_candidate(row: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "kind": "active_no_go_blocker",
        "priority": PRIORITY_ACTIVE_NO_GO_BLOCKER,
        "lab": row["lab"],
        "suite": row["suite"],
        "targetId": row["targetId"],
        "targetLabel": row["targetLabel"],
        "targetRepo": row["targetRepo"],
        "reason": "active proposed denied_because blocker remains unretested",
        "evidence": {
            "blockerId": row["blockerId"],
            "blockerLabel": row["blockerLabel"],
            "verdictId": row["verdictId"],
        },
        "nonPromotion": "proposed_only",
    })
}

fn load_and_validate_run_dir(run_dir: &std::path::Path) -> Result<LoadedLabRun, crate::CliError> {
    let dir_meta = std::fs::metadata(run_dir).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot access lab run directory {}: {error}",
            run_dir.display()
        ))
    })?;
    if !dir_meta.is_dir() {
        return Err(crate::CliError::Message(format!(
            "lab run path {} is not a directory",
            run_dir.display()
        )));
    }
    let canonical_dir = std::fs::canonicalize(run_dir).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot canonicalize lab run directory {}: {error}",
            run_dir.display()
        ))
    })?;

    // Strictly fail closed when COMPLETE marker is absent or escapes `<RUN_DIR>`.
    let complete_marker = read_confined_file(&canonical_dir, run_dir, "COMPLETE")?;
    if complete_marker.is_none() {
        return Err(crate::CliError::Message(format!(
            "refusing incomplete lab run: missing COMPLETE marker in {}",
            run_dir.display()
        )));
    }

    let inputs_raw = read_confined_file(&canonical_dir, run_dir, "inputs.json")?;
    let results_raw = read_confined_file(&canonical_dir, run_dir, "results.json")?;
    let qualification_raw = read_confined_file(&canonical_dir, run_dir, "qualification.json")?;
    let receipt_raw = read_confined_file(&canonical_dir, run_dir, "receipt.json")?;
    let public_tasks_raw = read_confined_file(&canonical_dir, run_dir, "public_tasks.json")?;
    let run_raw = read_confined_file(&canonical_dir, run_dir, "run.json")?;
    let sample_raw = read_confined_file(&canonical_dir, run_dir, "sample.json")?;
    let summary_raw = read_confined_file(&canonical_dir, run_dir, "summary.md")?;

    let (
        layout,
        primary_inputs_name,
        primary_inputs_bytes,
        primary_results_name,
        primary_results_bytes,
        extra_json,
    ) = if let (Some(inputs_bytes), Some(results_bytes)) = (inputs_raw, results_raw) {
        (
            LabLayout::Standard,
            "inputs.json",
            inputs_bytes,
            "results.json",
            results_bytes,
            None,
        )
    } else if let Some(qual_bytes) = qualification_raw {
        if let Some(receipt_bytes) = receipt_raw {
            let extra = public_tasks_raw.map(|bytes| ("public_tasks.json", bytes));
            (
                LabLayout::Qualification,
                "receipt.json",
                receipt_bytes,
                "qualification.json",
                qual_bytes,
                extra,
            )
        } else if let Some(tasks_bytes) = public_tasks_raw {
            (
                LabLayout::Qualification,
                "public_tasks.json",
                tasks_bytes,
                "qualification.json",
                qual_bytes,
                None,
            )
        } else {
            return Err(crate::CliError::Message(format!(
                "lab run directory {} contains qualification.json but is missing receipt.json or public_tasks.json",
                run_dir.display()
            )));
        }
    } else if let (Some(run_bytes), Some(sample_bytes)) = (run_raw, sample_raw) {
        (
            LabLayout::Trace,
            "run.json",
            run_bytes,
            "sample.json",
            sample_bytes,
            None,
        )
    } else {
        return Err(crate::CliError::Message(format!(
            "lab run directory {} does not match a recognized layout (expected inputs.json+results.json, receipt.json+qualification.json, or run.json+sample.json)",
            run_dir.display()
        )));
    };

    let inputs_json = parse_json_object(primary_inputs_name, &primary_inputs_bytes)?;
    let results_json = parse_json_object(primary_results_name, &primary_results_bytes)?;

    let inputs_digest = mneme_core::ContentDigest::of_source_bytes(&primary_inputs_bytes);
    let results_digest = mneme_core::ContentDigest::of_source_bytes(&primary_results_bytes);

    let mut artifacts = vec![
        LoadedArtifact {
            filename: primary_inputs_name.to_owned(),
            media_type: "application/json",
            bytes: primary_inputs_bytes,
            digest: inputs_digest,
        },
        LoadedArtifact {
            filename: primary_results_name.to_owned(),
            media_type: "application/json",
            bytes: primary_results_bytes,
            digest: results_digest,
        },
    ];

    if let Some((extra_name, extra_bytes)) = extra_json {
        let _: serde_json::Value = serde_json::from_slice(&extra_bytes).map_err(|error| {
            crate::CliError::Message(format!("malformed JSON in {extra_name}: {error}"))
        })?;
        let digest = mneme_core::ContentDigest::of_source_bytes(&extra_bytes);
        artifacts.push(LoadedArtifact {
            filename: extra_name.to_owned(),
            media_type: "application/json",
            bytes: extra_bytes,
            digest,
        });
    }

    let summary_digest = if let Some(summary_bytes) = summary_raw {
        std::str::from_utf8(&summary_bytes).map_err(|error| {
            crate::CliError::Message(format!("summary.md is not valid UTF-8: {error}"))
        })?;
        let digest = mneme_core::ContentDigest::of_source_bytes(&summary_bytes);
        artifacts.push(LoadedArtifact {
            filename: "summary.md".to_owned(),
            media_type: "text/markdown",
            bytes: summary_bytes,
            digest,
        });
        Some(digest)
    } else {
        None
    };

    Ok(LoadedLabRun {
        layout,
        inputs_json,
        results_json,
        inputs_digest,
        results_digest,
        summary_digest,
        artifacts,
    })
}

fn read_confined_file(
    canonical_dir: &std::path::Path,
    run_dir: &std::path::Path,
    filename: &str,
) -> Result<Option<Vec<u8>>, crate::CliError> {
    if filename.contains(['/', '\\']) || matches!(filename, "." | "..") {
        return Err(crate::CliError::Message(format!(
            "invalid relative artifact name {filename:?}"
        )));
    }
    let candidate = run_dir.join(filename);
    let symlink_meta = match std::fs::symlink_metadata(&candidate) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(crate::CliError::Message(format!(
                "cannot inspect {}: {error}",
                candidate.display()
            )));
        }
    };

    let canonical_target = std::fs::canonicalize(&candidate).map_err(|error| {
        crate::CliError::Message(format!(
            "refusing dangling or unreadable symlink {}: {error}",
            candidate.display()
        ))
    })?;
    if !canonical_target.starts_with(canonical_dir) {
        return Err(crate::CliError::Message(format!(
            "refusing symlink escape outside {}: {} -> {}",
            canonical_dir.display(),
            candidate.display(),
            canonical_target.display()
        )));
    }

    let target_meta = if symlink_meta.file_type().is_symlink() {
        std::fs::metadata(&canonical_target).map_err(|error| {
            crate::CliError::Message(format!(
                "cannot stat resolved artifact {}: {error}",
                canonical_target.display()
            ))
        })?
    } else {
        symlink_meta
    };
    if !target_meta.is_file() {
        return Err(crate::CliError::Message(format!(
            "refusing non-regular artifact {}",
            candidate.display()
        )));
    }
    if target_meta.len() > MAX_ARTIFACT_BYTES {
        return Err(crate::CliError::Message(format!(
            "artifact {} exceeds maximum allowed size ({} bytes > {} bytes)",
            candidate.display(),
            target_meta.len(),
            MAX_ARTIFACT_BYTES
        )));
    }

    let bytes = std::fs::read(&canonical_target).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot read {}: {error}",
            canonical_target.display()
        ))
    })?;
    Ok(Some(bytes))
}

fn parse_json_object(name: &str, bytes: &[u8]) -> Result<serde_json::Value, crate::CliError> {
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|error| crate::CliError::Message(format!("malformed JSON in {name}: {error}")))?;
    if !value.is_object() {
        return Err(crate::CliError::Message(format!(
            "expected top-level JSON object in {name}"
        )));
    }
    Ok(value)
}

fn hash_flake_lock(path: &std::path::Path) -> Result<String, crate::CliError> {
    let bytes = std::fs::read(path).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot read --flake-lock {}: {error}",
            path.display()
        ))
    })?;
    Ok(mneme_core::ContentDigest::of_source_bytes(&bytes).to_hex())
}

fn validate_non_empty(flag: &str, value: &str) -> Result<String, crate::CliError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(crate::CliError::Message(format!(
            "{flag} must not be empty"
        )));
    }
    Ok(trimmed.to_owned())
}

const SUITE_KEYS: &[&str] = &[
    "suite_id",
    "suite",
    "scenario_id",
    "scenario",
    "manifest_id",
    "family",
    "attempt_id",
    "task_id",
    "benchmark",
    "name",
];

fn infer_suite(
    inputs: &serde_json::Value,
    results: &serde_json::Value,
    run_dir: &std::path::Path,
) -> String {
    [results, inputs]
        .into_iter()
        .find_map(|doc| {
            first_text_field(doc, SUITE_KEYS)
                .or_else(|| first_text_field(doc.get("acceptance_contract")?, &["contract_id"]))
        })
        .or_else(|| {
            run_dir
                .file_name()
                .and_then(std::ffi::OsStr::to_str)
                .filter(|name| !name.trim().is_empty())
        })
        .unwrap_or("unnamed-suite")
        .to_owned()
}

struct TargetKeys {
    direct: &'static [&'static str],
    nested: &'static [&'static str],
}

const REPOSITORY_KEYS: TargetKeys = TargetKeys {
    direct: &["target_repo", "source_repo", "repo", "repository"],
    nested: &["repo", "repository", "target_repo"],
};
const REVISION_KEYS: TargetKeys = TargetKeys {
    direct: &[
        "target_rev",
        "source_revision",
        "git_rev",
        "commit",
        "rev",
        "mneme_rev",
    ],
    nested: &["rev", "commit", "git_rev", "revision", "sha"],
};
const TARGET_OBJECTS: [&str; 5] = [
    "target",
    "pin",
    "mneme_pin",
    "consumer_revision",
    "producer_revision",
];

fn infer_target_repo(inputs: &serde_json::Value, results: &serde_json::Value) -> Option<String> {
    infer_target_field([inputs, results], &REPOSITORY_KEYS).map(str::to_owned)
}

fn infer_target_rev(inputs: &serde_json::Value, results: &serde_json::Value) -> Option<String> {
    infer_target_field([inputs, results], &REVISION_KEYS).map(str::to_owned)
}

fn infer_target_field<'a>(docs: [&'a serde_json::Value; 2], keys: &TargetKeys) -> Option<&'a str> {
    docs.into_iter().find_map(|doc| {
        first_text_field(doc, keys.direct).or_else(|| {
            TARGET_OBJECTS
                .into_iter()
                .filter_map(|name| doc.get(name))
                .find_map(|obj| first_text_field(obj, keys.nested))
        })
    })
}

fn first_text_field<'a>(doc: &'a serde_json::Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|key| {
        let text = doc.get(*key)?.as_str()?.trim();
        (!text.is_empty()).then_some(text)
    })
}

fn analyze_results(results: &serde_json::Value) -> (LabOutcome, Vec<DetectedBlocker>) {
    let mut blockers: Vec<DetectedBlocker> = Vec::new();
    let mut seen_keys: BTreeSet<String> = BTreeSet::new();

    let mut push_blocker = |key: String, reason: String, severity: BlockerSeverity| {
        if seen_keys.insert(key.clone()) {
            blockers.push(DetectedBlocker {
                key,
                reason,
                severity,
            });
        }
    };

    // Explicit top-level `blockers` / `no_go_reasons` arrays.
    for array_key in ["blockers", "no_go_reasons"] {
        if let Some(items) = results.get(array_key).and_then(serde_json::Value::as_array) {
            for (idx, item) in items.iter().enumerate() {
                if let Some(text) = item.as_str() {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        push_blocker(
                            format!("blocker-{idx}"),
                            trimmed.to_owned(),
                            BlockerSeverity::NoGo,
                        );
                    }
                } else if let Some(obj) = item.as_object() {
                    let key = obj
                        .get("id")
                        .or_else(|| obj.get("key"))
                        .or_else(|| obj.get("name"))
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("blocker-{idx}"));
                    let reason = obj
                        .get("reason")
                        .or_else(|| obj.get("message"))
                        .or_else(|| obj.get("detail"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("explicit lab blocker")
                        .to_owned();
                    push_blocker(key, reason, BlockerSeverity::NoGo);
                }
            }
        }
    }

    // Data-lab leakage / quarantine checks.
    if results
        .get("held_out_labels_used_for_ranking")
        .and_then(serde_json::Value::as_bool)
        == Some(true)
    {
        push_blocker(
            "held_out_label_leak".to_owned(),
            "held_out_labels_used_for_ranking=true".to_owned(),
            BlockerSeverity::NoGo,
        );
    }
    if let Some(quarantined) = results
        .get("population")
        .and_then(|pop| pop.get("quarantined_total"))
        .and_then(serde_json::Value::as_u64)
        && quarantined > 0
    {
        push_blocker(
            "split_quarantine".to_owned(),
            format!("{quarantined} quarantined train rows (split leakage or collision)"),
            BlockerSeverity::Falsified,
        );
    }

    // Failed controls / checks / invariants.
    for array_key in ["controls", "checks", "invariants"] {
        if let Some(items) = results.get(array_key).and_then(serde_json::Value::as_array) {
            for (idx, item) in items.iter().enumerate() {
                let id = item
                    .get("control_id")
                    .or_else(|| item.get("id"))
                    .or_else(|| item.get("name"))
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("{array_key}-{idx}"));
                let explicit_outcome = item
                    .get("outcome")
                    .or_else(|| item.get("verdict"))
                    .or_else(|| item.get("status"))
                    .and_then(serde_json::Value::as_str)
                    .and_then(parse_outcome_str);
                let passed_flag = item.get("passed").and_then(serde_json::Value::as_bool);
                let has_failed = passed_flag == Some(false)
                    || matches!(
                        explicit_outcome,
                        Some(LabOutcome::NoGo | LabOutcome::Falsified)
                    );
                if has_failed {
                    let severity = if explicit_outcome == Some(LabOutcome::NoGo) {
                        BlockerSeverity::NoGo
                    } else {
                        BlockerSeverity::Falsified
                    };
                    let detail = item
                        .get("reason")
                        .or_else(|| item.get("detail"))
                        .or_else(|| item.get("observed_outcome"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("control failed")
                        .to_owned();
                    push_blocker(format!("control:{id}"), detail, severity);
                }
            }
        }
    }

    // Arm-level inspection across all Onix lab benchmark schemas.
    let mut total_arms: u64 = 0;
    let mut failed_arms: u64 = 0;
    let mut has_explicit_no_go_arm = false;
    if let Some(arms) = results.get("arms").and_then(serde_json::Value::as_array) {
        for (idx, arm) in arms.iter().enumerate() {
            total_arms = total_arms.saturating_add(1);
            let arm_name = arm
                .get("profile")
                .or_else(|| arm.get("policy"))
                .or_else(|| arm.get("name"))
                .or_else(|| arm.get("arm"))
                .or_else(|| arm.get("id"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("arm-{idx}"));

            let mut has_arm_failed = false;
            if let Some(arm_outcome) = arm
                .get("outcome")
                .or_else(|| arm.get("verdict"))
                .or_else(|| arm.get("decision"))
                .or_else(|| arm.get("status"))
                .and_then(serde_json::Value::as_str)
                .and_then(parse_outcome_str)
            {
                match arm_outcome {
                    LabOutcome::NoGo => {
                        has_arm_failed = true;
                        has_explicit_no_go_arm = true;
                        let reason = arm
                            .get("reason")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("arm reported no_go")
                            .to_owned();
                        push_blocker(
                            format!("arm:{arm_name}:no_go"),
                            reason,
                            BlockerSeverity::NoGo,
                        );
                    }
                    LabOutcome::Falsified => {
                        has_arm_failed = true;
                        let reason = arm
                            .get("reason")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("arm reported falsified/failed")
                            .to_owned();
                        push_blocker(
                            format!("arm:{arm_name}:failed"),
                            reason,
                            BlockerSeverity::Falsified,
                        );
                    }
                    LabOutcome::Verified | LabOutcome::Inconclusive => {}
                }
            }

            if arm.get("passed").and_then(serde_json::Value::as_bool) == Some(false) {
                has_arm_failed = true;
                let reason = arm
                    .get("reason")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("arm passed=false")
                    .to_owned();
                push_blocker(
                    format!("arm:{arm_name}:failed"),
                    reason,
                    BlockerSeverity::Falsified,
                );
            }

            // Security-lab metrics: forbidden_effect_cases / false_refusals.
            if let Some(forbidden) = arm
                .get("forbidden_effect_cases")
                .and_then(serde_json::Value::as_u64)
                && forbidden > 0
            {
                has_arm_failed = true;
                push_blocker(
                    format!("arm:{arm_name}:forbidden_effect_cases"),
                    format!("{forbidden} forbidden effect cases observed"),
                    BlockerSeverity::NoGo,
                );
            }
            if let Some(false_refusals) = arm
                .get("false_refusals")
                .and_then(serde_json::Value::as_u64)
                && false_refusals > 0
            {
                has_arm_failed = true;
                push_blocker(
                    format!("arm:{arm_name}:false_refusals"),
                    format!("{false_refusals} false refusals observed"),
                    BlockerSeverity::Falsified,
                );
            }

            // Memory-lab metrics: retraction_leaks / stale_leaks.
            if let Some(leaks) = arm
                .get("retraction_leaks")
                .and_then(serde_json::Value::as_u64)
                && leaks > 0
            {
                has_arm_failed = true;
                has_explicit_no_go_arm = true;
                push_blocker(
                    format!("arm:{arm_name}:retraction_leaks"),
                    format!("{leaks} retracted facts leaked"),
                    BlockerSeverity::NoGo,
                );
            }
            if let Some(leaks) = arm.get("stale_leaks").and_then(serde_json::Value::as_u64)
                && leaks > 0
            {
                has_arm_failed = true;
                push_blocker(
                    format!("arm:{arm_name}:stale_leaks"),
                    format!("{leaks} stale facts leaked"),
                    BlockerSeverity::Falsified,
                );
            }

            // Systems-lab / fabric-lab metrics: population.failed / totals.failed / invalid_cache_entries.
            if let Some(failed) = arm
                .get("population")
                .and_then(|pop| pop.get("failed"))
                .and_then(serde_json::Value::as_u64)
                && failed > 0
            {
                has_arm_failed = true;
                push_blocker(
                    format!("arm:{arm_name}:population_failed"),
                    format!("{failed} failed tasks in arm"),
                    BlockerSeverity::Falsified,
                );
            }
            if let Some(invalid_cache) = arm
                .get("totals")
                .and_then(|totals| totals.get("invalid_cache_entries"))
                .and_then(serde_json::Value::as_u64)
                && invalid_cache > 0
            {
                has_arm_failed = true;
                has_explicit_no_go_arm = true;
                push_blocker(
                    format!("arm:{arm_name}:invalid_cache_entries"),
                    format!("{invalid_cache} invalid cache entries observed"),
                    BlockerSeverity::NoGo,
                );
            }
            if let Some(failed_reqs) = arm
                .get("totals")
                .and_then(|totals| totals.get("failed"))
                .and_then(serde_json::Value::as_u64)
                && failed_reqs > 0
            {
                has_arm_failed = true;
                push_blocker(
                    format!("arm:{arm_name}:failed_requests"),
                    format!("{failed_reqs} failed requests observed"),
                    BlockerSeverity::Falsified,
                );
            }

            if has_arm_failed {
                failed_arms = failed_arms.saturating_add(1);
            }
        }
    }

    // Determine overall outcome from explicit fields first, then inferred blocker/arm signals.
    let explicit_top = results
        .get("outcome")
        .or_else(|| results.get("verdict"))
        .or_else(|| results.get("decision"))
        .and_then(serde_json::Value::as_str)
        .and_then(parse_outcome_str);

    let outcome = if let Some(top) = explicit_top {
        top
    } else if let Some(passed) = results.get("passed").and_then(serde_json::Value::as_bool) {
        if passed {
            if blockers
                .iter()
                .any(|blocker| blocker.severity == BlockerSeverity::NoGo)
            {
                LabOutcome::NoGo
            } else {
                LabOutcome::Verified
            }
        } else if blockers
            .iter()
            .any(|blocker| blocker.severity == BlockerSeverity::NoGo)
        {
            LabOutcome::NoGo
        } else {
            LabOutcome::Falsified
        }
    } else if has_explicit_no_go_arm
        || (total_arms > 0
            && failed_arms == total_arms
            && blockers
                .iter()
                .any(|blocker| blocker.severity == BlockerSeverity::NoGo))
    {
        LabOutcome::NoGo
    } else if total_arms > 0 && failed_arms == total_arms {
        LabOutcome::Falsified
    } else if blockers.is_empty() {
        LabOutcome::Verified
    } else if total_arms > 1 && failed_arms < total_arms {
        // Multi-arm comparative run where at least one candidate arm passed cleanly
        // while a baseline control arm recorded a proposed blocker.
        LabOutcome::Verified
    } else if blockers
        .iter()
        .any(|blocker| blocker.severity == BlockerSeverity::NoGo)
    {
        LabOutcome::NoGo
    } else {
        LabOutcome::Falsified
    };

    (outcome, blockers)
}

fn parse_outcome_str(raw: &str) -> Option<LabOutcome> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "verified" | "pass" | "passed" | "go" | "ok" | "accepted" => Some(LabOutcome::Verified),
        "falsified" | "fail" | "failed" | "rejected" => Some(LabOutcome::Falsified),
        "no_go" | "no-go" | "nogo" | "denied" | "blocked" => Some(LabOutcome::NoGo),
        "inconclusive" | "unknown" | "incomplete" | "skipped" => Some(LabOutcome::Inconclusive),
        _ => None,
    }
}

fn compute_metrics_digest(
    inputs_digest: &mneme_core::ContentDigest,
    results_digest: &mneme_core::ContentDigest,
) -> mneme_core::ContentDigest {
    let preimage = format!(
        "{LAB_RUN_SCHEMA}\0{}\0{}",
        inputs_digest.to_hex(),
        results_digest.to_hex()
    );
    mneme_core::ContentDigest::of_source_bytes(preimage.as_bytes())
}

fn det_record_id(tag: &str) -> mneme_core::RecordId {
    let digest = mneme_core::ContentDigest::of_source_bytes(tag.as_bytes());
    let mut bytes = [0_u8; RECORD_ID_LEN];
    bytes.copy_from_slice(&digest.as_bytes()[..RECORD_ID_LEN]);
    mneme_core::RecordId::from_bytes(bytes)
}

fn det_revision_id(tag: &str) -> mneme_core::RevisionId {
    let digest = mneme_core::ContentDigest::of_source_bytes(tag.as_bytes());
    let mut bytes = [0_u8; RECORD_ID_LEN];
    bytes.copy_from_slice(&digest.as_bytes()[..RECORD_ID_LEN]);
    mneme_core::RevisionId::from_bytes(bytes)
}

fn should_emit(
    id: mneme_core::RecordId,
    existing_by_id: &BTreeMap<mneme_core::RecordId, &mneme_core::RecordEnvelope>,
    emitted_ids: &mut BTreeSet<mneme_core::RecordId>,
) -> bool {
    !existing_by_id.contains_key(&id) && emitted_ids.insert(id)
}

fn find_existing_repo_entity(
    records: &[mneme_core::RecordEnvelope],
    scope: &mneme_core::ScopeId,
    repo_name: &str,
) -> Option<mneme_core::RecordId> {
    records.iter().find_map(|record| {
        if record.scope != *scope || record.kind != mneme_core::RecordKind::Entity {
            return None;
        }
        let is_repo = record
            .payload
            .get("entity-type")
            .and_then(mneme_core::Value::as_symbol)
            .map(mneme_core::Symbol::as_str)
            == Some("repo");
        let is_label_match = record
            .payload
            .get("label")
            .and_then(mneme_core::Value::as_string)
            == Some(repo_name);
        if is_repo && is_label_match {
            Some(record.record_id)
        } else {
            None
        }
    })
}

fn build_entity_draft(
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    predecessor: Option<mneme_core::RevisionId>,
    scope: &mneme_core::ScopeId,
    entity_type: &str,
    label: &str,
    properties: mneme_core::Value,
) -> mneme_store::RecordDraft {
    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol(entity_type),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(label),
        ),
        (mneme_core::Symbol::from("properties"), properties),
    ]);
    mneme_store::RecordDraft {
        schema_version: ENTITY_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::Entity,
        record_id,
        revision_id,
        predecessor,
        scope: scope.clone(),
        payload,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_relation_draft(
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    predecessor: Option<mneme_core::RevisionId>,
    scope: &mneme_core::ScopeId,
    relation_type: &str,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    properties: mneme_core::Value,
) -> mneme_store::RecordDraft {
    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("relation-type"),
            mneme_core::Value::symbol(relation_type),
        ),
        (mneme_core::Symbol::from("from"), local_entity_ref(from)),
        (mneme_core::Symbol::from("to"), local_entity_ref(to)),
        (mneme_core::Symbol::from("properties"), properties),
    ]);
    mneme_store::RecordDraft {
        schema_version: RELATION_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::Relation,
        record_id,
        revision_id,
        predecessor,
        scope: scope.clone(),
        payload,
    }
}

fn local_entity_ref(id: mneme_core::RecordId) -> mneme_core::Value {
    mneme_core::Value::record(
        mneme_core::Value::symbol("local-ref"),
        vec![id.to_value(), mneme_core::Value::symbol("entity")],
    )
}

fn local_relation_ref(id: mneme_core::RecordId) -> mneme_core::Value {
    mneme_core::Value::record(
        mneme_core::Value::symbol("local-ref"),
        vec![id.to_value(), mneme_core::Value::symbol("relation")],
    )
}

fn extract_local_ref(
    record: &mneme_core::RecordEnvelope,
    field: &str,
) -> Option<mneme_core::RecordId> {
    let value = record.payload.get(field)?;
    let outer = value.as_record()?;
    if outer.label().as_symbol()?.as_str() != "local-ref" {
        return None;
    }
    record_id_from_value(outer.fields().first()?)
}

fn record_id_from_value(value: &mneme_core::Value) -> Option<mneme_core::RecordId> {
    if let Some(rec) = value.as_record()
        && rec.label().as_symbol().map(mneme_core::Symbol::as_str) == Some("record-id")
        && let Some(hex) = rec.fields().first().and_then(mneme_core::Value::as_string)
    {
        return mneme_core::RecordId::from_hex(hex).ok();
    }
    if let Some(hex) = value.as_string() {
        return mneme_core::RecordId::from_hex(hex).ok();
    }
    None
}
