//! Thorough unit and multi-vault tests for all 7 headless exploration modules.

use super::*;

fn test_scope(local: &str) -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, local).expect("valid scope")
}

fn record_id(seed: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([seed; 16])
}

fn revision_id(seed: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([seed; 16])
}

fn create_workspace(root: &std::path::Path) -> mneme_store::Workspace {
    mneme_store::Workspace::create(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("create workspace")
}

fn read_head(root: &std::path::Path) -> (u64, mneme_core::WorkspaceRevisionId) {
    let ws = open_read_only(root).expect("read-only open");
    (
        ws.current_sequence().expect("seq"),
        ws.current_revision().expect("rev"),
    )
}

fn entity_draft(
    id: mneme_core::RecordId,
    rev: mneme_core::RevisionId,
    scope: &mneme_core::ScopeId,
    entity_type: &str,
    label: &str,
    external_id: Option<&str>,
) -> mneme_store::RecordDraft {
    let mut properties = std::collections::BTreeMap::new();
    if let Some(ext) = external_id {
        properties.insert(
            mneme_core::Value::symbol("external-id"),
            mneme_core::Value::string(ext),
        );
    }
    let fields = vec![
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol(entity_type),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(label),
        ),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::Dictionary(properties),
        ),
    ];
    mneme_store::RecordDraft {
        schema_version: 2,
        kind: mneme_core::RecordKind::Entity,
        record_id: id,
        revision_id: rev,
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new(fields),
    }
}

fn commit_records(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    key: &str,
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
) -> mneme_core::WorkspaceRevisionId {
    let mut ws = mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("open writable");
    let mut engine = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
    engine
        .commit(mneme_memory::Batch {
            actor: "test-actor".to_owned(),
            scope: scope.clone(),
            idempotency_key: key.to_owned(),
            records,
            source_blobs,
            publications: Vec::new(),
        })
        .expect("commit batch")
        .revision
}

struct AssertionTransition<'a> {
    key: &'a str,
    assertion_id: mneme_core::RecordId,
    new_rev: mneme_core::RevisionId,
    decision_id: mneme_core::RecordId,
    decision_rev: mneme_core::RevisionId,
    decision_kind: mneme_memory::DecisionKind,
    lifecycle: mneme_core::Lifecycle,
    outcome: &'a str,
    evidence: &'a [mneme_core::Reference],
}

fn transition_assertion(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    transition: AssertionTransition<'_>,
) -> mneme_core::WorkspaceRevisionId {
    let ws = open_read_only(root).expect("open ro");
    let base_rev = ws.current_revision().expect("base rev");
    let current = ws
        .current_record(transition.assertion_id)
        .expect("read record")
        .expect("assertion exists");
    drop(ws);

    let decision = mneme_memory::build_decision(
        transition.decision_id,
        transition.decision_rev,
        scope,
        mneme_memory::DecisionOptions {
            kind: transition.decision_kind,
            target: transition.assertion_id,
            actor: "test-actor",
            policy: "policy/v1",
            input_revision: base_rev,
            outcome: transition.outcome,
            rationale: "test lifecycle transition",
            evidence: transition.evidence,
            related: &[],
        },
    );
    let decision_ref =
        mneme_core::Reference::local(transition.decision_id, mneme_core::RecordKind::Decision);
    let updated = mneme_memory::build_assertion_revision(
        &current,
        transition.new_rev,
        transition.lifecycle,
        decision_ref,
        None,
    );
    commit_records(
        root,
        scope,
        transition.key,
        vec![decision, updated],
        Vec::new(),
    )
}

// ---------------------------------------------------------------------------
// Capability #1: Vault Atlas + Federated Cross-Vault Resonance Rail
// ---------------------------------------------------------------------------

