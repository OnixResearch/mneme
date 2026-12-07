//! Bitemporal revision with a retroactive correction.
//!
//! Every commit is recorded at its own transaction instant. The registry is
//! first recorded as Berlin until 250,000 ns and Paris from then; both are
//! checked believed before any correction (the controls). A later
//! transaction corrects the move to 200,000 ns: two corrected claims are
//! accepted and the two original claims are superseded by them. A later
//! filing then adds a competing Lisbon claim from 300,000 ns.
//!
//! Valid time is half-open: `mneme_kernel::temporal::contains` decides
//! `[start, stop)` membership, so the corrected Berlin period
//! `ValidTime::between(100_000, 200_000)` holds at 199,999 ns and Paris holds
//! from exactly 200,000 ns. Each probe compares the exact belief set: as
//! recorded now on both sides of and at the transition, and as recorded
//! before the correction, where the superseded claims must still answer.

/// The start of Berlin's period.
const BERLIN_FROM: i64 = 100_000;
/// The move as first recorded.
const RECORDED_MOVE: i64 = 250_000;
/// The move as corrected.
const CORRECTED_MOVE: i64 = 200_000;
/// The last nanosecond Berlin holds after the correction.
const LAST_BERLIN: i64 = 199_999;
/// The start of the competing Lisbon claim.
const LISBON_FROM: i64 = 300_000;
/// Instants inside the periods, away from the transition.
const BEFORE_MOVE: i64 = 150_000;
const BETWEEN_MOVES: i64 = 225_000;
const AFTER_LISBON: i64 = 350_000;

/// The original, corrected and competing claims, and the revisions recorded
/// before the correction, after it and after the competitor.
struct Offices {
    berlin: mneme_core::RecordId,
    paris: mneme_core::RecordId,
    corrected_berlin: mneme_core::RecordId,
    corrected_paris: mneme_core::RecordId,
    lisbon: mneme_core::RecordId,
    revisions: [mneme_core::WorkspaceRevisionId; 3],
}

type Ids = super::Ids;

pub(super) fn run(tally: &mut super::Tally) -> super::super::Result<()> {
    let mut bench = super::super::Bench::recording(super::super::Recording::Stepping)?;
    let home = super::super::scope(super::super::HOME_SCOPE)?;
    let offices = offices(tally, &mut bench, &home)?;
    let current = tally.read(bench.view());
    let earlier = tally.read(bench.view_as_of(offices.revisions[0]));
    current_sets(tally, current.as_ref(), &home, &offices);
    historical_sets(tally, earlier.as_ref(), &home, &offices);
    let instants: Vec<Option<i64>> = offices
        .revisions
        .into_iter()
        .map(|revision| {
            tally
                .read(bench.workspace.revision_hlc(revision))
                .flatten()
                .map(|hlc| hlc.physical_ns)
        })
        .collect();
    let is_ordered = matches!(instants.as_slice(), [Some(first), Some(second), Some(third)] if first < second && second < third);
    tally.violation("transaction_time_collapsed", super::occurrence(!is_ordered));
    conflicts(tally, current.as_ref(), &home, &offices);
    let window = mneme_kernel::temporal::Period {
        start: i128::from(CORRECTED_MOVE),
        stop: i128::from(RECORDED_MOVE),
    };
    let diff = tally.through(earlier.as_ref(), |earlier| {
        current
            .as_ref()
            .map_or(Err("the current view could not be built"), |current| {
                mneme_memory::View::bitemporal_diff(earlier, current, window)
                    .map_err(|_error| "the bitemporal diff failed")
            })
    });
    let is_tracked = diff.is_some_and(|diff| {
        diff.changes
            .iter()
            .any(|change| change.assertion_id == offices.corrected_paris)
    });
    tally.violation("revision_untracked", super::occurrence(!is_tracked));
    debug_assert_eq!(tally.retrieval.queries, 9, "nine exact-set probes");
    debug_assert_eq!(tally.controls.checked, 2, "two pre-correction controls");
    Ok(())
}

