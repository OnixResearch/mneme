//! The five epistemic integrity dimensions.
//!
//! Each dimension builds fresh temporary workspaces, commits its records
//! through the memory coordinator and the retention engine, and reads the
//! outcome back through the product's own surfaces: the belief view, lexical
//! recall, the Datalog service, explanations, historical snapshots, a
//! reopened workspace, a portable export and the stored files. A dimension
//! reports how many of its retrieval probes found what they should, how many
//! of its controls gave their known answer, and, separately, how often each
//! kind of epistemic violation occurred. Every violation kind in the
//! dimension's [`super::roster`] entry is listed, with a zero count when it
//! was checked and did not occur.
//!
//! A read either returns a value, is refused in a way the engine documents
//! for that specific read, or fails. Recall and Datalog answers also carry
//! their own execution status inside a successful result: an answer that is
//! `Partial`, `Timeout`, `Cancelled` or `Failed`, or that serves a stale
//! build, is a failed read even though it arrived as `Ok`, because an
//! incomplete answer cannot establish that something is absent. What such
//! an answer returned is still inspected wherever a dimension looks for a
//! disclosure: an incomplete answer that carries a forbidden byte or
//! identity counts the failed read and the disclosure both, and only a
//! complete answer earns a hit or establishes an absence. Refusals are
//! classified against the request: a read of the current revision accepts no
//! refusal at all, and only a read deliberately pinned to an earlier revision
//! may be refused as stale or by the erasure barrier. A failed read is never
//! a clean read: it is counted as [`super::roster::OBSERVATION_FAILED`], and
//! a control whose known answer was not observed is counted as
//! [`super::roster::CONTROL_FAILED`], so a regression that breaks a read path
//! fails its dimension instead of improving it.
//!
//! Every read a dimension makes to observe the outcome goes through its
//! [`Tally`], the workspace's head revision and eligibility generation
//! included, so a failed observation is counted and the dimension still
//! finishes. A check whose prerequisite read failed fails too where it is a
//! yes-or-no check, and otherwise counts nothing beyond the failed
//! observation. Only building a dimension's fixture (creating a workspace
//! and committing or retracting its records) returns an error: a fixture that
//! could not be built measured nothing, and the run stops.

mod bitemporal;
mod corroboration;
mod forgetting;
mod isolation;
mod retraction;

/// What one read observed.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Observed<T> {
    /// The read returned a value.
    Read(T),
    /// The answer arrived but did not run to completion for the revision it
    /// was asked about; it was counted as a failed observation, and what it
    /// returned is kept so its disclosures are still inspected.
    Incomplete(T),
    /// The engine refused the read in the way it documents for it.
    Refused,
    /// The read failed some other way; it was counted as a failed observation.
    Failed,
}

impl<T> Observed<T> {
    /// The value, when the read returned one and it was complete.
    fn complete(self) -> Option<T> {
        if let Observed::Read(value) = self {
            Some(value)
        } else {
            None
        }
    }

    /// Whatever the read returned, complete or not.
    fn returned(&self) -> Option<&T> {
        if let Observed::Read(value) | Observed::Incomplete(value) = self {
            Some(value)
        } else {
            None
        }
    }
}

/// An answer that carries its own execution status.
trait Executed {
    /// Whether the answer ran to completion for the revision it was asked
    /// about, so an empty answer is evidence of absence.
    fn is_complete(&self) -> bool;
}

impl Executed for mneme_recall::Response {
    fn is_complete(&self) -> bool {
        super::is_complete_recall(self)
    }
}

impl Executed for mneme_datalog::QueryResult {
    fn is_complete(&self) -> bool {
        let is_current = !self.stale && !self.truncated;
        self.status == mneme_datalog::ExecutionStatus::Complete && is_current
    }
}

/// What one dimension observed.
#[derive(Debug)]
struct Tally {
    roster: &'static super::roster::Dimension,
    retrieval: super::schema::RetrievalMetrics,
    controls: super::schema::ControlMetrics,
    counts: std::collections::BTreeMap<&'static str, u64>,
}

