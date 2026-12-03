use super::*;

#[test]
fn cluster_explorer_pane_renders_and_reviews_proposed_edges() {
    let (_temp, mut state) = demo_state();
    let root = state.vault.as_ref().expect("vault").root().to_path_buf();
    let scope = state.vault.as_ref().expect("vault").scope().clone();

    let paper_a = mneme_core::RecordId::from_bytes([0x41; 16]);
    let paper_b = mneme_core::RecordId::from_bytes([0x42; 16]);
    let rel_proposed = mneme_core::RecordId::from_bytes([0x43; 16]);
    let rel_accepted = mneme_core::RecordId::from_bytes([0x44; 16]);

    let mut ws = mneme_store::Workspace::open(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let base = ws.current_revision().expect("base");
    let make_entity = |record_id, rev_byte, label| mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id,
        revision_id: mneme_core::RevisionId::from_bytes([rev_byte; 16]),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol("paper"),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string(label),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::symbol_dictionary([]),
            ),
        ]),
    };
    let make_rel = |record_id, rev_byte, rel_type, props| mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Relation,
        record_id,
        revision_id: mneme_core::RevisionId::from_bytes([rev_byte; 16]),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("relation-type"),
                mneme_core::Value::symbol(rel_type),
            ),
            (
                mneme_core::Symbol::from("from"),
                mneme_core::Reference::local(paper_a, mneme_core::RecordKind::Entity).to_value(),
            ),
            (
                mneme_core::Symbol::from("to"),
                mneme_core::Reference::local(paper_b, mneme_core::RecordKind::Entity).to_value(),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary(props),
            ),
        ]),
    };
    let mut prop_props = std::collections::BTreeMap::new();
    prop_props.insert(
        mneme_core::Value::symbol("status"),
        mneme_core::Value::symbol("proposed"),
    );
    prop_props.insert(
        mneme_core::Value::symbol("cosine"),
        mneme_core::Value::string("0.910"),
    );
    prop_props.insert(
        mneme_core::Value::symbol("shared-terms"),
        mneme_core::Value::string("attention, routing"),
    );
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "ui-test".to_owned(),
        scope: scope.clone(),
        idempotency_key: "cluster-shell-test".to_owned(),
        records: vec![
            make_entity(paper_a, 0x51, "Paper Alpha"),
            make_entity(paper_b, 0x52, "Paper Beta"),
            make_rel(
                rel_accepted,
                0x53,
                "cites_arxiv",
                std::collections::BTreeMap::new(),
            ),
            make_rel(rel_proposed, 0x54, "lexically_similar", prop_props),
        ],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .expect("commit cluster fixtures");
    drop(ws);

    // Open via Alt+9 shortcut / Cluster Action::Open.
    let _ = update(&mut state, Message::Cluster(cluster::Action::Open));
    assert_eq!(
        state.navigation.link_graph,
        Some(navigation::GraphScope::Cluster)
    );
    let graph = state.cluster.graph.as_ref().expect("cluster graph loaded");
    assert_eq!(graph.nodes.len(), 2);
    assert_eq!(graph.edges.len(), 2);

    // Select the proposed edge; verify inspector shows cosine/shared terms and does NOT promote.
    let _ = update(
        &mut state,
        Message::Cluster(cluster::Action::SelectEdge(rel_proposed)),
    );
    let insp = state
        .cluster
        .edge_inspector
        .as_ref()
        .expect("edge inspector");
    assert_eq!(
        insp.edge.status,
        mneme_desktop::model::cluster::EdgeEpistemicStatus::Proposed
    );
    assert_eq!(insp.cosine.as_deref(), Some("0.910"));

    // Render full graph & cluster pane with side inspector in headless Iced surface.
    let mut surface = iced_widgets::headless::HeadlessSurface::new(1080, 720, iced::Color::WHITE)
        .expect("headless surface");
    let capture = surface.render::<()>(views::graph_pane(&state).map(|_| ()), &iced::Theme::Light);
    assert_eq!(capture.width(), 1080);
    assert_eq!(capture.height(), 720);
    assert!(capture.rgba().iter().any(|byte| *byte != 255));
    assert!(!capture.blake3().is_empty());

    // Keyboard step (`Alt+J` -> GraphNextNode) moves selection to a node; re-select proposed edge and accept.
    let _ = update(&mut state, Message::GraphNextNode);
    assert!(state.cluster.node_inspector.is_some());
    let _ = update(
        &mut state,
        Message::Cluster(cluster::Action::SelectEdge(rel_proposed)),
    );
    let _ = update(
        &mut state,
        Message::Cluster(cluster::Action::Rationale(
            "verified shared mechanism".to_owned(),
        )),
    );
    let _ = update(&mut state, Message::AcceptProposal);
    let updated_graph = state
        .cluster
        .graph
        .as_ref()
        .expect("cluster graph reloaded");
    let decided = updated_graph
        .edges
        .iter()
        .find(|e| e.canonical == rel_proposed)
        .expect("decided edge");
    assert_eq!(
        decided.status,
        mneme_desktop::model::cluster::EdgeEpistemicStatus::Accepted
    );

    // First Escape clears selection; second Escape closes the graph pane.
    let _ = update(&mut state, Message::Escape);
    assert!(state.cluster.selection.is_none());
    let _ = update(&mut state, Message::Escape);
    assert!(state.navigation.link_graph.is_none());
}

