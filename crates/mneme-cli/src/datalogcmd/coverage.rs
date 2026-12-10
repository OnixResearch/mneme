//! Standing Dual-Graph coverage queries and deterministic Asset Graph keying
//! (`mneme datalog coverage`, `mneme datalog asset-key`, `OnixResearch/mneme#139`).

use std::fmt::Write as _;

const DUAL_GRAPH_COVERAGE_SCHEMA: &str = "mneme.dual-graph-coverage.v1";
const DUAL_GRAPH_ASSET_KEY_SCHEMA: &str = "mneme.dual-graph-asset-key.v1";

const DEFAULT_COVERAGE_MAX_WORK: u64 = 100_000;
const MIN_COVERAGE_MAX_WORK: u64 = 1;
const MAX_COVERAGE_MAX_WORK: u64 = 10_000_000;

const DEFAULT_COVERAGE_MAX_TIME_MS: u128 = 2_000;
const MIN_COVERAGE_MAX_TIME_MS: u128 = 1;
const MAX_COVERAGE_MAX_TIME_MS: u128 = 600_000;

const DEFAULT_COVERAGE_MAX_ROWS: usize = 1_000;
const MIN_COVERAGE_MAX_ROWS: usize = 1;
const MAX_COVERAGE_MAX_ROWS: usize = 1_000_000;

const DEFAULT_COVERAGE_MAX_SUPPORTS_PER_FACT: usize = 8;
const DEFAULT_COVERAGE_MAX_RECURSION_DEPTH: usize = 32;

/// Subcommands under `mneme datalog`.
#[derive(clap::Subcommand)]
// Each parsed datalog subcommand needs an explicit execution route.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum Command {
    /// Evaluate standing Dual-Graph coverage queries read-only over one workspace scope.
    Coverage(CoverageArgs),
    /// Compute a deterministic, domain-separated BLAKE3 Asset Graph deduplication key.
    AssetKey(AssetKeyArgs),
    /// Compile OWL-EL axioms into `mneme-datalog` SHACL validation shapes (`#79`), optionally checking one vault read-only.
    CompileOntology(CompileOntologyArgs),
}

/// CLI arguments for `mneme datalog coverage`.
#[derive(clap::Args)]
pub(crate) struct CoverageArgs {
    /// Workspace root directory.
    root: std::path::PathBuf,
    /// Target scope (`<class>:<local>`).
    #[arg(long)]
    scope: String,
    /// Optional workspace revision hex to pin; defaults to the current head.
    #[arg(long = "at-revision")]
    at_revision: Option<String>,
    /// Maximum Datalog evaluation work units (`1..=10_000_000`).
    #[arg(long)]
    max_work: Option<u64>,
    /// Maximum Datalog evaluation wall-clock time in milliseconds (`1..=600_000`).
    #[arg(long)]
    max_time_ms: Option<u128>,
    /// Maximum result rows per Datalog relation (`1..=1_000_000`).
    #[arg(long)]
    max_rows: Option<usize>,
    /// Print structured JSON (`mneme.dual-graph-coverage.v1`).
    #[arg(long)]
    json: bool,
}

/// CLI asset entity kind for `mneme datalog asset-key`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
// Every CLI asset kind maps explicitly to one Dual-Graph AssetKind.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum AssetKindArg {
    Repo,
    Module,
    Symbol,
    Paper,
    Document,
    Host,
    Service,
}

impl AssetKindArg {
    const fn to_asset_kind(self) -> mneme_datalog::dualgraph::AssetKind {
        match self {
            AssetKindArg::Repo => mneme_datalog::dualgraph::AssetKind::Repo,
            AssetKindArg::Module => mneme_datalog::dualgraph::AssetKind::Module,
            AssetKindArg::Symbol => mneme_datalog::dualgraph::AssetKind::Symbol,
            AssetKindArg::Paper => mneme_datalog::dualgraph::AssetKind::Paper,
            AssetKindArg::Document => mneme_datalog::dualgraph::AssetKind::Document,
            AssetKindArg::Host => mneme_datalog::dualgraph::AssetKind::Host,
            AssetKindArg::Service => mneme_datalog::dualgraph::AssetKind::Service,
        }
    }
}

