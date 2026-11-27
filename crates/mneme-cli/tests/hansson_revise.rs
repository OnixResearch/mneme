//! End-to-end CLI tests for `mneme memory revise --plan` and
//! `mneme memory retain ... kernel-contract --dry-run`.
#![allow(unknown_lints, no_unwrap)] // integration test harness panics on setup failure
#![allow(clippy::expect_used)] // test assertions panic on unexpected failure

const SOURCE_A: &[u8] = b"= Launch Memo A\n\nLaunch target is May 5.\n";
const SOURCE_B: &[u8] = b"= Launch Memo B\n\nSecond independent confirmation.\n";
const SOURCE_C: &[u8] = b"= LLM Summary C\n\nExtracted summary.\n";

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "revise").expect("valid scope")
}

fn run_mneme(args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()
        .expect("run mneme binary")
}

fn open_workspace(root: &std::path::Path) -> mneme_store::Workspace {
    mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(2_000),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .expect("open workspace")
}

fn seed_revision_workspace(root: &std::path::Path) -> mneme_core::WorkspaceRevisionId {
    let mut workspace = mneme_store::Workspace::create(
        root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_000),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .expect("create workspace");
    let project_scope = scope();
    let entity = mneme_store::RecordDraft {
        schema_version: 2,
        kind: mneme_core::RecordKind::Entity,
        record_id: mneme_core::fixtures::entity_id(),
        revision_id: rev(0x02),
        predecessor: None,
        scope: project_scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol("project"),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string("Mneme"),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary([]),
            ),
        ]),
    };
    let (s1, b1) = mneme_memory::build_source(
        rid(0x10),
        rev(0x11),
        &project_scope,
        mneme_memory::SourceOptions {
            bytes: SOURCE_A,
            media_type: "text/asciidoc",
            entity: Some(mneme_core::fixtures::entity_id()),
            path_hint: None,
        },
    )
    .expect("s1");
    let (s2, b2) = mneme_memory::build_source(
        rid(0x12),
        rev(0x13),
        &project_scope,
        mneme_memory::SourceOptions {
            bytes: SOURCE_B,
            media_type: "text/asciidoc",
            entity: Some(mneme_core::fixtures::entity_id()),
            path_hint: None,
        },
    )
    .expect("s2");
    let (s3, b3) = mneme_memory::build_source(
        rid(0x14),
        rev(0x15),
        &project_scope,
        mneme_memory::SourceOptions {
            bytes: SOURCE_C,
            media_type: "text/asciidoc",
            entity: Some(mneme_core::fixtures::entity_id()),
            path_hint: None,
        },
    )
    .expect("s3");
    let base = workspace.current_revision().expect("base");
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "seed".to_owned(),
            scope: project_scope.clone(),
            idempotency_key: "seed-sources".to_owned(),
            records: vec![entity, s1, s2, s3],
            source_blobs: vec![b1, b2, b3],
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("commit sources");

    let span = Some(mneme_core::SourceSpan::new(0, 10).expect("span"));
    let ev1 = mneme_memory::build_evidence(
        rid(0x20),
        rev(0x21),
        &project_scope,
        mneme_memory::EvidenceOptions {
            assertion: rid(0x30),
            source: rid(0x10),
            source_revision: rev(0x11),
            span,
            anchor: None,
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let ev2 = mneme_memory::build_evidence(
        rid(0x22),
        rev(0x23),
        &project_scope,
        mneme_memory::EvidenceOptions {
            assertion: rid(0x30),
            source: rid(0x12),
            source_revision: rev(0x13),
            span,
            anchor: None,
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let ev3 = mneme_memory::build_evidence(
        rid(0x24),
        rev(0x25),
        &project_scope,
        mneme_memory::EvidenceOptions {
            assertion: rid(0x32),
            source: rid(0x14),
            source_revision: rev(0x15),
            span,
            anchor: None,
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::ModelExtraction,
            ancestry: &[],
        },
    );
    let p_authored = mneme_memory::build_proposed_assertion(
        rid(0x30),
        rev(0x31),
        &project_scope,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: "base-authored",
            value: mneme_core::Value::string("verified"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "human",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[
                mneme_core::Reference::local(rid(0x20), mneme_core::RecordKind::Evidence),
                mneme_core::Reference::local(rid(0x22), mneme_core::RecordKind::Evidence),
            ],
            extraction: None,
            superseded_by: None,
        },
    );
    let p_model = mneme_memory::build_proposed_assertion(
        rid(0x32),
        rev(0x33),
        &project_scope,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: "base-model",
            value: mneme_core::Value::string("extracted"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::ModelExtraction,
            asserted_by: "llm",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[mneme_core::Reference::local(
                rid(0x24),
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    let conclusion = mneme_memory::build_proposed_assertion(
        rid(0x34),
        rev(0x35),
        &project_scope,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: "launch-date",
            value: mneme_core::Value::string("May 5"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::Inference,
            asserted_by: "engine",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[],
            extraction: None,
            superseded_by: None,
        },
    );
    let independent = mneme_memory::build_proposed_assertion(
        rid(0x36),
        rev(0x37),
        &project_scope,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: "independent-fact",
            value: mneme_core::Value::string("stays"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::Inference,
            asserted_by: "engine",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[],
            extraction: None,
            superseded_by: None,
        },
    );
    let base = workspace.current_revision().expect("base");
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "seed".to_owned(),
            scope: project_scope.clone(),
            idempotency_key: "seed-assertions".to_owned(),
            records: vec![ev1, ev2, ev3, p_authored, p_model, conclusion, independent],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("commit assertions");

    let eval_rev = workspace.current_revision().expect("eval rev");
    let d_conclusion = mneme_memory::build_derivation(
        rid(0x40),
        rev(0x41),
        &project_scope,
        mneme_memory::DerivationOptions {
            conclusion: rid(0x34),
            premises: &[
                mneme_core::Reference::local(rid(0x30), mneme_core::RecordKind::Assertion),
                mneme_core::Reference::local(rid(0x32), mneme_core::RecordKind::Assertion),
            ],
            rule_id: "rule-launch",
            rule_version: 1,
            evaluation_revision: eval_rev,
            completeness: "complete",
        },
    );
    let d_independent = mneme_memory::build_derivation(
        rid(0x42),
        rev(0x43),
        &project_scope,
        mneme_memory::DerivationOptions {
            conclusion: rid(0x36),
            premises: &[mneme_core::Reference::local(
                rid(0x30),
                mneme_core::RecordKind::Assertion,
            )],
            rule_id: "rule-independent",
            rule_version: 1,
            evaluation_revision: eval_rev,
            completeness: "complete",
        },
    );
    workspace
        .commit(mneme_store::CommitCommand {
            base: eval_rev,
            actor: "seed".to_owned(),
            scope: project_scope,
            idempotency_key: "seed-derivations".to_owned(),
            records: vec![d_conclusion, d_independent],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("commit derivations");
    workspace.current_revision().expect("final rev")
}

#[test]
fn memory_revise_plan_outputs_minimal_entrenchment_incision_without_mutating() {
    let temp = tempfile::tempdir().expect("tempdir");
    let rev_before = seed_revision_workspace(temp.path());
    let root_str = temp.path().to_str().expect("utf8 path");
    let entity_hex = mneme_core::fixtures::entity_id().to_hex();

    let output = run_mneme(&[
        "memory",
        "revise",
        root_str,
        "--scope",
        "project:revise",
        "--actor",
        "operator",
        "--idempotency-key",
        "revise-launch-may-12",
        "--subject",
        &entity_hex,
        "--predicate",
        "launch-date",
        "--value",
        "May 12",
        "--plan",
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let json: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("valid json output");
    assert_eq!(json["mode"], "plan-only");
    assert_eq!(json["committed"], false);
    assert_eq!(json["operationKind"], "kernel-contract");
    assert_eq!(
        json["conflictingAssertions"],
        serde_json::json!([rid(0x34).to_hex()])
    );
    assert_eq!(
        json["kernels"],
        serde_json::json!([[rid(0x30).to_hex(), rid(0x32).to_hex()]])
    );
    assert_eq!(
        json["incisedPremises"],
        serde_json::json!([rid(0x32).to_hex()])
    );
    assert_eq!(
        json["invalidatedDerivations"],
        serde_json::json!([rid(0x40).to_hex()])
    );
    assert_eq!(json["proposedAssertion"]["predicate"], "launch-date");
    assert_eq!(json["proposedAssertion"]["stance"], "affirm");

    let rev_after = open_workspace(temp.path())
        .current_revision()
        .expect("after rev");
    assert_eq!(
        rev_after, rev_before,
        "revise --plan must never silently mutate workspace state"
    );
}

#[test]
fn memory_revise_refuses_execution_without_plan_flag() {
    let temp = tempfile::tempdir().expect("tempdir");
    let rev_before = seed_revision_workspace(temp.path());
    let root_str = temp.path().to_str().expect("utf8 path");
    let target_hex = rid(0x34).to_hex();

    let output = run_mneme(&[
        "memory",
        "revise",
        root_str,
        "--scope",
        "project:revise",
        "--actor",
        "operator",
        "--idempotency-key",
        "no-plan-flag",
        "--contract",
        &target_hex,
    ]);
    assert!(!output.status.success(), "must refuse without --plan");
    let rev_after = open_workspace(temp.path())
        .current_revision()
        .expect("after rev");
    assert_eq!(rev_after, rev_before);
}

#[test]
fn memory_retain_kernel_contract_dry_run_reports_kernels_and_incision() {
    let temp = tempfile::tempdir().expect("tempdir");
    let rev_before = seed_revision_workspace(temp.path());
    let root_str = temp.path().to_str().expect("utf8 path");
    let target_hex = rid(0x34).to_hex();

    let output = run_mneme(&[
        "memory",
        "retain",
        root_str,
        "kernel-contract",
        "--scope",
        "project:revise",
        "--actor",
        "operator",
        "--idempotency-key",
        "retain-contract-dry-run",
        "--assertion",
        &target_hex,
        "--dry-run",
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid json");
    assert_eq!(json["operationKind"], "kernel-contract");
    assert_eq!(
        json["contraction"]["incisedPremises"],
        serde_json::json!([rid(0x32).to_hex()])
    );
    let rev_after = open_workspace(temp.path())
        .current_revision()
        .expect("after rev");
    assert_eq!(rev_after, rev_before);
}
