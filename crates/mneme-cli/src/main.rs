//! Mneme command-line interface.
//!
//! The CLI is an imperative shell around the deterministic core: it reads and
//! writes files and stdin/stdout, but every record it validates, digests, or
//! transports goes through the same versioned contracts that later storage,
//! MCP, and UI adapters use. Diagnostics go to stderr; machine data goes to
//! stdout.
#![allow(unknown_lints, module_file_count)] // one module per command family keeps the dispatch table readable
#![cfg_attr(dylint_lib = "octet", feature(register_tool), register_tool(octet))]

use std::io::{Read, Write};

use clap::{Parser, Subcommand};

mod agentcmd;
mod audiocmd;
mod authimportcmd;
mod benchmarkcmd;
mod branchcmd;
mod capturecmd;
mod checkcmd;
mod codecmd;
mod consolidatecmd;
mod daemoncmd;
mod datalogcmd;
mod dictationcmd;
mod directioncmd;
mod documentcmd;
mod entitycmd;
mod exchangecmd;
mod federationcmd;
mod gwcmd;
mod imagecmd;
mod implementationcmd;
mod inetcmd;
mod ingestcmd;
mod inkcmd;
mod labcmd;
mod memorycmd;
mod minercmd;
mod modelconfig;
mod pagescmd;
mod playbookcmd;
mod prologcmd;
mod readercmd;
mod relationscmd;
mod researchcmd;
mod revisecmd;
mod scopepolicycmd;
mod synccmd;
mod watchcmd;
mod workspacecmd;

#[derive(Parser)]
#[command(
    name = "mneme",
    version,
    about = "Local knowledge workspace and durable external memory"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
// Every parsed top-level subcommand requires its own handler.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Command {
    /// Bounded engineering investigations and revision-pinned passage citations.
    Research {
        #[command(subcommand)]
        command: researchcmd::Command,
    },
    /// Versioned project direction and bounded read-only handoff context.
    Direction {
        #[command(subcommand)]
        command: directioncmd::Command,
    },
    /// Evidence and belief inspection.
    Memory {
        #[command(subcommand)]
        command: MemoryCmd,
    },
    /// Copy-on-write epistemic memory branches and Memory PR workflows.
    Branch {
        #[command(subcommand)]
        command: branchcmd::Command,
    },
    /// Versioned procedural playbooks with deterministic dependency invalidation.
    Playbook {
        #[command(subcommand)]
        command: playbookcmd::Command,
    },
    /// Prospective memory DBSP watch subscriptions and bounded delta polling.
    Watch {
        #[command(subcommand)]
        command: watchcmd::Command,
    },
    /// Policy-tiered scope admission and explicit human cross-tier promotion (#69).
    ScopePolicy {
        #[command(subcommand)]
        command: scopepolicycmd::Command,
    },
    /// Durable workspace coordination.
    Workspace {
        #[command(subcommand)]
        command: WorkspaceCmd,
    },
    /// Lossless Preserves transport operations.
    Transport {
        #[command(subcommand)]
        command: TransportCommand,
    },
    /// Typed record schema operations.
    Record {
        #[command(subcommand)]
        command: RecordCommand,
    },
    /// Engine evaluation harness.
    Eval {
        #[command(subcommand)]
        command: EvalCommand,
    },
    /// Source-first AsciiDoc documents.
    Document {
        #[command(subcommand)]
        command: DocumentCmd,
    },
    /// Indexed entity metadata queries.
    Entity {
        #[command(subcommand)]
        command: entitycmd::Command,
    },
    /// Identifier-driven bibliographic ingestion (arXiv ID or DOI).
    Ingest(ingestcmd::IngestArgs),
    /// Voice notes: audio import, transcription and the whisper.cpp worker.
    Audio {
        #[command(subcommand)]
        command: audiocmd::Command,
    },
    /// Handwritten images/PDFs: originals, bounded renders and page jobs.
    Pages {
        #[command(subcommand)]
        command: pagescmd::Command,
    },
    /// Editable retained ink originals, history, recovery and handwriting.
    Ink {
        #[command(subcommand)]
        command: inkcmd::Command,
    },
    /// Incremental dictation, exact draft recovery and real-backend qualification.
    Dictation {
        #[command(subcommand)]
        command: dictationcmd::Command,
    },
    /// Retained local PNG/JPEG image attachments.
    Image {
        #[command(subcommand)]
        command: imagecmd::Command,
    },
    /// Signed exchange of authored records between device workspaces.
    Exchange {
        #[command(subcommand)]
        command: exchangecmd::Command,
    },
    /// Peer-to-peer Iroh BLAKE3 blob/bundle sync, LAN discovery, and head gossip.
    Sync {
        #[command(subcommand)]
        command: synccmd::Command,
    },
    /// Persistent multi-client daemon (`mnemed`): warm caches, Unix socket, HTTP MCP, stdio proxy.
    Daemon {
        #[command(subcommand)]
        command: daemoncmd::Command,
    },
    /// Shared local agent memory API and stdio MCP.
    Agent {
        #[command(subcommand)]
        command: AgentCmd,
    },
    /// External miner contract runner (`mneme.miner-proposal.v1`).
    Miner {
        #[command(subcommand)]
        command: minercmd::Command,
    },
    /// Standing Datalog Dual-Graph coverage queries and deterministic asset keying.
    Datalog {
        #[command(subcommand)]
        command: datalogcmd::Command,
    },
    /// Versioned OpenSpec work and independently executed verification observations.
    Implementation {
        #[command(subcommand)]
        command: implementationcmd::Command,
    },
    /// First-class code indexing, clone/oracle ingest, and graph analysis.
    Code {
        #[command(subcommand)]
        command: codecmd::Command,
    },
    /// Universal Onix lab-run receipt ingestion and read-only Datalog frontier queries.
    Lab {
        #[command(subcommand)]
        command: labcmd::Command,
    },
    /// Zero-write consistency check for `.mneme` files and AsciiDoc `[mneme]` blocks.
    Check(checkcmd::CheckArgs),
    /// Explain one current assertion with minimal-support antichains and ASPIC+ verdict.
    Explain(memorycmd::ExplainArgs),
    /// Federated read-only exploration: Vault Atlas, Resonance, Frontier, Counterfactuals, Time-Lapse, Glass Citations, Living Notes, and Memex Trails.
    Explore {
        #[command(subcommand)]
        command: mneme_cli::explorecmd::Command,
    },
}

#[derive(Subcommand)]
pub(crate) enum AgentCmd {
    /// Execute one tagged JSON command document.
    Execute {
        #[arg(long)]
        session: std::path::PathBuf,
        /// Operator-owned embedding worker profile, pinned for this command.
        #[arg(long)]
        semantic_config: Option<std::path::PathBuf>,
        /// Tagged command document file; `-` or omitted reads stdin.
        input: Option<String>,
    },
    /// Print supported API versions, operations, and modes.
    Capabilities {
        #[arg(long)]
        session: std::path::PathBuf,
        /// Operator-owned embedding worker profile; absent means unavailable.
        #[arg(long)]
        semantic_config: Option<std::path::PathBuf>,
    },
    /// Serve newline-delimited JSON-RPC MCP over stdin/stdout.
    Mcp {
        #[arg(long)]
        session: std::path::PathBuf,
        /// Operator-owned embedding worker profile, pinned until server restart.
        #[arg(long)]
        semantic_config: Option<std::path::PathBuf>,
        /// Enable Code Mode progressive discovery (`mneme_search_tools` + `mneme_execute_tool`).
        /// Default is ON (also configurable via `MNEME_MCP_CODE_MODE=1|0`); kept for explicit compatibility.
        #[arg(long, conflicts_with = "full_catalog")]
        code_mode: bool,
        /// Disable Code Mode and advertise the full 44-tool catalog in `tools/list` (compatibility opt-out; also `MNEME_MCP_CODE_MODE=0`).
        #[arg(long, conflicts_with = "code_mode")]
        full_catalog: bool,
        /// Opt-in path to append content-free JSONL operation trace records (or set MNEME_MCP_TRACE_PATH).
        #[arg(long)]
        trace_log: Option<std::path::PathBuf>,
        /// Harness label recorded on opt-in trace entries (e.g. omp, claude-code, codex; or set MNEME_MCP_HARNESS).
        #[arg(long)]
        trace_harness: Option<String>,
        /// Always BLAKE3-hash every scope label in trace records (or set MNEME_MCP_TRACE_REDACT_SCOPES=1).
        #[arg(long)]
        trace_redact_scopes: bool,
    },
    /// Audit a derived claim candidate against Conservation of Epistemic Warrant (Wave 16 Cairn #8).
    AuditWarrant(memorycmd::epistemiccal::AuditWarrantArgs),
}

