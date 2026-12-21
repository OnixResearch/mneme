//! End-to-end CLI integration tests for Wave 16 Epistemic Debt & VOI Planner (#5)
//! and Executable Aumann Disagreement Decomposition (#7).
#![allow(clippy::expect_used, clippy::unwrap_used)] // Test fixtures fail by panic at the fixture boundary, never in production code.

fn scope(name: &str) -> Result<mneme_core::ScopeId, Box<dyn std::error::Error>> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::Project,
        name,
    )?)
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn create_workspace(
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

fn commit_batch(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    key: &str,
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut engine = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    engine.commit(mneme_memory::Batch {
        actor: "test-author".to_owned(),
        scope: scope.clone(),
        idempotency_key: key.to_owned(),
        records,
        source_blobs,
        publications: Vec::new(),
    })?;
    Ok(())
}

fn seed_entity(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    key: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let entity = mneme_core::fixtures::entity();
    let draft = mneme_store::RecordDraft {
        schema_version: entity.schema_version,
        kind: entity.kind,
        record_id: entity.record_id,
        revision_id: entity.revision_id,
        predecessor: entity.predecessor,
        scope: scope.clone(),
        payload: entity.payload,
    };
    commit_batch(workspace, scope, key, vec![draft], Vec::new())
}

fn commit_source(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    key: &str,
    source_id: mneme_core::RecordId,
    source_rev: mneme_core::RevisionId,
    text: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let (source, blob) = mneme_memory::build_source(
        source_id,
        source_rev,
        scope,
        mneme_memory::SourceOptions {
            bytes: text,
            media_type: "text/plain",
            entity: Some(mneme_core::fixtures::entity_id()),
            path_hint: Some("note.txt"),
        },
    )?;
    commit_batch(workspace, scope, key, vec![source], vec![blob])
}

fn build_assertion_draft(
    scope: &mneme_core::ScopeId,
    assertion_id: mneme_core::RecordId,
    assertion_rev: mneme_core::RevisionId,
    predicate: &str,
    value: &str,
    evidence_ids: &[mneme_core::RecordId],
) -> mneme_store::RecordDraft {
    let refs: Vec<mneme_core::Reference> = evidence_ids
        .iter()
        .map(|&id| mneme_core::Reference::local(id, mneme_core::RecordKind::Evidence))
        .collect();
    mneme_memory::build_proposed_assertion(
        assertion_id,
        assertion_rev,
        scope,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate,
            value: mneme_core::Value::String(value.to_owned()),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "test-author",
            valid_time: mneme_core::ValidTime::Unknown,
            evidence: &refs,
            extraction: None,
            superseded_by: None,
        },
    )
}

