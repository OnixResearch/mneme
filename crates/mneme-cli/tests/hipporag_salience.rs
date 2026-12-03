//! Integration tests for snapshot-pure ACT-R/FSRS salience (`RankingPolicy::SalienceActR`)
//! and calibrated Conformal Risk Control `abstention_signal` on `WorkspaceBundle`.
#![allow(clippy::expect_used, clippy::unwrap_used)] // Test fixtures fail by panic at the fixture boundary, never in production code.

const ACTOR: &str = "salience-test";
const DAY_NANOS: i64 = 86_400_000_000_000;
const BASE_EPOCH_NANOS: i64 = 1_760_000_000_000_000_000;
/// Exact claim count of the priming scenario: 5 foundational + 10 moderate + 85 notes.
const PRIMING_CLAIM_COUNT: usize = 100;

struct StepClock {
    now_nanos: std::sync::Arc<std::sync::atomic::AtomicI64>,
}

impl mneme_store::Clock for StepClock {
    fn now(&self) -> mneme_core::Timestamp {
        mneme_core::Timestamp::from_nanos(self.now_nanos.load(std::sync::atomic::Ordering::SeqCst))
    }
}

fn day_ts(day: i64) -> mneme_core::Timestamp {
    mneme_core::Timestamp::from_nanos(BASE_EPOCH_NANOS + day * DAY_NANOS)
}

fn rec(tag: u8, id: u16) -> mneme_core::RecordId {
    let mut bytes = [tag; 16];
    let [hi, lo] = id.to_be_bytes();
    bytes[1] = hi;
    bytes[2] = lo;
    mneme_core::RecordId::from_bytes(bytes)
}

fn rev(tag: u8, id: u16) -> mneme_core::RevisionId {
    let mut bytes = [tag; 16];
    let [hi, lo] = id.to_be_bytes();
    bytes[1] = hi;
    bytes[2] = lo;
    mneme_core::RevisionId::from_bytes(bytes)
}

fn new_step_workspace(
    initial_day: i64,
) -> Result<
    (
        tempfile::TempDir,
        mneme_store::Workspace,
        std::sync::Arc<std::sync::atomic::AtomicI64>,
    ),
    Box<dyn std::error::Error>,
> {
    let temp = tempfile::tempdir()?;
    let now_nanos = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(
        day_ts(initial_day).nanos(),
    ));
    let workspace = mneme_store::Workspace::create(
        temp.path(),
        mneme_store::WorkspaceConfig {
            clock: Box::new(StepClock {
                now_nanos: std::sync::Arc::clone(&now_nanos),
            }),
            faults: Box::new(mneme_store::NoFaults),
        },
    )?;
    assert_eq!(
        now_nanos.load(std::sync::atomic::Ordering::SeqCst),
        day_ts(initial_day).nanos(),
        "step clock starts at the requested day"
    );
    assert!(
        workspace.snapshot()?.records.is_empty(),
        "fresh fixture workspace starts with no records"
    );
    Ok((temp, workspace, now_nanos))
}

fn commit(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    key: &str,
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
) -> Result<(), Box<dyn std::error::Error>> {
    let base = workspace.current_revision()?;
    let outcome = workspace.commit(mneme_store::CommitCommand {
        base,
        actor: ACTOR.to_owned(),
        scope: scope.clone(),
        idempotency_key: key.to_owned(),
        records,
        source_blobs,
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;
    assert_eq!(workspace.current_revision()?, outcome.revision);
    assert!(outcome.sequence > 0, "fixture commits advance the sequence");
    Ok(())
}

fn commit_entity(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    id: u16,
    label: &str,
) -> Result<mneme_core::RecordId, Box<dyn std::error::Error>> {
    let entity_id = rec(1, id);
    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol("concept"),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(label),
        ),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::dictionary([]),
        ),
    ]);
    commit(
        workspace,
        scope,
        &format!("entity-{id}"),
        vec![mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: entity_id,
            revision_id: rev(1, id),
            predecessor: None,
            scope: scope.clone(),
            payload,
        }],
        Vec::new(),
    )?;
    let committed = workspace.record_revisions(entity_id)?;
    assert_eq!(committed.len(), 1, "entity fixture commits one revision");
    assert_eq!(
        committed[0]
            .payload
            .get("label")
            .and_then(mneme_core::Value::as_string),
        Some(label),
        "committed entity keeps its fixture label"
    );
    Ok(entity_id)
}

