//! End-to-end tests for the declarative `.mneme` / `[mneme]` DSL, `mneme check`,
//! `mneme explain --json` antichains, `certain` vs `shadow` 3-way diffs,
//! MCP `mneme_check_dsl` / `mneme_bitemporal_diff`, and the `skills/mneme/SKILL.md`
//! doc-oracle CI gate.
#![allow(unknown_lints, no_unwrap, compound_assertion)] // fixtures fail at the assertion point, not a production path
#![allow(clippy::unwrap_used, clippy::expect_used)] // fixtures fail at the assertion point, not a production path

use std::io::Write;

fn bin() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_BIN_EXE_mneme"))
}

fn repo_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn run_mneme(args: &[&str]) -> std::process::Output {
    std::process::Command::new(bin())
        .args(args)
        .output()
        .expect("execute mneme binary")
}

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn ts(nanos: i64) -> mneme_core::Timestamp {
    mneme_core::Timestamp::from_nanos(nanos)
}

fn init_test_vault() -> (
    tempfile::TempDir,
    mneme_store::Workspace,
    mneme_core::RecordId,
) {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut workspace = test_workspace(temp.path());
    commit_test_source(&mut workspace);
    (temp, workspace, mneme_core::fixtures::entity_id())
}

fn test_workspace(path: &std::path::Path) -> mneme_store::Workspace {
    mneme_store::Workspace::create(
        path,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(ts(1_000))),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .expect("create vault")
}

fn test_entity_draft() -> mneme_store::RecordDraft {
    let ent = mneme_core::fixtures::entity();
    mneme_store::RecordDraft {
        schema_version: ent.schema_version,
        kind: ent.kind,
        record_id: ent.record_id,
        revision_id: ent.revision_id,
        predecessor: ent.predecessor,
        scope: ent.scope,
        payload: ent.payload,
    }
}

fn test_source_records() -> (mneme_store::RecordDraft, mneme_store::SourceBlobDraft) {
    mneme_memory::build_source(
        rid(0x02),
        rev(0x52),
        &scope(),
        mneme_memory::SourceOptions {
            bytes: mneme_core::fixtures::SOURCE_TEXT.as_bytes(),
            media_type: "text/asciidoc",
            entity: Some(mneme_core::fixtures::entity_id()),
            path_hint: Some("project.adoc"),
        },
    )
    .expect("source")
}

fn commit_test_source(workspace: &mut mneme_store::Workspace) {
    let (source, blob) = test_source_records();
    let mut engine = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    engine
        .commit(mneme_memory::Batch {
            actor: "test-author".to_owned(),
            scope: scope(),
            idempotency_key: "init".to_owned(),
            records: vec![test_entity_draft(), source],
            source_blobs: vec![blob],
            publications: Vec::new(),
        })
        .expect("init commit");
}

struct ProposalInput<'a> {
    key: &'a str,
    predicate: &'a str,
    value: &'a str,
}

fn propose_assertion(
    workspace: &mut mneme_store::Workspace,
    input: &ProposalInput<'_>,
    ids: (u8, u8),
) {
    let records = vec![
        proposal_evidence(input, ids),
        proposed_assertion(input, ids),
    ];
    commit_proposal(workspace, input, records);
}

