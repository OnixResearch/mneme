//! End-to-end GlobalWorkspace tests for ASPIC+ argumentation verdicts and
//! Subjective Logic binomial opinions on `WorkspaceClaimItem`.
#![allow(clippy::expect_used, clippy::unwrap_used)] // Test fixtures fail by panic at the fixture boundary, never in production code.

fn scope() -> Result<mneme_core::ScopeId, Box<dyn std::error::Error>> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::Project,
        "aspic",
    )?)
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn open_workspace(
    path: &std::path::Path,
) -> Result<mneme_store::Workspace, Box<dyn std::error::Error>> {
    Ok(mneme_store::Workspace::create(
        path,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_000),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )?)
}

fn batch(
    key: &str,
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
) -> Result<mneme_memory::Batch, Box<dyn std::error::Error>> {
    Ok(mneme_memory::Batch {
        actor: "test-author".to_owned(),
        scope: scope()?,
        idempotency_key: key.to_owned(),
        records,
        source_blobs,
        publications: Vec::new(),
    })
}

fn seed_entity(workspace: &mut mneme_store::Workspace) -> Result<(), Box<dyn std::error::Error>> {
    let entity = mneme_core::fixtures::entity();
    let draft = mneme_store::RecordDraft {
        schema_version: entity.schema_version,
        kind: entity.kind,
        record_id: entity.record_id,
        revision_id: entity.revision_id,
        predecessor: entity.predecessor,
        scope: scope()?,
        payload: entity.payload,
    };
    let mut engine = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    engine.commit(batch("entity", vec![draft], Vec::new())?)?;
    Ok(())
}

fn commit_source(
    workspace: &mut mneme_store::Workspace,
    key: &str,
    source_id: mneme_core::RecordId,
    source_rev: mneme_core::RevisionId,
    text: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let (source, blob) = mneme_memory::build_source(
        source_id,
        source_rev,
        &scope()?,
        mneme_memory::SourceOptions {
            bytes: text,
            media_type: "text/plain",
            entity: Some(mneme_core::fixtures::entity_id()),
            path_hint: Some("note.txt"),
        },
    )?;
    let mut engine = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    engine.commit(batch(key, vec![source], vec![blob])?)?;
    let revisions = workspace.record_revisions(source_id)?;
    assert_eq!(revisions.len(), 1, "source fixture commits one revision");
    assert_eq!(
        revisions[0].kind,
        mneme_core::RecordKind::SourceRevision,
        "source fixture record kind is stable"
    );
    Ok(())
}

struct Accept<'a> {
    key: &'a str,
    assertion_id: mneme_core::RecordId,
    decision_id: mneme_core::RecordId,
    decision_rev: mneme_core::RevisionId,
    assertion_rev: mneme_core::RevisionId,
}

fn accept(
    workspace: &mut mneme_store::Workspace,
    options: Accept<'_>,
) -> Result<(), Box<dyn std::error::Error>> {
    let base = workspace.current_revision()?;
    let current = workspace
        .record_revisions(options.assertion_id)?
        .last()
        .cloned()
        .ok_or("latest assertion revision")?;
    let decision = mneme_memory::build_decision(
        options.decision_id,
        options.decision_rev,
        &scope()?,
        mneme_memory::DecisionOptions {
            kind: mneme_memory::DecisionKind::Acceptance,
            target: options.assertion_id,
            actor: "test-author",
            policy: "test-policy/v1",
            input_revision: base,
            outcome: "accepted",
            rationale: "accept for workspace test",
            evidence: &[],
            related: &[],
        },
    );
    let revision = mneme_memory::build_assertion_revision(
        &current,
        options.assertion_rev,
        mneme_core::Lifecycle::Accepted,
        mneme_core::Reference::local(options.decision_id, mneme_core::RecordKind::Decision),
        None,
    );
    let mut engine = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    let outcome = engine.commit(batch(options.key, vec![decision, revision], Vec::new())?)?;
    assert_eq!(outcome.revision, workspace.current_revision()?);
    assert!(
        outcome.sequence > 0,
        "acceptance commit must record a sequence"
    );
    Ok(())
}

fn withdraw_evidence(
    workspace: &mut mneme_store::Workspace,
    key: &str,
    id: mneme_core::RecordId,
) -> Result<(), Box<dyn std::error::Error>> {
    let base = workspace.current_revision()?;
    let generation = workspace.eligibility_generation()?.saturating_add(1);
    let outcome = workspace.commit(mneme_store::CommitCommand {
        base,
        actor: "test-author".to_owned(),
        scope: scope()?,
        idempotency_key: key.to_owned(),
        records: Vec::new(),
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: Some(mneme_store::RetentionCommit {
            operation_id: key.to_owned(),
            operation_kind: "withdraw".to_owned(),
            policy_version: "1".to_owned(),
            selectors: Vec::new(),
            suppressions: vec![mneme_store::RetentionSuppression {
                operation_id: key.to_owned(),
                target: id,
                revision: None,
                target_kind: "evidence".to_owned(),
                mode: mneme_store::SuppressionMode::Withdrawn,
                content_digest: None,
                generation,
            }],
            locations: Vec::new(),
            retained_metadata: Vec::new(),
        }),
    })?;
    assert_eq!(outcome.eligibility_generation, generation);
    assert_eq!(outcome.revision, workspace.current_revision()?);
    Ok(())
}

