//! Strictly read-only, opt-in spaced-repetition retrievability scoring and
//! model comparison (`#75`).
//!
//! Wraps [`mneme_retention::retrievability`] with exact fixed-point integer
//! arithmetic (`ppm` in `0..=1_000_000`), default-off opt-in activation, and
//! strict retention-suppression invariance (suppressed or withdrawn records
//! never emit salience hints or appear in benchmark comparisons).

pub(crate) const SCHEMA: &str = "mneme.memory-retrievability.v1";

const MAX_FIXTURE_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MIN_TARGET_RETRIEVABILITY_PPM: u64 = 1_000;
const MAX_TARGET_RETRIEVABILITY_PPM: u64 = 999_000;
const NANOS_PER_HOUR_U64: u64 = 3_600_000_000_000;

/// Opt-in spaced-repetition model selection for `mneme memory retrievability`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum RetrievabilityModeArg {
    /// Disabled (default-off opt-in policy).
    Disabled,
    /// Fixed-point exponential recency half-life baseline.
    Recency,
    /// Fixed-point FSRS power-law stability/difficulty model.
    Fsrs,
    /// Fixed-point RWKV linear-time recurrent `wkv` predictor.
    Rwkv,
}

impl RetrievabilityModeArg {
    const fn to_retention_mode(self) -> mneme_retention::RetrievabilityMode {
        match self {
            Self::Disabled => mneme_retention::RetrievabilityMode::Disabled,
            Self::Recency => mneme_retention::RetrievabilityMode::Enabled(
                mneme_retention::RetrievabilityModelKind::Recency,
            ),
            Self::Fsrs => mneme_retention::RetrievabilityMode::Enabled(
                mneme_retention::RetrievabilityModelKind::Fsrs,
            ),
            Self::Rwkv => mneme_retention::RetrievabilityMode::Enabled(
                mneme_retention::RetrievabilityModelKind::Rwkv,
            ),
        }
    }
}