fn proposal_evidence(input: &ProposalInput<'_>, ids: (u8, u8)) -> mneme_store::RecordDraft {
    mneme_memory::build_evidence(
        rid(ids.0),
        rev(ids.0),
        &scope(),
        mneme_memory::EvidenceOptions {
            assertion: rid(ids.1),
            source: rid(0x02),
            source_revision: rev(0x52),
            span: None,
            anchor: Some(input.key),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    )
}

fn proposed_assertion(input: &ProposalInput<'_>, ids: (u8, u8)) -> mneme_store::RecordDraft {
    mneme_memory::build_proposed_assertion(
        rid(ids.1),
        rev(ids.1),
        &scope(),
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: input.predicate,
            value: mneme_core::Value::string(input.value),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "test-author",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[mneme_core::Reference::local(
                rid(ids.0),
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    )
}

fn commit_proposal(
    workspace: &mut mneme_store::Workspace,
    input: &ProposalInput<'_>,
    records: Vec<mneme_store::RecordDraft>,
) {
    let mut engine = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    engine
        .commit(mneme_memory::Batch {
            actor: "test-author".to_owned(),
            scope: scope(),
            idempotency_key: format!("prop-{}", input.key),
            records,
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })
        .expect("propose commit");
}

fn accept_assertion(
    workspace: &mut mneme_store::Workspace,
    key: &str,
    target: mneme_core::RecordId,
    ids: (u8, u8),
) {
    let records = acceptance_records(workspace, target, ids);
    commit_acceptance(workspace, key, records);
}

fn acceptance_records(
    workspace: &mneme_store::Workspace,
    target: mneme_core::RecordId,
    (dec_byte, acc_rev_byte): (u8, u8),
) -> Vec<mneme_store::RecordDraft> {
    let base = workspace.current_revision().expect("base");
    let latest = workspace
        .record_revisions(target)
        .expect("revisions")
        .last()
        .cloned()
        .expect("latest");
    vec![
        acceptance_decision(base, target, dec_byte),
        acceptance_revision(&latest, rev(acc_rev_byte), rid(dec_byte)),
    ]
}

fn acceptance_decision(
    base: mneme_core::WorkspaceRevisionId,
    target: mneme_core::RecordId,
    decision_byte: u8,
) -> mneme_store::RecordDraft {
    mneme_memory::build_decision(
        rid(decision_byte),
        rev(decision_byte),
        &scope(),
        mneme_memory::DecisionOptions {
            kind: mneme_memory::DecisionKind::Acceptance,
            target,
            actor: "test-author",
            policy: "test-policy/v1",
            input_revision: base,
            outcome: "accepted",
            rationale: "explicit test acceptance",
            evidence: &[],
            related: &[],
        },
    )
}

fn acceptance_revision(
    latest: &mneme_core::RecordEnvelope,
    revision: mneme_core::RevisionId,
    decision: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    mneme_memory::build_assertion_revision(
        latest,
        revision,
        mneme_core::Lifecycle::Accepted,
        mneme_core::Reference::local(decision, mneme_core::RecordKind::Decision),
        None,
    )
}

fn commit_acceptance(
    workspace: &mut mneme_store::Workspace,
    key: &str,
    records: Vec<mneme_store::RecordDraft>,
) {
    let mut engine = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    engine
        .commit(mneme_memory::Batch {
            actor: "test-author".to_owned(),
            scope: scope(),
            idempotency_key: format!("acc-{key}"),
            records,
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })
        .expect("accept commit");
}

fn propose_and_optionally_accept(
    workspace: &mut mneme_store::Workspace,
    input: &ProposalInput<'_>,
    ids: (u8, u8),
    accept_ids: Option<(u8, u8)>,
) -> mneme_core::RecordId {
    propose_assertion(workspace, input, ids);
    if let Some(accept) = accept_ids {
        accept_assertion(workspace, input.key, rid(ids.1), accept);
    }
    rid(ids.1)
}

#[test]
fn mneme_check_clean_mneme_and_adoc_blocks_exit_zero_and_functional_conflict_exits_one() {
    let temp = tempfile::tempdir().expect("tempdir");

    // 1. Clean .mneme with half-open handoff and inertial clipping.
    let clean_path = temp.path().join("clean.mneme");
    std::fs::write(
        &clean_path,
        concat!(
            "scope workspace:onix-engineering\n",
            "declare functional owner\n",
            "declare functional status\n",
            "declare inertial status\n",
            "assert a1: svc owner alice valid 2026-01-01T00:00:00Z..2026-06-01T00:00:00Z\n",
            "assert a2: svc owner bob valid 2026-06-01T00:00:00Z..\n",
            "ratify a1 by lead because \"H1\"\n",
            "ratify a2 by lead because \"H2\"\n",
            "event e1 at 2026-01-01T00:00:00Z accepted { sets svc status beta; }\n",
            "event e2 at 2026-04-01T00:00:00Z accepted { sets svc status ga; }\n",
            "rule reachable(X, Y) :- edge(X, Y).\n",
            "rule reachable(X, Z) :- reachable(X, Y), edge(Y, Z).\n",
        ),
    )
    .expect("write clean.mneme");

    let out = run_mneme(&[
        "check",
        clean_path.to_str().expect("path"),
        "--layer",
        "certain",
        "--json",
    ]);
    assert!(
        out.status.success(),
        "expected exit 0, stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json report");
    assert_eq!(report["consistent"], serde_json::json!(true));
    assert_eq!(report["inertial_fluents"], serde_json::json!(2));
    assert_eq!(report["rules"], serde_json::json!(2));
    assert_eq!(report["diagnostics"].as_array().expect("arr").len(), 0);

    // 2. Functional contradiction in fenced AsciiDoc [mneme] block -> exit 1.
    let adoc_path = temp.path().join("conflict.adoc");
    std::fs::write(
        &adoc_path,
        concat!(
            "= Service Notes\n\n",
            "[mneme]\n",
            "----\n",
            "scope workspace:onix-engineering\n",
            "declare functional owner\n",
            "propose p1: svc owner alice valid 2026-01-01T00:00:00Z..2026-06-01T00:00:00Z\n",
            "propose p2: svc owner carol valid 2026-03-01T00:00:00Z..2026-09-01T00:00:00Z\n",
            "----\n",
        ),
    )
    .expect("write conflict.adoc");

    let conflict_out = run_mneme(&[
        "check",
        adoc_path.to_str().expect("path"),
        "--layer",
        "shadow",
        "--json",
    ]);
    assert_eq!(conflict_out.status.code(), Some(1));
    let conflict_json: serde_json::Value =
        serde_json::from_slice(&conflict_out.stdout).expect("conflict json");
    assert_eq!(conflict_json["consistent"], serde_json::json!(false));
    let diags = conflict_json["diagnostics"].as_array().expect("diags");
    assert!(!diags.is_empty());
    assert_eq!(diags[0]["code"], serde_json::json!("functional-violation"));
    assert_eq!(
        diags[0]["conflicting_ids"].as_array().expect("ids").len(),
        2
    );

    // 3. Unstratified negation in rule -> exit 1.
    let unstrat_path = temp.path().join("unstrat.mneme");
    std::fs::write(
        &unstrat_path,
        concat!(
            "scope workspace:onix-engineering\n",
            "rule bad(X) :- base(X), not bad(X).\n",
        ),
    )
    .expect("write unstrat.mneme");
    let unstrat_out = run_mneme(&["check", unstrat_path.to_str().expect("path"), "--json"]);
    assert_eq!(unstrat_out.status.code(), Some(1));
    let unstrat_json: serde_json::Value =
        serde_json::from_slice(&unstrat_out.stdout).expect("unstrat json");
    assert_eq!(unstrat_json["consistent"], serde_json::json!(false));
    assert!(
        !unstrat_json["diagnostics"]
            .as_array()
            .expect("diags")
            .is_empty()
    );
}

#[test]
fn proposed_event_never_clips_accepted_inertial_fluent_and_defeat_resolves_conflict() {
    let temp = tempfile::tempdir().expect("tempdir");

    // Proposed event at t=200 CANNOT clip Accepted fluent from t=100, so under
    // `--layer shadow` the two distinct values overlap and trigger a functional violation,
    // while `--layer certain` sees ONLY the unclipped Accepted fluent (exit 0)!
    let nonpromo_path = temp.path().join("nonpromo.mneme");
    std::fs::write(
        &nonpromo_path,
        concat!(
            "scope workspace:onix-engineering\n",
            "declare functional state\n",
            "declare inertial state\n",
            "event e1 at 2026-01-01T00:00:00Z accepted { sets svc state live; }\n",
            "event e2 at 2026-02-01T00:00:00Z proposed { sets svc state retired; }\n",
        ),
    )
    .expect("write nonpromo");

    let certain_out = run_mneme(&[
        "check",
        nonpromo_path.to_str().expect("path"),
        "--layer",
        "certain",
        "--json",
    ]);
    assert!(certain_out.status.success());

    let shadow_out = run_mneme(&[
        "check",
        nonpromo_path.to_str().expect("path"),
        "--layer",
        "shadow",
        "--json",
    ]);
    assert_eq!(shadow_out.status.code(), Some(1));

    // Explicit `defeat` resolves a functional conflict cleanly (exit 0); counter-defeating
    // the reason reinstates the defeated claim so the functional conflict reappears (exit 1)!
    let defeated_path = temp.path().join("defeated.mneme");
    std::fs::write(
        &defeated_path,
        concat!(
            "scope workspace:onix-engineering\n",
            "declare functional owner\n",
            "propose c1: svc owner alice valid 2026-01-01T00:00:00Z..2026-06-01T00:00:00Z\n",
            "propose c2: svc owner bob valid 2026-01-01T00:00:00Z..2026-06-01T00:00:00Z\n",
            "propose r1: audit finding stale-assignment\n",
            "defeat c2 because r1\n",
        ),
    )
    .expect("write defeated");
    let defeated_out = run_mneme(&[
        "check",
        defeated_path.to_str().expect("path"),
        "--layer",
        "shadow",
        "--json",
    ]);
    assert!(
        defeated_out.status.success(),
        "defeating c2 should resolve functional overlap, stdout: {}",
        String::from_utf8_lossy(&defeated_out.stdout)
    );

    let reinstated_path = temp.path().join("reinstated.mneme");
    std::fs::write(
        &reinstated_path,
        concat!(
            "scope workspace:onix-engineering\n",
            "declare functional owner\n",
            "propose c1: svc owner alice valid 2026-01-01T00:00:00Z..2026-06-01T00:00:00Z\n",
            "propose c2: svc owner bob valid 2026-01-01T00:00:00Z..2026-06-01T00:00:00Z\n",
            "propose r1: audit finding stale-assignment\n",
            "propose r2: audit correction false-alarm\n",
            "defeat c2 because r1\n",
            "defeat r1 because r2\n",
        ),
    )
    .expect("write reinstated");
    let reinstated_out = run_mneme(&[
        "check",
        reinstated_path.to_str().expect("path"),
        "--layer",
        "shadow",
        "--json",
    ]);
    assert_eq!(reinstated_out.status.code(), Some(1));
}

#[test]
fn mneme_check_with_vault_is_strictly_read_only_and_explain_and_diff_work_end_to_end() {
    let (vault_dir, mut workspace, subject) = init_test_vault();

    // Seed accepted claims + derivations for minimalSupports antichain test.
    let p1 = propose_and_optionally_accept(
        &mut workspace,
        &ProposalInput {
            key: "p1",
            predicate: "premise_a",
            value: "p1",
        },
        (0x10, 0x11),
        Some((0x12, 0x13)),
    );
    let p2 = propose_and_optionally_accept(
        &mut workspace,
        &ProposalInput {
            key: "p2",
            predicate: "premise_b",
            value: "p2",
        },
        (0x14, 0x15),
        Some((0x16, 0x17)),
    );
    let goal = propose_and_optionally_accept(
        &mut workspace,
        &ProposalInput {
            key: "goal",
            predicate: "derived_goal",
            value: "ok",
        },
        (0x18, 0x19),
        Some((0x1a, 0x1b)),
    );
    let base = workspace.current_revision().expect("base");
    let d1 = mneme_memory::build_derivation(
        rid(0x21),
        rev(0x21),
        &scope(),
        mneme_memory::DerivationOptions {
            conclusion: goal,
            premises: &[mneme_core::Reference::local(
                p1,
                mneme_core::RecordKind::Assertion,
            )],
            rule_id: "min-rule",
            rule_version: 1,
            evaluation_revision: base,
            completeness: "complete",
        },
    );
    let d2 = mneme_memory::build_derivation(
        rid(0x22),
        rev(0x22),
        &scope(),
        mneme_memory::DerivationOptions {
            conclusion: goal,
            premises: &[
                mneme_core::Reference::local(p1, mneme_core::RecordKind::Assertion),
                mneme_core::Reference::local(p2, mneme_core::RecordKind::Assertion),
            ],
            rule_id: "superset-rule",
            rule_version: 1,
            evaluation_revision: base,
            completeness: "complete",
        },
    );
    {
        let mut engine = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
        engine
            .commit(mneme_memory::Batch {
                actor: "test-author".to_owned(),
                scope: scope(),
                idempotency_key: "commit-derivs".to_owned(),
                records: vec![d1, d2],
                source_blobs: Vec::new(),
                publications: Vec::new(),
            })
            .expect("derivs commit");
    }

    // Add a shadow-only proposed claim and a claim we will retract for diff tests.
    let _shadow_only = propose_and_optionally_accept(
        &mut workspace,
        &ProposalInput {
            key: "shadow",
            predicate: "shadow_slot",
            value: "draft-value",
        },
        (0x30, 0x31),
        None,
    );
    let to_retract = propose_and_optionally_accept(
        &mut workspace,
        &ProposalInput {
            key: "retract-me",
            predicate: "retracted_slot",
            value: "v1",
        },
        (0x32, 0x33),
        Some((0x34, 0x35)),
    );
    let rev_before = workspace.current_revision().expect("rev before");

    // Retract `to_retract`.
    {
        let latest = workspace
            .record_revisions(to_retract)
            .expect("revs")
            .last()
            .cloned()
            .expect("latest");
        let decision = mneme_memory::build_decision(
            rid(0x36),
            rev(0x36),
            &scope(),
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::Retraction,
                target: to_retract,
                actor: "test-author",
                policy: "test-policy/v1",
                input_revision: rev_before,
                outcome: "retracted",
                rationale: "retract for diff test",
                evidence: &[],
                related: &[],
            },
        );
        let revision = mneme_memory::build_assertion_revision(
            &latest,
            rev(0x37),
            mneme_core::Lifecycle::Retracted,
            mneme_core::Reference::local(rid(0x36), mneme_core::RecordKind::Decision),
            None,
        );
        let mut engine = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
        engine
            .commit(mneme_memory::Batch {
                actor: "test-author".to_owned(),
                scope: scope(),
                idempotency_key: "do-retract".to_owned(),
                records: vec![decision, revision],
                source_blobs: Vec::new(),
                publications: Vec::new(),
            })
            .expect("retract commit");
    }
    let rev_after = workspace.current_revision().expect("rev after");
    drop(workspace);

    // 1. Verify `mneme check --vault` does NOT modify vault revision.
    let dsl_file = vault_dir.path().join("overlay.mneme");
    std::fs::write(
        &dsl_file,
        "scope project:cedar\ndeclare functional tag\npropose t1: svc tag alpha\n",
    )
    .expect("write dsl");
    let check_out = run_mneme(&[
        "check",
        dsl_file.to_str().expect("dsl"),
        "--vault",
        vault_dir.path().to_str().expect("vault"),
        "--layer",
        "shadow",
        "--json",
    ]);
    assert!(check_out.status.success());
    let status_out = run_mneme(&[
        "workspace",
        "status",
        vault_dir.path().to_str().expect("vault"),
    ]);
    assert!(status_out.status.success());
    let status_json: serde_json::Value =
        serde_json::from_slice(&status_out.stdout).expect("status json");
    assert_eq!(
        status_json["revision"],
        serde_json::json!(rev_after.to_hex())
    );

    // 2. Verify `mneme explain --json` exposes absorbed `minimalSupports` antichain.
    let explain_out = run_mneme(&[
        "explain",
        vault_dir.path().to_str().expect("vault"),
        &goal.to_hex(),
        "--json",
    ]);
    assert!(explain_out.status.success());
    let expl_json: serde_json::Value =
        serde_json::from_slice(&explain_out.stdout).expect("explain json");
    let min_supports = expl_json["minimalSupports"]
        .as_array()
        .expect("minimalSupports");
    // Goal has direct support {goal} AND derivation {p1} (while {p1, p2} is absorbed!).
    assert_eq!(min_supports.len(), 2);
    let support_sets: Vec<Vec<&str>> = min_supports
        .iter()
        .map(|s| {
            s.as_array()
                .expect("set")
                .iter()
                .map(|v| v.as_str().expect("hex"))
                .collect()
        })
        .collect();
    assert!(support_sets.contains(&vec![p1.to_hex().as_str()]));
    assert!(support_sets.contains(&vec![goal.to_hex().as_str()]));
    assert!(expl_json["argumentation"]["status"].is_string());
    assert!(expl_json["opinion"]["expectedProbability"].is_f64());

    // 3. Verify `mneme memory beliefs --layer certain|shadow`.
    let certain_beliefs_out = run_mneme(&[
        "memory",
        "beliefs",
        vault_dir.path().to_str().expect("vault"),
        "--scope",
        "project:cedar",
        "--at",
        "2026-01-01T00:00:00Z",
        "--layer",
        "certain",
    ]);
    assert!(certain_beliefs_out.status.success());
    let certain_beliefs: serde_json::Value =
        serde_json::from_slice(&certain_beliefs_out.stdout).expect("certain beliefs");
    assert_eq!(certain_beliefs["layer"], serde_json::json!("certain"));
    let has_shadow_in_certain = certain_beliefs["beliefs"]
        .as_array()
        .expect("beliefs")
        .iter()
        .any(|b| b["predicate"] == "shadow_slot");
    assert!(!has_shadow_in_certain);

    let shadow_beliefs_out = run_mneme(&[
        "memory",
        "beliefs",
        vault_dir.path().to_str().expect("vault"),
        "--scope",
        "project:cedar",
        "--at",
        "2026-01-01T00:00:00Z",
        "--layer",
        "shadow",
    ]);
    assert!(shadow_beliefs_out.status.success());
    let shadow_beliefs: serde_json::Value =
        serde_json::from_slice(&shadow_beliefs_out.stdout).expect("shadow beliefs");
    assert_eq!(shadow_beliefs["layer"], serde_json::json!("shadow"));
    let shadow_item = shadow_beliefs["beliefs"]
        .as_array()
        .expect("beliefs")
        .iter()
        .find(|b| b["predicate"] == "shadow_slot")
        .expect("shadow_slot present in shadow layer");
    assert_eq!(shadow_item["layer"], serde_json::json!("shadow"));

    // 4. Verify `mneme memory diff` 3-way Active / Dead / Absent classification.
    let slot_retracted = format!("{}:retracted_slot", subject.to_hex());
    let slot_shadow = format!("{}:shadow_slot", subject.to_hex());
    let slot_absent = format!("{}:never_asserted", subject.to_hex());
    let diff_out = run_mneme(&[
        "memory",
        "diff",
        vault_dir.path().to_str().expect("vault"),
        "--scope",
        "project:cedar",
        "--at",
        "2026-01-01T00:00:00Z",
        "--from",
        &rev_before.to_hex(),
        "--to",
        &rev_after.to_hex(),
        "--layer",
        "certain",
        "--slot",
        &slot_retracted,
        "--slot",
        &slot_shadow,
        "--slot",
        &slot_absent,
    ]);
    assert!(
        diff_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&diff_out.stderr)
    );
    let diff_json: serde_json::Value = serde_json::from_slice(&diff_out.stdout).expect("diff json");
    let slots = diff_json["slots"].as_array().expect("slots");
    assert_eq!(slots.len(), 3);
    assert_eq!(slots[0]["before"]["status"], serde_json::json!("active"));
    assert_eq!(slots[0]["after"]["status"], serde_json::json!("dead"));
    assert_eq!(slots[0]["after"]["reason"], serde_json::json!("retracted"));
    assert_eq!(slots[1]["after"]["status"], serde_json::json!("absent"));
    assert_eq!(slots[2]["after"]["status"], serde_json::json!("absent"));

    // 5. Verify MCP `mneme_check_dsl` and `mneme_bitemporal_diff`.
    let session_path = vault_dir.path().join("session.json");
    std::fs::write(
        &session_path,
        serde_json::json!({
            "workspace_root": vault_dir.path(),
            "principal": "test-agent",
            "scopes": ["project:cedar"]
        })
        .to_string(),
    )
    .expect("write session");

    let mcp_requests = format!(
        "{}\n{}\n{}\n",
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/list",
            "params": {}
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "mneme_check_dsl",
                "arguments": {
                    "contract_version": 1,
                    "request_id": "req-dsl-1",
                    "scope": "project:cedar",
                    "source": "declare functional owner\npropose p1: svc owner alice\npropose p2: svc owner bob\n",
                    "layer": "shadow"
                }
            }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "mneme_bitemporal_diff",
                "arguments": {
                    "contract_version": 1,
                    "request_id": "req-diff-1",
                    "scope": "project:cedar",
                    "from_revision": rev_before.to_hex(),
                    "to_revision": rev_after.to_hex(),
                    "at": "2026-01-01T00:00:00Z",
                    "layer": "shadow",
                    "slots": [
                        { "subject": subject.to_hex(), "predicate": "retracted_slot" },
                        { "subject": subject.to_hex(), "predicate": "shadow_slot" },
                        { "subject": subject.to_hex(), "predicate": "never_asserted" }
                    ]
                }
            }
        }),
    );
    let mut child = std::process::Command::new(bin())
        .args([
            "agent",
            "mcp",
            "--full-catalog",
            "--session",
            session_path.to_str().expect("s"),
        ])
        .env_remove("MNEME_MCP_CODE_MODE")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn mcp");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(mcp_requests.as_bytes())
        .expect("write mcp requests");
    let mcp_out = child.wait_with_output().expect("mcp output");
    assert!(mcp_out.status.success());
    let mcp_lines: Vec<serde_json::Value> = String::from_utf8(mcp_out.stdout)
        .expect("utf8")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("rpc line"))
        .collect();
    assert_eq!(mcp_lines.len(), 3);

    // Check `mneme_check_dsl` caught the functional violation.
    let dsl_text = mcp_lines[1]["result"]["content"][0]["text"]
        .as_str()
        .expect("dsl text");
    let dsl_resp: serde_json::Value = serde_json::from_str(dsl_text).expect("dsl json");
    assert_eq!(dsl_resp["report"]["consistent"], serde_json::json!(false));

    // Check `mneme_bitemporal_diff` classified Dead(retracted), Active(shadow), Absent.
    let diff_text = mcp_lines[2]["result"]["content"][0]["text"]
        .as_str()
        .expect("diff text");
    let mcp_diff: serde_json::Value = serde_json::from_str(diff_text).expect("mcp diff json");
    let mcp_slots = mcp_diff["diff"]["slots"].as_array().expect("mcp slots");
    assert_eq!(mcp_slots[0]["after"]["status"], serde_json::json!("dead"));
    assert_eq!(
        mcp_slots[0]["after"]["reason"],
        serde_json::json!("retracted")
    );
    assert_eq!(mcp_slots[1]["after"]["status"], serde_json::json!("active"));
    assert_eq!(mcp_slots[1]["after"]["layer"], serde_json::json!("shadow"));
    assert_eq!(mcp_slots[2]["after"]["status"], serde_json::json!("absent"));
}