#[derive(Subcommand)]
// Every parsed memory subcommand requires its own handler.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum MemoryCmd {
    /// Import one signed assertion bundle under an explicit local issuer policy.
    ImportAuthenticated(authimportcmd::ImportArgs),
    /// Explain one current assertion with bounded evidence and minimal-support antichains.
    Explain(memorycmd::ExplainArgs),
    /// Current beliefs under an explicit scope, time, and epistemic layer (`certain` or `shadow`).
    Beliefs(memorycmd::BeliefArgs),
    /// Compare two workspace revisions (or as-of slots) with 3-way `Active` / `Dead` / `Absent` classification.
    Diff(memorycmd::DiffArgs),
    /// Detected conflicts in a belief view.
    Conflicts {
        root: std::path::PathBuf,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        at: String,
    },
    /// Root-source corroboration for an assertion.
    Corroboration {
        root: std::path::PathBuf,
        assertion: String,
    },
    /// Retained revisions of one record.
    Revisions {
        root: std::path::PathBuf,
        record: String,
    },
    /// Review or execute a scoped retention operation.
    ///
    /// Exactly one selector is accepted, and the operation decides which one
    /// it accepts: expiry takes `--assertion`, retraction takes `--assertion`
    /// or `--source`, kernel-contract takes `--assertion`, and pruning or
    /// forgetting takes `--source` or `--digest`.
    Retain(memorycmd::RetentionArgs),
    /// Plan a Hansson kernel contraction or Levi-identity belief revision
    /// (`B * φ = (B ÷_σ ¬φ) + φ`) without mutating workspace state.
    Revise(revisecmd::ReviseArgs),
    /// Print safe progress for one retention operation.
    RetentionStatus {
        root: std::path::PathBuf,
        operation: String,
    },
    /// Resume cleanup for one retention operation.
    RetentionResume {
        root: std::path::PathBuf,
        operation: String,
    },
    /// Cancel outstanding cleanup while retaining the barrier.
    RetentionCancel {
        root: std::path::PathBuf,
        operation: String,
    },
    /// Print minimal retention audit metadata.
    #[command(visible_alias = "retention-audit")]
    Audit {
        root: std::path::PathBuf,
        operation: String,
    },
    /// Print records reached by one bounded Datalog rule query.
    ///
    /// The rule file is a tagged JSON document holding the versioned rule
    /// bundle (`id`, `version`, `schema-version`, `base-predicates`,
    /// `complete-predicates`, `rules`).
    Query {
        root: std::path::PathBuf,
        #[command(flatten)]
        options: QueryOptions,
        #[command(flatten)]
        limits: DatalogLimits,
    },
    /// Explain why a target ground atom was not derived under one Datalog rule bundle.
    ExplainMissing {
        root: std::path::PathBuf,
        #[command(flatten)]
        options: ExplainMissingOptions,
        #[command(flatten)]
        limits: DatalogLimits,
    },
    /// Inspect projection-local epistemic-stratified e-graph equivalence classes and e-nodes.
    Eclasses {
        root: std::path::PathBuf,
        #[command(flatten)]
        options: EclassesOptions,
        #[command(flatten)]
        limits: DatalogLimits,
    },
    /// Run epistemic-stratified, cycle-safe cost-based extraction over a projection's e-graph.
    Extract {
        root: std::path::PathBuf,
        #[command(flatten)]
        options: ExtractOptions,
        #[command(flatten)]
        limits: DatalogLimits,
    },
    /// Run one consolidation job and commit its proposals as proposed
    /// assertions.
    ///
    /// Nothing on this path accepts an assertion or rewrites an accepted one.
    Consolidate {
        root: std::path::PathBuf,
        #[command(flatten)]
        options: JobOptions,
        #[command(flatten)]
        limits: ConsolidationLimits,
    },
    /// Run one bounded Prolog query through the engine named by
    /// `MNEME_SCRYER_PROLOG`.
    ///
    /// The goal is either `predicate(term, ...)` text or a tagged JSON atom,
    /// and the rule file is a tagged JSON dictionary with `rules`,
    /// optional `features` and optional `allowed-predicates`.
    Prove(prologcmd::ProveCommand),
    /// Serve one vault strictly read-only over `irpc` (Iroh and optional Quinn).
    Serve(federationcmd::ServeArgs),
    /// Automatically discover proposed relations across committed documents
    /// (canonical links, unlinked entity mentions, and lexical neighborhoods),
    /// with optional Datalog closure.
    DiscoverRelations {
        root: std::path::PathBuf,
        #[command(flatten)]
        options: relationscmd::DiscoverOptions,
        #[command(flatten)]
        limits: DatalogLimits,
    },
    /// Bounded Global-Workspace epistemic query over active, non-retracted beliefs.
    WorkspaceQuery {
        root: std::path::PathBuf,
        #[command(flatten)]
        options: gwcmd::WorkspaceQueryOptions,
    },
    /// Submit a fast-loop discovery strictly as a provisional consolidation proposal (#71, #83).
    ProposeConsolidation {
        root: std::path::PathBuf,
        #[command(flatten)]
        options: gwcmd::ProposeConsolidationOptions,
    },
    /// Validate, explicitly promote, or reject a provisional consolidation proposal (#71, #83).
    ReviewConsolidation {
        root: std::path::PathBuf,
        #[command(flatten)]
        options: gwcmd::ReviewConsolidationOptions,
    },
    /// Export labeled `(hypothesis, bridge, verdict)` oracle-verdict tuples of
    /// one scope as deterministic, read-only JSONL (`mneme.oracle-verdict-export.v1`).
    ///
    /// Uses scope-limited snapshot reads (`scoped_view_at_for_scope`) so an
    /// unreadable payload in an unrelated scope cannot block exporting the
    /// target scope.
    ExportOracleVerdicts(memorycmd::oracleexport::OracleExportArgs),
    /// Bounded recall with Wave 6 BM25F/bitemporal/query-budget and opt-in reranker options.
    Recall(memorycmd::RecallArgs),
    /// Read-only vectorless hierarchical tree-navigation recall (`#68` PageIndex).
    TreeNav(memorycmd::treenav::TreeNavArgs),
    /// Read-only, proposed-only ontology bridge-axiom abduction (`#80` NeurOWL).
    AbduceAxioms(memorycmd::abduce::AbduceAxiomsArgs),
    /// Read-only, proposed-only iterative Prolog Horn-clause rule induction (`#104` ALBI).
    InduceRules(memorycmd::induce::InduceRulesArgs),
    /// Read-set DAG lineage collapse, effective sample size (`N_eff`), and lineage-adjusted opinion (Wave 16 Cairn #1).
    Lineage(memorycmd::epistemiccal::LineageArgs),
    /// Per-producer proper-scoring calibration ledger and Subjective Logic trust discounting (Wave 16 Cairn #2).
    Calibration(memorycmd::epistemiccal::CalibrationArgs),
    /// Evaluate validity envelopes against world state and optional O(Delta) transitions.
    RegimeStatus(memorycmd::epistemicregime::RegimeStatusArgs),
    /// Synthesize quantitative metric-bound and pairwise contradiction attacks.
    CheckBounds(memorycmd::epistemicregime::CheckBoundsArgs),
    /// Rank epistemic debt and crucial experiments by exact rational Value of Information (VOI).
    PlanExperiments(memorycmd::epistemicplan::PlanExperimentsArgs),
    /// Assess Pearl Rung 2-3 causal backdoor and d-separation identifiability.
    CausalAudit(memorycmd::epistemicregime::CausalAuditArgs),
    /// Decompose belief disagreement between two pinned views/scopes/workspaces (Aumann).
    DecomposeDisagreement(memorycmd::epistemicplan::DecomposeDisagreementArgs),
    /// Strictly read-only, opt-in spaced-repetition retrievability scoring and model comparison (`#75`).
    Retrievability(memorycmd::retrievability::RetrievabilityArgs),
    /// Strictly read-only, proposed-only VADAOrchestra neuro-symbolic workflow planning (`#106`).
    Orchestra(memorycmd::orchestra::OrchestraArgs),
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub(crate) enum ProveModeArg {
    GroundTest,
    FindOne,
    Enumerate,
    Collect,
}

impl ProveModeArg {
    fn query_mode(self) -> mneme_prolog::QueryMode {
        match self {
            Self::GroundTest => mneme_prolog::QueryMode::GroundTest,
            Self::FindOne => mneme_prolog::QueryMode::FindOne,
            Self::Enumerate => mneme_prolog::QueryMode::Enumerate,
            Self::Collect => mneme_prolog::QueryMode::Collect,
        }
    }
}

