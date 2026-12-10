//! End-to-end tests for:
//! - #79: OWL-EL-to-SHACL constraint rewriting -> `mneme-datalog` validation shapes
//! - #78: Warded Datalog+- (Vadalog) expressivity boundary fixture
//! - #77: Aware-style read-only provenance bindings (`mneme code verify-bindings`)

use std::collections::{BTreeMap, BTreeSet};

use mneme_cli::ontology::{
    ONTOLOGY_SCHEMA, OntologySpec, OwlElAxiom, WardedClass, analyze_wardedness,
    compile_owl_el_to_shapes, encode_rule_bundle_tagged_json, parse_ontology_spec,
    validate_vault_with_ontology,
};
use mneme_cli::provenance::{
    BindingKind, BindingManifest, BindingStatus, CodeBinding, DriftFinding,
    PROVENANCE_BINDING_SCHEMA, ProvenanceBinding, ReceiptBinding, VerifyBindingsOptions,
    parse_binding_manifest, verify_bindings,
};

fn run_mneme(args: &[&str]) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    Ok(std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()?)
}

fn run_git(repo: &std::path::Path, args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()?;
    assert!(
        out.status.success(),
        "git {} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn init_git_repo(repo: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    run_git(repo, &["init"])?;
    run_git(repo, &["config", "user.name", "Mneme Test"])?;
    run_git(repo, &["config", "user.email", "test@mneme.local"])?;
    Ok(())
}

fn open_ws(root: &std::path::Path) -> Result<mneme_store::Workspace, Box<dyn std::error::Error>> {
    Ok(mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )?)
}

fn init_vault(
    root: &std::path::Path,
) -> Result<mneme_store::Workspace, Box<dyn std::error::Error>> {
    let out = run_mneme(&["workspace", "init", root.to_str().ok_or("utf8 vault path")?])?;
    assert!(
        out.status.success(),
        "workspace init failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    open_ws(root)
}

fn det_record_id(seed: &str) -> mneme_core::RecordId {
    let digest = mneme_core::ContentDigest::of_source_bytes(seed.as_bytes());
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest.as_bytes()[..16]);
    mneme_core::RecordId::from_bytes(bytes)
}

fn det_revision_id(seed: &str) -> mneme_core::RevisionId {
    let digest = mneme_core::ContentDigest::of_source_bytes(seed.as_bytes());
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest.as_bytes()[..16]);
    mneme_core::RevisionId::from_bytes(bytes)
}

fn entity_draft(
    scope: &mneme_core::ScopeId,
    seed: &str,
    entity_type: &str,
    label: &str,
) -> (mneme_core::RecordId, mneme_store::RecordDraft) {
    let id = det_record_id(seed);
    let rev = det_revision_id(&format!("rev:{seed}"));
    let payload = mneme_core::Payload::new([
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
            mneme_core::Value::symbol_dictionary([]),
        ),
    ]);
    let draft = mneme_store::RecordDraft {
        record_id: id,
        revision_id: rev,
        predecessor: None,
        scope: scope.clone(),
        kind: mneme_core::RecordKind::Entity,
        schema_version: 1,
        payload,
    };
    (id, draft)
}

fn relation_draft(
    scope: &mneme_core::ScopeId,
    seed: &str,
    relation_type: &str,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    let id = det_record_id(seed);
    let rev = det_revision_id(&format!("rev:{seed}"));
    let from_ref = mneme_core::Reference::local(from, mneme_core::RecordKind::Entity).to_value();
    let to_ref = mneme_core::Reference::local(to, mneme_core::RecordKind::Entity).to_value();
    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("relation-type"),
            mneme_core::Value::symbol(relation_type),
        ),
        (mneme_core::Symbol::from("from"), from_ref),
        (mneme_core::Symbol::from("to"), to_ref),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::symbol_dictionary([]),
        ),
    ]);
    mneme_store::RecordDraft {
        record_id: id,
        revision_id: rev,
        predecessor: None,
        scope: scope.clone(),
        kind: mneme_core::RecordKind::Relation,
        schema_version: 1,
        payload,
    }
}