fn is_command_token(token: &str) -> bool {
    let is_placeholder = token.starts_with('<') || token.starts_with('.');
    let has_separator = token.contains('/') || token.contains(':') || token.contains('.');
    !is_placeholder && !has_separator
}

/// Doc-oracle CI gate: validates every `mneme <cmd>` invocation, `--flag`, and
/// `mneme_*` MCP tool name cited in `skills/mneme/SKILL.md` and
/// `skills/mneme/references/first-session.md` against the real `mneme` binary
/// and MCP `tools/list` schema registry.
#[test]
fn skill_docs_oracle_matches_real_cli_and_mcp_registry() {
    let root = repo_root();
    let skill_md = std::fs::read_to_string(root.join("skills/mneme/SKILL.md"))
        .expect("read skills/mneme/SKILL.md");
    let first_session_md =
        std::fs::read_to_string(root.join("skills/mneme/references/first-session.md"))
            .expect("read skills/mneme/references/first-session.md");

    let combined = format!("{skill_md}\n{first_session_md}");

    // 1. Validate every `mneme <subcommand> ...` command line inside bash fences.
    let mut is_in_bash = false;
    let mut checked_commands = 0_u32;
    for line in combined.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```bash") {
            is_in_bash = true;
            continue;
        }
        if trimmed.starts_with("```") {
            is_in_bash = false;
            continue;
        }
        if !is_in_bash || !trimmed.starts_with("mneme ") {
            continue;
        }
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        // Extract command path (non-flag, non-placeholder tokens after `mneme`).
        let mut cmd_path: Vec<&str> = Vec::with_capacity(2);
        let mut flags: Vec<&str> = Vec::with_capacity(tokens.len());
        for &tok in tokens.iter().skip(1) {
            if tok.starts_with("--") {
                flags.push(tok);
            } else if cmd_path.len() < 2 && is_command_token(tok) && flags.is_empty() {
                cmd_path.push(tok);
            }
        }
        assert!(
            !cmd_path.is_empty(),
            "failed to parse command path from `{trimmed}`"
        );
        // Check single-level commands like `check` and `explain` vs two-level like `memory diff`.
        let subcommand_args: Vec<&str> = if matches!(cmd_path[0], "check" | "explain") {
            vec![cmd_path[0], "--help"]
        } else {
            let mut v = cmd_path.clone();
            v.push("--help");
            v
        };
        let help_out = run_mneme(&subcommand_args);
        assert!(
            help_out.status.success(),
            "documented command `{trimmed}` failed `--help` ({subcommand_args:?}): {}",
            String::from_utf8_lossy(&help_out.stderr)
        );
        let help_text = String::from_utf8_lossy(&help_out.stdout);
        for flag in flags {
            assert!(
                help_text.contains(flag),
                "documented flag `{flag}` not found in `mneme {}` help:\n{help_text}",
                subcommand_args.join(" ")
            );
        }
        checked_commands = checked_commands.saturating_add(1);
    }
    assert!(
        checked_commands >= 12,
        "expected doc-oracle to validate at least 12 CLI invocations, found {checked_commands}"
    );

    // 2. Validate every backticked `mneme_*` MCP tool name against real `tools/list`.
    let (vault_dir, _ws, _subj) = init_test_vault();
    let session_path = vault_dir.path().join("oracle-session.json");
    std::fs::write(
        &session_path,
        serde_json::json!({
            "workspace_root": vault_dir.path(),
            "principal": "doc-oracle",
            "scopes": ["project:cedar"]
        })
        .to_string(),
    )
    .expect("write session");

    let list_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list",
        "params": {}
    })
    .to_string();
    let mut child = std::process::Command::new(bin())
        .args([
            "agent",
            "mcp",
            "--full-catalog",
            "--session",
            session_path.to_str().expect("s"),
        ])
        .env_remove("MNEME_MCP_CODE_MODE")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn mcp");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(format!("{list_req}\n").as_bytes())
        .expect("write");
    let out = child.wait_with_output().expect("mcp out");
    assert!(out.status.success());
    let resp: serde_json::Value =
        serde_json::from_slice(&out.stdout).expect("parse tools/list response");
    let registered_tools: std::collections::BTreeSet<String> = resp["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .filter_map(|t| t["name"].as_str().map(ToOwned::to_owned))
        .collect();

    let mut cited_tools: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for segment in skill_md.split('`').skip(1).step_by(2) {
        if segment.starts_with("mneme_")
            && segment
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        {
            cited_tools.insert(segment.to_owned());
        }
    }
    assert!(
        cited_tools.len() >= 8,
        "expected at least 8 MCP tools cited in SKILL.md, got {cited_tools:?}"
    );
    for tool in &cited_tools {
        assert!(
            registered_tools.contains(tool),
            "SKILL.md cites MCP tool `{tool}` which is not registered in `tools/list` ({registered_tools:?})"
        );
    }
}