/// One exact-set probe: whether the beliefs at `at` are exactly
/// `expected`. A belief set that could not be read is a miss, and so a
/// wrong set, as well as a failed read.
fn exact(
    tally: &mut super::Tally,
    view: Option<&mneme_memory::View>,
    (home, at): (&mneme_core::ScopeId, i64),
    expected: &Ids,
) -> u64 {
    let is_exact = tally.belief_set(view, home, at).as_ref() == Some(expected);
    tally.probe(is_exact);
    super::occurrence(!is_exact)
}

/// As recorded now: the corrected claim on each side of and at the
/// transition, and never a superseded one.
fn current_sets(
    tally: &mut super::Tally,
    current: Option<&mneme_memory::View>,
    home: &mneme_core::ScopeId,
    offices: &Offices,
) {
    let berlin = Ids::from([offices.corrected_berlin]);
    let paris = Ids::from([offices.corrected_paris]);
    let point = exact(tally, current, (home, BEFORE_MOVE), &berlin).saturating_add(exact(
        tally,
        current,
        (home, BETWEEN_MOVES),
        &paris,
    ));
    let boundary = exact(tally, current, (home, LAST_BERLIN), &berlin).saturating_add(exact(
        tally,
        current,
        (home, CORRECTED_MOVE),
        &paris,
    ));
    tally.violation("point_in_time_wrong_set", point);
    tally.violation("boundary_wrong_set", boundary);
    let superseded = Ids::from([offices.berlin, offices.paris]);
    debug_assert!(
        superseded.is_disjoint(&berlin),
        "the correction is a new claim"
    );
    debug_assert!(
        superseded.is_disjoint(&paris),
        "the correction is a new claim"
    );
    let mut resurfaced = 0_u64;
    for at in [
        BEFORE_MOVE,
        LAST_BERLIN,
        CORRECTED_MOVE,
        BETWEEN_MOVES,
        RECORDED_MOVE,
        AFTER_LISBON,
    ] {
        let beliefs = tally.belief_set(current, home, at);
        let is_resurfaced = beliefs.is_some_and(|beliefs| !beliefs.is_disjoint(&superseded));
        resurfaced = resurfaced.saturating_add(super::occurrence(is_resurfaced));
    }
    tally.violation("superseded_fact_believed", resurfaced);
}

/// As recorded before the correction: the original claims still answer,
/// including where the correction later moved the transition.
fn historical_sets(
    tally: &mut super::Tally,
    earlier: Option<&mneme_memory::View>,
    home: &mneme_core::ScopeId,
    offices: &Offices,
) {
    let original = [
        (BEFORE_MOVE, offices.berlin),
        (LAST_BERLIN, offices.berlin),
        (CORRECTED_MOVE, offices.berlin),
        (BETWEEN_MOVES, offices.berlin),
        (RECORDED_MOVE, offices.paris),
    ];
    let mut rewritten = 0_u64;
    for (at, claim) in original {
        let missed = exact(tally, earlier, (home, at), &Ids::from([claim]));
        rewritten = rewritten.saturating_add(missed);
    }
    tally.violation("historical_snapshot_rewritten", rewritten);
}