fn sample_ontology_spec() -> OntologySpec {
    OntologySpec {
        schema: ONTOLOGY_SCHEMA.to_owned(),
        id: "bfo-lite-shapes".to_owned(),
        version: "1.0".to_owned(),
        axioms: vec![
            OwlElAxiom::Subclass {
                sub: "paper".to_owned(),
                sup: "artifact".to_owned(),
            },
            OwlElAxiom::Subclass {
                sub: "artifact".to_owned(),
                sup: "continuant".to_owned(),
            },
            OwlElAxiom::Subclass {
                sub: "person".to_owned(),
                sup: "agent".to_owned(),
            },
            OwlElAxiom::Subclass {
                sub: "hybrid".to_owned(),
                sup: "continuant".to_owned(),
            },
            OwlElAxiom::Subclass {
                sub: "hybrid".to_owned(),
                sup: "occurrent".to_owned(),
            },
            OwlElAxiom::Disjoint {
                left: "continuant".to_owned(),
                right: "occurrent".to_owned(),
            },
            OwlElAxiom::Subproperty {
                sub: "authored_by".to_owned(),
                sup: "attributed_to".to_owned(),
            },
            OwlElAxiom::Domain {
                property: "attributed_to".to_owned(),
                class: "artifact".to_owned(),
            },
            OwlElAxiom::Range {
                property: "attributed_to".to_owned(),
                class: "agent".to_owned(),
            },
        ],
    }
}

fn default_limits() -> mneme_datalog::Limits {
    mneme_datalog::Limits {
        max_work: 100_000,
        max_time_ms: 5_000,
        max_result_rows: 1_000,
        max_supports_per_fact: 8,
        max_recursion_depth: 32,
    }
}

#[test]
fn owl_el_compiler_is_deterministic_and_roundtrips_tagged_json()
-> Result<(), Box<dyn std::error::Error>> {
    let spec_a = sample_ontology_spec();
    let mut reversed_axioms = spec_a.axioms.clone();
    reversed_axioms.reverse();
    // Flip a symmetric disjoint axiom and add a duplicate to verify canonicalization.
    reversed_axioms.push(OwlElAxiom::Disjoint {
        left: "occurrent".to_owned(),
        right: "continuant".to_owned(),
    });
    let spec_b = OntologySpec {
        axioms: reversed_axioms,
        ..spec_a.clone()
    };

    let compiled_a = compile_owl_el_to_shapes(&spec_a)?;
    let compiled_b = compile_owl_el_to_shapes(&spec_b)?;
    assert_eq!(compiled_a.bundle, compiled_b.bundle);
    assert!(compiled_a.has_violation_rules);

    let encoded_a = encode_rule_bundle_tagged_json(&compiled_a.bundle)?;
    let encoded_b = encode_rule_bundle_tagged_json(&compiled_b.bundle)?;
    assert_eq!(encoded_a, encoded_b);

    // Roundtrip through canonical Preserves decoder + mneme_api::parse_bundle.
    let decoded_val = mneme_core::decode_document(&encoded_a)?;
    let parsed_bundle = mneme_api::parse_bundle(&decoded_val, &mneme_core::Path::root())
        .map_err(|err| format!("parse_bundle failed: {err:?}"))?;
    assert_eq!(parsed_bundle, compiled_a.bundle);
    Ok(())
}

#[test]
fn owl_el_compiler_rejects_invalid_spec_and_identifiers() {
    let bad_schema = r#"{"schema":"wrong.v1","id":"x","version":"1","axioms":[]}"#;
    assert!(parse_ontology_spec(bad_schema).is_err());

    let bad_ident = OntologySpec {
        schema: ONTOLOGY_SCHEMA.to_owned(),
        id: "bad".to_owned(),
        version: "1".to_owned(),
        axioms: vec![OwlElAxiom::Subclass {
            sub: "has spaces".to_owned(),
            sup: "continuant".to_owned(),
        }],
    };
    assert!(compile_owl_el_to_shapes(&bad_ident).is_err());
}