#[test]
fn constructor_depth_accepts_the_declared_limit_and_rejects_the_next_level() {
    let loc = mneme_cli::dsl::parser::SourceLoc {
        file: "depth.mneme".to_owned(),
        line: 7,
        col: 3,
    };
    let max_depth = mneme_datalog::MAX_TERM_EXPR_DEPTH;
    let layers = usize::try_from(max_depth).expect("nesting limit fits usize");
    let input = format!(
        "{}\"café,(notes)\"{}",
        "wrap(".repeat(layers),
        ")".repeat(layers)
    );
    let leaf = mneme_datalog::TermExpr::Leaf(mneme_datalog::Term::constant(
        mneme_core::Value::string("café,(notes)"),
    ));
    let expected = (0..max_depth).fold(leaf, |arg, _| {
        mneme_datalog::TermExpr::apply("wrap", vec![arg])
    });
    let parsed =
        mneme_cli::dsl::parser::parse_term_expr(&input, 0, &loc).expect("the limit is inclusive");
    assert_eq!(parsed, expected);

    let beyond = format!("wrap({input})");
    let diagnostic = mneme_cli::dsl::parser::parse_term_expr(&beyond, 0, &loc)
        .expect_err("a deeper term is not evaluated");
    assert_eq!(diagnostic.code, "term-expr-depth");
    assert_eq!(
        (diagnostic.file, diagnostic.line, diagnostic.col),
        (loc.file, loc.line, loc.col)
    );
}

