//! Zero-write declarative `.mneme` / AsciiDoc `[mneme]` linter (`mneme check`).

/// CLI arguments for `mneme check <path>`.
#[derive(clap::Args)]
pub(crate) struct CheckArgs {
    /// Path to a `.mneme` file or `.adoc` document containing fenced `[mneme]` blocks.
    pub(crate) path: std::path::PathBuf,
    /// Optional Mneme vault root opened strictly read-only as the base snapshot.
    #[arg(long)]
    pub(crate) vault: Option<std::path::PathBuf>,
    /// Evaluation layer: `certain` (accepted only) or `shadow` (accepted + proposed overlay).
    #[arg(long, value_enum, default_value_t = LayerArg::Shadow)]
    pub(crate) layer: LayerArg,
    /// Treat any `UNDEC` grounding verdict as a hard failure (exit `1`).
    #[arg(long)]
    pub(crate) strict: bool,
    /// Explicitly ratify `assert` statements during dry-run evaluation.
    #[arg(long)]
    pub(crate) accept: bool,
    /// Emit structured JSON diagnostics on stdout.
    #[arg(long)]
    pub(crate) json: bool,
}

/// CLI layer selector shared by `check`, `memory beliefs`, and `memory diff`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
// Every accepted check layer must map to an engine profile.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum LayerArg {
    Certain,
    Shadow,
}

impl LayerArg {
    pub(crate) const fn to_memory_layer(self) -> mneme_memory::QueryLayer {
        match self {
            LayerArg::Certain => mneme_memory::QueryLayer::Certain,
            LayerArg::Shadow => mneme_memory::QueryLayer::Shadow,
        }
    }
}

/// Execute zero-write `mneme check <path>`, returning exit `0` clean or `1` on
/// contradictions, functional violations, or stratification/syntax errors.
pub(crate) fn run(args: CheckArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let is_json = args.json;
    let report = evaluate(args)?;
    write_report(&report, is_json)?;
    Ok(if report.consistent {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    })
}

fn evaluate(args: CheckArgs) -> Result<mneme_cli::dsl::check::Report, crate::CliError> {
    let options = mneme_cli::dsl::check::Options {
        vault: args.vault,
        layer: args.layer.to_memory_layer(),
        strict: if args.strict {
            mneme_cli::dsl::check::StrictMode::Strict
        } else {
            mneme_cli::dsl::check::StrictMode::Normal
        },
        ratification: if args.accept {
            mneme_cli::dsl::compiler::RatificationMode::AcceptAllAsserts
        } else {
            mneme_cli::dsl::compiler::RatificationMode::ExplicitRatifyOnly
        },
    };
    mneme_cli::dsl::check::eval_path(&args.path, &options).map_err(crate::CliError::Message)
}

fn write_report(
    report: &mneme_cli::dsl::check::Report,
    is_json: bool,
) -> Result<(), crate::CliError> {
    if is_json {
        let encoded = serde_json::to_string_pretty(report)
            .map_err(|err| crate::CliError::Message(err.to_string()))?;
        println!("{encoded}");
    } else if report.consistent {
        write_consistent(report);
    } else {
        for diag in &report.diagnostics {
            eprintln!(
                "{}:{}:{}: [{}] {}",
                diag.file, diag.line, diag.col, diag.code, diag.message
            );
        }
    }

    Ok(())
}

fn write_consistent(report: &mneme_cli::dsl::check::Report) {
    println!(
        "ok: {} (scope={}, layer={}, statements={}, assertions={}, fluents={}, rules={})",
        report.file,
        report.scope,
        report.layer,
        report.statements,
        report.assertions,
        report.inertial_fluents,
        report.rules
    );
}