#[test]
fn owl_el_shapes_validate_clean_and_violating_vaults_end_to_end()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let vault_dir = tmp.path().join("vault");
    let mut ws = init_vault(&vault_dir)?;
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "ontology")?;

    // 1. Clean vault: paper -> artifact -> continuant; person -> agent; authored_by -> attributed_to.
    let (paper_id, paper_rec) = entity_draft(&scope, "ent:paper1", "paper", "Vadalog Paper");
    let (person_id, person_rec) = entity_draft(&scope, "ent:person1", "person", "Alice");
    let valid_edge = relation_draft(&scope, "rel:authored1", "authored_by", paper_id, person_id);
    let base = ws.current_revision()?;
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "test".to_owned(),
        scope: scope.clone(),
        idempotency_key: "clean-seed".to_owned(),
        records: vec![paper_rec, person_rec, valid_edge],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;

    let spec = sample_ontology_spec();
    let clean_report =
        validate_vault_with_ontology(&mut ws, &scope, None, &spec, default_limits())?;
    assert!(clean_report.is_complete);
    assert!(clean_report.valid);
    assert_eq!(clean_report.violation_count, 0);
    assert!(clean_report.violations.is_empty());

    // Write ontology spec to disk and verify CLI `--vault --strict` passes on clean vault.
    let spec_path = tmp.path().join("ontology.json");
    std::fs::write(&spec_path, serde_json::to_string_pretty(&spec)?)?;
    let clean_cli = run_mneme(&[
        "datalog",
        "compile-ontology",
        spec_path.to_str().ok_or("utf8 spec path")?,
        "--vault",
        vault_dir.to_str().ok_or("utf8 vault path")?,
        "--scope",
        "project:ontology",
        "--strict",
    ])?;
    assert!(
        clean_cli.status.success(),
        "clean CLI check failed: {}",
        String::from_utf8_lossy(&clean_cli.stderr)
    );
    let clean_cli_json: serde_json::Value = serde_json::from_slice(&clean_cli.stdout)?;
    assert_eq!(clean_cli_json["valid"], true);
    assert_eq!(clean_cli_json["violationCount"], 0);

    // 2. Inject three distinct violations:
    //    - hybrid entity (disjoint continuant & occurrent via subclass diamond)
    //    - person --authored_by--> paper (violates BOTH domain=artifact AND range=agent via subproperty!)
    let (hybrid_id, hybrid_rec) = entity_draft(&scope, "ent:hybrid1", "hybrid", "Bad Hybrid");
    let reversed_edge = relation_draft(&scope, "rel:bad_edge", "authored_by", person_id, paper_id);
    let base = ws.current_revision()?;
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "test".to_owned(),
        scope: scope.clone(),
        idempotency_key: "violation-seed".to_owned(),
        records: vec![hybrid_rec, reversed_edge],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;

    let bad_report = validate_vault_with_ontology(&mut ws, &scope, None, &spec, default_limits())?;
    assert!(bad_report.is_complete);
    assert!(!bad_report.valid);
    assert_eq!(bad_report.violation_count, 3);

    let kinds: BTreeSet<&str> = bad_report
        .violations
        .iter()
        .map(|v| v.kind.as_str())
        .collect();
    assert_eq!(
        kinds,
        BTreeSet::from(["disjoint_classes", "domain_mismatch", "range_mismatch"])
    );
    assert!(
        bad_report
            .violations
            .iter()
            .any(|v| v.kind == "disjoint_classes" && v.focus == hybrid_id.to_hex())
    );
    assert!(
        bad_report
            .violations
            .iter()
            .any(|v| v.kind == "domain_mismatch" && v.focus == person_id.to_hex())
    );
    assert!(
        bad_report
            .violations
            .iter()
            .any(|v| v.kind == "range_mismatch" && v.focus == paper_id.to_hex())
    );

    // Verify CLI emits RuleBundle file usable directly by `mneme memory query`, AND `--strict` exits 1.
    let bundle_path = tmp.path().join("shapes.json");
    let bad_cli = run_mneme(&[
        "datalog",
        "compile-ontology",
        spec_path.to_str().ok_or("utf8 spec path")?,
        "--out",
        bundle_path.to_str().ok_or("utf8 bundle path")?,
        "--vault",
        vault_dir.to_str().ok_or("utf8 vault path")?,
        "--scope",
        "project:ontology",
        "--strict",
    ])?;
    assert_eq!(bad_cli.status.code(), Some(1));
    let bad_cli_json: serde_json::Value = serde_json::from_slice(&bad_cli.stdout)?;
    assert_eq!(bad_cli_json["valid"], false);
    assert_eq!(bad_cli_json["violationCount"], 3);

    let query_out = run_mneme(&[
        "memory",
        "query",
        vault_dir.to_str().ok_or("utf8 vault path")?,
        "--scope",
        "project:ontology",
        "--rules",
        bundle_path.to_str().ok_or("utf8 bundle path")?,
        "--relation",
        "shape_violation",
    ])?;
    assert!(
        query_out.status.success(),
        "memory query failed: {}",
        String::from_utf8_lossy(&query_out.stderr)
    );
    let query_json: serde_json::Value = serde_json::from_slice(&query_out.stdout)?;
    assert_eq!(
        query_json["rows"].as_array().map(Vec::len),
        Some(3),
        "compiled bundle must evaluate identically via mneme memory query"
    );
    Ok(())
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct WardedFixture {
    schema: String,
    cases: Vec<WardedFixtureCase>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct WardedFixtureCase {
    id: String,
    expected_class: WardedClass,
    expected_mneme_validate_ok: bool,
    #[serde(default)]
    expected_diagnostic_code: Option<String>,
    base_predicates: BTreeMap<String, usize>,
    rules: Vec<FixtureRule>,
}

#[derive(serde::Deserialize)]
struct FixtureRule {
    id: String,
    head: FixtureAtom,
    body: Vec<FixtureAtom>,
}

#[derive(serde::Deserialize)]
struct FixtureAtom {
    predicate: String,
    terms: Vec<FixtureTerm>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum FixtureTerm {
    Var { var: String },
    Sym { sym: String },
}

fn fixture_atom_to_datalog(atom: &FixtureAtom) -> mneme_datalog::Atom {
    let terms = atom
        .terms
        .iter()
        .map(|term| match term {
            FixtureTerm::Var { var } => mneme_datalog::Term::var(var.clone()),
            FixtureTerm::Sym { sym } => {
                mneme_datalog::Term::constant(mneme_core::Value::symbol(sym.clone()))
            }
        })
        .collect();
    mneme_datalog::Atom::new(atom.predicate.clone(), terms)
}

#[test]
fn warded_datalog_boundary_fixture_matches_engine_and_analyzer()
-> Result<(), Box<dyn std::error::Error>> {
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let fixture_path = manifest_dir
        .join("../..")
        .join("fixtures/datalog/warded-boundary.json");
    let fixture_text = std::fs::read_to_string(&fixture_path)?;
    let fixture: WardedFixture = serde_json::from_str(&fixture_text)?;
    assert_eq!(fixture.schema, "mneme.warded-boundary-fixture.v1");
    assert_eq!(fixture.cases.len(), 3);

    let mut safe_bundle: Option<mneme_datalog::RuleBundle> = None;

    for case in &fixture.cases {
        let rules = case
            .rules
            .iter()
            .map(|r| {
                mneme_datalog::Rule::new(
                    r.id.clone(),
                    fixture_atom_to_datalog(&r.head),
                    r.body
                        .iter()
                        .map(|a| mneme_datalog::Literal::Positive(fixture_atom_to_datalog(a)))
                        .collect(),
                )
            })
            .collect();
        let bundle = mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
            id: case.id.clone(),
            version: "1.0".to_owned(),
            schema_version: 1,
            base_predicates: case.base_predicates.clone(),
            complete_predicates: BTreeSet::new(),
            rules,
        });

        let analysis = analyze_wardedness(&bundle);
        assert_eq!(
            analysis.class, case.expected_class,
            "wardedness mismatch for fixture case {}",
            case.id
        );

        let validation = bundle.validate();
        assert_eq!(
            validation.is_ok(),
            case.expected_mneme_validate_ok,
            "RuleBundle::validate mismatch for fixture case {}",
            case.id
        );
        if let Some(expected_code) = case.expected_diagnostic_code.as_deref() {
            let diagnostics = validation
                .err()
                .ok_or("expected validation diagnostics for existential rule")?;
            assert!(
                diagnostics.iter().any(|d| d.code == expected_code),
                "case {} missing expected diagnostic code {expected_code}; got {:?}",
                case.id,
                diagnostics
            );
        }

        if case.expected_class == WardedClass::MnemeDatalogSafe {
            safe_bundle = Some(bundle);
        }
    }

    // Evaluate the safe fixture case on a real vault to verify transitive + inverse closure.
    let safe_bundle = safe_bundle.ok_or("missing safe fixture case")?;
    let tmp = tempfile::tempdir()?;
    let vault_dir = tmp.path().join("vault");
    let mut ws = init_vault(&vault_dir)?;
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "warded")?;
    let (a_id, a_rec) = entity_draft(&scope, "ent:a", "artifact", "Crate A");
    let (b_id, b_rec) = entity_draft(&scope, "ent:b", "artifact", "Crate B");
    let (c_id, c_rec) = entity_draft(&scope, "ent:c", "artifact", "Crate C");
    let ab = relation_draft(&scope, "rel:ab", "direct_depends_on", a_id, b_id);
    let bc = relation_draft(&scope, "rel:bc", "direct_depends_on", b_id, c_id);
    let base = ws.current_revision()?;
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "test".to_owned(),
        scope: scope.clone(),
        idempotency_key: "warded-safe-seed".to_owned(),
        records: vec![a_rec, b_rec, c_rec, ab, bc],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;

    let revision = ws.current_revision()?;
    let mut svc = mneme_datalog::Service::new(&mut ws);
    let build = svc.build(mneme_datalog::BuildRequest {
        actor: "test".to_owned(),
        scope,
        revision,
        bundle: safe_bundle,
        limits: default_limits(),
        publish: false,
        incomplete_extents: BTreeSet::new(),
        cancellation: None,
        access: mneme_memory::Access::Operator,
        at: None,
    })?;
    let inv_result = svc.query_build(
        &build,
        mneme_datalog::Query::all("required_by".to_owned(), 100),
    )?;
    // Transitive dep has (a,b), (b,c), (a,c) -> inverse required_by has 3 pairs including (c,a).
    assert_eq!(inv_result.rows.len(), 3);
    assert!(
        inv_result
            .rows
            .iter()
            .any(|row| row.values == vec![c_id.to_value(), a_id.to_value()])
    );
    Ok(())
}

