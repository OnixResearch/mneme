//! Integration tests for the SQLite-backed graph & cluster explorer model (#108).
#![allow(unknown_lints, no_unwrap)] // test/fixture code fails by assertion, not a production path
#![allow(clippy::expect_used)]

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
}

fn id(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn id_u32(prefix: u8, n: u32) -> mneme_core::RecordId {
    let mut bytes = [0_u8; 16];
    bytes[0] = prefix;
    bytes[12..16].copy_from_slice(&n.to_be_bytes());
    mneme_core::RecordId::from_bytes(bytes)
}

fn rev_u32(prefix: u8, n: u32) -> mneme_core::RevisionId {
    let mut bytes = [0_u8; 16];
    bytes[0] = prefix;
    bytes[12..16].copy_from_slice(&n.to_be_bytes());
    mneme_core::RevisionId::from_bytes(bytes)
}

fn create_ws(root: &std::path::Path) -> mneme_store::Workspace {
    mneme_store::Workspace::create(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace")
}

fn open_vault(root: &std::path::Path) -> mneme_desktop::notes::Vault {
    mneme_desktop::notes::Vault::ensure(root, "reviewer", scope()).expect("vault")
}

fn entity_draft(
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    entity_type: &str,
    label: &str,
    external_id: Option<&str>,
) -> mneme_store::RecordDraft {
    let mut props = std::collections::BTreeMap::new();
    if let Some(ext) = external_id {
        props.insert(
            mneme_core::Value::symbol("external-id"),
            mneme_core::Value::string(ext.to_owned()),
        );
    }
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id,
        revision_id,
        predecessor: None,
        scope: scope(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol(entity_type.to_owned()),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string(label.to_owned()),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary(props),
            ),
        ]),
    }
}

fn relation_draft(
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    relation_type: &str,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    extra_props: Vec<(&str, mneme_core::Value)>,
) -> mneme_store::RecordDraft {
    let mut props = std::collections::BTreeMap::new();
    for (k, v) in extra_props {
        props.insert(mneme_core::Value::symbol(k), v);
    }
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Relation,
        record_id,
        revision_id,
        predecessor: None,
        scope: scope(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("relation-type"),
                mneme_core::Value::symbol(relation_type.to_owned()),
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
                mneme_core::Value::dictionary(props),
            ),
        ]),
    }
}

struct DemoFixture {
    _dir: tempfile::TempDir,
    vault: mneme_desktop::notes::Vault,
    doc_id: mneme_core::RecordId,
    paper_a: mneme_core::RecordId,
    paper_b: mneme_core::RecordId,
    author_1: mneme_core::RecordId,
    rel_authored: mneme_core::RecordId,
    rel_lexical: mneme_core::RecordId,
    rel_bridge: mneme_core::RecordId,
}