#[test]
fn inline_datalog_preview_debounces_in_background_and_drops_stale_serials() {
    let (temp, _) = demo_state();
    let scope = parse_scope("project:cedar").expect("scope");
    let vault = mneme_desktop::notes::Vault::open(temp.path(), "ui-test", scope.clone());
    let doc_id = vault
        .create_note("Query MOC", mneme_notes::Format::AsciiDoc)
        .expect("create asciidoc note");
    let source = "= Query MOC\n\n[mneme-query, relation=items]\n----\nitems(Id, Label) :- mneme_entity(Id, _, Label).\n----\n";
    {
        let mut controller = vault.open_note(doc_id).expect("open note");
        controller.set_draft(source).expect("draft");
        controller.save_draft().expect("save");
    }

    let mut state = State::new(Config {
        workspace: temp.path().to_path_buf(),
        scope,
        document: Some(doc_id),
        is_folder: false,
        settings: None,
    });
    state.work.dispatch = LoadDispatch::Background;
    state.datalog_queries.clear();
    state.preview_source.clear();

    // Refreshing preview in Background mode must NOT evaluate synchronously on
    // the UI thread; it arms the ~200 ms debounce timer instead.
    state.refresh_preview();
    assert!(
        state.datalog_queries.is_empty(),
        "background refresh_preview must not run Datalog synchronously on UI thread"
    );
    assert!(state.datalog_preview.is_waiting());
    assert!(!state.datalog_preview.in_flight);
    let serial_1 = state.datalog_preview.serial;

    // First tick records start instant; tick before debounce window must not fire.
    let t0 = std::time::Instant::now();
    let _ = update(&mut state, Message::DatalogQueryTick(t0));
    assert!(state.datalog_preview.is_waiting());
    assert!(!state.datalog_preview.in_flight);
    let _ = update(
        &mut state,
        Message::DatalogQueryTick(t0 + std::time::Duration::from_millis(100)),
    );
    assert!(state.datalog_preview.is_waiting());
    assert!(!state.datalog_preview.in_flight);

    // Tick after DATALOG_QUERY_DEBOUNCE dispatches the background task.
    let _ = update(
        &mut state,
        Message::DatalogQueryTick(t0 + DATALOG_QUERY_DEBOUNCE),
    );
    assert!(!state.datalog_preview.is_waiting());
    assert!(state.datalog_preview.in_flight);

    // Simulate a newer edit bumping preview serial before serial_1 completes.
    state.preview_source.clear();
    state.refresh_preview();
    let serial_2 = state.datalog_preview.serial;
    assert!(serial_2 > serial_1);

    let key = state
        .preview
        .iter()
        .find_map(|block| match block {
            mneme_desktop::preview::Block::Query { key, .. } => Some(key.clone()),
            mneme_desktop::preview::Block::Heading { .. }
            | mneme_desktop::preview::Block::Paragraph(_)
            | mneme_desktop::preview::Block::List { .. }
            | mneme_desktop::preview::Block::Code { .. }
            | mneme_desktop::preview::Block::Math { .. }
            | mneme_desktop::preview::Block::Diagram { .. }
            | mneme_desktop::preview::Block::Footnotes { .. }
            | mneme_desktop::preview::Block::Fallback { .. }
            | mneme_desktop::preview::Block::Quote(_)
            | mneme_desktop::preview::Block::Admonition { .. }
            | mneme_desktop::preview::Block::Image { .. }
            | mneme_desktop::preview::Block::Rule
            | mneme_desktop::preview::Block::Embed { .. }
            | mneme_desktop::preview::Block::View { .. }
            | mneme_desktop::preview::Block::Table { .. } => None,
        })
        .expect("query block key");

    let stale_outcome = mneme_doc::datalog::QueryOutcome {
        relation: "stale_rel".to_owned(),
        layout: mneme_doc::datalog::QueryLayout::Table,
        status: mneme_datalog::ExecutionStatus::Complete,
        columns: vec!["Id".to_owned()],
        rows: Vec::new(),
        truncated: false,
        exhaustive: true,
        absence_established: true,
        work: 1,
        diagnostic: None,
        revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
    };
    let mut stale_map = std::collections::BTreeMap::new();
    stale_map.insert(key.clone(), stale_outcome);

    // Delivering stale serial_1 must be dropped.
    let _ = update(
        &mut state,
        Message::DatalogQueriesLoaded {
            note_id: doc_id,
            serial: serial_1,
            result: Delivery::new(stale_map.clone()),
        },
    );
    assert!(
        state.datalog_queries.is_empty(),
        "stale serial result must be dropped"
    );

    // Delivering wrong note_id with current serial_2 must also be dropped.
    let other_note = mneme_core::RecordId::from_bytes([0xee; 16]);
    let _ = update(
        &mut state,
        Message::DatalogQueriesLoaded {
            note_id: other_note,
            serial: serial_2,
            result: Delivery::new(stale_map),
        },
    );
    assert!(
        state.datalog_queries.is_empty(),
        "result for another note_id must be dropped"
    );

    // Delivering matching (doc_id, serial_2) applies the fresh outcome.
    let fresh_outcome = mneme_doc::datalog::QueryOutcome {
        relation: "items".to_owned(),
        layout: mneme_doc::datalog::QueryLayout::Table,
        status: mneme_datalog::ExecutionStatus::Complete,
        columns: vec!["Id".to_owned(), "Label".to_owned()],
        rows: Vec::new(),
        truncated: false,
        exhaustive: true,
        absence_established: true,
        work: 42,
        diagnostic: None,
        revision: mneme_core::WorkspaceRevisionId::from_bytes([2; 16]),
    };
    let mut fresh_map = std::collections::BTreeMap::new();
    fresh_map.insert(key.clone(), fresh_outcome);
    let _ = update(
        &mut state,
        Message::DatalogQueriesLoaded {
            note_id: doc_id,
            serial: serial_2,
            result: Delivery::new(fresh_map),
        },
    );
    let applied = state
        .datalog_queries
        .get(&key)
        .expect("matching serial applied");
    assert_eq!(applied.relation, "items");
    assert_eq!(applied.work, 42);
    assert!(!state.datalog_preview.in_flight);
}