#[test]
fn atlas_loads_inspects_peer_vaults_and_tolerates_missing_paths() {
    let temp = tempfile::tempdir().expect("tempdir");
    let alpha_root = temp.path().join("alpha");
    let beta_root = temp.path().join("beta");
    let missing_root = temp.path().join("missing-vault");

    let scope_alpha = test_scope("alpha");
    let scope_beta = test_scope("beta");

    let alpha_vault = crate::notes::Vault::ensure(&alpha_root, "tester", scope_alpha.clone())
        .expect("ensure alpha");
    alpha_vault
        .create_note_from_source(crate::notes::creation::AuthoredNote {
            title: "Lattice Consensus",
            format: mneme_notes::Format::AsciiDoc,
            source: "= Lattice Consensus\n\nByzantine quorum monotonicity and CALM barriers.\n",
        })
        .expect("alpha note");

    let beta_vault =
        crate::notes::Vault::ensure(&beta_root, "tester", scope_beta.clone()).expect("ensure beta");
    beta_vault
        .create_note_from_source(crate::notes::creation::AuthoredNote {
            title: "Distributed Barriers",
            format: mneme_notes::Format::AsciiDoc,
            source: "= Distributed Barriers\n\nMonotonicity under federated consensus protocols.\n",
        })
        .expect("beta note");

    let atlas_path = temp.path().join("vaults.json");
    let atlas_json = serde_json::json!({
        "vaults": [
            { "name": "beta", "path": beta_root, "scopes": ["project:beta"], "role": "peer" },
            { "name": "alpha", "path": alpha_root, "scopes": ["project:alpha"], "role": "primary" },
            { "name": "offline", "path": missing_root, "scopes": [], "role": "archive" }
        ]
    });
    std::fs::write(
        &atlas_path,
        serde_json::to_string_pretty(&atlas_json).expect("json"),
    )
    .expect("write atlas");

    let loaded = VaultAtlas::load_from_path(&atlas_path).expect("load atlas");
    assert_eq!(loaded.vaults.len(), 3);

    let before_beta = read_head(&beta_root);
    let summaries = inspect_atlas(&loaded);
    assert_eq!(summaries.len(), 3);
    assert_eq!(summaries[0].name, "alpha");
    assert_eq!(summaries[0].status, VaultStatusKind::Available);
    assert_eq!(summaries[0].document_count, 1);

    assert_eq!(summaries[1].name, "beta");
    assert_eq!(summaries[1].status, VaultStatusKind::Available);
    assert_eq!(summaries[1].document_count, 1);

    assert_eq!(summaries[2].name, "offline");
    assert_eq!(summaries[2].status, VaultStatusKind::Unavailable);
    assert!(summaries[2].unavailable_reason.is_some());

    // Strict read-only invariant.
    assert_eq!(read_head(&beta_root), before_beta);
}

#[test]
fn federated_resonance_ranks_external_id_and_lexical_bridges_deterministically() {
    let temp = tempfile::tempdir().expect("tempdir");
    let local_root = temp.path().join("local");
    let peer_a_root = temp.path().join("peer-a");
    let peer_b_root = temp.path().join("peer-b");

    let scope = test_scope("research");

    let local_vault =
        crate::notes::Vault::ensure(&local_root, "tester", scope.clone()).expect("local");
    let local_doc = local_vault
        .create_note_from_source(crate::notes::creation::AuthoredNote {
            title: "Hansson Contraction",
            format: mneme_notes::Format::AsciiDoc,
            source: "= Hansson Contraction\n\nKernel contraction with epistemic entrenchment over hypergraphs.\n",
        })
        .expect("local doc");
    commit_records(
        &local_root,
        &scope,
        "local-ext-entity",
        vec![entity_draft(
            record_id(0x01),
            revision_id(0x01),
            &scope,
            "paper",
            "Hansson Contraction",
            Some("doi:10.1000/hansson-1994"),
        )],
        Vec::new(),
    );

    let peer_a_vault =
        crate::notes::Vault::ensure(&peer_a_root, "tester", scope.clone()).expect("peer a");
    peer_a_vault
        .create_note_from_source(crate::notes::creation::AuthoredNote {
            title: "Belief Revision Survey",
            format: mneme_notes::Format::AsciiDoc,
            source: "= Belief Revision Survey\n\nDiscusses Hansson Contraction and epistemic entrenchment incisions.\n",
        })
        .expect("peer a doc");
    commit_records(
        &peer_a_root,
        &scope,
        "peer-a-ext-entity",
        vec![entity_draft(
            record_id(0x02),
            revision_id(0x02),
            &scope,
            "paper",
            "Kernel Contraction Paper",
            Some("doi:10.1000/hansson-1994"),
        )],
        Vec::new(),
    );

    let peer_b_vault =
        crate::notes::Vault::ensure(&peer_b_root, "tester", scope.clone()).expect("peer b");
    peer_b_vault
        .create_note_from_source(crate::notes::creation::AuthoredNote {
            title: "Hypergraph Notes",
            format: mneme_notes::Format::AsciiDoc,
            source: "= Hypergraph Notes\n\nNotes on hypergraphs and graph algorithms.\n",
        })
        .expect("peer b doc");

    let atlas = VaultAtlas {
        vaults: vec![
            VaultEntry {
                name: "peer-a".to_owned(),
                path: peer_a_root.clone(),
                scopes: vec![scope.to_string()],
                role: Some("peer".to_owned()),
            },
            VaultEntry {
                name: "peer-b".to_owned(),
                path: peer_b_root.clone(),
                scopes: vec![scope.to_string()],
                role: Some("peer".to_owned()),
            },
            VaultEntry {
                name: "offline".to_owned(),
                path: temp.path().join("absent"),
                scopes: Vec::new(),
                role: None,
            },
        ],
    };

    let head_a_before = read_head(&peer_a_root);
    let head_b_before = read_head(&peer_b_root);

    let report = query_resonance(&ResonanceRequest {
        target: ResonanceTarget::Document {
            root: local_root.clone(),
            scope: scope.clone(),
            document: local_doc,
        },
        atlas: atlas.clone(),
        scope_filter: None,
        limit: 12,
        exclude_vault_name: None,
    })
    .expect("resonance query");

    assert_eq!(report.vaults_scanned, 2);
    assert_eq!(report.vaults_unavailable, vec!["offline".to_owned()]);
    assert!(!report.hits.is_empty());
    // Highest hit should be the exact external-id bridge in peer-a.
    assert_eq!(report.hits[0].vault, "peer-a");
    assert!(
        report.hits[0]
            .reasons
            .iter()
            .any(|reason| reason.contains("shared external id"))
    );
    // Repeat query must be byte-for-byte deterministic.
    let report_repeat = query_resonance(&ResonanceRequest {
        target: ResonanceTarget::Document {
            root: local_root,
            scope,
            document: local_doc,
        },
        atlas,
        scope_filter: None,
        limit: 12,
        exclude_vault_name: None,
    })
    .expect("repeat resonance");
    assert_eq!(report, report_repeat);

    assert_eq!(read_head(&peer_a_root), head_a_before);
    assert_eq!(read_head(&peer_b_root), head_b_before);
}