fn query_bundle(
    workspace: &mut mneme_store::Workspace,
    query: &str,
) -> Result<mneme_cli::globalworkspace::read::dto::WorkspaceBundle, Box<dyn std::error::Error>> {
    Ok(mneme_cli::globalworkspace::read::workspace_query(
        workspace,
        &mneme_cli::globalworkspace::read::WorkspaceQueryRequest {
            query: query.to_owned(),
            scope: Some(scope()?),
            at: mneme_core::Timestamp::from_nanos(2_000),
            max_items: 16,
            max_bytes: 32_768,
            disputed_policy: mneme_cli::globalworkspace::read::support::DisputedPolicy::Include,
            actor: "test-author".to_owned(),
        },
    )?
    .bundle)
}

#[test]
fn workspace_claim_surfaces_echo_chamber_invariance_and_independent_corroboration()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut workspace = open_workspace(temp.path())?;
    seed_entity(&mut workspace)?;
    commit_source(&mut workspace, "s1", rid(0x11), rev(0x11), b"root one")?;
    commit_source(&mut workspace, "s2", rid(0x12), rev(0x12), b"root two")?;
    commit_source(&mut workspace, "s3", rid(0x13), rev(0x13), b"root three")?;

    // Claim A: 3 derivative copies sharing one root (echo chamber -> u == 2/3).
    let echo_id = rid(0x31);
    let e1 = mneme_memory::build_evidence(
        rid(0x21),
        rev(0x21),
        &scope()?,
        mneme_memory::EvidenceOptions {
            assertion: echo_id,
            source: rid(0x11),
            source_revision: rev(0x11),
            span: None,
            anchor: Some("root"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let e2 = mneme_memory::build_evidence(
        rid(0x22),
        rev(0x22),
        &scope()?,
        mneme_memory::EvidenceOptions {
            assertion: echo_id,
            source: rid(0x11),
            source_revision: rev(0x11),
            span: None,
            anchor: Some("copy"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::ModelExtraction,
            ancestry: &[mneme_core::Reference::local(
                rid(0x21),
                mneme_core::RecordKind::Evidence,
            )],
        },
    );
    let echo_claim = mneme_memory::build_proposed_assertion(
        echo_id,
        rev(0x31),
        &scope()?,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: "echo_protocol",
            value: mneme_core::Value::String("single-root-echo".to_owned()),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "author",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[
                mneme_core::Reference::local(rid(0x21), mneme_core::RecordKind::Evidence),
                mneme_core::Reference::local(rid(0x22), mneme_core::RecordKind::Evidence),
            ],
            extraction: None,
            superseded_by: None,
        },
    );

    // Claim B: 3 independent roots -> u == 2/(3+2) = 0.4, b == 0.6.
    let indep_id = rid(0x32);
    let make_indep = |id, rv, src, srev| -> Result<_, Box<dyn std::error::Error>> {
        Ok(mneme_memory::build_evidence(
            id,
            rv,
            &scope()?,
            mneme_memory::EvidenceOptions {
                assertion: indep_id,
                source: src,
                source_revision: srev,
                span: None,
                anchor: Some("indep"),
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::AuthoredStatement,
                ancestry: &[],
            },
        ))
    };
    let i1 = make_indep(rid(0x23), rev(0x23), rid(0x11), rev(0x11))?;
    let i2 = make_indep(rid(0x24), rev(0x24), rid(0x12), rev(0x12))?;
    let i3 = make_indep(rid(0x25), rev(0x25), rid(0x13), rev(0x13))?;
    let indep_claim = mneme_memory::build_proposed_assertion(
        indep_id,
        rev(0x32),
        &scope()?,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: "corroborated_protocol",
            value: mneme_core::Value::String("multi-root-corroborated".to_owned()),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "author",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[
                mneme_core::Reference::local(rid(0x23), mneme_core::RecordKind::Evidence),
                mneme_core::Reference::local(rid(0x24), mneme_core::RecordKind::Evidence),
                mneme_core::Reference::local(rid(0x25), mneme_core::RecordKind::Evidence),
            ],
            extraction: None,
            superseded_by: None,
        },
    );
    {
        let mut engine = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
        engine.commit(batch(
            "claims",
            vec![e1, e2, echo_claim, i1, i2, i3, indep_claim],
            Vec::new(),
        )?)?;
    }
    accept(
        &mut workspace,
        Accept {
            key: "acc-echo",
            assertion_id: echo_id,
            decision_id: rid(0x41),
            decision_rev: rev(0x41),
            assertion_rev: rev(0x51),
        },
    )?;
    accept(
        &mut workspace,
        Accept {
            key: "acc-indep",
            assertion_id: indep_id,
            decision_id: rid(0x42),
            decision_rev: rev(0x42),
            assertion_rev: rev(0x52),
        },
    )?;

    let bundle = query_bundle(&mut workspace, "protocol")?;
    let echo_item = bundle
        .items
        .iter()
        .find(|item| item.predicate == "echo_protocol")
        .expect("echo item");
    let indep_item = bundle
        .items
        .iter()
        .find(|item| item.predicate == "corroborated_protocol")
        .expect("indep item");

    assert!((echo_item.opinion.u - (2.0 / 3.0)).abs() < 1e-12);
    assert!((echo_item.opinion.b - (1.0 / 3.0)).abs() < 1e-12);
    assert_eq!(echo_item.argumentation.status, "in");

    assert!((indep_item.opinion.u - 0.4).abs() < 1e-12);
    assert!((indep_item.opinion.b - 0.6).abs() < 1e-12);
    assert_eq!(indep_item.opinion.d, 0.0);
    assert_eq!(indep_item.opinion.conflict, 0.0);
    assert_eq!(indep_item.argumentation.status, "in");
    Ok(())
}

#[test]
fn workspace_claim_surfaces_challenge_undercut_reinstatement_and_non_promotion()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut workspace = open_workspace(temp.path())?;
    seed_entity(&mut workspace)?;
    commit_source(
        &mut workspace,
        "s1",
        rid(0x11),
        rev(0x11),
        b"support source",
    )?;
    commit_source(
        &mut workspace,
        "s2",
        rid(0x12),
        rev(0x12),
        b"challenge source",
    )?;

    let claim_id = rid(0x31);
    let sup = mneme_memory::build_evidence(
        rid(0x21),
        rev(0x21),
        &scope()?,
        mneme_memory::EvidenceOptions {
            assertion: claim_id,
            source: rid(0x11),
            source_revision: rev(0x11),
            span: None,
            anchor: Some("sup"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let claim = mneme_memory::build_proposed_assertion(
        claim_id,
        rev(0x31),
        &scope()?,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: "storage_engine",
            value: mneme_core::Value::String("sqlite-wal".to_owned()),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "author",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[mneme_core::Reference::local(
                rid(0x21),
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    // Also commit a bare Proposed hypothesis with 0 evidence: must stay excluded (#71).
    let hyp_id = rid(0x39);
    let hyp = mneme_memory::build_proposed_assertion(
        hyp_id,
        rev(0x39),
        &scope()?,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: "open_hypothesis",
            value: mneme_core::Value::String("sqlite-wal-untested".to_owned()),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "author",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[],
            extraction: None,
            superseded_by: None,
        },
    );
    {
        let mut engine = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
        engine.commit(batch("base", vec![sup, claim, hyp], Vec::new())?)?;
    }
    accept(
        &mut workspace,
        Accept {
            key: "acc-claim",
            assertion_id: claim_id,
            decision_id: rid(0x41),
            decision_rev: rev(0x41),
            assertion_rev: rev(0x51),
        },
    )?;

    // Attach independent Challenges evidence.
    let challenge = mneme_memory::build_evidence(
        rid(0x29),
        rev(0x29),
        &scope()?,
        mneme_memory::EvidenceOptions {
            assertion: claim_id,
            source: rid(0x12),
            source_revision: rev(0x12),
            span: None,
            anchor: Some("challenge"),
            relation: mneme_memory::SupportRelation::Challenges,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    {
        let mut engine = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
        engine.commit(batch("challenge", vec![challenge], Vec::new())?)?;
    }

    let challenged_bundle = query_bundle(&mut workspace, "sqlite-wal")?;
    assert_eq!(challenged_bundle.epistemic_summary.provisional_excluded, 1);
    assert_eq!(challenged_bundle.items.len(), 1);
    let item = &challenged_bundle.items[0];
    assert_eq!(item.argumentation.status, "undec");
    assert!(item.opinion.d > 0.0);
    assert!(item.opinion.conflict > 0.0);
    assert!(
        item.conflict_flags
            .iter()
            .any(|flag| flag.kind == "challenged_evidence")
    );

    // Withdraw challenge -> claim reinstates to "in" with zero disbelief/conflict.
    withdraw_evidence(&mut workspace, "withdraw-ch", rid(0x29))?;
    let reinstated = query_bundle(&mut workspace, "sqlite-wal")?;
    assert_eq!(reinstated.items.len(), 1);
    let item_after = &reinstated.items[0];
    assert_eq!(item_after.argumentation.status, "in");
    assert_eq!(item_after.opinion.d, 0.0);
    assert_eq!(item_after.opinion.conflict, 0.0);
    assert!(item_after.conflict_flags.is_empty());
    Ok(())
}
