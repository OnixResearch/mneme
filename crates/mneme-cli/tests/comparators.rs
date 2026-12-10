//! End-to-end CLI integration tests for Wave 17 Track 5 Research Comparators:
//! - `#85` ScholarCatalyst catalytic reranker (`mneme memory recall --reranker catalytic`)
//! - `#68` PageIndex hierarchical tree-navigation recall (`mneme memory tree-nav`)
//! - `#80` NeurOWL ontology bridge-axiom abduction (`mneme memory abduce-axioms`)
//! - `#104` ALBI iterative Prolog rule induction (`mneme memory induce-rules`)
#![cfg_attr(dylint_lib = "octet", feature(register_tool), register_tool(octet))]

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn invalid(message: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, message.to_owned())
}

fn run_mneme(args: &[&str]) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    Ok(std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()?)
}

fn succeed_json(args: &[&str]) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let output = run_mneme(args)?;
    assert!(
        output.status.success(),
        "mneme {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn path_str(path: &std::path::Path) -> Result<&str, Box<dyn std::error::Error>> {
    path.to_str()
        .ok_or_else(|| invalid("non-UTF-8 test path").into())
}

fn init_ws(root: &std::path::Path) -> Result<mneme_store::Workspace, Box<dyn std::error::Error>> {
    Ok(mneme_store::Workspace::create(
        root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_000_000_000),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )?)
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn entity_draft(
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    scope: &mneme_core::ScopeId,
    entity_type: &str,
    label: &str,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id,
        revision_id,
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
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
                mneme_core::Value::dictionary([]),
            ),
        ]),
    }
}

fn relation_draft(
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    scope: &mneme_core::ScopeId,
    relation_type: &str,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Relation,
        record_id,
        revision_id,
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("relation-type"),
                mneme_core::Value::symbol(relation_type),
            ),
            (
                mneme_core::Symbol::from("from"),
                mneme_core::Reference::Local {
                    target: from,
                    kind: mneme_core::RecordKind::Entity,
                }
                .to_value(),
            ),
            (
                mneme_core::Symbol::from("to"),
                mneme_core::Reference::Local {
                    target: to,
                    kind: mneme_core::RecordKind::Entity,
                }
                .to_value(),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary([]),
            ),
        ]),
    }
}

#[test]
fn recall_catalytic_reranker_opt_in_and_default_none() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("ws-catalytic");
    let scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "catalyst").map_err(invalid)?;
    let mut ws = init_ws(&root)?;
    let base = ws.current_revision()?;

    let (src_a, blob_a) = mneme_memory::build_source(
        rid(0x11),
        rev(0x12),
        &scope,
        mneme_memory::SourceOptions {
            bytes: b"Graph theory spectral clustering over molecular lattices.",
            media_type: "text/plain; charset=utf-8",
            entity: None,
            path_hint: Some("cluster-a.md"),
        },
    )
    .map_err(|error| invalid(&error.to_string()))?;
    let (src_b, blob_b) = mneme_memory::build_source(
        rid(0x21),
        rev(0x22),
        &scope,
        mneme_memory::SourceOptions {
            bytes:
                b"Catalytic synthesis bridges spectral clustering with protein folding dynamics.",
            media_type: "text/plain; charset=utf-8",
            entity: None,
            path_hint: Some("bridge.md"),
        },
    )
    .map_err(|error| invalid(&error.to_string()))?;
    let (src_c, blob_c) = mneme_memory::build_source(
        rid(0x31),
        rev(0x32),
        &scope,
        mneme_memory::SourceOptions {
            bytes: b"Protein folding dynamics energy landscape optimization.",
            media_type: "text/plain; charset=utf-8",
            entity: None,
            path_hint: Some("cluster-b.md"),
        },
    )
    .map_err(|error| invalid(&error.to_string()))?;

    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "test-author".to_owned(),
        scope,
        idempotency_key: "seed-catalytic".to_owned(),
        records: vec![src_a, src_b, src_c],
        source_blobs: vec![blob_a, blob_b, blob_c],
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;
    drop(ws);

    // Default (`none`) omits rerank metadata.
    let baseline = succeed_json(&[
        "memory",
        "recall",
        path_str(&root)?,
        "--scope",
        "project:catalyst",
        "--query",
        "spectral clustering protein folding",
        "--json",
    ])?;
    assert!(
        baseline.get("rerank").is_none(),
        "default --reranker none must not attach rerank diagnostics: {baseline}"
    );
    assert!(
        baseline["candidates"]
            .as_array()
            .is_some_and(|items| !items.is_empty()),
        "expected lexical recall candidates: {baseline}"
    );

    // Opt-in `--reranker catalytic` runs ScholarCatalyst and reports pinned identity.
    let catalytic = succeed_json(&[
        "memory",
        "recall",
        path_str(&root)?,
        "--scope",
        "project:catalyst",
        "--query",
        "spectral clustering protein folding",
        "--reranker",
        "catalytic",
        "--json",
    ])?;
    assert_eq!(
        catalytic["rerank"]["identity"]["adapterId"],
        "mneme-scholar-catalyst-v1"
    );
    assert_eq!(
        catalytic["rerank"]["identity"]["modelId"],
        "catalytic-bridge-fixedpoint-v1"
    );
    assert_eq!(catalytic["rerank"]["status"], "applied");
    assert!(
        catalytic["rerank"]["candidatesReranked"]
            .as_i64()
            .is_some_and(|count| count >= 1),
        "expected reranked candidates: {catalytic}"
    );

    // Invalid `--reranker` value fails closed.
    let invalid_out = run_mneme(&[
        "memory",
        "recall",
        path_str(&root)?,
        "--scope",
        "project:catalyst",
        "--query",
        "spectral",
        "--reranker",
        "unknown-reranker",
    ])?;
    assert!(!invalid_out.status.success());
    Ok(())
}

