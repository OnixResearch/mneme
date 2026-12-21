//! Integration tests for `mneme explore` Capabilities #1 and #3:
//! - Vault Atlas read-only loader & multi-vault inventory
//! - Federated Cross-Vault Resonance Rail (document & query modes)
//! - Epistemic Leverage Frontier (tension hotspots, near-bridge sparks, unbound gold)
#![allow(clippy::expect_used, clippy::unwrap_used)]

use mneme_cli::explorecmd::atlas::{AtlasArgs, run_atlas};
use mneme_cli::explorecmd::frontier::{FrontierArgs, run_frontier};
use mneme_cli::explorecmd::resonance::{ResonanceArgs, run_resonance};

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn make_scope(class: mneme_core::ScopeClass, local: &str) -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(class, local).expect("valid scope")
}

fn create_workspace(root: &std::path::Path) -> mneme_store::Workspace {
    mneme_store::Workspace::create(
        root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_000_000),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .expect("create workspace")
}

fn entity_draft(
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    scope: &mneme_core::ScopeId,
    entity_type: &str,
    label: &str,
    external_id: Option<&str>,
) -> mneme_store::RecordDraft {
    let mut entries = std::collections::BTreeMap::new();
    entries.insert(
        mneme_core::Symbol::new("entity-type"),
        mneme_core::Value::symbol(entity_type),
    );
    entries.insert(
        mneme_core::Symbol::new("label"),
        mneme_core::Value::String(label.to_owned()),
    );
    let mut props = std::collections::BTreeMap::new();
    if let Some(ext) = external_id {
        props.insert(
            mneme_core::Value::symbol("external-id"),
            mneme_core::Value::String(ext.to_owned()),
        );
    }
    entries.insert(
        mneme_core::Symbol::new("properties"),
        mneme_core::Value::Dictionary(props),
    );
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id,
        revision_id,
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new(entries),
    }
}

fn relation_draft(
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    scope: &mneme_core::ScopeId,
    relation_type: &str,
    from: mneme_core::Reference,
    to: mneme_core::Reference,
) -> mneme_store::RecordDraft {
    let mut entries = std::collections::BTreeMap::new();
    entries.insert(
        mneme_core::Symbol::new("relation-type"),
        mneme_core::Value::symbol(relation_type),
    );
    entries.insert(mneme_core::Symbol::new("from"), from.to_value());
    entries.insert(mneme_core::Symbol::new("to"), to.to_value());
    entries.insert(
        mneme_core::Symbol::new("properties"),
        mneme_core::Value::Dictionary(std::collections::BTreeMap::new()),
    );
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Relation,
        record_id,
        revision_id,
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new(entries),
    }
}

fn commit_records(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    key: &str,
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
) {
    let base = workspace.current_revision().expect("base rev");
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "test-operator".to_owned(),
            scope: scope.clone(),
            idempotency_key: key.to_owned(),
            records,
            source_blobs,
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("commit records");
}

fn import_doc(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    rel_path: &str,
    key: &str,
    content: &str,
) -> mneme_core::RecordId {
    let full = workspace.root().join("working").join(rel_path);
    if let Some(parent) = full.parent() {
        std::fs::create_dir_all(parent).expect("create working parent");
    }
    std::fs::write(&full, content).expect("write working doc");
    let base_revision = workspace.current_revision().expect("base rev");
    let mut documents = mneme_doc::Documents::new(workspace);
    let outcome = documents
        .import_working_file(mneme_doc::ImportRequest {
            actor: "test-operator".to_owned(),
            scope: scope.clone(),
            base_revision,
            idempotency_key: key.to_owned(),
            document_id: None,
            path: rel_path.to_owned(),
            title: None,
            policy: mneme_doc::DocumentPolicy {
                allowed_roots: vec![String::new()],
                max_depth: 8,
                max_inputs: 64,
                max_total_source_bytes: 4 * 1024 * 1024,
                max_expanded_bytes: 8 * 1024 * 1024,
                max_time_ms: 1_000,
            },
            render_config: mneme_doc::RenderConfig {
                version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
                include_entity_metadata: true,
                max_output_bytes: 8 * 1024 * 1024,
                max_time_ms: 1_000,
            },
        })
        .expect("import document");
    outcome.document_id
}

