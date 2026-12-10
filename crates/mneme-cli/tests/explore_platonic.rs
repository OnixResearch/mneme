//! End-to-end integration tests for rich `vein` ingestion (`seam_cluster`,
//! `member_of`, `type_unit`, `type_shape_cluster`, `isomorphic_type_shape`) and
//! the read-only Platonic Code Semantics & Cross-Repo Sparks analyzer
//! (`crates/mneme-cli/src/explorecmd/platonic.rs`).
#![allow(clippy::expect_used)] // Test fixtures fail by panic at the fixture boundary, never in production code.

#[derive(Debug)]
#[allow(dead_code)]
pub enum CliError {
    Message(String),
}

#[path = "../src/explorecmd/platonic.rs"]
mod platonic;

use sha2::Digest as _;

fn run_mneme(args: &[&str]) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    Ok(std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()?)
}

fn init_vault(path: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let out = run_mneme(&["workspace", "init", path.to_str().ok_or("utf8 vault path")?])?;
    assert!(
        out.status.success(),
        "workspace init failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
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

fn det_record_id(tag: &str) -> mneme_core::RecordId {
    let digest = sha2::Sha256::digest(tag.as_bytes());
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    mneme_core::RecordId::from_bytes(bytes)
}

fn det_revision_id(tag: &str) -> mneme_core::RevisionId {
    let digest = sha2::Sha256::digest(tag.as_bytes());
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    mneme_core::RevisionId::from_bytes(bytes)
}

fn local_ref(id: mneme_core::RecordId, kind: &str) -> mneme_core::Value {
    mneme_core::Value::record(
        mneme_core::Value::symbol("local-ref"),
        vec![id.to_value(), mneme_core::Value::symbol(kind)],
    )
}

fn prop_sym<'a>(env: &'a mneme_core::RecordEnvelope, key: &str) -> Option<&'a str> {
    env.payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
        .and_then(|d| d.get(&mneme_core::Value::symbol(key)))
        .and_then(mneme_core::Value::as_symbol)
        .map(mneme_core::Symbol::as_str)
}

fn prop_str<'a>(env: &'a mneme_core::RecordEnvelope, key: &str) -> Option<&'a str> {
    env.payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
        .and_then(|d| d.get(&mneme_core::Value::symbol(key)))
        .and_then(mneme_core::Value::as_string)
}

fn rich_vein_fixture() -> serde_json::Value {
    serde_json::json!({
        "files_indexed": 8,
        "matches": [
            {
                "kind": "function",
                "jaccard": 0.94,
                "containment": 0.96,
                "shared_shingles": 24,
                "exact_ast_match": "exact-normalized-ast",
                "left": {
                    "repo": "mneme",
                    "path": "crates/mneme-core/src/merkle.rs",
                    "symbol": "compute_merkle_envelope_digest",
                    "start_line": 10,
                    "end_line": 55,
                    "token_count": 140,
                    "blake3": "1111111111111111"
                },
                "right": {
                    "repo": "cairn",
                    "path": "crates/cairn-core/src/merkle.rs",
                    "symbol": "hash_merkle_envelope_digest",
                    "start_line": 12,
                    "end_line": 57,
                    "token_count": 140,
                    "blake3": "2222222222222222"
                }
            }
        ],
        "clusters": [
            {
                "id": "seam_merkle_01",
                "kind": "function",
                "exact_kind": "exact-normalized-ast",
                "member_count": 2,
                "repo_count": 2,
                "crate_count": 2,
                "duplicated_lines": 45,
                "avg_jaccard": 0.94,
                "roi_score": 101.25,
                "category": "logic",
                "members": [
                    {
                        "repo": "mneme",
                        "path": "crates/mneme-core/src/merkle.rs",
                        "symbol": "compute_merkle_envelope_digest",
                        "start_line": 10,
                        "end_line": 55,
                        "token_count": 140,
                        "blake3": "1111111111111111"
                    },
                    {
                        "repo": "cairn",
                        "path": "crates/cairn-core/src/merkle.rs",
                        "symbol": "hash_merkle_envelope_digest",
                        "start_line": 12,
                        "end_line": 57,
                        "token_count": 140,
                        "blake3": "2222222222222222"
                    }
                ]
            },
            {
                "id": "seam_retry_02",
                "kind": "function",
                "exact_kind": "literal-parameterized",
                "member_count": 2,
                "repo_count": 2,
                "crate_count": 2,
                "duplicated_lines": 30,
                "avg_jaccard": 0.88,
                "roi_score": 56.25,
                "category": "logic",
                "members": [
                    {
                        "repo": "lattice",
                        "path": "crates/lattice-net/src/backoff.rs",
                        "symbol": "exponential_jitter_backoff",
                        "start_line": 5,
                        "end_line": 35,
                        "token_count": 90,
                        "blake3": "3333333333333333"
                    },
                    {
                        "repo": "kiln",
                        "path": "crates/kiln-client/src/retry.rs",
                        "symbol": "compute_jitter_backoff",
                        "start_line": 8,
                        "end_line": 38,
                        "token_count": 90,
                        "blake3": "4444444444444444"
                    }
                ]
            }
        ],
        "structural_type_clusters": [
            {
                "shape_blake3": "aabbccddeeff0011",
                "kind": "struct",
                "canonical_signature": "struct { receipt_digest: String, provenance_epoch: u64, merkle_root: [u8; 32] }",
                "member_count": 2,
                "repo_count": 2,
                "language": "rust",
                "members": [
                    {
                        "repo": "mneme",
                        "path": "crates/mneme-core/src/receipt.rs",
                        "name": "ProvenanceReceiptHeader",
                        "line": 24,
                        "serde_attrs": ["rename_all = \"camelCase\""]
                    },
                    {
                        "repo": "lattice",
                        "path": "crates/lattice-core/src/wire.rs",
                        "name": "DagReceiptHeader",
                        "line": 41,
                        "serde_attrs": ["rename_all = \"camelCase\""]
                    }
                ]
            }
        ]
    })
}