/// CLI arguments for `mneme datalog asset-key`.
#[derive(clap::Args)]
pub(crate) struct AssetKeyArgs {
    /// Asset kind in the Dual-Graph Asset plane.
    #[arg(long, value_enum)]
    kind: AssetKindArg,
    /// Canonical asset locator string.
    #[arg(long)]
    locator: String,
    /// Print structured JSON (`mneme.dual-graph-asset-key.v1`).
    #[arg(long)]
    json: bool,
}

/// CLI arguments for `mneme datalog compile-ontology`.
#[derive(clap::Args)]
pub(crate) struct CompileOntologyArgs {
    /// Path to an OWL-EL ontology axiom JSON document (`mneme.owl-el-ontology.v1`).
    input: std::path::PathBuf,
    /// Optional output path for the compiled tagged-JSON `RuleBundle` (omitted prints to stdout).
    #[arg(long)]
    out: Option<std::path::PathBuf>,
    /// Optional workspace root to validate read-only using the compiled shapes.
    #[arg(long, requires = "scope")]
    vault: Option<std::path::PathBuf>,
    /// Target workspace scope (`<class>:<local>`) when `--vault` is supplied.
    #[arg(long, requires = "vault")]
    scope: Option<String>,
    /// Optional pinned workspace revision hex when `--vault` is supplied.
    #[arg(long = "at-revision", requires = "vault")]
    at_revision: Option<String>,
    /// Maximum Datalog evaluation work units when `--vault` is supplied (`1..=10_000_000`).
    #[arg(long, requires = "vault")]
    max_work: Option<u64>,
    /// Maximum Datalog evaluation wall-clock time in milliseconds when `--vault` is supplied (`1..=600_000`).
    #[arg(long, requires = "vault")]
    max_time_ms: Option<u128>,
    /// Maximum result rows per relation when `--vault` is supplied (`1..=1_000_000`).
    #[arg(long, requires = "vault")]
    max_rows: Option<usize>,
    /// Exit non-zero if any ontology shape violation is detected (`--vault` mode).
    #[arg(long, requires = "vault")]
    strict: bool,
}

/// Dispatch `mneme datalog` subcommands.
pub(crate) fn run_command(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Coverage(args) => run_coverage(args),
        Command::AssetKey(args) => run_asset_key(args),
        Command::CompileOntology(args) => run_compile_ontology(args),
    }
}

