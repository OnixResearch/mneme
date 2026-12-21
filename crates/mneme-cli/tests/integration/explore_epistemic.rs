//! Integration test harness for Mneme Explore epistemic capabilities:
//! - Capability #2: Interactive Counterfactuals ("Assume False" blast radius + "Why Not?")
//! - Capability #6: Epistemic Time-Lapse (Belief Weather Map)

#[path = "../../src/explorecmd/counterfactual.rs"]
pub mod counterfactual;

#[path = "../../src/explorecmd/timelapse.rs"]
pub mod timelapse;

#[test]
fn counterfactual_rejects_out_of_scope_target_without_mutating() -> Result<(), String> {
    let temp = tempfile::tempdir().map_err(|err| err.to_string())?;
    let root = temp.path().join("vault");
    let mut ws = mneme_store::Workspace::create(
        &root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_700_000_000_000_000_000),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .map_err(|err| err.to_string())?;

    let scope_a = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "scope-a")
        .map_err(|msg| msg.to_owned())?;
    let scope_b = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "scope-b")
        .map_err(|msg| msg.to_owned())?;

    let entity_id = mneme_core::RecordId::from_bytes([0x0a; 16]);
    let src_id = mneme_core::RecordId::from_bytes([0x1a; 16]);
    let src_rev = mneme_core::RevisionId::from_bytes([0x1a; 16]);
    let ev_id = mneme_core::RecordId::from_bytes([0x2a; 16]);
    let a_id = mneme_core::RecordId::from_bytes([0x3a; 16]);

    let (src_draft, src_blob) = mneme_memory::build_source(
        src_id,
        src_rev,
        &scope_a,
        mneme_memory::SourceOptions {
            bytes: b"Scope A evidence",
            media_type: "text/plain",
            entity: Some(entity_id),
            path_hint: Some("a.txt"),
        },
    )
    .map_err(|err| err.to_string())?;
    let ev_draft = mneme_memory::build_evidence(
        ev_id,
        mneme_core::RevisionId::from_bytes([0x2a; 16]),
        &scope_a,
        mneme_memory::EvidenceOptions {
            assertion: a_id,
            source: src_id,
            source_revision: src_rev,
            span: None,
            anchor: Some("scope-a-evidence"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let a_draft = mneme_memory::build_proposed_assertion(
        a_id,
        mneme_core::RevisionId::from_bytes([0x3a; 16]),
        &scope_a,
        mneme_memory::ProposedAssertionOptions {
            subject: entity_id,
            predicate: "status",
            value: mneme_core::Value::string("active"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "author",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[mneme_core::Reference::local(
                ev_id,
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    let mut entity_payload = std::collections::BTreeMap::new();
    entity_payload.insert(
        mneme_core::Symbol::from("entity-type"),
        mneme_core::Value::symbol("concept"),
    );
    entity_payload.insert(
        mneme_core::Symbol::from("label"),
        mneme_core::Value::string("NodeA"),
    );
    entity_payload.insert(
        mneme_core::Symbol::from("properties"),
        mneme_core::Value::dictionary(std::collections::BTreeMap::new()),
    );
    let entity_draft = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: entity_id,
        revision_id: mneme_core::RevisionId::from_bytes([0x0a; 16]),
        predecessor: None,
        scope: scope_a.clone(),
        payload: mneme_core::Payload::new(entity_payload),
    };

    let base = ws.current_revision().map_err(|err| err.to_string())?;
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "author".to_owned(),
        scope: scope_a.clone(),
        idempotency_key: "seed-scope-a".to_owned(),
        records: vec![entity_draft, src_draft, ev_draft, a_draft],
        source_blobs: vec![src_blob],
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .map_err(|err| err.to_string())?;
    drop(ws);

    let wrong_scope = counterfactual::compute_counterfactual(&counterfactual::CounterfactualArgs {
        root: root.clone(),
        scope: scope_b.to_string(),
        assume_false: a_id.to_hex(),
        at: Some("2023-11-14T22:13:20Z".to_owned()),
        max_ancestry_nodes: Some(512),
    });
    assert!(wrong_scope.is_err());

    let right_scope =
        counterfactual::compute_counterfactual(&counterfactual::CounterfactualArgs {
            root,
            scope: scope_a.to_string(),
            assume_false: a_id.to_hex(),
            at: Some("2023-11-14T22:13:20Z".to_owned()),
            max_ancestry_nodes: Some(512),
        })?;
    assert_eq!(right_scope["target"]["recordId"], a_id.to_hex());
    assert_eq!(right_scope["target"]["validAtEvalTime"], true);
    Ok(())
}

#[test]
fn timelapse_partial_window_seeds_predecessor_state_and_validates_bounds() -> Result<(), String> {
    let temp = tempfile::tempdir().map_err(|err| err.to_string())?;
    let root = temp.path().join("vault");
    let mut ws = mneme_store::Workspace::create(
        &root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_700_000_000_000_000_000),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .map_err(|err| err.to_string())?;

    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "partial-window")
        .map_err(|msg| msg.to_owned())?;
    let entity_id = mneme_core::RecordId::from_bytes([0x0b; 16]);
    let src_id = mneme_core::RecordId::from_bytes([0x1b; 16]);
    let src_rev = mneme_core::RevisionId::from_bytes([0x1b; 16]);
    let ev_id = mneme_core::RecordId::from_bytes([0x2b; 16]);
    let a_id = mneme_core::RecordId::from_bytes([0x3b; 16]);
    let dec_id = mneme_core::RecordId::from_bytes([0x4b; 16]);

    let (src_draft, src_blob) = mneme_memory::build_source(
        src_id,
        src_rev,
        &scope,
        mneme_memory::SourceOptions {
            bytes: b"Window seed",
            media_type: "text/plain",
            entity: Some(entity_id),
            path_hint: Some("seed.txt"),
        },
    )
    .map_err(|err| err.to_string())?;
    let ev_draft = mneme_memory::build_evidence(
        ev_id,
        mneme_core::RevisionId::from_bytes([0x2b; 16]),
        &scope,
        mneme_memory::EvidenceOptions {
            assertion: a_id,
            source: src_id,
            source_revision: src_rev,
            span: None,
            anchor: Some("window-seed"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let a_draft = mneme_memory::build_proposed_assertion(
        a_id,
        mneme_core::RevisionId::from_bytes([0x3b; 16]),
        &scope,
        mneme_memory::ProposedAssertionOptions {
            subject: entity_id,
            predicate: "ready",
            value: mneme_core::Value::string("yes"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "author",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[mneme_core::Reference::local(
                ev_id,
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    let mut entity_payload = std::collections::BTreeMap::new();
    entity_payload.insert(
        mneme_core::Symbol::from("entity-type"),
        mneme_core::Value::symbol("concept"),
    );
    entity_payload.insert(
        mneme_core::Symbol::from("label"),
        mneme_core::Value::string("SeedNode"),
    );
    entity_payload.insert(
        mneme_core::Symbol::from("properties"),
        mneme_core::Value::dictionary(std::collections::BTreeMap::new()),
    );
    let entity_draft = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: entity_id,
        revision_id: mneme_core::RevisionId::from_bytes([0x0b; 16]),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new(entity_payload),
    };

    // Seq 1: propose assertion
    let base = ws.current_revision().map_err(|err| err.to_string())?;
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "author".to_owned(),
        scope: scope.clone(),
        idempotency_key: "seq1-propose".to_owned(),
        records: vec![entity_draft, src_draft, ev_draft, a_draft],
        source_blobs: vec![src_blob],
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .map_err(|err| err.to_string())?;

    // Seq 2: accept assertion
    let base = ws.current_revision().map_err(|err| err.to_string())?;
    let snap = ws.snapshot_at(base, None).map_err(|err| err.to_string())?;
    let env = snap
        .records
        .iter()
        .find(|rec| rec.record_id == a_id)
        .cloned()
        .ok_or_else(|| "missing assertion".to_owned())?;
    let dec = mneme_memory::build_decision(
        dec_id,
        mneme_core::RevisionId::from_bytes([0x4b; 16]),
        &scope,
        mneme_memory::DecisionOptions {
            kind: mneme_memory::DecisionKind::Acceptance,
            target: a_id,
            actor: "reviewer",
            policy: "review/v1",
            input_revision: base,
            outcome: "accepted",
            rationale: "ok",
            evidence: &[],
            related: &[],
        },
    );
    let accepted = mneme_memory::build_assertion_revision(
        &env,
        mneme_core::RevisionId::from_bytes([0x5b; 16]),
        mneme_core::Lifecycle::Accepted,
        mneme_core::Reference::local(dec_id, mneme_core::RecordKind::Decision),
        None,
    );
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "reviewer".to_owned(),
        scope: scope.clone(),
        idempotency_key: "seq2-accept".to_owned(),
        records: vec![dec, accepted],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .map_err(|err| err.to_string())?;
    drop(ws);

    // Asking only for seq 2..=2 should show promoted=[a_id] and ignited=[] because seq 1 already had a_id!
    let partial = timelapse::compute_timelapse(&timelapse::TimelapseArgs {
        root: root.clone(),
        scope: scope.to_string(),
        from_seq: Some(2),
        to_seq: Some(2),
        max_steps: 10,
    })?;
    let steps = partial["steps"]
        .as_array()
        .ok_or_else(|| "steps should be array".to_owned())?;
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0]["sequence"], 2);
    assert_eq!(
        steps[0]["ignited"]
            .as_array()
            .ok_or_else(|| "ignited array".to_owned())?
            .len(),
        0
    );
    assert_eq!(
        steps[0]["promoted"]
            .as_array()
            .ok_or_else(|| "promoted array".to_owned())?
            .len(),
        1
    );

    // Invalid bounds rejected cleanly.
    let bad_steps = timelapse::compute_timelapse(&timelapse::TimelapseArgs {
        root: root.clone(),
        scope: scope.to_string(),
        from_seq: None,
        to_seq: None,
        max_steps: 0,
    });
    assert!(bad_steps.is_err());

    let bad_range = timelapse::compute_timelapse(&timelapse::TimelapseArgs {
        root,
        scope: scope.to_string(),
        from_seq: Some(2),
        to_seq: Some(1),
        max_steps: 10,
    });
    assert!(bad_range.is_err());
    Ok(())
}

#[test]
fn why_not_explains_missing_witness_defeater_and_derived_atom() -> Result<(), String> {
    let temp = tempfile::tempdir().map_err(|err| err.to_string())?;
    let root = temp.path().join("vault");
    let mut ws = mneme_store::Workspace::create(
        &root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_700_000_000_000_000_000),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .map_err(|err| err.to_string())?;
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "whynot-test")
        .map_err(|msg| msg.to_owned())?;

    let rid = |seed: u8| mneme_core::RecordId::from_bytes([seed; 16]);
    let rev = |seed: u8| mneme_core::RevisionId::from_bytes([seed; 16]);
    let (e_hyp, e_block, e_fix, e_fix2) = (rid(0x01), rid(0x02), rid(0x03), rid(0x04));

    let make_entity = |seed: u8, label: &str| mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: rid(seed),
        revision_id: rev(seed),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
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
                mneme_core::Value::dictionary(Vec::new()),
            ),
        ]),
    };
    let make_rel = |seed: u8, rtype: &str, from: mneme_core::RecordId, to: mneme_core::RecordId| {
        mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Relation,
            record_id: rid(seed),
            revision_id: rev(seed),
            predecessor: None,
            scope: scope.clone(),
            payload: mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("relation-type"),
                    mneme_core::Value::symbol(rtype),
                ),
                (
                    mneme_core::Symbol::from("from"),
                    mneme_core::Reference::local(from, mneme_core::RecordKind::Entity).to_value(),
                ),
                (
                    mneme_core::Symbol::from("to"),
                    mneme_core::Reference::local(to, mneme_core::RecordKind::Entity).to_value(),
                ),
                (
                    mneme_core::Symbol::from("properties"),
                    mneme_core::Value::dictionary([(
                        mneme_core::Value::symbol("status"),
                        mneme_core::Value::symbol("accepted"),
                    )]),
                ),
            ]),
        }
    };

    let base = ws.current_revision().map_err(|err| err.to_string())?;
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "author".to_owned(),
        scope: scope.clone(),
        idempotency_key: "seed-whynot".to_owned(),
        records: vec![
            make_entity(0x01, "Hypothesis"),
            make_entity(0x02, "Blocker"),
            make_entity(0x03, "MitigationRetested"),
            make_entity(0x04, "MitigationMissing"),
            make_rel(0x11, "blocked_by", e_hyp, e_block),
            make_rel(0x12, "retested_with", e_hyp, e_fix),
            make_rel(0x13, "mitigates", e_fix, e_block),
        ],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .map_err(|err| err.to_string())?;
    drop(ws);

    let dict = |entries: Vec<(&str, mneme_core::Value)>| {
        mneme_core::Value::dictionary(
            entries
                .into_iter()
                .map(|(k, v)| (mneme_core::Value::symbol(k), v)),
        )
    };
    let var = |name: &str| {
        dict(vec![
            ("kind", mneme_core::Value::symbol("variable")),
            ("name", mneme_core::Value::string(name)),
        ])
    };
    let sym = |name: &str| {
        dict(vec![
            ("kind", mneme_core::Value::symbol("constant")),
            ("value", mneme_core::Value::symbol(name)),
        ])
    };
    let atom = |pred: &str, terms: Vec<mneme_core::Value>| {
        dict(vec![
            ("predicate", mneme_core::Value::string(pred)),
            ("terms", mneme_core::Value::sequence(terms)),
        ])
    };
    let pos = |pred: &str, terms: Vec<mneme_core::Value>| {
        dict(vec![
            ("kind", mneme_core::Value::symbol("positive")),
            ("atom", atom(pred, terms)),
        ])
    };
    let neg = |pred: &str, terms: Vec<mneme_core::Value>| {
        dict(vec![
            ("kind", mneme_core::Value::symbol("negative")),
            ("atom", atom(pred, terms)),
        ])
    };

    let rules_doc = mneme_core::encode_document(&dict(vec![
        ("id", mneme_core::Value::string("explore-whynot-rules")),
        ("version", mneme_core::Value::string("1")),
        ("schema-version", mneme_core::Value::integer(3)),
        (
            "base-predicates",
            dict(vec![("relation", mneme_core::Value::integer(3))]),
        ),
        (
            "complete-predicates",
            mneme_core::Value::sequence(vec![
                mneme_core::Value::string("relation"),
                mneme_core::Value::string("retested"),
            ]),
        ),
        (
            "rules",
            mneme_core::Value::sequence(vec![
                dict(vec![
                    ("id", mneme_core::Value::string("rule-retested")),
                    ("head", atom("retested", vec![var("H"), var("X")])),
                    (
                        "body",
                        mneme_core::Value::sequence(vec![pos(
                            "relation",
                            vec![sym("retested_with"), var("H"), var("X")],
                        )]),
                    ),
                ]),
                dict(vec![
                    ("id", mneme_core::Value::string("rule-ready-candidate")),
                    (
                        "head",
                        atom("ready_candidate", vec![var("H"), var("B"), var("X")]),
                    ),
                    (
                        "body",
                        mneme_core::Value::sequence(vec![
                            pos("relation", vec![sym("blocked_by"), var("H"), var("B")]),
                            pos("relation", vec![sym("mitigates"), var("X"), var("B")]),
                            neg("retested", vec![var("H"), var("X")]),
                        ]),
                    ),
                ]),
            ]),
        ),
    ]));
    let rules_path = temp.path().join("rules.json");
    std::fs::write(&rules_path, rules_doc.to_string()).map_err(|err| err.to_string())?;

    // Case 1: Blocked by undefeated negation defeater `retested(e_hyp, e_fix)`.
    let defeated = counterfactual::compute_why_not(&counterfactual::WhyNotArgs {
        root: root.clone(),
        scope: scope.to_string(),
        rules: rules_path.clone(),
        predicate: "ready_candidate".to_owned(),
        terms: vec![
            format!("record:{}", e_hyp.to_hex()),
            format!("record:{}", e_block.to_hex()),
            format!("record:{}", e_fix.to_hex()),
        ],
        at: None,
        max_work: None,
        max_depth: None,
        max_reasons: None,
        build_max_work: None,
        build_max_rows: None,
    })?;
    assert_eq!(defeated["predicate"], "ready_candidate");
    assert_eq!(defeated["derived"], false);
    assert_eq!(defeated["status"], "missing");
    assert!(
        !defeated["undefeatedDefeaters"]
            .as_array()
            .ok_or_else(|| "undefeatedDefeaters array".to_owned())?
            .is_empty()
    );
    assert!(
        defeated["blockingRules"]
            .as_array()
            .ok_or_else(|| "blockingRules array".to_owned())?
            .iter()
            .any(|rule| rule["ruleId"] == "rule-ready-candidate")
    );

    // Case 2: Blocked by missing positive witness `mitigates(e_fix2, e_block)`.
    let missing_witness = counterfactual::compute_why_not(&counterfactual::WhyNotArgs {
        root: root.clone(),
        scope: scope.to_string(),
        rules: rules_path.clone(),
        predicate: "ready_candidate".to_owned(),
        terms: vec![
            format!("record:{}", e_hyp.to_hex()),
            format!("record:{}", e_block.to_hex()),
            format!("record:{}", e_fix2.to_hex()),
        ],
        at: None,
        max_work: None,
        max_depth: None,
        max_reasons: None,
        build_max_work: None,
        build_max_rows: None,
    })?;
    assert_eq!(missing_witness["derived"], false);
    assert!(
        !missing_witness["missingWitnesses"]
            .as_array()
            .ok_or_else(|| "missingWitnesses array".to_owned())?
            .is_empty()
    );

    // Case 3: Actually derived atom (`retested(e_hyp, e_fix)`) reports derived=true!
    let present = counterfactual::compute_why_not(&counterfactual::WhyNotArgs {
        root,
        scope: scope.to_string(),
        rules: rules_path,
        predicate: "retested".to_owned(),
        terms: vec![
            format!("record:{}", e_hyp.to_hex()),
            format!("record:{}", e_fix.to_hex()),
        ],
        at: None,
        max_work: None,
        max_depth: None,
        max_reasons: None,
        build_max_work: None,
        build_max_rows: None,
    })?;
    assert_eq!(present["derived"], true);
    assert_eq!(present["status"], "present");
    Ok(())
}