#[allow(clippy::too_many_arguments)]
fn commit_assertion_with_source(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    key: &str,
    assertion_id: mneme_core::RecordId,
    proposed_rev: mneme_core::RevisionId,
    final_rev: mneme_core::RevisionId,
    decision_id: mneme_core::RecordId,
    decision_rev: mneme_core::RevisionId,
    subject: mneme_core::RecordId,
    predicate: &str,
    value: &str,
    lifecycle: mneme_core::Lifecycle,
    source_spec: Option<(
        mneme_core::RecordId,
        mneme_core::RevisionId,
        mneme_core::RecordId,
        mneme_core::RevisionId,
        &[u8],
    )>,
) {
    let mut records = Vec::new();
    let mut blobs = Vec::new();
    let mut evidence_refs = Vec::new();

    if let Some((source_id, source_rev, evidence_id, evidence_rev, text)) = source_spec {
        let (source, blob) = mneme_memory::build_source(
            source_id,
            source_rev,
            scope,
            mneme_memory::SourceOptions {
                bytes: text,
                media_type: "text/plain",
                entity: Some(subject),
                path_hint: Some("evidence.txt"),
            },
        )
        .expect("build source");
        let evidence = mneme_memory::build_evidence(
            evidence_id,
            evidence_rev,
            scope,
            mneme_memory::EvidenceOptions {
                assertion: assertion_id,
                source: source_id,
                source_revision: source_rev,
                span: None,
                anchor: Some("verified claim excerpt"),
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::AuthoredStatement,
                ancestry: &[],
            },
        );
        records.push(source);
        records.push(evidence);
        blobs.push(blob);
        evidence_refs.push(mneme_core::Reference::local(
            evidence_id,
            mneme_core::RecordKind::Evidence,
        ));
    }

    let proposed = mneme_memory::build_proposed_assertion(
        assertion_id,
        proposed_rev,
        scope,
        mneme_memory::ProposedAssertionOptions {
            subject,
            predicate,
            value: mneme_core::Value::String(value.to_owned()),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "test-operator",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &evidence_refs,
            extraction: None,
            superseded_by: None,
        },
    );
    records.push(proposed);
    commit_records(workspace, scope, &format!("{key}-propose"), records, blobs);

    if lifecycle == mneme_core::Lifecycle::Proposed {
        return;
    }

    let base = workspace.current_revision().expect("base rev");
    let current = workspace
        .record_revisions(assertion_id)
        .expect("revisions")
        .last()
        .cloned()
        .expect("latest assertion revision");
    let decision = mneme_memory::build_decision(
        decision_id,
        decision_rev,
        scope,
        mneme_memory::DecisionOptions {
            kind: mneme_memory::DecisionKind::Acceptance,
            target: assertion_id,
            actor: "test-operator",
            policy: "test-policy/v1",
            input_revision: base,
            outcome: lifecycle.symbol(),
            rationale: "test lifecycle transition",
            evidence: &evidence_refs,
            related: &[],
        },
    );
    let updated = mneme_memory::build_assertion_revision(
        &current,
        final_rev,
        lifecycle,
        mneme_core::Reference::local(decision_id, mneme_core::RecordKind::Decision),
        None,
    );
    commit_records(
        workspace,
        scope,
        &format!("{key}-transition"),
        vec![decision, updated],
        Vec::new(),
    );
}

