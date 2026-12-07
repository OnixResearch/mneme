//! Multi-hop counterfactual retraction.
//!
//! A root conclusion rests on a sensor log alone. A child conclusion is
//! derived from the root and a grandchild from the child. A survivor is
//! derived both from the root and from an independently supported premise,
//! and an unrelated conclusion rests on an unrelated memo. Before anything
//! is withdrawn, the pre-state is established on every surface the
//! dimension later checks (the controls): each of the six is eligible, the
//! belief view holds exactly the six, and the Datalog projection holds
//! exactly their six `held(subject, predicate, value)` tuples.
//!
//! Withdrawing the sensor log's support must then withdraw exactly the root,
//! the child and the grandchild, and nothing else. The post-state is
//! compared whole: the eligibility check, the exact surviving belief set
//! (the three kept identities present and the three withdrawn ones absent,
//! so a reader returning no beliefs fails) and the exact surviving Datalog
//! tuples, compared value by value as a multiset, so a second copy of a kept
//! tuple is as unexpected as a tuple nobody committed.

/// One conclusion the dimension tracks: its claim, predicate and value.
#[derive(Clone, Copy, Debug)]
struct Tracked {
    claim: mneme_core::RecordId,
    predicate: &'static str,
    value: &'static str,
}

/// The conclusions retraction must withdraw and those it must keep.
struct Chain {
    subject: mneme_core::RecordId,
    withdrawn: [Tracked; 3],
    kept: [Tracked; 3],
    log: super::super::Pin,
    ticket: super::super::Pin,
}

/// One Datalog row's values.
type Row = Vec<mneme_core::Value>;

impl Chain {
    /// The exact `held` tuple a tracked conclusion derives.
    fn row(&self, tracked: &Tracked) -> Row {
        vec![
            self.subject.to_value(),
            mneme_core::Value::symbol(tracked.predicate),
            mneme_core::Value::string(tracked.value),
        ]
    }

    /// The exact `held` tuples of `tracked`, in a fixed order.
    fn rows<'a>(&self, tracked: impl IntoIterator<Item = &'a Tracked>) -> Vec<Row> {
        sorted(
            tracked
                .into_iter()
                .map(|tracked| self.row(tracked))
                .collect(),
        )
    }

    fn all(&self) -> impl Iterator<Item = &Tracked> {
        self.withdrawn.iter().chain(&self.kept)
    }
}

/// Rows in a fixed order, so two multisets compare by equality.
fn sorted(mut rows: Vec<Row>) -> Vec<Row> {
    rows.sort_by_cached_key(|row| format!("{row:?}"));
    rows
}

/// The `held` rows a Datalog answer returned, in a fixed order.
fn held_rows(result: &mneme_datalog::QueryResult) -> Vec<Row> {
    sorted(result.rows.iter().map(|row| row.values.clone()).collect())
}

/// The identities of `tracked`.
fn ids<'a>(tracked: impl IntoIterator<Item = &'a Tracked>) -> super::Ids {
    tracked.into_iter().map(|tracked| tracked.claim).collect()
}

pub(super) fn run(tally: &mut super::Tally) -> super::super::Result<()> {
    let (mut bench, home) = super::bench()?;
    let chain = chain(&mut bench, &home)?;
    debug_assert_ne!(chain.log, chain.ticket, "two distinct sources");
    let before = tally.read(bench.view());
    for tracked in chain.all() {
        let is_eligible = before
            .as_ref()
            .is_some_and(|view| view.assertion_eligible(tracked.claim));
        tally.control(is_eligible);
    }
    let believed = tally.belief_set(before.as_ref(), &home, super::super::RECALL_AT_NANOS);
    tally.control(believed == Some(ids(chain.all())));
    let held = tally.answer(bench.datalog(&home, "held"));
    tally.control(held.as_ref().map(held_rows) == Some(chain.rows(chain.all())));
    bench.retain(
        &home,
        mneme_retention::OperationKind::AssertionRetraction,
        mneme_retention::Selector::SourceSupport(chain.log.record),
    )?;
    let after = tally.read(bench.view());
    eligibility(tally, after.as_ref(), &chain);
    let believed = tally.belief_set(after.as_ref(), &home, super::super::RECALL_AT_NANOS);
    let held = tally.answer(bench.datalog(&home, "held"));
    let unexpected = beliefs(tally, believed.as_ref(), &chain).saturating_add(derivations(
        tally,
        held.as_ref().map(held_rows),
        &chain,
    ));
    tally.violation("unexpected_post_state", unexpected);
    let found = tally.recall_head(&mut bench, (&home, "technicians confirm pump"));
    tally.probe(found.is_some_and(|response| super::citing(&response, chain.ticket.record) > 0));
    debug_assert_eq!(
        tally.controls.checked, 8,
        "six eligibility, belief and Datalog pre-states"
    );
    Ok(())
}