#[test]
fn provenance_bindings_verify_intact_stale_and_missing_end_to_end()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let repo_dir = tmp.path().join("sample-repo");
    let vault_dir = tmp.path().join("vault");
    std::fs::create_dir_all(repo_dir.join("src"))?;
    init_git_repo(&repo_dir)?;

    let source_v1 = "pub fn compute_metric(x: u64) -> u64 {\n    x.saturating_add(1)\n}\n";
    let src_file = repo_dir.join("src/lib.rs");
    std::fs::write(&src_file, source_v1)?;
    run_git(&repo_dir, &["add", "."])?;
    run_git(&repo_dir, &["commit", "-m", "v1"])?;
    let rev_v1 = run_git(&repo_dir, &["rev-parse", "HEAD"])?;
    let digest_v1 = mneme_core::ContentDigest::of_source_bytes(source_v1.as_bytes()).to_hex();

    let mut ws = init_vault(&vault_dir)?;

    // Index the repository via `mneme code index`.
    let index_out = run_mneme(&[
        "code",
        "index",
        vault_dir.to_str().ok_or("utf8 vault path")?,
        repo_dir.to_str().ok_or("utf8 repo path")?,
        "--scope",
        "project:code",
        "--repo",
        "sample-repo",
    ])?;
    assert!(
        index_out.status.success(),
        "mneme code index failed: {}",
        String::from_utf8_lossy(&index_out.stderr)
    );

    // Commit a decision-note entity in `project:decisions` and a typed ReproducibilityReceipt
    // episode in `project:code`.
    let decision_scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "decisions")?;
    let code_scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "code")?;
    let (note_id, note_draft) =
        entity_draft(&decision_scope, "decision:note1", "decision", "Metric ADR");
    let base = ws.current_revision()?;
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "test".to_owned(),
        scope: decision_scope.clone(),
        idempotency_key: "note-seed".to_owned(),
        records: vec![note_draft],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;

    let receipt = mneme_core::ReproducibilityReceipt {
        subject_digest: digest_v1.clone(),
        git_rev: rev_v1.clone(),
        flake_lock_digest: "flake-digest-v1".to_owned(),
        command_spec_digest: "cmd-spec-v1".to_owned(),
        seed_class: "deterministic".to_owned(),
        boundary_conditions: vec!["offline".to_owned()],
        outcome: "passed".to_owned(),
        metrics_digest: "metrics-v1".to_owned(),
    };
    let receipt_digest = receipt.digest().to_hex();
    let verdict = mneme_core::OracleVerdict {
        tool: "cargo-test".to_owned(),
        target: "src/lib.rs".to_owned(),
        outcome: "passed".to_owned(),
        artifact_digest: digest_v1.clone(),
        toolchain_digest: "flake-digest-v1".to_owned(),
        eval_rev: rev_v1.clone(),
        receipt: Some(receipt.clone()),
    };
    let ep_id = det_record_id("episode:receipt1");
    let ep_rev = det_revision_id("rev:episode:receipt1");
    let ep_payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("actor"),
            mneme_core::Value::string("oracle-runner"),
        ),
        (
            mneme_core::Symbol::from("episode-type"),
            mneme_core::Value::symbol("oracle-verdict"),
        ),
        (
            mneme_core::Symbol::from("occurred"),
            mneme_core::ValidTime::Unknown.to_value(),
        ),
        (
            mneme_core::Symbol::from("summary"),
            mneme_core::Value::string("cargo-test passed on src/lib.rs"),
        ),
        (
            mneme_core::Symbol::from("oracle-verdict"),
            verdict.to_value(),
        ),
        (
            mneme_core::Symbol::from("reproducibility-receipt"),
            receipt.to_value(),
        ),
    ]);
    let base = ws.current_revision()?;
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "test".to_owned(),
        scope: code_scope.clone(),
        idempotency_key: "receipt-seed".to_owned(),
        records: vec![mneme_store::RecordDraft {
            record_id: ep_id,
            revision_id: ep_rev,
            predecessor: None,
            scope: code_scope.clone(),
            kind: mneme_core::RecordKind::Episode,
            schema_version: 1,
            payload: ep_payload,
        }],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;
    let rev_before_verify = ws.current_revision()?;

    // 1. Intact binding manifest covering symbol, file, live repo, and ReproducibilityReceipt.
    let manifest = BindingManifest {
        schema: PROVENANCE_BINDING_SCHEMA.to_owned(),
        note_id: Some(note_id.to_hex()),
        note_path: Some("docs/decision-workspace.md".to_owned()),
        bindings: vec![ProvenanceBinding {
            id: "fig-metric-claim".to_owned(),
            kind: BindingKind::Figure,
            anchor: Some("#metric-figure".to_owned()),
            note_id: None,
            code: Some(CodeBinding {
                repo: "sample-repo".to_owned(),
                path: Some("src/lib.rs".to_owned()),
                symbol: Some("compute_metric".to_owned()),
                symbol_kind: Some("fn".to_owned()),
                expected_git_rev: Some(rev_v1.clone()),
                expected_content_digest: Some(digest_v1.clone()),
            }),
            receipt: Some(ReceiptBinding {
                episode_id: Some(ep_id.to_hex()),
                tool: Some("cargo-test".to_owned()),
                target: Some("src/lib.rs".to_owned()),
                expected_receipt_digest: Some(receipt_digest.clone()),
                expected_subject_digest: Some(digest_v1.clone()),
                expected_git_rev: Some(rev_v1.clone()),
                expected_flake_lock_digest: Some("flake-digest-v1".to_owned()),
                expected_outcome: Some("passed".to_owned()),
            }),
        }],
    };
    let manifest_path = tmp.path().join("bindings.json");
    std::fs::write(&manifest_path, serde_json::to_string_pretty(&manifest)?)?;

    // CLI check must pass with exit 0 and leave the workspace revision untouched (read-only).
    let intact_cli = run_mneme(&[
        "code",
        "verify-bindings",
        vault_dir.to_str().ok_or("utf8 vault path")?,
        manifest_path.to_str().ok_or("utf8 manifest path")?,
        "--scope",
        "project:decisions",
        "--code-scope",
        "project:code",
        "--repo-root",
        repo_dir.to_str().ok_or("utf8 repo path")?,
        "--strict",
    ])?;
    assert!(
        intact_cli.status.success(),
        "intact verify-bindings failed: stdout={} stderr={}",
        String::from_utf8_lossy(&intact_cli.stdout),
        String::from_utf8_lossy(&intact_cli.stderr)
    );
    let intact_json: serde_json::Value = serde_json::from_slice(&intact_cli.stdout)?;
    assert_eq!(intact_json["allIntact"], true);
    assert_eq!(intact_json["intactCount"], 1);
    assert_eq!(ws.current_revision()?, rev_before_verify);

    // 2. Edit live file and commit v2 -> live repo drifts and receipt becomes stale vs live code!
    let source_v2 = "pub fn compute_metric(x: u64) -> u64 {\n    x.saturating_add(2)\n}\n";
    std::fs::write(&src_file, source_v2)?;
    run_git(&repo_dir, &["add", "."])?;
    run_git(&repo_dir, &["commit", "-m", "v2"])?;

    let stale_cli = run_mneme(&[
        "code",
        "verify-bindings",
        vault_dir.to_str().ok_or("utf8 vault path")?,
        manifest_path.to_str().ok_or("utf8 manifest path")?,
        "--scope",
        "project:decisions",
        "--code-scope",
        "project:code",
        "--repo-root",
        repo_dir.to_str().ok_or("utf8 repo path")?,
        "--strict",
    ])?;
    assert_eq!(stale_cli.status.code(), Some(1));
    let stale_json: serde_json::Value = serde_json::from_slice(&stale_cli.stdout)?;
    assert_eq!(stale_json["allIntact"], false);
    assert_eq!(stale_json["staleCount"], 1);

    let ro_ws = mneme_store::Workspace::open_read_only(
        &vault_dir,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )?;
    let stale_report = verify_bindings(
        &ro_ws,
        &manifest,
        &VerifyBindingsOptions {
            scope: &decision_scope,
            code_scope: &code_scope,
            repo_root: Some(&repo_dir),
        },
    )?;
    assert_eq!(stale_report.bindings[0].status, BindingStatus::Stale);
    let findings = &stale_report.bindings[0].findings;
    assert!(
        findings
            .iter()
            .any(|f| matches!(f, DriftFinding::LiveRepoGitRevDrifted { .. }))
    );
    assert!(
        findings
            .iter()
            .any(|f| matches!(f, DriftFinding::LiveFileDigestDrifted { .. }))
    );
    assert!(
        findings
            .iter()
            .any(|f| matches!(f, DriftFinding::ReceiptCodeRevMismatch { .. }))
    );

    // 3. Missing symbol + mismatched receipt outcome are cleanly reported.
    let missing_manifest = BindingManifest {
        schema: PROVENANCE_BINDING_SCHEMA.to_owned(),
        note_id: None,
        note_path: None,
        bindings: vec![
            ProvenanceBinding {
                id: "missing-sym".to_owned(),
                kind: BindingKind::Claim,
                anchor: None,
                note_id: None,
                code: Some(CodeBinding {
                    repo: "sample-repo".to_owned(),
                    path: Some("src/lib.rs".to_owned()),
                    symbol: Some("nonexistent_fn".to_owned()),
                    symbol_kind: None,
                    expected_git_rev: None,
                    expected_content_digest: None,
                }),
                receipt: None,
            },
            ProvenanceBinding {
                id: "bad-outcome".to_owned(),
                kind: BindingKind::Table,
                anchor: None,
                note_id: None,
                code: None,
                receipt: Some(ReceiptBinding {
                    episode_id: None,
                    tool: Some("cargo-test".to_owned()),
                    target: Some("src/lib.rs".to_owned()),
                    expected_receipt_digest: None,
                    expected_subject_digest: None,
                    expected_git_rev: None,
                    expected_flake_lock_digest: Some("other-flake-digest".to_owned()),
                    expected_outcome: Some("verified".to_owned()),
                }),
            },
        ],
    };
    let mixed_report = verify_bindings(
        &ro_ws,
        &missing_manifest,
        &VerifyBindingsOptions {
            scope: &decision_scope,
            code_scope: &code_scope,
            repo_root: None,
        },
    )?;
    assert_eq!(mixed_report.missing_count, 1);
    assert_eq!(mixed_report.stale_count, 1);
    assert_eq!(mixed_report.bindings[0].status, BindingStatus::Missing);
    assert_eq!(mixed_report.bindings[1].status, BindingStatus::Stale);
    assert!(
        mixed_report.bindings[1]
            .findings
            .iter()
            .any(|f| matches!(f, DriftFinding::ReceiptToolchainDrifted { .. }))
    );
    assert!(
        mixed_report.bindings[1]
            .findings
            .iter()
            .any(|f| matches!(f, DriftFinding::ReceiptOutcomeMismatch { .. }))
    );

    // 4. Reject path traversal in binding manifest.
    let traversal_json = r#"{
        "schema": "mneme.provenance-binding.v1",
        "bindings": [{
            "id": "bad-path",
            "kind": "claim",
            "code": { "repo": "sample-repo", "path": "../secret.txt" }
        }]
    }"#;
    assert!(parse_binding_manifest(traversal_json).is_err());

    Ok(())
}
