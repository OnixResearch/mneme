//! Universal Onix lab-run receipt ingestor (`mneme.lab-run.v1`) and read-only
//! Datalog frontier query (`mneme.labs-knowledge-loop`).
//!
//! All `OnixResearch/*-lab` repositories publish completed experiment runs to a
//! directory ending with an empty `COMPLETE` marker file. `mneme lab ingest`
//! fails closed when `COMPLETE` is absent, JSON is malformed, or any artifact
//! symlink escapes the run directory. Committed `denied_because` blockers and
//! `oracle_verdict` receipts remain strictly `proposed` observations and never
//! silently promote product beliefs or mutate code.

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

// Deliberately closed: each lab subcommand has exactly one dispatch arm.
#[derive(clap::Subcommand)]
// Every parsed lab subcommand requires its own handler.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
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
// Deliberately closed: every layout names itself in receipts, so a new layout
// must define its stable receipt label here.
// Every declared layout chooses an explicit report composition.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum LabLayout {
    Standard,
    Qualification,
    Trace,
}

impl LabLayout {
    const fn name(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Qualification => "qualification",
            Self::Trace => "trace",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// Deliberately closed: every outcome selects one verification policy, so a new
// outcome must define its relation and blocker behavior here.
// Every qualification outcome has an explicit wire name.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum LabOutcome {
    Verified,
    Falsified,
    Inconclusive,
    NoGo,
}

#[derive(Clone, Copy)]
struct OutcomeFailure {
    key_suffix: &'static str,
    default_reason: &'static str,
    severity: BlockerSeverity,
}

struct OutcomePolicy {
    symbol: &'static str,
    relation: &'static str,
    failure: Option<OutcomeFailure>,
}

impl LabOutcome {
    const fn policy(self) -> &'static OutcomePolicy {
        match self {
            Self::Verified => &OutcomePolicy {
                symbol: "verified",
                relation: "verifies",
                failure: None,
            },
            Self::Falsified => &OutcomePolicy {
                symbol: "falsified",
                relation: "falsifies",
                failure: Some(OutcomeFailure {
                    key_suffix: "failed",
                    default_reason: "arm reported falsified/failed",
                    severity: BlockerSeverity::Falsified,
                }),
            },
            Self::Inconclusive => &OutcomePolicy {
                symbol: "inconclusive",
                relation: "inconclusive_for",
                failure: None,
            },
            Self::NoGo => &OutcomePolicy {
                symbol: "no_go",
                relation: "no_go_for",
                failure: Some(OutcomeFailure {
                    key_suffix: "no_go",
                    default_reason: "arm reported no_go",
                    severity: BlockerSeverity::NoGo,
                }),
            },
        }
    }

    const fn symbol(self) -> &'static str {
        self.policy().symbol
    }

    const fn relation_type(self) -> &'static str {
        self.policy().relation
    }

    const fn failure(self) -> Option<OutcomeFailure> {
        self.policy().failure
    }

    const fn oracle_verdict_outcome(self) -> mneme_core::OracleVerdictOutcome {
        match self {
            Self::Verified => mneme_core::OracleVerdictOutcome::Verified,
            Self::Falsified | Self::NoGo => mneme_core::OracleVerdictOutcome::Falsified,
            Self::Inconclusive => mneme_core::OracleVerdictOutcome::Inconclusive,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StalenessPolicy {
    RejectStale,
    AllowPinnedRevision,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// Deliberately closed: every severity maps to one receipt symbol, so a new
// severity must define its stable label here.
// Each blocker severity has a distinct qualification result.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum BlockerSeverity {
    Falsified,
    NoGo,
}

impl BlockerSeverity {
    const fn symbol(self) -> &'static str {
        match self {
            Self::Falsified => "falsified",
            Self::NoGo => "no_go",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DetectedBlocker {
    key: String,
    reason: String,
    severity: BlockerSeverity,
}

struct LoadedArtifact {
    filename: &'static str,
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

struct PreparedIngest {
    vault_root: std::path::PathBuf,
    lab_name: String,
    scope: mneme_core::ScopeId,
    actor: String,
    suite: String,
    target_repo: Option<String>,
    target_rev: Option<String>,
    toolchain_digest: Option<String>,
    idempotency_key: String,
    loaded: LoadedLabRun,
    outcome: LabOutcome,
    blockers: Vec<DetectedBlocker>,
    metrics_digest_hex: String,
}

struct IngestEntityIds {
    lab: mneme_core::RecordId,
    target: mneme_core::RecordId,
    repo: Option<mneme_core::RecordId>,
    target_revision: Option<mneme_core::RecordId>,
    verdict: mneme_core::RecordId,
}

struct IngestOutcome {
    committed: bool,
    replayed: bool,
    base_revision: mneme_core::WorkspaceRevisionId,
    revision: mneme_core::WorkspaceRevisionId,
    records_written: usize,
    blobs_written: usize,
    artifact_count: usize,
}

struct DraftHeader<'a> {
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    predecessor: Option<mneme_core::RevisionId>,
    scope: &'a mneme_core::ScopeId,
}

struct EntityDescriptor<'a> {
    entity_type: &'static str,
    label: &'a str,
}

const DRAFTS_PER_BLOCKER: usize = 4;

struct DraftCounts {
    artifacts: usize,
    blockers: usize,
}

struct LabDraftBuilder<'a> {
    next_sequence: u64,
    records: &'a [mneme_core::RecordEnvelope],
    existing_by_id:
        std::collections::BTreeMap<mneme_core::RecordId, &'a mneme_core::RecordEnvelope>,
    emitted_ids: std::collections::BTreeSet<mneme_core::RecordId>,
    drafts: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
    staged_blob_digests: std::collections::BTreeSet<mneme_core::ContentDigest>,
}

impl<'a> LabDraftBuilder<'a> {
    fn new(
        scope: &'a mneme_core::ScopeId,
        records: &'a [mneme_core::RecordEnvelope],
        next_sequence: u64,
        counts: DraftCounts,
    ) -> Self {
        let existing_by_id = records
            .iter()
            .filter(|record| record.scope == *scope)
            .map(|record| (record.record_id, record))
            .collect();
        let expected_drafts = counts
            .artifacts
            .saturating_add(counts.blockers.saturating_mul(DRAFTS_PER_BLOCKER));
        Self {
            next_sequence,
            records,
            existing_by_id,
            emitted_ids: std::collections::BTreeSet::new(),
            drafts: Vec::with_capacity(expected_drafts),
            source_blobs: Vec::with_capacity(counts.artifacts),
            staged_blob_digests: std::collections::BTreeSet::new(),
        }
    }

    fn should_emit(&mut self, id: mneme_core::RecordId) -> bool {
        !self.existing_by_id.contains_key(&id) && self.emitted_ids.insert(id)
    }

    fn is_present(&self, id: mneme_core::RecordId) -> bool {
        self.existing_by_id.contains_key(&id) || self.emitted_ids.contains(&id)
    }

    fn add_entity(
        &mut self,
        header: DraftHeader<'_>,
        descriptor: EntityDescriptor<'_>,
        properties: mneme_core::Value,
    ) {
        if self.should_emit(header.record_id) {
            self.drafts
                .push(build_entity_draft(header, descriptor, properties));
        }
    }

    fn add_relation(
        &mut self,
        header: DraftHeader<'_>,
        relation_type: &str,
        from: mneme_core::RecordId,
        to: mneme_core::RecordId,
        properties: mneme_core::Value,
    ) {
        if self.should_emit(header.record_id) {
            self.drafts.push(build_relation_draft(
                header,
                relation_type,
                from,
                to,
                properties,
            ));
        }
    }
}

/// Dispatch `mneme lab <subcommand>`.
pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Ingest(args) => run_ingest(args),
        Command::Frontier(args) => run_frontier(args),
    }
}

fn resolve_suite(
    explicit: Option<String>,
    loaded: &LoadedLabRun,
    run_dir: &std::path::Path,
) -> Result<String, crate::CliError> {
    match explicit {
        Some(value) => validate_non_empty(RequiredField {
            flag: "--suite",
            value: &value,
        }),
        None => Ok(infer_suite(
            &loaded.inputs_json,
            &loaded.results_json,
            run_dir,
        )),
    }
}

fn resolve_target_repo(
    explicit: Option<String>,
    loaded: &LoadedLabRun,
) -> Result<Option<String>, crate::CliError> {
    match explicit {
        Some(value) => Ok(Some(validate_non_empty(RequiredField {
            flag: "--target-repo",
            value: &value,
        })?)),
        None => Ok(infer_target_repo(&loaded.inputs_json, &loaded.results_json)),
    }
}

