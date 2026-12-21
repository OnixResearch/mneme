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

fn create_seed_workspace(root: &std::path::Path) -> mneme_store::Workspace {
    mneme_store::Workspace::create(
        root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_000),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .expect("create workspace")
}

fn entity_record(project_scope: &mneme_core::ScopeId) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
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
    }
}

fn built_source(
    project_scope: &mneme_core::ScopeId,
    (id_byte, rev_byte): (u8, u8),
    bytes: &[u8],
) -> (mneme_store::RecordDraft, mneme_store::SourceBlobDraft) {
    mneme_memory::build_source(
        rid(id_byte),
        rev(rev_byte),
        project_scope,
        mneme_memory::SourceOptions {
            bytes,
            media_type: "text/asciidoc",
            entity: Some(mneme_core::fixtures::entity_id()),
            path_hint: None,
        },
    )
    .expect("build source")
}

fn source_records(
    project_scope: &mneme_core::ScopeId,
) -> (
    Vec<mneme_store::RecordDraft>,
    Vec<mneme_store::SourceBlobDraft>,
) {
    let (s1, b1) = built_source(project_scope, (0x10, 0x11), SOURCE_A);
    let (s2, b2) = built_source(project_scope, (0x12, 0x13), SOURCE_B);
    let (s3, b3) = built_source(project_scope, (0x14, 0x15), SOURCE_C);
    (vec![s1, s2, s3], vec![b1, b2, b3])
}

fn evidence_records(project_scope: &mneme_core::ScopeId) -> Vec<mneme_store::RecordDraft> {
    let span = Some(mneme_core::SourceSpan::new(0, 10).expect("span"));
    let ev1 = mneme_memory::build_evidence(
        rid(0x20),
        rev(0x21),
        project_scope,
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
        project_scope,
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
        project_scope,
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
    let records = vec![ev1, ev2, ev3];
    assert_eq!(
        records.len(),
        3,
        "three evidence records support the seeded assertions"
    );
    assert!(
        records
            .iter()
            .all(|record| record.kind == mneme_core::RecordKind::Evidence),
        "every seeded support record must be evidence"
    );
    assert_ne!(
        records[0].record_id, records[1].record_id,
        "evidence records must use distinct identities"
    );
    records
}

struct AssertionSeed<'a> {
    id_byte: u8,
    rev_byte: u8,
    predicate: &'a str,
    value: &'a str,
    origin: mneme_core::Origin,
    asserted_by: &'a str,
    evidence: &'a [mneme_core::Reference],
}

fn assertion_record(
    project_scope: &mneme_core::ScopeId,
    seed: AssertionSeed<'_>,
) -> mneme_store::RecordDraft {
    mneme_memory::build_proposed_assertion(
        rid(seed.id_byte),
        rev(seed.rev_byte),
        project_scope,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: seed.predicate,
            value: mneme_core::Value::string(seed.value),
            stance: mneme_memory::Stance::Affirm,
            origin: seed.origin,
            asserted_by: seed.asserted_by,
            valid_time: mneme_core::ValidTime::always(),
            evidence: seed.evidence,
            extraction: None,
            superseded_by: None,
        },
    )
}

fn assertion_records(project_scope: &mneme_core::ScopeId) -> Vec<mneme_store::RecordDraft> {
    vec![
        assertion_record(
            project_scope,
            AssertionSeed {
                id_byte: 0x30,
                rev_byte: 0x31,
                predicate: "base-authored",
                value: "verified",
                origin: mneme_core::Origin::AuthoredStatement,
                asserted_by: "human",
                evidence: &[
                    mneme_core::Reference::local(rid(0x20), mneme_core::RecordKind::Evidence),
                    mneme_core::Reference::local(rid(0x22), mneme_core::RecordKind::Evidence),
                ],
            },
        ),
        assertion_record(
            project_scope,
            AssertionSeed {
                id_byte: 0x32,
                rev_byte: 0x33,
                predicate: "base-model",
                value: "extracted",
                origin: mneme_core::Origin::ModelExtraction,
                asserted_by: "llm",
                evidence: &[mneme_core::Reference::local(
                    rid(0x24),
                    mneme_core::RecordKind::Evidence,
                )],
            },
        ),
        assertion_record(
            project_scope,
            AssertionSeed {
                id_byte: 0x34,
                rev_byte: 0x35,
                predicate: "launch-date",
                value: "May 5",
                origin: mneme_core::Origin::Inference,
                asserted_by: "engine",
                evidence: &[],
            },
        ),
        assertion_record(
            project_scope,
            AssertionSeed {
                id_byte: 0x36,
                rev_byte: 0x37,
                predicate: "independent-fact",
                value: "stays",
                origin: mneme_core::Origin::Inference,
                asserted_by: "engine",
                evidence: &[],
            },
        ),
    ]
}