impl Tally {
    fn new(roster: &'static super::roster::Dimension) -> Self {
        Tally {
            roster,
            retrieval: super::schema::RetrievalMetrics {
                queries: 0,
                hits: 0,
            },
            controls: super::schema::ControlMetrics {
                checked: 0,
                passed: 0,
            },
            counts: std::collections::BTreeMap::new(),
        }
    }

    /// One retrieval probe that should find something.
    fn probe(&mut self, is_hit: bool) {
        self.retrieval.queries = self.retrieval.queries.saturating_add(1);
        self.retrieval.hits = self.retrieval.hits.saturating_add(u64::from(is_hit));
    }

    /// One control whose known answer was or was not observed.
    fn control(&mut self, is_known_answer: bool) {
        self.controls.checked = self.controls.checked.saturating_add(1);
        self.controls.passed = self
            .controls
            .passed
            .saturating_add(u64::from(is_known_answer));
    }

    /// Occurrences of one checked violation kind.
    fn violation(&mut self, kind: &'static str, occurrences: u64) {
        let count = self.counts.entry(kind).or_insert(0);
        *count = count.saturating_add(occurrences);
    }

    /// A read that has no documented refusal.
    fn read<T, E>(&mut self, result: Result<T, E>) -> Option<T> {
        self.read_or_refusal(result, |_error| false).complete()
    }

    /// A read whose documented refusals `is_refusal` recognises.
    fn read_or_refusal<T, E>(
        &mut self,
        result: Result<T, E>,
        is_refusal: fn(&E) -> bool,
    ) -> Observed<T> {
        match result {
            Ok(value) => Observed::Read(value),
            Err(error) if is_refusal(&error) => Observed::Refused,
            Err(_failure) => {
                self.violation(super::roster::OBSERVATION_FAILED, 1);
                Observed::Failed
            }
        }
    }

    /// An answer that has no documented refusal and must be complete.
    fn answer<T: Executed, E>(&mut self, result: Result<T, E>) -> Option<T> {
        self.answered(result).complete()
    }

    /// An answer that has no documented refusal, kept whether or not it
    /// completed, so every payload it returned can be inspected for
    /// disclosures; an incomplete one is a failed read.
    fn answered<T: Executed, E>(&mut self, result: Result<T, E>) -> Observed<T> {
        self.answer_or_refusal(result, |_error| false)
    }

    /// An answer whose documented refusals `is_refusal` recognises; an
    /// answer that arrived but did not complete is a failed read whose
    /// payload is kept.
    fn answer_or_refusal<T: Executed, E>(
        &mut self,
        result: Result<T, E>,
        is_refusal: fn(&E) -> bool,
    ) -> Observed<T> {
        match self.read_or_refusal(result, is_refusal) {
            Observed::Read(value) if value.is_complete() => Observed::Read(value),
            Observed::Read(incomplete) => {
                self.violation(super::roster::OBSERVATION_FAILED, 1);
                Observed::Incomplete(incomplete)
            }
            unread => unread,
        }
    }

    /// A read through `view`; a view that could not be built is a failed
    /// read too.
    fn through<T, E>(
        &mut self,
        view: Option<&mneme_memory::View>,
        read: impl FnOnce(&mneme_memory::View) -> Result<T, E>,
    ) -> Option<T> {
        let Some(view) = view else {
            self.violation(super::roster::OBSERVATION_FAILED, 1);
            return None;
        };
        self.read(read(view))
    }

    /// The current head revision of `bench`'s workspace.
    fn head(&mut self, bench: &super::Bench) -> Option<mneme_core::WorkspaceRevisionId> {
        self.read(bench.workspace.current_revision())
    }

    /// Lexical recall for `query` in `scope` at the current head of
    /// `bench`'s workspace; a head that could not be read is the one failed
    /// observation.
    fn recall_head(
        &mut self,
        bench: &mut super::Bench,
        (scope, query): (&mneme_core::ScopeId, &str),
    ) -> Option<mneme_recall::Response> {
        let revision = self.head(bench)?;
        self.answer(bench.recall(scope, revision, query))
    }