fn resolve_target_rev(
    explicit: Option<String>,
    loaded: &LoadedLabRun,
) -> Result<Option<String>, crate::CliError> {
    match explicit {
        Some(value) => Ok(Some(validate_non_empty(RequiredField {
            flag: "--target-rev",
            value: &value,
        })?)),
        None => Ok(infer_target_rev(&loaded.inputs_json, &loaded.results_json)),
    }
}
fn prepare_ingest(args: IngestArgs) -> Result<PreparedIngest, crate::CliError> {
    let IngestArgs {
        vault_root,
        run_dir,
        lab,
        suite,
        target_repo,
        target_rev,
        flake_lock,
        scope,
        actor,
        idempotency_key,
    } = args;
    let lab_name = validate_non_empty(RequiredField {
        flag: "--lab",
        value: &lab,
    })?;
    let scope = crate::parse_scope_id(&scope)?;
    let actor = validate_non_empty(RequiredField {
        flag: "--actor",
        value: &actor,
    })?;

    // Fail closed on all filesystem, COMPLETE-marker, symlink, and JSON checks
    // before opening or touching the Mneme workspace.
    let loaded = load_and_validate_run_dir(&run_dir)?;
    let toolchain_digest = match &flake_lock {
        Some(path) => Some(hash_flake_lock(path)?),
        None => None,
    };

    let suite = resolve_suite(suite, &loaded, &run_dir)?;
    let target_repo = resolve_target_repo(target_repo, &loaded)?;
    let target_rev = resolve_target_rev(target_rev, &loaded)?;

    let (outcome, blockers) = analyze_results(&loaded.results_json);
    let metrics_digest = compute_metrics_digest(&loaded.inputs_digest, &loaded.results_digest);
    let metrics_digest_hex = metrics_digest.to_hex();
    let idempotency_key = match idempotency_key {
        Some(explicit) => validate_non_empty(RequiredField {
            flag: "--idempotency-key",
            value: &explicit,
        })?,
        None => format!("lab-run:{lab_name}:{suite}:{metrics_digest_hex}"),
    };
    debug_assert!(!suite.is_empty());
    debug_assert!(!idempotency_key.is_empty());
    Ok(PreparedIngest {
        vault_root,
        lab_name,
        scope,
        actor,
        suite,
        target_repo,
        target_rev,
        toolchain_digest,
        idempotency_key,
        loaded,
        outcome,
        blockers,
        metrics_digest_hex,
    })
}

fn run_ingest(args: IngestArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let mut prepared = prepare_ingest(args)?;
    let mut workspace = crate::open_workspace(&prepared.vault_root)?;
    let snapshot = workspace
        .snapshot()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let artifact_count = prepared.loaded.artifacts.len();
    let mut builder = LabDraftBuilder::new(
        &prepared.scope,
        &snapshot.records,
        snapshot.sequence.saturating_add(1),
        DraftCounts {
            artifacts: artifact_count,
            blockers: prepared.blockers.len(),
        },
    );
    let artifacts = std::mem::take(&mut prepared.loaded.artifacts);

    // 1-2. Lab and target entities plus their ownership relation.
    let lab_id = add_lab_entity(&mut builder, &prepared);
    let target_id = add_target_entity(&mut builder, &prepared, lab_id);

    // 3. Optional Repo Entity (`repo`) and `targets_repo(TargetId, RepoId)`
    let repo_id = add_repo_entity(&mut builder, &prepared, target_id);

    // 4. Optional Target Revision Entity (`target_revision`)
    let target_revision_id = add_target_revision_entity(&mut builder, &prepared);

    // 5. Verdict / Run Receipt Entity (`oracle_verdict`) + first-class schema v7 `oracle-verdict`
    let verdict_id = verdict_record_id(&prepared);
    let (source_pins, source_refs) =
        add_source_artifacts(&mut builder, &prepared, verdict_id, artifacts)?;

    let ids = IngestEntityIds {
        lab: lab_id,
        target: target_id,
        repo: repo_id,
        target_revision: target_revision_id,
        verdict: verdict_id,
    };
    add_verdict_entity(&mut builder, &prepared, ids.verdict)?;
    add_typed_oracle_verdict(&mut builder, &prepared, &ids, source_refs);

    // 7. Relations linking Verdict -> Lab, Verdict -> Target, and Revision lineage.
    add_verdict_relations(&mut builder, &prepared, &ids);

    // 8. Strictly `proposed` blockers, denial relations, and proposals.
    let blockers_json = add_blockers(&mut builder, &prepared, &ids)?;
    let records_written = builder.drafts.len();
    let blobs_written = builder.source_blobs.len();
    debug_assert!(blobs_written <= artifact_count);
    let (committed, replayed, final_revision) = if builder.drafts.is_empty() {
        (false, true, snapshot.revision)
    } else {
        let outcome_commit = workspace
            .commit(mneme_store::CommitCommand {
                base: snapshot.revision,
                actor: prepared.actor.clone(),
                scope: prepared.scope.clone(),
                idempotency_key: prepared.idempotency_key.clone(),
                records: std::mem::take(&mut builder.drafts),
                source_blobs: std::mem::take(&mut builder.source_blobs),
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        let is_replay = outcome_commit.sequence <= snapshot.sequence;
        (!is_replay, is_replay, outcome_commit.revision)
    };
    debug_assert!(builder.staged_blob_digests.len() <= source_pins.len());
    debug_assert!(source_pins.len() >= artifact_count);
    let outcome = IngestOutcome {
        committed,
        replayed,
        base_revision: snapshot.revision,
        revision: final_revision,
        records_written,
        blobs_written,
        artifact_count,
    };
    let report = ingest_report(&prepared, &ids, &outcome, &source_pins, &blockers_json);
    crate::print_json(&report)?;
    Ok(std::process::ExitCode::SUCCESS)
}

struct BlockerIds {
    entity: mneme_core::RecordId,
    denied_relation: mneme_core::RecordId,
    proposal: mneme_core::RecordId,
}

fn draft_header(record_id: mneme_core::RecordId, scope: &mneme_core::ScopeId) -> DraftHeader<'_> {
    DraftHeader {
        record_id,
        revision_id: det_revision_id(&format!("lab:rev:{record_id}:v1")),
        predecessor: None,
        scope,
    }
}

fn add_lab_entity(
    builder: &mut LabDraftBuilder<'_>,
    prepared: &PreparedIngest,
) -> mneme_core::RecordId {
    let lab_id = det_record_id(&format!("lab:entity:{}", prepared.lab_name));
    let props = mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("external-id"),
            mneme_core::Value::string(format!("lab:entity:{}", prepared.lab_name)),
        ),
        (
            mneme_core::Symbol::from("lab"),
            mneme_core::Value::string(prepared.lab_name.clone()),
        ),
    ]);
    builder.add_entity(
        draft_header(lab_id, &prepared.scope),
        EntityDescriptor {
            entity_type: "lab",
            label: prepared.lab_name.as_str(),
        },
        props,
    );
    debug_assert!(!prepared.lab_name.is_empty());
    debug_assert!(builder.is_present(lab_id));
    lab_id
}

fn add_target_entity(
    builder: &mut LabDraftBuilder<'_>,
    prepared: &PreparedIngest,
    lab_id: mneme_core::RecordId,
) -> mneme_core::RecordId {
    let external_id = format!("lab:target:{}:{}", prepared.lab_name, prepared.suite);
    let target_id = det_record_id(&external_id);
    let target_label = match &prepared.target_repo {
        Some(repo) => format!("{}/{} ({repo})", prepared.lab_name, prepared.suite),
        None => format!("{}/{}", prepared.lab_name, prepared.suite),
    };
    builder.add_entity(
        draft_header(target_id, &prepared.scope),
        EntityDescriptor {
            entity_type: "lab_target",
            label: target_label.as_str(),
        },
        target_properties(prepared, external_id),
    );
    add_target_owner(builder, prepared, target_id, lab_id);
    target_id
}

fn target_properties(prepared: &PreparedIngest, external_id: String) -> mneme_core::Value {
    let required = [
        (
            mneme_core::Symbol::from("external-id"),
            mneme_core::Value::string(external_id),
        ),
        (
            mneme_core::Symbol::from("lab"),
            mneme_core::Value::string(prepared.lab_name.clone()),
        ),
        (
            mneme_core::Symbol::from("suite"),
            mneme_core::Value::string(prepared.suite.clone()),
        ),
    ];
    mneme_core::Value::symbol_dictionary(required.into_iter().chain(target_repo_property(prepared)))
}

fn target_repo_property(
    prepared: &PreparedIngest,
) -> Option<(mneme_core::Symbol, mneme_core::Value)> {
    prepared.target_repo.as_ref().map(|repo| {
        (
            mneme_core::Symbol::from("target-repo"),
            mneme_core::Value::string(repo.clone()),
        )
    })
}

fn add_target_owner(
    builder: &mut LabDraftBuilder<'_>,
    prepared: &PreparedIngest,
    target_id: mneme_core::RecordId,
    lab_id: mneme_core::RecordId,
) {
    let owned_rel_id = det_record_id(&format!("lab:rel:owned_by_lab:{target_id}:{lab_id}"));
    builder.add_relation(
        draft_header(owned_rel_id, &prepared.scope),
        "owned_by_lab",
        target_id,
        lab_id,
        mneme_core::Value::symbol_dictionary([]),
    );
}

fn add_repo_entity(
    builder: &mut LabDraftBuilder<'_>,
    prepared: &PreparedIngest,
    target_id: mneme_core::RecordId,
) -> Option<mneme_core::RecordId> {
    let repo = prepared.target_repo.as_ref()?;
    let rid = find_existing_repo_entity(builder.records, &prepared.scope, repo)
        .unwrap_or_else(|| det_record_id(&format!("lab:repo:{repo}")));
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
    builder.add_entity(
        draft_header(rid, &prepared.scope),
        EntityDescriptor {
            entity_type: "repo",
            label: repo.as_str(),
        },
        props,
    );
    let targets_repo_id = det_record_id(&format!("lab:rel:targets_repo:{target_id}:{rid}"));
    builder.add_relation(
        draft_header(targets_repo_id, &prepared.scope),
        "targets_repo",
        target_id,
        rid,
        mneme_core::Value::symbol_dictionary([]),
    );
    debug_assert!(builder.is_present(rid));
    debug_assert!(builder.is_present(targets_repo_id));
    Some(rid)
}