#[test]
fn inline_datalog_rendering_is_honest_on_non_exhaustive_or_truncated_empty_results() {
    let rev = mneme_core::WorkspaceRevisionId::from_bytes([0xab; 16]);
    let make_outcome =
        |status, truncated, exhaustive, absence_established| mneme_doc::datalog::QueryOutcome {
            relation: "links".to_owned(),
            layout: mneme_doc::datalog::QueryLayout::Table,
            status,
            columns: vec!["A".to_owned(), "B".to_owned()],
            rows: Vec::new(),
            truncated,
            exhaustive,
            absence_established,
            work: 12_345,
            diagnostic: None,
            revision: rev,
        };

    let complete = make_outcome(mneme_datalog::ExecutionStatus::Complete, false, true, true);
    assert_eq!(
        views::datalog_empty_rows_message(&complete),
        "No matching rows."
    );
    let complete_pills: Vec<&str> = views::datalog_status_pills(&complete)
        .into_iter()
        .map(|(label, _)| label)
        .collect();
    assert!(complete_pills.contains(&"Complete"));
    assert!(complete_pills.contains(&"Absence established"));

    let truncated_empty = make_outcome(mneme_datalog::ExecutionStatus::Complete, true, true, true);
    let truncated_msg = views::datalog_empty_rows_message(&truncated_empty);
    assert_ne!(truncated_msg, "No matching rows.");
    assert!(truncated_msg.contains("absence not established"));
    let truncated_pills: Vec<&str> = views::datalog_status_pills(&truncated_empty)
        .into_iter()
        .map(|(label, _)| label)
        .collect();
    assert!(truncated_pills.contains(&"Truncated"));

    let partial_empty = make_outcome(mneme_datalog::ExecutionStatus::Partial, false, false, false);
    let partial_msg = views::datalog_empty_rows_message(&partial_empty);
    assert_ne!(partial_msg, "No matching rows.");
    assert!(partial_msg.contains("incomplete/non-exhaustive"));
    let partial_pills: Vec<&str> = views::datalog_status_pills(&partial_empty)
        .into_iter()
        .map(|(label, _)| label)
        .collect();
    assert!(partial_pills.contains(&"Partial / Non-exhaustive"));
    assert!(partial_pills.contains(&"Absence not established"));

    let no_absence = make_outcome(mneme_datalog::ExecutionStatus::Complete, false, true, false);
    assert_ne!(
        views::datalog_empty_rows_message(&no_absence),
        "No matching rows."
    );

    let meta = views::datalog_metadata_line(&partial_empty);
    assert!(meta.contains("rev "));
    assert!(meta.contains("work 12345"));
    assert!(meta.contains("exhaustive: no"));
    assert!(meta.contains("truncated: no"));
    assert!(meta.contains("absence established: no"));

    // Headless render of an AsciiDoc preview showing the honest non-exhaustive block.
    let (temp, _) = demo_state();
    let scope = parse_scope("project:cedar").expect("scope");
    let vault = mneme_desktop::notes::Vault::open(temp.path(), "ui-test", scope.clone());
    let doc_id = vault
        .create_note("Honest Query", mneme_notes::Format::AsciiDoc)
        .expect("create asciidoc note");
    let source = "= Honest Query\n\n[mneme-query, relation=links]\n----\nlinks(A, B) :- mneme_entity(A, _, B).\n----\n";
    {
        let mut controller = vault.open_note(doc_id).expect("open");
        controller.set_draft(source).expect("draft");
        controller.save_draft().expect("save");
    }
    let mut state = State::new(Config {
        workspace: temp.path().to_path_buf(),
        scope,
        document: Some(doc_id),
        is_folder: false,
        settings: None,
    });
    let key = state
        .preview
        .iter()
        .find_map(|block| {
            let mneme_desktop::preview::Block::Query { key, .. } = block else {
                return None;
            };
            Some(key)
        })
        .cloned()
        .expect("query key");
    state.datalog_queries.insert(key, partial_empty);

    let mut surface = iced_widgets::headless::HeadlessSurface::new(960, 640, iced::Color::BLACK)
        .expect("headless surface");
    let capture = surface.render::<()>(view(&state).map(|_| ()), &iced::Theme::Dark);
    assert!(capture.rgba().iter().any(|byte| *byte != 0));
}