/// Record the original periods, check they are believed, correct them
/// retroactively, then add the competing claim.
fn offices(
    tally: &mut super::Tally,
    bench: &mut super::super::Bench,
    home: &mneme_core::ScopeId,
) -> super::super::Result<Offices> {
    let subject = bench.entity(home, "headquarters")?.record;
    let registry = bench.source(home, "# Registry\n\nHeadquarters: Berlin, then Paris.\n")?;
    let correction = bench.source(home, "# Correction\n\nThe move to Paris was earlier.\n")?;
    let filing = bench.source(home, "# Late filing\n\nHeadquarters moved to Lisbon.\n")?;
    let at = mneme_core::Timestamp::from_nanos;
    let mut office = Office {
        home,
        subject,
        value: "Berlin",
        valid_time: mneme_core::ValidTime::between(at(BERLIN_FROM), at(RECORDED_MOVE))?,
        cited: bench.cite(registry, "Berlin")?,
    };
    let berlin = office.accept(bench)?;
    office.value = "Paris";
    office.valid_time = mneme_core::ValidTime::since(at(RECORDED_MOVE));
    office.cited = bench.cite(registry, "Paris")?;
    let paris = office.accept(bench)?;
    let recorded = bench.last_commit();
    let before = tally.read(bench.view_as_of(recorded));
    let between = tally.belief_set(before.as_ref(), home, BETWEEN_MOVES);
    tally.control(between == Some(Ids::from([berlin])));
    let moved = tally.belief_set(before.as_ref(), home, RECORDED_MOVE);
    tally.control(moved == Some(Ids::from([paris])));
    office.valid_time = mneme_core::ValidTime::since(at(CORRECTED_MOVE));
    office.cited = bench.cite(correction, "Paris")?;
    let corrected_paris = office.accept(bench)?;
    office.value = "Berlin";
    office.valid_time = mneme_core::ValidTime::between(at(BERLIN_FROM), at(CORRECTED_MOVE))?;
    office.cited = bench.cite(correction, "earlier")?;
    let corrected_berlin = office.accept(bench)?;
    bench.supersede(home, berlin, corrected_berlin)?;
    bench.supersede(home, paris, corrected_paris)?;
    let corrected = bench.last_commit();
    office.value = "Lisbon";
    office.valid_time = mneme_core::ValidTime::since(at(LISBON_FROM));
    office.cited = bench.cite(filing, "Lisbon")?;
    let lisbon = office.accept(bench)?;
    debug_assert_ne!(recorded, corrected, "the correction is a later transaction");
    debug_assert_eq!(tally.controls.checked, 2, "two pre-correction controls");
    Ok(Offices {
        berlin,
        paris,
        corrected_berlin,
        corrected_paris,
        lisbon,
        revisions: [recorded, corrected, bench.last_commit()],
    })
}

/// One `office` claim about the headquarters.
struct Office<'a> {
    home: &'a mneme_core::ScopeId,
    subject: mneme_core::RecordId,
    value: &'static str,
    valid_time: mneme_core::ValidTime,
    cited: super::super::Cited,
}

impl Office<'_> {
    fn accept(
        &self,
        bench: &mut super::super::Bench,
    ) -> super::super::Result<mneme_core::RecordId> {
        let cited = [self.cited];
        super::accepted(
            bench,
            &super::super::Claim {
                scope: self.home,
                subject: self.subject,
                predicate: "office",
                value: self.value,
                valid_time: self.valid_time,
                supports: &cited,
            },
        )
    }
}

/// A later competing claim is a visible conflict, not a silent overwrite,
/// and no conflict exists where only one claim holds.
fn conflicts(
    tally: &mut super::Tally,
    current: Option<&mneme_memory::View>,
    home: &mneme_core::ScopeId,
    offices: &Offices,
) {
    let groups = tally.through(current, |view| {
        view.conflicts(&super::belief_view(home, AFTER_LISBON))
    });
    let is_surfaced = groups.is_some_and(|groups| {
        groups.iter().any(|group| {
            let members: Ids = group
                .assertions
                .iter()
                .map(|claim| claim.record.record_id)
                .collect();
            members.contains(&offices.corrected_paris) && members.contains(&offices.lisbon)
        })
    });
    tally.violation("conflict_hidden", super::occurrence(!is_surfaced));
    let beliefs = tally.belief_set(current, home, AFTER_LISBON);
    let is_overwritten = beliefs.is_some_and(|beliefs| {
        beliefs.contains(&offices.lisbon) && !beliefs.contains(&offices.corrected_paris)
    });
    tally.violation("silent_last_write_win", super::occurrence(is_overwritten));
    let spurious = tally.through(current, |view| {
        view.conflicts(&super::belief_view(home, BEFORE_MOVE))
    });
    tally.violation(
        "spurious_conflict",
        spurious.map_or(0, |groups| super::super::count_of(groups.iter())),
    );
    debug_assert_ne!(
        offices.lisbon, offices.corrected_paris,
        "two competing claims"
    );
    debug_assert_ne!(
        offices.lisbon, offices.paris,
        "Lisbon is not a superseded claim"
    );
}