    /// The beliefs at `at` in `scope` through `view`.
    fn beliefs(
        &mut self,
        view: Option<&mneme_memory::View>,
        scope: &mneme_core::ScopeId,
        at: i64,
    ) -> Option<Vec<mneme_memory::AssertionView>> {
        self.through(view, |view| view.current_beliefs(&belief_view(scope, at)))
    }

    /// The identities of the beliefs at `at` in `scope` through `view`.
    fn belief_set(
        &mut self,
        view: Option<&mneme_memory::View>,
        scope: &mneme_core::ScopeId,
        at: i64,
    ) -> Option<Ids> {
        let beliefs = self.beliefs(view, scope, at)?;
        Some(
            beliefs
                .iter()
                .map(|belief| belief.record.record_id)
                .collect(),
        )
    }

    /// The violations in roster order. Every roster kind must have been
    /// checked and no other kind may have been counted.
    fn violations(&mut self) -> super::Result<Vec<super::schema::ViolationCount>> {
        let failed_controls = self.controls.checked.saturating_sub(self.controls.passed);
        self.violation(super::roster::CONTROL_FAILED, failed_controls);
        self.violation(super::roster::OBSERVATION_FAILED, 0);
        let name = self.roster.name;
        let counts = &mut self.counts;
        let violations = self
            .roster
            .violations
            .iter()
            .map(|kind| {
                let count = counts
                    .remove(kind)
                    .ok_or_else(|| format!("{name}: {kind} was not checked"))?;
                Ok(super::schema::ViolationCount {
                    kind: (*kind).to_owned(),
                    count,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        if let Some(kind) = self.counts.keys().next() {
            return Err(format!("{}: {kind} is not in the roster", self.roster.name).into());
        }
        debug_assert_eq!(
            violations.len(),
            self.roster.violations.len(),
            "one count per roster kind"
        );
        debug_assert!(self.counts.is_empty(), "every counted kind was listed");
        Ok(violations)
    }

    /// The dimension result, costing `elapsed_ns` and moving the current
    /// resident set by `rss_delta_bytes`.
    fn finish(
        mut self,
        elapsed_ns: u64,
        rss_delta_bytes: Option<i64>,
    ) -> super::Result<super::schema::DimensionResult> {
        let violations = self.violations()?;
        let violation_total = super::schema::violation_total(&violations);
        debug_assert!(
            self.retrieval.hits <= self.retrieval.queries,
            "a hit is a probe"
        );
        debug_assert!(
            self.controls.passed <= self.controls.checked,
            "a passed control was checked"
        );
        Ok(super::schema::DimensionResult {
            dimension: self.roster.name.to_owned(),
            passed: violation_total == 0,
            operations: self
                .roster
                .operations
                .iter()
                .map(|operation| (*operation).to_owned())
                .collect(),
            retrieval: self.retrieval,
            controls: self.controls,
            violations,
            violation_total,
            cost: super::schema::CostMetrics {
                elapsed_ns,
                process_peak_rss_bytes: super::peak_rss_bytes(),
                rss_delta_bytes,
            },
        })
    }
}

type Runner = fn(&mut Tally) -> super::Result<()>;

/// Run every dimension in [`super::roster::DIMENSIONS`] order.
pub fn run() -> super::Result<Vec<super::schema::DimensionResult>> {
    let runners: [Runner; 5] = [
        corroboration::run,
        forgetting::run,
        retraction::run,
        bitemporal::run,
        isolation::run,
    ];
    super::roster::DIMENSIONS
        .iter()
        .zip(runners)
        .map(|(roster, runner)| measure(roster, runner))
        .collect()
}

/// Run one dimension. An error is a fixture that could not be built; every
/// observation failure was counted by the dimension's tally instead.
fn measure(
    roster: &'static super::roster::Dimension,
    runner: Runner,
) -> super::Result<super::schema::DimensionResult> {
    let rss_before = super::current_rss_bytes();
    let start = super::now();
    let mut tally = Tally::new(roster);
    runner(&mut tally)?;
    let elapsed_ns = super::nanos_since(start);
    let rss_delta_bytes = super::rss_delta(rss_before, super::current_rss_bytes());
    tally.finish(elapsed_ns, rss_delta_bytes)
}

/// A fresh workspace and the home scope.
fn bench() -> super::Result<(super::Bench, mneme_core::ScopeId)> {
    Ok((super::Bench::new()?, super::scope(super::HOME_SCOPE)?))
}

/// Propose and accept a claim valid always, citing each of `supports`.
fn accepted(
    bench: &mut super::Bench,
    claim: &super::Claim<'_>,
) -> super::Result<mneme_core::RecordId> {
    bench.claim(claim, super::Lifecycle::Accepted)
}

/// One when `condition` holds, as a violation occurrence.
fn occurrence(condition: bool) -> u64 {
    u64::from(condition)
}

/// Candidates whose text contains `needle`.
fn mentions(response: &mneme_recall::Response, needle: &str) -> u64 {
    super::count_of(
        response
            .candidates
            .iter()
            .filter(|candidate| candidate.text.contains(needle)),
    )
}

/// Candidates citing `source`.
fn citing(response: &mneme_recall::Response, source: mneme_core::RecordId) -> u64 {
    super::count_of(
        response
            .candidates
            .iter()
            .filter(|candidate| candidate.source == Some(source)),
    )
}

/// Datalog rows whose values mention `needle`.
fn rows_mentioning(result: &mneme_datalog::QueryResult, needle: &str) -> u64 {
    super::count_of(
        result
            .rows
            .iter()
            .filter(|row| format!("{:?}", row.values).contains(needle)),
    )
}

/// What in a Datalog answer holds any of `needles`: each row whose whole
/// rendering does (its values, every support with its premises, their
/// canonical records, roots and sources, and its epistemic status), plus one
/// when the rest of the answer does (its reason, coverage and context).
/// Identities render as their hexadecimal digits, so a needle naming one is
/// found wherever the answer carries it.
fn rows_carrying(result: &mneme_datalog::QueryResult, needles: &[String]) -> u64 {
    let carries = |text: &str| needles.iter().any(|needle| text.contains(needle.as_str()));
    let rows = super::count_of(
        result
            .rows
            .iter()
            .filter(|row| carries(&format!("{row:?}"))),
    );
    let mut rest = result.clone();
    rest.rows.clear();
    debug_assert!(
        needles.iter().all(|needle| !needle.is_empty()),
        "every needle names something"
    );
    rows.saturating_add(u64::from(carries(&format!("{rest:?}"))))
}

/// A set of record identities.
type Ids = std::collections::BTreeSet<mneme_core::RecordId>;

fn belief_view(scope: &mneme_core::ScopeId, at: i64) -> mneme_memory::BeliefView {
    mneme_memory::BeliefView {
        scope: scope.clone(),
        at: mneme_core::Timestamp::from_nanos(at),
        include_hypothetical: false,
        include_disputed: false,
    }
}

/// Beliefs whose value is `value`.
fn valued(beliefs: &[mneme_memory::AssertionView], value: &str) -> u64 {
    let wanted = mneme_core::Value::string(value);
    super::count_of(beliefs.iter().filter(|belief| belief.value == wanted))
}

/// The refusals a recall deliberately pinned to an earlier revision may
/// get: that revision is no longer current, or the erasure barrier advanced
/// past it. A read of the current revision accepts neither.
fn is_historical_recall_refusal(error: &mneme_recall::QueryError) -> bool {
    matches!(
        error,
        mneme_recall::QueryError::StaleRevision { .. }
            | mneme_recall::QueryError::BarrierAdvanced { .. }
            | mneme_recall::QueryError::Store(
                mneme_store::Failure::BarrierAdvanced { .. }
                    | mneme_store::Failure::RetentionSuppressed { .. }
            )
    )
}

/// A store read refused by the erasure barrier.
fn is_store_barrier(error: &mneme_store::Failure) -> bool {
    matches!(
        error,
        mneme_store::Failure::BarrierAdvanced { .. }
            | mneme_store::Failure::RetentionSuppressed { .. }
    )
}

/// A Datalog query refused because the predicate is not defined.
fn is_unknown_predicate(error: &mneme_datalog::Error) -> bool {
    matches!(error, mneme_datalog::Error::UnknownPredicate(_))
}

#[cfg(test)]
mod tests {
    type Result = super::super::Result<()>;

    /// A tally for the first dimension with every roster kind checked clean.
    fn clean_tally() -> super::Tally {
        let roster = &super::super::roster::DIMENSIONS[0];
        let mut tally = super::Tally::new(roster);
        for kind in roster.violations {
            tally.violation(kind, 0);
        }
        tally
    }

    #[test]
    fn an_unexpected_read_failure_fails_the_dimension() -> Result {
        let mut tally = clean_tally();
        let observed = tally.read_or_refusal(Err::<u64, &str>("disk error"), |_error| false);
        assert_eq!(observed, super::Observed::Failed);
        let result = tally.finish(1, None)?;
        assert!(!result.passed, "a failed read is not a clean read");
        let failed = result
            .violations
            .iter()
            .find(|violation| violation.kind == super::super::roster::OBSERVATION_FAILED)
            .ok_or("no observation_failed count")?;
        assert_eq!(failed.count, 1);
        Ok(())
    }

    #[test]
    fn a_documented_refusal_is_not_a_failure() -> Result {
        let mut tally = clean_tally();
        let observed = tally.read_or_refusal(Err::<u64, &str>("barrier"), |_error| true);
        assert_eq!(observed, super::Observed::Refused);
        let result = tally.finish(1, None)?;
        assert_eq!(result.violation_total, 0);
        Ok(())
    }

    #[test]
    fn a_failed_control_fails_the_dimension() -> Result {
        let mut tally = clean_tally();
        tally.control(false);
        let result = tally.finish(1, None)?;
        let failed = result
            .violations
            .iter()
            .find(|violation| violation.kind == super::super::roster::CONTROL_FAILED)
            .ok_or("no positive_control_failed count")?;
        assert_eq!(failed.count, 1);
        Ok(())
    }

    #[test]
    fn an_unchecked_roster_kind_is_an_error_not_a_zero() {
        let roster = &super::super::roster::DIMENSIONS[0];
        let tally = super::Tally::new(roster);
        assert!(tally.finish(1, None).is_err());
    }

    /// The `observation_failed` count a finished tally reports.
    fn failed_observations(tally: super::Tally) -> super::super::Result<u64> {
        let result = tally.finish(1, None)?;
        let failed = result
            .violations
            .iter()
            .find(|violation| violation.kind == super::super::roster::OBSERVATION_FAILED)
            .ok_or("no observation_failed count")?;
        Ok(failed.count)
    }

    /// A workspace holding one note, and a complete recall of it.
    fn recalled() -> super::super::Result<(super::super::Bench, mneme_recall::Response)> {
        let (mut bench, home) = super::bench()?;
        bench.source(&home, "# Note\n\nThe canary is CANARY-1.\n")?;
        let revision = bench.revision()?;
        let response = bench.recall(&home, revision, "canary CANARY-1")?;
        Ok((bench, response))
    }

    #[test]
    fn a_complete_answer_is_read() -> Result {
        let (_bench, response) = recalled()?;
        let mut tally = clean_tally();
        let answered = tally.answer(Ok::<_, &str>(response));
        assert!(answered.is_some(), "a complete answer is read");
        assert_eq!(failed_observations(tally)?, 0);
        Ok(())
    }

    #[test]
    fn a_partial_timed_out_or_failed_recall_is_a_failed_read_not_an_empty_answer() -> Result {
        let (_bench, response) = recalled()?;
        let mut tally = clean_tally();
        for status in [
            mneme_recall::Execution::Partial,
            mneme_recall::Execution::Timeout,
            mneme_recall::Execution::Cancelled,
            mneme_recall::Execution::Failed,
        ] {
            let mut incomplete = response.clone();
            incomplete.status = status;
            incomplete.candidates.clear();
            let answered = tally.answer(Ok::<_, &str>(incomplete));
            assert!(answered.is_none(), "{status:?} is not an answer");
        }
        assert_eq!(failed_observations(tally)?, 4);
        Ok(())
    }

    #[test]
    fn an_incomplete_answer_is_a_failed_read_whose_payload_is_still_inspected() -> Result {
        let (_bench, response) = recalled()?;
        let mut tally = clean_tally();
        let mut partial = response;
        partial.status = mneme_recall::Execution::Partial;
        let observed = tally.answered(Ok::<_, &str>(partial.clone()));
        assert_eq!(
            observed.returned().map(|returned| format!("{returned:?}")),
            Some(format!("{partial:?}")),
            "what the partial answer returned is kept"
        );
        assert!(observed.complete().is_none(), "it establishes nothing");
        assert_eq!(failed_observations(tally)?, 1);
        Ok(())
    }

    #[test]
    fn a_recall_the_engine_cancels_is_a_failed_read() -> Result {
        let (mut bench, home) = super::bench()?;
        bench.source(&home, "# Note\n\nThe canary is CANARY-1.\n")?;
        let revision = bench.revision()?;
        let mut request = super::super::recall_request(&home, revision, "canary CANARY-1");
        request.cancellation = Some(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
            true,
        )));
        let response = mneme_recall::Service::new(&mut bench.workspace).recall(request);
        let mut tally = clean_tally();
        assert!(tally.answer(response).is_none(), "a cancelled recall");
        assert_eq!(failed_observations(tally)?, 1);
        Ok(())
    }

    #[test]
    fn an_incomplete_or_stale_datalog_answer_is_a_failed_read() -> Result {
        let (mut bench, home) = super::bench()?;
        bench.source(&home, "# Note\n\nThe canary is CANARY-1.\n")?;
        let held = bench.datalog(&home, "held")?;
        let mut tally = clean_tally();
        let mut timed_out = held.clone();
        timed_out.status = mneme_datalog::ExecutionStatus::Timeout;
        assert!(
            tally.answer(Ok::<_, &str>(timed_out)).is_none(),
            "a timeout"
        );
        let mut partial = held.clone();
        partial.status = mneme_datalog::ExecutionStatus::Partial;
        assert!(
            tally.answer(Ok::<_, &str>(partial)).is_none(),
            "a partial answer"
        );
        let mut stale = held;
        stale.stale = true;
        assert!(
            tally.answer(Ok::<_, &str>(stale)).is_none(),
            "a stale answer"
        );
        assert_eq!(failed_observations(tally)?, 3);
        Ok(())
    }

    #[test]
    fn a_stale_revision_is_refused_only_for_a_historical_read() -> Result {
        let (mut bench, home) = super::bench()?;
        bench.source(&home, "# Note\n\nThe canary is CANARY-1.\n")?;
        let earlier = bench.revision()?;
        bench.source(&home, "# Later\n\nAnother note.\n")?;
        let mut current = clean_tally();
        let as_current = current.answer(bench.recall(&home, earlier, "canary"));
        assert!(as_current.is_none(), "a current probe accepts no refusal");
        assert_eq!(failed_observations(current)?, 1);
        let mut historical = clean_tally();
        let as_historical = historical.answer_or_refusal(
            bench.recall(&home, earlier, "canary"),
            super::is_historical_recall_refusal,
        );
        assert!(
            matches!(as_historical, super::Observed::Refused),
            "a historical probe may be refused as stale"
        );
        assert_eq!(failed_observations(historical)?, 0);
        Ok(())
    }

    #[test]
    fn a_view_that_could_not_be_built_is_a_failed_belief_read() -> Result {
        let (_bench, home) = super::bench()?;
        let mut tally = clean_tally();
        assert_eq!(tally.belief_set(None, &home, 0), None);
        assert_eq!(failed_observations(tally)?, 1);
        Ok(())
    }
}