struct DerivationSeed<'a> {
    id_byte: u8,
    rev_byte: u8,
    conclusion_byte: u8,
    premises: &'a [mneme_core::Reference],
    rule_id: &'a str,
    evaluation_revision: mneme_core::WorkspaceRevisionId,
}

fn derivation_record(
    project_scope: &mneme_core::ScopeId,
    seed: DerivationSeed<'_>,
) -> mneme_store::RecordDraft {
    mneme_memory::build_derivation(
        rid(seed.id_byte),
        rev(seed.rev_byte),
        project_scope,
        mneme_memory::DerivationOptions {
            conclusion: rid(seed.conclusion_byte),
            premises: seed.premises,
            rule_id: seed.rule_id,
            rule_version: 1,
            evaluation_revision: seed.evaluation_revision,
            completeness: "complete",
        },
    )
}

fn derivation_records(
    project_scope: &mneme_core::ScopeId,
    evaluation_revision: mneme_core::WorkspaceRevisionId,
) -> Vec<mneme_store::RecordDraft> {
    vec![
        derivation_record(
            project_scope,
            DerivationSeed {
                id_byte: 0x40,
                rev_byte: 0x41,
                conclusion_byte: 0x34,
                premises: &[
                    mneme_core::Reference::local(rid(0x30), mneme_core::RecordKind::Assertion),
                    mneme_core::Reference::local(rid(0x32), mneme_core::RecordKind::Assertion),
                ],
                rule_id: "rule-launch",
                evaluation_revision,
            },
        ),
        derivation_record(
            project_scope,
            DerivationSeed {
                id_byte: 0x42,
                rev_byte: 0x43,
                conclusion_byte: 0x36,
                premises: &[mneme_core::Reference::local(
                    rid(0x30),
                    mneme_core::RecordKind::Assertion,
                )],
                rule_id: "rule-independent",
                evaluation_revision,
            },
        ),
    ]
}

struct SeedCommit<'a> {
    key: &'a str,
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
}

fn commit_seed(
    workspace: &mut mneme_store::Workspace,
    project_scope: &mneme_core::ScopeId,
    base: mneme_core::WorkspaceRevisionId,
    commit: SeedCommit<'_>,
) -> mneme_core::WorkspaceRevisionId {
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "seed".to_owned(),
            scope: project_scope.clone(),
            idempotency_key: commit.key.to_owned(),
            records: commit.records,
            source_blobs: commit.source_blobs,
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("seed commit");
    workspace.current_revision().expect("seed revision")
}

fn seed_revision_workspace(root: &std::path::Path) -> mneme_core::WorkspaceRevisionId {
    let mut workspace = create_seed_workspace(root);
    let project_scope = scope();
    let initial = workspace.current_revision().expect("base");
    let (sources, source_blobs) = source_records(&project_scope);
    let mut records = vec![entity_record(&project_scope)];
    records.extend(sources);
    let base = commit_seed(
        &mut workspace,
        &project_scope,
        initial,
        SeedCommit {
            key: "seed-sources",
            records,
            source_blobs,
        },
    );
    assert_ne!(
        base, initial,
        "source seed commit must advance the revision"
    );

    let mut records = evidence_records(&project_scope);
    records.extend(assertion_records(&project_scope));
    let eval_rev = commit_seed(
        &mut workspace,
        &project_scope,
        base,
        SeedCommit {
            key: "seed-assertions",
            records,
            source_blobs: Vec::new(),
        },
    );
    assert_ne!(
        eval_rev, base,
        "assertion seed commit must advance the revision"
    );
    let records = derivation_records(&project_scope, eval_rev);
    let final_rev = commit_seed(
        &mut workspace,
        &project_scope,
        eval_rev,
        SeedCommit {
            key: "seed-derivations",
            records,
            source_blobs: Vec::new(),
        },
    );
    assert_ne!(
        final_rev, eval_rev,
        "derivation seed commit must advance the revision"
    );
    final_rev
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
