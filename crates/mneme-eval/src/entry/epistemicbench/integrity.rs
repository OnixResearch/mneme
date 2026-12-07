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
//! for that read (an erasure barrier, a stale revision, an unknown
//! predicate), or fails. A failed read is never a clean read: it is counted
//! as [`super::roster::OBSERVATION_FAILED`], and a control whose known answer
//! was not observed is counted as [`super::roster::CONTROL_FAILED`], so a
//! regression that breaks a read path fails its dimension instead of
//! improving it.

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
    /// The engine refused the read in the way it documents for it.
    Refused,
    /// The read failed some other way; it was counted as a failed observation.
    Failed,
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
        if let Observed::Read(value) = self.read_or_refusal(result, |_error| false) {
            Some(value)
        } else {
            None
        }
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

fn belief_view(scope: &mneme_core::ScopeId, at: i64) -> mneme_memory::BeliefView {
    mneme_memory::BeliefView {
        scope: scope.clone(),
        at: mneme_core::Timestamp::from_nanos(at),
        include_hypothetical: false,
        include_disputed: false,
    }
}

/// The identities of the beliefs at `at` in `scope`.
fn belief_set(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    at: i64,
) -> super::Result<std::collections::BTreeSet<mneme_core::RecordId>> {
    let beliefs = view.current_beliefs(&belief_view(scope, at))?;
    Ok(beliefs
        .iter()
        .map(|belief| belief.record.record_id)
        .collect())
}

/// Beliefs at `at` in `scope` whose value is `value`.
fn believed(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    at: i64,
    value: &str,
) -> super::Result<u64> {
    let wanted = mneme_core::Value::string(value);
    let beliefs = view.current_beliefs(&belief_view(scope, at))?;
    Ok(super::count_of(
        beliefs.iter().filter(|belief| belief.value == wanted),
    ))
}

/// Recall refused because the asked revision is no longer current or the
/// erasure barrier advanced: the documented barrier refusals.
fn is_recall_barrier(error: &mneme_recall::QueryError) -> bool {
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
}