#[test]
fn import_clones_ingests_clusters_and_type_shapes_strictly_proposed_and_idempotent()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let vault = tmp.path().join("code-vault");
    init_vault(&vault)?;

    let vein_path = tmp.path().join("vein-rich.json");
    std::fs::write(&vein_path, serde_json::to_vec(&rich_vein_fixture())?)?;

    let vault_str = vault.to_str().ok_or("utf8 vault")?;
    let vein_str = vein_path.to_str().ok_or("utf8 vein")?;

    let first = run_mneme(&[
        "code",
        "import-clones",
        vault_str,
        vein_str,
        "--scope",
        "project:code",
    ])?;
    assert!(
        first.status.success(),
        "first import-clones failed: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    let first_json: serde_json::Value = serde_json::from_slice(&first.stdout)?;
    assert_eq!(first_json["committed"], true);
    assert_eq!(first_json["matchesRead"], 1);
    assert_eq!(first_json["proposedCloneRelations"], 1);
    assert_eq!(first_json["seamClustersRead"], 2);
    assert_eq!(first_json["seamClusters"], 2);
    assert_eq!(first_json["proposedMemberOfRelations"], 4);
    assert_eq!(first_json["typeShapeClustersRead"], 1);
    assert_eq!(first_json["typeShapeClusters"], 1);
    assert_eq!(first_json["typeUnits"], 2);
    assert_eq!(first_json["proposedIsomorphicTypeShapes"], 2);
    // 1 clone proposal + 2 seam_cluster proposals + 1 type_shape_cluster proposal = 4
    assert_eq!(first_json["proposals"], 4);

    // Inspect committed records: strictly proposed, zero assertions!
    let ws = open_ws(&vault)?;
    let snap = ws.snapshot()?;
    let seq_after_first = snap.sequence;

    let mut seam_clusters = 0_usize;
    let mut type_shape_clusters = 0_usize;
    let mut type_units = 0_usize;
    let mut member_of_rels = 0_usize;
    let mut iso_type_rels = 0_usize;
    let mut proposals = 0_usize;

    for rec in &snap.records {
        assert_ne!(
            rec.kind,
            mneme_core::RecordKind::Assertion,
            "vein import must never silently promote an Assertion"
        );
        if rec.kind == mneme_core::RecordKind::Entity {
            let etype = rec
                .payload
                .get("entity-type")
                .and_then(mneme_core::Value::as_symbol)
                .map(mneme_core::Symbol::as_str);
            match etype {
                Some("seam_cluster") => {
                    seam_clusters += 1;
                    assert_eq!(prop_sym(rec, "status"), Some("proposed"));
                }
                Some("type_shape_cluster") => {
                    type_shape_clusters += 1;
                    assert_eq!(prop_sym(rec, "status"), Some("proposed"));
                    assert_eq!(prop_str(rec, "shape-blake3"), Some("aabbccddeeff0011"));
                    assert_eq!(
                        prop_str(rec, "canonical-signature"),
                        Some(
                            "struct { receipt_digest: String, provenance_epoch: u64, merkle_root: [u8; 32] }"
                        )
                    );
                }
                Some("type_unit") => {
                    type_units += 1;
                    assert_eq!(prop_sym(rec, "status"), Some("proposed"));
                }
                _ => {}
            }
        } else if rec.kind == mneme_core::RecordKind::Relation {
            let rtype = rec
                .payload
                .get("relation-type")
                .and_then(mneme_core::Value::as_symbol)
                .map(mneme_core::Symbol::as_str);
            match rtype {
                Some("member_of") => {
                    member_of_rels += 1;
                    assert_eq!(prop_sym(rec, "status"), Some("proposed"));
                }
                Some("isomorphic_type_shape") => {
                    iso_type_rels += 1;
                    assert_eq!(prop_sym(rec, "status"), Some("proposed"));
                }
                _ => {}
            }
        } else if rec.kind == mneme_core::RecordKind::Proposal {
            proposals += 1;
            let status = rec
                .payload
                .get("status")
                .and_then(mneme_core::Value::as_symbol)
                .map(mneme_core::Symbol::as_str);
            assert_eq!(status, Some("proposed"));
        }
    }

    assert_eq!(seam_clusters, 2);
    assert_eq!(type_shape_clusters, 1);
    assert_eq!(type_units, 2);
    assert_eq!(member_of_rels, 4);
    assert_eq!(iso_type_rels, 2);
    assert_eq!(proposals, 4);

    // Re-importing the exact same payload must be a zero-write idempotent no-op.
    let second = run_mneme(&[
        "code",
        "import-clones",
        vault_str,
        vein_str,
        "--scope",
        "project:code",
        "--idempotency-key",
        "reimport-check-2",
    ])?;
    assert!(
        second.status.success(),
        "second import-clones failed: {}",
        String::from_utf8_lossy(&second.stderr)
    );
    let second_json: serde_json::Value = serde_json::from_slice(&second.stdout)?;
    assert_eq!(second_json["committed"], false);
    assert_eq!(second_json["recordsWritten"], 0);
    assert_eq!(ws.status()?.sequence, seq_after_first);

    Ok(())
}

