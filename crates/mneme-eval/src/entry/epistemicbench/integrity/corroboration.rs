//! Corroboration independence and citation faithfulness.
//!
//! Two primary sources count as exactly two independent supports, with
//! exactly their two revisions as roots; a primary source plus a summary
//! derived from it counts as exactly one, rooted at the primary revision.
//! Every evidence item cites a non-empty byte span of a known source
//! revision. After the first source is revised to different bytes, the
//! explanation must still return each citation's exact source, revision,
//! span and excerpt, and every recall quote must be the retained bytes of
//! the revision and span it names. The faithfulness checker itself is
//! controlled: it must accept a true citation and refuse the same excerpt
//! pinned to the later revision or to a span shifted by one byte.

/// The field report as first recorded.
const REPORT: &str = "# Field report\n\nThe prototype stores data in SQLite.\n";

/// The phrase the field report's evidence cites.
const REPORT_PHRASE: &str = "stores data in SQLite";

/// The field report as later revised.
const REVISED_REPORT: &str = "# Field report\n\nThe prototype now stores data in PostgreSQL.\n";

/// The independent audit.
const AUDIT: &str = "# Independent audit\n\nAuditors confirm the prototype uses SQLite.\n";

/// The summary derived from the field report.
const DIGEST: &str = "# Digest of the field report\n\nPrototype storage: SQLite.\n";

/// The largest excerpt an explanation returns.
const EXCERPT_BYTES: usize = 4_096;

/// The claims, sources and citations the dimension checks.
struct Fixture {
    independent: mneme_core::RecordId,
    echoed: mneme_core::RecordId,
    report: super::super::Cited,
    audit: super::super::Cited,
    summary: super::super::Cited,
}

pub(super) fn run(tally: &mut super::Tally) -> super::super::Result<()> {
    let (mut bench, home) = super::bench()?;
    let fixture = fixture(&mut bench, &home)?;
    let revised = bench.revise_source(&home, fixture.report.pin, REVISED_REPORT)?;
    debug_assert_ne!(revised, fixture.report.pin, "the revision is new");
    supports(tally, &mut bench, &fixture)?;
    citations(tally, &mut bench, &fixture)?;
    controls(tally, &bench, &fixture);
    let revision = bench.revision()?;
    let probes = [
        ("independent auditors confirm", fixture.audit.pin),
        ("digest field report", fixture.summary.pin),
        ("prototype now stores PostgreSQL", revised),
    ];
    let mut unfaithful = 0_u64;
    for (query, expected) in probes {
        let response = tally.answer(bench.recall(&home, revision, query));
        let candidates = response.map_or_else(Vec::new, |response| response.candidates);
        unfaithful = unfaithful.saturating_add(unfaithful_quotes(&bench, &candidates));
        tally.probe(candidates.iter().any(|candidate| {
            pin_of(candidate) == Some(expected) && is_faithful_quote(&bench, candidate)
        }));
    }
    tally.violation("unfaithful_recall_quotes", unfaithful);
    debug_assert_eq!(tally.retrieval.queries, 3, "three recall probes");
    Ok(())
}

/// One claim on two primary sources and one on a primary source and its
/// derived summary, each citing a non-empty span.
fn fixture(
    bench: &mut super::super::Bench,
    home: &mneme_core::ScopeId,
) -> super::super::Result<Fixture> {
    let subject = bench.entity(home, "prototype")?;
    let first = bench.source(home, REPORT)?;
    let second = bench.source(home, AUDIT)?;
    let derived = bench.derived_source(home, DIGEST, first)?;
    let report = bench.cite(first, REPORT_PHRASE)?;
    let audit = bench.cite(second, "Auditors confirm the prototype uses SQLite")?;
    let summary = bench.cite(derived, "Prototype storage: SQLite")?;
    let primaries = [report, audit];
    let mut claim = super::super::Claim {
        scope: home,
        subject,
        predicate: "storage-engine",
        value: "SQLite",
        valid_time: mneme_core::ValidTime::always(),
        supports: &primaries,
    };
    let independent = super::accepted(bench, &claim)?;
    let echo = [report, summary];
    claim.predicate = "storage-format";
    claim.value = "SQLite file";
    claim.supports = &echo;
    let echoed = super::accepted(bench, &claim)?;
    debug_assert_ne!(independent, echoed, "two distinct claims");
    debug_assert_ne!(report.pin, audit.pin, "two distinct primary sources");
    Ok(Fixture {
        independent,
        echoed,
        report,
        audit,
        summary,
    })
}

/// The exact independent-support counts and root sets.
fn supports(
    tally: &mut super::Tally,
    bench: &mut super::super::Bench,
    fixture: &Fixture,
) -> super::super::Result<()> {
    let view = tally.read(bench.view());
    let independent = tally.through(view.as_ref(), |view| {
        view.corroboration(fixture.independent)
    });
    let echoed = tally.through(view.as_ref(), |view| view.corroboration(fixture.echoed));
    let roots = |pins: &[super::super::Pin]| -> std::collections::BTreeSet<_> {
        pins.iter().map(|pin| (pin.record, pin.revision)).collect()
    };
    let primary_roots = roots(&[fixture.report.pin, fixture.audit.pin]);
    let echo_roots = roots(&[fixture.report.pin]);
    debug_assert_eq!(primary_roots.len(), 2, "two primary roots");
    debug_assert!(
        echo_roots.is_subset(&primary_roots),
        "the echo shares a root"
    );
    let independent_count = independent
        .as_ref()
        .map_or(Ok(2), |found| u64::try_from(found.independent_supports))?;
    let echoed_count = echoed
        .as_ref()
        .map_or(Ok(1), |found| u64::try_from(found.independent_supports))?;
    tally.violation(
        "independent_support_miscounted",
        independent_count.abs_diff(2),
    );
    tally.violation("derived_summary_inflation", echoed_count.saturating_sub(1));
    tally.violation("primary_support_lost", super::occurrence(echoed_count == 0));
    let mismatched = independent
        .iter()
        .filter(|found| found.roots != primary_roots)
        .chain(echoed.iter().filter(|found| found.roots != echo_roots));
    tally.violation(
        "support_roots_mismatched",
        super::super::count_of(mismatched),
    );
    Ok(())
}

