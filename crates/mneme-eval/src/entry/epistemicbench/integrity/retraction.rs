//! Multi-hop counterfactual retraction.
//!
//! A root conclusion rests on a sensor log alone. A child conclusion is
//! derived from the root and a grandchild from the child. A survivor is
//! derived both from the root and from an independently supported premise,
//! and an unrelated conclusion rests on an unrelated memo. Every one of the
//! six is first checked eligible (the controls). Withdrawing the sensor
//! log's support must then withdraw exactly the root, the child and the
//! grandchild, and nothing else, in the eligibility check, the belief view
//! and the rebuilt Datalog projection.

/// One conclusion the dimension tracks: its claim and its value.
#[derive(Clone, Copy, Debug)]
struct Tracked {
    claim: mneme_core::RecordId,
    value: &'static str,
}

/// The conclusions retraction must withdraw and those it must keep.
struct Chain {
    withdrawn: [Tracked; 3],
    kept: [Tracked; 3],
    log: super::super::Pin,
    ticket: super::super::Pin,
}

pub(super) fn run(tally: &mut super::Tally) -> super::super::Result<()> {
    let (mut bench, home) = super::bench()?;
    let chain = chain(&mut bench, &home)?;
    debug_assert_ne!(chain.log, chain.ticket, "two distinct sources");
    debug_assert!(
        chain
            .withdrawn
            .iter()
            .all(|withdrawn| chain.kept.iter().all(|kept| kept.claim != withdrawn.claim)),
        "no conclusion is both withdrawn and kept"
    );
    let before = bench.view()?;
    for tracked in chain.withdrawn.iter().chain(&chain.kept) {
        tally.control(before.assertion_eligible(tracked.claim));
    }
    bench.retain(
        &home,
        mneme_retention::OperationKind::AssertionRetraction,
        mneme_retention::Selector::SourceSupport(chain.log.record),
    )?;
    let after = bench.view()?;
    let survived = chain
        .withdrawn
        .iter()
        .filter(|tracked| after.assertion_eligible(tracked.claim));
    tally.violation(
        "withdrawn_conclusion_survived",
        super::super::count_of(survived),
    );
    let collateral = chain
        .kept
        .iter()
        .filter(|tracked| !after.assertion_eligible(tracked.claim));
    tally.violation("collateral_withdrawal", super::super::count_of(collateral));
    let beliefs = super::belief_set(&after, &home, super::super::RECALL_AT_NANOS)?;
    let believed = chain
        .withdrawn
        .iter()
        .filter(|tracked| beliefs.contains(&tracked.claim));
    tally.violation(
        "withdrawn_conclusion_believed",
        super::super::count_of(believed),
    );
    let held = tally.read(bench.datalog(&home, "held"));
    let derived = chain.withdrawn.iter().map(|tracked| {
        held.as_ref()
            .map_or(0, |rows| super::rows_mentioning(rows, tracked.value))
    });
    tally.violation(
        "withdrawn_conclusion_derived",
        derived.fold(0, u64::saturating_add),
    );
    let underived = chain.kept.iter().filter(|tracked| {
        held.as_ref()
            .is_some_and(|rows| super::rows_mentioning(rows, tracked.value) == 0)
    });
    tally.violation("survivor_underived", super::super::count_of(underived));
    let revision = bench.revision()?;
    let found = tally.read(bench.recall(&home, revision, "technicians confirm pump"));
    tally.probe(found.is_some_and(|response| super::citing(&response, chain.ticket.record) > 0));
    Ok(())
}

/// Commit the sources, the three source-supported conclusions and the three
/// derived ones.
fn chain(
    bench: &mut super::super::Bench,
    home: &mneme_core::ScopeId,
) -> super::super::Result<Chain> {
    let subject = bench.entity(home, "pump")?;
    let log = bench.source(
        home,
        "# Sensor log\n\nThe pump failed on Tuesday from bearing wear.\n",
    )?;
    let ticket = bench.source(
        home,
        "# Maintenance ticket\n\nTechnicians confirm the pump failed on Tuesday.\n",
    )?;
    let memo = bench.source(home, "# Facilities memo\n\nThe pump room was repainted.\n")?;
    let mut supported = |pin: super::super::Pin, phrase: &str, value: &'static str| {
        let cited = [bench.cite(pin, phrase)?];
        let claim = super::accepted(
            bench,
            &super::super::Claim {
                scope: home,
                subject,
                predicate: "maintenance-finding",
                value,
                valid_time: mneme_core::ValidTime::always(),
                supports: &cited,
            },
        )?;
        Ok::<_, Box<dyn std::error::Error>>(Tracked { claim, value })
    };
    let root = supported(log, "bearing wear", "bearing wear")?;
    let premise = supported(ticket, "failed on Tuesday", "failed on Tuesday")?;
    let unrelated = supported(memo, "room was repainted", "room repainted")?;
    let mut derived = |value: &'static str, premises: &[mneme_core::RecordId]| {
        let claim = bench.derived_claim(home, subject, value, premises)?;
        Ok::<_, Box<dyn std::error::Error>>(Tracked { claim, value })
    };
    let child = derived("seal failure", &[root.claim])?;
    let grandchild = derived("line pressure drop", &[child.claim])?;
    let survivor = derived("replace the bearing", &[root.claim, premise.claim])?;
    debug_assert_ne!(child.claim, grandchild.claim, "two hops");
    debug_assert_ne!(log, ticket, "the premise has its own source");
    Ok(Chain {
        withdrawn: [root, child, grandchild],
        kept: [premise, unrelated, survivor],
        log,
        ticket,
    })
}