// ---------------------------------------------------------------------------
// Capability #2: "Assume False" Counterfactual + "Why Not?" Explain-Missing
// ---------------------------------------------------------------------------

#[test]
fn assume_false_computes_collapsed_surviving_and_affected_decisions_read_only() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path();
    let _ws = create_workspace(root);
    let scope = test_scope("counterfactual");

    let subj = record_id(0x10);
    let src_a = record_id(0x11);
    let src_a_rev = revision_id(0x11);
    let src_alt = record_id(0x12);
    let src_alt_rev = revision_id(0x12);

    let ev_a = record_id(0x21);
    let ev_alt = record_id(0x22);

    let claim_a = record_id(0x31);
    let claim_collapsed = record_id(0x32);
    let claim_surviving = record_id(0x33);

    let (src_a_draft, src_a_blob) = mneme_memory::build_source(
        src_a,
        src_a_rev,
        &scope,
        mneme_memory::SourceOptions {
            bytes: b"Primary benchmark log.",
            media_type: "text/plain",
            entity: Some(subj),
            path_hint: Some("primary.txt"),
        },
    )
    .expect("source a");
    let (src_alt_draft, src_alt_blob) = mneme_memory::build_source(
        src_alt,
        src_alt_rev,
        &scope,
        mneme_memory::SourceOptions {
            bytes: b"Independent corroboration log.",
            media_type: "text/plain",
            entity: Some(subj),
            path_hint: Some("independent.txt"),
        },
    )
    .expect("source alt");

    let ev_a_draft = mneme_memory::build_evidence(
        ev_a,
        revision_id(0x21),
        &scope,
        mneme_memory::EvidenceOptions {
            assertion: claim_a,
            source: src_a,
            source_revision: src_a_rev,
            span: None,
            anchor: Some("l1"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let ev_alt_draft = mneme_memory::build_evidence(
        ev_alt,
        revision_id(0x22),
        &scope,
        mneme_memory::EvidenceOptions {
            assertion: claim_surviving,
            source: src_alt,
            source_revision: src_alt_rev,
            span: None,
            anchor: Some("l1"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );

    let ev_a_refs = [mneme_core::Reference::local(
        ev_a,
        mneme_core::RecordKind::Evidence,
    )];
    let ev_alt_refs = [mneme_core::Reference::local(
        ev_alt,
        mneme_core::RecordKind::Evidence,
    )];

    let claim_a_draft = mneme_memory::build_proposed_assertion(
        claim_a,
        revision_id(0x31),
        &scope,
        mneme_memory::ProposedAssertionOptions {
            subject: subj,
            predicate: "index-ready",
            value: mneme_core::Value::Boolean(true),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "alice",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &ev_a_refs,
            extraction: None,
            superseded_by: None,
        },
    );
    let claim_collapsed_draft = mneme_memory::build_proposed_assertion(
        claim_collapsed,
        revision_id(0x32),
        &scope,
        mneme_memory::ProposedAssertionOptions {
            subject: subj,
            predicate: "fast-lookup",
            value: mneme_core::Value::Boolean(true),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::Inference,
            asserted_by: "alice",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[],
            extraction: None,
            superseded_by: None,
        },
    );
    let claim_surviving_draft = mneme_memory::build_proposed_assertion(
        claim_surviving,
        revision_id(0x33),
        &scope,
        mneme_memory::ProposedAssertionOptions {
            subject: subj,
            predicate: "slo-met",
            value: mneme_core::Value::Boolean(true),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "bob",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &ev_alt_refs,
            extraction: None,
            superseded_by: None,
        },
    );

    let base_rev = commit_records(
        root,
        &scope,
        "cf-base",
        vec![
            entity_draft(subj, revision_id(0x10), &scope, "system", "Ledger", None),
            src_a_draft,
            src_alt_draft,
            ev_a_draft,
            ev_alt_draft,
            claim_a_draft,
            claim_collapsed_draft,
            claim_surviving_draft,
        ],
        vec![src_a_blob, src_alt_blob],
    );

    // Accept claim_a and link derivations.
    let eval_rev = transition_assertion(
        root,
        &scope,
        AssertionTransition {
            key: "cf-accept-a",
            assertion_id: claim_a,
            new_rev: revision_id(0x34),
            decision_id: record_id(0x41),
            decision_rev: revision_id(0x41),
            decision_kind: mneme_memory::DecisionKind::Acceptance,
            lifecycle: mneme_core::Lifecycle::Accepted,
            outcome: "accepted",
            evidence: &ev_a_refs,
        },
    );
    let premises = [mneme_core::Reference::local(
        claim_a,
        mneme_core::RecordKind::Assertion,
    )];
    let deriv_collapsed = mneme_memory::build_derivation(
        record_id(0x51),
        revision_id(0x51),
        &scope,
        mneme_memory::DerivationOptions {
            conclusion: claim_collapsed,
            premises: &premises,
            rule_id: "rule.fast-lookup",
            rule_version: 1,
            evaluation_revision: eval_rev,
            completeness: "complete",
        },
    );
    let deriv_surviving = mneme_memory::build_derivation(
        record_id(0x52),
        revision_id(0x52),
        &scope,
        mneme_memory::DerivationOptions {
            conclusion: claim_surviving,
            premises: &premises,
            rule_id: "rule.slo-from-index",
            rule_version: 1,
            evaluation_revision: eval_rev,
            completeness: "complete",
        },
    );
    let _ = base_rev;
    commit_records(
        root,
        &scope,
        "cf-derivs",
        vec![deriv_collapsed, deriv_surviving],
        Vec::new(),
    );

    let head_before = read_head(root);
    let report = assume_false(&AssumeFalseRequest {
        root: root.to_path_buf(),
        scope: scope.clone(),
        target: claim_a,
        max_ancestry_nodes: Some(10_000),
        max_items: 64,
    })
    .expect("assume_false");

    assert_eq!(report.target.record_id, claim_a);
    assert!(
        report
            .collapsed_assertions
            .iter()
            .any(|item| item.record_id == claim_collapsed),
        "derived assertion with no alternative support must collapse"
    );
    assert!(
        report
            .surviving_with_alt_support
            .iter()
            .any(|item| item.record_id == claim_surviving),
        "assertion with independent source root must survive"
    );
    assert!(
        report
            .affected_decisions
            .iter()
            .any(|decision| decision.target_assertion == claim_a),
        "decision accepting the contracted claim must be reported"
    );
    assert_eq!(read_head(root), head_before);
}

#[test]
fn why_not_explains_missing_and_present_datalog_atoms_read_only() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path();
    let _ws = create_workspace(root);
    let scope = test_scope("whynot");

    let e1 = record_id(0x61);
    let e2 = record_id(0x62);
    commit_records(
        root,
        &scope,
        "whynot-seed",
        vec![
            entity_draft(e1, revision_id(0x61), &scope, "concept", "Alpha", None),
            entity_draft(e2, revision_id(0x62), &scope, "concept", "Beta", None),
        ],
        Vec::new(),
    );

    // Simple positive rule: known_concept(Id) :- entity(Id, :concept, _).
    let bundle = mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "test.why-not".to_owned(),
        version: "1".to_owned(),
        schema_version: 2,
        base_predicates: std::collections::BTreeMap::from([("entity".to_owned(), 3)]),
        complete_predicates: std::collections::BTreeSet::new(),
        rules: vec![mneme_datalog::Rule {
            id: "r.known-concept".to_owned(),
            head: mneme_datalog::Atom {
                predicate: "known_concept".to_owned(),
                terms: vec![mneme_datalog::Term::var("x")],
            },
            body: vec![mneme_datalog::Literal::Positive(mneme_datalog::Atom {
                predicate: "entity".to_owned(),
                terms: vec![
                    mneme_datalog::Term::var("x"),
                    mneme_datalog::Term::constant(mneme_core::Value::symbol("concept")),
                    mneme_datalog::Term::var("label"),
                ],
            })],
            actions: Vec::new(),
            lattice_merge: None,
        }],
    });

    let head_before = read_head(root);

    let missing_report = explain_why_not(&WhyNotRequest {
        root: root.to_path_buf(),
        scope: scope.clone(),
        actor: "tester".to_owned(),
        revision: None,
        bundle: bundle.clone(),
        predicate: "known_concept".to_owned(),
        terms: vec![record_id(0x99).to_value()],
        max_work: 20_000,
        max_depth: 6,
        max_reasons: 16,
    })
    .expect("why not missing");
    assert!(!missing_report.is_derived);
    assert!(!missing_report.missing_witnesses.is_empty());
    assert!(
        missing_report
            .blocking_rules
            .iter()
            .any(|rule| rule == "r.known-concept")
    );

    let present_report = explain_why_not(&WhyNotRequest {
        root: root.to_path_buf(),
        scope,
        actor: "tester".to_owned(),
        revision: None,
        bundle,
        predicate: "known_concept".to_owned(),
        terms: vec![e1.to_value()],
        max_work: 20_000,
        max_depth: 6,
        max_reasons: 16,
    })
    .expect("why not present");
    assert!(present_report.is_derived);
    assert_eq!(read_head(root), head_before);
}

// ---------------------------------------------------------------------------
// Capability #3: Epistemic Leverage Frontier
// ---------------------------------------------------------------------------

#[test]
fn frontier_detects_tension_hotspots_bridge_sparks_and_unbound_gold() {
    let temp = tempfile::tempdir().expect("tempdir");
    let local_root = temp.path().join("local");
    let peer_root = temp.path().join("peer");
    let scope_main = test_scope("main");
    let scope_side = test_scope("side");

    let local_vault =
        crate::notes::Vault::ensure(&local_root, "tester", scope_main.clone()).expect("local");
    let gold_doc = local_vault
        .create_note_from_source(crate::notes::creation::AuthoredNote {
            title: "Dense Research Memo",
            format: mneme_notes::Format::AsciiDoc,
            source: "= Dense Research Memo\n\nDetailed synthesis of deterministic compaction, merkle manifests, retention barriers, and provenance hypergraphs.\n\nIncludes concrete latency measurements and schema migration invariants.\n",
        })
        .expect("dense note");

    let subj = record_id(0x70);
    let conflict_a = record_id(0x71);
    let conflict_b = record_id(0x72);
    let side_entity = record_id(0x73);
    commit_records(
        &local_root,
        &scope_main,
        "frontier-main",
        vec![
            entity_draft(
                subj,
                revision_id(0x70),
                &scope_main,
                "component",
                "Storage Engine",
                Some("urn:component:storage-engine"),
            ),
            mneme_memory::build_proposed_assertion(
                conflict_a,
                revision_id(0x71),
                &scope_main,
                mneme_memory::ProposedAssertionOptions {
                    subject: subj,
                    predicate: "compaction-mode",
                    value: mneme_core::Value::string("leveled"),
                    stance: mneme_memory::Stance::Affirm,
                    origin: mneme_core::Origin::AuthoredStatement,
                    asserted_by: "alice",
                    valid_time: mneme_core::ValidTime::always(),
                    evidence: &[],
                    extraction: None,
                    superseded_by: None,
                },
            ),
            mneme_memory::build_proposed_assertion(
                conflict_b,
                revision_id(0x72),
                &scope_main,
                mneme_memory::ProposedAssertionOptions {
                    subject: subj,
                    predicate: "compaction-mode",
                    value: mneme_core::Value::string("tiered"),
                    stance: mneme_memory::Stance::Affirm,
                    origin: mneme_core::Origin::AuthoredStatement,
                    asserted_by: "bob",
                    valid_time: mneme_core::ValidTime::always(),
                    evidence: &[],
                    extraction: None,
                    superseded_by: None,
                },
            ),
        ],
        Vec::new(),
    );
    transition_assertion(
        &local_root,
        &scope_main,
        AssertionTransition {
            key: "frontier-dispute-a",
            assertion_id: conflict_a,
            new_rev: revision_id(0x79),
            decision_id: record_id(0x79),
            decision_rev: revision_id(0x7a),
            decision_kind: mneme_memory::DecisionKind::ConflictResolution,
            lifecycle: mneme_core::Lifecycle::Disputed,
            outcome: "disputed",
            evidence: &[],
        },
    );
    commit_records(
        &local_root,
        &scope_side,
        "frontier-side",
        vec![entity_draft(
            side_entity,
            revision_id(0x73),
            &scope_side,
            "component",
            "Storage Engine",
            None,
        )],
        Vec::new(),
    );

    let _peer_ws = create_workspace(&peer_root);
    commit_records(
        &peer_root,
        &scope_main,
        "frontier-peer",
        vec![entity_draft(
            record_id(0x74),
            revision_id(0x74),
            &scope_main,
            "component",
            "Storage Engine Peer",
            Some("urn:component:storage-engine"),
        )],
        Vec::new(),
    );

    let atlas = VaultAtlas {
        vaults: vec![VaultEntry {
            name: "peer".to_owned(),
            path: peer_root.clone(),
            scopes: vec![scope_main.to_string()],
            role: Some("peer".to_owned()),
        }],
    };

    let report = compute_frontier(&FrontierRequest {
        root: local_root,
        scope: scope_main,
        atlas: Some(atlas),
        at: None,
        limit_per_lens: 10,
    })
    .expect("compute frontier");

    assert!(
        report
            .tension_hotspots
            .iter()
            .any(|spot| spot.record_id == conflict_a && spot.severity == TensionSeverity::High),
        "disputed low-corroboration assertion must surface as high tension hotspot"
    );
    assert!(
        report
            .near_bridge_sparks
            .iter()
            .any(|spark| spark.kind == BridgeSparkKind::SharedExternalId
                && spark.peer_vault == "peer"),
        "shared external ID across peer vault must surface as a bridge spark"
    );
    assert!(
        report
            .near_bridge_sparks
            .iter()
            .any(|spark| spark.kind == BridgeSparkKind::SharedEntityLabel
                && spark.peer_vault == "local"),
        "shared entity label across scopes must surface as a local cross-scope bridge spark"
    );
    assert!(
        report
            .unbound_gold
            .iter()
            .any(|gold| gold.document_id == gold_doc && !gold.has_entity_binding),
        "dense unbound note must surface as unbound gold"
    );
}

// ---------------------------------------------------------------------------
// Capabilities #4 & #5: Standing-Query Summary + Zoomable Glass Citations
// ---------------------------------------------------------------------------

#[test]
fn living_preview_extracts_standing_query_summaries_read_only() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path();
    let scope = test_scope("living");
    let _vault = crate::notes::Vault::ensure(root, "tester", scope.clone()).expect("vault");

    commit_records(
        root,
        &scope,
        "living-entities",
        vec![
            entity_draft(
                record_id(0x81),
                revision_id(0x81),
                &scope,
                "topic",
                "Datalog",
                None,
            ),
            entity_draft(
                record_id(0x82),
                revision_id(0x82),
                &scope,
                "topic",
                "Provenance",
                None,
            ),
        ],
        Vec::new(),
    );

    let note_source = "\
= Living Dashboard

[mneme-query, relation=topic_row, layout=table]
----
topic_row(Id, Label) :- entity(Id, _, Label).
----

[mneme-query, layout=invalid_layout]
";

    let head_before = read_head(root);
    let summary = evaluate_living_preview(root, &scope, mneme_notes::Format::AsciiDoc, note_source)
        .expect("living preview");

    assert_eq!(summary.total_queries, 2);
    assert_eq!(summary.evaluated_queries, 2);
    assert_eq!(summary.queries[0].relation, "topic_row");
    assert_eq!(summary.queries[0].status, StandingQueryStatus::Ok);
    assert!(summary.queries[0].is_inline);
    assert_eq!(summary.queries[0].row_count, 2);
    assert_eq!(summary.queries[1].status, StandingQueryStatus::Failed);
    assert_eq!(summary.failed_queries, 1);
    assert_eq!(read_head(root), head_before);
}