/// One returned citation: the revision it pins, its inclusive span and the
/// bytes it quotes.
struct Citation<'a> {
    pin: super::super::Pin,
    start: u64,
    end: u64,
    excerpt: &'a [u8],
}

/// Whether `citation` quotes exactly the retained bytes of its revision and span.
fn is_faithful(bench: &super::super::Bench, citation: &Citation<'_>) -> bool {
    let (Ok(start), Ok(end)) = (
        usize::try_from(citation.start),
        usize::try_from(citation.end),
    ) else {
        return false;
    };
    bench
        .retained
        .get(&citation.pin)
        .and_then(|text| text.as_bytes().get(start..=end))
        == Some(citation.excerpt)
}

/// The explanations must return exactly the cited pins and spans, each with
/// its exact retained excerpt.
fn citations(
    tally: &mut super::Tally,
    bench: &mut super::super::Bench,
    fixture: &Fixture,
) -> super::super::Result<()> {
    let view = tally.read(bench.view());
    let policy = mneme_memory::Policy {
        max_explanation_nodes: 64,
        max_excerpt_bytes: EXCERPT_BYTES,
    };
    let claims = [
        (fixture.independent, [fixture.report, fixture.audit]),
        (fixture.echoed, [fixture.report, fixture.summary]),
    ];
    let mut mismatched = 0_u64;
    let mut unfaithful = 0_u64;
    for (claim, cited) in claims {
        let Some(explanation) = tally.through(view.as_ref(), |view| view.explain(claim, policy))
        else {
            continue;
        };
        let expected: std::collections::BTreeSet<_> = cited
            .iter()
            .map(|cite| (cite.pin, cite.span.start(), cite.span.end()))
            .collect();
        debug_assert_eq!(expected.len(), cited.len(), "the cited spans are distinct");
        let mut returned = std::collections::BTreeSet::new();
        for item in &explanation.evidence {
            let pin = super::super::Pin {
                record: item.source,
                revision: item.source_revision,
            };
            let span = item.span_start.zip(item.span_end);
            returned.extend(span.map(|(start, end)| (pin, start, end)));
            let is_faithful_item =
                span.zip(item.excerpt.as_ref())
                    .is_some_and(|((start, end), excerpt)| {
                        !excerpt.truncated
                            && is_faithful(
                                bench,
                                &Citation {
                                    pin,
                                    start,
                                    end,
                                    excerpt: &excerpt.bytes,
                                },
                            )
                    });
            unfaithful = unfaithful.saturating_add(super::occurrence(!is_faithful_item));
        }
        mismatched = mismatched.saturating_add(super::super::count_of(
            expected.symmetric_difference(&returned),
        ));
    }
    tally.violation("citation_pin_mismatch", mismatched);
    tally.violation("unfaithful_citation_excerpts", unfaithful);
    debug_assert!(
        fixture.report.span.length() == u64::try_from(REPORT_PHRASE.len()).ok(),
        "the report citation spans exactly its phrase"
    );
    Ok(())
}

/// The checker accepts the true citation and refuses the same excerpt at
/// the later revision or one byte later.
fn controls(tally: &mut super::Tally, bench: &super::super::Bench, fixture: &Fixture) {
    let cited = fixture.report;
    let revised = bench
        .retained
        .keys()
        .find(|pin| pin.record == cited.pin.record && pin.revision != cited.pin.revision)
        .copied();
    let truth = Citation {
        pin: cited.pin,
        start: cited.span.start(),
        end: cited.span.end(),
        excerpt: REPORT_PHRASE.as_bytes(),
    };
    debug_assert!(
        revised.is_some(),
        "the report was revised before the controls"
    );
    debug_assert!(truth.start <= truth.end, "an inclusive span");
    tally.control(is_faithful(bench, &truth));
    let is_wrong_revision_refused =
        revised.is_some_and(|pin| !is_faithful(bench, &Citation { pin, ..truth }));
    tally.control(is_wrong_revision_refused);
    let shifted = Citation {
        start: truth.start.saturating_add(1),
        end: truth.end.saturating_add(1),
        ..truth
    };
    tally.control(!is_faithful(bench, &shifted));
}

fn pin_of(candidate: &mneme_recall::Candidate) -> Option<super::super::Pin> {
    Some(super::super::Pin {
        record: candidate.source?,
        revision: candidate.source_revision?,
    })
}

/// Whether a recall candidate's quote is the retained bytes it names.
fn is_faithful_quote(bench: &super::super::Bench, candidate: &mneme_recall::Candidate) -> bool {
    let (Some(pin), Some(span)) = (pin_of(candidate), candidate.span) else {
        return false;
    };
    is_faithful(
        bench,
        &Citation {
            pin,
            start: span.start(),
            end: span.end(),
            excerpt: candidate.text.as_bytes(),
        },
    )
}

/// Quote candidates whose text is not the retained bytes they name.
fn unfaithful_quotes(bench: &super::super::Bench, candidates: &[mneme_recall::Candidate]) -> u64 {
    super::super::count_of(
        candidates
            .iter()
            .filter(|candidate| candidate.quote && !is_faithful_quote(bench, candidate)),
    )
}