fn add_target_revision_entity(
    builder: &mut LabDraftBuilder<'_>,
    prepared: &PreparedIngest,
) -> Option<mneme_core::RecordId> {
    let rev = prepared.target_rev.as_ref()?;
    let rev_scope_key = prepared
        .target_repo
        .as_deref()
        .unwrap_or(prepared.lab_name.as_str());
    let rid = det_record_id(&format!("lab:revision:{rev_scope_key}:{rev}"));
    let rev_label = format!("{rev_scope_key}@{rev}");
    let mut prop_entries = Vec::with_capacity(3);
    prop_entries.push((
        mneme_core::Symbol::from("external-id"),
        mneme_core::Value::string(format!("lab:revision:{rev_scope_key}:{rev}")),
    ));
    prop_entries.push((
        mneme_core::Symbol::from("target-rev"),
        mneme_core::Value::string(rev.clone()),
    ));
    prop_entries.extend(target_repo_property(prepared));
    debug_assert_eq!(
        prop_entries.len(),
        if prepared.target_repo.is_some() { 3 } else { 2 }
    );
    builder.add_entity(
        draft_header(rid, &prepared.scope),
        EntityDescriptor {
            entity_type: "target_revision",
            label: rev_label.as_str(),
        },
        mneme_core::Value::symbol_dictionary(prop_entries),
    );
    debug_assert!(builder.is_present(rid));
    Some(rid)
}

fn verdict_record_id(prepared: &PreparedIngest) -> mneme_core::RecordId {
    det_record_id(&format!(
        "lab:verdict:{}:{}:{}",
        prepared.lab_name, prepared.suite, prepared.metrics_digest_hex
    ))
}

fn add_source_artifacts(
    builder: &mut LabDraftBuilder<'_>,
    prepared: &PreparedIngest,
    verdict_id: mneme_core::RecordId,
    artifacts: Vec<LoadedArtifact>,
) -> Result<(Vec<serde_json::Value>, Vec<mneme_core::Reference>), crate::CliError> {
    let mut pins = Vec::with_capacity(artifacts.len());
    let mut refs = Vec::with_capacity(artifacts.len());
    for artifact in artifacts {
        let (pin, source_ref) = add_source_artifact(builder, prepared, verdict_id, artifact)?;
        pins.push(pin);
        refs.push(source_ref);
    }
    Ok((pins, refs))
}

fn source_artifact_payload(
    prepared: &PreparedIngest,
    verdict_id: mneme_core::RecordId,
    artifact: &LoadedArtifact,
    retained: mneme_core::RetainedSource,
) -> mneme_core::Payload {
    let payload = mneme_core::Payload::new([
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
                "{}/{}/{}/{}",
                prepared.lab_name, prepared.suite, prepared.metrics_digest_hex, artifact.filename
            )),
        ),
    ]);
    debug_assert!(payload.get("content").is_some());
    debug_assert!(
        payload
            .get("path-hint")
            .and_then(mneme_core::Value::as_string)
            .is_some_and(|hint| hint.ends_with(artifact.filename))
    );
    payload
}

fn add_source_artifact(
    builder: &mut LabDraftBuilder<'_>,
    prepared: &PreparedIngest,
    verdict_id: mneme_core::RecordId,
    artifact: LoadedArtifact,
) -> Result<(serde_json::Value, mneme_core::Reference), crate::CliError> {
    let src_id = det_record_id(&format!(
        "lab:source:{}:{}:{}:{}",
        prepared.lab_name, prepared.suite, prepared.metrics_digest_hex, artifact.filename
    ));
    let src_rev = det_revision_id(&format!(
        "lab:source-rev:{src_id}:{}",
        artifact.digest.to_hex()
    ));
    let source_ref =
        mneme_core::Reference::pinned(src_id, src_rev, mneme_core::RecordKind::SourceRevision);
    let pin = serde_json::json!({
        "filename": artifact.filename,
        "mediaType": artifact.media_type,
        "recordId": src_id.to_hex(),
        "revisionId": src_rev.to_hex(),
        "digest": artifact.digest.to_hex(),
        "algorithm": artifact.digest.algorithm().symbol(),
        "bytes": artifact.bytes.len(),
    });
    if builder.should_emit(src_id) {
        let media_sym = mneme_core::Symbol::from(artifact.media_type);
        let byte_len = u64::try_from(artifact.bytes.len()).map_err(|_| {
            crate::CliError::Message(format!("artifact {} length exceeds u64", artifact.filename))
        })?;
        let retained =
            mneme_core::RetainedSource::new(artifact.digest, byte_len, media_sym.clone())
                .map_err(|message| crate::CliError::Message(message.to_owned()))?;
        let src_payload = source_artifact_payload(prepared, verdict_id, &artifact, retained);
        builder.drafts.push(mneme_store::RecordDraft {
            schema_version: SOURCE_REVISION_SCHEMA_VERSION,
            kind: mneme_core::RecordKind::SourceRevision,
            record_id: src_id,
            revision_id: src_rev,
            predecessor: None,
            scope: prepared.scope.clone(),
            payload: src_payload,
        });
        if builder.staged_blob_digests.insert(artifact.digest) {
            builder
                .source_blobs
                .push(mneme_store::SourceBlobDraft::inline(
                    artifact.bytes,
                    media_sym,
                ));
        }
        debug_assert!(byte_len <= MAX_ARTIFACT_BYTES);
    }
    debug_assert!(!artifact.filename.is_empty());
    Ok((pin, source_ref))
}

fn add_typed_oracle_verdict(
    builder: &mut LabDraftBuilder<'_>,
    prepared: &PreparedIngest,
    ids: &IngestEntityIds,
    artifact_sources: Vec<mneme_core::Reference>,
) {
    let typed_id = det_record_id(&format!("lab:oracle-verdict:{}", ids.verdict));
    if !builder.should_emit(typed_id) {
        return;
    }
    let typed_rev = det_revision_id(&format!("lab:rev:{typed_id}:v1"));
    let artifact_digest = mneme_core::format_artifact_digest(prepared.loaded.results_digest);
    let boundary = format!("lab={} suite={}", prepared.lab_name, prepared.suite);
    let draft = mneme_memory::build_oracle_verdict(mneme_memory::OracleVerdictOptions {
        record_id: typed_id,
        revision_id: typed_rev,
        scope: &prepared.scope,
        oracle_kind: "lab_run",
        artifact_digest: &artifact_digest,
        outcome: prepared.outcome.oracle_verdict_outcome(),
        hypothesis: mneme_core::Reference::local(ids.target, mneme_core::RecordKind::Entity),
        boundary_conditions: Some(boundary.as_str()),
        artifact_sources,
        receipt: None,
        status: mneme_core::OracleVerdictStatus::Proposed,
    });
    debug_assert_eq!(draft.kind, mneme_core::RecordKind::OracleVerdict);
    debug_assert_eq!(
        draft.schema_version,
        mneme_core::ORACLE_VERDICT_SCHEMA_VERSION
    );
    builder.drafts.push(draft);
}

fn add_verdict_entity(
    builder: &mut LabDraftBuilder<'_>,
    prepared: &PreparedIngest,
    verdict_id: mneme_core::RecordId,
) -> Result<(), crate::CliError> {
    let blocker_count = i64::try_from(prepared.blockers.len())
        .map_err(|_| crate::CliError::Message("detected blocker count exceeds i64".to_owned()))?;
    let verdict_rev_tag = prepared.target_rev.as_deref().unwrap_or("unpinned");
    let verdict_label = format!(
        "{}/{}@{} [{}]",
        prepared.lab_name,
        prepared.suite,
        verdict_rev_tag,
        prepared.outcome.symbol()
    );
    builder.add_entity(
        draft_header(verdict_id, &prepared.scope),
        EntityDescriptor {
            entity_type: "oracle_verdict",
            label: verdict_label.as_str(),
        },
        verdict_properties(prepared, blocker_count),
    );
    debug_assert!(blocker_count >= 0);
    debug_assert!(!verdict_label.is_empty());
    Ok(())
}

fn base_verdict_properties(
    prepared: &PreparedIngest,
    blocker_count: i64,
) -> Vec<(mneme_core::Symbol, mneme_core::Value)> {
    let mut prop_entries = Vec::with_capacity(16);
    prop_entries.extend([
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
            mneme_core::Value::string(prepared.lab_name.clone()),
        ),
        (
            mneme_core::Symbol::from("suite"),
            mneme_core::Value::string(prepared.suite.clone()),
        ),
        (
            mneme_core::Symbol::from("layout"),
            mneme_core::Value::string(prepared.loaded.layout.name()),
        ),
        (
            mneme_core::Symbol::from("outcome"),
            mneme_core::Value::symbol(prepared.outcome.symbol()),
        ),
        (
            mneme_core::Symbol::from("metrics-digest"),
            mneme_core::Value::string(prepared.metrics_digest_hex.clone()),
        ),
        (
            mneme_core::Symbol::from("inputs-digest"),
            mneme_core::Value::string(prepared.loaded.inputs_digest.to_hex()),
        ),
        (
            mneme_core::Symbol::from("results-digest"),
            mneme_core::Value::string(prepared.loaded.results_digest.to_hex()),
        ),
        (
            mneme_core::Symbol::from("blocker-count"),
            mneme_core::Value::integer(blocker_count),
        ),
        (
            mneme_core::Symbol::from("status"),
            mneme_core::Value::symbol("proposed"),
        ),
    ]);
    debug_assert_eq!(prop_entries.len(), 12);
    debug_assert!(prop_entries.iter().any(|(key, _)| key.as_str() == "schema"));
    prop_entries
}