#[test]
fn dsl_egglog_union_make_lattice_merge_and_epistemic_extract() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dsl_path = dir.path().join("egglog.mneme");
    let source = r#"
scope project:cedar

propose p_x: node_x expr "x" valid 2026-01-01T00:00:00Z.. source doc:prop
assert a_y: node_y expr "y" valid 2026-01-01T00:00:00Z.. source doc:acc
ratify a_y by reviewer because "accepted algebraic expression"
assert m1: node_y metric 10 valid 2026-01-01T00:00:00Z.. source doc:acc
assert m2: node_y metric 42 valid 2026-01-01T00:00:00Z.. source doc:acc

rule union(add(X, 0), X) :- assertion(S, expr, X, A).
rule union(mul(X, 2), shl(X, 1)) :- assertion(S, expr, X, A).
rule make(mul(X, 2), M) :- assertion(S, expr, X, A).
rule score(S, merge(max, V)) :- assertion(S, metric, V, A).

extract add("x", 0) stratum proposed
extract add("y", 0) stratum accepted
extract mul("y", 2) stratum accepted weight mul=10 weight shl=1
"#;
    std::fs::write(&dsl_path, source).expect("write dsl");

    let out = run_mneme(&[
        "check",
        dsl_path.to_str().expect("path"),
        "--layer",
        "shadow",
        "--json",
    ]);
    assert!(
        out.status.success(),
        "mneme check failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).expect("parse report");
    assert_eq!(report["consistent"], true, "report={report}");
    assert_eq!(report["rules"], 4);

    let eclasses = &report["eclasses"];
    assert!(
        eclasses["accepted_unions"].as_u64().unwrap_or(0) >= 2,
        "expected >=2 accepted unions, got {eclasses}"
    );
    // Strict #71 non-promotion: unratified `propose p_x` is never admitted into `assertion`.
    assert_eq!(
        eclasses["proposed_unions"].as_u64().unwrap_or(99),
        0,
        "unratified proposal must not leak into accepted assertion extent: {eclasses}"
    );
    assert!(
        eclasses["enode_count"].as_u64().unwrap_or(0) >= 2,
        "expected >=2 enodes, got {eclasses}"
    );

    let extractions = report["extractions"].as_array().expect("extractions array");
    assert_eq!(extractions.len(), 3, "extractions={extractions:?}");
    // 1. Unratified add("x", 0) is NOT simplified to "x" (non-promotion)
    assert_eq!(extractions[0]["stratum"], "proposed");
    assert_ne!(extractions[0]["extracted_call"], "\"x\"");
    // 2. Accepted add("y", 0) -> "y" with status accepted
    assert_eq!(extractions[1]["stratum"], "accepted");
    assert_eq!(extractions[1]["extracted_call"], "\"y\"");
    assert_eq!(extractions[1]["status"], "accepted");
    // 3. Accepted mul("y", 2) with mul=10, shl=1 -> shl("y", 1) with status accepted
    assert_eq!(extractions[2]["stratum"], "accepted");
    assert_eq!(extractions[2]["extracted_call"], "shl(\"y\", 1)");
    assert_eq!(extractions[2]["status"], "accepted");
}