#[test]
fn cluster_explorer_independent_serials_allow_interleaved_node_inspect_during_load_and_commit() {
    let (temp, mut state) = demo_state();
    let scope = parse_scope("project:cedar").expect("scope");
    let mut ws = mneme_store::Workspace::open(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let base = ws.current_revision().expect("rev");
    let paper_a = mneme_core::RecordId::from_bytes([0x61; 16]);
    let paper_b = mneme_core::RecordId::from_bytes([0x62; 16]);
    let rel_proposed = mneme_core::RecordId::from_bytes([0x64; 16]);
    let make_entity = |record_id, rev_byte, label: &str| mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id,
        revision_id: mneme_core::RevisionId::from_bytes([rev_byte; 16]),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol("paper"),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string(label),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::symbol_dictionary([]),
            ),
        ]),
    };
    let mut prop_props = std::collections::BTreeMap::new();
    prop_props.insert(
        mneme_core::Value::symbol("status"),
        mneme_core::Value::symbol("proposed"),
    );
    let rel_draft = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Relation,
        record_id: rel_proposed,
        revision_id: mneme_core::RevisionId::from_bytes([0x65; 16]),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("relation-type"),
                mneme_core::Value::symbol("lexically_similar"),
            ),
            (
                mneme_core::Symbol::from("from"),
                mneme_core::Reference::local(paper_a, mneme_core::RecordKind::Entity).to_value(),
            ),
            (
                mneme_core::Symbol::from("to"),
                mneme_core::Reference::local(paper_b, mneme_core::RecordKind::Entity).to_value(),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary(prop_props),
            ),
        ]),
    };
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "ui-test".to_owned(),
        scope: scope.clone(),
        idempotency_key: "cluster-serial-race-test".to_owned(),
        records: vec![
            make_entity(paper_a, 0x61, "Paper Alpha"),
            make_entity(paper_b, 0x62, "Paper Beta"),
            rel_draft,
        ],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .expect("commit");
    drop(ws);

    // Load initial graph synchronously so we have real fixtures, then switch to Background.
    let _ = update(&mut state, Message::Cluster(cluster::Action::Open));
    let initial_graph = state.cluster.graph.clone().expect("initial graph");
    let vault = state.vault.clone().expect("vault");
    let node_insp = vault
        .inspect_cluster_node(&initial_graph, paper_a)
        .expect("node inspector");
    let edge_insp = vault
        .inspect_cluster_edge(&initial_graph, rel_proposed)
        .expect("edge inspector");

    state.work.dispatch = LoadDispatch::Background;

    // 1) Start a background Reload; interleave SelectNode + NodeInspected before Loaded arrives.
    let _ = update(&mut state, Message::Cluster(cluster::Action::Reload));
    assert!(state.cluster.graph_loading);
    let reload_serial = state.cluster.graph_serial;

    let _ = update(
        &mut state,
        Message::Cluster(cluster::Action::SelectNode(paper_a)),
    );
    let inspect_serial = state.cluster.inspect_serial;
    assert_eq!(
        state.cluster.graph_serial, reload_serial,
        "selecting a node must not bump graph_serial"
    );
    let _ = update(
        &mut state,
        Message::Cluster(cluster::Action::NodeInspected(
            inspect_serial,
            Delivery::new(Ok(node_insp.clone())),
        )),
    );
    assert!(state.cluster.node_inspector.is_some());

    // Loaded must NOT be dropped despite interleaved NodeInspected!
    let _ = update(
        &mut state,
        Message::Cluster(cluster::Action::Loaded(
            reload_serial,
            Delivery::new(Ok(initial_graph.clone())),
        )),
    );
    assert!(
        !state.cluster.graph_loading,
        "graph_loading must clear when Loaded completes after interleaved NodeInspected"
    );

    // 2) Select proposed edge and start a background AcceptEdge commit.
    let _ = update(
        &mut state,
        Message::Cluster(cluster::Action::SelectEdge(rel_proposed)),
    );
    let edge_serial = state.cluster.inspect_serial;
    let _ = update(
        &mut state,
        Message::Cluster(cluster::Action::EdgeInspected(
            edge_serial,
            Delivery::new(Ok(edge_insp)),
        )),
    );
    let _ = update(&mut state, Message::Cluster(cluster::Action::AcceptEdge));
    assert!(state.cluster.commit_in_flight);
    let commit_serial = state.cluster.commit_serial;

    // Repeated Accept/Reject while commit_in_flight must be ignored.
    let _ = update(&mut state, Message::Cluster(cluster::Action::AcceptEdge));
    let _ = update(&mut state, Message::Cluster(cluster::Action::RejectEdge));
    assert_eq!(
        state.cluster.commit_serial, commit_serial,
        "duplicate commit must not start while commit_in_flight"
    );

    // Headless render on Dark theme while commit_in_flight (Accept/Reject disabled).
    let mut surface = iced_widgets::headless::HeadlessSurface::new(1080, 720, iced::Color::BLACK)
        .expect("headless surface");
    let capture = surface.render::<()>(views::graph_pane(&state).map(|_| ()), &iced::Theme::Dark);
    assert!(capture.rgba().iter().any(|byte| *byte != 0));

    // Interleave SelectNode + NodeInspected while commit is in flight.
    let _ = update(
        &mut state,
        Message::Cluster(cluster::Action::SelectNode(paper_a)),
    );
    let mid_inspect_serial = state.cluster.inspect_serial;
    let _ = update(
        &mut state,
        Message::Cluster(cluster::Action::NodeInspected(
            mid_inspect_serial,
            Delivery::new(Ok(node_insp)),
        )),
    );
    assert_eq!(
        state.cluster.commit_serial, commit_serial,
        "node inspection must not bump commit_serial"
    );

    // Deliver DecisionCommitted -> must clear commit_in_flight and trigger post-commit reload!
    let pre_commit_graph_serial = state.cluster.graph_serial;
    let fake_outcome = mneme_desktop::model::cluster::review::EdgeDecisionOutcome {
        revision: mneme_core::WorkspaceRevisionId::from_bytes([0x99; 16]),
        generation: 1,
        status_message: "accepted proposed edge".to_owned(),
    };
    let _ = update(
        &mut state,
        Message::Cluster(cluster::Action::DecisionCommitted(
            commit_serial,
            Delivery::new(Ok(fake_outcome)),
        )),
    );
    assert!(
        !state.cluster.commit_in_flight,
        "commit_in_flight must clear even after interleaved NodeInspected"
    );
    assert!(
        state.cluster.graph_loading,
        "post-commit reload must be dispatched"
    );
    assert!(state.cluster.graph_serial > pre_commit_graph_serial);

    let post_reload_serial = state.cluster.graph_serial;
    let _ = update(
        &mut state,
        Message::Cluster(cluster::Action::Loaded(
            post_reload_serial,
            Delivery::new(Ok(initial_graph)),
        )),
    );
    assert!(!state.cluster.graph_loading);
}