fn optional_verdict_properties(
    entries: &mut Vec<(mneme_core::Symbol, mneme_core::Value)>,
    prepared: &PreparedIngest,
) {
    debug_assert!(entries.len() >= 12);
    if let Some(summary_digest) = &prepared.loaded.summary_digest {
        entries.push((
            mneme_core::Symbol::from("summary-digest"),
            mneme_core::Value::string(summary_digest.to_hex()),
        ));
    }
    if let Some(repo) = &prepared.target_repo {
        entries.push((
            mneme_core::Symbol::from("target-repo"),
            mneme_core::Value::string(repo.clone()),
        ));
    }
    if let Some(rev) = &prepared.target_rev {
        entries.push((
            mneme_core::Symbol::from("target-rev"),
            mneme_core::Value::string(rev.clone()),
        ));
    }
    if let Some(toolchain) = &prepared.toolchain_digest {
        entries.push((
            mneme_core::Symbol::from("toolchain-digest"),
            mneme_core::Value::string(toolchain.clone()),
        ));
    }
    debug_assert!(entries.len() <= 16);
}

fn verdict_properties(prepared: &PreparedIngest, blocker_count: i64) -> mneme_core::Value {
    let mut entries = base_verdict_properties(prepared, blocker_count);
    optional_verdict_properties(&mut entries, prepared);
    debug_assert!(entries.len() >= 12);
    debug_assert!(entries.iter().any(|(key, _)| key.as_str() == "status"));
    mneme_core::Value::symbol_dictionary(entries)
}

fn add_verdict_relations(
    builder: &mut LabDraftBuilder<'_>,
    prepared: &PreparedIngest,
    ids: &IngestEntityIds,
) {
    add_published_relation(builder, prepared, ids);
    add_outcome_relation(builder, prepared, ids);
    add_revision_relations(builder, prepared, ids);
}

fn add_published_relation(
    builder: &mut LabDraftBuilder<'_>,
    prepared: &PreparedIngest,
    ids: &IngestEntityIds,
) {
    let rel_id = det_record_id(&format!("lab:rel:published_by:{}:{}", ids.verdict, ids.lab));
    builder.add_relation(
        draft_header(rel_id, &prepared.scope),
        "published_by",
        ids.verdict,
        ids.lab,
        mneme_core::Value::symbol_dictionary([]),
    );
}

fn add_outcome_relation(
    builder: &mut LabDraftBuilder<'_>,
    prepared: &PreparedIngest,
    ids: &IngestEntityIds,
) {
    let outcome_rel_type = prepared.outcome.relation_type();
    let verdict_rel_id = det_record_id(&format!(
        "lab:rel:{outcome_rel_type}:{}:{}",
        ids.verdict, ids.target
    ));
    let props = mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("metrics-digest"),
            mneme_core::Value::string(prepared.metrics_digest_hex.clone()),
        ),
        (
            mneme_core::Symbol::from("outcome"),
            mneme_core::Value::symbol(prepared.outcome.symbol()),
        ),
        (
            mneme_core::Symbol::from("status"),
            mneme_core::Value::symbol("proposed"),
        ),
    ]);
    debug_assert!(!outcome_rel_type.is_empty());
    builder.add_relation(
        draft_header(verdict_rel_id, &prepared.scope),
        outcome_rel_type,
        ids.verdict,
        ids.target,
        props,
    );
    debug_assert!(builder.is_present(verdict_rel_id));
}

fn add_revision_relations(
    builder: &mut LabDraftBuilder<'_>,
    prepared: &PreparedIngest,
    ids: &IngestEntityIds,
) {
    let Some(rev_id) = ids.target_revision else {
        return;
    };
    let tested_at_id = det_record_id(&format!("lab:rel:tested_at_rev:{}:{rev_id}", ids.verdict));
    builder.add_relation(
        draft_header(tested_at_id, &prepared.scope),
        "tested_at_rev",
        ids.verdict,
        rev_id,
        mneme_core::Value::symbol_dictionary([]),
    );

    // Advance `current_rev(TargetId, RevId)` only when target has no current_rev yet
    // or its recorded current_rev points to a different revision.
    let current_rev_rel_id = det_record_id(&format!("lab:rel:current_rev:{}", ids.target));
    let existing_current_rev = builder.existing_by_id.get(&current_rev_rel_id).copied();
    let previous_rev_target = existing_current_rev.and_then(|env| extract_local_ref(env, "to"));
    debug_assert!(prepared.target_rev.is_some());
    debug_assert!(builder.is_present(tested_at_id));
    if previous_rev_target == Some(rev_id) {
        return;
    }
    if builder.emitted_ids.insert(current_rev_rel_id) {
        let revision_id = det_revision_id(&format!(
            "lab:rev:{current_rev_rel_id}:to:{rev_id}:seq:{}",
            builder.next_sequence
        ));
        builder.drafts.push(build_relation_draft(
            DraftHeader {
                record_id: current_rev_rel_id,
                revision_id,
                predecessor: existing_current_rev.map(|env| env.revision_id),
                scope: &prepared.scope,
            },
            "current_rev",
            ids.target,
            rev_id,
            mneme_core::Value::symbol_dictionary([]),
        ));
    }
    let Some(prev_rev_id) = previous_rev_target else {
        return;
    };
    if prev_rev_id == rev_id {
        return;
    }
    let supersedes_id = det_record_id(&format!("lab:rel:supersedes_rev:{rev_id}:{prev_rev_id}"));
    builder.add_relation(
        draft_header(supersedes_id, &prepared.scope),
        "supersedes_rev",
        rev_id,
        prev_rev_id,
        mneme_core::Value::symbol_dictionary([]),
    );
}

fn add_blockers(
    builder: &mut LabDraftBuilder<'_>,
    prepared: &PreparedIngest,
    ids: &IngestEntityIds,
) -> Result<Vec<serde_json::Value>, crate::CliError> {
    let mut reports = Vec::with_capacity(prepared.blockers.len());
    for blocker in &prepared.blockers {
        let blocker_id = det_record_id(&format!(
            "lab:blocker:{}:{}:{}",
            prepared.lab_name, prepared.suite, blocker.key
        ));
        let denied_rel_id = det_record_id(&format!(
            "lab:rel:denied_because:{}:{blocker_id}",
            ids.target
        ));
        let proposal_id = det_record_id(&format!("lab:proposal:denied_because:{denied_rel_id}"));
        let blocker_ids = BlockerIds {
            entity: blocker_id,
            denied_relation: denied_rel_id,
            proposal: proposal_id,
        };
        add_blocker_entity(builder, prepared, blocker, &blocker_ids);
        add_blocker_relations(builder, prepared, ids, blocker, &blocker_ids);
        add_blocker_proposal(builder, prepared, blocker, &blocker_ids);
        reports.push(blocker_report(blocker, &blocker_ids));
    }
    debug_assert_eq!(reports.len(), prepared.blockers.len());
    debug_assert!(
        reports
            .iter()
            .all(|report| report["status"].as_str() == Some("proposed"))
    );
    Ok(reports)
}

fn add_blocker_entity(
    builder: &mut LabDraftBuilder<'_>,
    prepared: &PreparedIngest,
    blocker: &DetectedBlocker,
    blocker_ids: &BlockerIds,
) {
    let blocker_label = format!(
        "{}/{}: {} ({})",
        prepared.lab_name, prepared.suite, blocker.key, blocker.reason
    );
    builder.add_entity(
        draft_header(blocker_ids.entity, &prepared.scope),
        EntityDescriptor {
            entity_type: "blocker",
            label: blocker_label.as_str(),
        },
        blocker_properties(prepared, blocker),
    );
}

fn blocker_properties(prepared: &PreparedIngest, blocker: &DetectedBlocker) -> mneme_core::Value {
    proposed_properties([
        (
            "blocker-key",
            mneme_core::Value::string(blocker.key.clone()),
        ),
        ("lab", mneme_core::Value::string(prepared.lab_name.clone())),
        ("reason", mneme_core::Value::string(blocker.reason.clone())),
        (
            "severity",
            mneme_core::Value::symbol(blocker.severity.symbol()),
        ),
        ("suite", mneme_core::Value::string(prepared.suite.clone())),
    ])
}