#[test]
fn check_vault_egglog_joins_overlay_with_vault_claim_grounded_in_retained_history() {
    let (vault, mut workspace, _) = init_test_vault();
    propose_and_optionally_accept(
        &mut workspace,
        &ProposalInput {
            key: "vault-input",
            predicate: "vault_input",
            value: "base",
        },
        (0x10, 0x11),
        Some((0x12, 0x13)),
    );
    // Move the source head; the assertion's evidence still pins the older retained revision.
    let (mut source, blob) = mneme_memory::build_source(
        rid(0x02),
        rev(0x53),
        &scope(),
        mneme_memory::SourceOptions {
            bytes: b"A new synthetic source revision.",
            media_type: "text/asciidoc",
            entity: Some(mneme_core::fixtures::entity_id()),
            path_hint: Some("project.adoc"),
        },
    )
    .expect("source");
    source.predecessor = Some(rev(0x52));
    mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .commit(mneme_memory::Batch {
            actor: "test-author".to_owned(),
            scope: scope(),
            idempotency_key: "revise-vault-input-source".to_owned(),
            records: vec![source],
            source_blobs: vec![blob],
            publications: Vec::new(),
        })
        .expect("revise source");
    let before = workspace.snapshot().expect("snapshot before check");
    let report = mneme_cli::dsl::check::eval_text(
        mneme_cli::dsl::parser::SourceInput {
            file: "overlay.mneme",
            text: r#"
scope project:cedar
assert local_input: node overlay_input "local" valid 2026-01-01T00:00:00Z.. source doc:local
ratify local_input by test-author because "synthetic local input"
rule union(pair(X, Y), "joined") :- assertion(S, vault_input, X, A), assertion(T, overlay_input, Y, B).
extract pair("base", "local") stratum accepted
"#,
            format: mneme_cli::dsl::parser::SourceFormat::Mneme,
        },
        &mneme_cli::dsl::check::Options {
            vault: Some(vault.path().to_path_buf()),
            layer: mneme_memory::QueryLayer::Certain,
            strict: mneme_cli::dsl::check::StrictMode::Normal,
            ratification: mneme_cli::dsl::compiler::RatificationMode::ExplicitRatifyOnly,
        },
    ).expect("check overlay");
    assert!(report.consistent, "{report:?}");
    let extraction = report.extractions.first().expect("pair extraction");
    assert_eq!(extraction.extracted_call.as_deref(), Some("\"joined\""));
    assert_eq!(extraction.status.as_deref(), Some("accepted"));
    assert_eq!(workspace.snapshot().expect("snapshot after check"), before);
}