fn build_evidence_draft(
    scope: &mneme_core::ScopeId,
    evidence_id: mneme_core::RecordId,
    evidence_rev: mneme_core::RevisionId,
    assertion_id: mneme_core::RecordId,
    source_id: mneme_core::RecordId,
    source_rev: mneme_core::RevisionId,
    relation: mneme_memory::SupportRelation,
) -> mneme_store::RecordDraft {
    mneme_memory::build_evidence(
        evidence_id,
        evidence_rev,
        scope,
        mneme_memory::EvidenceOptions {
            assertion: assertion_id,
            source: source_id,
            source_revision: source_rev,
            span: None,
            anchor: Some("root"),
            relation,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    )
}

fn run_mneme_json(args: &[&str]) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()?;
    assert!(
        output.status.success(),
        "mneme {:?} failed (status={:?}):\nstdout: {}\nstderr: {}",
        args,
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(serde_json::from_slice(&output.stdout)?)
}

#[test]
fn plan_experiments_surfaces_spof_hard_core_and_ranks_crucial_experiment_first()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("workspace");
    let mut workspace = create_workspace(&root)?;
    let sc = scope("voi")?;
    seed_entity(&mut workspace, &sc, "seed-entity")?;

    let src_hard = rid(0x11);
    let src_hard_rev = rev(0x11);
    commit_source(
        &mut workspace,
        &sc,
        "src-hard",
        src_hard,
        src_hard_rev,
        b"foundational hard-core measurement",
    )?;

    let a_hard = rid(0x21);
    let ev_hard = rid(0x31);
    let a_belt = rid(0x22);
    let a_leaf_1 = rid(0x23);
    let a_leaf_2 = rid(0x24);

    commit_batch(
        &mut workspace,
        &sc,
        "assertions",
        vec![
            build_assertion_draft(&sc, a_hard, rev(0x21), "hard_core", "v1", &[ev_hard]),
            build_evidence_draft(
                &sc,
                ev_hard,
                rev(0x31),
                a_hard,
                src_hard,
                src_hard_rev,
                mneme_memory::SupportRelation::Supports,
            ),
            build_assertion_draft(&sc, a_belt, rev(0x22), "protective_belt", "v1", &[]),
            build_assertion_draft(&sc, a_leaf_1, rev(0x23), "leaf_one", "v1", &[]),
            build_assertion_draft(&sc, a_leaf_2, rev(0x24), "leaf_two", "v1", &[]),
        ],
        Vec::new(),
    )?;

    let eval_rev = workspace.current_revision()?;
    let prem_hard = [mneme_core::Reference::local(
        a_hard,
        mneme_core::RecordKind::Assertion,
    )];
    let prem_belt = [mneme_core::Reference::local(
        a_belt,
        mneme_core::RecordKind::Assertion,
    )];

    commit_batch(
        &mut workspace,
        &sc,
        "derivations",
        vec![
            mneme_memory::build_derivation(
                rid(0x41),
                rev(0x41),
                &sc,
                mneme_memory::DerivationOptions {
                    conclusion: a_belt,
                    premises: &prem_hard,
                    rule_id: "derive-belt",
                    rule_version: 1,
                    evaluation_revision: eval_rev,
                    completeness: "complete",
                },
            ),
            mneme_memory::build_derivation(
                rid(0x42),
                rev(0x42),
                &sc,
                mneme_memory::DerivationOptions {
                    conclusion: a_leaf_1,
                    premises: &prem_belt,
                    rule_id: "derive-leaf-1",
                    rule_version: 1,
                    evaluation_revision: eval_rev,
                    completeness: "complete",
                },
            ),
            mneme_memory::build_derivation(
                rid(0x43),
                rev(0x43),
                &sc,
                mneme_memory::DerivationOptions {
                    conclusion: a_leaf_2,
                    premises: &prem_belt,
                    rule_id: "derive-leaf-2",
                    rule_version: 1,
                    evaluation_revision: eval_rev,
                    completeness: "complete",
                },
            ),
        ],
        Vec::new(),
    )?;

    let candidates_path = temp.path().join("candidates.json");
    std::fs::write(
        &candidates_path,
        serde_json::to_string_pretty(&serde_json::json!([
            {
                "experiment_id": "exp-expensive-leaf",
                "target_records": [a_leaf_1.to_hex()],
                "oracle_kind": "unit-probe",
                "cost_units": 50,
                "expected_uncertainty_reduction_milli": 400,
                "expected_conflict_reduction_milli": 0
            },
            {
                "experiment_id": "exp-cheap-hard-core",
                "target_records": [a_hard.to_hex()],
                "oracle_kind": "crucial-benchmark",
                "cost_units": 10,
                "expected_uncertainty_reduction_milli": 500,
                "expected_conflict_reduction_milli": 0
            }
        ]))?,
    )?;

    let drifted_path = temp.path().join("drifted.json");
    std::fs::write(
        &drifted_path,
        serde_json::to_string_pretty(&serde_json::json!([a_hard.to_hex()]))?,
    )?;

    let root_str = root.to_string_lossy().to_string();
    let cand_str = candidates_path.to_string_lossy().to_string();
    let drift_str = drifted_path.to_string_lossy().to_string();

    let report = run_mneme_json(&[
        "memory",
        "plan-experiments",
        "--root",
        &root_str,
        "--scope",
        "project:voi",
        "--candidates-json",
        &cand_str,
        "--drifted-json",
        &drift_str,
    ])?;

    let debt = report["epistemicDebt"]
        .as_array()
        .ok_or("epistemicDebt array")?;
    assert_eq!(debt.len(), 4, "all 4 assertions in scope should appear");
    assert_eq!(debt[0]["recordId"], a_hard.to_hex());
    assert_eq!(debt[0]["role"], "hard-core");
    assert_eq!(debt[0]["downstreamBlastRadius"], 3);
    assert_eq!(debt[0]["independentSupportRoots"], 1);
    assert_eq!(debt[0]["nEff"], 1);
    assert_eq!(debt[0]["isRegimeDrifted"], true);

    let belt_item = debt
        .iter()
        .find(|item| item["recordId"] == a_belt.to_hex())
        .ok_or("belt item")?;
    assert_eq!(belt_item["role"], "protective-belt");
    assert_eq!(belt_item["downstreamBlastRadius"], 2);

    let ranked = report["rankedExperiments"]
        .as_array()
        .ok_or("rankedExperiments array")?;
    assert_eq!(ranked.len(), 2);
    assert_eq!(ranked[0]["experimentId"], "exp-cheap-hard-core");
    assert_eq!(ranked[0]["resolvesHardCore"], true);
    assert_eq!(ranked[0]["impactedDownstreamCount"], 3);
    assert_eq!(ranked[0]["voiNum"], 200);
    assert_eq!(ranked[0]["voiDenom"], 1);

    assert_eq!(ranked[1]["experimentId"], "exp-expensive-leaf");
    assert_eq!(ranked[1]["resolvesHardCore"], false);
    assert_eq!(ranked[1]["impactedDownstreamCount"], 0);
    assert_eq!(ranked[1]["voiNum"], 8);
    assert_eq!(ranked[1]["voiDenom"], 1);

    Ok(())
}