#[derive(Clone, Copy)]
struct ClaimSeed<'a> {
    id: u16,
    subject: mneme_core::RecordId,
    predicate: &'a str,
    text: &'a str,
    valid_time: mneme_core::ValidTime,
}

fn commit_claim_basis(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    seed: ClaimSeed<'_>,
) -> Result<
    (
        mneme_core::RecordId,
        mneme_core::RecordId,
        mneme_core::RevisionId,
        mneme_core::RecordId,
    ),
    Box<dyn std::error::Error>,
> {
    let src_id = rec(2, seed.id);
    let src_rev = rev(2, seed.id);
    let ev_id = rec(3, seed.id);
    let assn_id = rec(4, seed.id);

    let (source, blob) = mneme_memory::build_source(
        src_id,
        src_rev,
        scope,
        mneme_memory::SourceOptions {
            bytes: seed.text.as_bytes(),
            media_type: "text/plain",
            entity: Some(seed.subject),
            path_hint: None,
        },
    )?;
    assert_eq!(
        source.kind,
        mneme_core::RecordKind::SourceRevision,
        "claim basis commits a retained source revision"
    );
    assert_eq!(
        blob.bytes,
        seed.text.as_bytes(),
        "claim basis stores the claim text as the source payload"
    );
    commit(
        workspace,
        scope,
        &format!("src-{}", seed.id),
        vec![source],
        vec![blob],
    )?;

    let (evidence, assertion) = build_claim_records(scope, seed, src_id, src_rev)?;
    commit(
        workspace,
        scope,
        &format!("claim-{}", seed.id),
        vec![evidence, assertion],
        Vec::new(),
    )?;
    Ok((assn_id, src_id, src_rev, ev_id))
}

type ClaimDrafts = (mneme_store::RecordDraft, mneme_store::RecordDraft);