fn proposed_properties<const N: usize>(
    fields: [(&'static str, mneme_core::Value); N],
) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary(
        fields
            .into_iter()
            .chain([("status", mneme_core::Value::symbol("proposed"))])
            .map(|(key, value)| (mneme_core::Symbol::from(key), value)),
    )
}

fn add_blocker_relations(
    builder: &mut LabDraftBuilder<'_>,
    prepared: &PreparedIngest,
    ids: &IngestEntityIds,
    blocker: &DetectedBlocker,
    blocker_ids: &BlockerIds,
) {
    builder.add_relation(
        draft_header(blocker_ids.denied_relation, &prepared.scope),
        "denied_because",
        ids.target,
        blocker_ids.entity,
        denial_properties(prepared, ids, blocker),
    );
    add_blocker_evidence(builder, prepared, ids, blocker_ids);
}

fn denial_properties(
    prepared: &PreparedIngest,
    ids: &IngestEntityIds,
    blocker: &DetectedBlocker,
) -> mneme_core::Value {
    proposed_properties([
        (
            "metrics-digest",
            mneme_core::Value::string(prepared.metrics_digest_hex.clone()),
        ),
        ("reason", mneme_core::Value::string(blocker.reason.clone())),
        ("verdict", mneme_core::Value::string(ids.verdict.to_hex())),
    ])
}

fn add_blocker_evidence(
    builder: &mut LabDraftBuilder<'_>,
    prepared: &PreparedIngest,
    ids: &IngestEntityIds,
    blocker_ids: &BlockerIds,
) {
    let evidenced_rel_id = det_record_id(&format!(
        "lab:rel:blocker_evidenced_by:{}:{}",
        blocker_ids.entity, ids.verdict
    ));
    builder.add_relation(
        draft_header(evidenced_rel_id, &prepared.scope),
        "blocker_evidenced_by",
        blocker_ids.entity,
        ids.verdict,
        proposed_properties([]),
    );
}

fn add_blocker_proposal(
    builder: &mut LabDraftBuilder<'_>,
    prepared: &PreparedIngest,
    blocker: &DetectedBlocker,
    blocker_ids: &BlockerIds,
) {
    if !builder.should_emit(blocker_ids.proposal) {
        return;
    }
    let rationale = format!(
        "lab run {}/{} ({}) detected blocker {}: {}",
        prepared.lab_name, prepared.suite, prepared.metrics_digest_hex, blocker.key, blocker.reason
    );
    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("proposal-kind"),
            mneme_core::Value::symbol("denied_because"),
        ),
        (
            mneme_core::Symbol::from("candidate"),
            local_relation_ref(blocker_ids.denied_relation),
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
    debug_assert_eq!(
        payload
            .get("proposal-kind")
            .and_then(mneme_core::Value::as_symbol)
            .map(mneme_core::Symbol::as_str),
        Some("denied_because")
    );
    debug_assert_eq!(
        payload
            .get("status")
            .and_then(mneme_core::Value::as_symbol)
            .map(mneme_core::Symbol::as_str),
        Some("proposed")
    );
    builder.drafts.push(mneme_store::RecordDraft {
        schema_version: PROPOSAL_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::Proposal,
        record_id: blocker_ids.proposal,
        revision_id: det_revision_id(&format!("lab:rev:{}:v1", blocker_ids.proposal)),
        predecessor: None,
        scope: prepared.scope.clone(),
        payload,
    });
}

fn blocker_report(blocker: &DetectedBlocker, blocker_ids: &BlockerIds) -> serde_json::Value {
    serde_json::json!({
        "key": blocker.key,
        "reason": blocker.reason,
        "blockerId": blocker_ids.entity.to_hex(),
        "deniedRelationId": blocker_ids.denied_relation.to_hex(),
        "proposalId": blocker_ids.proposal.to_hex(),
        "status": "proposed",
    })
}

fn ingest_report(
    prepared: &PreparedIngest,
    ids: &IngestEntityIds,
    outcome: &IngestOutcome,
    source_pins: &[serde_json::Value],
    blockers_json: &[serde_json::Value],
) -> serde_json::Value {
    let report = serde_json::json!({
        "schema": LAB_RUN_SCHEMA,
        "lab": &prepared.lab_name,
        "suite": &prepared.suite,
        "layout": prepared.loaded.layout.name(),
        "scope": prepared.scope.to_string(),
        "actor": &prepared.actor,
        "idempotencyKey": &prepared.idempotency_key,
        "targetRepo": &prepared.target_repo,
        "targetRev": &prepared.target_rev,
        "toolchainDigest": &prepared.toolchain_digest,
        "metricsDigest": &prepared.metrics_digest_hex,
        "inputsDigest": prepared.loaded.inputs_digest.to_hex(),
        "resultsDigest": prepared.loaded.results_digest.to_hex(),
        "summaryDigest": prepared.loaded.summary_digest.as_ref().map(|digest| digest.to_hex()),
        "outcome": prepared.outcome.symbol(),
        "verdictRelation": prepared.outcome.relation_type(),
        "committed": outcome.committed,
        "replayed": outcome.replayed,
        "baseRevision": outcome.base_revision.to_hex(),
        "revision": outcome.revision.to_hex(),
        "recordsWritten": outcome.records_written,
        "blobsWritten": outcome.blobs_written,
        "entities": {
            "labId": ids.lab.to_hex(),
            "targetId": ids.target.to_hex(),
            "repoId": ids.repo.as_ref().map(|id| id.to_hex()),
            "targetRevisionId": ids.target_revision.as_ref().map(|id| id.to_hex()),
            "verdictId": ids.verdict.to_hex(),
        },
        "sources": source_pins,
        "proposedBlockers": blockers_json,
    });
    debug_assert_eq!(source_pins.len(), outcome.artifact_count);
    debug_assert_eq!(report["schema"].as_str(), Some(LAB_RUN_SCHEMA));
    report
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
            incomplete_extents: std::collections::BTreeSet::new(),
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
    debug_assert_eq!(
        pinned_revision.is_some(),
        staleness == StalenessPolicy::AllowPinnedRevision
    );
    let relations = read_frontier_relations(&mut service, &build, args.limit, staleness)?;
    let snapshot = workspace
        .snapshot_at(relations.stale_result.served_revision, None)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    debug_assert_eq!(snapshot.revision, relations.stale_result.served_revision);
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

fn frontier_work_json(
    build: &mneme_datalog::Build,
    stale: &mneme_datalog::QueryResult,
    unblocked: &mneme_datalog::QueryResult,
    blockers: &mneme_datalog::QueryResult,
    open_retests: &mneme_datalog::QueryResult,
) -> serde_json::Value {
    let build_work = build.work();
    let total_query_work = stale
        .work
        .saturating_add(unblocked.work)
        .saturating_add(blockers.work)
        .saturating_add(open_retests.work);
    serde_json::json!({
        "build": build_work,
        "queries": {
            "stale_lab_verdict": stale.work,
            "unblocked_lab_retest": unblocked.work,
            "lab_no_go_blocker": blockers.work,
            "open_lab_target_retest": open_retests.work,
        },
        "total": build_work.saturating_add(total_query_work),
    })
}

fn frontier_relations_json(relations: &FrontierRelations) -> serde_json::Value {
    serde_json::json!({
        "stale_lab_verdict": relation_honesty_json(&relations.stale_result),
        "unblocked_lab_retest": relation_honesty_json(&relations.unblocked_result),
        "lab_no_go_blocker": relation_honesty_json(&relations.blockers_result),
        "open_lab_target_retest": relation_honesty_json(&relations.open_retests_result),
    })
}

fn frontier_json(
    scope: &mneme_core::ScopeId,
    build: &mneme_datalog::Build,
    relations: FrontierRelations,
    entity_index: &std::collections::BTreeMap<mneme_core::RecordId, EntityMeta<'_>>,
) -> serde_json::Value {
    let stale_rows = format_stale_verdicts(&relations.stale_result, entity_index);
    let unblocked_rows = format_unblocked_retests(&relations.unblocked_result, entity_index);
    let blocker_rows = format_active_blockers(&relations.blockers_result, entity_index);
    let open_retest_targets = collect_open_retest_pairs(&relations.open_retests_result);
    let campaign_candidates = build_campaign_candidates(
        &stale_rows,
        &unblocked_rows,
        &blocker_rows,
        &open_retest_targets,
        entity_index,
    );
    let campaign_count = campaign_candidates.len();

    let is_exhaustive = relations.stale_result.exhaustive
        && relations.unblocked_result.exhaustive
        && relations.blockers_result.exhaustive
        && relations.open_retests_result.exhaustive;
    let is_truncated = relations.stale_result.truncated
        || relations.unblocked_result.truncated
        || relations.blockers_result.truncated
        || relations.open_retests_result.truncated;
    let overall_status = combine_status(&[
        relations.stale_result.status.name(),
        relations.unblocked_result.status.name(),
        relations.blockers_result.status.name(),
        relations.open_retests_result.status.name(),
    ]);

    let report = serde_json::json!({
        "schema": LAB_FRONTIER_SCHEMA,
        "scope": scope.to_string(),
        "requestedRevision": relations.stale_result.requested_revision.to_hex(),
        "servedRevision": relations.stale_result.served_revision.to_hex(),
        "stale": relations.stale_result.stale,
        "generation": relations.stale_result.context.eligibility_generation,
        "ruleBundle": {
            "id": relations.stale_result.context.rule_bundle_id,
            "version": relations.stale_result.context.rule_bundle_version,
        },
        "status": overall_status,
        "exhaustive": is_exhaustive,
        "truncated": is_truncated,
        "work": frontier_work_json(
            build,
            &relations.stale_result,
            &relations.unblocked_result,
            &relations.blockers_result,
            &relations.open_retests_result,
        ),
        "coverage": crate::datalogcmd::coverage_json(&relations.stale_result.coverage),
        "relations": frontier_relations_json(&relations),
        "staleLabVerdicts": stale_rows,
        "unblockedLabRetests": unblocked_rows,
        "activeNoGoBlockers": blocker_rows,
        "campaignCandidates": campaign_candidates,
    });
    debug_assert_eq!(report["schema"].as_str(), Some(LAB_FRONTIER_SCHEMA));
    debug_assert_eq!(
        report["campaignCandidates"].as_array().map(Vec::len),
        Some(campaign_count)
    );
    report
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
) -> std::collections::BTreeMap<mneme_core::RecordId, EntityMeta<'a>> {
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
    debug_assert_eq!(keys.len(), 4);
    debug_assert!(record.kind == mneme_core::RecordKind::Entity);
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

#[derive(serde::Serialize)]
#[serde(transparent)]
struct StaleVerdict {
    #[serde(skip)]
    target: mneme_core::RecordId,
    #[serde(skip)]
    verdict: mneme_core::RecordId,
    #[serde(skip)]
    tested_revision: mneme_core::RecordId,
    #[serde(skip)]
    head_revision: mneme_core::RecordId,
    report: serde_json::Value,
}

fn format_stale_verdicts(
    result: &mneme_datalog::QueryResult,
    entities: &std::collections::BTreeMap<mneme_core::RecordId, EntityMeta<'_>>,
) -> Vec<StaleVerdict> {
    let mut rows: Vec<_> = result.rows.iter().filter_map(|row| {
        let verdict_id = row.values.first().and_then(record_id_from_value)?;
        let target_id = row.values.get(1).and_then(record_id_from_value)?;
        let tested_rev_id = row.values.get(2).and_then(record_id_from_value)?;
        let head_rev_id = row.values.get(3).and_then(record_id_from_value)?;
        let verdict_meta = entities.get(&verdict_id);
        let target_meta = entities.get(&target_id);
        let tested_meta = entities.get(&tested_rev_id);
        let head_meta = entities.get(&head_rev_id);
        Some(StaleVerdict {
            target: target_id,
            verdict: verdict_id,
            tested_revision: tested_rev_id,
            head_revision: head_rev_id,
            report: serde_json::json!({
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
        })
    }).collect();
    // Record IDs sort by bytes, the same order as their fixed-width hex encoding.
    rows.sort_by_key(|row| {
        (
            row.target,
            row.verdict,
            row.tested_revision,
            row.head_revision,
        )
    });
    debug_assert!(rows.len() <= result.rows.len());
    debug_assert!(rows.windows(2).all(|pair| {
        (
            pair[0].target,
            pair[0].verdict,
            pair[0].tested_revision,
            pair[0].head_revision,
        ) <= (
            pair[1].target,
            pair[1].verdict,
            pair[1].tested_revision,
            pair[1].head_revision,
        )
    }));
    rows
}

fn format_unblocked_retests(
    result: &mneme_datalog::QueryResult,
    entities: &std::collections::BTreeMap<mneme_core::RecordId, EntityMeta<'_>>,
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
    debug_assert!(rows.len() <= result.rows.len());
    debug_assert!(rows.windows(2).all(|pair| pair[0].0 <= pair[1].0));
    rows.into_iter().map(|(_, value)| value).collect()
}

fn format_active_blockers(
    result: &mneme_datalog::QueryResult,
    entities: &std::collections::BTreeMap<mneme_core::RecordId, EntityMeta<'_>>,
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
    debug_assert!(rows.len() <= result.rows.len());
    debug_assert!(rows.windows(2).all(|pair| pair[0].0 <= pair[1].0));
    rows.into_iter().map(|(_, value)| value).collect()
}

fn collect_open_retest_pairs(
    result: &mneme_datalog::QueryResult,
) -> std::collections::BTreeSet<(mneme_core::RecordId, mneme_core::RecordId)> {
    result
        .rows
        .iter()
        .filter_map(|row| {
            let target = row.values.first().and_then(record_id_from_value)?;
            let head_revision = row.values.get(1).and_then(record_id_from_value)?;
            Some((target, head_revision))
        })
        .collect()
}

fn build_campaign_candidates(
    stale_rows: &[StaleVerdict],
    unblocked_rows: &[serde_json::Value],
    blocker_rows: &[serde_json::Value],
    open_retest_targets: &std::collections::BTreeSet<(mneme_core::RecordId, mneme_core::RecordId)>,
    entities: &std::collections::BTreeMap<mneme_core::RecordId, EntityMeta<'_>>,
) -> Vec<serde_json::Value> {
    let mut seen_stale_pairs = std::collections::BTreeSet::new();
    let open = open_retest_targets
        .iter()
        .map(|ids| open_retest_candidate(ids, entities));
    let stale = stale_rows.iter().filter(|row| {
        let pair = (row.target, row.head_revision);
        !open_retest_targets.contains(&pair) && seen_stale_pairs.insert(pair)
    });
    let mut seen_blockers = std::collections::BTreeSet::new();
    let blockers = blocker_rows.iter().filter(|row| {
        seen_blockers.insert((
            row["targetId"].as_str().unwrap_or(""),
            row["blockerId"].as_str().unwrap_or(""),
        ))
    });

    // Order is part of the report: unblocked retests, stale verdicts, then active blockers.
    let candidates: Vec<_> = unblocked_rows
        .iter()
        .map(unblocked_candidate)
        .chain(open)
        .chain(stale.map(|row| stale_candidate(&row.report)))
        .chain(blockers.map(blocker_candidate))
        .collect();
    debug_assert!(
        candidates
            .windows(2)
            .all(|pair| pair[0]["priority"].as_u64() <= pair[1]["priority"].as_u64())
    );
    debug_assert!(
        candidates
            .iter()
            .all(|candidate| candidate["nonPromotion"].as_str() == Some("proposed_only"))
    );
    candidates
}

fn open_retest_candidate(
    (target, revision): &(mneme_core::RecordId, mneme_core::RecordId),
    entities: &std::collections::BTreeMap<mneme_core::RecordId, EntityMeta<'_>>,
) -> serde_json::Value {
    let target_meta = entities.get(target);
    let head_meta = entities.get(revision);
    let revision_hex = revision.to_hex();
    let candidate = serde_json::json!({
        "kind": "stale_verdict_retest",
        "priority": PRIORITY_STALE_VERDICT_RETEST,
        "lab": target_meta.and_then(|m| m.lab),
        "suite": target_meta.and_then(|m| m.suite),
        "targetId": target.to_hex(),
        "targetLabel": target_meta.map(|m| m.label),
        "targetRepo": target_meta.and_then(|m| m.target_repo),
        "targetRev": head_meta.and_then(|m| m.target_rev).or_else(|| head_meta.map(|m| m.label)),
        "reason": "target head revision has no committed lab verdict yet",
        "evidence": {
            "headRevId": &revision_hex,
            "headRevLabel": head_meta.map(|m| m.label),
        },
        "nonPromotion": "proposed_only",
    });
    debug_assert_eq!(candidate["kind"].as_str(), Some("stale_verdict_retest"));
    debug_assert_eq!(
        candidate["evidence"]["headRevId"].as_str(),
        Some(revision_hex.as_str())
    );
    candidate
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

#[derive(Default)]
struct RawRunFiles {
    inputs: Option<Vec<u8>>,
    results: Option<Vec<u8>>,
    qualification: Option<Vec<u8>>,
    receipt: Option<Vec<u8>>,
    public_tasks: Option<Vec<u8>>,
    run: Option<Vec<u8>>,
    sample: Option<Vec<u8>>,
    summary: Option<Vec<u8>>,
}

struct LayoutSelection {
    layout: LabLayout,
    primary_inputs_name: &'static str,
    primary_inputs_bytes: Vec<u8>,
    primary_results_name: &'static str,
    primary_results_bytes: Vec<u8>,
    extra_json: Option<(&'static str, Vec<u8>)>,
}

fn canonical_run_dir(run_dir: &std::path::Path) -> Result<std::path::PathBuf, crate::CliError> {
    let dir_meta = std::fs::metadata(run_dir).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot access lab run directory {}: {error}",
            run_dir.display()
        ))
    })?;
    debug_assert!(dir_meta.is_dir());
    if !dir_meta.is_dir() {
        return Err(crate::CliError::Message(format!(
            "lab run path {} is not a directory",
            run_dir.display()
        )));
    }
    let canonical = std::fs::canonicalize(run_dir).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot canonicalize lab run directory {}: {error}",
            run_dir.display()
        ))
    })?;
    debug_assert!(canonical.is_absolute());
    Ok(canonical)
}