/// CLI options for `mneme memory retrievability`.
#[derive(clap::Args)]
pub(crate) struct RetrievabilityArgs {
    /// Workspace root directory (required unless running standalone `--compare --fixture`).
    #[arg(long, alias = "root")]
    workspace: Option<std::path::PathBuf>,
    /// Optional scope to inspect (`class:local`); defaults to all authorized scopes.
    #[arg(long)]
    scope: Option<String>,
    /// Optional workspace revision hex to pin; defaults to the current head.
    #[arg(long)]
    revision: Option<String>,
    /// Opt-in retrievability model (`disabled`, `recency`, `fsrs`, `rwkv`). Defaults to `disabled`.
    #[arg(long, value_enum)]
    mode: Option<RetrievabilityModeArg>,
    /// Run deterministic `compare_retrievability_models` across recency, fsrs, and rwkv.
    #[arg(long)]
    compare: bool,
    /// Path to a JSON review-history fixture file (required with `--compare`, optional with `--mode`).
    #[arg(long)]
    fixture: Option<std::path::PathBuf>,
    /// Target recall probability in ppm (`1_000..=999_000`) for optimal interval scheduling.
    #[arg(long, default_value_t = mneme_retention::DEFAULT_TARGET_RETRIEVABILITY_PPM)]
    target_retrievability_ppm: u64,
    /// Half-life in hours (`>= 1`) for the recency baseline model.
    #[arg(long, default_value_t = mneme_retention::DEFAULT_RECENCY_HALF_LIFE_HOURS)]
    recency_half_life_hours: u64,
    /// Explicit elapsed hours since last review when computing advisory salience hints.
    #[arg(long)]
    elapsed_hours: Option<u64>,
    /// Optional deterministic RFC 3339 reference timestamp for computing elapsed hours.
    #[arg(long)]
    as_of: Option<String>,
    /// Emit structured JSON output (default format).
    #[arg(long)]
    json: bool,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum FixtureDocument {
    List(Vec<FixtureSequenceInput>),
    Wrapped(WrappedFixtureDocument),
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct WrappedFixtureDocument {
    sequences: Vec<FixtureSequenceInput>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct FixtureSequenceInput {
    #[serde(alias = "recordId")]
    record_id: String,
    events: Vec<FixtureEventInput>,
    #[serde(default, alias = "elapsedSinceLastHours")]
    elapsed_since_last_hours: Option<u64>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct FixtureEventInput {
    #[serde(alias = "elapsedHours")]
    elapsed_hours: u64,
    rating: ReviewRatingInput,
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum ReviewRatingInput {
    Again,
    Hard,
    Good,
    Easy,
}

impl ReviewRatingInput {
    const fn to_rating(self) -> mneme_retention::ReviewRating {
        match self {
            Self::Again => mneme_retention::ReviewRating::Again,
            Self::Hard => mneme_retention::ReviewRating::Hard,
            Self::Good => mneme_retention::ReviewRating::Good,
            Self::Easy => mneme_retention::ReviewRating::Easy,
        }
    }
}

struct EvaluatedRecord {
    sequence: mneme_retention::ReviewSequence,
    custody: mneme_retention::CustodyDisposition,
    elapsed_since_last_hours: u64,
}

struct ScoredHint {
    hint: mneme_retention::SalienceHint,
    elapsed_since_last_hours: u64,
}

struct WorkspaceSnapshot {
    revision: String,
    eligibility_generation: u64,
    suppressed_targets: std::collections::BTreeSet<mneme_core::RecordId>,
    view: mneme_memory::View,
    workspace: mneme_store::Workspace,
}

/// Execute `mneme memory retrievability` strictly read-only and advisory-only.
pub(crate) fn run(args: RetrievabilityArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let _is_json = args.json;
    let config = build_config(&args)?;
    let scope = args
        .scope
        .as_deref()
        .map(crate::parse_scope_id)
        .transpose()?;
    let as_of = args.as_of.as_deref().map(parse_timestamp).transpose()?;

    if args.compare && args.fixture.is_none() {
        return Err(crate::CliError::Message(
            "--compare requires --fixture <path>".to_owned(),
        ));
    }
    if !args.compare && args.workspace.is_none() && args.fixture.is_none() {
        return Err(crate::CliError::Message(
            "--workspace is required when not running standalone --compare --fixture".to_owned(),
        ));
    }

    let ws_snapshot = match args.workspace.as_deref() {
        Some(path) => Some(open_read_only_snapshot(
            path,
            scope.as_ref(),
            args.revision.as_deref(),
        )?),
        None => None,
    };

    let fixture_records = match args.fixture.as_deref() {
        Some(path) => Some(load_fixture(
            path,
            ws_snapshot.as_ref(),
            args.elapsed_hours,
        )?),
        None => None,
    };

    let candidates = match fixture_records {
        Some(records) => records,
        None => match ws_snapshot.as_ref() {
            Some(snapshot) => {
                collect_workspace_records(snapshot, scope.as_ref(), as_of, args.elapsed_hours)?
            }
            None => Vec::new(),
        },
    };

    let mut suppressed_count: u64 = 0;
    let mut eligible_sequences = Vec::with_capacity(candidates.len());
    let mut hints = Vec::new();
    for entry in &candidates {
        if entry.custody == mneme_retention::CustodyDisposition::Suppressed {
            suppressed_count = suppressed_count.saturating_add(1);
        } else {
            eligible_sequences.push(entry.sequence.clone());
        }
        if let Some(hint) = mneme_retention::compute_salience_hint(
            &config,
            entry.custody,
            &entry.sequence,
            entry.elapsed_since_last_hours,
        ) {
            debug_assert_eq!(
                hint.advisory,
                mneme_retention::AdvisoryTag::ReadOnlyAdvisory
            );
            debug_assert_eq!(entry.custody, mneme_retention::CustodyDisposition::Eligible);
            hints.push(ScoredHint {
                hint,
                elapsed_since_last_hours: entry.elapsed_since_last_hours,
            });
        }
    }

    hints.sort_by(|left, right| {
        right
            .hint
            .review_urgency_ppm
            .cmp(&left.hint.review_urgency_ppm)
            .then_with(|| left.hint.record_id.cmp(&right.hint.record_id))
    });

    let comparison = if args.compare {
        Some(mneme_retention::compare_retrievability_models_with(
            &eligible_sequences,
            config.recency,
            config.fsrs,
            config.rwkv,
        ))
    } else {
        None
    };

    let output = build_output_json(
        &config,
        scope.as_ref(),
        ws_snapshot.as_ref(),
        &candidates,
        suppressed_count,
        &hints,
        comparison.as_ref(),
    );
    crate::print_json(&output)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn build_config(
    args: &RetrievabilityArgs,
) -> Result<mneme_retention::RetrievabilityConfig, crate::CliError> {
    if args.target_retrievability_ppm < MIN_TARGET_RETRIEVABILITY_PPM
        || args.target_retrievability_ppm > MAX_TARGET_RETRIEVABILITY_PPM
    {
        return Err(crate::CliError::Message(format!(
            "--target-retrievability-ppm {} must be in {MIN_TARGET_RETRIEVABILITY_PPM}..={MAX_TARGET_RETRIEVABILITY_PPM}",
            args.target_retrievability_ppm
        )));
    }
    if args.recency_half_life_hours < mneme_retention::MIN_INTERVAL_HOURS {
        return Err(crate::CliError::Message(format!(
            "--recency-half-life-hours must be >= {}",
            mneme_retention::MIN_INTERVAL_HOURS
        )));
    }
    let mode = args
        .mode
        .unwrap_or(RetrievabilityModeArg::Disabled)
        .to_retention_mode();
    Ok(mneme_retention::RetrievabilityConfig {
        mode,
        target_retrievability_ppm: args.target_retrievability_ppm,
        recency: mneme_retention::RecencyBaseline::new(args.recency_half_life_hours),
        fsrs: mneme_retention::FsrsBaseline::new(),
        rwkv: mneme_retention::RwkvRecurrentPredictor::new(),
    })
}

fn parse_timestamp(text: &str) -> Result<mneme_core::Timestamp, crate::CliError> {
    mneme_core::Timestamp::parse(text)
        .map_err(|message| crate::CliError::Message(format!("--as-of {text:?}: {message}")))
}

fn open_read_only_snapshot(
    root: &std::path::Path,
    scope: Option<&mneme_core::ScopeId>,
    revision: Option<&str>,
) -> Result<WorkspaceSnapshot, crate::CliError> {
    let workspace = mneme_store::Workspace::open_read_only(root, crate::workspace_config())
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let view = match scope {
        Some(scope_id) => load_scoped_view(&workspace, scope_id, revision)?,
        None => {
            let target_revision = match revision {
                Some(hex) => mneme_core::WorkspaceRevisionId::from_hex(hex).map_err(|message| {
                    crate::CliError::Message(format!("--revision {hex:?}: {message}"))
                })?,
                None => workspace
                    .current_revision()
                    .map_err(|error| crate::CliError::Message(error.to_string()))?,
            };
            crate::memorycmd::load_view_at(&workspace, target_revision)?
        }
    };
    let suppressed_targets = workspace
        .active_suppressions()
        .map_err(|error| crate::CliError::Message(error.to_string()))?
        .into_iter()
        .map(|entry| entry.target)
        .collect();
    let revision_hex = view.revision().to_hex();
    let eligibility_generation = view.snapshot().eligibility_generation;
    Ok(WorkspaceSnapshot {
        revision: revision_hex,
        eligibility_generation,
        suppressed_targets,
        view,
        workspace,
    })
}

fn load_scoped_view(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: Option<&str>,
) -> Result<mneme_memory::View, crate::CliError> {
    let access = mneme_memory::Access::Scopes(std::collections::BTreeSet::from([scope.clone()]));
    match revision {
        Some(hex) => {
            let rev = mneme_core::WorkspaceRevisionId::from_hex(hex).map_err(|message| {
                crate::CliError::Message(format!("--revision {hex:?}: {message}"))
            })?;
            mneme_memory::scoped_view_at_for_scope(workspace, rev, scope, None, &access)
                .map_err(|error| crate::CliError::Message(error.to_string()))
        }
        None => mneme_memory::scoped_view_for_scope(workspace, scope, &access)
            .map_err(|error| crate::CliError::Message(error.to_string())),
    }
}

fn load_fixture(
    path: &std::path::Path,
    ws_snapshot: Option<&WorkspaceSnapshot>,
    elapsed_override: Option<u64>,
) -> Result<Vec<EvaluatedRecord>, crate::CliError> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| crate::CliError::Message(format!("read {}: {error}", path.display())))?;
    if metadata.len() > MAX_FIXTURE_FILE_BYTES {
        return Err(crate::CliError::Message(format!(
            "--fixture exceeds {MAX_FIXTURE_FILE_BYTES} byte limit"
        )));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| crate::CliError::Message(format!("read {}: {error}", path.display())))?;
    let document: FixtureDocument = serde_json::from_str(&text)
        .map_err(|error| crate::CliError::Message(format!("parse --fixture: {error}")))?;
    let raw_sequences = match document {
        FixtureDocument::List(items) => items,
        FixtureDocument::Wrapped(wrapped) => wrapped.sequences,
    };

    let mut records = Vec::with_capacity(raw_sequences.len());
    for item in raw_sequences {
        let record_id = mneme_core::RecordId::from_hex(&item.record_id).map_err(|message| {
            crate::CliError::Message(format!(
                "invalid record_id {:?} in --fixture: {message}",
                item.record_id
            ))
        })?;
        let events = item
            .events
            .into_iter()
            .map(|ev| mneme_retention::ReviewEvent::new(ev.elapsed_hours, ev.rating.to_rating()))
            .collect();
        let custody = custody_for_id(record_id, ws_snapshot);
        let elapsed_since_last_hours = elapsed_override
            .or(item.elapsed_since_last_hours)
            .unwrap_or(0);
        records.push(EvaluatedRecord {
            sequence: mneme_retention::ReviewSequence { record_id, events },
            custody,
            elapsed_since_last_hours,
        });
    }
    Ok(records)
}

fn custody_for_id(
    record_id: mneme_core::RecordId,
    ws_snapshot: Option<&WorkspaceSnapshot>,
) -> mneme_retention::CustodyDisposition {
    let Some(snapshot) = ws_snapshot else {
        return mneme_retention::CustodyDisposition::Eligible;
    };
    if snapshot.suppressed_targets.contains(&record_id) || snapshot.view.is_withdrawn(record_id) {
        return mneme_retention::CustodyDisposition::Suppressed;
    }
    if let Some(record) = snapshot
        .view
        .snapshot()
        .records
        .iter()
        .find(|candidate| candidate.record_id == record_id)
        && snapshot.view.suppression_for(record).is_some()
    {
        return mneme_retention::CustodyDisposition::Suppressed;
    }
    mneme_retention::CustodyDisposition::Eligible
}

fn collect_workspace_records(
    snapshot: &WorkspaceSnapshot,
    scope: Option<&mneme_core::ScopeId>,
    as_of: Option<mneme_core::Timestamp>,
    elapsed_override: Option<u64>,
) -> Result<Vec<EvaluatedRecord>, crate::CliError> {
    let mut records: Vec<&mneme_core::RecordEnvelope> = snapshot
        .view
        .snapshot()
        .records
        .iter()
        .filter(|record| scope.is_none_or(|expected| record.scope == *expected))
        .collect();
    records.sort_by_key(|record| record.record_id);

    let reference_time = as_of.or_else(|| {
        records
            .iter()
            .filter(|record| !record_is_suppressed(snapshot, record))
            .map(|record| record.recorded.at())
            .max()
    });

    let mut evaluated = Vec::with_capacity(records.len());
    let mut seen_ids = std::collections::BTreeSet::new();
    for record in records {
        seen_ids.insert(record.record_id);
        let custody = if record_is_suppressed(snapshot, record) {
            mneme_retention::CustodyDisposition::Suppressed
        } else {
            mneme_retention::CustodyDisposition::Eligible
        };
        let (events, latest_time) = if custody == mneme_retention::CustodyDisposition::Suppressed {
            (Vec::new(), record.recorded.at())
        } else {
            extract_record_review_events(&snapshot.workspace, record)?
        };
        let elapsed_since_last_hours = match elapsed_override {
            Some(hours) => hours,
            None => match reference_time {
                Some(now) => hours_between(latest_time, now),
                None => 0,
            },
        };
        evaluated.push(EvaluatedRecord {
            sequence: mneme_retention::ReviewSequence {
                record_id: record.record_id,
                events,
            },
            custody,
            elapsed_since_last_hours,
        });
    }

    // Also account for suppressed targets that were physically removed from the snapshot
    // so `recordsSuppressed` accurately reflects active retention suppression barriers.
    for &suppressed_id in &snapshot.suppressed_targets {
        if seen_ids.contains(&suppressed_id) {
            continue;
        }
        evaluated.push(EvaluatedRecord {
            sequence: mneme_retention::ReviewSequence {
                record_id: suppressed_id,
                events: Vec::new(),
            },
            custody: mneme_retention::CustodyDisposition::Suppressed,
            elapsed_since_last_hours: 0,
        });
    }

    Ok(evaluated)
}

fn record_is_suppressed(snapshot: &WorkspaceSnapshot, record: &mneme_core::RecordEnvelope) -> bool {
    snapshot.view.suppression_for(record).is_some()
        || snapshot.suppressed_targets.contains(&record.record_id)
        || snapshot.view.is_withdrawn(record.record_id)
}

fn extract_record_review_events(
    workspace: &mneme_store::Workspace,
    record: &mneme_core::RecordEnvelope,
) -> Result<(Vec<mneme_retention::ReviewEvent>, mneme_core::Timestamp), crate::CliError> {
    if let Some(raw_history) = record
        .payload
        .get("review-history")
        .and_then(mneme_core::Value::as_string)
        && let Ok(parsed) = serde_json::from_str::<Vec<FixtureEventInput>>(raw_history)
        && !parsed.is_empty()
    {
        let events = parsed
            .into_iter()
            .map(|ev| mneme_retention::ReviewEvent::new(ev.elapsed_hours, ev.rating.to_rating()))
            .collect();
        return Ok((events, record.recorded.at()));
    }

    let mut revisions = workspace
        .record_revisions(record.record_id)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    if revisions.is_empty() {
        return Ok((
            vec![mneme_retention::ReviewEvent::new(
                0,
                rating_for_record(record),
            )],
            record.recorded.at(),
        ));
    }
    revisions.sort_by_key(|rev| (rev.recorded.revision_order(), rev.recorded.at()));
    let mut events = Vec::with_capacity(revisions.len());
    let mut prev_time = None;
    let mut latest_time = record.recorded.at();
    for rev in &revisions {
        let current_time = rev.recorded.at();
        let elapsed = match prev_time {
            Some(previous) => hours_between(previous, current_time),
            None => 0,
        };
        events.push(mneme_retention::ReviewEvent::new(
            elapsed,
            rating_for_record(rev),
        ));
        prev_time = Some(current_time);
        latest_time = current_time;
    }
    Ok((events, latest_time))
}

fn rating_for_record(record: &mneme_core::RecordEnvelope) -> mneme_retention::ReviewRating {
    if record.kind == mneme_core::RecordKind::Assertion {
        match record.assertion_lifecycle() {
            Some(mneme_core::Lifecycle::Accepted) => mneme_retention::ReviewRating::Good,
            Some(mneme_core::Lifecycle::Disputed) => mneme_retention::ReviewRating::Hard,
            Some(mneme_core::Lifecycle::Superseded | mneme_core::Lifecycle::Retracted) => {
                mneme_retention::ReviewRating::Again
            }
            Some(mneme_core::Lifecycle::Proposed) | None => mneme_retention::ReviewRating::Good,
        }
    } else {
        mneme_retention::ReviewRating::Good
    }
}

fn hours_between(earlier: mneme_core::Timestamp, later: mneme_core::Timestamp) -> u64 {
    if later.nanos() <= earlier.nanos() {
        return 0;
    }
    later.nanos().abs_diff(earlier.nanos()) / NANOS_PER_HOUR_U64
}

fn build_output_json(
    config: &mneme_retention::RetrievabilityConfig,
    scope: Option<&mneme_core::ScopeId>,
    ws_snapshot: Option<&WorkspaceSnapshot>,
    candidates: &[EvaluatedRecord],
    suppressed_count: u64,
    hints: &[ScoredHint],
    comparison: Option<&mneme_retention::RetrievabilityBenchmarkReport>,
) -> serde_json::Value {
    let (enabled, mode_name) = match config.mode {
        mneme_retention::RetrievabilityMode::Disabled => (false, "disabled"),
        mneme_retention::RetrievabilityMode::Enabled(kind) => (true, kind.name()),
    };
    let records_evaluated = candidates
        .iter()
        .fold(0_u64, |acc, _| acc.saturating_add(1));
    let mut map = serde_json::Map::new();
    map.insert("schema".to_owned(), serde_json::json!(SCHEMA));
    map.insert("readOnly".to_owned(), serde_json::json!(true));
    map.insert("advisoryOnly".to_owned(), serde_json::json!(true));
    map.insert("optIn".to_owned(), serde_json::json!(true));
    map.insert("enabled".to_owned(), serde_json::json!(enabled));
    map.insert("mode".to_owned(), serde_json::json!(mode_name));
    map.insert(
        "scope".to_owned(),
        serde_json::json!(scope.map(ToString::to_string)),
    );
    map.insert(
        "revision".to_owned(),
        serde_json::json!(ws_snapshot.map(|snap| snap.revision.as_str())),
    );
    map.insert(
        "eligibilityGeneration".to_owned(),
        serde_json::json!(ws_snapshot.map(|snap| snap.eligibility_generation)),
    );
    map.insert(
        "targetRetrievabilityPpm".to_owned(),
        serde_json::json!(config.target_retrievability_ppm),
    );
    map.insert(
        "recencyHalfLifeHours".to_owned(),
        serde_json::json!(config.recency.half_life_hours),
    );
    map.insert(
        "recordsEvaluated".to_owned(),
        serde_json::json!(records_evaluated),
    );
    map.insert(
        "recordsSuppressed".to_owned(),
        serde_json::json!(suppressed_count),
    );
    map.insert(
        "hints".to_owned(),
        serde_json::Value::Array(hints.iter().map(hint_json).collect()),
    );
    if let Some(report) = comparison {
        map.insert("comparison".to_owned(), comparison_json(report));
    }
    serde_json::Value::Object(map)
}

fn hint_json(entry: &ScoredHint) -> serde_json::Value {
    let hint = &entry.hint;
    let advisory = match hint.advisory {
        mneme_retention::AdvisoryTag::ReadOnlyAdvisory => "read-only-advisory",
    };
    serde_json::json!({
        "recordId": hint.record_id.to_hex(),
        "model": hint.model.name(),
        "retrievabilityPpm": hint.retrievability_ppm,
        "reviewUrgencyPpm": hint.review_urgency_ppm,
        "nextIntervalHours": hint.next_interval_hours,
        "stabilityMilliHours": hint.stability_milli_hours,
        "difficultyMilli": hint.difficulty_milli,
        "elapsedSinceLastHours": entry.elapsed_since_last_hours,
        "advisory": advisory,
    })
}

fn comparison_json(report: &mneme_retention::RetrievabilityBenchmarkReport) -> serde_json::Value {
    serde_json::json!({
        "sequenceCount": report.sequence_count,
        "evaluatedTransitions": report.evaluated_transitions,
        "recency": metrics_json(&report.recency),
        "fsrs": metrics_json(&report.fsrs),
        "rwkv": metrics_json(&report.rwkv),
        "bestBrierModel": report.best_brier_model.name(),
        "bestLogLossModel": report.best_log_loss_model.name(),
        "bestRankingModel": report.best_ranking_model.name(),
    })
}

fn metrics_json(metrics: &mneme_retention::ModelBenchmarkMetrics) -> serde_json::Value {
    serde_json::json!({
        "model": metrics.model.name(),
        "evaluatedTransitions": metrics.evaluated_transitions,
        "brierScorePpm": metrics.brier_score_ppm,
        "logLossMicro": metrics.log_loss_micro,
        "rankingAccuracyPpm": metrics.ranking_accuracy_ppm,
        "rankingPairs": metrics.ranking_pairs,
    })
}