#[test]
fn tree_nav_returns_hierarchical_hits_and_path_provenance_read_only() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("ws-treenav");
    let scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "treenav").map_err(invalid)?;
    let mut ws = init_ws(&root)?;
    let base = ws.current_revision()?;

    let markdown = concat!(
        "# Architecture\n\nOverview of Mneme subsystems.\n\n",
        "## Storage\n\nLedger and content-addressed blobs.\n\n",
        "### Merkle Proofs\n\nRFC 6962 history inclusion proofs and consistency verification.\n\n",
        "## User Interface\n\nDesktop panes and keyboard shortcuts.\n"
    );
    let (src, blob) = mneme_memory::build_source(
        rid(0x41),
        rev(0x42),
        &scope,
        mneme_memory::SourceOptions {
            bytes: markdown.as_bytes(),
            media_type: "text/markdown; charset=utf-8",
            entity: None,
            path_hint: Some("architecture.md"),
        },
    )
    .map_err(|error| invalid(&error.to_string()))?;

    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "test-author".to_owned(),
        scope,
        idempotency_key: "seed-treenav".to_owned(),
        records: vec![src],
        source_blobs: vec![blob],
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;
    let revision_before = ws.current_revision()?.to_hex();
    drop(ws);

    let out = succeed_json(&[
        "memory",
        "tree-nav",
        path_str(&root)?,
        "--scope",
        "project:treenav",
        "--query",
        "merkle proofs consistency verification",
        "--json",
    ])?;
    assert_eq!(out["schema"], "mneme.memory-tree-nav.v1");
    assert_eq!(out["readOnly"], true);
    assert_eq!(out["revision"], revision_before);
    assert_eq!(out["documentsScanned"], 1);
    let hits = out["hits"]
        .as_array()
        .ok_or_else(|| invalid("missing hits array"))?;
    let top = hits
        .first()
        .ok_or_else(|| invalid("expected at least one hit"))?;
    assert_eq!(top["title"], "Merkle Proofs");
    assert!(
        top["pathLabel"]
            .as_str()
            .is_some_and(|label| label.contains("Architecture -> Storage -> Merkle Proofs")),
        "expected full ancestor path in {top}"
    );
    assert!(
        top["path"].as_array().is_some_and(|steps| steps.len() >= 3),
        "expected structured path steps in {top}"
    );

    // Strictly read-only: revision did not change.
    let status = succeed_json(&["workspace", "status", path_str(&root)?])?;
    assert_eq!(status["revision"], revision_before);
    Ok(())
}