/// The exactly-one target selector of a retention operation.
///
/// The group is refused before dispatch when no selector, or more than one, is
/// supplied, so an ignored flag can never be mistaken for an applied one.
#[derive(clap::Args)]
#[group(required = true, multiple = false)]
pub(crate) struct RetentionSelector {
    /// Source record identity.
    #[arg(long)]
    pub(crate) source: Option<String>,
    /// Assertion record identity.
    #[arg(long)]
    pub(crate) assertion: Option<String>,
    /// Raw source-content digest in hexadecimal.
    #[arg(long)]
    pub(crate) digest: Option<String>,
}

/// What one bounded Datalog query asks of the workspace.
#[derive(clap::Args)]
pub(crate) struct QueryOptions {
    #[arg(long)]
    pub(crate) scope: String,
    /// Tagged JSON rule bundle document.
    #[arg(long)]
    pub(crate) rules: std::path::PathBuf,
    /// Relation the query names.
    #[arg(long)]
    pub(crate) relation: String,
    /// Workspace revision to pin; defaults to the current head.
    #[arg(long)]
    pub(crate) at: Option<String>,
    /// Principal recorded in evaluation metadata.
    #[arg(long, default_value = "local-operator")]
    pub(crate) actor: String,
    /// Attach a read-only vault as `<ALIAS>=<VAULT_ROOT_OR_IROH_URI>[@<REVISION>]`.
    /// Repeat the option to attach multiple vaults.
    #[arg(long = "attach", value_name = "ALIAS=TARGET[@REV]")]
    pub(crate) attach: Vec<String>,
    #[command(flatten)]
    pub(crate) remote_attach: federationcmd::RemoteAttachOptions,
    /// Row limit for this query.
    #[arg(long, default_value_t = 100)]
    pub(crate) limit: usize,
}

/// What one bounded Datalog Why-Not explanation asks of the workspace.
#[derive(clap::Args)]
pub(crate) struct ExplainMissingOptions {
    #[arg(long)]
    pub(crate) scope: String,
    /// Tagged JSON rule bundle document.
    #[arg(long)]
    pub(crate) rules: std::path::PathBuf,
    /// Relation the target ground atom names (paired with `--term`).
    #[arg(long, conflicts_with = "atom", required_unless_present = "atom")]
    pub(crate) relation: Option<String>,
    /// Ground term value for `--relation` (`record:<hex>`, `revision:<hex>`, `symbol:<name>`, `string:<text>`, `int:<n>`, `bool:<true|false>`, or tagged JSON).
    #[arg(long = "term", value_name = "VALUE", requires = "relation")]
    pub(crate) terms: Vec<String>,
    /// Target ground atom as `predicate(term, ...)` text or JSON (`{"predicate": "...", "terms": [...]}`).
    #[arg(long, conflicts_with = "relation")]
    pub(crate) atom: Option<String>,
    /// Workspace revision to pin; defaults to the current head.
    #[arg(long)]
    pub(crate) at: Option<String>,
    /// Principal recorded in evaluation metadata.
    #[arg(long, default_value = "local-operator")]
    pub(crate) actor: String,
    /// Attach a read-only vault as `<ALIAS>=<VAULT_ROOT_OR_IROH_URI>[@<REVISION>]`.
    /// Repeat the option to attach multiple vaults.
    #[arg(long = "attach", value_name = "ALIAS=TARGET[@REV]")]
    pub(crate) attach: Vec<String>,
    #[command(flatten)]
    pub(crate) remote_attach: federationcmd::RemoteAttachOptions,
    /// Work budget for the Why-Not explanation traversal.
    #[arg(long, default_value_t = 10_000)]
    pub(crate) explain_max_work: u64,
    /// Recursion depth bound for the Why-Not explanation traversal.
    #[arg(long, default_value_t = 16)]
    pub(crate) explain_max_depth: u32,
    /// Maximum number of reasons emitted per goal frame.
    #[arg(long, default_value_t = 64)]
    pub(crate) explain_max_reasons: u32,
}

/// Epistemic stratum selector for `memory extract`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
// Every accepted CLI stratum must map to an engine epistemic status.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum ExtractStratumArg {
    Accepted,
    Proposed,
}

impl ExtractStratumArg {
    pub(crate) const fn to_epistemic_status(self) -> mneme_datalog::EpistemicStatus {
        match self {
            ExtractStratumArg::Accepted => mneme_datalog::EpistemicStatus::Accepted,
            ExtractStratumArg::Proposed => mneme_datalog::EpistemicStatus::Proposed,
        }
    }
}

/// Options for `memory eclasses`.
#[derive(clap::Args)]
pub(crate) struct EclassesOptions {
    #[arg(long)]
    pub(crate) scope: String,
    /// Tagged JSON rule bundle document (supports Egglog `actions` and `lattice_merge`).
    #[arg(long)]
    pub(crate) rules: std::path::PathBuf,
    /// Workspace revision to pin; defaults to the current head.
    #[arg(long)]
    pub(crate) at: Option<String>,
    /// Principal recorded in evaluation metadata.
    #[arg(long, default_value = "local-operator")]
    pub(crate) actor: String,
    /// Attach a read-only vault as `<ALIAS>=<VAULT_ROOT_OR_IROH_URI>[@<REVISION>]`.
    #[arg(long = "attach", value_name = "ALIAS=TARGET[@REV]")]
    pub(crate) attach: Vec<String>,
    #[command(flatten)]
    pub(crate) remote_attach: federationcmd::RemoteAttachOptions,
}

/// Options for `memory extract`.
#[derive(clap::Args)]
pub(crate) struct ExtractOptions {
    #[arg(long)]
    pub(crate) scope: String,
    /// Tagged JSON rule bundle document (supports Egglog `actions` and `lattice_merge`).
    #[arg(long)]
    pub(crate) rules: std::path::PathBuf,
    /// Target value or constructor expression (e.g. `add(x, 0)`, `symbol:x`, `record:<hex>`).
    #[arg(long)]
    pub(crate) target: String,
    /// Epistemic stratum (`accepted` never uses `proposed` rewrites; `proposed` includes both).
    #[arg(long, value_enum, default_value_t = ExtractStratumArg::Proposed)]
    pub(crate) stratum: ExtractStratumArg,
    /// Optional per-constructor cost weights as `<constructor>=<u64>` (switches to `WeightedCost`).
    #[arg(long = "weight", value_name = "CTOR=COST")]
    pub(crate) weights: Vec<String>,
    /// Workspace revision to pin; defaults to the current head.
    #[arg(long)]
    pub(crate) at: Option<String>,
    /// Principal recorded in evaluation metadata.
    #[arg(long, default_value = "local-operator")]
    pub(crate) actor: String,
    /// Attach a read-only vault as `<ALIAS>=<VAULT_ROOT_OR_IROH_URI>[@<REVISION>]`.
    #[arg(long = "attach", value_name = "ALIAS=TARGET[@REV]")]
    pub(crate) attach: Vec<String>,
    #[command(flatten)]
    pub(crate) remote_attach: federationcmd::RemoteAttachOptions,
}

/// Evaluation bounds for a Datalog build and query.
#[derive(clap::Args)]
pub(crate) struct DatalogLimits {
    #[arg(long)]
    max_work: Option<u64>,
    #[arg(long)]
    max_time_ms: Option<u128>,
    #[arg(long)]
    max_result_rows: Option<usize>,
    #[arg(long)]
    max_supports_per_fact: Option<usize>,
    #[arg(long)]
    max_recursion_depth: Option<usize>,
}

impl DatalogLimits {
    /// The bounds this request uses, defaulting to the Datalog profile.
    ///
    /// The unset bounds carry the Datalog profile values, spelled out because
    /// `mneme_datalog::Limits` is defined outside this crate.
    pub(crate) fn limits(&self) -> mneme_datalog::Limits {
        mneme_datalog::Limits {
            max_work: self.max_work.unwrap_or(100_000),
            max_time_ms: self.max_time_ms.unwrap_or(2_000),
            max_result_rows: self.max_result_rows.unwrap_or(1_000),
            max_supports_per_fact: self.max_supports_per_fact.unwrap_or(8),
            max_recursion_depth: self.max_recursion_depth.unwrap_or(32),
        }
    }
}