#[test]
fn atlas_loads_config_merges_overrides_and_reports_unavailable_read_only() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let alpha_dir = tmp.path().join("alpha");
    let beta_dir = tmp.path().join("beta");
    let missing_dir = tmp.path().join("missing-vault");
    let extra_missing_dir = tmp.path().join("extra-missing");

    let scope_alpha = make_scope(mneme_core::ScopeClass::Project, "alpha");
    let scope_beta = make_scope(mneme_core::ScopeClass::Project, "beta");

    let mut ws_alpha = create_workspace(&alpha_dir);
    commit_records(
        &mut ws_alpha,
        &scope_alpha,
        "seed-alpha",
        vec![
            entity_draft(
                rid(0x01),
                rev(0x01),
                &scope_alpha,
                "topic",
                "Alpha Node",
                None,
            ),
            entity_draft(
                rid(0x02),
                rev(0x02),
                &scope_alpha,
                "topic",
                "Beta Link",
                None,
            ),
            relation_draft(
                rid(0x03),
                rev(0x03),
                &scope_alpha,
                "related_to",
                mneme_core::Reference::local(rid(0x01), mneme_core::RecordKind::Entity),
                mneme_core::Reference::local(rid(0x02), mneme_core::RecordKind::Entity),
            ),
        ],
        Vec::new(),
    );
    let _doc_a = import_doc(
        &mut ws_alpha,
        &scope_alpha,
        "notes/alpha.adoc",
        "doc-alpha",
        "= Alpha Architecture\n\nDetailed notes about Alpha Node.\n",
    );
    let alpha_rev_before = ws_alpha.current_revision().expect("alpha rev");

    let mut ws_beta = create_workspace(&beta_dir);
    commit_records(
        &mut ws_beta,
        &scope_beta,
        "seed-beta",
        vec![entity_draft(
            rid(0x11),
            rev(0x11),
            &scope_beta,
            "topic",
            "Beta Concept",
            None,
        )],
        Vec::new(),
    );
    let _doc_b = import_doc(
        &mut ws_beta,
        &scope_beta,
        "notes/beta.adoc",
        "doc-beta",
        "= Beta Notes\n\nExploration of Beta Concept.\n",
    );
    let beta_rev_before = ws_beta.current_revision().expect("beta rev");

    let atlas_path = tmp.path().join("vaults.json");
    let atlas_doc = serde_json::json!({
        "vaults": [
            {
                "name": "alpha",
                "path": alpha_dir.display().to_string(),
                "scopes": ["project:alpha"],
                "role": "primary"
            },
            {
                "name": "beta",
                "path": tmp.path().join("stale-beta-path").display().to_string(),
                "scopes": ["project:beta"],
                "role": "research"
            },
            {
                "name": "offline",
                "path": missing_dir.display().to_string(),
                "scopes": ["user:archive"],
                "role": "archive"
            }
        ]
    });
    std::fs::write(
        &atlas_path,
        serde_json::to_vec_pretty(&atlas_doc).expect("serialize atlas"),
    )
    .expect("write atlas");

    let args = AtlasArgs {
        atlas: Some(atlas_path.clone()),
        vaults: vec![
            format!("beta={}", beta_dir.display()),
            format!("cli-offline={}", extra_missing_dir.display()),
        ],
    };
    let first = run_atlas(args.clone()).expect("run atlas 1");
    let second = run_atlas(args).expect("run atlas 2");
    assert_eq!(first, second, "atlas output must be strictly deterministic");

    assert_eq!(first["vaultCount"], 4);
    assert_eq!(first["availableCount"], 2);
    assert_eq!(first["unavailableCount"], 2);

    let vaults = first["vaults"].as_array().expect("vaults array");
    let by_name: std::collections::BTreeMap<&str, &serde_json::Value> = vaults
        .iter()
        .map(|entry| (entry["name"].as_str().expect("name"), entry))
        .collect();

    let alpha_entry = by_name["alpha"];
    assert_eq!(alpha_entry["status"], "available");
    assert_eq!(alpha_entry["headRevision"], alpha_rev_before.to_hex());
    assert_eq!(alpha_entry["documentCount"], 1);
    assert_eq!(alpha_entry["entityCount"], 2);
    assert_eq!(alpha_entry["relationCount"], 1);
    assert!(alpha_entry["blobCount"].as_u64().expect("blobCount") >= 1);
    assert!(alpha_entry["recordCount"].as_u64().expect("recordCount") >= 4);

    let beta_entry = by_name["beta"];
    assert_eq!(beta_entry["status"], "available");
    assert_eq!(beta_entry["headRevision"], beta_rev_before.to_hex());
    assert_eq!(beta_entry["documentCount"], 1);
    assert_eq!(beta_entry["entityCount"], 1);
    assert_eq!(beta_entry["role"], "research");

    let offline_entry = by_name["offline"];
    assert_eq!(offline_entry["status"], "unavailable");
    assert!(offline_entry["headRevision"].is_null());
    assert!(offline_entry["sequence"].is_null());
    assert!(offline_entry["error"].as_str().is_some());

    assert_eq!(by_name["cli-offline"]["status"], "unavailable");

    // Verify map-form vaults.json also parses cleanly.
    let map_atlas_path = tmp.path().join("vaults-map.json");
    std::fs::write(
        &map_atlas_path,
        serde_json::to_vec_pretty(&serde_json::json!({
            "vaults": {
                "alpha": {
                    "path": alpha_dir.display().to_string(),
                    "scopes": ["project:alpha"],
                    "role": "primary"
                }
            }
        }))
        .expect("serialize map atlas"),
    )
    .expect("write map atlas");
    let map_report = run_atlas(AtlasArgs {
        atlas: Some(map_atlas_path),
        vaults: Vec::new(),
    })
    .expect("run map atlas");
    assert_eq!(map_report["availableCount"], 1);

    // Strictly read-only: revisions did not advance.
    assert_eq!(
        ws_alpha.current_revision().expect("alpha rev after"),
        alpha_rev_before
    );
    assert_eq!(
        ws_beta.current_revision().expect("beta rev after"),
        beta_rev_before
    );
}