#[test]
fn cluster_explorer_debounces_filter_text_and_uses_distinct_focus_id() {
    let (temp, mut state) = demo_state();
    let scope = parse_scope("project:cedar").expect("scope");
    let mut ws = mneme_store::Workspace::open(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let base = ws.current_revision().expect("rev");
    let paper_a = mneme_core::RecordId::from_bytes([0x71; 16]);
    let paper_b = mneme_core::RecordId::from_bytes([0x72; 16]);
    let make_entity = |record_id, rev_byte, label: &str| mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id,
        revision_id: mneme_core::RevisionId::from_bytes([rev_byte; 16]),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol("paper"),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string(label),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::symbol_dictionary([]),
            ),
        ]),
    };
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "ui-test".to_owned(),
        scope: scope.clone(),
        idempotency_key: "cluster-debounce-test".to_owned(),
        records: vec![
            make_entity(paper_a, 0x71, "Alpha Routing"),
            make_entity(paper_b, 0x72, "Beta Compression"),
        ],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .expect("commit");
    drop(ws);

    let _ = update(&mut state, Message::Cluster(cluster::Action::Open));
    let initial_serial = state.cluster.graph_serial;
    assert_eq!(state.cluster.graph.as_ref().expect("graph").nodes.len(), 2);

    // Typing filter text must NOT immediately scan SQLite.
    let _ = update(
        &mut state,
        Message::Cluster(cluster::Action::FilterText("Alp".to_owned())),
    );
    assert_eq!(state.cluster.graph_serial, initial_serial);
    assert!(state.cluster.is_filter_waiting());

    let t0 = std::time::Instant::now();
    let _ = update(
        &mut state,
        Message::Cluster(cluster::Action::FilterTick(t0)),
    );
    assert_eq!(state.cluster.graph_serial, initial_serial);
    let _ = update(
        &mut state,
        Message::Cluster(cluster::Action::FilterTick(
            t0 + std::time::Duration::from_millis(100),
        )),
    );
    assert_eq!(state.cluster.graph_serial, initial_serial);

    // Another keystroke resets the debounce timer.
    let _ = update(
        &mut state,
        Message::Cluster(cluster::Action::FilterText("Alpha".to_owned())),
    );
    let t1 = t0 + std::time::Duration::from_millis(200);
    let _ = update(
        &mut state,
        Message::Cluster(cluster::Action::FilterTick(t1)),
    );
    assert_eq!(
        state.cluster.graph_serial, initial_serial,
        "resetting filter text must wait for a fresh debounce window"
    );

    // After FILTER_DEBOUNCE elapses, the filtered graph reloads.
    let _ = update(
        &mut state,
        Message::Cluster(cluster::Action::FilterTick(t1 + cluster::FILTER_DEBOUNCE)),
    );
    assert!(state.cluster.graph_serial > initial_serial);
    assert!(!state.cluster.is_filter_waiting());
    let filtered = state.cluster.graph.as_ref().expect("filtered graph");
    assert_eq!(filtered.nodes.len(), 1);
    assert_eq!(filtered.nodes[0].label, "Alpha Routing");

    // Distinct FOCUS_CLUSTER_FILTER widget ID never collides with FOCUS_GRAPH_FILTER.
    assert_ne!(FOCUS_CLUSTER_FILTER, FOCUS_GRAPH_FILTER);
    assert_eq!(FocusTarget::ClusterFilter.id(), FOCUS_CLUSTER_FILTER);
    assert_eq!(FocusTarget::GraphFilter.id(), FOCUS_GRAPH_FILTER);

    state.context_tab = ContextTab::Engine;
    let targets = available_focus_targets(&state);
    assert!(targets.contains(&FocusTarget::ClusterFilter));
    let _ = update(&mut state, Message::Focus(FocusTarget::GraphFilter));
    assert_eq!(state.focus_target, Some(FocusTarget::ClusterFilter));
}