/// What one consolidation job asks of the workspace.
#[derive(clap::Args)]
pub(crate) struct JobOptions {
    #[arg(long)]
    pub(crate) scope: String,
    /// Job identity, also used as the idempotency key.
    #[arg(long)]
    pub(crate) job_key: String,
    /// Recall query that selects the reviewed extent.
    #[arg(long, default_value = "")]
    pub(crate) query: String,
    /// Principal recorded as the committer.
    #[arg(long, default_value = "local-operator")]
    pub(crate) actor: String,
    /// Operator-owned bounded extractor profile; deterministic generation is the default.
    #[arg(long, requires = "model_progress")]
    pub(crate) model_config: Option<std::path::PathBuf>,
    /// Durable content-free attempt ledger; reuse for an interrupted job.
    #[arg(long, requires = "model_config")]
    pub(crate) model_progress: Option<std::path::PathBuf>,
}

/// Evaluation bounds for one consolidation job.
#[derive(clap::Args)]
pub(crate) struct ConsolidationLimits {
    #[arg(long)]
    max_inputs: Option<usize>,
    #[arg(long)]
    max_proposals: Option<usize>,
    #[arg(long)]
    max_time_ms: Option<u64>,
    #[arg(long)]
    max_model_calls: Option<u32>,
}

impl ConsolidationLimits {
    /// The bounds this job uses, defaulting to the conservative job profile.
    pub(crate) fn limits(&self) -> mneme_consolidation::JobLimits {
        mneme_consolidation::JobLimits {
            max_inputs: self.max_inputs.unwrap_or(8),
            max_proposals: self.max_proposals.unwrap_or(8),
            max_time_ms: self.max_time_ms.unwrap_or(1_000),
            max_model_calls: self.max_model_calls.unwrap_or(0),
        }
    }
}

/// Evaluation bounds for one Prolog request.
#[derive(clap::Args)]
pub(crate) struct ProveLimits {
    #[arg(long)]
    max_time_ms: Option<u64>,
    #[arg(long)]
    max_solutions: Option<usize>,
    #[arg(long)]
    max_output_bytes: Option<usize>,
}

impl ProveLimits {
    /// The bounds this request uses, defaulting to a conservative query.
    pub(crate) fn limits(&self) -> mneme_prolog::RequestLimits {
        mneme_prolog::RequestLimits {
            max_time_ms: self.max_time_ms.unwrap_or(1_000),
            max_solutions: self.max_solutions.unwrap_or(8),
            max_output_bytes: self.max_output_bytes.unwrap_or(8_192),
        }
    }
}

#[derive(Subcommand)]
// Every parsed workspace subcommand requires its own handler.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum WorkspaceCmd {
    /// Create a fresh workspace with a genesis revision.
    Init { root: std::path::PathBuf },
    /// Print current revision, sequence, generation, and counts.
    Status { root: std::path::PathBuf },
    /// Print the current committed records.
    Snapshot { root: std::path::PathBuf },
    /// Commit a versioned workspace command document.
    Commit {
        root: std::path::PathBuf,
        /// Workspace command JSON document.
        command: String,
        /// Permit committing records under a second scope class for an existing local scope name.
        #[arg(long)]
        allow_mixed_scope_class: bool,
    },
    /// Run startup recovery and report its observations.
    Recover { root: std::path::PathBuf },
    /// Publish pending working-file intents.
    Publish { root: std::path::PathBuf },
    /// Advance the eligibility/erasure generation.
    Barrier { root: std::path::PathBuf },
    /// Export the retention suppression ledger for a restore.
    ExportLedger {
        root: std::path::PathBuf,
        /// Destination file for the canonical Preserves ledger bytes.
        #[arg(long)]
        out: std::path::PathBuf,
    },
    /// Apply a retention suppression ledger to a restored workspace copy.
    Restore {
        root: std::path::PathBuf,
        /// Ledger file produced by `workspace export-ledger`.
        #[arg(long)]
        ledger: std::path::PathBuf,
    },
    /// Export a complete portable backup of one vault scope.
    Backup {
        root: std::path::PathBuf,
        /// New archive file; an existing file is refused.
        #[arg(long)]
        out: std::path::PathBuf,
        /// Scope to export, as class:local.
        #[arg(long)]
        scope: String,
    },
    /// Restore a portable backup into a new workspace directory.
    RestoreBackup {
        /// New destination directory; it must not exist.
        root: std::path::PathBuf,
        /// Archive file produced by `workspace backup`.
        #[arg(long)]
        archive: std::path::PathBuf,
    },
    /// Audit the physical integrity of a workspace (blobs, `bao-tree` outboards, and manifest chain).
    Verify {
        root: std::path::PathBuf,
        /// Check blob and `bao-tree` `.obao4` sidecar existence and byte lengths only, skipping full BLAKE3, `bao-tree`, and legacy SHA-256 re-hashing.
        #[arg(long)]
        quick: bool,
    },
    /// Run a full physical integrity scrub and deterministically repair derived SQLite metadata projections and source facts when no payload damage is present.
    Scrub { root: std::path::PathBuf },
    /// Print the current committed tagged-JSON envelope for one workspace record ID.
    Record {
        /// Workspace root directory.
        root: std::path::PathBuf,
        /// Canonical 32-hex record identity.
        record_id: String,
    },
}

#[derive(Subcommand)]
enum TransportCommand {
    /// Decode a tagged JSON document and print canonical binary hex.
    Encode {
        /// Tagged JSON document file; `-` or omitted reads stdin.
        input: Option<String>,
    },
    /// Decode canonical binary hex and print its tagged JSON document.
    Decode {
        /// Hexadecimal canonical bytes.
        #[arg(long)]
        hex: Option<String>,
        /// File containing hexadecimal canonical bytes.
        input: Option<String>,
    },
    /// Check that a tagged JSON document's canonical encoding roundtrips.
    Check { input: Option<String> },
}

#[derive(Subcommand)]
// Every parsed record subcommand requires its own handler.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum RecordCommand {
    /// Validate a tagged document containing a sequence of record envelopes.
    Validate {
        /// One or more tagged documents; `-` reads stdin.
        #[arg(required = true)]
        files: Vec<String>,
    },
    /// Print identity and content digests for records in a tagged document.
    Digest {
        /// Tagged document containing one envelope or a sequence of envelopes.
        file: String,
    },
    /// Show validated record metadata from a tagged document (`mneme record show <FILE>`).
    ///
    /// Compatibility: passing `<ROOT> <RECORD_ID>` also looks up a workspace record (prefer `mneme workspace record <ROOT> <RECORD_ID>`).
    Show {
        /// Tagged document path (or `-` for stdin); compatibility: workspace root when `<RECORD_ID>` is also provided.
        target: String,
        /// Deprecated compatibility argument: record ID hex when reading from a workspace root (prefer `mneme workspace record <ROOT> <RECORD_ID>`).
        record_id: Option<String>,
    },
}

#[derive(Subcommand)]
// The evaluation subcommand set is closed; a new subcommand must update this dispatch.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum EvalCommand {
    /// Frozen speech/page/ink quality and production capture lifecycle evaluation.
    Capture {
        #[command(subcommand)]
        command: capturecmd::Command,
    },
    /// Measure Noble's I64 interaction net against its packed evaluator and
    /// direct Rust on identical synthetic rows (opt-in; issue #5).
    Inet(inetcmd::InetArgs),
    /// Run matched model-reader arms; report status, not exit zero, determines availability.
    Reader(readercmd::ReaderArgs),
    /// Validate a pinned Qwen profile and retain its explicitly blocked live arm without model execution.
    QualifyQwenCandidate(readercmd::QualificationArgs),
    /// Evaluate source-only model extraction against hidden labels after invocation.
    Extractor(readercmd::ExtractorArgs),
    /// Compare raw, deterministic and model-consolidated memory with one frozen reader.
    ConsolidationExperiment(readercmd::ConsolidationArgs),
    /// Run every configured suite and write a report.
    Run {
        /// Fixture root containing manifest.json.
        #[arg(long, default_value = "fixtures/evaluation")]
        fixtures: std::path::PathBuf,
        /// Required-capability manifest.
        #[arg(long, default_value = "acceptance/required-capabilities.json")]
        required: std::path::PathBuf,
        /// Destination for the machine-readable report.
        #[arg(long, default_value = "target/acceptance/report.json")]
        report: std::path::PathBuf,
        /// Report gaps but exit successfully (development runs only).
        #[arg(long)]
        allow_incomplete: bool,
        /// Pin the report timestamp (for reproducible fixtures).
        #[arg(long)]
        generated_at: Option<String>,
    },
    /// List registered evaluation suites.
    List,
    /// Execute isolated branching memory, coding and draft-custody scenarios.
    Branching {
        #[arg(long, default_value = "fixtures/evaluation")]
        fixtures: std::path::PathBuf,
        #[arg(long, default_value = "fixtures/evaluation/evaluation/branching.json")]
        fixture: std::path::PathBuf,
        #[arg(long)]
        report: std::path::PathBuf,
    },
    /// Score recall on a public retrieval benchmark read from a local copy.
    Benchmark {
        #[command(subcommand)]
        command: BenchmarkCmd,
    },
    /// Summarize content-free fleet MCP operation traces and generate a #17 sustained-workload profile.
    FleetTrace {
        /// Path to a `mneme.mcp-trace.v1` JSONL trace file.
        trace: std::path::PathBuf,
        /// Optional path to write the full `mneme.fleet-trace-report.v1` JSON report.
        #[arg(long)]
        report: Option<std::path::PathBuf>,
        /// Optional path to write a `#17` `sustained.rs` Parameters JSON file derived from the trace.
        #[arg(long)]
        sustained_config: Option<std::path::PathBuf>,
        /// Storage medium label recorded in the generated `#17` sustained-workload profile.
        #[arg(long, default_value = mneme_eval::fleettrace::DEFAULT_STORAGE_MEDIUM)]
        storage_medium: String,
        /// Emit the full JSON report to stdout instead of the human summary.
        #[arg(long)]
        json: bool,
        /// Exit non-zero if any operation exceeds its stated p95/p99 latency bound.
        #[arg(long)]
        fail_on_bounds: bool,
    },
    /// A whisper.cpp tool's deterministic stand-in for the voice notes suite.
    #[command(hide = true)]
    StandIn {
        #[command(subcommand)]
        tool: StandInTool,
    },
}