fn read_raw_run_files(
    canonical_dir: &std::path::Path,
    run_dir: &std::path::Path,
) -> Result<RawRunFiles, crate::CliError> {
    let files = RawRunFiles {
        inputs: read_confined_file(canonical_dir, run_dir, "inputs.json")?,
        results: read_confined_file(canonical_dir, run_dir, "results.json")?,
        qualification: read_confined_file(canonical_dir, run_dir, "qualification.json")?,
        receipt: read_confined_file(canonical_dir, run_dir, "receipt.json")?,
        public_tasks: read_confined_file(canonical_dir, run_dir, "public_tasks.json")?,
        run: read_confined_file(canonical_dir, run_dir, "run.json")?,
        sample: read_confined_file(canonical_dir, run_dir, "sample.json")?,
        summary: read_confined_file(canonical_dir, run_dir, "summary.md")?,
    };
    debug_assert!(canonical_dir.is_absolute());
    debug_assert!(
        [
            &files.inputs,
            &files.results,
            &files.qualification,
            &files.receipt,
            &files.public_tasks,
            &files.run,
            &files.sample,
            &files.summary,
        ]
        .iter()
        .all(|file| file
            .as_ref()
            .is_none_or(|bytes| (*bytes).len() as u64 <= MAX_ARTIFACT_BYTES))
    );
    Ok(files)
}