#[test]
fn glass_citation_resolves_exact_quote_and_detects_head_drift_and_diff() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path();
    let scope = test_scope("glass");
    let vault = crate::notes::Vault::ensure(root, "tester", scope.clone()).expect("vault");

    let initial_source =
        "= Spec Note\n\nLine one stable.\nTarget sentence version one.\nLine three stable.\n";
    let doc_id = vault
        .create_note_from_source(crate::notes::creation::AuthoredNote {
            title: "Spec Note",
            format: mneme_notes::Format::AsciiDoc,
            source: initial_source,
        })
        .expect("create doc");

    let controller = vault.open_note(doc_id).expect("open doc");
    let quote_target = "Target sentence version one.";
    let start = initial_source.find(quote_target).expect("quote offset");
    let end = start + quote_target.len();
    let selection = vault
        .select_passage(&crate::model::research::Select {
            document: doc_id.to_hex(),
            view: "editor".to_owned(),
            view_generation: 1,
            workspace_revision: controller.state().revision.to_hex(),
            generation: controller.state().generation,
            start: u64::try_from(start).expect("start u64"),
            end: u64::try_from(end).expect("end u64"),
        })
        .expect("select passage");

    // Before edits: no drift.
    let unchanged = resolve_glass_citation(&GlassCitationRequest {
        root: root.to_path_buf(),
        scope: scope.clone(),
        citation: selection.citation.clone(),
        context_lines: 1,
    })
    .expect("resolve unchanged");
    assert!(!unchanged.source_drifted);
    assert_eq!(unchanged.drift_revisions, 0);
    assert_eq!(unchanged.cited_quote, quote_target);
    assert!(unchanged.diff_lines.is_empty());
    assert_eq!(
        unchanged.cited_context_before,
        vec!["Line one stable.".to_owned()]
    );
    assert_eq!(
        unchanged.cited_context_after,
        vec!["Line three stable.".to_owned()]
    );

    // Edit the document twice.
    let mut ctrl = vault.open_note(doc_id).expect("reopen 1");
    ctrl.set_draft(
        "= Spec Note\n\nLine one stable.\nTarget sentence version TWO.\nLine three stable.\n",
    )
    .expect("draft 1");
    ctrl.save_draft().expect("save 1");

    let mut ctrl2 = vault.open_note(doc_id).expect("reopen 2");
    ctrl2
        .set_draft(
            "= Spec Note\n\nLine one stable.\nTarget sentence version THREE.\nLine three stable.\n",
        )
        .expect("draft 2");
    ctrl2.save_draft().expect("save 2");

    let head_before = read_head(root);
    let drifted = resolve_glass_citation(
        &GlassCitationRequest::from_uri(root, scope, &selection.citation.uri(), 1).expect("uri"),
    )
    .expect("resolve drifted");

    assert!(drifted.source_drifted);
    assert_eq!(drifted.drift_revisions, 2);
    assert_eq!(drifted.cited_quote, quote_target);
    assert!(drifted.current_excerpt.contains("version THREE"));
    assert!(
        drifted
            .diff_lines
            .iter()
            .any(|line| line.kind == DiffLineKind::Removed && line.text.contains("version one"))
    );
    assert!(
        drifted
            .diff_lines
            .iter()
            .any(|line| line.kind == DiffLineKind::Added && line.text.contains("version THREE"))
    );
    assert_eq!(read_head(root), head_before);
}