#[test]
fn cluster_explorer_proposals_mode_keyboard_edge_stepping_and_legend() {
    let (temp, mut state) = demo_state();
    let scope = parse_scope("project:cedar").expect("scope");
    let mut ws = mneme_store::Workspace::open(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let base = ws.current_revision().expect("rev");
    let paper_a = mneme_core::RecordId::from_bytes([0x81; 16]);
    let paper_b = mneme_core::RecordId::from_bytes([0x82; 16]);
    let paper_c = mneme_core::RecordId::from_bytes([0x83; 16]);
    let rel_prop_1 = mneme_core::RecordId::from_bytes([0x84; 16]);
    let rel_prop_2 = mneme_core::RecordId::from_bytes([0x85; 16]);
    let make_entity = |record_id, rev_byte, label: &str| mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id,
        revision_id: mneme_core::RevisionId::from_bytes([rev_byte; 16]),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol("paper"),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string(label),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::symbol_dictionary([]),
            ),
        ]),
    };
    let make_proposed_rel = |record_id, rev_byte, from, to| {
        let mut props = std::collections::BTreeMap::new();
        props.insert(
            mneme_core::Value::symbol("status"),
            mneme_core::Value::symbol("proposed"),
        );
        mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Relation,
            record_id,
            revision_id: mneme_core::RevisionId::from_bytes([rev_byte; 16]),
            predecessor: None,
            scope: scope.clone(),
            payload: mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("relation-type"),
                    mneme_core::Value::symbol("lexically_similar"),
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
    };
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "ui-test".to_owned(),
        scope: scope.clone(),
        idempotency_key: "cluster-keyboard-proposals-test".to_owned(),
        records: vec![
            make_entity(paper_a, 0x81, "Paper One"),
            make_entity(paper_b, 0x82, "Paper Two"),
            make_entity(paper_c, 0x83, "Paper Three"),
            make_proposed_rel(rel_prop_1, 0x84, paper_a, paper_b),
            make_proposed_rel(rel_prop_2, 0x85, paper_b, paper_c),
        ],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .expect("commit");
    drop(ws);

    let alt_key = |ch: &str| {
        Message::Keyboard(iced::keyboard::Event::KeyPressed {
            key: iced::keyboard::Key::Character(ch.into()),
            modified_key: iced::keyboard::Key::Character(ch.into()),
            physical_key: iced::keyboard::key::Physical::Unidentified(
                iced::keyboard::key::NativeCode::Unidentified,
            ),
            location: iced::keyboard::Location::Standard,
            modifiers: iced::keyboard::Modifiers::ALT,
            text: None,
            repeat: false,
        })
    };

    // Open Cluster Explorer via Alt+9 and switch to Proposals mode.
    let _ = update(&mut state, alt_key("9"));
    assert_eq!(
        state.navigation.link_graph,
        Some(navigation::GraphScope::Cluster)
    );
    let _ = update(
        &mut state,
        Message::Cluster(cluster::Action::SetMode(
            mneme_desktop::model::cluster::surface::ExplorerMode::Proposals,
        )),
    );

    // Alt+J steps directly onto a proposed CanvasTarget::Edge and opens edge_inspector.
    let _ = update(&mut state, alt_key("j"));
    let first_edge = match state.cluster.selection {
        Some(mneme_desktop::notes::cluster::CanvasTarget::Edge(id)) => Some(id),
        _ => None,
    }
    .expect("expected CanvasTarget::Edge in Proposals mode");
    assert!(state.cluster.edge_inspector.is_some());

    // Second Alt+J steps to the other proposed edge; Alt+K steps back.
    let _ = update(&mut state, alt_key("j"));
    let second_edge = match state.cluster.selection {
        Some(mneme_desktop::notes::cluster::CanvasTarget::Edge(id)) => Some(id),
        _ => None,
    }
    .expect("expected second CanvasTarget::Edge");
    assert_ne!(first_edge, second_edge);
    let _ = update(&mut state, alt_key("k"));
    assert_eq!(
        state.cluster.selection,
        Some(mneme_desktop::notes::cluster::CanvasTarget::Edge(
            first_edge
        ))
    );

    // Keyboard-only Alt+A (with claim_inspector == None) accepts the selected proposed edge!
    assert!(state.claim_inspector.is_none());
    let _ = update(&mut state, alt_key("a"));
    let updated_graph = state.cluster.graph.as_ref().expect("reloaded graph");
    assert!(
        !updated_graph
            .edges
            .iter()
            .any(|edge| edge.canonical == first_edge
                && edge.status == mneme_desktop::model::cluster::EdgeEpistemicStatus::Proposed),
        "Alt+A must accept and clear the proposed edge from the Proposals view"
    );

    // Shortcut legend documents Alt+9, Alt+J, Alt+K, Alt+A, Alt+R.
    let legend = navigation::chords::shortcut_legend(&state);
    assert!(legend.contains("Alt+9"), "legend missing Alt+9: {legend}");
    assert!(legend.contains("Alt+J"), "legend missing Alt+J: {legend}");
    assert!(legend.contains("Alt+K"), "legend missing Alt+K: {legend}");
    assert!(legend.contains("Alt+A"), "legend missing Alt+A: {legend}");
    assert!(legend.contains("Alt+R"), "legend missing Alt+R: {legend}");
}