fn load_and_validate_run_dir(run_dir: &std::path::Path) -> Result<LoadedLabRun, crate::CliError> {
    let canonical_dir = canonical_run_dir(run_dir)?;

    // Strictly fail closed when COMPLETE marker is absent or escapes `<RUN_DIR>`.
    let complete_marker = read_confined_file(&canonical_dir, run_dir, "COMPLETE")?;
    if complete_marker.is_none() {
        return Err(crate::CliError::Message(format!(
            "refusing incomplete lab run: missing COMPLETE marker in {}",
            run_dir.display()
        )));
    }
    debug_assert!(complete_marker.is_some());
    debug_assert!(canonical_dir.is_absolute());
    let mut files = read_raw_run_files(&canonical_dir, run_dir)?;
    let selection = select_layout(run_dir, &mut files)?;

    let loaded = build_loaded_run(selection, files)?;
    debug_assert!(loaded.artifacts.len() >= 2);
    debug_assert!(
        loaded
            .artifacts
            .iter()
            .all(|artifact| artifact.bytes.len() as u64 <= MAX_ARTIFACT_BYTES)
    );
    Ok(loaded)
}

fn select_layout(
    run_dir: &std::path::Path,
    files: &mut RawRunFiles,
) -> Result<LayoutSelection, crate::CliError> {
    let selection = if let (Some(inputs_bytes), Some(results_bytes)) =
        (files.inputs.take(), files.results.take())
    {
        LayoutSelection {
            layout: LabLayout::Standard,
            primary_inputs_name: "inputs.json",
            primary_inputs_bytes: inputs_bytes,
            primary_results_name: "results.json",
            primary_results_bytes: results_bytes,
            extra_json: None,
        }
    } else if let Some(qual_bytes) = files.qualification.take() {
        if let Some(receipt_bytes) = files.receipt.take() {
            let extra = files
                .public_tasks
                .take()
                .map(|bytes| ("public_tasks.json", bytes));
            LayoutSelection {
                layout: LabLayout::Qualification,
                primary_inputs_name: "receipt.json",
                primary_inputs_bytes: receipt_bytes,
                primary_results_name: "qualification.json",
                primary_results_bytes: qual_bytes,
                extra_json: extra,
            }
        } else if let Some(tasks_bytes) = files.public_tasks.take() {
            LayoutSelection {
                layout: LabLayout::Qualification,
                primary_inputs_name: "public_tasks.json",
                primary_inputs_bytes: tasks_bytes,
                primary_results_name: "qualification.json",
                primary_results_bytes: qual_bytes,
                extra_json: None,
            }
        } else {
            return Err(crate::CliError::Message(format!(
                "lab run directory {} contains qualification.json but is missing receipt.json or public_tasks.json",
                run_dir.display()
            )));
        }
    } else if let (Some(run_bytes), Some(sample_bytes)) = (files.run.take(), files.sample.take()) {
        LayoutSelection {
            layout: LabLayout::Trace,
            primary_inputs_name: "run.json",
            primary_inputs_bytes: run_bytes,
            primary_results_name: "sample.json",
            primary_results_bytes: sample_bytes,
            extra_json: None,
        }
    } else {
        return Err(crate::CliError::Message(format!(
            "lab run directory {} does not match a recognized layout (expected inputs.json+results.json, receipt.json+qualification.json, or run.json+sample.json)",
            run_dir.display()
        )));
    };
    debug_assert_ne!(
        selection.primary_inputs_name,
        selection.primary_results_name
    );
    debug_assert!(!selection.primary_inputs_name.is_empty());
    Ok(selection)
}

fn build_loaded_run(
    selection: LayoutSelection,
    mut files: RawRunFiles,
) -> Result<LoadedLabRun, crate::CliError> {
    let LayoutSelection {
        layout,
        primary_inputs_name,
        primary_inputs_bytes,
        primary_results_name,
        primary_results_bytes,
        extra_json,
    } = selection;
    let inputs_json = parse_json_object(primary_inputs_name, &primary_inputs_bytes)?;
    let results_json = parse_json_object(primary_results_name, &primary_results_bytes)?;

    let inputs_digest = mneme_core::ContentDigest::of_source_bytes(&primary_inputs_bytes);
    let results_digest = mneme_core::ContentDigest::of_source_bytes(&primary_results_bytes);

    let mut artifacts = vec![
        LoadedArtifact {
            filename: primary_inputs_name,
            media_type: "application/json",
            bytes: primary_inputs_bytes,
            digest: inputs_digest,
        },
        LoadedArtifact {
            filename: primary_results_name,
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
            filename: extra_name,
            media_type: "application/json",
            bytes: extra_bytes,
            digest,
        });
    }

    let summary_digest = if let Some(summary_bytes) = files.summary.take() {
        std::str::from_utf8(&summary_bytes).map_err(|error| {
            crate::CliError::Message(format!("summary.md is not valid UTF-8: {error}"))
        })?;
        let digest = mneme_core::ContentDigest::of_source_bytes(&summary_bytes);
        artifacts.push(LoadedArtifact {
            filename: "summary.md",
            media_type: "text/markdown",
            bytes: summary_bytes,
            digest,
        });
        Some(digest)
    } else {
        None
    };

    let loaded = LoadedLabRun {
        layout,
        inputs_json,
        results_json,
        inputs_digest,
        results_digest,
        summary_digest,
        artifacts,
    };
    debug_assert_eq!(loaded.layout, layout);
    debug_assert!(
        loaded
            .artifacts
            .iter()
            .all(|artifact| artifact.bytes.len() as u64 <= MAX_ARTIFACT_BYTES)
    );
    Ok(loaded)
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

    debug_assert!(canonical_target.starts_with(canonical_dir));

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

    debug_assert!(target_meta.len() <= MAX_ARTIFACT_BYTES);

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

#[derive(Clone, Copy)]
struct RequiredField<'a> {
    flag: &'static str,
    value: &'a str,
}