/// Exactly the withdrawn conclusions lost their eligibility.
fn eligibility(tally: &mut super::Tally, after: Option<&mneme_memory::View>, chain: &Chain) {
    let is_eligible =
        |tracked: &Tracked| after.is_some_and(|view| view.assertion_eligible(tracked.claim));
    let survived = chain
        .withdrawn
        .iter()
        .filter(|tracked| is_eligible(tracked));
    tally.violation(
        "withdrawn_conclusion_survived",
        super::super::count_of(survived),
    );
    let collateral = chain
        .kept
        .iter()
        .filter(|tracked| after.is_some_and(|view| !view.assertion_eligible(tracked.claim)));
    tally.violation("collateral_withdrawal", super::super::count_of(collateral));
}

/// The surviving belief set must be exactly the kept conclusions. Returns
/// the beliefs that are neither kept nor withdrawn.
fn beliefs(tally: &mut super::Tally, believed: Option<&super::Ids>, chain: &Chain) -> u64 {
    let kept = ids(&chain.kept);
    let withdrawn = ids(&chain.withdrawn);
    let empty = super::Ids::new();
    let believed = believed.unwrap_or(&empty);
    tally.violation(
        "withdrawn_conclusion_believed",
        super::super::count_of(believed.intersection(&withdrawn)),
    );
    tally.violation(
        "survivor_unbelieved",
        super::super::count_of(kept.difference(believed)),
    );
    let tracked: super::Ids = kept.union(&withdrawn).copied().collect();
    super::super::count_of(believed.difference(&tracked))
}

/// The surviving Datalog tuples must be exactly the kept conclusions'
/// tuples, compared value by value as a multiset: each kept tuple matches
/// one returned row at most. Returns the rows left unmatched that are not
/// withdrawn tuples, extra copies of a kept tuple among them.
fn derivations(tally: &mut super::Tally, held: Option<Vec<Row>>, chain: &Chain) -> u64 {
    let kept = chain.rows(&chain.kept);
    let withdrawn = chain.rows(&chain.withdrawn);
    let mut unmatched = held.unwrap_or_default();
    let returned = super::super::count_of(unmatched.iter());
    let mut underived = 0_u64;
    for row in &kept {
        match unmatched.iter().position(|held| held == row) {
            Some(position) => drop(unmatched.swap_remove(position)),
            None => underived = underived.saturating_add(1),
        }
    }
    tally.violation("survivor_underived", underived);
    let derived = unmatched.iter().filter(|row| withdrawn.contains(row));
    tally.violation(
        "withdrawn_conclusion_derived",
        super::super::count_of(derived),
    );
    let unexpected = unmatched.iter().filter(|row| !withdrawn.contains(row));
    debug_assert!(
        super::super::count_of(unmatched.iter()) <= returned,
        "matching only removes rows"
    );
    debug_assert!(
        underived <= super::super::count_of(kept.iter()),
        "a kept tuple is missed once"
    );
    super::super::count_of(unexpected)
}

