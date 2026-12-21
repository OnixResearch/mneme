//! `mneme eval benchmark`: public retrieval benchmarks read from a local copy.
//!
//! The adapters live in `mneme_eval::benchmark`; this module parses options,
//! reports progress on stderr, writes the report and decides the exit status.

type BenchmarkOutcome = Result<mneme_eval::benchmark::Report, String>;

/// Run one benchmark command.
pub(crate) fn run(command: crate::BenchmarkCmd) -> Result<std::process::ExitCode, crate::CliError> {
    let (common, outcome) = match command {
        crate::BenchmarkCmd::Longmemeval {
            data,
            granularity,
            common,
        } => {
            let granularity = mneme_eval::benchmark::longmemeval::Granularity::parse(&granularity)
                .ok_or_else(|| {
                    crate::CliError::Message(format!(
                        "--granularity {granularity:?} is neither session nor turn"
                    ))
                })?;
            let options = options(&common)?;
            invalidate(&common.report)?;
            let mut progress = Progress::new("longmemeval");
            let outcome = mneme_eval::benchmark::longmemeval::run(
                &data,
                granularity,
                &options,
                &mut |done, total| progress.update(done, total),
            );
            (common, outcome)
        }
        crate::BenchmarkCmd::Lmeb { task_dir, common } => {
            let options = options(&common)?;
            invalidate(&common.report)?;
            let mut progress = Progress::new("lmeb");
            let outcome =
                mneme_eval::benchmark::lmeb::run(&task_dir, &options, &mut |done, total| {
                    progress.update(done, total);
                });
            (common, outcome)
        }
        crate::BenchmarkCmd::Beir {
            data_dir,
            split,
            common,
        } => {
            let options = options(&common)?;
            invalidate(&common.report)?;
            let mut progress = Progress::new("beir");
            let outcome = mneme_eval::benchmark::beir::run(
                &data_dir,
                &split,
                &options,
                &mut |done, total| progress.update(done, total),
            );
            (common, outcome)
        }
        crate::BenchmarkCmd::Obliq {
            data_dir,
            task,
            judgements,
            corpus_scope,
            common,
        } => {
            let outcome = obliq_outcome(&data_dir, &task, &judgements, &corpus_scope, &common)?;
            (common, outcome)
        }
    };
    finish(common, outcome)
}

fn finish(
    common: crate::BenchmarkArgs,
    outcome: BenchmarkOutcome,
) -> Result<std::process::ExitCode, crate::CliError> {
    let report = outcome.map_err(crate::CliError::Message)?;
    report.write_atomic(&common.report).map_err(|error| {
        crate::CliError::Message(format!("cannot write {}: {error}", common.report.display()))
    })?;
    crate::write_stdout(&report.render_human())?;
    crate::write_stdout(&format!("report: {}\n", common.report.display()))?;
    if report.complete || common.allow_incomplete {
        Ok(std::process::ExitCode::SUCCESS)
    } else {
        Ok(std::process::ExitCode::FAILURE)
    }
}

fn obliq_outcome(
    data_dir: &std::path::Path,
    task: &str,
    judgements: &str,
    corpus_scope: &str,
    common: &crate::BenchmarkArgs,
) -> Result<BenchmarkOutcome, crate::CliError> {
    let task = mneme_eval::benchmark::obliq::Task::parse(task).ok_or_else(|| {
        crate::CliError::Message(format!(
            "--task {task:?} is not one of math, writing, twitter, wildchat or congress"
        ))
    })?;
    let judgements =
        mneme_eval::benchmark::obliq::Judgements::parse(judgements).ok_or_else(|| {
            crate::CliError::Message(format!(
                "--judgements {judgements:?} is neither gold nor pooled"
            ))
        })?;
    let corpus_scope =
        mneme_eval::benchmark::obliq::CorpusScope::parse(corpus_scope).ok_or_else(|| {
            crate::CliError::Message(format!(
                "--corpus-scope {corpus_scope:?} is neither full nor reduced"
            ))
        })?;
    let options = options(common)?;
    invalidate(&common.report)?;
    let mut progress = Progress::new("obliq");
    Ok(mneme_eval::benchmark::obliq::run(
        mneme_eval::benchmark::obliq::RunRequest {
            data_dir,
            task,
            judgements,
            corpus_scope,
            options: &options,
        },
        &mut |done, total| progress.update(done, total),
    ))
}

fn options(
    common: &crate::BenchmarkArgs,
) -> Result<mneme_eval::benchmark::Options, crate::CliError> {
    let retrievers = match &common.retrievers {
        None => mneme_eval::benchmark::Retriever::ALL.to_vec(),
        Some(list) => list
            .split(',')
            .map(|name| {
                mneme_eval::benchmark::Retriever::parse(name.trim()).ok_or_else(|| {
                    crate::CliError::Message(format!(
                        "unknown retriever {name:?}; expected one of {}",
                        mneme_eval::benchmark::Retriever::ALL
                            .iter()
                            .map(|retriever| retriever.id())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ))
                })
            })
            .collect::<Result<Vec<_>, _>>()?,
    };
    if retrievers.is_empty() {
        return Err(crate::CliError::Message("no retriever selected".to_owned()));
    }
    let generated_at = crate::now_rfc3339()
        .ok_or_else(|| crate::CliError::Message("the system clock is unavailable".to_owned()))?;
    Ok(mneme_eval::benchmark::Options {
        dataset_revision: common.dataset_revision.clone(),
        retrievers,
        limit: common.limit,
        ranked_depth: common.ranked_depth,
        generated_at,
    })
}

/// Remove a previous report so an aborted run cannot leave it in place.
fn invalidate(report: &std::path::Path) -> Result<(), crate::CliError> {
    mneme_eval::summary::invalidate_report(report).map_err(|error| {
        crate::CliError::Message(format!("cannot remove {}: {error}", report.display()))
    })
}

/// Progress lines on stderr at every tenth of the run.
struct Progress {
    benchmark: &'static str,
    printed: usize,
    stderr_closed: bool,
}

impl Progress {
    fn new(benchmark: &'static str) -> Self {
        Progress {
            benchmark,
            printed: 0,
            stderr_closed: false,
        }
    }

    fn update(&mut self, done: usize, total: usize) {
        if self.stderr_closed {
            return;
        }
        let tenth = done.saturating_mul(10).checked_div(total).unwrap_or(10);
        if tenth > self.printed || done == total {
            self.printed = tenth;
            // Progress is advisory; stop writing if stderr closes.
            if crate::write_stderr(&format!("{}: {done}/{total} queries\n", self.benchmark))
                .is_err()
            {
                self.stderr_closed = true;
            }
        }
    }
}