#[test]
fn decompose_disagreement_separates_informational_axiomatic_and_regime()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let sc_aumann = scope("aumann")?;
    let assertion_id = rid(0x50);
    let src_1 = rid(0x61);
    let src_2 = rid(0x62);
    let ev_1 = rid(0x71);
    let ev_2 = rid(0x72);

    // Workspace A: only ev_1 supports assertion_id.
    let root_a = temp.path().join("ws-a");
    let mut ws_a = create_workspace(&root_a)?;
    seed_entity(&mut ws_a, &sc_aumann, "entity-a")?;
    commit_source(
        &mut ws_a,
        &sc_aumann,
        "src-1",
        src_1,
        rev(0x61),
        b"shared observation one",
    )?;
    commit_batch(
        &mut ws_a,
        &sc_aumann,
        "assert-a",
        vec![
            build_assertion_draft(
                &sc_aumann,
                assertion_id,
                rev(0x50),
                "latency",
                "ok",
                &[ev_1],
            ),
            build_evidence_draft(
                &sc_aumann,
                ev_1,
                rev(0x71),
                assertion_id,
                src_1,
                rev(0x61),
                mneme_memory::SupportRelation::Supports,
            ),
        ],
        Vec::new(),
    )?;

    // Workspace B: both ev_1 and ev_2 support assertion_id.
    let root_b = temp.path().join("ws-b");
    let mut ws_b = create_workspace(&root_b)?;
    seed_entity(&mut ws_b, &sc_aumann, "entity-b")?;
    commit_source(
        &mut ws_b,
        &sc_aumann,
        "src-1",
        src_1,
        rev(0x61),
        b"shared observation one",
    )?;
    commit_source(
        &mut ws_b,
        &sc_aumann,
        "src-2",
        src_2,
        rev(0x62),
        b"private observation two",
    )?;
    commit_batch(
        &mut ws_b,
        &sc_aumann,
        "assert-b",
        vec![
            build_assertion_draft(
                &sc_aumann,
                assertion_id,
                rev(0x50),
                "latency",
                "ok",
                &[ev_1, ev_2],
            ),
            build_evidence_draft(
                &sc_aumann,
                ev_1,
                rev(0x71),
                assertion_id,
                src_1,
                rev(0x61),
                mneme_memory::SupportRelation::Supports,
            ),
            build_evidence_draft(
                &sc_aumann,
                ev_2,
                rev(0x72),
                assertion_id,
                src_2,
                rev(0x62),
                mneme_memory::SupportRelation::Supports,
            ),
        ],
        Vec::new(),
    )?;

    let root_a_str = root_a.to_string_lossy().to_string();
    let root_b_str = root_b.to_string_lossy().to_string();
    let assertion_hex = assertion_id.to_hex();

    // 1. InformationalResolvable across two workspaces.
    let info_report = run_mneme_json(&[
        "memory",
        "decompose-disagreement",
        "--root",
        &root_a_str,
        "--scope",
        "project:aumann",
        "--assertion",
        &assertion_hex,
        "--root-b",
        &root_b_str,
        "--scope-b",
        "project:aumann",
    ])?;
    assert_eq!(
        info_report["classification"]["kind"],
        "informational-resolvable"
    );
    assert_eq!(
        info_report["classification"]["missingForA"],
        serde_json::json!([ev_2.to_hex()])
    );
    assert_eq!(
        info_report["classification"]["missingForB"],
        serde_json::json!([])
    );
    assert_eq!(info_report["classification"]["pooledStance"], "supported");
    assert_eq!(
        info_report["sharedEvidence"],
        serde_json::json!([ev_1.to_hex()])
    );

    // 2. RegimeDivergent when differing operating regimes are supplied.
    let regime_report = run_mneme_json(&[
        "memory",
        "decompose-disagreement",
        "--root",
        &root_a_str,
        "--scope",
        "project:aumann",
        "--assertion",
        &assertion_hex,
        "--root-b",
        &root_b_str,
        "--scope-b",
        "project:aumann",
        "--regime-a",
        "kernel-6.12",
        "--regime-b",
        "kernel-6.14",
    ])?;
    assert_eq!(regime_report["classification"]["kind"], "regime-divergent");
    assert_eq!(regime_report["classification"]["regimeA"], "kernel-6.12");
    assert_eq!(regime_report["classification"]["regimeB"], "kernel-6.14");

    // 3. AxiomaticIrreducible across two scopes in one workspace:
    //    scope alpha holds independent support, scope beta holds independent challenge;
    //    pooling both produces an irreducible 1-vs-1 conflict.
    let root_shared = temp.path().join("ws-shared");
    let mut ws_shared = create_workspace(&root_shared)?;
    let sc_shared = scope("shared")?;
    let sc_alpha = scope("alpha")?;
    let sc_beta = scope("beta")?;
    let shared_assertion = rid(0x80);
    let src_alpha = rid(0x81);
    let src_beta = rid(0x82);
    let ev_alpha = rid(0x83);
    let ev_beta = rid(0x84);

    seed_entity(&mut ws_shared, &sc_shared, "entity-shared")?;
    commit_source(
        &mut ws_shared,
        &sc_alpha,
        "src-alpha",
        src_alpha,
        rev(0x81),
        b"alpha supports the claim",
    )?;
    commit_source(
        &mut ws_shared,
        &sc_beta,
        "src-beta",
        src_beta,
        rev(0x82),
        b"beta challenges the claim",
    )?;
    commit_batch(
        &mut ws_shared,
        &sc_shared,
        "assert-shared-init",
        vec![build_assertion_draft(
            &sc_shared,
            shared_assertion,
            rev(0x80),
            "invariant",
            "holds",
            &[],
        )],
        Vec::new(),
    )?;
    commit_batch(
        &mut ws_shared,
        &sc_alpha,
        "ev-alpha",
        vec![build_evidence_draft(
            &sc_alpha,
            ev_alpha,
            rev(0x83),
            shared_assertion,
            src_alpha,
            rev(0x81),
            mneme_memory::SupportRelation::Supports,
        )],
        Vec::new(),
    )?;
    commit_batch(
        &mut ws_shared,
        &sc_beta,
        "ev-beta",
        vec![build_evidence_draft(
            &sc_beta,
            ev_beta,
            rev(0x84),
            shared_assertion,
            src_beta,
            rev(0x82),
            mneme_memory::SupportRelation::Challenges,
        )],
        Vec::new(),
    )?;
    let mut updated_shared = build_assertion_draft(
        &sc_shared,
        shared_assertion,
        rev(0x85),
        "invariant",
        "holds",
        &[ev_alpha, ev_beta],
    );
    updated_shared.predecessor = Some(rev(0x80));
    commit_batch(
        &mut ws_shared,
        &sc_shared,
        "assert-shared-link",
        vec![updated_shared],
        Vec::new(),
    )?;

    let root_shared_str = root_shared.to_string_lossy().to_string();
    let shared_hex = shared_assertion.to_hex();
    let axiomatic_report = run_mneme_json(&[
        "memory",
        "decompose-disagreement",
        "--root",
        &root_shared_str,
        "--scope",
        "project:alpha",
        "--scope-b",
        "project:beta",
        "--assertion",
        &shared_hex,
    ])?;
    assert_eq!(
        axiomatic_report["classification"]["kind"],
        "axiomatic-irreducible"
    );
    assert_eq!(axiomatic_report["classification"]["stanceA"], "supported");
    assert_eq!(axiomatic_report["classification"]["stanceB"], "challenged");
    assert!(
        axiomatic_report["classification"]["pooledConflictMilli"]
            .as_u64()
            .unwrap_or(0)
            > 0,
        "pooled conflict should be strictly positive"
    );

    Ok(())
}