fn build_claim_records(
    scope: &mneme_core::ScopeId,
    seed: ClaimSeed<'_>,
    src_id: mneme_core::RecordId,
    src_rev: mneme_core::RevisionId,
) -> Result<ClaimDrafts, Box<dyn std::error::Error>> {
    let ev_id = rec(3, seed.id);
    let assn_id = rec(4, seed.id);
    let end = u64::try_from(seed.text.len())?.saturating_sub(1);
    let evidence = mneme_memory::build_evidence(
        ev_id,
        rev(3, seed.id),
        scope,
        mneme_memory::EvidenceOptions {
            assertion: assn_id,
            source: src_id,
            source_revision: src_rev,
            span: Some(mneme_core::SourceSpan::new(0, end)?),
            anchor: Some("body"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let assertion = mneme_memory::build_proposed_assertion(
        assn_id,
        rev(4, seed.id),
        scope,
        mneme_memory::ProposedAssertionOptions {
            subject: seed.subject,
            predicate: seed.predicate,
            value: mneme_core::Value::string(seed.text),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: ACTOR,
            valid_time: seed.valid_time,
            evidence: &[mneme_core::Reference::local(
                ev_id,
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    let expected_assertion =
        mneme_core::Reference::local(assn_id, mneme_core::RecordKind::Assertion);
    assert_eq!(
        evidence.payload.get("assertion"),
        Some(&expected_assertion.to_value()),
        "evidence draft points at the assertion it supports"
    );
    let evidence_ref = mneme_core::Reference::local(ev_id, mneme_core::RecordKind::Evidence);
    let expected_evidence = mneme_core::Value::set([evidence_ref.to_value()]);
    assert_eq!(
        assertion.payload.get("evidence"),
        Some(&expected_evidence),
        "assertion draft cites exactly its evidence record"
    );
    Ok((evidence, assertion))
}

fn accept_claim(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    id: u16,
    assn_id: mneme_core::RecordId,
) -> Result<(), Box<dyn std::error::Error>> {
    let dec_id = rec(5, id);
    let input_revision = workspace.current_revision()?;
    let current = workspace
        .record_revisions(assn_id)?
        .into_iter()
        .last()
        .ok_or("latest assertion revision")?;
    let decision = mneme_memory::build_decision(
        dec_id,
        rev(5, id),
        scope,
        mneme_memory::DecisionOptions {
            kind: mneme_memory::DecisionKind::Acceptance,
            target: assn_id,
            actor: ACTOR,
            policy: "salience-test/v1",
            input_revision,
            outcome: "accepted",
            rationale: "test fixture",
            evidence: &[],
            related: &[],
        },
    );
    let accepted = mneme_memory::build_assertion_revision(
        &current,
        rev(6, id),
        mneme_core::Lifecycle::Accepted,
        mneme_core::Reference::local(dec_id, mneme_core::RecordKind::Decision),
        None,
    );
    assert_eq!(
        accepted.predecessor,
        Some(current.revision_id),
        "acceptance revision extends the current assertion revision"
    );
    assert_eq!(
        accepted.payload.get("lifecycle"),
        Some(&mneme_core::Value::symbol(
            mneme_core::Lifecycle::Accepted.symbol()
        )),
        "acceptance draft declares the accepted lifecycle"
    );
    commit(
        workspace,
        scope,
        &format!("accept-{id}"),
        vec![decision, accepted],
        Vec::new(),
    )?;
    assert_eq!(
        workspace.record_revisions(assn_id)?.len(),
        2,
        "acceptance adds exactly one revision to the assertion"
    );
    Ok(())
}

fn commit_accepted_claim(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    seed: ClaimSeed<'_>,
) -> Result<
    (
        mneme_core::RecordId,
        mneme_core::RecordId,
        mneme_core::RevisionId,
        mneme_core::RecordId,
    ),
    Box<dyn std::error::Error>,
> {
    let (assn_id, src_id, src_rev, ev_id) = commit_claim_basis(workspace, scope, seed)?;
    accept_claim(workspace, scope, seed.id, assn_id)?;
    Ok((assn_id, src_id, src_rev, ev_id))
}

fn commit_referencing_episode(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    ep_num: u16,
    target_claim: mneme_core::RecordId,
    occurred_day: i64,
) -> Result<(), Box<dyn std::error::Error>> {
    let ep_id = rec(7, ep_num);
    let ts = day_ts(occurred_day);
    let related = [mneme_core::Reference::local(
        target_claim,
        mneme_core::RecordKind::Assertion,
    )];
    let episode = mneme_memory::build_episode(
        ep_id,
        rev(7, ep_num),
        scope,
        mneme_memory::EpisodeOptions {
            actor: ACTOR,
            episode_type: "observation",
            occurred: mneme_core::ValidTime::Bounded {
                start: Some(ts),
                end: Some(ts),
            },
            summary: &format!("Independent session {ep_num} corroborating claim"),
            source: None,
            related: &related,
        },
    );
    let expected_related =
        mneme_core::Value::set(related.iter().map(mneme_core::Reference::to_value));
    assert_eq!(
        episode.payload.get("related"),
        Some(&expected_related),
        "episode draft cites the corroborating claim"
    );
    commit(
        workspace,
        scope,
        &format!("episode-{ep_num}"),
        vec![episode],
        Vec::new(),
    )?;
    assert_eq!(
        workspace.record_revisions(ep_id)?.len(),
        1,
        "episode commits exactly one revision"
    );
    Ok(())
}

fn ndcg_at_k(ranked_grades: &[f64], ideal_grades: &[f64], k: usize) -> f64 {
    let dcg = |grades: &[f64]| -> f64 {
        grades
            .iter()
            .take(k)
            .enumerate()
            .map(|(idx, &rel)| {
                let gain = 2.0_f64.powf(rel) - 1.0;
                let denom = ((idx.saturating_add(2)) as f64).log2();
                gain / denom
            })
            .sum()
    };
    let idcg = dcg(ideal_grades);
    if idcg <= 0.0 {
        return 0.0;
    }
    dcg(ranked_grades) / idcg
}

#[test]
fn salience_actr_bit_exact_time_travel_determinism() -> Result<(), Box<dyn std::error::Error>> {
    let (_temp, mut workspace, clock) = new_step_workspace(1)?;
    let scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "timetravel").expect("scope");
    let subject = commit_entity(&mut workspace, &scope, 1, "architecture")?;

    let (claim_a, _, _, _) = commit_accepted_claim(
        &mut workspace,
        &scope,
        ClaimSeed {
            id: 1,
            subject,
            predicate: "invariant",
            text: "All state transitions are append-only and content-addressed.",
            valid_time: mneme_core::ValidTime::always(),
        },
    )?;
    clock.store(day_ts(3).nanos(), std::sync::atomic::Ordering::SeqCst);
    commit_referencing_episode(&mut workspace, &scope, 1, claim_a, 3)?;
    clock.store(day_ts(5).nanos(), std::sync::atomic::Ordering::SeqCst);
    let (claim_b, _, _, _) = commit_accepted_claim(
        &mut workspace,
        &scope,
        ClaimSeed {
            id: 2,
            subject,
            predicate: "note",
            text: "Temporary scratch memo written on day 5.",
            valid_time: mneme_core::ValidTime::always(),
        },
    )?;

    let req_early = mneme_cli::globalworkspace::read::WorkspaceQueryRequest {
        query: String::new(),
        scope: Some(scope.clone()),
        at: day_ts(6),
        max_items: 10,
        max_bytes: 32_768,
        disputed_policy: mneme_cli::globalworkspace::read::support::DisputedPolicy::Exclude,
        actor: ACTOR.to_owned(),
    };
    let opts = mneme_cli::globalworkspace::read::WorkspaceQueryOptions {
        ranking_policy: mneme_cli::globalworkspace::read::support::RankingPolicy::SalienceActR,
        calibration: None,
    };

    let rev_before = workspace.current_revision().expect("rev before");
    let first = mneme_cli::globalworkspace::read::workspace_query_with_options(
        &mut workspace,
        &req_early,
        &opts,
    )
    .expect("first query");
    let rev_after = workspace.current_revision().expect("rev after");
    assert_eq!(rev_before, rev_after);

    // Commit future corroborating episodes at days 8, 9, 10 (strictly > day 6)
    // plus a future-bounded claim starting on day 8.
    clock.store(day_ts(8).nanos(), std::sync::atomic::Ordering::SeqCst);
    commit_referencing_episode(&mut workspace, &scope, 2, claim_b, 8)?;
    clock.store(day_ts(9).nanos(), std::sync::atomic::Ordering::SeqCst);
    commit_referencing_episode(&mut workspace, &scope, 3, claim_b, 9)?;
    clock.store(day_ts(10).nanos(), std::sync::atomic::Ordering::SeqCst);
    commit_referencing_episode(&mut workspace, &scope, 4, claim_b, 10)?;
    commit_accepted_claim(
        &mut workspace,
        &scope,
        ClaimSeed {
            id: 3,
            subject,
            predicate: "future",
            text: "Future-bounded claim valid from day 8 onward.",
            valid_time: mneme_core::ValidTime::Bounded {
                start: Some(day_ts(8)),
                end: None,
            },
        },
    )?;

    // Query AGAIN at `at = day 6`: future events > day 6 must have ZERO effect!
    let second = mneme_cli::globalworkspace::read::workspace_query_with_options(
        &mut workspace,
        &req_early,
        &opts,
    )
    .expect("second query");

    let extract = |bundle: &mneme_cli::globalworkspace::read::dto::WorkspaceBundle| {
        bundle
            .items
            .iter()
            .map(|item| {
                (
                    item.claim_id.clone(),
                    item.score.to_bits(),
                    item.salience_activation.expect("activation").to_bits(),
                    item.independent_event_count.expect("event count"),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(extract(&first.bundle), extract(&second.bundle));
    Ok(())
}

#[test]
fn salience_actr_zero_drift_from_50_same_root_derivative_copies()
-> Result<(), Box<dyn std::error::Error>> {
    let (_temp, mut workspace, clock) = new_step_workspace(1)?;
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "echo").expect("scope");
    let subject = commit_entity(&mut workspace, &scope, 1, "consensus")?;

    let (claim_id, root_src, root_rev, root_ev) = commit_accepted_claim(
        &mut workspace,
        &scope,
        ClaimSeed {
            id: 1,
            subject,
            predicate: "rule",
            text: "Quorum requires a strict majority of voting replicas.",
            valid_time: mneme_core::ValidTime::always(),
        },
    )?;

    let req = mneme_cli::globalworkspace::read::WorkspaceQueryRequest {
        query: String::new(),
        scope: Some(scope.clone()),
        at: day_ts(15),
        max_items: 8,
        max_bytes: 32_768,
        disputed_policy: mneme_cli::globalworkspace::read::support::DisputedPolicy::Exclude,
        actor: ACTOR.to_owned(),
    };
    let opts = mneme_cli::globalworkspace::read::WorkspaceQueryOptions {
        ranking_policy: mneme_cli::globalworkspace::read::support::RankingPolicy::SalienceActR,
        calibration: None,
    };

    let baseline =
        mneme_cli::globalworkspace::read::workspace_query_with_options(&mut workspace, &req, &opts)
            .expect("baseline");
    assert_eq!(baseline.bundle.items.len(), 1);
    let base_item = &baseline.bundle.items[0];
    let base_activation = base_item.salience_activation.expect("base activation");
    let base_events = base_item.independent_event_count.expect("base events");
    assert_eq!(base_events, 2); // Acceptance decision + 1 root evidence

    // Commit 50 derivative sources + 50 derivative evidence records all sharing `root_src`
    // across days 2..14, and attach all 50 to the assertion revision.
    let mut all_evidence_refs = vec![mneme_core::Reference::local(
        root_ev,
        mneme_core::RecordKind::Evidence,
    )];
    let mut records = Vec::with_capacity(50);
    let mut blobs = Vec::with_capacity(50);
    for copy_idx in 1_u16..=50_u16 {
        clock.store(
            day_ts(1 + i64::from(copy_idx % 12) + 1).nanos(),
            std::sync::atomic::Ordering::SeqCst,
        );
        let d_src_id = rec(10, copy_idx);
        let d_src_rev = rev(10, copy_idx);
        let d_ev_id = rec(11, copy_idx);
        let copy_text = format!("Derived restatement #{copy_idx} of quorum rule.");
        let derivation = mneme_core::DerivedAcquisition::new(
            mneme_core::SourcePin::new(root_src, root_rev),
            "echo-copy",
            "v1",
        )
        .expect("derivation");
        let (derived_src, derived_blob) = mneme_memory::build_derived_source(
            d_src_id,
            d_src_rev,
            &scope,
            mneme_memory::SourceOptions {
                bytes: copy_text.as_bytes(),
                media_type: "text/plain",
                entity: Some(subject),
                path_hint: None,
            },
            &derivation,
        )
        .expect("derived source");
        records.push(derived_src);
        blobs.push(derived_blob);

        let end = u64::try_from(copy_text.len())
            .expect("len")
            .saturating_sub(1);
        let ev = mneme_memory::build_evidence(
            d_ev_id,
            rev(11, copy_idx),
            &scope,
            mneme_memory::EvidenceOptions {
                assertion: claim_id,
                source: d_src_id,
                source_revision: d_src_rev,
                span: Some(mneme_core::SourceSpan::new(0, end).expect("span")),
                anchor: Some("copy"),
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::ModelExtraction,
                ancestry: &[mneme_core::Reference::local(
                    root_ev,
                    mneme_core::RecordKind::Evidence,
                )],
            },
        );
        records.push(ev);
        all_evidence_refs.push(mneme_core::Reference::local(
            d_ev_id,
            mneme_core::RecordKind::Evidence,
        ));
    }
    clock.store(day_ts(14).nanos(), std::sync::atomic::Ordering::SeqCst);
    commit(&mut workspace, &scope, "50-derivatives", records, blobs)?;

    // Attach all 50 derivative evidence records onto the assertion while preserving the original Acceptance decision.
    let current = workspace
        .record_revisions(claim_id)
        .expect("revs")
        .into_iter()
        .last()
        .expect("last");
    let mut updated_payload = current.payload.clone();
    updated_payload.insert(
        "evidence",
        mneme_core::Value::set(
            all_evidence_refs
                .iter()
                .map(mneme_core::Reference::to_value),
        ),
    );
    commit(
        &mut workspace,
        &scope,
        "attach-50-derivatives",
        vec![mneme_store::RecordDraft {
            schema_version: current.schema_version,
            kind: current.kind,
            record_id: current.record_id,
            revision_id: rev(12, 1),
            predecessor: Some(current.revision_id),
            scope: scope.clone(),
            payload: updated_payload,
        }],
        Vec::new(),
    )?;

    let after =
        mneme_cli::globalworkspace::read::workspace_query_with_options(&mut workspace, &req, &opts)
            .expect("after");
    assert_eq!(after.bundle.items.len(), 1);
    let after_item = &after.bundle.items[0];
    let after_activation = after_item.salience_activation.expect("after activation");
    let after_events = after_item.independent_event_count.expect("after events");

    assert_eq!(after_events, base_events);
    assert_eq!(after_activation.to_bits(), base_activation.to_bits());
    Ok(())
}

#[test]
fn salience_actr_beats_lifo_on_100_claim_priming_ndcg5() -> Result<(), Box<dyn std::error::Error>> {
    let (_temp, mut workspace, clock) = new_step_workspace(1)?;
    let scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "priming").expect("scope");
    let subject = commit_entity(&mut workspace, &scope, 1, "workspace")?;

    let mut grades: std::collections::HashMap<String, f64> =
        std::collections::HashMap::with_capacity(PRIMING_CLAIM_COUNT);
    let mut foundational_ids: Vec<mneme_core::RecordId> = Vec::with_capacity(5);
    let mut moderate_ids: Vec<mneme_core::RecordId> = Vec::with_capacity(10);
    let mut ep_counter: u16 = 1;

    // Commit strictly in chronological order (days 1..30) to obey HLC monotonicity.
    // 1. Days 1..5: 5 foundational beliefs (grade = 3.0).
    for idx in 1_u16..=5_u16 {
        clock.store(
            day_ts(i64::from(idx)).nanos(),
            std::sync::atomic::Ordering::SeqCst,
        );
        let (claim_id, _, _, _) = commit_accepted_claim(
            &mut workspace,
            &scope,
            ClaimSeed {
                id: idx,
                subject,
                predicate: "foundation",
                text: &format!("Foundational architectural principle #{idx} verified repeatedly."),
                valid_time: mneme_core::ValidTime::always(),
            },
        )?;
        grades.insert(claim_id.to_hex(), 3.0);
        foundational_ids.push(claim_id);
    }

    // 2. Day 6: 10 moderate beliefs (grade = 1.0).
    clock.store(day_ts(6).nanos(), std::sync::atomic::Ordering::SeqCst);
    for idx in 6_u16..=15_u16 {
        let (claim_id, _, _, _) = commit_accepted_claim(
            &mut workspace,
            &scope,
            ClaimSeed {
                id: idx,
                subject,
                predicate: "moderate",
                text: &format!("Moderately corroborated design decision #{idx}."),
                valid_time: mneme_core::ValidTime::always(),
            },
        )?;
        grades.insert(claim_id.to_hex(), 1.0);
        moderate_ids.push(claim_id);
    }

    // 3. Days 7..28: independent corroborating sessions (10 per foundational, 2 per moderate)
    //    interleaved with 70 single-session trivial notes (days 25..29).
    for session in 0_i64..10_i64 {
        let session_day = 7 + session * 2;
        clock.store(
            day_ts(session_day).nanos(),
            std::sync::atomic::Ordering::SeqCst,
        );
        for &claim_id in &foundational_ids {
            commit_referencing_episode(&mut workspace, &scope, ep_counter, claim_id, session_day)?;
            ep_counter = ep_counter.saturating_add(1);
        }
        if session < 2 {
            for &claim_id in &moderate_ids {
                commit_referencing_episode(
                    &mut workspace,
                    &scope,
                    ep_counter,
                    claim_id,
                    session_day,
                )?;
                ep_counter = ep_counter.saturating_add(1);
            }
        }
    }

    // 4. Days 28..30: 85 single-session trivial recent notes (grade = 0.0),
    //    with the newest 15 written right at day 30 so pure LIFO picks them first.
    for idx in 16_u16..=100_u16 {
        let day = if idx > 85 {
            30
        } else if idx > 50 {
            29
        } else {
            28
        };
        clock.store(day_ts(day).nanos(), std::sync::atomic::Ordering::SeqCst);
        let (claim_id, _, _, _) = commit_accepted_claim(
            &mut workspace,
            &scope,
            ClaimSeed {
                id: idx,
                subject,
                predicate: "note",
                text: &format!("One-off ephemeral scratch note #{idx}."),
                valid_time: mneme_core::ValidTime::always(),
            },
        )?;
        grades.insert(claim_id.to_hex(), 0.0);
    }

    assert_eq!(
        grades.len(),
        PRIMING_CLAIM_COUNT,
        "priming fixture grades every claim exactly once"
    );

    let req = mneme_cli::globalworkspace::read::WorkspaceQueryRequest {
        query: String::new(),
        scope: Some(scope),
        at: day_ts(30),
        max_items: 5,
        max_bytes: 32_768,
        disputed_policy: mneme_cli::globalworkspace::read::support::DisputedPolicy::Exclude,
        actor: ACTOR.to_owned(),
    };

    let lifo = mneme_cli::globalworkspace::read::workspace_query(&mut workspace, &req)
        .expect("lifo query");
    let actr = mneme_cli::globalworkspace::read::workspace_query_with_options(
        &mut workspace,
        &req,
        &mneme_cli::globalworkspace::read::WorkspaceQueryOptions {
            ranking_policy: mneme_cli::globalworkspace::read::support::RankingPolicy::SalienceActR,
            calibration: None,
        },
    )
    .expect("salience query");

    // Verify Default omits salience fields from serialized JSON (backward-compatible).
    assert!(!lifo.serialized_json.contains("salience_activation"));
    assert!(!lifo.serialized_json.contains("independent_event_count"));
    assert!(actr.serialized_json.contains("salience_activation"));
    assert!(actr.serialized_json.contains("independent_event_count"));

    let ideal = [3.0, 3.0, 3.0, 3.0, 3.0];
    let lifo_grades: Vec<f64> = lifo
        .bundle
        .items
        .iter()
        .map(|item| grades.get(&item.claim_id).copied().unwrap_or(0.0))
        .collect();
    let actr_grades: Vec<f64> = actr
        .bundle
        .items
        .iter()
        .map(|item| grades.get(&item.claim_id).copied().unwrap_or(0.0))
        .collect();

    let lifo_ndcg5 = ndcg_at_k(&lifo_grades, &ideal, 5);
    let actr_ndcg5 = ndcg_at_k(&actr_grades, &ideal, 5);
    assert!(
        actr_ndcg5 > lifo_ndcg5,
        "SalienceActR nDCG@5 ({actr_ndcg5:.3}) must beat LIFO ({lifo_ndcg5:.3})"
    );
    assert!(
        actr_ndcg5 >= 0.90,
        "SalienceActR nDCG@5 ({actr_ndcg5:.3}) should surface foundational beliefs"
    );
    for item in &actr.bundle.items {
        assert!(item.salience_activation.is_some());
        assert!(item.independent_event_count.unwrap_or(0) >= 10);
    }
    Ok(())
}

#[test]
fn workspace_bundle_surfaces_conformal_abstention_signal_without_claiming_absence()
-> Result<(), Box<dyn std::error::Error>> {
    let (_temp, mut workspace, _clock) = new_step_workspace(1)?;
    let scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "abstain").expect("scope");
    let subject = commit_entity(&mut workspace, &scope, 1, "storage")?;

    commit_accepted_claim(
        &mut workspace,
        &scope,
        ClaimSeed {
            id: 1,
            subject,
            predicate: "engine",
            text: "The storage engine persists content blocks using BLAKE3 digests and Zstd frames.",
            valid_time: mneme_core::ValidTime::always(),
        },
    )?;
    commit_accepted_claim(
        &mut workspace,
        &scope,
        ClaimSeed {
            id: 2,
            subject,
            predicate: "policy",
            text: "The backup schedule runs nightly over encrypted snapshots.",
            valid_time: mneme_core::ValidTime::always(),
        },
    )?;

    // Calibrate an offline CRC profile with both answerable and `_abs` samples.
    let mut cal_samples = Vec::with_capacity(35);
    for idx in 0_u32..20_u32 {
        let mut gold = std::collections::BTreeSet::new();
        gold.insert(format!("gold-{idx}"));
        cal_samples.push(mneme_eval::benchmark::conformal::CalibrationSample {
            query_id: format!("ans-{idx}"),
            is_abstention: false,
            gold_ids: gold,
            candidates: vec![
                mneme_eval::benchmark::conformal::ScoredCandidate {
                    id: format!("gold-{idx}"),
                    pre_rrf_score: 0.72,
                    bytes: 200,
                },
                mneme_eval::benchmark::conformal::ScoredCandidate {
                    id: format!("noise-{idx}"),
                    pre_rrf_score: 0.12,
                    bytes: 200,
                },
            ],
        });
    }
    for idx in 0_u32..15_u32 {
        cal_samples.push(mneme_eval::benchmark::conformal::CalibrationSample {
            query_id: format!("lme_{idx}_abs"),
            is_abstention: true,
            gold_ids: std::collections::BTreeSet::new(),
            candidates: vec![mneme_eval::benchmark::conformal::ScoredCandidate {
                id: format!("stopword-{idx}"),
                pre_rrf_score: 0.18 + f64::from(idx % 5) * 0.03,
                bytes: 200,
            }],
        });
    }
    let profile = mneme_eval::benchmark::conformal::calibrate_profile(
        &cal_samples,
        &mneme_eval::benchmark::conformal::ProfileInputs {
            score_mode: "lexical".to_owned(),
            index_version: mneme_recall::LEXICAL_INDEX_VERSION.to_owned(),
            dataset_digest: "sha256:test-lme".to_owned(),
            recall_alpha: 0.10,
            abstention_alpha: Some(0.15),
        },
    )
    .expect("calibrate profile");
    assert!(profile.verify_digest());

    let abs_config = profile
        .to_abstention_recall_config(Some(mneme_recall::Mode::Lexical))
        .expect("abstention config");

    // 1. Answerable query returns evidence with abstained == false.
    let answerable_req = mneme_cli::globalworkspace::read::WorkspaceQueryRequest {
        query: "storage engine BLAKE3 digests Zstd frames".to_owned(),
        scope: Some(scope.clone()),
        at: day_ts(2),
        max_items: 5,
        max_bytes: 32_768,
        disputed_policy: mneme_cli::globalworkspace::read::support::DisputedPolicy::Exclude,
        actor: ACTOR.to_owned(),
    };
    let ans_bundle = mneme_cli::globalworkspace::read::workspace_query_with_options(
        &mut workspace,
        &answerable_req,
        &mneme_cli::globalworkspace::read::WorkspaceQueryOptions {
            ranking_policy: mneme_cli::globalworkspace::read::support::RankingPolicy::Default,
            calibration: Some(abs_config.clone()),
        },
    )
    .expect("answerable query");
    assert!(!ans_bundle.bundle.items.is_empty());
    let ans_signal = ans_bundle
        .bundle
        .abstention_signal
        .as_ref()
        .expect("abstention signal");
    assert!(!ans_signal.abstained);
    assert!(!ans_signal.absence_established);
    assert_eq!(ans_signal.profile_digest, profile.profile_digest);

    // 2. Unanswerable `_abs`-style query matching only a weak stopword/partial term abstains
    //    cleanly while strictly keeping absence_established == false.
    let unanswerable_req = mneme_cli::globalworkspace::read::WorkspaceQueryRequest {
        query: "the quantum unicorn telemetry zephyr mars schedule".to_owned(),
        scope: Some(scope),
        at: day_ts(2),
        max_items: 5,
        max_bytes: 32_768,
        disputed_policy: mneme_cli::globalworkspace::read::support::DisputedPolicy::Exclude,
        actor: ACTOR.to_owned(),
    };
    let abs_bundle = mneme_cli::globalworkspace::read::workspace_query_with_options(
        &mut workspace,
        &unanswerable_req,
        &mneme_cli::globalworkspace::read::WorkspaceQueryOptions {
            ranking_policy: mneme_cli::globalworkspace::read::support::RankingPolicy::Default,
            calibration: Some(abs_config),
        },
    )
    .expect("unanswerable query");
    assert!(abs_bundle.bundle.items.is_empty());
    let abs_signal = abs_bundle
        .bundle
        .abstention_signal
        .as_ref()
        .expect("abstention signal");
    assert!(abs_signal.abstained);
    assert!(abs_signal.omitted_below_threshold >= 1);
    assert!(!abs_signal.absence_established);
    assert_eq!(abs_signal.profile_digest, profile.profile_digest);
    Ok(())
}