fn setup_demo_vault() -> DemoFixture {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();

    let paper_a = id(0x11);
    let paper_b = id(0x12);
    let author_1 = id(0x13);
    let hypothesis_c = id(0x14);
    let rel_authored = id(0x21);
    let rel_lexical = id(0x22);
    let rel_bridge = id(0x23);

    let doc_text = format!(
        "= Sparse Attention Routing\n:author: Ada Lovelace\n:entity-id: {}\n\nSparse routing cuts KV cache latency by 42% on long contexts.\n",
        paper_a.to_hex()
    );
    let mut ws = create_ws(root);
    let base = ws.current_revision().expect("base");
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "test-setup".to_owned(),
        scope: scope(),
        idempotency_key: "demo-entities".to_owned(),
        records: vec![
            entity_draft(
                paper_a,
                rev_u32(0x11, 1),
                "paper",
                "Sparse Attention Routing",
                Some("arxiv:2611.0001"),
            ),
            entity_draft(
                paper_b,
                rev_u32(0x12, 1),
                "paper",
                "KV Cache Compression",
                Some("arxiv:2611.0002"),
            ),
            entity_draft(
                author_1,
                rev_u32(0x13, 1),
                "author",
                "Ada Lovelace",
                Some("author-ada"),
            ),
            entity_draft(
                hypothesis_c,
                rev_u32(0x14, 1),
                "hypothesis",
                "Sublinear Context Scaling",
                None,
            ),
        ],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .expect("commit entities");

    mneme_store::payload::publish_working_file(
        root,
        "papers/sparse-attention.adoc",
        doc_text.as_bytes(),
    )
    .expect("publish working file");
    let doc_base = ws.current_revision().expect("doc base");
    let doc_id = mneme_doc::Documents::new(&mut ws)
        .import_working_file(mneme_doc::ImportRequest {
            actor: "test-setup".to_owned(),
            scope: scope(),
            base_revision: doc_base,
            idempotency_key: "demo-doc".to_owned(),
            document_id: None,
            path: "papers/sparse-attention.adoc".to_owned(),
            title: Some("Sparse Attention Routing".to_owned()),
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
        .expect("import doc")
        .document_id;

    let quote = "Sparse routing cuts KV cache latency by 42% on long contexts.";
    let span_start = doc_text.find(quote).expect("quote start");
    let span_end = span_start + quote.len();

    let rel_base = ws.current_revision().expect("rel base");
    ws.commit(mneme_store::CommitCommand {
        base: rel_base,
        actor: "test-setup".to_owned(),
        scope: scope(),
        idempotency_key: "demo-relations".to_owned(),
        records: vec![
            relation_draft(
                rel_authored,
                rev_u32(0x21, 1),
                "authored_by",
                paper_a,
                author_1,
                vec![(
                    "source-document",
                    mneme_core::Value::string(doc_id.to_hex()),
                )],
            ),
            relation_draft(
                rel_lexical,
                rev_u32(0x22, 1),
                "lexically_similar",
                paper_a,
                paper_b,
                vec![
                    ("status", mneme_core::Value::symbol("proposed")),
                    ("cosine", mneme_core::Value::string("0.842")),
                    (
                        "shared-terms",
                        mneme_core::Value::string("attention, kv-cache, routing"),
                    ),
                    (
                        "source-document",
                        mneme_core::Value::string(doc_id.to_hex()),
                    ),
                    (
                        "span-start",
                        mneme_core::Value::string(span_start.to_string()),
                    ),
                    ("span-end", mneme_core::Value::string(span_end.to_string())),
                ],
            ),
            relation_draft(
                rel_bridge,
                rev_u32(0x23, 1),
                "analogical_bridge",
                paper_b,
                hypothesis_c,
                vec![
                    ("status", mneme_core::Value::symbol("proposed")),
                    (
                        "rule-id",
                        mneme_core::Value::string("cross-domain-bridge-v1"),
                    ),
                    (
                        "supports",
                        mneme_core::Value::sequence(vec![
                            mneme_core::Value::string("cites_arxiv(paper_b, arxiv:2611.0002)"),
                            mneme_core::Value::string(
                                "not falsified_under(hypothesis_c, long_ctx)",
                            ),
                        ]),
                    ),
                ],
            ),
        ],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .expect("commit relations");
    drop(ws);

    let vault = open_vault(root);
    DemoFixture {
        _dir: dir,
        vault,
        doc_id,
        paper_a,
        paper_b,
        author_1,
        rel_authored,
        rel_lexical,
        rel_bridge,
    }
}

#[test]
fn cluster_graph_is_deterministic_and_distinguishes_epistemic_status() {
    let fx = setup_demo_vault();
    let query = mneme_desktop::model::cluster::ClusterQuery::default();
    let g1 = fx.vault.cluster_graph(&query).expect("cluster graph 1");
    let g2 = fx.vault.cluster_graph(&query).expect("cluster graph 2");

    assert_eq!(g1, g2);
    assert_eq!(g1.nodes.len(), 4);
    assert_eq!(g1.edges.len(), 3);
    assert!(g1.coverage_label().contains("2 proposed"));
    assert!(g1.coverage_label().contains("not evidence of absence"));

    let authored = g1
        .edges
        .iter()
        .find(|e| e.canonical == fx.rel_authored)
        .expect("authored edge");
    assert_eq!(
        authored.status,
        mneme_desktop::model::cluster::EdgeEpistemicStatus::Accepted
    );

    let lexical = g1
        .edges
        .iter()
        .find(|e| e.canonical == fx.rel_lexical)
        .expect("lexical edge");
    assert_eq!(
        lexical.status,
        mneme_desktop::model::cluster::EdgeEpistemicStatus::Proposed
    );
    assert!(lexical.summary.contains("0.842"));

    let bridge = g1
        .edges
        .iter()
        .find(|e| e.canonical == fx.rel_bridge)
        .expect("bridge edge");
    assert_eq!(
        bridge.status,
        mneme_desktop::model::cluster::EdgeEpistemicStatus::Proposed
    );
    for node in &g1.nodes {
        assert!((0.0..=1.0).contains(&node.x));
        assert!((0.0..=1.0).contains(&node.y));
    }
}

#[test]
fn inspecting_proposed_edge_extracts_provenance_without_promoting() {
    let fx = setup_demo_vault();
    let query = mneme_desktop::model::cluster::ClusterQuery::default();
    let graph = fx.vault.cluster_graph(&query).expect("graph");

    let insp = fx
        .vault
        .inspect_cluster_edge(&graph, fx.rel_lexical)
        .expect("inspect lexical edge");
    assert_eq!(
        insp.edge.status,
        mneme_desktop::model::cluster::EdgeEpistemicStatus::Proposed
    );
    assert_eq!(
        insp.source_document.as_ref().map(|d| d.record_id),
        Some(fx.doc_id)
    );
    assert!(insp.source_revision.is_some());
    assert_eq!(
        insp.quote.as_deref(),
        Some("Sparse routing cuts KV cache latency by 42% on long contexts.")
    );
    assert_eq!(insp.cosine.as_deref(), Some("0.842"));
    assert_eq!(insp.shared_terms, vec!["attention", "kv-cache", "routing"]);

    let bridge_insp = fx
        .vault
        .inspect_cluster_edge(&graph, fx.rel_bridge)
        .expect("inspect bridge edge");
    assert_eq!(bridge_insp.datalog_supports.len(), 3);
    assert!(
        bridge_insp
            .datalog_supports
            .iter()
            .any(|s| s.contains("cross-domain-bridge-v1"))
    );

    // Viewing / inspecting must never silently promote a proposed edge.
    let after = fx.vault.cluster_graph(&query).expect("graph after inspect");
    let lexical_after = after
        .edges
        .iter()
        .find(|e| e.canonical == fx.rel_lexical)
        .expect("lexical edge after");
    assert_eq!(
        lexical_after.status,
        mneme_desktop::model::cluster::EdgeEpistemicStatus::Proposed
    );
    assert_eq!(lexical_after.revision, insp.edge.revision);
}

#[test]
fn explicit_accept_and_reject_with_blocker_id_and_stale_conflict() {
    let fx = setup_demo_vault();
    let query = mneme_desktop::model::cluster::ClusterQuery::default();
    let graph = fx.vault.cluster_graph(&query).expect("graph");
    let lex_insp = fx
        .vault
        .inspect_cluster_edge(&graph, fx.rel_lexical)
        .expect("lex insp");
    let bridge_insp = fx
        .vault
        .inspect_cluster_edge(&graph, fx.rel_bridge)
        .expect("bridge insp");

    // Accept lexical edge.
    let accepted = fx
        .vault
        .decide_cluster_edge(&mneme_desktop::model::cluster::EdgeDecisionRequest {
            edge: fx.rel_lexical,
            expected_revision: lex_insp.edge.revision,
            base: lex_insp.metadata.clone(),
            decision: mneme_desktop::model::cluster::EdgeDecisionKind::Accept,
            rationale: "confirmed shared routing mechanism".to_owned(),
            blocker_id: None,
        })
        .expect("accept edge");
    assert!(accepted.status_message.contains("Accepted relation"));

    // Stale base on bridge_insp must fail closed with Conflict.
    let stale_err = fx
        .vault
        .decide_cluster_edge(&mneme_desktop::model::cluster::EdgeDecisionRequest {
            edge: fx.rel_bridge,
            expected_revision: bridge_insp.edge.revision,
            base: bridge_insp.metadata.clone(),
            decision: mneme_desktop::model::cluster::EdgeDecisionKind::Reject,
            rationale: "stale attempt".to_owned(),
            blocker_id: Some("blk-stale".to_owned()),
        })
        .expect_err("stale base conflict");
    assert!(matches!(
        stale_err,
        mneme_desktop::model::UiError::Conflict(_)
    ));

    // Refresh and reject bridge edge with BlockerId.
    let refreshed = fx.vault.cluster_graph(&query).expect("refreshed graph");
    let lexical_now = refreshed
        .edges
        .iter()
        .find(|e| e.canonical == fx.rel_lexical)
        .expect("accepted lexical");
    assert_eq!(
        lexical_now.status,
        mneme_desktop::model::cluster::EdgeEpistemicStatus::Accepted
    );
    let bridge_now = fx
        .vault
        .inspect_cluster_edge(&refreshed, fx.rel_bridge)
        .expect("bridge refreshed");
    let rejected = fx
        .vault
        .decide_cluster_edge(&mneme_desktop::model::cluster::EdgeDecisionRequest {
            edge: fx.rel_bridge,
            expected_revision: bridge_now.edge.revision,
            base: bridge_now.metadata.clone(),
            decision: mneme_desktop::model::cluster::EdgeDecisionKind::Reject,
            rationale: "requires full-sequence benchmark".to_owned(),
            blocker_id: Some("blk-oom-128k".to_owned()),
        })
        .expect("reject edge");
    assert!(rejected.status_message.contains("blk-oom-128k"));

    // Default active graph hides rejected edges; IncludeRejected shows it with blocker_id.
    let active_after = fx.vault.cluster_graph(&query).expect("active after");
    assert!(
        active_after
            .edges
            .iter()
            .all(|e| e.canonical != fx.rel_bridge)
    );
    let with_rejected = fx
        .vault
        .cluster_graph(&mneme_desktop::model::cluster::ClusterQuery {
            epistemic: mneme_desktop::model::cluster::EpistemicFilter::IncludeRejected,
            ..query
        })
        .expect("with rejected");
    let rej_insp = fx
        .vault
        .inspect_cluster_edge(&with_rejected, fx.rel_bridge)
        .expect("inspect rejected");
    assert_eq!(
        rej_insp.edge.status,
        mneme_desktop::model::cluster::EdgeEpistemicStatus::Rejected
    );
    assert_eq!(rej_insp.blocker_id.as_deref(), Some("blk-oom-128k"));
    assert_eq!(rej_insp.decided_by.as_deref(), Some("reviewer"));
}

#[test]
fn neighborhood_bounds_filtering_and_node_documents_work() {
    let fx = setup_demo_vault();
    let hop1 = fx
        .vault
        .cluster_graph(&mneme_desktop::model::cluster::ClusterQuery {
            mode: mneme_desktop::model::cluster::ClusterMode::Neighborhood,
            center: Some(fx.author_1),
            depth: 1,
            ..Default::default()
        })
        .expect("hop 1");
    assert_eq!(hop1.nodes.len(), 2);
    assert!(hop1.coverage.depth_limit_reached);
    assert!(hop1.nodes.iter().any(|n| n.canonical == fx.paper_a));
    assert!(hop1.nodes.iter().all(|n| n.canonical != fx.paper_b));

    let node_insp = fx
        .vault
        .inspect_cluster_node(&hop1, fx.paper_a)
        .expect("node inspector");
    assert_eq!(node_insp.documents.len(), 1);
    assert_eq!(node_insp.documents[0].record_id, fx.doc_id);

    let filtered = fx
        .vault
        .cluster_graph(&mneme_desktop::model::cluster::ClusterQuery {
            filter_text: "rel:lexically_similar status:proposed".to_owned(),
            ..Default::default()
        })
        .expect("filtered");
    assert_eq!(filtered.edges.len(), 1);
    assert_eq!(filtered.edges[0].canonical, fx.rel_lexical);
    assert_eq!(filtered.nodes.len(), 2);

    let capped = fx
        .vault
        .cluster_graph(&mneme_desktop::model::cluster::ClusterQuery {
            max_nodes: 2,
            max_edges: 1,
            ..Default::default()
        })
        .expect("capped");
    assert!(capped.nodes.len() <= 2);
    assert!(capped.edges.len() <= 1);
    assert!(capped.coverage.edge_limit_reached);
}

#[test]
fn large_5200_record_vault_bounded_neighborhood_stays_fast() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let mut ws = create_ws(root);

    // Commit 2,600 entities and 2,600 relations = 5,200 records across 4 batches.
    let entity_total = 2_600_u32;
    let batch_size = 1_300_u32;
    for batch_idx in 0..2_u32 {
        let start = batch_idx * batch_size;
        let end = start + batch_size;
        let mut records = Vec::with_capacity(usize::try_from(batch_size).expect("batch"));
        for i in start..end {
            records.push(entity_draft(
                id_u32(0xA1, i),
                rev_u32(0xA1, i),
                if i % 5 == 0 { "paper" } else { "bookmark" },
                &format!("Topic Item {i}"),
                Some(&format!("ext-{i}")),
            ));
        }
        let base = ws.current_revision().expect("base");
        ws.commit(mneme_store::CommitCommand {
            base,
            actor: "bench".to_owned(),
            scope: scope(),
            idempotency_key: format!("ent-batch-{batch_idx}"),
            records,
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("commit entity batch");
    }

    for batch_idx in 0..2_u32 {
        let start = batch_idx * batch_size;
        let end = start + batch_size;
        let mut records = Vec::with_capacity(usize::try_from(batch_size).expect("batch"));
        for i in start..end {
            let from = id_u32(0xA1, i % 100);
            let to = id_u32(0xA1, (i + 1) % entity_total);
            records.push(relation_draft(
                id_u32(0xB2, i),
                rev_u32(0xB2, i),
                if i % 3 == 0 {
                    "lexically_similar"
                } else {
                    "cites_arxiv"
                },
                from,
                to,
                if i % 3 == 0 {
                    vec![("status", mneme_core::Value::symbol("proposed"))]
                } else {
                    Vec::new()
                },
            ));
        }
        let base = ws.current_revision().expect("base");
        ws.commit(mneme_store::CommitCommand {
            base,
            actor: "bench".to_owned(),
            scope: scope(),
            idempotency_key: format!("rel-batch-{batch_idx}"),
            records,
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("commit relation batch");
    }
    drop(ws);

    let vault = open_vault(root);
    let seed = id_u32(0xA1, 7);

    let t0 = std::time::Instant::now();
    let ego = vault
        .cluster_graph(&mneme_desktop::model::cluster::ClusterQuery {
            mode: mneme_desktop::model::cluster::ClusterMode::Neighborhood,
            center: Some(seed),
            depth: 2,
            max_nodes: 40,
            max_edges: 80,
            ..Default::default()
        })
        .expect("ego over 5200 records");
    let ego_ms = t0.elapsed();

    let t1 = std::time::Instant::now();
    let clusters = vault
        .cluster_graph(&mneme_desktop::model::cluster::ClusterQuery {
            mode: mneme_desktop::model::cluster::ClusterMode::Clusters,
            max_nodes: 40,
            max_edges: 80,
            ..Default::default()
        })
        .expect("clusters over 5200 records");
    let cluster_ms = t1.elapsed();

    assert!(!ego.nodes.is_empty());
    assert!(ego.nodes.len() <= 40);
    assert!(ego.edges.len() <= 80);
    assert!(!clusters.nodes.is_empty());
    assert!(clusters.nodes.len() <= 40);
    assert!(clusters.edges.len() <= 80);
    eprintln!("5200-record timings (debug): ego={ego_ms:?}, clusters={cluster_ms:?}");
    // Bounded SQLite projection queries must stay fast even on unoptimized debug builds.
    assert!(
        ego_ms < std::time::Duration::from_millis(250),
        "bounded ego query took {ego_ms:?} over 5200 records"
    );
    assert!(
        cluster_ms < std::time::Duration::from_millis(450),
        "bounded cluster query took {cluster_ms:?} over 5200 records"
    );
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn ws_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    )
}

fn proposal_draft(
    id: mneme_core::RecordId,
    rev: mneme_core::RevisionId,
    proposal_kind: &str,
    candidate_rel: mneme_core::RecordId,
    rationale: &str,
) -> mneme_store::RecordDraft {
    let candidate = mneme_core::Value::record(
        mneme_core::Value::symbol("local-ref"),
        vec![
            candidate_rel.to_value(),
            mneme_core::Value::symbol("relation"),
        ],
    );
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Proposal,
        record_id: id,
        revision_id: rev,
        predecessor: None,
        scope: scope(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("proposal-kind"),
                mneme_core::Value::symbol(proposal_kind),
            ),
            (mneme_core::Symbol::from("candidate"), candidate),
            (
                mneme_core::Symbol::from("rationale"),
                mneme_core::Value::string(rationale.to_owned()),
            ),
            (
                mneme_core::Symbol::from("status"),
                mneme_core::Value::symbol("proposed"),
            ),
        ]),
    }
}

#[test]
fn accepting_and_rejecting_ast_clone_of_revises_companion_proposal_atomically() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let mut ws = create_ws(root);

    let unit_a = id(0x61);
    let unit_b = id(0x62);
    let unit_c = id(0x63);
    let rel_accept = id(0x64);
    let rel_reject = id(0x65);
    let prop_accept = id(0x66);
    let prop_reject = id(0x67);

    let base = ws.current_revision().expect("base");
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "vein-importer".to_owned(),
        scope: scope(),
        idempotency_key: "seed-ast-clones".to_owned(),
        records: vec![
            entity_draft(unit_a, rev(0x61), "code_unit", "repo/a.rs::foo", None),
            entity_draft(unit_b, rev(0x62), "code_unit", "repo/b.rs::bar", None),
            entity_draft(unit_c, rev(0x63), "code_unit", "repo/c.rs::baz", None),
            relation_draft(
                rel_accept,
                rev(0x64),
                "ast_clone_of",
                unit_a,
                unit_b,
                vec![("status", mneme_core::Value::symbol("proposed"))],
            ),
            relation_draft(
                rel_reject,
                rev(0x65),
                "ast_clone_of",
                unit_a,
                unit_c,
                vec![("status", mneme_core::Value::symbol("proposed"))],
            ),
            proposal_draft(
                prop_accept,
                rev(0x66),
                "ast_clone_of",
                rel_accept,
                "clone candidate A<->B",
            ),
            proposal_draft(
                prop_reject,
                rev(0x67),
                "ast_clone_of",
                rel_reject,
                "clone candidate A<->C",
            ),
        ],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .expect("commit clones");
    drop(ws);

    let vault = open_vault(root);
    let query = mneme_desktop::model::cluster::ClusterQuery::default();

    // Accept the first ast_clone_of edge -> both relation and companion Proposal become `accepted`.
    let graph = vault.cluster_graph(&query).expect("graph");
    let insp_accept = vault
        .inspect_cluster_edge(&graph, rel_accept)
        .expect("inspect accept edge");
    vault
        .decide_cluster_edge(&mneme_desktop::model::cluster::EdgeDecisionRequest {
            edge: rel_accept,
            expected_revision: insp_accept.edge.revision,
            base: insp_accept.metadata.clone(),
            decision: mneme_desktop::model::cluster::EdgeDecisionKind::Accept,
            rationale: "verified structural duplicate".to_owned(),
            blocker_id: None,
        })
        .expect("accept clone");

    let ws_check = mneme_store::Workspace::open_read_only(root, ws_config()).expect("ro open");
    let accepted_prop = ws_check
        .current_record(prop_accept)
        .expect("read prop_accept")
        .expect("prop_accept present");
    assert_eq!(
        accepted_prop
            .payload
            .get("status")
            .and_then(mneme_core::Value::as_symbol)
            .map(mneme_core::Symbol::as_str),
        Some("accepted")
    );
    assert_eq!(
        accepted_prop
            .payload
            .get("decided-by")
            .and_then(mneme_core::Value::as_string),
        Some("reviewer")
    );
    let untouched_prop = ws_check
        .current_record(prop_reject)
        .expect("read prop_reject")
        .expect("prop_reject present");
    assert_eq!(
        untouched_prop
            .payload
            .get("status")
            .and_then(mneme_core::Value::as_symbol)
            .map(mneme_core::Symbol::as_str),
        Some("proposed")
    );
    drop(ws_check);

    // Reject the second ast_clone_of edge -> both relation and companion Proposal become `rejected`.
    let graph2 = vault.cluster_graph(&query).expect("graph2");
    let insp_reject = vault
        .inspect_cluster_edge(&graph2, rel_reject)
        .expect("inspect reject edge");
    vault
        .decide_cluster_edge(&mneme_desktop::model::cluster::EdgeDecisionRequest {
            edge: rel_reject,
            expected_revision: insp_reject.edge.revision,
            base: insp_reject.metadata.clone(),
            decision: mneme_desktop::model::cluster::EdgeDecisionKind::Reject,
            rationale: "incidental boilerplate".to_owned(),
            blocker_id: Some("blk-false-positive".to_owned()),
        })
        .expect("reject clone");

    let ws_check2 = mneme_store::Workspace::open_read_only(root, ws_config()).expect("ro open 2");
    let rejected_prop = ws_check2
        .current_record(prop_reject)
        .expect("read prop_reject 2")
        .expect("prop_reject 2 present");
    assert_eq!(
        rejected_prop
            .payload
            .get("status")
            .and_then(mneme_core::Value::as_symbol)
            .map(mneme_core::Symbol::as_str),
        Some("rejected")
    );
    assert_eq!(
        rejected_prop
            .payload
            .get("blocker-id")
            .and_then(mneme_core::Value::as_string),
        Some("blk-false-positive")
    );
}

#[cfg(unix)]
#[test]
fn cluster_reader_works_on_read_only_vault_and_reads_framed_span_excerpts() {
    use std::os::unix::fs::PermissionsExt;

    fn set_tree_mode(path: &std::path::Path, dir_mode: u32, file_mode: u32) {
        if path.is_dir() {
            if dir_mode & 0o200 != 0 {
                let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(dir_mode));
            }
            if let Ok(entries) = std::fs::read_dir(path) {
                for entry in entries.flatten() {
                    set_tree_mode(&entry.path(), dir_mode, file_mode);
                }
            }
            if dir_mode & 0o200 == 0 {
                let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(dir_mode));
            }
        } else {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(file_mode));
        }
    }

    struct RestorePerms<'a>(&'a std::path::Path);
    impl Drop for RestorePerms<'_> {
        fn drop(&mut self) {
            set_tree_mode(self.0, 0o755, 0o644);
        }
    }

    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let mut ws = create_ws(root);

    // Build a >8 KiB compressible source blob so the store writes a framed blob on disk.
    let prefix = "Header padding repeated for deterministic Zstd framing.\n".repeat(160);
    let needle = "EXACT_VERBATIM_FRAMED_SPAN_EXCERPT";
    let suffix = "\nFooter padding repeated for deterministic Zstd framing.".repeat(40);
    let full_text = format!("{prefix}{needle}{suffix}");
    let start = u64::try_from(prefix.len()).expect("start");
    let end = start + u64::try_from(needle.len()).expect("len");

    let e_a = id(0x71);
    let e_b = id(0x72);
    let src_id = id(0x73);
    let rel_id = id(0x74);
    let (src_draft, src_blob) = mneme_memory::build_source(
        src_id,
        rev(0x73),
        &scope(),
        mneme_memory::SourceOptions {
            bytes: full_text.as_bytes(),
            media_type: "text/plain",
            entity: Some(e_a),
            path_hint: Some("framed.txt"),
        },
    )
    .expect("build framed source");
    let base = ws.current_revision().expect("base");
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "test".to_owned(),
        scope: scope(),
        idempotency_key: "seed-framed-span".to_owned(),
        records: vec![
            entity_draft(e_a, rev(0x71), "paper", "Framed Paper A", None),
            entity_draft(e_b, rev(0x72), "paper", "Framed Paper B", None),
            src_draft,
            relation_draft(
                rel_id,
                rev(0x74),
                "lexically_similar",
                e_a,
                e_b,
                vec![
                    ("status", mneme_core::Value::symbol("proposed")),
                    (
                        "source-revision",
                        mneme_core::Value::string(src_id.to_hex()),
                    ),
                    ("span-start", mneme_core::Value::string(start.to_string())),
                    ("span-end", mneme_core::Value::string(end.to_string())),
                ],
            ),
        ],
        source_blobs: vec![src_blob],
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .expect("commit framed span");
    drop(ws);

    let _guard = RestorePerms(root);
    set_tree_mode(root, 0o555, 0o444);

    let vault = mneme_desktop::notes::Vault::open(root, "reviewer", scope());
    let graph = vault
        .cluster_graph(&mneme_desktop::model::cluster::ClusterQuery::default())
        .expect("cluster graph on read-only vault");
    let insp = vault
        .inspect_cluster_edge(&graph, rel_id)
        .expect("inspect edge on read-only vault");
    assert_eq!(insp.quote.as_deref(), Some(needle));
}