#[test]
fn resonance_ranks_peer_documents_and_entities_across_multiple_vaults() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let primary_dir = tmp.path().join("primary");
    let peer_ml_dir = tmp.path().join("peer-ml");
    let peer_sys_dir = tmp.path().join("peer-sys");
    let missing_dir = tmp.path().join("peer-offline");

    let scope_primary = make_scope(mneme_core::ScopeClass::Project, "primary");
    let scope_ml = make_scope(mneme_core::ScopeClass::Project, "ml");
    let scope_sys = make_scope(mneme_core::ScopeClass::Project, "systems");

    // Primary vault: target doc with arXiv ID, GitHub repo, and DGX Spark entity.
    let mut ws_primary = create_workspace(&primary_dir);
    let primary_doc_entity = rid(0x21);
    let primary_dgx = rid(0x22);
    commit_records(
        &mut ws_primary,
        &scope_primary,
        "seed-primary",
        vec![
            entity_draft(
                primary_doc_entity,
                rev(0x21),
                &scope_primary,
                "note",
                "Speculative MoE Serving",
                None,
            ),
            entity_draft(
                primary_dgx,
                rev(0x22),
                &scope_primary,
                "hardware",
                "DGX Spark",
                Some("hw:dgx-spark"),
            ),
        ],
        Vec::new(),
    );
    let _target_doc = import_doc(
        &mut ws_primary,
        &scope_primary,
        "notes/moe-spec.adoc",
        "import-primary-doc",
        &format!(
            "= Speculative MoE Serving\n:entity-id: {}\n\nEvaluating https://github.com/regymm/pci_eerie and https://arxiv.org/abs/2610.38981 for sparse mixture-of-experts speculative decoding over RDMA on DGX Spark.\n",
            primary_doc_entity.to_hex()
        ),
    );
    let primary_rev = ws_primary.current_revision().expect("primary rev");

    // Peer ML vault: strong matching doc + matching entity + unrelated doc.
    let mut ws_ml = create_workspace(&peer_ml_dir);
    commit_records(
        &mut ws_ml,
        &scope_ml,
        "seed-ml",
        vec![entity_draft(
            rid(0x31),
            rev(0x31),
            &scope_ml,
            "hardware",
            "DGX Spark",
            Some("hw:dgx-spark"),
        )],
        Vec::new(),
    );
    let strong_doc_id = import_doc(
        &mut ws_ml,
        &scope_ml,
        "papers/rdma-moe.adoc",
        "import-ml-strong",
        "= RDMA Sparse MoE Benchmarks\n\nBenchmarking https://github.com/regymm/pci_eerie alongside arXiv:2610.38981 for speculative decoding throughput on DGX Spark.\n",
    );
    let unrelated_doc_id = import_doc(
        &mut ws_ml,
        &scope_ml,
        "personal/sourdough.adoc",
        "import-ml-unrelated",
        "= Sourdough Hydration Schedule\n\nMix organic rye starter with lukewarm water, fold gently every forty minutes, and bake in a preheated cast iron Dutch oven.\n",
    );
    let ml_rev = ws_ml.current_revision().expect("ml rev");

    // Peer Systems vault: weaker partial match (unlinked mention + RDMA keyword).
    let mut ws_sys = create_workspace(&peer_sys_dir);
    let partial_doc_id = import_doc(
        &mut ws_sys,
        &scope_sys,
        "infra/rdma-nic.adoc",
        "import-sys-partial",
        "= RDMA Cluster Interconnect\n\nConfiguring RoCEv2 congestion control and RDMA queue pairs for DGX Spark nodes.\n",
    );
    let sys_rev = ws_sys.current_revision().expect("sys rev");

    let atlas_path = tmp.path().join("vaults.json");
    std::fs::write(
        &atlas_path,
        serde_json::to_vec_pretty(&serde_json::json!({
            "vaults": [
                { "name": "primary", "path": primary_dir.display().to_string(), "scopes": ["project:primary"] },
                { "name": "peer-ml", "path": peer_ml_dir.display().to_string(), "scopes": ["project:ml"] },
                { "name": "peer-sys", "path": peer_sys_dir.display().to_string(), "scopes": ["project:systems"] },
                { "name": "peer-offline", "path": missing_dir.display().to_string(), "scopes": [] }
            ]
        }))
        .expect("serialize atlas"),
    )
    .expect("write atlas");

    // 1. Document-targeted cross-vault resonance.
    let doc_args = ResonanceArgs {
        root: Some(primary_dir.clone()),
        document: Some("notes/moe-spec.adoc".to_owned()),
        query: None,
        scope: None,
        atlas: Some(atlas_path.clone()),
        vaults: Vec::new(),
        limit: 12,
    };
    let report = run_resonance(doc_args.clone()).expect("run document resonance");
    let repeat = run_resonance(doc_args).expect("repeat document resonance");
    assert_eq!(report, repeat, "resonance ranking must be deterministic");

    assert_eq!(report["target"]["mode"], "document");
    assert_eq!(report["target"]["path"], "notes/moe-spec.adoc");

    let scanned = report["vaultsScanned"].as_array().expect("vaultsScanned");
    let scanned_names: Vec<&str> = scanned
        .iter()
        .map(|entry| entry["name"].as_str().expect("vault name"))
        .collect();
    assert!(scanned_names.contains(&"peer-ml"));
    assert!(scanned_names.contains(&"peer-sys"));
    assert!(scanned_names.contains(&"peer-offline"));
    assert!(
        !scanned_names.contains(&"primary"),
        "source vault must not be scanned as its own peer"
    );

    let hits = report["resonances"].as_array().expect("resonances");
    assert!(!hits.is_empty(), "expected cross-vault resonance hits");

    let strong_pos = hits
        .iter()
        .position(|hit| hit["recordId"] == strong_doc_id.to_hex())
        .expect("strong peer doc must resonate");
    let partial_pos = hits
        .iter()
        .position(|hit| hit["recordId"] == partial_doc_id.to_hex())
        .expect("partial peer doc must resonate");
    assert!(
        strong_pos < partial_pos,
        "shared identifier + entity + BM25 doc must rank ahead of partial mention doc"
    );
    assert!(
        !hits
            .iter()
            .any(|hit| hit["recordId"] == unrelated_doc_id.to_hex()),
        "unrelated sourdough doc must not resonate"
    );

    let top_hit = &hits[strong_pos];
    assert_eq!(top_hit["vault"], "peer-ml");
    assert_eq!(top_hit["kind"], "document");
    assert!(
        top_hit["sharedEntities"]
            .as_array()
            .expect("sharedEntities")
            .iter()
            .any(|label| label == "DGX Spark")
    );
    assert!(!top_hit["snippet"].as_str().expect("snippet").is_empty());
    assert!(
        hits.iter()
            .any(|hit| hit["kind"] == "entity" && hit["title"] == "DGX Spark"),
        "matching peer entity must also appear as a resonance hit"
    );

    // 2. Query-targeted resonance across all vaults in atlas.
    let query_report = run_resonance(ResonanceArgs {
        root: None,
        document: None,
        query: Some("speculative decoding arXiv:2610.38981".to_owned()),
        scope: None,
        atlas: Some(atlas_path),
        vaults: Vec::new(),
        limit: 10,
    })
    .expect("run query resonance");
    assert_eq!(query_report["target"]["mode"], "query");
    let query_hits = query_report["resonances"].as_array().expect("query hits");
    assert!(
        query_hits.len() >= 2,
        "query mode should resonate across both primary and peer-ml"
    );

    // Strictly read-only: no vault advanced its revision.
    assert_eq!(
        ws_primary.current_revision().expect("primary after"),
        primary_rev
    );
    assert_eq!(ws_ml.current_revision().expect("ml after"), ml_rev);
    assert_eq!(ws_sys.current_revision().expect("sys after"), sys_rev);
}