// ---------------------------------------------------------------------------
// Capability #6: Belief Weather Map Timeline Strip
// ---------------------------------------------------------------------------

#[test]
fn weather_map_tracks_ignition_promotion_dispute_and_retraction_across_revisions() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path();
    let _ws = create_workspace(root);
    let scope = test_scope("weather");

    let subj = record_id(0x90);
    let claim = record_id(0x91);

    // Rev 1: propose claim (Ignited).
    commit_records(
        root,
        &scope,
        "w-1",
        vec![
            entity_draft(subj, revision_id(0x90), &scope, "system", "Router", None),
            mneme_memory::build_proposed_assertion(
                claim,
                revision_id(0x91),
                &scope,
                mneme_memory::ProposedAssertionOptions {
                    subject: subj,
                    predicate: "latency",
                    value: mneme_core::Value::string("10ms"),
                    stance: mneme_memory::Stance::Affirm,
                    origin: mneme_core::Origin::AuthoredStatement,
                    asserted_by: "alice",
                    valid_time: mneme_core::ValidTime::always(),
                    evidence: &[],
                    extraction: None,
                    superseded_by: None,
                },
            ),
        ],
        Vec::new(),
    );

    // Rev 2: promote to Accepted (Promoted).
    transition_assertion(
        root,
        &scope,
        AssertionTransition {
            key: "w-2",
            assertion_id: claim,
            new_rev: revision_id(0x92),
            decision_id: record_id(0xa2),
            decision_rev: revision_id(0xa2),
            decision_kind: mneme_memory::DecisionKind::Acceptance,
            lifecycle: mneme_core::Lifecycle::Accepted,
            outcome: "accepted",
            evidence: &[],
        },
    );

    // Rev 3: mark Disputed (Disputed).
    transition_assertion(
        root,
        &scope,
        AssertionTransition {
            key: "w-3",
            assertion_id: claim,
            new_rev: revision_id(0x93),
            decision_id: record_id(0xa3),
            decision_rev: revision_id(0xa3),
            decision_kind: mneme_memory::DecisionKind::ConflictResolution,
            lifecycle: mneme_core::Lifecycle::Disputed,
            outcome: "disputed",
            evidence: &[],
        },
    );

    // Rev 4: Retract (Retracted).
    transition_assertion(
        root,
        &scope,
        AssertionTransition {
            key: "w-4",
            assertion_id: claim,
            new_rev: revision_id(0x94),
            decision_id: record_id(0xa4),
            decision_rev: revision_id(0xa4),
            decision_kind: mneme_memory::DecisionKind::Retraction,
            lifecycle: mneme_core::Lifecycle::Retracted,
            outcome: "retracted",
            evidence: &[],
        },
    );

    let head_before = read_head(root);
    let weather = compute_weather_map(&WeatherRequest {
        root: root.to_path_buf(),
        scope,
        from_sequence: Some(0),
        to_sequence: None,
        max_steps: 32,
    })
    .expect("weather map");

    assert_eq!(weather.steps.len(), 5);
    assert_eq!(weather.steps[0].condition, WeatherCondition::Calm);
    assert_eq!(weather.steps[1].condition, WeatherCondition::Ignited);
    assert_eq!(weather.steps[2].condition, WeatherCondition::Promoted);
    assert_eq!(weather.steps[3].condition, WeatherCondition::Disputed);
    assert_eq!(weather.steps[4].condition, WeatherCondition::Retracted);
    assert_eq!(weather.summary.total_ignited, 1);
    assert_eq!(weather.summary.total_promoted, 1);
    assert_eq!(weather.summary.total_disputed, 1);
    assert_eq!(weather.summary.total_retracted, 1);
    assert_eq!(read_head(root), head_before);

    // Verify deterministic endpoint-preserving sampling.
    let (sampled, was_sampled) = weather::sample_sequences(0, 100, 5);
    assert!(was_sampled);
    assert_eq!(sampled.first().copied(), Some(0));
    assert_eq!(sampled.last().copied(), Some(100));
    assert_eq!(sampled.len(), 5);
}

