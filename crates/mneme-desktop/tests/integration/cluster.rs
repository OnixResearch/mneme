//! Integration tests for the SQLite-backed graph & cluster explorer model (#108).
// Fixtures fail by assertion at the setup boundary; the allows below keep the builders
// reading like the records they construct.
#![allow(unknown_lints, no_unwrap)]
// test/fixture code fails by assertion, not a production path
// Fixtures use expect to fail at the assertion point instead of threading test setup errors.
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

/// One entity row a fixture commits, with its type, label and optional external id.
struct EntitySpec<'a> {
    entity_type: &'a str,
    label: &'a str,
    external_id: Option<&'a str>,
}

fn entity_draft(
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    spec: EntitySpec<'_>,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id,
        revision_id,
        predecessor: None,
        scope: scope(),
        payload: entity_payload(spec),
    }
}

fn entity_properties(external_id: Option<&str>) -> mneme_core::Value {
    let mut props = std::collections::BTreeMap::new();
    if let Some(ext) = external_id {
        props.insert(
            mneme_core::Value::symbol("external-id"),
            mneme_core::Value::string(ext.to_owned()),
        );
    }
    mneme_core::Value::dictionary(props)
}

fn entity_payload(spec: EntitySpec<'_>) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol(spec.entity_type.to_owned()),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(spec.label.to_owned()),
        ),
        (
            mneme_core::Symbol::from("properties"),
            entity_properties(spec.external_id),
        ),
    ])
}

/// One relation row a fixture commits, with its kind, endpoints and extra properties.
struct RelationSpec<'a> {
    relation_type: &'a str,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    properties: Vec<(&'a str, mneme_core::Value)>,
}

fn relation_draft(
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    spec: RelationSpec<'_>,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Relation,
        record_id,
        revision_id,
        predecessor: None,
        scope: scope(),
        payload: relation_payload(spec),
    }
}

fn relation_properties(properties: Vec<(&str, mneme_core::Value)>) -> mneme_core::Value {
    let props: std::collections::BTreeMap<mneme_core::Value, mneme_core::Value> = properties
        .into_iter()
        .map(|(key, value)| (mneme_core::Value::symbol(key), value))
        .collect();
    mneme_core::Value::dictionary(props)
}

fn relation_properties_field(
    properties: Vec<(&str, mneme_core::Value)>,
) -> (mneme_core::Symbol, mneme_core::Value) {
    (
        mneme_core::Symbol::from("properties"),
        relation_properties(properties),
    )
}

fn relation_payload(spec: RelationSpec<'_>) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("relation-type"),
            mneme_core::Value::symbol(spec.relation_type.to_owned()),
        ),
        (
            mneme_core::Symbol::from("from"),
            mneme_core::Reference::local(spec.from, mneme_core::RecordKind::Entity).to_value(),
        ),
        (
            mneme_core::Symbol::from("to"),
            mneme_core::Reference::local(spec.to, mneme_core::RecordKind::Entity).to_value(),
        ),
        relation_properties_field(spec.properties),
    ])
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

/// Stable identifiers for the demo vault the graph tests read.
struct DemoIds {
    paper_a: mneme_core::RecordId,
    paper_b: mneme_core::RecordId,
    author_1: mneme_core::RecordId,
    hypothesis_c: mneme_core::RecordId,
    rel_authored: mneme_core::RecordId,
    rel_lexical: mneme_core::RecordId,
    rel_bridge: mneme_core::RecordId,
}

impl DemoIds {
    fn new() -> Self {
        Self {
            paper_a: id(0x11),
            paper_b: id(0x12),
            author_1: id(0x13),
            hypothesis_c: id(0x14),
            rel_authored: id(0x21),
            rel_lexical: id(0x22),
            rel_bridge: id(0x23),
        }
    }
}

fn demo_document_text(paper_a: mneme_core::RecordId) -> String {
    format!(
        "= Sparse Attention Routing\n:author: Ada Lovelace\n:entity-id: {}\n\nSparse routing cuts KV cache latency by 42% on long contexts.\n",
        paper_a.to_hex()
    )
}