#[test]
fn frontier_detects_tension_hotspots_near_bridge_sparks_and_unbound_gold() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let primary_dir = tmp.path().join("primary");
    let peer_dir = tmp.path().join("peer");

    let scope_a = make_scope(mneme_core::ScopeClass::Project, "alpha");
    let scope_b = make_scope(mneme_core::ScopeClass::Project, "beta");
    let scope_peer = make_scope(mneme_core::ScopeClass::Project, "research");

    let mut ws_primary = create_workspace(&primary_dir);

    // 1. Entities across two scopes:
    //    - `Catalytic Reranker` appears in alpha and beta with NO linking relation (spark!)
    //    - `Linked Widget` appears in alpha and beta WITH a linking relation (no spark!)
    //    - `Speculative Decoding` appears in alpha and in peer vault (cross-vault spark!)
    //    - `Bound Note` entity bound to a document with an outgoing relation (not unbound gold!)
    let subject_claim = rid(0x40);
    let catalytic_a = rid(0x41);
    let catalytic_b = rid(0x42);
    let linked_a = rid(0x43);
    let linked_b = rid(0x44);
    let spec_local = rid(0x45);
    let bound_doc_entity = rid(0x46);

    commit_records(
        &mut ws_primary,
        &scope_a,
        "seed-alpha-entities",
        vec![
            entity_draft(
                subject_claim,
                rev(0x40),
                &scope_a,
                "system",
                "Router Service",
                None,
            ),
            entity_draft(
                catalytic_a,
                rev(0x41),
                &scope_a,
                "concept",
                "Catalytic Reranker",
                None,
            ),
            entity_draft(
                linked_a,
                rev(0x43),
                &scope_a,
                "concept",
                "Linked Widget",
                None,
            ),
            entity_draft(
                spec_local,
                rev(0x45),
                &scope_a,
                "concept",
                "Speculative Decoding",
                None,
            ),
            entity_draft(
                bound_doc_entity,
                rev(0x46),
                &scope_a,
                "note",
                "Bound Overview",
                None,
            ),
        ],
        Vec::new(),
    );
    commit_records(
        &mut ws_primary,
        &scope_b,
        "seed-beta-entities",
        vec![
            entity_draft(
                catalytic_b,
                rev(0x42),
                &scope_b,
                "concept",
                "Catalytic Reranker",
                None,
            ),
            entity_draft(
                linked_b,
                rev(0x44),
                &scope_b,
                "concept",
                "Linked Widget",
                None,
            ),
        ],
        Vec::new(),
    );

    // Explicitly link `linked_a` -> `linked_b` and `bound_doc_entity` -> `spec_local`.
    commit_records(
        &mut ws_primary,
        &scope_a,
        "seed-relations",
        vec![
            relation_draft(
                rid(0x47),
                rev(0x47),
                &scope_a,
                "same_concept",
                mneme_core::Reference::local(linked_a, mneme_core::RecordKind::Entity),
                mneme_core::Reference::local(linked_b, mneme_core::RecordKind::Entity),
            ),
            relation_draft(
                rid(0x48),
                rev(0x48),
                &scope_a,
                "documents",
                mneme_core::Reference::local(bound_doc_entity, mneme_core::RecordKind::Entity),
                mneme_core::Reference::local(spec_local, mneme_core::RecordKind::Entity),
            ),
        ],
        Vec::new(),
    );

    // 2. Assertions for Tension Hotspots:
    //    - Two competing accepted assertions on (subject_claim, "latency-tier") -> conflict!
    //    - One uncorroborated disputed assertion on (subject_claim, "release-owner").
    let conflict_assertion_1 = rid(0x60);
    let conflict_assertion_2 = rid(0x61);
    commit_assertion_with_source(
        &mut ws_primary,
        &scope_a,
        "assert-conflict-1",
        conflict_assertion_1,
        rev(0x60),
        rev(0x61),
        rid(0x62),
        rev(0x62),
        subject_claim,
        "latency-tier",
        "sub-millisecond",
        mneme_core::Lifecycle::Accepted,
        Some((
            rid(0x50),
            rev(0x50),
            rid(0x51),
            rev(0x51),
            b"Benchmark report A says latency-tier is sub-millisecond.",
        )),
    );
    commit_assertion_with_source(
        &mut ws_primary,
        &scope_a,
        "assert-conflict-2",
        conflict_assertion_2,
        rev(0x63),
        rev(0x64),
        rid(0x65),
        rev(0x65),
        subject_claim,
        "latency-tier",
        "degraded-15ms",
        mneme_core::Lifecycle::Accepted,
        Some((
            rid(0x52),
            rev(0x52),
            rid(0x53),
            rev(0x53),
            b"Benchmark report B says latency-tier is degraded-15ms.",
        )),
    );

    let disputed_assertion = rid(0x66);
    commit_assertion_with_source(
        &mut ws_primary,
        &scope_a,
        "assert-disputed",
        disputed_assertion,
        rev(0x66),
        rev(0x67),
        rid(0x68),
        rev(0x68),
        subject_claim,
        "release-owner",
        "unassigned-team",
        mneme_core::Lifecycle::Disputed,
        None,
    );

    // 3. Documents for Unbound Gold:
    //    - `gold-note.adoc`: dense content, embedded arXiv + GitHub IDs, mentions Catalytic Reranker,
    //      NO `:entity-id:` and NO outgoing relations!
    //    - `bound-note.adoc`: has `:entity-id:` AND outgoing relation -> NOT unbound gold!
    let gold_doc_id = import_doc(
        &mut ws_primary,
        &scope_a,
        "notes/gold-note.adoc",
        "import-gold",
        "= High-Density Unbound Research Note\n\nDetailed synthesis of Catalytic Reranker calibration, bitemporal provenance indexing, kernel contraction antichains, and deterministic quantization across https://arxiv.org/abs/2610.99999 and https://github.com/onixresearch/mneme.\n",
    );
    let bound_doc_id = import_doc(
        &mut ws_primary,
        &scope_a,
        "notes/bound-note.adoc",
        "import-bound",
        &format!(
            "= Bound Overview\n:entity-id: {}\n\nShort bound overview linked to Speculative Decoding.\n",
            bound_doc_entity.to_hex()
        ),
    );
    let primary_rev = ws_primary.current_revision().expect("primary rev");

    // 4. Peer vault with overlapping entity & arXiv identifier for cross-vault sparks.
    let mut ws_peer = create_workspace(&peer_dir);
    commit_records(
        &mut ws_peer,
        &scope_peer,
        "seed-peer",
        vec![entity_draft(
            rid(0x70),
            rev(0x70),
            &scope_peer,
            "concept",
            "Speculative Decoding",
            None,
        )],
        Vec::new(),
    );
    let _peer_doc = import_doc(
        &mut ws_peer,
        &scope_peer,
        "papers/peer-arxiv.adoc",
        "import-peer-doc",
        "= Peer Analysis of arXiv:2610.99999\n\nFollow-up evaluation referencing https://arxiv.org/abs/2610.99999 and speculative verification bounds.\n",
    );
    let peer_rev = ws_peer.current_revision().expect("peer rev");

    let empty_atlas = tmp.path().join("empty-vaults.json");
    std::fs::write(&empty_atlas, r#"{"vaults":[]}"#).expect("write empty atlas");

    let args = FrontierArgs {
        root: primary_dir.clone(),
        scope: None,
        atlas: Some(empty_atlas),
        vaults: vec![format!("peer={}", peer_dir.display())],
        limit: 20,
        at: None,
    };
    let report = run_frontier(args.clone()).expect("run frontier");
    let repeat = run_frontier(args).expect("repeat frontier");
    assert_eq!(report, repeat, "frontier output must be deterministic");
    assert_eq!(report["revision"], primary_rev.to_hex());

    // Lens A: Tension Hotspots
    let hotspots = report["tensionHotspots"]
        .as_array()
        .expect("tensionHotspots");
    assert!(
        hotspots.len() >= 3,
        "expected conflicted and disputed assertions in tensionHotspots"
    );
    let conflict_entry = hotspots
        .iter()
        .find(|item| item["recordId"] == conflict_assertion_1.to_hex())
        .expect("conflicted assertion 1 must appear");
    assert!(
        conflict_entry["kinds"]
            .as_array()
            .expect("kinds")
            .iter()
            .any(|kind| kind == "conflict")
    );
    assert!(
        conflict_entry["conflictGroupSize"]
            .as_u64()
            .expect("group size")
            >= 2
    );
    let disputed_entry = hotspots
        .iter()
        .find(|item| item["recordId"] == disputed_assertion.to_hex())
        .expect("disputed assertion must appear");
    assert!(
        disputed_entry["kinds"]
            .as_array()
            .expect("kinds")
            .iter()
            .any(|kind| kind == "disputed")
    );

    // Lens B: Near-Bridge Sparks
    let sparks = report["nearBridgeSparks"]
        .as_array()
        .expect("nearBridgeSparks");
    assert!(
        sparks.iter().any(|spark| {
            spark["kind"] == "cross_scope_entity" && spark["bridgeKey"] == "catalytic reranker"
        }),
        "unlinked cross-scope entity Catalytic Reranker must appear as a spark"
    );
    assert!(
        !sparks
            .iter()
            .any(|spark| spark["bridgeKey"] == "linked widget"),
        "already-linked cross-scope entity Linked Widget must not appear as a spark"
    );
    assert!(
        sparks.iter().any(|spark| {
            spark["kind"] == "cross_vault_entity" && spark["bridgeKey"] == "speculative decoding"
        }),
        "unlinked cross-vault entity Speculative Decoding must appear as a spark"
    );
    assert!(
        sparks.iter().any(|spark| {
            spark["kind"] == "cross_vault_identifier" && spark["bridgeKey"] == "arXiv:2610.99999"
        }),
        "shared cross-vault arXiv identifier must appear as a spark"
    );

    // Lens C: Unbound Gold
    let gold = report["unboundGold"].as_array().expect("unboundGold");
    let gold_entry = gold
        .iter()
        .find(|item| item["recordId"] == gold_doc_id.to_hex())
        .expect("high-density unbound doc must appear in unboundGold");
    assert_eq!(gold_entry["hasEntityBinding"], false);
    assert_eq!(gold_entry["outgoingRelations"], 0);
    assert!(gold_entry["identifierCount"].as_u64().expect("id count") >= 2);
    assert!(
        gold_entry["entityMentionCount"]
            .as_u64()
            .expect("mention count")
            >= 1
    );
    assert!(
        !gold
            .iter()
            .any(|item| item["recordId"] == bound_doc_id.to_hex()),
        "bound document with outgoing relations must not appear in unboundGold"
    );

    // Strictly read-only: neither workspace changed.
    assert_eq!(
        ws_primary.current_revision().expect("primary after"),
        primary_rev
    );
    assert_eq!(ws_peer.current_revision().expect("peer after"), peer_rev);
}