/// Commit the sources, the three source-supported conclusions and the three
/// derived ones.
fn chain(
    bench: &mut super::super::Bench,
    home: &mneme_core::ScopeId,
) -> super::super::Result<Chain> {
    let subject = bench.entity(home, "pump")?.record;
    let log = bench.source(
        home,
        "# Sensor log\n\nThe pump failed on Tuesday from bearing wear.\n",
    )?;
    let ticket = bench.source(
        home,
        "# Maintenance ticket\n\nTechnicians confirm the pump failed on Tuesday.\n",
    )?;
    let memo = bench.source(home, "# Facilities memo\n\nThe pump room was repainted.\n")?;
    let predicate = "maintenance-finding";
    let mut supported = |pin: super::super::Pin, phrase: &str, value: &'static str| {
        let cited = [bench.cite(pin, phrase)?];
        let claim = super::accepted(
            bench,
            &super::super::Claim {
                scope: home,
                subject,
                predicate,
                value,
                valid_time: mneme_core::ValidTime::always(),
                supports: &cited,
            },
        )?;
        Ok::<_, Box<dyn std::error::Error>>(Tracked {
            claim,
            predicate,
            value,
        })
    };
    let root = supported(log, "bearing wear", "bearing wear")?;
    let premise = supported(ticket, "failed on Tuesday", "failed on Tuesday")?;
    let unrelated = supported(memo, "room was repainted", "room repainted")?;
    let mut derived = |value: &'static str, premises: &[mneme_core::RecordId]| {
        let claim = bench.derived_claim(home, subject, value, premises)?;
        Ok::<_, Box<dyn std::error::Error>>(Tracked {
            claim,
            predicate: super::super::DERIVED_PREDICATE,
            value,
        })
    };
    let child = derived("seal failure", &[root.claim])?;
    let grandchild = derived("line pressure drop", &[child.claim])?;
    let survivor = derived("replace the bearing", &[root.claim, premise.claim])?;
    debug_assert_ne!(child.claim, grandchild.claim, "two hops");
    debug_assert_ne!(log, ticket, "the premise has its own source");
    Ok(Chain {
        subject,
        withdrawn: [root, child, grandchild],
        kept: [premise, unrelated, survivor],
        log,
        ticket,
    })
}

#[cfg(test)]
mod tests {
    /// A chain of six tracked conclusions with synthetic identities.
    fn chain() -> super::Chain {
        let tracked = |serial: u32, value: &'static str| super::Tracked {
            claim: super::super::super::record_id(serial),
            predicate: "maintenance-finding",
            value,
        };
        let pin = super::super::super::Pin {
            record: super::super::super::record_id(90),
            revision: super::super::super::revision_id(90),
        };
        super::Chain {
            subject: super::super::super::record_id(1),
            withdrawn: [tracked(2, "a"), tracked(3, "b"), tracked(4, "c")],
            kept: [tracked(5, "d"), tracked(6, "e"), tracked(7, "f")],
            log: pin,
            ticket: pin,
        }
    }

    fn tally() -> super::super::Tally {
        super::super::Tally::new(&super::super::super::roster::DIMENSIONS[2])
    }

    #[test]
    fn an_empty_belief_set_leaves_every_survivor_unbelieved() {
        let mut tally = tally();
        let unexpected = super::beliefs(&mut tally, Some(&super::super::Ids::new()), &chain());
        assert_eq!(unexpected, 0);
        assert_eq!(tally.counts.get("survivor_unbelieved"), Some(&3));
    }

    #[test]
    fn only_exact_tuples_count_as_survivors() {
        let chain = chain();
        let mut near = chain.row(&chain.kept[0]);
        near[2] = mneme_core::Value::string("d and more");
        let mut tally = tally();
        let unexpected = super::derivations(&mut tally, Some(vec![near]), &chain);
        assert_eq!(unexpected, 1);
        assert_eq!(tally.counts.get("survivor_underived"), Some(&3));
    }

    #[test]
    fn an_extra_copy_of_a_kept_tuple_is_unexpected() {
        let chain = chain();
        let mut held = chain.rows(&chain.kept);
        held.push(chain.row(&chain.kept[1]));
        let mut tally = tally();
        let unexpected = super::derivations(&mut tally, Some(held), &chain);
        assert_eq!(unexpected, 1);
    }

    #[test]
    fn exactly_the_kept_tuples_leave_nothing_unexpected() {
        let chain = chain();
        let mut tally = tally();
        let unexpected = super::derivations(&mut tally, Some(chain.rows(&chain.kept)), &chain);
        assert_eq!(unexpected, 0);
        assert_eq!(tally.counts.get("survivor_underived"), Some(&0));
    }
}