#[test]
fn analyze_platonic_surfaces_all_five_lenses_strictly_read_only()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let code_vault = tmp.path().join("code-vault");
    let theory_vault = tmp.path().join("theory-vault");
    init_vault(&code_vault)?;
    init_vault(&theory_vault)?;

    // 1. Ingest rich vein JSON into code_vault.
    let vein_path = tmp.path().join("vein.json");
    std::fs::write(&vein_path, serde_json::to_vec(&rich_vein_fixture())?)?;
    let imp = run_mneme(&[
        "code",
        "import-clones",
        code_vault.to_str().ok_or("utf8 code vault")?,
        vein_path.to_str().ok_or("utf8 vein")?,
        "--scope",
        "project:code",
    ])?;
    assert!(
        imp.status.success(),
        "import-clones failed: {}",
        String::from_utf8_lossy(&imp.stderr)
    );

    // 2. Attach epistemic signals in code_vault:
    //    - Decision on `seam_merkle_01` + accepted Assertion on mneme's `compute_merkle_envelope_digest`
    //      -> creates a cross-repo ProofTransferGap to cairn's `hash_merkle_envelope_digest`!
    //    - Failing oracle_verdict Episode on lattice's `exponential_jitter_backoff`
    //      -> creates a cross-repo BugContagionSpark to kiln's `compute_jitter_backoff`!
    //    - Accepted Assertion on mneme's `ProvenanceReceiptHeader`
    //      -> creates a cross-repo isomorphic_type_shape ProofTransferGap to lattice's `DagReceiptHeader`!
    let mut code_ws = open_ws(&code_vault)?;
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "code")?;
    let status = code_ws.status()?;
    let next_seq = status.sequence.saturating_add(1);

    let merkle_seam_id = det_record_id("code:seam_cluster:seam_merkle_01");
    let mneme_merkle_unit = det_record_id(
        "code:unit:mneme:crates/mneme-core/src/merkle.rs:compute_merkle_envelope_digest:1111111111111111",
    );
    let lattice_backoff_unit = det_record_id(
        "code:unit:lattice:crates/lattice-net/src/backoff.rs:exponential_jitter_backoff:3333333333333333",
    );
    let mneme_type_unit = det_record_id(
        "code:type_unit:mneme:crates/mneme-core/src/receipt.rs:ProvenanceReceiptHeader:24",
    );

    let ts = mneme_core::Timestamp::from_nanos(1_700_000_000_000_000_000);
    let valid_time = mneme_core::ValidTime::instant(ts).to_value();

    let decision_id = det_record_id("test:decision:seam_merkle_01");
    let decision_draft = mneme_store::RecordDraft {
        schema_version: 2,
        kind: mneme_core::RecordKind::Decision,
        record_id: decision_id,
        revision_id: det_revision_id("test:rev:decision:1"),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("decision-kind"),
                mneme_core::Value::symbol("extract_shared_crate"),
            ),
            (
                mneme_core::Symbol::from("target"),
                local_ref(merkle_seam_id, "entity"),
            ),
            (
                mneme_core::Symbol::from("actor"),
                mneme_core::Value::string("architect".to_owned()),
            ),
            (
                mneme_core::Symbol::from("policy"),
                mneme_core::Value::string("earned-abstraction".to_owned()),
            ),
            (
                mneme_core::Symbol::from("input-revision"),
                status.revision.to_value(),
            ),
            (
                mneme_core::Symbol::from("outcome"),
                mneme_core::Value::symbol("approved"),
            ),
            (
                mneme_core::Symbol::from("rationale"),
                mneme_core::Value::string(
                    "Extract merkle envelope digest into content-identity-core".to_owned(),
                ),
            ),
            (
                mneme_core::Symbol::from("evidence"),
                mneme_core::Value::Set(std::collections::BTreeSet::new()),
            ),
        ]),
    };

    let assertion_merkle_id = det_record_id("test:assertion:merkle_verified");
    let assertion_merkle = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Assertion,
        record_id: assertion_merkle_id,
        revision_id: det_revision_id("test:rev:assertion:1"),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("subject"),
                local_ref(mneme_merkle_unit, "entity"),
            ),
            (
                mneme_core::Symbol::from("predicate"),
                mneme_core::Value::symbol("lean_proved_deterministic"),
            ),
            (
                mneme_core::Symbol::from("value"),
                mneme_core::Value::string("verified by kernel proof".to_owned()),
            ),
            (
                mneme_core::Symbol::from("stance"),
                mneme_core::Value::symbol("affirm"),
            ),
            (
                mneme_core::Symbol::from("lifecycle"),
                mneme_core::Value::symbol("accepted"),
            ),
            (
                mneme_core::Symbol::from("origin"),
                mneme_core::Value::symbol("authored-statement"),
            ),
            (
                mneme_core::Symbol::from("asserted-by"),
                mneme_core::Value::string("verifier".to_owned()),
            ),
            (mneme_core::Symbol::from("valid-time"), valid_time.clone()),
            (
                mneme_core::Symbol::from("evidence"),
                mneme_core::Value::Set(std::collections::BTreeSet::new()),
            ),
        ]),
    };

    let assertion_type_id = det_record_id("test:assertion:type_wire_compat");
    let assertion_type = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Assertion,
        record_id: assertion_type_id,
        revision_id: det_revision_id("test:rev:assertion:2"),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("subject"),
                local_ref(mneme_type_unit, "entity"),
            ),
            (
                mneme_core::Symbol::from("predicate"),
                mneme_core::Value::symbol("canonical_preserves_wire_tested"),
            ),
            (
                mneme_core::Symbol::from("value"),
                mneme_core::Value::string("golden roundtrip passes".to_owned()),
            ),
            (
                mneme_core::Symbol::from("stance"),
                mneme_core::Value::symbol("affirm"),
            ),
            (
                mneme_core::Symbol::from("lifecycle"),
                mneme_core::Value::symbol("accepted"),
            ),
            (
                mneme_core::Symbol::from("origin"),
                mneme_core::Value::symbol("authored-statement"),
            ),
            (
                mneme_core::Symbol::from("asserted-by"),
                mneme_core::Value::string("verifier".to_owned()),
            ),
            (mneme_core::Symbol::from("valid-time"), valid_time.clone()),
            (
                mneme_core::Symbol::from("evidence"),
                mneme_core::Value::Set(std::collections::BTreeSet::new()),
            ),
        ]),
    };

    let failing_ep_id = det_record_id("test:episode:failing_backoff");
    let failing_episode = mneme_store::RecordDraft {
        schema_version: 2,
        kind: mneme_core::RecordKind::Episode,
        record_id: failing_ep_id,
        revision_id: det_revision_id(&format!("test:rev:ep:{next_seq}")),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("actor"),
                mneme_core::Value::string("cargo-test".to_owned()),
            ),
            (
                mneme_core::Symbol::from("episode-type"),
                mneme_core::Value::symbol("oracle_verdict"),
            ),
            (mneme_core::Symbol::from("occurred"), valid_time),
            (
                mneme_core::Symbol::from("summary"),
                mneme_core::Value::string("overflow panic on high retry exponent".to_owned()),
            ),
            (
                mneme_core::Symbol::from("oracle-kind"),
                mneme_core::Value::symbol("cargo-test"),
            ),
            (
                mneme_core::Symbol::from("verdict"),
                mneme_core::Value::symbol("failed"),
            ),
            (
                mneme_core::Symbol::from("target-entity"),
                local_ref(lattice_backoff_unit, "entity"),
            ),
        ]),
    };

    code_ws.commit(mneme_store::CommitCommand {
        base: status.revision,
        actor: "test-harness".to_owned(),
        scope: scope.clone(),
        idempotency_key: "platonic-epistemic-signals".to_owned(),
        records: vec![
            decision_draft,
            assertion_merkle,
            assertion_type,
            failing_episode,
        ],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;

    // 3. Populate peer theory_vault with a research document matching the
    //    merkle envelope digest & provenance receipt concepts.
    let mut theory_ws = open_ws(&theory_vault)?;
    let theory_scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::User, "research")?;
    let theory_status = theory_ws.status()?;
    let note_bytes = b"= Canonical Merkle Envelope Digest & Provenance Receipt Headers\n\nContent-addressed provenance receipt headers bind merkle envelope digest roots across epochs with deterministic exponential jitter backoff for distributed synchronization.\n";
    let digest = mneme_core::ContentDigest::of_source_bytes(note_bytes);
    let theory_entity_id = det_record_id("theory:entity:merkle-note");
    let theory_src_id = det_record_id("theory:source:merkle-note");
    let theory_doc_id = det_record_id("theory:doc:merkle-note");

    let theory_entity = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: theory_entity_id,
        revision_id: det_revision_id("theory:rev:ent:1"),
        predecessor: None,
        scope: theory_scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol("paper"),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string("Canonical Merkle Envelope Provenance".to_owned()),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::symbol_dictionary([]),
            ),
        ]),
    };
    let theory_src = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::SourceRevision,
        record_id: theory_src_id,
        revision_id: det_revision_id("theory:rev:src:1"),
        predecessor: None,
        scope: theory_scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("content"),
                mneme_core::SourceContent::Retained(mneme_core::RetainedSource::new(
                    digest,
                    note_bytes.len() as u64,
                    "text/asciidoc",
                )?)
                .to_value(),
            ),
            (
                mneme_core::Symbol::from("acquisition"),
                mneme_core::Value::symbol("authored"),
            ),
            (
                mneme_core::Symbol::from("path-hint"),
                mneme_core::Value::string("notes/merkle-provenance.adoc".to_owned()),
            ),
        ]),
    };
    let theory_doc = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Document,
        record_id: theory_doc_id,
        revision_id: det_revision_id("theory:rev:doc:1"),
        predecessor: None,
        scope: theory_scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("title"),
                mneme_core::Value::string(
                    "Canonical Merkle Envelope Digest & Provenance Receipt Headers".to_owned(),
                ),
            ),
            (
                mneme_core::Symbol::from("entity"),
                local_ref(theory_entity_id, "entity"),
            ),
            (
                mneme_core::Symbol::from("source-revision"),
                local_ref(theory_src_id, "source-revision"),
            ),
        ]),
    };

    theory_ws.commit(mneme_store::CommitCommand {
        base: theory_status.revision,
        actor: "researcher".to_owned(),
        scope: theory_scope,
        idempotency_key: "theory-note-1".to_owned(),
        records: vec![theory_entity, theory_src, theory_doc],
        source_blobs: vec![mneme_store::SourceBlobDraft::inline(
            note_bytes.to_vec(),
            mneme_core::Symbol::from("text/asciidoc"),
        )],
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;

    // Write temporary Vault Atlas JSON referencing both code_vault (to verify self-exclusion)
    // and theory_vault, plus one unavailable vault to verify graceful resilience.
    let atlas_path = tmp.path().join("vaults.json");
    let atlas_json = serde_json::json!({
        "vaults": [
            {
                "name": "self-code",
                "path": code_vault.display().to_string(),
                "scopes": ["project:code"],
                "role": "code"
            },
            {
                "name": "x-bookmarks-mneme",
                "path": theory_vault.display().to_string(),
                "scopes": ["user:research"],
                "role": "theory"
            },
            {
                "name": "offline-peer",
                "path": tmp.path().join("does-not-exist").display().to_string(),
                "scopes": []
            }
        ]
    });
    std::fs::write(&atlas_path, serde_json::to_vec_pretty(&atlas_json)?)?;

    // Capture pre-analysis sequence & revision for strict read-only verification.
    let code_seq_before = code_ws.status()?.sequence;
    let code_rev_before = code_ws.status()?.revision;
    let theory_seq_before = theory_ws.status()?.sequence;
    let theory_rev_before = theory_ws.status()?.revision;

    // 4. Run analyze_platonic!
    let report = platonic::analyze_platonic(
        &code_vault,
        Some("project:code"),
        Some(&atlas_path),
        0.0,
        20,
    )
    .map_err(std::io::Error::other)?;

    // Strict read-only invariant: neither vault's sequence or revision changed!
    assert_eq!(code_ws.status()?.sequence, code_seq_before);
    assert_eq!(code_ws.status()?.revision, code_rev_before);
    assert_eq!(theory_ws.status()?.sequence, theory_seq_before);
    assert_eq!(theory_ws.status()?.revision, theory_rev_before);

    // Lens 1: Earned Platonic Forms (2 seam clusters + 1 type_shape_cluster, ranked by ROI)
    assert_eq!(report.earned_platonic_forms.len(), 3);
    assert_eq!(report.earned_platonic_forms[0].cluster_id, "seam_merkle_01");
    assert_eq!(report.earned_platonic_forms[0].form_kind, "seam_cluster");
    assert!(report.earned_platonic_forms[0].has_decision);
    assert_eq!(report.earned_platonic_forms[0].repo_count, 2);

    let retry_form = report
        .earned_platonic_forms
        .iter()
        .find(|f| f.cluster_id == "seam_retry_02")
        .expect("seam_retry_02 present");
    assert!(!retry_form.has_decision);

    let type_form = report
        .earned_platonic_forms
        .iter()
        .find(|f| f.form_kind == "type_shape_cluster")
        .expect("type_shape_cluster present");
    assert_eq!(
        type_form.canonical_signature.as_deref(),
        Some("struct { receipt_digest: String, provenance_epoch: u64, merkle_root: [u8; 32] }")
    );
    assert_eq!(type_form.repo_count, 2);
    assert_eq!(type_form.members.len(), 2);

    // Lens 2: Proof-Transfer Gaps (merkle seam/clone gap + type_shape gap)
    assert!(
        report.proof_transfer_gaps.iter().any(|g| {
            g.covered_unit.symbol == "compute_merkle_envelope_digest"
                && g.uncovered_unit.symbol == "hash_merkle_envelope_digest"
                && g.cross_repo
        }),
        "expected cross-repo proof transfer gap for merkle digest: {:?}",
        report.proof_transfer_gaps
    );
    assert!(
        report.proof_transfer_gaps.iter().any(|g| {
            g.covered_unit.symbol == "ProvenanceReceiptHeader"
                && g.uncovered_unit.symbol == "DagReceiptHeader"
                && g.link_kind == "isomorphic_type_shape"
                && g.cross_repo
        }),
        "expected cross-repo isomorphic_type_shape proof transfer gap: {:?}",
        report.proof_transfer_gaps
    );

    // Lens 3: Bug Contagion Sparks (failing lattice backoff -> at-risk kiln sibling)
    assert!(
        report.bug_contagion_sparks.iter().any(|s| {
            s.failing_unit.symbol == "exponential_jitter_backoff"
                && s.sibling_unit.symbol == "compute_jitter_backoff"
                && s.cross_repo
                && s.failure_signals
                    .iter()
                    .any(|sig| sig.contains("oracle_verdict:failed:cargo-test"))
        }),
        "expected cross-repo bug contagion spark for backoff: {:?}",
        report.bug_contagion_sparks
    );

    // Lens 4: Theory <-> Code Resonance (matched peer theory vault, zero self-matches)
    assert!(
        !report.theory_code_resonance.is_empty(),
        "expected cross-vault theory <-> code resonance hits"
    );
    assert!(
        report
            .theory_code_resonance
            .iter()
            .all(|h| h.peer_vault == "x-bookmarks-mneme"),
        "self code vault must be excluded from peer resonance"
    );
    assert!(
        report
            .theory_code_resonance
            .iter()
            .any(|h| h.cluster_id == "seam_merkle_01"
                && h.matched_terms.contains(&"merkle".to_owned())),
        "expected merkle cluster resonance with theory doc: {:?}",
        report.theory_code_resonance
    );

    // Lens 5: Unbound Code Gold (seam_retry_02 + type_shape_cluster are undecided/undocumented,
    // while seam_merkle_01 has a Decision so it is excluded!)
    assert!(
        report
            .unbound_code_gold
            .iter()
            .any(|g| g.kind == "seam_cluster" && g.label.contains("seam_retry_02")),
        "expected undecided seam_retry_02 in unbound_code_gold: {:?}",
        report.unbound_code_gold
    );
    assert!(
        !report
            .unbound_code_gold
            .iter()
            .any(|g| g.kind == "seam_cluster" && g.label.contains("seam_merkle_01")),
        "decided seam_merkle_01 must not appear in unbound_code_gold"
    );

    // Filter test: --min-roi filters out lower-ROI clusters cleanly.
    let high_roi = platonic::analyze_platonic(&code_vault, Some("project:code"), None, 80.0, 20)
        .map_err(std::io::Error::other)?;
    assert_eq!(high_roi.earned_platonic_forms.len(), 1);
    assert_eq!(
        high_roi.earned_platonic_forms[0].cluster_id,
        "seam_merkle_01"
    );

    // Pretty terminal formatting + JSON round-trip.
    let rendered = platonic::format_platonic_report(&report);
    assert!(rendered.contains("1. Earned Platonic Forms"));
    assert!(rendered.contains("2. Proof-Transfer Gaps"));
    assert!(rendered.contains("3. Bug Contagion Sparks"));
    assert!(rendered.contains("4. Theory <-> Code Resonance"));
    assert!(rendered.contains("5. Unbound Code Gold"));

    let serialized = serde_json::to_string(&report)?;
    let roundtrip: platonic::PlatonicReport = serde_json::from_str(&serialized)?;
    assert_eq!(
        roundtrip.earned_platonic_forms.len(),
        report.earned_platonic_forms.len()
    );

    // Exercise `run_platonic` entrypoint in both JSON and terminal modes (still read-only).
    let json_exit = platonic::run_platonic(platonic::PlatonicArgs {
        vault_root: code_vault.clone(),
        scope: Some("project:code".to_owned()),
        atlas: Some(atlas_path.clone()),
        min_roi: 0.0,
        limit: 10,
        json: true,
    })
    .expect("run_platonic json");
    assert_eq!(json_exit, std::process::ExitCode::SUCCESS);

    let text_exit = platonic::run_platonic(platonic::PlatonicArgs {
        vault_root: code_vault.clone(),
        scope: Some("project:code".to_owned()),
        atlas: Some(atlas_path),
        min_roi: 0.0,
        limit: 10,
        json: false,
    })
    .expect("run_platonic pretty");
    assert_eq!(text_exit, std::process::ExitCode::SUCCESS);

    assert_eq!(code_ws.status()?.sequence, code_seq_before);
    assert_eq!(theory_ws.status()?.sequence, theory_seq_before);

    Ok(())
}

#[test]
fn disputed_assertion_and_similar_structure_trigger_sparks()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let vault = tmp.path().join("dispute-vault");
    init_vault(&vault)?;

    let mut ws = open_ws(&vault)?;
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "code")?;
    let status = ws.status()?;
    let ts = mneme_core::Timestamp::from_nanos(1_700_000_000_000_000_000);
    let valid_time = mneme_core::ValidTime::instant(ts).to_value();

    let unit_a = det_record_id("test:unit:a");
    let unit_b = det_record_id("test:unit:b");
    let sim_rel = det_record_id("test:rel:sim:a:b");
    let disputed_assertion = det_record_id("test:assertion:disputed:a");

    let mk_unit = |id: mneme_core::RecordId, repo: &str, file: &str, sym: &str, rev: &str| {
        mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: id,
            revision_id: det_revision_id(rev),
            predecessor: None,
            scope: scope.clone(),
            payload: mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("entity-type"),
                    mneme_core::Value::symbol("code_unit"),
                ),
                (
                    mneme_core::Symbol::from("label"),
                    mneme_core::Value::string(format!("{repo}/{file}::{sym}")),
                ),
                (
                    mneme_core::Symbol::from("properties"),
                    mneme_core::Value::symbol_dictionary([
                        (
                            mneme_core::Symbol::from("repo"),
                            mneme_core::Value::string(repo.to_owned()),
                        ),
                        (
                            mneme_core::Symbol::from("file"),
                            mneme_core::Value::string(file.to_owned()),
                        ),
                        (
                            mneme_core::Symbol::from("symbol"),
                            mneme_core::Value::string(sym.to_owned()),
                        ),
                    ]),
                ),
            ]),
        }
    };

    let rel_draft = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Relation,
        record_id: sim_rel,
        revision_id: det_revision_id("test:rev:sim:1"),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("relation-type"),
                mneme_core::Value::symbol("similar_structure"),
            ),
            (
                mneme_core::Symbol::from("from"),
                local_ref(unit_a, "entity"),
            ),
            (mneme_core::Symbol::from("to"), local_ref(unit_b, "entity")),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::symbol_dictionary([]),
            ),
        ]),
    };

    let disputed_draft = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Assertion,
        record_id: disputed_assertion,
        revision_id: det_revision_id("test:rev:disputed:1"),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("subject"),
                local_ref(unit_a, "entity"),
            ),
            (
                mneme_core::Symbol::from("predicate"),
                mneme_core::Value::symbol("bounds_checked"),
            ),
            (
                mneme_core::Symbol::from("value"),
                mneme_core::Value::string("counterexample found".to_owned()),
            ),
            (
                mneme_core::Symbol::from("stance"),
                mneme_core::Value::symbol("affirm"),
            ),
            (
                mneme_core::Symbol::from("lifecycle"),
                mneme_core::Value::symbol("disputed"),
            ),
            (
                mneme_core::Symbol::from("origin"),
                mneme_core::Value::symbol("authored-statement"),
            ),
            (
                mneme_core::Symbol::from("asserted-by"),
                mneme_core::Value::string("auditor".to_owned()),
            ),
            (mneme_core::Symbol::from("valid-time"), valid_time),
            (
                mneme_core::Symbol::from("evidence"),
                mneme_core::Value::Set(std::collections::BTreeSet::new()),
            ),
        ]),
    };

    let unit_a_draft = mk_unit(unit_a, "repo-alpha", "src/ring.rs", "push_frame", "rev:a");
    let unit_b_draft = mk_unit(
        unit_b,
        "repo-beta",
        "src/queue.rs",
        "enqueue_frame",
        "rev:b",
    );
    ws.commit(mneme_store::CommitCommand {
        base: status.revision,
        actor: "test".to_owned(),
        scope,
        idempotency_key: "disputed-similar-1".to_owned(),
        records: vec![unit_a_draft, unit_b_draft, rel_draft, disputed_draft],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;

    let report = platonic::analyze_platonic(&vault, Some("project:code"), None, 0.0, 10)
        .map_err(std::io::Error::other)?;
    assert_eq!(report.bug_contagion_sparks.len(), 1);
    let spark = &report.bug_contagion_sparks[0];
    assert_eq!(spark.failing_unit.symbol, "push_frame");
    assert_eq!(spark.sibling_unit.symbol, "enqueue_frame");
    assert_eq!(spark.link_kind, "similar_structure");
    assert!(spark.cross_repo);
    assert!(
        spark
            .failure_signals
            .iter()
            .any(|s| s.starts_with("assertion:disputed:bounds_checked:"))
    );

    // Invalid scope or non-finite min_roi must fail closed cleanly.
    assert!(platonic::analyze_platonic(&vault, Some("badscope"), None, 0.0, 10).is_err());
    assert!(platonic::analyze_platonic(&vault, Some("project:code"), None, f64::NAN, 10).is_err());

    Ok(())
}