#[test]
fn explore_command_dispatch_record_id_lookup_and_validation_errors() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let primary_dir = tmp.path().join("primary");
    let peer_dir = tmp.path().join("peer");
    let scope_a = make_scope(mneme_core::ScopeClass::Project, "alpha");
    let scope_b = make_scope(mneme_core::ScopeClass::Project, "beta");

    let mut ws_primary = create_workspace(&primary_dir);
    let doc_id = import_doc(
        &mut ws_primary,
        &scope_a,
        "docs/target.adoc",
        "import-target",
        "= Bitemporal Custody Guard\n\nCustody recheck ensures retention barriers never expose erased records.\n",
    );
    let _other_scope_doc = import_doc(
        &mut ws_primary,
        &scope_b,
        "docs/other.adoc",
        "import-other",
        "= Unrelated Beta Scope Note\n\nQuantized embeddings and vector shard calibration notes.\n",
    );

    let mut ws_peer = create_workspace(&peer_dir);
    let peer_doc_id = import_doc(
        &mut ws_peer,
        &scope_a,
        "docs/peer.adoc",
        "import-peer",
        "= Retention Custody Architecture\n\nExplains bitemporal custody barriers and retention erasure semantics.\n",
    );

    let empty_atlas = tmp.path().join("empty-vaults.json");
    std::fs::write(&empty_atlas, r#"{"vaults":[]}"#).expect("write empty atlas");

    // Top-level Command::Resonance lookup by 32-hex RecordId.
    let res =
        mneme_cli::explorecmd::run(mneme_cli::explorecmd::Command::Resonance(ResonanceArgs {
            root: Some(primary_dir.clone()),
            document: Some(doc_id.to_hex()),
            query: None,
            scope: Some("project:alpha".to_owned()),
            atlas: Some(empty_atlas.clone()),
            vaults: vec![format!("peer={}", peer_dir.display())],
            limit: 5,
        }))
        .expect("dispatch resonance by record id");
    assert_eq!(res["target"]["recordId"], doc_id.to_hex());
    let hits = res["resonances"].as_array().expect("resonances");
    assert!(
        hits.iter()
            .any(|hit| hit["recordId"] == peer_doc_id.to_hex()),
        "peer document must match when targeting by 32-hex RecordId"
    );

    // Top-level Command::Frontier with explicit --scope filter.
    let frontier =
        mneme_cli::explorecmd::run(mneme_cli::explorecmd::Command::Frontier(FrontierArgs {
            root: primary_dir,
            scope: Some("project:alpha".to_owned()),
            atlas: Some(empty_atlas),
            vaults: Vec::new(),
            limit: 10,
            at: None,
        }))
        .expect("dispatch scoped frontier");
    assert_eq!(frontier["scope"], "project:alpha");
    let gold = frontier["unboundGold"].as_array().expect("unboundGold");
    assert!(
        gold.iter().all(|item| item["scope"] == "project:alpha"),
        "scoped frontier must filter unboundGold to requested scope"
    );

    // Validation errors for malformed invocations.
    assert!(
        run_resonance(ResonanceArgs {
            root: None,
            document: Some("docs/target.adoc".to_owned()),
            query: None,
            scope: None,
            atlas: None,
            vaults: Vec::new(),
            limit: 5,
        })
        .is_err()
    );
    assert!(
        run_resonance(ResonanceArgs {
            root: None,
            document: None,
            query: None,
            scope: None,
            atlas: None,
            vaults: Vec::new(),
            limit: 5,
        })
        .is_err()
    );
    assert!(
        run_atlas(AtlasArgs {
            atlas: None,
            vaults: vec!["missing-equals-separator".to_owned()],
        })
        .is_err()
    );
}