/// The whisper.cpp tools the voice notes suite stands in for.
#[derive(Subcommand)]
// The stand-in tool set is closed; a new tool must update this dispatch.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum StandInTool {
    /// `whisper-cli`: write the words of each `--file` beside it.
    Recognize {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        arguments: Vec<String>,
    },
    /// `whisper-vad-speech-segments`: print the speech segments of `--file`.
    SpeechSegments {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        arguments: Vec<String>,
    },
}

#[derive(Subcommand)]
pub(crate) enum BenchmarkCmd {
    /// LongMemEval: rank every question's haystack and score the evidence.
    Longmemeval {
        /// LongMemEval JSON file (for example longmemeval_s_cleaned.json).
        #[arg(long)]
        data: std::path::PathBuf,
        /// `session` or `turn`.
        #[arg(long)]
        granularity: String,
        #[command(flatten)]
        common: BenchmarkArgs,
    },
    /// LMEB: rank every query over its scene's candidates and score the labels.
    Lmeb {
        /// One task directory, for example Dialogue/LoCoMo.
        #[arg(long)]
        task_dir: std::path::PathBuf,
        #[command(flatten)]
        common: BenchmarkArgs,
    },
    /// BEIR: rank every query over the shared corpus and score its qrels.
    Beir {
        /// Dataset directory containing corpus.jsonl, queries.jsonl and qrels/.
        #[arg(long)]
        data_dir: std::path::PathBuf,
        /// Qrels split file to load.
        #[arg(long, default_value = "test")]
        split: String,
        #[command(flatten)]
        common: BenchmarkArgs,
    },
    /// OBLIQ-Bench: rank one named task against gold or pooled judgments.
    Obliq {
        /// Local root of the OBLIQ-Bench dataset repository.
        #[arg(long)]
        data_dir: std::path::PathBuf,
        /// One task: math, writing, twitter, wildchat or congress.
        #[arg(long)]
        task: String,
        /// One scoring condition: gold or pooled (not combined).
        #[arg(long, default_value = "gold")]
        judgements: String,
        /// Declared corpus scope; use reduced only for an intentional subset.
        #[arg(long, default_value = "full")]
        corpus_scope: String,
        #[command(flatten)]
        common: BenchmarkArgs,
    },
}

#[derive(clap::Args)]
pub(crate) struct BenchmarkArgs {
    /// The dataset revision the local copy was taken from.
    #[arg(long)]
    pub(crate) dataset_revision: String,
    /// Comma-separated retriever identifiers; all of them by default.
    #[arg(long)]
    pub(crate) retrievers: Option<String>,
    /// Rank only the first this-many queries (the run is then incomplete).
    #[arg(long)]
    pub(crate) limit: Option<usize>,
    /// Ranked identifiers kept per result; 0 keeps the whole ranking.
    #[arg(long, default_value_t = 50)]
    pub(crate) ranked_depth: usize,
    /// Destination for the machine-readable report.
    #[arg(long)]
    pub(crate) report: std::path::PathBuf,
    /// Report gaps but exit successfully.
    #[arg(long)]
    pub(crate) allow_incomplete: bool,
}

#[derive(Subcommand)]
// Every parsed document subcommand requires its own handler.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum DocumentCmd {
    /// Validate or import a working file (optionally staging from `--from-file`).
    Import(documentcmd::ImportArgs),
    /// Import many working files as one atomic workspace revision.
    ///
    /// Each argument is a path relative to `<ROOT>/working/` or a glob with
    /// `*`, `?` and `**`. Every member is validated; one invalid member refuses
    /// the whole batch. A repeated idempotency key replays the committed result.
    ImportBatch {
        root: std::path::PathBuf,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        actor: String,
        #[arg(long)]
        idempotency_key: String,
        /// Permit importing documents under a second scope class for an existing local scope name.
        #[arg(long)]
        allow_mixed_scope_class: bool,
        #[arg(required = true, num_args = 1..)]
        paths: Vec<String>,
    },
    /// Move a document to another logical path.
    Move {
        root: std::path::PathBuf,
        document: String,
        path: String,
        /// Optional new title committed with the move.
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        actor: String,
        #[arg(long)]
        idempotency_key: String,
    },
    /// Patch the literal entity-id header and import the result.
    Bind {
        root: std::path::PathBuf,
        document: String,
        #[arg(long)]
        entity: Option<String>,
        #[arg(long)]
        clear: bool,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        actor: String,
        #[arg(long)]
        idempotency_key: String,
        #[arg(long)]
        publish: bool,
    },
    /// Change one structured entity property.
    Property {
        root: std::path::PathBuf,
        entity: String,
        property: String,
        value: String,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        actor: String,
        #[arg(long)]
        idempotency_key: String,
    },
    /// Render a current or historical document preview.
    Preview {
        root: std::path::PathBuf,
        document: String,
        #[arg(long)]
        revision: Option<String>,
        #[arg(long)]
        config: Option<String>,
    },
    /// List explicit document anchors.
    Anchors {
        root: std::path::PathBuf,
        document: String,
    },
    /// List revision-bound extraction candidates.
    Extract {
        root: std::path::PathBuf,
        document: String,
    },
    /// List indexed documents in a workspace.
    List {
        root: std::path::PathBuf,
        /// Filter documents by scope (`class:local`).
        #[arg(long)]
        scope: Option<String>,
        /// Keyset cursor (`recordId` hex) to resume after.
        #[arg(long)]
        after: Option<String>,
        /// Maximum number of documents to return (1..=1000).
        #[arg(long)]
        limit: Option<u32>,
    },
}

fn main() -> std::process::ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        // A reader that closed the pipe is not an error worth a message, but it
        // is still not a successful run.
        Err(CliError::ClosedPipe) => std::process::ExitCode::from(1),
        Err(error) => {
            report_error(&error);
            std::process::ExitCode::from(2)
        }
    }
}

/// Report a failure on stderr without turning a closed stderr into a panic.
#[allow(unknown_lints, ignored_result)] // the exit status is already decided; a closed stderr must not change it
fn report_error(error: &CliError) {
    let _ = write_stderr(&format!("error: {error}\n"));
}

/// Write text to stderr.
pub(crate) fn write_stderr(text: &str) -> std::io::Result<()> {
    let stderr = std::io::stderr();
    let mut locked = stderr.lock();
    locked.write_all(text.as_bytes())
}

/// Write text to stdout, treating a closed pipe as a quiet failure.
pub(crate) fn write_stdout(text: &str) -> Result<(), CliError> {
    let stdout = std::io::stdout();
    let mut locked = stdout.lock();
    match locked
        .write_all(text.as_bytes())
        .and_then(|()| locked.flush())
    {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => Err(CliError::ClosedPipe),
        Err(error) => Err(CliError::Message(format!("stdout: {error}"))),
    }
}

/// Print one JSON value on stdout.
pub(crate) fn print_json(value: &serde_json::Value) -> Result<(), CliError> {
    let rendered = serde_json::to_string_pretty(value)
        .map_err(|error| CliError::Message(error.to_string()))?;
    write_stdout(&format!("{rendered}\n"))
}