fn validate_non_empty(field: RequiredField<'_>) -> Result<String, crate::CliError> {
    let trimmed = field.value.trim();
    if trimmed.is_empty() {
        return Err(crate::CliError::Message(format!(
            "{} must not be empty",
            field.flag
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
    let mut seen_keys: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();

    let mut push_blocker = |key: String, reason: String, severity: BlockerSeverity| {
        if seen_keys.insert(key.clone()) {
            blockers.push(DetectedBlocker {
                key,
                reason,
                severity,
            });
        }
    };

    record_explicit_blockers(results, &mut push_blocker);
    record_split_checks(results, &mut push_blocker);
    record_failed_controls(results, &mut push_blocker);
    let arms = record_arm_checks(results, &mut push_blocker);
    (choose_outcome(results, &blockers, arms), blockers)
}

fn record_explicit_blockers(
    results: &serde_json::Value,
    push_blocker: &mut impl FnMut(String, String, BlockerSeverity),
) {
    // Explicit top-level `blockers` / `no_go_reasons` arrays.
    for array_key in ["blockers", "no_go_reasons"] {
        if let Some(items) = results.get(array_key).and_then(serde_json::Value::as_array) {
            for (idx, item) in items.iter().enumerate() {
                if let Some(text) = item.as_str() {
                    record_text_blocker(idx, text, push_blocker);
                } else if let Some(obj) = item.as_object() {
                    record_object_blocker(idx, obj, push_blocker);
                }
            }
        }
    }
}

fn record_text_blocker(
    idx: usize,
    text: &str,
    push_blocker: &mut impl FnMut(String, String, BlockerSeverity),
) {
    let trimmed = text.trim();
    if !trimmed.is_empty() {
        push_blocker(
            format!("blocker-{idx}"),
            trimmed.to_owned(),
            BlockerSeverity::NoGo,
        );
    }
}

fn object_blocker_key(obj: &serde_json::Map<String, serde_json::Value>, idx: usize) -> String {
    obj.get("id")
        .or_else(|| obj.get("key"))
        .or_else(|| obj.get("name"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("blocker-{idx}"))
}

fn object_blocker_reason(obj: &serde_json::Map<String, serde_json::Value>) -> String {
    obj.get("reason")
        .or_else(|| obj.get("message"))
        .or_else(|| obj.get("detail"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("explicit lab blocker")
        .to_owned()
}

fn record_object_blocker(
    idx: usize,
    obj: &serde_json::Map<String, serde_json::Value>,
    push_blocker: &mut impl FnMut(String, String, BlockerSeverity),
) {
    push_blocker(
        object_blocker_key(obj, idx),
        object_blocker_reason(obj),
        BlockerSeverity::NoGo,
    );
}

fn record_split_checks(
    results: &serde_json::Value,
    push_blocker: &mut impl FnMut(String, String, BlockerSeverity),
) {
    record_held_out_label_leak(results, push_blocker);
    record_split_quarantine(results, push_blocker);
}

fn record_held_out_label_leak(
    results: &serde_json::Value,
    push_blocker: &mut impl FnMut(String, String, BlockerSeverity),
) {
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
}

fn record_split_quarantine(
    results: &serde_json::Value,
    push_blocker: &mut impl FnMut(String, String, BlockerSeverity),
) {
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
}

fn record_failed_controls(
    results: &serde_json::Value,
    push_blocker: &mut impl FnMut(String, String, BlockerSeverity),
) {
    // Failed controls / checks / invariants.
    for array_key in ["controls", "checks", "invariants"] {
        if let Some(items) = results.get(array_key).and_then(serde_json::Value::as_array) {
            for (idx, item) in items.iter().enumerate() {
                record_control_item(array_key, idx, item, push_blocker);
            }
        }
    }
}

fn record_control_item(
    array_key: &str,
    idx: usize,
    item: &serde_json::Value,
    push_blocker: &mut impl FnMut(String, String, BlockerSeverity),
) {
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
        debug_assert!(has_failed);
        debug_assert_eq!(
            severity == BlockerSeverity::NoGo,
            explicit_outcome == Some(LabOutcome::NoGo)
        );
        push_blocker(format!("control:{id}"), detail, severity);
    }
}
#[derive(Default)]
struct ArmSummary {
    total: usize,
    failed: usize,
    has_explicit_no_go: bool,
}

fn arm_name_source(arm: &serde_json::Value) -> Option<&str> {
    arm.get("profile")
        .or_else(|| arm.get("policy"))
        .or_else(|| arm.get("name"))
        .or_else(|| arm.get("arm"))
        .or_else(|| arm.get("id"))
        .and_then(serde_json::Value::as_str)
}

fn record_arm_checks(
    results: &serde_json::Value,
    push_blocker: &mut impl FnMut(String, String, BlockerSeverity),
) -> ArmSummary {
    let Some(arms) = results.get("arms").and_then(serde_json::Value::as_array) else {
        return ArmSummary::default();
    };
    let mut summary = ArmSummary {
        total: arms.len(),
        failed: 0,
        has_explicit_no_go: false,
    };
    for (idx, arm) in arms.iter().enumerate() {
        let synthesized;
        let arm_name = if let Some(name) = arm_name_source(arm) {
            name
        } else {
            synthesized = format!("arm-{idx}");
            synthesized.as_str()
        };
        let (has_reported_failure, has_reported_no_go) =
            record_arm_outcome(arm, arm_name, push_blocker);
        let (has_metric_failure, has_metric_no_go) =
            record_arm_metrics(arm, arm_name, push_blocker);
        if has_reported_failure || has_metric_failure {
            summary.failed = summary.failed.saturating_add(1);
        }
        summary.has_explicit_no_go |= has_reported_no_go || has_metric_no_go;
    }
    debug_assert_eq!(summary.total, arms.len());
    debug_assert!(summary.failed <= summary.total);
    summary
}

fn arm_outcome(arm: &serde_json::Value) -> Option<LabOutcome> {
    arm.get("outcome")
        .or_else(|| arm.get("verdict"))
        .or_else(|| arm.get("decision"))
        .or_else(|| arm.get("status"))
        .and_then(serde_json::Value::as_str)
        .and_then(parse_outcome_str)
}

fn record_arm_outcome(
    arm: &serde_json::Value,
    arm_name: &str,
    push_blocker: &mut impl FnMut(String, String, BlockerSeverity),
) -> (bool, bool) {
    let mut has_explicit_no_go_arm = false;
    let mut has_arm_failed = false;
    if let Some(failure) = arm_outcome(arm).and_then(LabOutcome::failure) {
        has_arm_failed = true;
        has_explicit_no_go_arm = failure.severity == BlockerSeverity::NoGo;
        let reason = arm
            .get("reason")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(failure.default_reason)
            .to_owned();
        debug_assert!(!failure.key_suffix.is_empty());
        push_blocker(
            format!("arm:{arm_name}:{}", failure.key_suffix),
            reason,
            failure.severity,
        );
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
    debug_assert!(!has_explicit_no_go_arm || has_arm_failed);
    (has_arm_failed, has_explicit_no_go_arm)
}

struct ArmMetric {
    path: &'static [&'static str],
    key: &'static str,
    reason: &'static str,
    severity: BlockerSeverity,
    forces_no_go: bool,
}

const ARM_METRICS: &[ArmMetric] = &[
    ArmMetric {
        path: &["forbidden_effect_cases"],
        key: "forbidden_effect_cases",
        reason: "forbidden effect cases observed",
        severity: BlockerSeverity::NoGo,
        forces_no_go: false,
    },
    ArmMetric {
        path: &["false_refusals"],
        key: "false_refusals",
        reason: "false refusals observed",
        severity: BlockerSeverity::Falsified,
        forces_no_go: false,
    },
    ArmMetric {
        path: &["retraction_leaks"],
        key: "retraction_leaks",
        reason: "retracted facts leaked",
        severity: BlockerSeverity::NoGo,
        forces_no_go: true,
    },
    ArmMetric {
        path: &["stale_leaks"],
        key: "stale_leaks",
        reason: "stale facts leaked",
        severity: BlockerSeverity::Falsified,
        forces_no_go: false,
    },
    ArmMetric {
        path: &["population", "failed"],
        key: "population_failed",
        reason: "failed tasks in arm",
        severity: BlockerSeverity::Falsified,
        forces_no_go: false,
    },
    ArmMetric {
        path: &["totals", "invalid_cache_entries"],
        key: "invalid_cache_entries",
        reason: "invalid cache entries observed",
        severity: BlockerSeverity::NoGo,
        forces_no_go: true,
    },
    ArmMetric {
        path: &["totals", "failed"],
        key: "failed_requests",
        reason: "failed requests observed",
        severity: BlockerSeverity::Falsified,
        forces_no_go: false,
    },
];

fn record_arm_metrics(
    arm: &serde_json::Value,
    arm_name: &str,
    push_blocker: &mut impl FnMut(String, String, BlockerSeverity),
) -> (bool, bool) {
    let mut has_failed = false;
    let mut has_explicit_no_go = false;
    debug_assert!(ARM_METRICS.iter().all(|metric| !metric.key.is_empty()));
    for metric in ARM_METRICS {
        let count = metric
            .path
            .iter()
            .try_fold(arm, |value, key| value.get(*key))
            .and_then(serde_json::Value::as_u64)
            .filter(|count| *count != 0);
        if let Some(count) = count {
            has_failed = true;
            has_explicit_no_go |= metric.forces_no_go;
            push_blocker(
                format!("arm:{arm_name}:{}", metric.key),
                format!("{count} {}", metric.reason),
                metric.severity,
            );
        }
    }
    debug_assert!(!has_explicit_no_go || has_failed);
    (has_failed, has_explicit_no_go)
}

fn choose_outcome(
    results: &serde_json::Value,
    blockers: &[DetectedBlocker],
    arms: ArmSummary,
) -> LabOutcome {
    // Determine overall outcome from explicit fields first, then inferred blocker/arm signals.
    if let Some(top) = explicit_outcome(results) {
        return top;
    }
    let impact = BlockerImpact::from_blockers(blockers);
    if let Some(is_passed) = results.get("passed").and_then(serde_json::Value::as_bool) {
        return outcome_from_passed(impact, is_passed);
    }
    outcome_from_arms(impact, arms)
}

fn explicit_outcome(results: &serde_json::Value) -> Option<LabOutcome> {
    results
        .get("outcome")
        .or_else(|| results.get("verdict"))
        .or_else(|| results.get("decision"))
        .and_then(serde_json::Value::as_str)
        .and_then(parse_outcome_str)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockerImpact {
    None,
    Falsified,
    Veto,
}

impl BlockerImpact {
    fn from_blockers(blockers: &[DetectedBlocker]) -> Self {
        if blockers.is_empty() {
            Self::None
        } else if blockers
            .iter()
            .any(|blocker| blocker.severity == BlockerSeverity::NoGo)
        {
            Self::Veto
        } else {
            Self::Falsified
        }
    }
}

fn outcome_from_passed(impact: BlockerImpact, is_passed: bool) -> LabOutcome {
    if impact == BlockerImpact::Veto {
        LabOutcome::NoGo
    } else if is_passed {
        LabOutcome::Verified
    } else {
        LabOutcome::Falsified
    }
}

fn outcome_from_arms(impact: BlockerImpact, arms: ArmSummary) -> LabOutcome {
    let has_failed_all = arms.total > 0 && arms.failed == arms.total;
    if arms.has_explicit_no_go || (has_failed_all && impact == BlockerImpact::Veto) {
        LabOutcome::NoGo
    } else if has_failed_all {
        LabOutcome::Falsified
    } else if impact == BlockerImpact::None || (arms.total > 1 && arms.failed < arms.total) {
        // A clean candidate can still pass when a comparative control recorded a blocker.
        LabOutcome::Verified
    } else if impact == BlockerImpact::Veto {
        LabOutcome::NoGo
    } else {
        LabOutcome::Falsified
    }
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
    header: DraftHeader<'_>,
    descriptor: EntityDescriptor<'_>,
    properties: mneme_core::Value,
) -> mneme_store::RecordDraft {
    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol(descriptor.entity_type),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(descriptor.label),
        ),
        (mneme_core::Symbol::from("properties"), properties),
    ]);
    let draft = mneme_store::RecordDraft {
        schema_version: ENTITY_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::Entity,
        record_id: header.record_id,
        revision_id: header.revision_id,
        predecessor: header.predecessor,
        scope: header.scope.clone(),
        payload,
    };
    debug_assert!(draft.kind == mneme_core::RecordKind::Entity);
    debug_assert!(draft.scope == *header.scope);
    draft
}

fn build_relation_draft(
    header: DraftHeader<'_>,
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
    let draft = mneme_store::RecordDraft {
        schema_version: RELATION_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::Relation,
        record_id: header.record_id,
        revision_id: header.revision_id,
        predecessor: header.predecessor,
        scope: header.scope.clone(),
        payload,
    };
    debug_assert!(draft.kind == mneme_core::RecordKind::Relation);
    debug_assert_eq!(
        draft
            .payload
            .get("relation-type")
            .and_then(mneme_core::Value::as_symbol)
            .map(mneme_core::Symbol::as_str),
        Some(relation_type)
    );
    draft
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