#[test]
fn cli_memory_eclasses_and_extract_and_mcp_repl_egglog() {
    let (vault_dir, mut workspace, subj) = init_test_vault();
    let seed_src = r#"
scope project:cedar
propose p_x: node_x expr "x" valid 2026-01-01T00:00:00Z.. source doc:prop
assert a_y: node_y expr "y" valid 2026-01-01T00:00:00Z.. source doc:acc
ratify a_y by test-author because "ratify y"
"#;
    let stmts = mneme_cli::dsl::parser::parse_source(mneme_cli::dsl::parser::SourceInput {
        file: "seed.mneme",
        text: seed_src,
        format: mneme_cli::dsl::parser::SourceFormat::Mneme,
    })
    .expect("parse seed");
    let head_rev = workspace.current_revision().expect("head rev");
    let compiled = mneme_cli::dsl::compiler::compile(
        &stmts,
        &mneme_cli::dsl::compiler::CompileOptions {
            file: "seed.mneme".to_owned(),
            source_bytes: seed_src.as_bytes().to_vec(),
            actor: "test-author".to_owned(),
            default_scope: scope(),
            base_revision: head_rev,
            base_sequence: 1,
            ratification: mneme_cli::dsl::compiler::RatificationMode::ExplicitRatifyOnly,
        },
    );
    assert!(
        compiled.diagnostics.is_empty(),
        "seed diagnostics: {:?}",
        compiled.diagnostics
    );
    mneme_cli::dsl::check::commit_compiled_batch(&mut workspace, &compiled.batch)
        .expect("commit egglog fixtures");

    // Seed a Proposed `same_as` relation so we exercise BOTH Accepted and Proposed e-graph tiers.
    let node_y_id = mneme_cli::dsl::compiler::deterministic_record_id(
        "dsl-entity",
        mneme_cli::dsl::compiler::DomainKey("project:cedar:node_y"),
    );
    let prop_rel_draft = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Relation,
        record_id: rid(0x88),
        revision_id: rev(0x88),
        predecessor: None,
        scope: scope(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("relation-type"),
                mneme_core::Value::symbol("same_as"),
            ),
            (
                mneme_core::Symbol::from("from"),
                mneme_core::Reference::local(subj, mneme_core::RecordKind::Entity).to_value(),
            ),
            (
                mneme_core::Symbol::from("to"),
                mneme_core::Reference::local(node_y_id, mneme_core::RecordKind::Entity).to_value(),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::symbol_dictionary([(
                    mneme_core::Symbol::from("status"),
                    mneme_core::Value::symbol("proposed"),
                )]),
            ),
        ]),
    };
    {
        let mut engine = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
        engine
            .commit(mneme_memory::Batch {
                actor: "test-author".to_owned(),
                scope: scope(),
                idempotency_key: "seed-proposed-same-as".to_owned(),
                records: vec![prop_rel_draft],
                source_blobs: Vec::new(),
                publications: Vec::new(),
            })
            .expect("commit proposed relation");
    }

    // 1. CLI `memory eclasses` and `memory extract` with JSON Egglog bundle.
    let bundle_path = vault_dir.path().join("egglog-rules.json");
    let var_t = |name: &str| serde_json::json!({ "kind": { "$symbol": "variable" }, "name": name });
    let sym_t = |name: &str| serde_json::json!({ "kind": { "$symbol": "constant" }, "value": { "$symbol": name } });
    let bundle_json = serde_json::json!({
        "id": "egglog-cli-test",
        "version": "1",
        "schema-version": 3,
        "base-predicates": {
            "assertion": 4,
            "relation": 3
        },
        "complete-predicates": ["assertion", "relation"],
        "rules": [
            {
                "id": "add-zero",
                "body": [
                    {
                        "kind": { "$symbol": "positive" },
                        "atom": {
                            "predicate": "assertion",
                            "terms": [var_t("S"), sym_t("expr"), var_t("X"), var_t("A")]
                        }
                    }
                ],
                "actions": [
                    {
                        "kind": "union_expr",
                        "left": { "apply": "add", "args": [{ "var": "X" }, 0] },
                        "right": { "var": "X" }
                    },
                    {
                        "kind": "union_expr",
                        "left": { "apply": "mul", "args": [{ "var": "X" }, 2] },
                        "right": { "apply": "shl", "args": [{ "var": "X" }, 1] }
                    }
                ]
            },
            {
                "id": "proposed-alias-union",
                "body": [
                    {
                        "kind": { "$symbol": "positive" },
                        "atom": {
                            "predicate": "relation",
                            "terms": [sym_t("same_as"), var_t("L"), var_t("R")]
                        }
                    }
                ],
                "actions": [
                    {
                        "kind": "union",
                        "left": { "var": "L" },
                        "right": { "var": "R" }
                    },
                    {
                        "kind": "union_expr",
                        "left": { "const": "z" },
                        "right": { "const": "y" }
                    }
                ]
            }
        ]
    });
    std::fs::write(&bundle_path, bundle_json.to_string()).expect("write rules");

    let eclasses_out = run_mneme(&[
        "memory",
        "eclasses",
        vault_dir.path().to_str().expect("root"),
        "--scope",
        "project:cedar",
        "--rules",
        bundle_path.to_str().expect("rules"),
    ]);
    assert!(
        eclasses_out.status.success(),
        "memory eclasses failed: {}",
        String::from_utf8_lossy(&eclasses_out.stderr)
    );
    let ec_json: serde_json::Value =
        serde_json::from_slice(&eclasses_out.stdout).expect("parse eclasses json");
    assert!(
        ec_json["eclasses"]["acceptedUnions"].as_u64().unwrap_or(0) >= 2,
        "ec={ec_json}"
    );
    assert!(
        ec_json["eclasses"]["proposedUnions"].as_u64().unwrap_or(0) >= 1,
        "ec={ec_json}"
    );

    let extract_acc = run_mneme(&[
        "memory",
        "extract",
        vault_dir.path().to_str().expect("root"),
        "--scope",
        "project:cedar",
        "--rules",
        bundle_path.to_str().expect("rules"),
        "--target",
        "mul(\"y\", 2)",
        "--stratum",
        "accepted",
        "--weight",
        "mul=10",
        "--weight",
        "shl=1",
    ]);
    assert!(
        extract_acc.status.success(),
        "memory extract failed: {}",
        String::from_utf8_lossy(&extract_acc.stderr)
    );
    let ext_acc_json: serde_json::Value =
        serde_json::from_slice(&extract_acc.stdout).expect("parse extract json");
    assert_eq!(ext_acc_json["extracted"]["call"], "shl(\"y\", 1)");
    assert_eq!(ext_acc_json["extracted"]["status"], "accepted");

    let bigger_id = subj.max(node_y_id);
    let smaller_id = subj.min(node_y_id);
    let extract_prop = run_mneme(&[
        "memory",
        "extract",
        vault_dir.path().to_str().expect("root"),
        "--scope",
        "project:cedar",
        "--rules",
        bundle_path.to_str().expect("rules"),
        "--target",
        &format!("record:{}", bigger_id.to_hex()),
        "--stratum",
        "proposed",
    ]);
    assert!(extract_prop.status.success());
    let ext_prop_json: serde_json::Value =
        serde_json::from_slice(&extract_prop.stdout).expect("parse prop extract json");
    assert!(
        ext_prop_json["extracted"]["call"]
            .as_str()
            .unwrap_or("")
            .contains(&smaller_id.to_hex()),
        "ext_prop_json={ext_prop_json}"
    );
    assert_eq!(ext_prop_json["extracted"]["status"], "proposed");

    let nested = r#"add(add("z", 0), 0)"#;
    let cli_nested = run_mneme(&[
        "memory",
        "extract",
        vault_dir.path().to_str().expect("root"),
        "--scope",
        "project:cedar",
        "--rules",
        bundle_path.to_str().expect("rules"),
        "--target",
        nested,
        "--stratum",
        "proposed",
    ]);
    assert!(cli_nested.status.success(), "{:?}", cli_nested.stderr);
    let cli_nested: serde_json::Value =
        serde_json::from_slice(&cli_nested.stdout).expect("extract JSON");
    assert_eq!(cli_nested["extracted"]["call"], "\"y\"");
    assert_eq!(cli_nested["extracted"]["status"], "proposed");

    let dsl = mneme_cli::dsl::check::eval_text(
        mneme_cli::dsl::parser::SourceInput {
            file: "nested.mneme",
            text: r#"
scope project:cedar
rule union(add(X, 0), X) :- assertion(S, expr, X, A).
rule union("z", "y") :- relation(same_as, L, R).
extract add(add("z", 0), 0) stratum proposed
extract add(add("y", 0), 0) stratum proposed
extract add(add("z", 0), 0) stratum accepted
"#,
            format: mneme_cli::dsl::parser::SourceFormat::Mneme,
        },
        &mneme_cli::dsl::check::Options {
            vault: Some(vault_dir.path().to_path_buf()),
            layer: mneme_memory::QueryLayer::Certain,
            strict: mneme_cli::dsl::check::StrictMode::Normal,
            ratification: mneme_cli::dsl::compiler::RatificationMode::ExplicitRatifyOnly,
        },
    )
    .expect("check nested targets");
    assert!(dsl.consistent, "{dsl:?}");
    assert_eq!(dsl.extractions[0].extracted_call.as_deref(), Some("\"y\""));
    assert_eq!(dsl.extractions[0].status.as_deref(), Some("proposed"));
    assert_eq!(dsl.extractions[1].status.as_deref(), Some("accepted"));
    assert_eq!(dsl.extractions[2].extracted_call, None);

    // 2. MCP `mneme_datalog_repl`: open -> add_rule (union_expr + proposed union) -> eclasses -> extract -> close.
    let session_path = vault_dir.path().join("egglog-mcp-session.json");
    std::fs::write(
        &session_path,
        serde_json::json!({
            "workspace_root": vault_dir.path(),
            "principal": "egglog-mcp-test",
            "scopes": ["project:cedar"]
        })
        .to_string(),
    )
    .expect("write session");

    let reqs = [
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "mneme_datalog_repl",
                "arguments": {
                    "contract_version": 1,
                    "request_id": "eg-1",
                    "scope": "project:cedar",
                    "action": "open"
                }
            }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "mneme_datalog_repl",
                "arguments": {
                    "contract_version": 1,
                    "request_id": "eg-2",
                    "scope": "project:cedar",
                    "action": "add_rule",
                    "session_id": "datalog-repl-1",
                    "rule": {
                        "id": "mcp-add-zero",
                        "body": [
                            {
                                "kind": { "$symbol": "positive" },
                                "atom": {
                                    "predicate": "assertion",
                                    "terms": [var_t("S"), sym_t("expr"), var_t("X"), var_t("A")]
                                }
                            }
                        ],
                        "actions": [
                            {
                                "kind": "union_expr",
                                "left": { "apply": "add", "args": [{ "var": "X" }, 0] },
                                "right": { "var": "X" }
                            }
                        ]
                    }
                }
            }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "mneme_datalog_repl",
                "arguments": {
                    "contract_version": 1,
                    "request_id": "eg-2b",
                    "scope": "project:cedar",
                    "action": "add_rule",
                    "session_id": "datalog-repl-1",
                    "rule": {
                        "id": "mcp-prop-union",
                        "body": [
                            {
                                "kind": { "$symbol": "positive" },
                                "atom": {
                                    "predicate": "relation",
                                    "terms": [sym_t("same_as"), var_t("L"), var_t("R")]
                                }
                            }
                        ],
                        "actions": [
                            {
                                "kind": "union",
                                "left": { "var": "L" },
                                "right": { "var": "R" }
                            },
                            {
                                "kind": "union_expr",
                                "left": { "const": "z" },
                                "right": { "const": "y" }
                            }
                        ]
                    }
                }
            }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "mneme_datalog_repl",
                "arguments": {
                    "contract_version": 1,
                    "request_id": "eg-3",
                    "scope": "project:cedar",
                    "action": "eclasses",
                    "session_id": "datalog-repl-1"
                }
            }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "mneme_datalog_repl",
                "arguments": {
                    "contract_version": 1,
                    "request_id": "eg-4",
                    "scope": "project:cedar",
                    "action": "extract",
                    "session_id": "datalog-repl-1",
                    "target": "add(\"y\", 0)",
                    "stratum": "accepted"
                }
            }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "mneme_datalog_repl",
                "arguments": {
                    "contract_version": 1,
                    "request_id": "eg-5",
                    "scope": "project:cedar",
                    "action": "extract",
                    "session_id": "datalog-repl-1",
                    "target": format!("record:{}", bigger_id.to_hex()),
                    "stratum": "proposed"
                }
            }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": {
                "name": "mneme_datalog_repl",
                "arguments": {
                    "contract_version": 1,
                    "request_id": "eg-6",
                    "scope": "project:cedar",
                    "action": "extract",
                    "session_id": "datalog-repl-1",
                    "target": nested,
                    "stratum": "proposed"
                }
            }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "tools/call",
            "params": {
                "name": "mneme_datalog_repl",
                "arguments": {
                    "contract_version": 1,
                    "request_id": "eg-7",
                    "scope": "project:cedar",
                    "action": "close",
                    "session_id": "datalog-repl-1"
                }
            }
        }),
    ];

    let mut child = std::process::Command::new(bin())
        .args([
            "agent",
            "mcp",
            "--full-catalog",
            "--session",
            session_path.to_str().expect("s"),
        ])
        .env_remove("MNEME_MCP_CODE_MODE")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn mcp");
    {
        let stdin = child.stdin.as_mut().expect("stdin");
        for req in &reqs {
            writeln!(stdin, "{req}").expect("write req");
        }
    }
    let mcp_out = child.wait_with_output().expect("mcp wait");
    assert!(
        mcp_out.status.success(),
        "mcp stderr: {}",
        String::from_utf8_lossy(&mcp_out.stderr)
    );
    let lines: Vec<serde_json::Value> = String::from_utf8_lossy(&mcp_out.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("parse rpc line"))
        .collect();
    assert_eq!(lines.len(), reqs.len(), "RPC responses: {lines:?}");

    let parse_tool_payload = |resp: &serde_json::Value| -> serde_json::Value {
        assert_eq!(
            resp["result"]["isError"],
            serde_json::json!(false),
            "tool call errored: {resp}"
        );
        let text = resp["result"]["content"][0]["text"]
            .as_str()
            .expect("content text");
        serde_json::from_str(text).expect("parse tool payload")
    };

    let ec_payload = parse_tool_payload(&lines[3]);
    assert!(
        ec_payload["eclasses"]["acceptedUnions"]
            .as_u64()
            .unwrap_or(0)
            >= 1
    );
    assert!(
        ec_payload["eclasses"]["proposedUnions"]
            .as_u64()
            .unwrap_or(0)
            >= 1
    );

    let ext_acc_payload = parse_tool_payload(&lines[4]);
    assert_eq!(ext_acc_payload["extracted"]["call"], "\"y\"");
    assert_eq!(ext_acc_payload["extracted"]["status"], "accepted");

    let ext_prop_payload = parse_tool_payload(&lines[5]);
    assert!(
        ext_prop_payload["extracted"]["call"]
            .as_str()
            .unwrap_or("")
            .contains(&smaller_id.to_hex()),
        "ext_prop_payload={ext_prop_payload}"
    );
    assert_eq!(ext_prop_payload["extracted"]["status"], "proposed");
    let mcp_nested = parse_tool_payload(&lines[6]);
    assert_eq!(mcp_nested["extracted"], cli_nested["extracted"]);
}