#[test]
fn abduce_axioms_proposes_minimal_bridges_and_checks_disjointness_read_only() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("ws-abduce");
    let scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "ontology").map_err(invalid)?;
    let mut ws = init_ws(&root)?;
    let base = ws.current_revision()?;

    // Three entities of class `paper` that all link via `cites` to `author` entities,
    // providing >= 2 witnesses for Domain(cites -> paper) and Range(cites -> author).
    let records = vec![
        entity_draft(rid(0x51), rev(0x61), &scope, "paper", "Paper A"),
        entity_draft(rid(0x52), rev(0x62), &scope, "paper", "Paper B"),
        entity_draft(rid(0x53), rev(0x63), &scope, "author", "Author X"),
        entity_draft(rid(0x54), rev(0x64), &scope, "author", "Author Y"),
        relation_draft(rid(0x55), rev(0x65), &scope, "cites", rid(0x51), rid(0x53)),
        relation_draft(rid(0x56), rev(0x66), &scope, "cites", rid(0x52), rid(0x54)),
    ];
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "test-author".to_owned(),
        scope,
        idempotency_key: "seed-abduce".to_owned(),
        records,
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;
    let revision_before = ws.current_revision()?.to_hex();
    drop(ws);

    let out = succeed_json(&[
        "memory",
        "abduce-axioms",
        path_str(&root)?,
        "--scope",
        "project:ontology",
        "--min-witness-count",
        "2",
        "--json",
    ])?;
    assert_eq!(out["schema"], "mneme.memory-abduce-axioms.v1");
    assert_eq!(out["readOnly"], true);
    assert_eq!(out["proposedOnly"], true);
    assert_eq!(out["revision"], revision_before);
    let proposals = out["proposals"]
        .as_array()
        .ok_or_else(|| invalid("missing proposals array"))?;
    assert!(
        proposals.len() >= 2,
        "expected domain & range proposals, got {out}"
    );
    for proposal in proposals {
        assert_eq!(proposal["status"], "proposed");
        assert_eq!(proposal["counterexampleChecked"], true);
    }
    assert!(
        proposals
            .iter()
            .any(|p| p["canonicalKey"] == "domain:cites->paper"),
        "expected domain:cites->paper in {out}"
    );
    assert!(
        proposals
            .iter()
            .any(|p| p["canonicalKey"] == "range:cites->author"),
        "expected range:cites->author in {out}"
    );

    // Passing existing `domain:cites->paper` removes it from new proposals.
    let axioms_file = dir.path().join("axioms.json");
    std::fs::write(
        &axioms_file,
        serde_json::json!([
            { "kind": "domain", "property": "cites", "class": "paper" }
        ])
        .to_string(),
    )?;
    let filtered = succeed_json(&[
        "memory",
        "abduce-axioms",
        path_str(&root)?,
        "--scope",
        "project:ontology",
        "--axioms-json",
        path_str(&axioms_file)?,
        "--min-witness-count",
        "2",
        "--json",
    ])?;
    let filtered_proposals = filtered["proposals"]
        .as_array()
        .ok_or_else(|| invalid("missing proposals array"))?;
    assert!(
        !filtered_proposals
            .iter()
            .any(|p| p["canonicalKey"] == "domain:cites->paper"),
        "existing domain axiom should not be re-proposed: {filtered}"
    );

    // Strictly read-only: revision did not change.
    let status = succeed_json(&["workspace", "status", path_str(&root)?])?;
    assert_eq!(status["revision"], revision_before);
    Ok(())
}

#[test]
fn induce_rules_returns_proposed_horn_clauses_with_zero_negative_falsification() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("ws-induce");
    let ws = init_ws(&root)?;
    let revision_before = ws.current_revision()?.to_hex();
    drop(ws);

    let examples_file = dir.path().join("examples.json");
    std::fs::write(
        &examples_file,
        serde_json::json!({
            "background": [
                "verified_key(alice)",
                "verified_key(bob)",
                "endorsed_by(carol, root_ca)",
                "endorsed_by(dave, root_ca)",
                "endorsed_by(mallory, untrusted_ca)"
            ],
            "positives": [
                "trusted(alice)",
                "trusted(bob)",
                "trusted(carol)",
                "trusted(dave)"
            ],
            "negatives": [
                "trusted(mallory)",
                "trusted(eve)"
            ]
        })
        .to_string(),
    )?;

    let out = succeed_json(&[
        "memory",
        "induce-rules",
        path_str(&root)?,
        "--scope",
        "project:albi",
        "--examples-json",
        path_str(&examples_file)?,
        "--json",
    ])?;
    assert_eq!(out["schema"], "mneme.memory-induce-rules.v1");
    assert_eq!(out["readOnly"], true);
    assert_eq!(out["proposedOnly"], true);
    assert_eq!(out["revision"], revision_before);
    assert_eq!(out["status"], "complete");
    assert_eq!(out["targetPredicate"], "trusted");
    assert_eq!(out["totalNegativeFalsified"], 0);
    let rules = out["proposedRules"]
        .as_array()
        .ok_or_else(|| invalid("missing proposedRules"))?;
    assert_eq!(rules.len(), 2, "expected 2 disjunctive rules in {out}");
    for rule in rules {
        assert_eq!(rule["status"], "proposed");
        assert_eq!(rule["receipt"]["negativeFalsified"], 0);
    }

    // Strictly read-only: revision did not change.
    let status = succeed_json(&["workspace", "status", path_str(&root)?])?;
    assert_eq!(status["revision"], revision_before);
    Ok(())
}