fn demo_document_policy() -> mneme_doc::DocumentPolicy {
    mneme_doc::DocumentPolicy {
        allowed_roots: vec![String::new()],
        max_depth: 8,
        max_inputs: 64,
        max_total_source_bytes: 4 * 1024 * 1024,
        max_expanded_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

fn demo_render_config() -> mneme_doc::RenderConfig {
    mneme_doc::RenderConfig {
        version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
        include_entity_metadata: true,
        max_output_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

fn demo_import_request(base: mneme_core::WorkspaceRevisionId) -> mneme_doc::ImportRequest {
    mneme_doc::ImportRequest {
        actor: "test-setup".to_owned(),
        scope: scope(),
        base_revision: base,
        idempotency_key: "demo-doc".to_owned(),
        document_id: None,
        path: "papers/sparse-attention.adoc".to_owned(),
        title: Some("Sparse Attention Routing".to_owned()),
        policy: demo_document_policy(),
        render_config: demo_render_config(),
    }
}

fn demo_entity_records(ids: &DemoIds) -> Vec<mneme_store::RecordDraft> {
    vec![
        entity_draft(
            ids.paper_a,
            rev_u32(0x11, 1),
            EntitySpec {
                entity_type: "paper",
                label: "Sparse Attention Routing",
                external_id: Some("arxiv:2611.0001"),
            },
        ),
        entity_draft(
            ids.paper_b,
            rev_u32(0x12, 1),
            EntitySpec {
                entity_type: "paper",
                label: "KV Cache Compression",
                external_id: Some("arxiv:2611.0002"),
            },
        ),
        entity_draft(
            ids.author_1,
            rev_u32(0x13, 1),
            EntitySpec {
                entity_type: "author",
                label: "Ada Lovelace",
                external_id: Some("author-ada"),
            },
        ),
        entity_draft(
            ids.hypothesis_c,
            rev_u32(0x14, 1),
            EntitySpec {
                entity_type: "hypothesis",
                label: "Sublinear Context Scaling",
                external_id: None,
            },
        ),
    ]
}

fn commit_demo_entities(ws: &mut mneme_store::Workspace, ids: &DemoIds) {
    let base = ws.current_revision().expect("base");
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "test-setup".to_owned(),
        scope: scope(),
        idempotency_key: "demo-entities".to_owned(),
        records: demo_entity_records(ids),
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .expect("commit entities");
}

fn import_demo_document(
    root: &std::path::Path,
    ws: &mut mneme_store::Workspace,
    paper_a: mneme_core::RecordId,
) -> mneme_core::RecordId {
    let doc_text = demo_document_text(paper_a);
    mneme_store::payload::publish_working_file(
        root,
        "papers/sparse-attention.adoc",
        doc_text.as_bytes(),
    )
    .expect("publish working file");
    let base = ws.current_revision().expect("doc base");
    mneme_doc::Documents::new(ws)
        .import_working_file(demo_import_request(base))
        .expect("import doc")
        .document_id
}

struct DemoSpan {
    start: usize,
    end: usize,
}

fn authored_relation(ids: &DemoIds, doc_id: mneme_core::RecordId) -> mneme_store::RecordDraft {
    relation_draft(
        ids.rel_authored,
        rev_u32(0x21, 1),
        RelationSpec {
            relation_type: "authored_by",
            from: ids.paper_a,
            to: ids.author_1,
            properties: vec![(
                "source-document",
                mneme_core::Value::string(doc_id.to_hex()),
            )],
        },
    )
}

fn lexical_relation(
    ids: &DemoIds,
    doc_id: mneme_core::RecordId,
    span: DemoSpan,
) -> mneme_store::RecordDraft {
    relation_draft(
        ids.rel_lexical,
        rev_u32(0x22, 1),
        RelationSpec {
            relation_type: "lexically_similar",
            from: ids.paper_a,
            to: ids.paper_b,
            properties: vec![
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
                    mneme_core::Value::string(span.start.to_string()),
                ),
                ("span-end", mneme_core::Value::string(span.end.to_string())),
            ],
        },
    )
}

fn bridge_relation(ids: &DemoIds) -> mneme_store::RecordDraft {
    relation_draft(
        ids.rel_bridge,
        rev_u32(0x23, 1),
        RelationSpec {
            relation_type: "analogical_bridge",
            from: ids.paper_b,
            to: ids.hypothesis_c,
            properties: vec![
                ("status", mneme_core::Value::symbol("proposed")),
                (
                    "rule-id",
                    mneme_core::Value::string("cross-domain-bridge-v1"),
                ),
                (
                    "supports",
                    mneme_core::Value::sequence(vec![
                        mneme_core::Value::string("cites_arxiv(paper_b, arxiv:2611.0002)"),
                        mneme_core::Value::string("not falsified_under(hypothesis_c, long_ctx)"),
                    ]),
                ),
            ],
        },
    )
}

fn demo_relation_records(
    ids: &DemoIds,
    doc_id: mneme_core::RecordId,
) -> Vec<mneme_store::RecordDraft> {
    let doc_text = demo_document_text(ids.paper_a);
    let quote = "Sparse routing cuts KV cache latency by 42% on long contexts.";
    let span_start = doc_text.find(quote).expect("quote start");
    let span_end = span_start.saturating_add(quote.len());
    vec![
        authored_relation(ids, doc_id),
        lexical_relation(
            ids,
            doc_id,
            DemoSpan {
                start: span_start,
                end: span_end,
            },
        ),
        bridge_relation(ids),
    ]
}

fn commit_demo_relations(
    ws: &mut mneme_store::Workspace,
    ids: &DemoIds,
    doc_id: mneme_core::RecordId,
) {
    let base = ws.current_revision().expect("rel base");
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "test-setup".to_owned(),
        scope: scope(),
        idempotency_key: "demo-relations".to_owned(),
        records: demo_relation_records(ids, doc_id),
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .expect("commit relations");
}

fn seed_demo_vault(root: &std::path::Path, ids: &DemoIds) -> mneme_core::RecordId {
    let mut ws = create_ws(root);
    commit_demo_entities(&mut ws, ids);
    let doc_id = import_demo_document(root, &mut ws, ids.paper_a);
    commit_demo_relations(&mut ws, ids, doc_id);
    doc_id
}

fn setup_demo_vault() -> DemoFixture {
    let dir = tempfile::tempdir().expect("tempdir");
    let ids = DemoIds::new();
    let doc_id = seed_demo_vault(dir.path(), &ids);
    let vault = open_vault(dir.path());
    DemoFixture {
        _dir: dir,
        vault,
        doc_id,
        paper_a: ids.paper_a,
        paper_b: ids.paper_b,
        author_1: ids.author_1,
        rel_authored: ids.rel_authored,
        rel_lexical: ids.rel_lexical,
        rel_bridge: ids.rel_bridge,
    }
}

#[test]
fn cluster_graph_is_deterministic_and_distinguishes_epistemic_status() {
    let fx = setup_demo_vault();
    let query = mneme_desktop::model::cluster::surface::ExplorerQuery::default();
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
    let query = mneme_desktop::model::cluster::surface::ExplorerQuery::default();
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
    let query = mneme_desktop::model::cluster::surface::ExplorerQuery::default();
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
        .decide_cluster_edge(
            &mneme_desktop::model::cluster::review::EdgeDecisionRequest {
                edge: fx.rel_lexical,
                expected_revision: lex_insp.edge.revision,
                base: lex_insp.metadata.clone(),
                decision: mneme_desktop::model::cluster::review::EdgeDecisionKind::Accept,
                rationale: "confirmed shared routing mechanism".to_owned(),
                blocker_id: None,
            },
        )
        .expect("accept edge");
    assert!(accepted.status_message.contains("Accepted relation"));

    // Stale base on bridge_insp must fail closed with Conflict.
    let stale_err = fx
        .vault
        .decide_cluster_edge(
            &mneme_desktop::model::cluster::review::EdgeDecisionRequest {
                edge: fx.rel_bridge,
                expected_revision: bridge_insp.edge.revision,
                base: bridge_insp.metadata.clone(),
                decision: mneme_desktop::model::cluster::review::EdgeDecisionKind::Reject,
                rationale: "stale attempt".to_owned(),
                blocker_id: Some("blk-stale".to_owned()),
            },
        )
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
        .decide_cluster_edge(
            &mneme_desktop::model::cluster::review::EdgeDecisionRequest {
                edge: fx.rel_bridge,
                expected_revision: bridge_now.edge.revision,
                base: bridge_now.metadata.clone(),
                decision: mneme_desktop::model::cluster::review::EdgeDecisionKind::Reject,
                rationale: "requires full-sequence benchmark".to_owned(),
                blocker_id: Some("blk-oom-128k".to_owned()),
            },
        )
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
        .cluster_graph(&mneme_desktop::model::cluster::surface::ExplorerQuery {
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
        .cluster_graph(&mneme_desktop::model::cluster::surface::ExplorerQuery {
            mode: mneme_desktop::model::cluster::surface::ExplorerMode::Neighborhood,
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
        .cluster_graph(&mneme_desktop::model::cluster::surface::ExplorerQuery {
            filter_text: "rel:lexically_similar status:proposed".to_owned(),
            ..Default::default()
        })
        .expect("filtered");
    assert_eq!(filtered.edges.len(), 1);
    assert_eq!(filtered.edges[0].canonical, fx.rel_lexical);
    assert_eq!(filtered.nodes.len(), 2);

    let capped = fx
        .vault
        .cluster_graph(&mneme_desktop::model::cluster::surface::ExplorerQuery {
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
    let batch_count = 1_300_u32;
    for batch_idx in 0..2_u32 {
        let start = batch_idx * batch_count;
        let end = start + batch_count;
        let mut records = Vec::with_capacity(usize::try_from(batch_count).expect("batch"));
        for i in start..end {
            records.push(entity_draft(
                id_u32(0xA1, i),
                rev_u32(0xA1, i),
                EntitySpec {
                    entity_type: if i % 5 == 0 { "paper" } else { "bookmark" },
                    label: &format!("Topic Item {i}"),
                    external_id: Some(&format!("ext-{i}")),
                },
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
        let start = batch_idx * batch_count;
        let end = start + batch_count;
        let mut records = Vec::with_capacity(usize::try_from(batch_count).expect("batch"));
        for i in start..end {
            let from = id_u32(0xA1, i % 100);
            let to = id_u32(0xA1, i.saturating_add(1).rem_euclid(entity_total));
            records.push(relation_draft(
                id_u32(0xB2, i),
                rev_u32(0xB2, i),
                RelationSpec {
                    relation_type: if i % 3 == 0 {
                        "lexically_similar"
                    } else {
                        "cites_arxiv"
                    },
                    from,
                    to,
                    properties: if i % 3 == 0 {
                        vec![("status", mneme_core::Value::symbol("proposed"))]
                    } else {
                        Vec::new()
                    },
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
        .cluster_graph(&mneme_desktop::model::cluster::surface::ExplorerQuery {
            mode: mneme_desktop::model::cluster::surface::ExplorerMode::Neighborhood,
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
        .cluster_graph(&mneme_desktop::model::cluster::surface::ExplorerQuery {
            mode: mneme_desktop::model::cluster::surface::ExplorerMode::Clusters,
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

/// One proposal row a fixture commits, with its kind, candidate relation and rationale.
struct ProposalSpec<'a> {
    proposal_kind: &'a str,
    candidate_rel: mneme_core::RecordId,
    rationale: &'a str,
}

fn proposal_draft(
    id: mneme_core::RecordId,
    rev: mneme_core::RevisionId,
    spec: ProposalSpec<'_>,
) -> mneme_store::RecordDraft {
    assert!(
        !spec.proposal_kind.is_empty(),
        "proposal fixture kind is named"
    );
    assert!(
        !spec.rationale.is_empty(),
        "proposal fixture rationale is stated"
    );
    let candidate = mneme_core::Value::record(
        mneme_core::Value::symbol("local-ref"),
        vec![
            spec.candidate_rel.to_value(),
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
                mneme_core::Value::symbol(spec.proposal_kind),
            ),
            (mneme_core::Symbol::from("candidate"), candidate),
            (
                mneme_core::Symbol::from("rationale"),
                mneme_core::Value::string(spec.rationale.to_owned()),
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
            entity_draft(
                unit_a,
                rev(0x61),
                EntitySpec {
                    entity_type: "code_unit",
                    label: "repo/a.rs::foo",
                    external_id: None,
                },
            ),
            entity_draft(
                unit_b,
                rev(0x62),
                EntitySpec {
                    entity_type: "code_unit",
                    label: "repo/b.rs::bar",
                    external_id: None,
                },
            ),
            entity_draft(
                unit_c,
                rev(0x63),
                EntitySpec {
                    entity_type: "code_unit",
                    label: "repo/c.rs::baz",
                    external_id: None,
                },
            ),
            relation_draft(
                rel_accept,
                rev(0x64),
                RelationSpec {
                    relation_type: "ast_clone_of",
                    from: unit_a,
                    to: unit_b,
                    properties: vec![("status", mneme_core::Value::symbol("proposed"))],
                },
            ),
            relation_draft(
                rel_reject,
                rev(0x65),
                RelationSpec {
                    relation_type: "ast_clone_of",
                    from: unit_a,
                    to: unit_c,
                    properties: vec![("status", mneme_core::Value::symbol("proposed"))],
                },
            ),
            proposal_draft(
                prop_accept,
                rev(0x66),
                ProposalSpec {
                    proposal_kind: "ast_clone_of",
                    candidate_rel: rel_accept,
                    rationale: "clone candidate A<->B",
                },
            ),
            proposal_draft(
                prop_reject,
                rev(0x67),
                ProposalSpec {
                    proposal_kind: "ast_clone_of",
                    candidate_rel: rel_reject,
                    rationale: "clone candidate A<->C",
                },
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
    let query = mneme_desktop::model::cluster::surface::ExplorerQuery::default();

    // Accept the first ast_clone_of edge -> both relation and companion Proposal become `accepted`.
    let graph = vault.cluster_graph(&query).expect("graph");
    let insp_accept = vault
        .inspect_cluster_edge(&graph, rel_accept)
        .expect("inspect accept edge");
    vault
        .decide_cluster_edge(
            &mneme_desktop::model::cluster::review::EdgeDecisionRequest {
                edge: rel_accept,
                expected_revision: insp_accept.edge.revision,
                base: insp_accept.metadata.clone(),
                decision: mneme_desktop::model::cluster::review::EdgeDecisionKind::Accept,
                rationale: "verified structural duplicate".to_owned(),
                blocker_id: None,
            },
        )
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
        .decide_cluster_edge(
            &mneme_desktop::model::cluster::review::EdgeDecisionRequest {
                edge: rel_reject,
                expected_revision: insp_reject.edge.revision,
                base: insp_reject.metadata.clone(),
                decision: mneme_desktop::model::cluster::review::EdgeDecisionKind::Reject,
                rationale: "incidental boilerplate".to_owned(),
                blocker_id: Some("blk-false-positive".to_owned()),
            },
        )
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

    #[derive(Clone, Copy)]
    struct TreeModes {
        directory: u32,
        file: u32,
    }

    fn tree_mode(metadata: &std::fs::Metadata, modes: TreeModes) -> Option<u32> {
        if metadata.is_symlink() {
            None
        } else if metadata.is_dir() {
            Some(modes.directory)
        } else {
            Some(modes.file)
        }
    }

    fn set_tree_mode(path: &std::path::Path, modes: TreeModes) -> std::io::Result<()> {
        let mut pending = vec![path.to_path_buf()];
        // Both directory modes retain traverse and read permission for the owner.
        while let Some(path) = pending.pop() {
            let metadata = path.symlink_metadata()?;
            let Some(mode) = tree_mode(&metadata, modes) else {
                continue;
            };
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode))?;
            if metadata.is_dir() {
                for entry in std::fs::read_dir(&path)? {
                    pending.push(entry?.path());
                }
            }
        }
        Ok(())
    }

    struct RestorePerms<'a>(&'a std::path::Path);
    impl Drop for RestorePerms<'_> {
        fn drop(&mut self) {
            if let Err(error) = set_tree_mode(
                self.0,
                TreeModes {
                    directory: 0o755,
                    file: 0o644,
                },
            ) {
                eprintln!("restore scratch vault permissions: {error}");
            }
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
            entity_draft(
                e_a,
                rev(0x71),
                EntitySpec {
                    entity_type: "paper",
                    label: "Framed Paper A",
                    external_id: None,
                },
            ),
            entity_draft(
                e_b,
                rev(0x72),
                EntitySpec {
                    entity_type: "paper",
                    label: "Framed Paper B",
                    external_id: None,
                },
            ),
            src_draft,
            relation_draft(
                rel_id,
                rev(0x74),
                RelationSpec {
                    relation_type: "lexically_similar",
                    from: e_a,
                    to: e_b,
                    properties: vec![
                        ("status", mneme_core::Value::symbol("proposed")),
                        (
                            "source-revision",
                            mneme_core::Value::string(src_id.to_hex()),
                        ),
                        ("span-start", mneme_core::Value::string(start.to_string())),
                        ("span-end", mneme_core::Value::string(end.to_string())),
                    ],
                },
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
    set_tree_mode(
        root,
        TreeModes {
            directory: 0o555,
            file: 0o444,
        },
    )
    .expect("set fixture vault read-only");

    let vault = mneme_desktop::notes::Vault::open(root, "reviewer", scope());
    let graph = vault
        .cluster_graph(&mneme_desktop::model::cluster::surface::ExplorerQuery::default())
        .expect("cluster graph on read-only vault");
    let insp = vault
        .inspect_cluster_edge(&graph, rel_id)
        .expect("inspect edge on read-only vault");
    assert_eq!(insp.quote.as_deref(), Some(needle));
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        usize::try_from(
            self.next_u64()
                .rem_euclid(u64::try_from(bound).expect("bound")),
        )
        .expect("usize")
    }
}

#[test]
fn leiden_500_random_graphs_guarantee_connected_communities() {
    let resolutions = [
        mneme_desktop::model::leiden::types::CpmResolution::Coarse,
        mneme_desktop::model::leiden::types::CpmResolution::Balanced,
        mneme_desktop::model::leiden::types::CpmResolution::Fine,
    ];
    let mut rng = SplitMix64(0x5eed_cafe_1234_5678);

    for graph_idx in 0_u32..500 {
        let node_count = 2 + rng.next_usize(39);
        let nodes: Vec<mneme_core::RecordId> = (0..node_count)
            .map(|i| id_u32(0xC1, u32::try_from(i).expect("idx")))
            .collect();
        let edge_count = rng.next_usize(node_count.saturating_mul(3).max(1));
        let mut edges = Vec::with_capacity(edge_count);
        for _ in 0..edge_count {
            let u = rng.next_usize(node_count);
            let v = rng.next_usize(node_count);
            let weight = match rng.next_usize(4) {
                0 => 0.35,
                1 => 0.5,
                2 => 1.0,
                _ => 2.0,
            };
            edges.push(mneme_desktop::model::leiden::types::WeightedEdge {
                from: nodes[u],
                to: nodes[v],
                weight,
            });
        }

        let resolution = resolutions[usize::try_from(graph_idx)
            .expect("idx")
            .rem_euclid(resolutions.len())];
        let result = mneme_desktop::model::leiden::detect_communities(&nodes, &edges, resolution);
        let total_members: usize = result.communities.iter().map(Vec::len).sum();
        assert_eq!(total_members, node_count);
        assert_eq!(result.membership.len(), node_count);
        assert!(result.iterations <= mneme_desktop::model::leiden::types::MAX_LEIDEN_ITERS);
        for community in &result.communities {
            assert!(
                mneme_desktop::model::leiden::is_community_connected(&nodes, &edges, community,),
                "graph {graph_idx} ({resolution:?}) produced disconnected community: {community:?}"
            );
        }
    }
}

#[test]
fn leiden_two_ten_node_cliques_with_bridge_yield_two_communities_and_high_modularity() {
    let clique_count = 10_u32;
    let total_nodes = clique_count * 2;
    let nodes: Vec<mneme_core::RecordId> = (0..total_nodes).map(|i| id_u32(0xD1, i)).collect();
    let mut edges = Vec::with_capacity(nodes.len().saturating_mul(nodes.len() / 2));
    // Clique A: 0..10
    for i in 0..clique_count {
        for j in (i + 1)..clique_count {
            edges.push(mneme_desktop::model::leiden::types::WeightedEdge {
                from: nodes[usize::try_from(i).expect("i")],
                to: nodes[usize::try_from(j).expect("j")],
                weight: 1.0,
            });
        }
    }
    // Clique B: 10..20
    for i in clique_count..total_nodes {
        for j in (i + 1)..total_nodes {
            edges.push(mneme_desktop::model::leiden::types::WeightedEdge {
                from: nodes[usize::try_from(i).expect("i")],
                to: nodes[usize::try_from(j).expect("j")],
                weight: 1.0,
            });
        }
    }
    // Single accepted bridge between node 0 and node 10.
    edges.push(mneme_desktop::model::leiden::types::WeightedEdge {
        from: nodes[0],
        to: nodes[usize::try_from(clique_count).expect("clique_count")],
        weight: 1.0,
    });

    for resolution in [
        mneme_desktop::model::leiden::types::CpmResolution::Coarse,
        mneme_desktop::model::leiden::types::CpmResolution::Balanced,
        mneme_desktop::model::leiden::types::CpmResolution::Fine,
    ] {
        let result = mneme_desktop::model::leiden::detect_communities(&nodes, &edges, resolution);
        assert_eq!(result.communities.len(), 2, "resolution {resolution:?}");
        assert_eq!(result.communities[0].len(), 10);
        assert_eq!(result.communities[1].len(), 10);
        let q = mneme_desktop::model::leiden::modularity_q(&nodes, &edges, &result.membership);
        assert!(q > 0.35, "expected Q > 0.35, got {q}");
        for community in &result.communities {
            assert!(mneme_desktop::model::leiden::is_community_connected(
                &nodes, &edges, community
            ));
        }
    }

    // End-to-end through Vault::cluster_graph with ExplorerGrouping::Community.
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let mut ws = create_ws(root);
    let entity_records = (0..total_nodes).map(|i| {
        entity_draft(
            id_u32(0xD1, i),
            rev_u32(0xD1, i),
            EntitySpec {
                entity_type: "paper",
                label: &format!("Clique Paper {i}"),
                external_id: None,
            },
        )
    });
    let relation_records = edges.iter().zip(0_u32..).map(|(edge, seq)| {
        relation_draft(
            id_u32(0xD2, seq),
            rev_u32(0xD2, seq),
            RelationSpec {
                relation_type: "cites",
                from: edge.from,
                to: edge.to,
                properties: Vec::new(),
            },
        )
    });
    let records: Vec<mneme_store::RecordDraft> = entity_records.chain(relation_records).collect();
    let base = ws.current_revision().expect("base");
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "leiden-test".to_owned(),
        scope: scope(),
        idempotency_key: "two-cliques-bridge".to_owned(),
        records,
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .expect("commit cliques");
    drop(ws);

    let vault = open_vault(root);
    let graph = vault
        .cluster_graph(&mneme_desktop::model::cluster::surface::ExplorerQuery {
            grouping: mneme_desktop::model::cluster::ExplorerGrouping::Community,
            max_nodes: 200,
            max_edges: 400,
            ..Default::default()
        })
        .expect("community graph");
    assert_eq!(graph.clusters.len(), 2);
    assert_eq!(graph.clusters[0].node_count, 10);
    assert_eq!(graph.clusters[1].node_count, 10);
    assert!((graph.clusters[0].internal_density - 1.0).abs() < 1e-12);
    assert!((graph.clusters[1].internal_density - 1.0).abs() < 1e-12);
    assert_eq!(graph.clusters[0].proposed_bridge_edges, 0);
    assert_eq!(graph.clusters[1].proposed_bridge_edges, 0);
}

#[test]
fn leiden_proposed_cross_edges_never_promote_or_alter_accepted_partition() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let mut ws = create_ws(root);

    let clique_count = 5_u32;
    let entity_records = (0..(clique_count * 2)).map(|i| {
        entity_draft(
            id_u32(0xE1, i),
            rev_u32(0xE1, i),
            EntitySpec {
                entity_type: "paper",
                label: &format!("Topic Node {i}"),
                external_id: None,
            },
        )
    });
    // Two disjoint 5-node accepted cliques.
    let pairs = [0_u32, clique_count].into_iter().flat_map(|offset| {
        (0..clique_count).flat_map(move |i| ((i + 1)..clique_count).map(move |j| (offset, i, j)))
    });
    let relation_records = pairs.zip(0_u32..).map(|((offset, i, j), seq)| {
        relation_draft(
            id_u32(0xE2, seq),
            rev_u32(0xE2, seq),
            RelationSpec {
                relation_type: "cites",
                from: id_u32(0xE1, offset + i),
                to: id_u32(0xE1, offset + j),
                properties: Vec::new(),
            },
        )
    });
    let records: Vec<mneme_store::RecordDraft> = entity_records.chain(relation_records).collect();
    let base = ws.current_revision().expect("base");
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "leiden-test".to_owned(),
        scope: scope(),
        idempotency_key: "accepted-topics".to_owned(),
        records,
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .expect("commit accepted");
    drop(ws);

    let vault = open_vault(root);
    let community_query = mneme_desktop::model::cluster::surface::ExplorerQuery {
        grouping: mneme_desktop::model::cluster::ExplorerGrouping::Community,
        epistemic: mneme_desktop::model::cluster::EpistemicFilter::AllActive,
        max_nodes: 200,
        max_edges: 400,
        ..Default::default()
    };
    let before = vault.cluster_graph(&community_query).expect("before");
    let before_map: std::collections::BTreeMap<mneme_core::RecordId, String> = before
        .nodes
        .iter()
        .map(|node| (node.canonical, node.cluster.clone()))
        .collect();
    assert_eq!(before.clusters.len(), 2);

    // Add 10 Proposed cross-edges spanning the two accepted topics.
    let mut ws = mneme_store::Workspace::open(root, ws_config()).expect("reopen");
    let proposed_records: Vec<mneme_store::RecordDraft> = (0_u32..10)
        .map(|idx| {
            let a = id_u32(0xE1, idx.rem_euclid(clique_count));
            let b = id_u32(
                0xE1,
                clique_count + (idx / 2 + idx).rem_euclid(clique_count),
            );
            relation_draft(
                id_u32(0xE3, idx),
                rev_u32(0xE3, idx),
                RelationSpec {
                    relation_type: "lexically_similar",
                    from: a,
                    to: b,
                    properties: vec![("status", mneme_core::Value::symbol("proposed"))],
                },
            )
        })
        .collect();
    let base2 = ws.current_revision().expect("base2");
    ws.commit(mneme_store::CommitCommand {
        base: base2,
        actor: "leiden-test".to_owned(),
        scope: scope(),
        idempotency_key: "proposed-cross-bridges".to_owned(),
        records: proposed_records,
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .expect("commit proposed bridges");
    drop(ws);

    // Component grouping collapses both topics into 1 component, while Leiden
    // Community grouping keeps the Accepted partition bit-identical and
    // surfaces all 10 proposed cross-cluster bridges.
    let collapsed = vault
        .cluster_graph(&mneme_desktop::model::cluster::surface::ExplorerQuery {
            grouping: mneme_desktop::model::cluster::ExplorerGrouping::Component,
            epistemic: mneme_desktop::model::cluster::EpistemicFilter::AllActive,
            max_nodes: 200,
            max_edges: 400,
            ..Default::default()
        })
        .expect("component graph");
    assert_eq!(collapsed.clusters.len(), 1);

    let after = vault.cluster_graph(&community_query).expect("after");
    let after_map: std::collections::BTreeMap<mneme_core::RecordId, String> = after
        .nodes
        .iter()
        .map(|node| (node.canonical, node.cluster.clone()))
        .collect();
    assert_eq!(after_map, before_map);
    assert_eq!(after.clusters.len(), 2);
    assert_eq!(after.clusters[0].proposed_bridge_edges, 10);
    assert_eq!(after.clusters[1].proposed_bridge_edges, 10);

    // Under ProposedOnly, proposed edges receive weight 0.35 and do form clusters.
    let proposed_only = vault
        .cluster_graph(&mneme_desktop::model::cluster::surface::ExplorerQuery {
            grouping: mneme_desktop::model::cluster::ExplorerGrouping::Community,
            epistemic: mneme_desktop::model::cluster::EpistemicFilter::ProposedOnly,
            max_nodes: 200,
            max_edges: 400,
            ..Default::default()
        })
        .expect("proposed-only graph");
    assert!(proposed_only.clusters.iter().any(|c| c.node_count >= 2));
}

#[test]
fn leiden_partition_is_invariant_under_node_and_edge_permutations() {
    let nodes: Vec<mneme_core::RecordId> = (0_u32..30).map(|i| id_u32(0xF1, i)).collect();
    let mut rng = SplitMix64(0x1234_abcd_5678_ef01);
    let mut edges = Vec::with_capacity(nodes.len().saturating_mul(5));
    for cluster in 0..3_usize {
        let base = cluster * 10;
        for i in 0..10_usize {
            for j in (i + 1)..10_usize {
                if rng.next_usize(3) != 0 {
                    edges.push(mneme_desktop::model::leiden::types::WeightedEdge {
                        from: nodes[base + i],
                        to: nodes[base + j],
                        weight: 1.0,
                    });
                }
            }
        }
    }
    // Cross-links between clusters.
    edges.push(mneme_desktop::model::leiden::types::WeightedEdge {
        from: nodes[0],
        to: nodes[10],
        weight: 0.5,
    });
    edges.push(mneme_desktop::model::leiden::types::WeightedEdge {
        from: nodes[15],
        to: nodes[20],
        weight: 0.5,
    });

    let reference = mneme_desktop::model::leiden::detect_communities(
        &nodes,
        &edges,
        mneme_desktop::model::leiden::types::CpmResolution::Balanced,
    );

    for trial in 0..16_u64 {
        let mut shuf_rng = SplitMix64(0x9999_0000_u64.wrapping_add(trial));
        let mut perm_nodes = nodes.clone();
        for i in (1..perm_nodes.len()).rev() {
            let j = shuf_rng.next_usize(i + 1);
            perm_nodes.swap(i, j);
        }
        let mut perm_edges = edges.clone();
        for i in (1..perm_edges.len()).rev() {
            let j = shuf_rng.next_usize(i + 1);
            perm_edges.swap(i, j);
        }
        for edge in &mut perm_edges {
            if shuf_rng.next_u64() & 1 == 1 {
                std::mem::swap(&mut edge.from, &mut edge.to);
            }
        }
        let actual = mneme_desktop::model::leiden::detect_communities(
            &perm_nodes,
            &perm_edges,
            mneme_desktop::model::leiden::types::CpmResolution::Balanced,
        );
        assert_eq!(actual, reference, "permutation trial {trial} diverged");
    }
}

#[test]
fn leiden_latency_at_200_node_400_edge_cap_stays_fast() {
    let node_count = 200_usize;
    let edge_count = 400_usize;
    let nodes: Vec<mneme_core::RecordId> = (0..node_count)
        .map(|i| id_u32(0xF9, u32::try_from(i).expect("idx")))
        .collect();
    let mut rng = SplitMix64(0xdead_beef_cafe_babe);
    let mut edges = Vec::with_capacity(edge_count);
    // 10 clusters of 20 nodes + sparse cross-bridges up to the 400-edge cap.
    for _ in 0..360 {
        let cluster = rng.next_usize(10);
        let base = cluster * 20;
        let u = base + rng.next_usize(20);
        let mut v = base + rng.next_usize(20);
        if u == v {
            v = base + ((v + 1) % 20);
        }
        edges.push(mneme_desktop::model::leiden::types::WeightedEdge {
            from: nodes[u],
            to: nodes[v],
            weight: 1.0,
        });
    }
    for _ in 0..40 {
        let u = rng.next_usize(node_count);
        let v = rng.next_usize(node_count);
        edges.push(mneme_desktop::model::leiden::types::WeightedEdge {
            from: nodes[u],
            to: nodes[v],
            weight: 1.0,
        });
    }

    // Warm up once, then measure 50 runs for p99.
    let warm = mneme_desktop::model::leiden::detect_communities(
        &nodes,
        &edges,
        mneme_desktop::model::leiden::types::CpmResolution::Balanced,
    );
    assert!(!warm.communities.is_empty());

    let mut samples_us = Vec::with_capacity(50);
    for _ in 0..50 {
        let start = std::time::Instant::now();
        let res = mneme_desktop::model::leiden::detect_communities(
            &nodes,
            &edges,
            mneme_desktop::model::leiden::types::CpmResolution::Balanced,
        );
        let elapsed = start.elapsed();
        assert_eq!(res.communities.len(), warm.communities.len());
        samples_us.push(elapsed.as_micros());
    }
    samples_us.sort_unstable();
    let p99_us = samples_us[samples_us.len() - 1];
    eprintln!("leiden 200/400 p99={p99_us}us");
    // Release builds must stay strictly below 1 ms (1000 us); unoptimized debug
    // builds have a generous ceiling while still catching quadratic regressions.
    let budget_us: u128 = if cfg!(debug_assertions) {
        25_000
    } else {
        1_000
    };
    assert!(
        p99_us < budget_us,
        "leiden 200/400 p99={p99_us}us exceeded budget {budget_us}us"
    );
}
