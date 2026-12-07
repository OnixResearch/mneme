//! Public epistemic memory microbenchmark and fast-tier scaling harness (#181).
//! See docs/epistemic-benchmarks.md.
//!
//! This is the process boundary: clap parses the command line into
//! `mneme_eval::entry::epistemicbench::cli::Command`, the command runs or
//! verifies a report, and this prints what it returned.
#![forbid(unsafe_code)]

type Outcome = mneme_eval::entry::epistemicbench::cli::Outcome;

fn main() -> std::process::ExitCode {
    let command: mneme_eval::entry::epistemicbench::cli::Command = clap::Parser::parse();
    let outcome = mneme_eval::entry::epistemicbench::cli::execute(command).map(|execution| {
        print!("{}", execution.stdout);
        eprint!("{}", execution.stderr);
        execution.outcome
    });
    if let Err(error) = &outcome {
        eprintln!("epistemic-benchmark: {error}");
    }
    if matches!(outcome, Ok(Outcome::Passed)) {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}