/// Keep the primary failure and report any failure to terminate or reap its child.
fn child_cleanup_message(child: &mut std::process::Child, message: String) -> String {
    // Do not block in wait when the termination signal could not be delivered.
    match child.kill().and_then(|()| child.wait()) {
        Ok(_status) => message,
        Err(error) => format!("{message} (cleanup failed: {error})"),
    }
}

/// Open one workspace through the store's recovery-eligible entry point.
pub(crate) fn open_workspace(root: &std::path::Path) -> Result<mneme_store::Workspace, CliError> {
    mneme_store::Workspace::open(root, workspace_config()).map_err(|error| match error {
        mneme_store::Failure::Validation(diagnostics) => CliError::Diagnostics(diagnostics),
        other => CliError::Message(other.to_string()),
    })
}

/// The store configuration every CLI workspace handle uses.
pub(crate) fn workspace_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    )
}

/// Parse one `class:local` scope label.
pub(crate) fn parse_scope_id(text: &str) -> Result<mneme_core::ScopeId, CliError> {
    let (class, local) = text
        .split_once(':')
        .ok_or_else(|| CliError::Message("scope must be class:local".to_owned()))?;
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| CliError::Message(format!("unknown scope class {class}")))?;
    mneme_core::ScopeId::new(class, local).map_err(|message| CliError::Message(message.to_owned()))
}

/// Parse one 32-hex-digit record identifier.
pub(crate) fn parse_record_id(text: &str) -> Result<mneme_core::RecordId, CliError> {
    mneme_core::RecordId::from_hex(text).map_err(|message| CliError::Message(message.to_owned()))
}

/// The current wall-clock instant, recorded through the one ambient-clock
/// boundary the CLI owns.
pub(crate) fn now_timestamp() -> Result<mneme_core::Timestamp, CliError> {
    let text = now_rfc3339()
        .ok_or_else(|| CliError::Message("system clock is before the Unix epoch".to_owned()))?;
    mneme_core::Timestamp::parse(&text).map_err(|message| CliError::Message(message.to_owned()))
}

fn run(cli: Cli) -> Result<std::process::ExitCode, CliError> {
    match cli.command {
        Command::Research { command } => researchcmd::run(command),
        Command::Direction { command } => directioncmd::run(command),
        Command::Memory { command } => memorycmd::run(command),
        Command::Branch { command } => branchcmd::run(command),
        Command::Playbook { command } => playbookcmd::run(command),
        Command::Watch { command } => watchcmd::run(command),
        Command::ScopePolicy { command } => scopepolicycmd::run(command),
        Command::Workspace { command } => workspacecmd::run(command),
        Command::Transport { command } => transport(command),
        Command::Record { command } => record(command),
        Command::Eval { command } => eval(command),
        Command::Document { command } => documentcmd::run(command),
        Command::Entity { command } => entitycmd::run(command),
        Command::Ingest(args) => ingestcmd::run(args),
        Command::Audio { command } => audiocmd::run(command),
        Command::Pages { command } => pagescmd::run(command),
        Command::Ink { command } => inkcmd::run(command),
        Command::Dictation { command } => dictationcmd::run(command),
        Command::Image { command } => imagecmd::run(command),
        Command::Exchange { command } => exchangecmd::run(command),
        Command::Sync { command } => synccmd::run(command),
        Command::Agent { command } => agentcmd::run(command),
        Command::Daemon { command } => {
            daemoncmd::run(command).map_err(|error| CliError::Message(error.to_string()))
        }
        Command::Miner { command } => minercmd::run(command, std::env::var_os),
        Command::Datalog { command } => datalogcmd::run_command(command),
        Command::Implementation { command } => implementationcmd::run(command),
        Command::Code { command } => codecmd::run(command),
        Command::Lab { command } => labcmd::run(command),
        Command::Check(args) => checkcmd::run(args),
        Command::Explain(args) => memorycmd::run_explain(args),
        Command::Explore { command } => {
            let value = mneme_cli::explorecmd::run(command).map_err(|error| match error {
                mneme_cli::explorecmd::ExploreError::Diagnostics(diagnostics) => {
                    CliError::Diagnostics(diagnostics)
                }
                mneme_cli::explorecmd::ExploreError::Message(message) => CliError::Message(message),
            })?;
            print_json(&value)?;
            Ok(std::process::ExitCode::SUCCESS)
        }
    }
}

fn transport(command: TransportCommand) -> Result<std::process::ExitCode, CliError> {
    match command {
        TransportCommand::Encode { input } => {
            let text = read_input(input.as_deref())?;
            let value = mneme_core::decode_document(&text).map_err(diagnostic_error)?;
            let bytes = mneme_core::encode(&value);
            write_stdout(&format!("{}\n", hex_encode(&bytes)))?;
            Ok(std::process::ExitCode::SUCCESS)
        }
        TransportCommand::Decode { hex, input } => {
            let encoded = match (hex, input) {
                (Some(hex), _) => hex,
                (None, Some(path)) => read_input(Some(&path))?,
                (None, None) => read_input(None)?,
            };
            let bytes = hex_decode(encoded.trim())?;
            let value = mneme_core::decode_canonical(&bytes)
                .map_err(|diagnostic| CliError::Diagnostics(vec![diagnostic]))?;
            let document = mneme_core::encode_document(&value);
            print_json(&document)?;
            Ok(std::process::ExitCode::SUCCESS)
        }
        TransportCommand::Check { input } => {
            let text = read_input(input.as_deref())?;
            let value = mneme_core::decode_document(&text).map_err(diagnostic_error)?;
            let bytes = mneme_core::encode(&value);
            let decoded = mneme_core::decode_canonical(&bytes)
                .map_err(|diagnostic| CliError::Diagnostics(vec![diagnostic]))?;
            if decoded != value {
                return Err(CliError::Message(
                    "canonical encoding is not value-preserving".to_owned(),
                ));
            }
            write_stdout(&format!("canonical ({} bytes) ok\n", bytes.len()))?;
            Ok(std::process::ExitCode::SUCCESS)
        }
    }
}

fn record(command: RecordCommand) -> Result<std::process::ExitCode, CliError> {
    match command {
        RecordCommand::Validate { files } => {
            if validate_files(&files)? {
                Ok(std::process::ExitCode::from(2))
            } else {
                Ok(std::process::ExitCode::SUCCESS)
            }
        }
        RecordCommand::Digest { file } => {
            let text = read_input(Some(&file))?;
            let document = mneme_core::decode_document(&text).map_err(diagnostic_error)?;
            let values = match singles_or_batch(document).map_err(CliError::Message)? {
                Batch::Single(single) => vec![single],
                Batch::Many(many) => many,
            };
            let mut records = Vec::with_capacity(values.len());
            for value in values {
                let envelope = mneme_core::validate_record_value(
                    &value,
                    &mneme_core::SchemaRegistry::production(),
                    None,
                )
                .map_err(CliError::Diagnostics)?;
                records.push(digest_json(&envelope));
            }
            let document = serde_json::json!({ "records": records });
            print_json(&document)?;
            Ok(std::process::ExitCode::SUCCESS)
        }
        RecordCommand::Show { target, record_id } => {
            let document = match record_id {
                Some(record_id) => {
                    workspace_record_document(std::path::Path::new(&target), &record_id)?
                }
                None => {
                    let text = read_input(Some(&target))?;
                    let document = mneme_core::decode_document(&text).map_err(diagnostic_error)?;
                    let values = match singles_or_batch(document).map_err(CliError::Message)? {
                        Batch::Single(single) => vec![single],
                        Batch::Many(many) => many,
                    };
                    let mut records = Vec::with_capacity(values.len());
                    for value in values {
                        let envelope = mneme_core::validate_record_value(
                            &value,
                            &mneme_core::SchemaRegistry::production(),
                            None,
                        )
                        .map_err(CliError::Diagnostics)?;
                        records.push(show_json(&envelope)?);
                    }
                    serde_json::json!({ "records": records })
                }
            };
            print_json(&document)?;
            Ok(std::process::ExitCode::SUCCESS)
        }
    }
}

/// Load one workspace record's current committed revision as a tagged JSON document.
pub(crate) fn workspace_record_document(
    root: &std::path::Path,
    record_id: &str,
) -> Result<serde_json::Value, CliError> {
    let record_id = parse_record_id(record_id)?;
    let workspace = open_workspace(root)?;
    let envelope = workspace
        .current_record(record_id)
        .map_err(|error| CliError::Message(error.to_string()))?
        .ok_or_else(|| CliError::Message(format!("record {} was not found", record_id.to_hex())))?;
    Ok(mneme_core::encode_document(&envelope.to_value()))
}