fn run_coverage(args: CoverageArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let scope = crate::parse_scope_id(&args.scope)?;
    let pinned_revision = super::parse_optional_revision(args.at_revision.as_deref())?;
    let limits = coverage_limits(&args)?;
    let mut workspace = super::open_read_only_workspace(&args.root)?;
    let access = mneme_memory::Access::Operator;
    let report = match pinned_revision {
        Some(revision) => mneme_datalog::dualgraph::evaluate_dual_graph_coverage_at(
            &mut workspace,
            revision,
            &scope,
            &access,
            limits,
        ),
        None => mneme_datalog::dualgraph::evaluate_dual_graph_coverage(
            &mut workspace,
            &scope,
            &access,
            limits,
        ),
    }
    .map_err(super::structured_error)?;

    if args.json {
        crate::print_json(&coverage_report_json(&report))?;
    } else {
        crate::write_stdout(&render_coverage_report_text(&report))?;
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_asset_key(args: AssetKeyArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let kind = args.kind.to_asset_kind();
    let key = mneme_datalog::dualgraph::canonical_asset_key(kind, &args.locator)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    if args.json {
        crate::print_json(&serde_json::json!({
            "schema": DUAL_GRAPH_ASSET_KEY_SCHEMA,
            "kind": kind.as_str(),
            "locator": args.locator,
            "assetKey": key,
        }))?;
    } else {
        crate::write_stdout(&format!("{key}\n"))?;
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_compile_ontology(
    args: CompileOntologyArgs,
) -> Result<std::process::ExitCode, crate::CliError> {
    let text = std::fs::read_to_string(&args.input).map_err(|err| {
        crate::CliError::Message(format!("cannot read {}: {err}", args.input.display()))
    })?;
    let spec = mneme_cli::ontology::parse_ontology_spec(&text)
        .map_err(|err| crate::CliError::Message(err.to_string()))?;
    let compiled = mneme_cli::ontology::compile_owl_el_to_shapes(&spec)
        .map_err(|err| crate::CliError::Message(err.to_string()))?;
    let encoded = mneme_cli::ontology::encode_rule_bundle_tagged_json(&compiled.bundle)
        .map_err(|err| crate::CliError::Message(err.to_string()))?;

    if let Some(out_path) = &args.out {
        std::fs::write(out_path, format!("{encoded}\n")).map_err(|err| {
            crate::CliError::Message(format!("cannot write {}: {err}", out_path.display()))
        })?;
    }

    if let (Some(vault_root), Some(raw_scope)) = (&args.vault, &args.scope) {
        let scope = crate::parse_scope_id(raw_scope)?;
        let pinned = super::parse_optional_revision(args.at_revision.as_deref())?;
        let limits = bounded_limits(args.max_work, args.max_time_ms, args.max_rows)?;
        let mut workspace = super::open_read_only_workspace(vault_root)?;
        let report = mneme_cli::ontology::validate_vault_with_ontology(
            &mut workspace,
            &scope,
            pinned,
            &spec,
            limits,
        )
        .map_err(|err| crate::CliError::Message(err.to_string()))?;
        let json = serde_json::to_value(&report)
            .map_err(|err| crate::CliError::Message(err.to_string()))?;
        crate::print_json(&json)?;
        if args.strict && !report.valid {
            return Ok(std::process::ExitCode::from(1));
        }
        return Ok(std::process::ExitCode::SUCCESS);
    }

    if args.out.is_none() {
        crate::write_stdout(&format!("{encoded}\n"))?;
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn bounded_limits(
    max_work: Option<u64>,
    max_time_ms: Option<u128>,
    max_rows: Option<usize>,
) -> Result<mneme_datalog::Limits, crate::CliError> {
    let max_work = max_work.unwrap_or(DEFAULT_COVERAGE_MAX_WORK);
    if !(MIN_COVERAGE_MAX_WORK..=MAX_COVERAGE_MAX_WORK).contains(&max_work) {
        return Err(crate::CliError::Message(format!(
            "--max-work must be within {MIN_COVERAGE_MAX_WORK}..={MAX_COVERAGE_MAX_WORK} (got {max_work})"
        )));
    }
    let max_time_ms = max_time_ms.unwrap_or(DEFAULT_COVERAGE_MAX_TIME_MS);
    if !(MIN_COVERAGE_MAX_TIME_MS..=MAX_COVERAGE_MAX_TIME_MS).contains(&max_time_ms) {
        return Err(crate::CliError::Message(format!(
            "--max-time-ms must be within {MIN_COVERAGE_MAX_TIME_MS}..={MAX_COVERAGE_MAX_TIME_MS} (got {max_time_ms})"
        )));
    }
    let max_result_rows = max_rows.unwrap_or(DEFAULT_COVERAGE_MAX_ROWS);
    if !(MIN_COVERAGE_MAX_ROWS..=MAX_COVERAGE_MAX_ROWS).contains(&max_result_rows) {
        return Err(crate::CliError::Message(format!(
            "--max-rows must be within {MIN_COVERAGE_MAX_ROWS}..={MAX_COVERAGE_MAX_ROWS} (got {max_result_rows})"
        )));
    }
    Ok(mneme_datalog::Limits {
        max_work,
        max_time_ms,
        max_result_rows,
        max_supports_per_fact: DEFAULT_COVERAGE_MAX_SUPPORTS_PER_FACT,
        max_recursion_depth: DEFAULT_COVERAGE_MAX_RECURSION_DEPTH,
    })
}

fn coverage_limits(args: &CoverageArgs) -> Result<mneme_datalog::Limits, crate::CliError> {
    bounded_limits(args.max_work, args.max_time_ms, args.max_rows)
}

fn coverage_report_json(
    report: &mneme_datalog::dualgraph::DualGraphCoverageReport,
) -> serde_json::Value {
    let record_hex_list = |ids: &[mneme_core::RecordId]| -> Vec<String> {
        ids.iter()
            .copied()
            .map(mneme_core::RecordId::to_hex)
            .collect()
    };
    let anchors: Vec<serde_json::Value> = report
        .anchors
        .iter()
        .map(|(node, asset)| {
            serde_json::json!({
                "node": node.to_hex(),
                "asset": asset.to_hex(),
            })
        })
        .collect();
    let stale_findings: Vec<serde_json::Value> = report
        .stale_findings
        .iter()
        .map(|(finding, asset)| {
            serde_json::json!({
                "finding": finding.to_hex(),
                "asset": asset.to_hex(),
            })
        })
        .collect();

    serde_json::json!({
        "schema": DUAL_GRAPH_COVERAGE_SCHEMA,
        "revision": report.revision.to_hex(),
        "scope": report.scope.to_string(),
        "status": report.status.name(),
        "isComplete": report.is_complete,
        "work": report.work,
        "counts": {
            "assets": report.assets.len(),
            "explorationNodes": report.exploration_nodes.len(),
            "anchors": report.anchors.len(),
            "coveredAssets": report.covered_assets.len(),
            "uncoveredAssets": report.uncovered_assets.len(),
            "staleFindings": report.stale_findings.len(),
            "provenGoals": report.proven_goals.len(),
            "unprovenGoals": report.unproven_goals.len(),
        },
        "assets": record_hex_list(&report.assets),
        "explorationNodes": record_hex_list(&report.exploration_nodes),
        "anchors": anchors,
        "coveredAssets": record_hex_list(&report.covered_assets),
        "uncoveredAssets": record_hex_list(&report.uncovered_assets),
        "staleFindings": stale_findings,
        "provenGoals": record_hex_list(&report.proven_goals),
        "unprovenGoals": record_hex_list(&report.unproven_goals),
    })
}

fn render_coverage_report_text(
    report: &mneme_datalog::dualgraph::DualGraphCoverageReport,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Dual-Graph Coverage ({DUAL_GRAPH_COVERAGE_SCHEMA})");
    let _ = writeln!(out, "  scope: {}", report.scope);
    let _ = writeln!(out, "  revision: {}", report.revision.to_hex());
    let _ = writeln!(
        out,
        "  status: {} (complete: {}, work: {})",
        report.status.name(),
        report.is_complete,
        report.work
    );
    let _ = writeln!(
        out,
        "  assets: {} (covered: {}, uncovered: {})",
        report.assets.len(),
        report.covered_assets.len(),
        report.uncovered_assets.len()
    );
    let _ = writeln!(
        out,
        "  exploration nodes: {} (anchors: {})",
        report.exploration_nodes.len(),
        report.anchors.len()
    );
    let _ = writeln!(
        out,
        "  goals: proven {}, unproven {}",
        report.proven_goals.len(),
        report.unproven_goals.len()
    );
    let _ = writeln!(out, "  stale findings: {}", report.stale_findings.len());
    if !report.uncovered_assets.is_empty() {
        let _ = writeln!(out, "  uncovered assets:");
        for id in &report.uncovered_assets {
            let _ = writeln!(out, "    - {}", id.to_hex());
        }
    }
    if !report.stale_findings.is_empty() {
        let _ = writeln!(out, "  stale findings detail:");
        for (finding, asset) in &report.stale_findings {
            let _ = writeln!(out, "    - {} -> {}", finding.to_hex(), asset.to_hex());
        }
    }
    if !report.unproven_goals.is_empty() {
        let _ = writeln!(out, "  unproven goals:");
        for id in &report.unproven_goals {
            let _ = writeln!(out, "    - {}", id.to_hex());
        }
    }
    out
}