// ---------------------------------------------------------------------------
// Capability #7: Memex Trails + Crystallize to crate::model::research
// ---------------------------------------------------------------------------

#[test]
fn memex_trail_persists_atomically_and_crystallizes_into_committed_research() {
    let temp = tempfile::tempdir().expect("tempdir");
    let vault_root = temp.path().join("vault");
    let trail_dir = temp.path().join("trails");
    let scope = test_scope("trail-test");

    let vault = crate::notes::Vault::ensure(&vault_root, "researcher", scope.clone())
        .expect("ensure vault");
    let source = "= Retention Study\n\nHansson kernel contraction guarantees minimal incision.\n";
    let doc_id = vault
        .create_note_from_source(crate::notes::creation::AuthoredNote {
            title: "Retention Study",
            format: mneme_notes::Format::AsciiDoc,
            source,
        })
        .expect("create note");

    let ctrl = vault.open_note(doc_id).expect("open note");
    let quote = "Hansson kernel contraction guarantees minimal incision.";
    let start = source.find(quote).expect("quote start");
    let end = start + quote.len();
    let selection = vault
        .select_passage(&crate::model::research::Select {
            document: doc_id.to_hex(),
            view: "reader".to_owned(),
            view_generation: 1,
            workspace_revision: ctrl.state().revision.to_hex(),
            generation: ctrl.state().generation,
            start: u64::try_from(start).expect("start"),
            end: u64::try_from(end).expect("end"),
        })
        .expect("select passage");

    let mut trail = MemexTrail::new("contraction-investigation", &scope, "2026-12-10T22:00:00Z")
        .expect("new trail");
    trail
        .record_hop(NewTrailHop {
            at: "2026-12-10T22:01:00Z".to_owned(),
            kind: TrailHopKind::Document,
            vault: "local".to_owned(),
            target_id: doc_id.to_hex(),
            label: "Retention Study".to_owned(),
            passage_uri: None,
            note: Some("Starting point".to_owned()),
        })
        .expect("hop 1");
    // Consecutive duplicate hop should deduplicate cleanly.
    trail
        .record_hop(NewTrailHop {
            at: "2026-12-10T22:01:05Z".to_owned(),
            kind: TrailHopKind::Document,
            vault: "local".to_owned(),
            target_id: doc_id.to_hex(),
            label: "Retention Study".to_owned(),
            passage_uri: None,
            note: Some("Starting point".to_owned()),
        })
        .expect("dedup hop 1");
    assert_eq!(trail.hop_count(), 1);

    trail
        .record_hop(NewTrailHop {
            at: "2026-12-10T22:02:00Z".to_owned(),
            kind: TrailHopKind::Passage,
            vault: "local".to_owned(),
            target_id: doc_id.to_hex(),
            label: "Minimal incision guarantee".to_owned(),
            passage_uri: Some(selection.citation.uri()),
            note: Some("Key theorem".to_owned()),
        })
        .expect("hop 2");
    trail
        .record_hop(NewTrailHop {
            at: "2026-12-10T22:03:00Z".to_owned(),
            kind: TrailHopKind::Counterfactual,
            vault: "peer".to_owned(),
            target_id: record_id(0xaa).to_hex(),
            label: "Assume incision skipped".to_owned(),
            passage_uri: Some("mneme-passage:bad-uri".to_owned()),
            note: Some("Verify fallback when incision fails".to_owned()),
        })
        .expect("hop 3");

    let store = TrailStore::new(&trail_dir);
    store.save(&trail).expect("save trail");
    let reloaded = store.load("contraction-investigation").expect("load trail");
    assert_eq!(reloaded, trail);
    let listed = store.list().expect("list trails");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].hop_count, 3);

    // Reject path traversal names.
    assert!(trail::validate_trail_name("../escape").is_err());

    // Plan crystallization without mutating the vault.
    let head_before_plan = read_head(&vault_root);
    let plan = crystallize_to_research(
        &vault,
        &reloaded,
        Some("Does Hansson kernel contraction preserve minimal incision?"),
    )
    .expect("plan crystallization");
    assert_eq!(read_head(&vault_root), head_before_plan);
    assert_eq!(plan.passage_plans.len(), 1);
    assert_eq!(plan.skipped_passages.len(), 1);
    assert_eq!(plan.edit.proposal.passages.len(), 1);
    assert_eq!(plan.edit.proposal.unresolved.len(), 1);

    // Commit crystallization into real mneme research!
    let crystallized = crystallize_trail(
        &vault,
        &reloaded,
        Some("Does Hansson kernel contraction preserve minimal incision?"),
    )
    .expect("commit crystallization");
    assert_eq!(crystallized.attached_passages, 1);
    assert_eq!(crystallized.skipped_passages.len(), 1);

    let research_list = vault.research_list(0, 10).expect("list research");
    assert_eq!(research_list.total, 1);
    assert_eq!(
        research_list.entries[0].question,
        "Does Hansson kernel contraction preserve minimal incision?"
    );

    assert!(
        store
            .delete("contraction-investigation")
            .expect("delete trail")
    );
    assert!(store.list().expect("empty list").is_empty());
}