/// Validate every named file in turn, reporting each failure, and say whether
/// any of them failed.
#[allow(unknown_lints, ignored_result)] // the verdict is already decided; a closed stderr must not hide it
fn validate_files(files: &[String]) -> Result<bool, CliError> {
    let mut is_failed = false;
    for file in files {
        let text = read_input(Some(file))?;
        let document = mneme_core::decode_document(&text).map_err(diagnostic_error)?;
        let value = singles_or_batch(document)
            .map_err(|message| CliError::Message(format!("{file}: {message}")))?;
        let values = match value {
            Batch::Single(single) => vec![single],
            Batch::Many(many) => many,
        };
        match mneme_core::validate_batch(&values, &mneme_core::SchemaRegistry::production(), None) {
            Ok(validated) => {
                for envelope in &validated.records {
                    write_stdout(&format!("{}\n", describe(envelope)))?;
                }
            }
            Err(diagnostics) => {
                is_failed = true;
                let rendered = format!(
                    "{file}: validation failed\n{}\n",
                    mneme_core::render_diagnostics(&diagnostics)
                );
                // A closed stderr must not hide the exit status.
                let _ = write_stderr(&rendered);
            }
        }
    }
    Ok(is_failed)
}

/// Run a whisper.cpp tool's stand-in for the voice notes suite.
fn stand_in(tool: StandInTool) -> Result<std::process::ExitCode, CliError> {
    match tool {
        StandInTool::Recognize { arguments } => {
            mneme_eval::suites::recognize(&arguments).map_err(CliError::Message)?;
        }
        StandInTool::SpeechSegments { arguments } => {
            let report =
                mneme_eval::suites::speech_segments(&arguments).map_err(CliError::Message)?;
            write_stdout(&report)?;
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn eval(command: EvalCommand) -> Result<std::process::ExitCode, CliError> {
    match command {
        EvalCommand::Capture { command } => capturecmd::run(command),
        EvalCommand::Inet(args) => inetcmd::run(args),
        EvalCommand::Reader(args) => readercmd::reader(args),
        EvalCommand::QualifyQwenCandidate(args) => readercmd::qualify_qwen(args),
        EvalCommand::Extractor(args) => readercmd::extractor(args),
        EvalCommand::ConsolidationExperiment(args) => readercmd::consolidation(args),
        EvalCommand::StandIn { tool } => stand_in(tool),
        EvalCommand::List => {
            for (suite, _) in mneme_eval::suites::REGISTERED {
                write_stdout(&format!("{suite}\n"))?;
            }
            Ok(std::process::ExitCode::SUCCESS)
        }
        EvalCommand::Run {
            fixtures,
            required,
            report,
            allow_incomplete,
            generated_at,
        } => {
            let required: mneme_eval::cases::RequiredCapabilities =
                mneme_eval::entry::load_required(&required)
                    .map_err(|error| CliError::Message(error.to_string()))?;
            let generated_at = match generated_at {
                Some(value) if mneme_eval::summary::is_rfc3339(&value) => Some(value),
                Some(value) => {
                    return Err(CliError::Message(format!(
                        "--generated-at {value:?} is not an RFC 3339 timestamp"
                    )));
                }
                None => now_rfc3339(),
            };
            // A run that aborts must never leave the previous satisfying report
            // in place, so the destination is removed before the harness runs.
            mneme_eval::summary::invalidate_report(&report).map_err(|error| {
                CliError::Message(format!("cannot remove {}: {error}", report.display()))
            })?;
            let outcome = mneme_eval::entry::run(&fixtures, &required, generated_at)
                .map_err(|error| CliError::Message(error.to_string()))?;
            outcome.write_atomic(&report).map_err(|error| {
                CliError::Message(format!("cannot write {}: {error}", report.display()))
            })?;
            write_stdout(&outcome.render_human())?;
            write_stdout(&format!("report: {}\n", report.display()))?;
            eval_exit(&outcome, allow_incomplete)
        }
        EvalCommand::Benchmark { command } => benchmarkcmd::run(command),
        EvalCommand::FleetTrace {
            trace,
            report,
            sustained_config,
            storage_medium,
            json,
            fail_on_bounds,
        } => fleet_trace(
            &trace,
            report.as_deref(),
            sustained_config.as_deref(),
            &storage_medium,
            if json {
                FleetTraceOutput::Json
            } else {
                FleetTraceOutput::Human
            },
            if fail_on_bounds {
                BoundsGate::FailOnViolation
            } else {
                BoundsGate::ReportOnly
            },
        ),
        EvalCommand::Branching {
            fixtures,
            fixture,
            report,
        } => branching(&fixtures, &fixture, &report),
    }
}

#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum FleetTraceOutput {
    Human,
    Json,
}

#[derive(PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum BoundsGate {
    ReportOnly,
    FailOnViolation,
}

/// Analyze a content-free fleet MCP JSONL trace and optionally emit a `#17` workload profile.
fn fleet_trace(
    trace_path: &std::path::Path,
    report_path: Option<&std::path::Path>,
    sustained_config_path: Option<&std::path::Path>,
    storage_medium: &str,
    output: FleetTraceOutput,
    gate: BoundsGate,
) -> Result<std::process::ExitCode, CliError> {
    let records = mneme_eval::fleettrace::read_jsonl_file(trace_path).map_err(CliError::Message)?;
    let policy = mneme_eval::fleettrace::LatencyPolicy::default_fleet();
    let analyzed = mneme_eval::fleettrace::analyze(&records, &policy, storage_medium)
        .map_err(CliError::Message)?;

    if let Some(path) = report_path {
        let bytes = serde_json::to_vec_pretty(&analyzed)
            .map_err(|error| CliError::Message(error.to_string()))?;
        std::fs::write(path, bytes).map_err(|error| {
            CliError::Message(format!("cannot write {}: {error}", path.display()))
        })?;
    }
    if let Some(path) = sustained_config_path {
        let bytes = serde_json::to_vec_pretty(&analyzed.workload_profile.sustained_parameters)
            .map_err(|error| CliError::Message(error.to_string()))?;
        std::fs::write(path, bytes).map_err(|error| {
            CliError::Message(format!("cannot write {}: {error}", path.display()))
        })?;
    }

    match output {
        FleetTraceOutput::Json => {
            let value = serde_json::to_value(&analyzed)
                .map_err(|error| CliError::Message(error.to_string()))?;
            print_json(&value)?;
        }
        FleetTraceOutput::Human => {
            write_stdout(&analyzed.render_human())?;
        }
    }

    if gate == BoundsGate::FailOnViolation && !analyzed.all_bounds_satisfied {
        Ok(std::process::ExitCode::FAILURE)
    } else {
        Ok(std::process::ExitCode::SUCCESS)
    }
}

/// Run the branching scenarios and write their report.
fn branching(
    fixtures: &std::path::Path,
    fixture: &std::path::Path,
    report: &std::path::Path,
) -> Result<std::process::ExitCode, CliError> {
    let observed = mneme_eval::suites::run_file(fixtures, fixture).map_err(CliError::Message)?;
    let value =
        serde_json::to_value(&observed).map_err(|error| CliError::Message(error.to_string()))?;
    let bytes =
        serde_json::to_vec_pretty(&value).map_err(|error| CliError::Message(error.to_string()))?;
    std::fs::write(report, bytes).map_err(|error| {
        CliError::Message(format!("cannot write {}: {error}", report.display()))
    })?;
    print_json(&value)?;
    Ok(
        if !observed.cases.is_empty() && observed.cases.iter().all(|case| case.status == "passed") {
            std::process::ExitCode::SUCCESS
        } else {
            std::process::ExitCode::FAILURE
        },
    )
}

/// The exit status of one run.
///
/// `--allow-incomplete` tolerates work that is unimplemented or skipped; it
/// never tolerates a failed case, because that is a regression rather than a
/// gap, and a report that says otherwise would be untruthful.
fn eval_exit(
    outcome: &mneme_eval::summary::Report,
    allow_incomplete: bool,
) -> Result<std::process::ExitCode, CliError> {
    if outcome.totals.failed > 0 {
        write_stdout(&format!(
            "result: failed — {} case(s) failed; --allow-incomplete tolerates only unimplemented or skipped work\n",
            outcome.totals.failed
        ))?;
        return Ok(std::process::ExitCode::FAILURE);
    }
    if outcome.is_satisfied() {
        return Ok(std::process::ExitCode::SUCCESS);
    }
    if allow_incomplete {
        write_stdout(
            "result: incomplete (allowed by --allow-incomplete: unimplemented or skipped work remains)\n",
        )?;
        return Ok(std::process::ExitCode::SUCCESS);
    }
    Ok(std::process::ExitCode::FAILURE)
}

/// A decoded record document is either one envelope or a sequence of them.
enum Batch {
    Single(mneme_core::Value),
    Many(Vec<mneme_core::Value>),
}

fn singles_or_batch(value: mneme_core::Value) -> Result<Batch, String> {
    match value {
        mneme_core::Value::Sequence(items) => {
            if items.is_empty() {
                return Err("record document contains an empty sequence".to_owned());
            }
            Ok(Batch::Many(items))
        }
        other if other.as_record().is_some() => Ok(Batch::Single(other)),
        other => Err(format!(
            "record document must contain an envelope or a sequence of envelopes, found {}",
            other.kind_name()
        )),
    }
}

fn describe(envelope: &mneme_core::RecordEnvelope) -> String {
    let lifecycle = envelope
        .assertion_lifecycle()
        .map(|lifecycle| format!(" lifecycle={}", lifecycle.symbol()))
        .unwrap_or_default();
    let acquisition = describe_acquisition(envelope).unwrap_or_default();
    format!(
        "valid {} {}@{} schema={} scope={}{}{}",
        envelope.kind.symbol(),
        envelope.record_id,
        envelope.revision_id,
        envelope.schema_version,
        envelope.scope,
        lifecycle,
        acquisition
    )
}

fn describe_acquisition(envelope: &mneme_core::RecordEnvelope) -> Option<String> {
    if envelope.kind != mneme_core::RecordKind::SourceRevision {
        return None;
    }
    let source = mneme_memory::SourceView::parse(envelope.clone()).ok()?;
    Some(match source.derivation {
        Some(derivation) => format!(
            " acquisition=derived(source={}@{}, backend={}, backend-version={})",
            derivation.source().source(),
            derivation.source().revision(),
            derivation.backend().as_str(),
            derivation.backend_version()
        ),
        None => format!(" acquisition={}", source.acquisition.symbol()),
    })
}

fn show_json(envelope: &mneme_core::RecordEnvelope) -> Result<serde_json::Value, CliError> {
    let mut entry = serde_json::json!({
        "recordId": envelope.record_id.to_hex(),
        "revisionId": envelope.revision_id.to_hex(),
        "kind": envelope.kind.symbol(),
        "schemaVersion": envelope.schema_version,
        "scope": envelope.scope.to_string(),
        "lifecycle": envelope.assertion_lifecycle().map(|lifecycle| lifecycle.symbol()),
    });
    if envelope.kind == mneme_core::RecordKind::SourceRevision {
        extend_source_summary(envelope, &mut entry)?;
    }
    Ok(entry)
}

fn extend_source_summary(
    envelope: &mneme_core::RecordEnvelope,
    entry: &mut serde_json::Value,
) -> Result<(), CliError> {
    let source = mneme_memory::SourceView::parse(envelope.clone())
        .map_err(|error| CliError::Message(error.to_string()))?;
    let derivation = source.derivation.as_ref().map(|d| {
        serde_json::json!({
            "source": format!("{}@{}", d.source().source(), d.source().revision()),
            "backend": d.backend().as_str(),
            "backendVersion": d.backend_version(),
        })
    });
    let obj = entry.as_object_mut().ok_or_else(|| {
        CliError::Message("internal error: record summary is not a JSON object".to_owned())
    })?;
    obj.extend(
        source_summary_fields(&source, derivation).map(|(key, value)| (key.to_owned(), value)),
    );
    Ok(())
}

fn source_summary_fields(
    source: &mneme_memory::SourceView,
    derivation: Option<serde_json::Value>,
) -> [(&'static str, serde_json::Value); 5] {
    let derived_from = source
        .derived_from
        .as_ref()
        .map(|pin| format!("{}@{}", pin.source(), pin.revision()));
    [
        ("acquisition", source.acquisition.symbol().into()),
        ("reproducible", source.acquisition.is_reproducible().into()),
        ("derivation", derivation.unwrap_or(serde_json::Value::Null)),
        (
            "derivedFrom",
            derived_from.map_or(serde_json::Value::Null, serde_json::Value::String),
        ),
        ("availability", source.availability.name().into()),
    ]
}

fn digest_json(envelope: &mneme_core::RecordEnvelope) -> serde_json::Value {
    let full = envelope.full_digest();
    let payload = envelope.payload_digest();
    serde_json::json!({
        "recordId": envelope.record_id.to_hex(),
        "revisionId": envelope.revision_id.to_hex(),
        "kind": envelope.kind.symbol(),
        "schemaVersion": envelope.schema_version,
        "lifecycle": envelope.assertion_lifecycle().map(|lifecycle| lifecycle.symbol()),
        "fullDigest": {
            "algorithm": full.algorithm().symbol(),
            "profile": full.profile().symbol(),
            "boundary": full.boundary().symbol(),
            "hex": full.to_hex(),
        },
        "payloadDigest": {
            "algorithm": payload.algorithm().symbol(),
            "profile": payload.profile().symbol(),
            "boundary": payload.boundary().symbol(),
            "hex": payload.to_hex(),
        },
    })
}

pub(crate) fn read_input(path: Option<&str>) -> Result<String, CliError> {
    match path {
        None | Some("-") => {
            let mut text = String::new();
            std::io::stdin()
                .read_to_string(&mut text)
                .map_err(|error| CliError::Message(format!("cannot read stdin: {error}")))?;
            Ok(text)
        }
        Some(path) => std::fs::read_to_string(path)
            .map_err(|error| CliError::Message(format!("cannot read {path}: {error}"))),
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

fn hex_decode(text: &str) -> Result<Vec<u8>, CliError> {
    if !text.len().is_multiple_of(2) {
        return Err(CliError::Message(
            "hexadecimal input must contain an even number of digits".to_owned(),
        ));
    }
    let mut bytes = Vec::with_capacity(text.len() / 2);
    for chunk in text.as_bytes().as_chunks::<2>().0 {
        let high = hex_nibble(chunk[0])?;
        let low = hex_nibble(chunk[1])?;
        bytes.push((high << 4) | low);
    }
    Ok(bytes)
}

fn hex_nibble(byte: u8) -> Result<u8, CliError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(CliError::Message(
            "hexadecimal input contains a non-hexadecimal character".to_owned(),
        )),
    }
}

fn now_rfc3339() -> Option<String> {
    clock::wall_rfc3339()
}

/// The CLI's shared ambient-clock boundary: report timestamps read the wall
/// clock here, and the relay's frame, connect and child deadlines and the
/// page-conversion tool timeout read the monotonic clock here.
pub(crate) mod clock {
    /// The wall-clock instant as RFC 3339, or `None` before the Unix epoch.
    #[allow(unknown_lints, ambient_clock)] // CLI report timestamp boundary
    pub(crate) fn wall_rfc3339() -> Option<String> {
        let duration = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?;
        let nanos = i64::try_from(duration.as_nanos()).ok()?;
        Some(mneme_core::Timestamp::from_nanos(nanos).to_rfc3339())
    }

    /// The monotonic instant deadlines are measured against: relay frame,
    /// connect and child deadlines, and the page-conversion tool timeout.
    #[allow(unknown_lints, ambient_clock)] // the CLI's one monotonic deadline clock boundary
    pub(crate) fn monotonic_now() -> std::time::Instant {
        std::time::Instant::now()
    }
}

#[derive(Debug)]
pub(crate) enum CliError {
    Message(String),
    Diagnostics(Vec<mneme_core::Diagnostic>),
    /// stdout was closed by the reader; the run ends quietly with a non-zero
    /// status instead of panicking on a failed print.
    ClosedPipe,
}

impl std::fmt::Display for CliError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CliError::Message(message) => formatter.write_str(message),
            CliError::Diagnostics(diagnostics) => {
                formatter.write_str(&mneme_core::render_diagnostics(diagnostics))
            }
            CliError::ClosedPipe => formatter.write_str("stdout was closed"),
        }
    }
}

pub(crate) fn diagnostic_error(diagnostic: mneme_core::Diagnostic) -> CliError {
    CliError::Diagnostics(vec![diagnostic])
}

/// Render one API failure with its field diagnostics.
///
/// The fixed summary alone ("field-addressed validation failed") tells an
/// operator nothing actionable, so the code, path and message of every
/// diagnostic travel with it.
pub(crate) fn api_error_text(error: &mneme_api::ApiError) -> String {
    let mut text = error.to_string();
    for diagnostic in &error.diagnostics {
        text.push_str(&format!("\n  {diagnostic}"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrips() {
        let bytes = [0_u8, 1, 15, 16, 255];
        assert_eq!(hex_decode(&hex_encode(&bytes)).ok(), Some(bytes.to_vec()));
        assert!(hex_decode("abc").is_err());
        assert!(hex_decode("zz").is_err());
    }
}
