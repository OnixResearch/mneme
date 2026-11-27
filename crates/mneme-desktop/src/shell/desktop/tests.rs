//! Unit tests of the desktop shell: update handlers, background work and
//! headless rendering.
#![allow(clippy::expect_used)]

use super::*;

mod cancel;
mod canvas;
mod hover;
mod ink;
mod keystrokes;
mod pages;
mod pieces;
mod preferences;
mod reach;
mod workers;

#[test]
fn table_panel_renders_bounded_rows_and_computed_cells() {
    let scope = parse_scope("project:cedar").expect("scope");
    let row_id = mneme_core::RecordId::from_bytes([7; 16]);
    let page = mneme_desktop::model::TablePage {
        metadata: mneme_desktop::model::ViewMetadata {
            revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            generation: 2,
            scope,
            schema_version: 1,
            rule_version: "none".to_owned(),
            index_version: "direct-workspace".to_owned(),
        },
        columns: vec![
            mneme_desktop::model::TableColumn {
                id: "property:owner".to_owned(),
                label: "owner".to_owned(),
                kind: mneme_desktop::model::TableColumnKind::AuthoredProperty,
            },
            mneme_desktop::model::TableColumn {
                id: "computed:bound-documents".to_owned(),
                label: "Bound documents".to_owned(),
                kind: mneme_desktop::model::TableColumnKind::BoundDocuments,
            },
        ],
        rows: vec![mneme_desktop::model::TableRow {
            projection: mneme_desktop::model::ProjectionId("component.7".to_owned()),
            canonical: row_id,
            label: "Cedar".to_owned(),
            cells: vec![
                mneme_desktop::model::TableCell {
                    column: "property:owner".to_owned(),
                    display: "alice".to_owned(),
                    typed: Some(mneme_core::Value::string("alice")),
                    mapping: Some(mneme_desktop::model::TableCellMapping {
                        entity: row_id,
                        property: "owner".to_owned(),
                    }),
                    explanation: None,
                },
                mneme_desktop::model::TableCell {
                    column: "computed:bound-documents".to_owned(),
                    display: "1".to_owned(),
                    typed: Some(mneme_core::Value::integer(1)),
                    mapping: None,
                    explanation: Some("computed from document bindings".to_owned()),
                },
            ],
        }],
        total_matching: 1,
        offset: 0,
        limit: 10,
        ordering: mneme_desktop::model::OrderingCoverage::LoadedPage,
    };
    let state = State {
        table: Some(page),
        table_filter: "alice".to_owned(),
        table_sort: Some(mneme_desktop::model::TableSort {
            column: "property:owner".to_owned(),
            descending: false,
        }),
        table_selection: Some((row_id, "property:owner".to_owned())),
        table_value: "alice".to_owned(),
        table_message: "authored cell selected".to_owned(),
        message: "ready".to_owned(),
        ..State::initial()
    };
    let mut surface = iced_widgets::headless::HeadlessSurface::new(900, 500, iced::Color::WHITE)
        .expect("headless surface");
    let capture = surface.render::<()>(
        views::engine::table_section(&state).map(|_| ()),
        &iced::Theme::Light,
    );
    assert_eq!(capture.width(), 900);
    assert_eq!(capture.height(), 500);
    assert!(capture.rgba().iter().any(|byte| *byte != 255));
    assert!(!capture.blake3().is_empty());
}

#[test]
fn graph_panel_renders_nodes_edges_and_coverage() {
    let scope = parse_scope("project:cedar").expect("scope");
    let root = mneme_core::RecordId::from_bytes([7; 16]);
    let beta = mneme_core::RecordId::from_bytes([8; 16]);
    let relation = mneme_core::RecordId::from_bytes([9; 16]);
    let metadata = mneme_desktop::model::ViewMetadata {
        revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
        generation: 2,
        scope: scope.clone(),
        schema_version: 1,
        rule_version: "none".to_owned(),
        index_version: "direct-workspace".to_owned(),
    };
    let graph = mneme_desktop::model::GraphPage {
        metadata,
        nodes: vec![
            mneme_desktop::model::GraphNode {
                projection: mneme_desktop::model::ProjectionId("component.7".to_owned()),
                canonical: root,
                label: "Cedar".to_owned(),
                depth: 0,
                properties: Vec::new(),
                documents: vec![mneme_core::RecordId::from_bytes([0x30; 16])],
                assertions: Vec::new(),
                evidence: Vec::new(),
            },
            mneme_desktop::model::GraphNode {
                projection: mneme_desktop::model::ProjectionId("component.8".to_owned()),
                canonical: beta,
                label: "Beta".to_owned(),
                depth: 1,
                properties: Vec::new(),
                documents: Vec::new(),
                assertions: Vec::new(),
                evidence: Vec::new(),
            },
        ],
        edges: vec![mneme_desktop::model::GraphEdge {
            projection: mneme_desktop::model::ProjectionId("edge.9".to_owned()),
            canonical: relation,
            from: root,
            to: beta,
            provenance: mneme_desktop::model::GraphEdgeProvenance {
                relation,
                revision: mneme_core::RevisionId::from_bytes([9; 16]),
                recorded: mneme_core::RecordedTime::new(mneme_core::Timestamp::from_nanos(9), 9),
                scope,
                relation_type: "depends-on".to_owned(),
                properties: mneme_core::Value::symbol_dictionary([(
                    mneme_core::Symbol::from("weight"),
                    mneme_core::Value::integer(1),
                )]),
                explanation: "canonical relation provenance".to_owned(),
            },
        }],
        max_nodes: 2,
        max_edges: 4,
        max_depth: 2,
        coverage: mneme_desktop::model::GraphCoverage {
            node_limit_reached: true,
            edge_limit_reached: false,
            depth_limit_reached: false,
            ignored_non_entity_relations: 0,
        },
    };
    let state = State {
        graph: Some(graph),
        graph_selection: Some(GraphSelection::Edge(relation)),
        graph_message: "edge selected".to_owned(),
        message: "ready".to_owned(),
        ..State::initial()
    };
    let mut surface = iced_widgets::headless::HeadlessSurface::new(900, 600, iced::Color::WHITE)
        .expect("headless surface");
    let capture = surface.render::<()>(
        views::engine::graph_section(&state).map(|_| ()),
        &iced::Theme::Light,
    );
    assert_eq!(capture.width(), 900);
    assert_eq!(capture.height(), 600);
    assert!(capture.rgba().iter().any(|byte| *byte != 255));
    assert!(!capture.blake3().is_empty());
}

#[test]
fn inspector_panel_renders_times_status_and_corroboration() {
    let scope = parse_scope("project:cedar").expect("scope");
    let metadata = mneme_desktop::model::ViewMetadata {
        revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
        generation: 2,
        scope: scope.clone(),
        schema_version: 1,
        rule_version: "none".to_owned(),
        index_version: "direct-workspace".to_owned(),
    };
    let assertion = mneme_memory::AssertionView::parse(mneme_core::fixtures::proposed_assertion())
        .expect("assertion");
    let explanation = mneme_memory::Explanation {
        assertion,
        workspace_revision: metadata.revision,
        decisions: Vec::new(),
        evidence: Vec::new(),
        derivations: Vec::new(),
        minimal_supports: Vec::new(),
        corroboration: mneme_memory::Corroboration {
            roots: std::collections::BTreeSet::new(),
            independent_supports: 0,
            shared_ancestry: false,
            opinion: mneme_memory::Opinion::vacuous(),
        },
        argumentation: mneme_memory::ArgumentationVerdict::unchallenged(),
        opinion: mneme_memory::Opinion::vacuous(),
        truncated: false,
        visited_nodes: 1,
        inaccessible_decisions: 0,
    };
    let state = State {
        claim_inspector: Some(mneme_desktop::model::ClaimInspector::Available {
            metadata,
            explanation: Box::new(explanation),
            evidence: Vec::new(),
            ancestry_roots: Vec::new(),
        }),
        message: "ready".to_owned(),
        ..State::initial()
    };
    let mut surface = iced_widgets::headless::HeadlessSurface::new(900, 500, iced::Color::WHITE)
        .expect("headless surface");
    let capture = surface.render::<()>(
        views::engine::inspector_section(&state).map(|_| ()),
        &iced::Theme::Light,
    );
    assert_eq!(capture.width(), 900);
    assert_eq!(capture.height(), 500);
    assert!(capture.rgba().iter().any(|byte| *byte != 255));
    assert!(!capture.blake3().is_empty());
}

#[test]
fn checkpoint_panel_renders_uncertain_attempts_without_execution() {
    let scope = parse_scope("project:cedar").expect("scope");
    let checkpoint = mneme_core::RecordId::from_bytes([0x70; 16]);
    let attempt = mneme_core::RecordId::from_bytes([0x71; 16]);
    let metadata = mneme_desktop::model::ViewMetadata {
        revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
        generation: 2,
        scope: scope.clone(),
        schema_version: 1,
        rule_version: "none".to_owned(),
        index_version: "direct-workspace".to_owned(),
    };
    let inspection = mneme_desktop::model::CheckpointInspection {
        metadata,
        checkpoint,
        goal: "resume external task".to_owned(),
        state: "paused".to_owned(),
        note: Some("read-only".to_owned()),
        checkpoint_revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
        current_revision: mneme_core::WorkspaceRevisionId::from_bytes([2; 16]),
        revision_changed: true,
        planned: Vec::new(),
        attempts: vec![mneme_desktop::model::CheckpointEpisode {
            record: attempt,
            episode_type: "attempt".to_owned(),
            actor: "ui-test".to_owned(),
            occurred: mneme_core::ValidTime::since(mneme_core::Timestamp::from_nanos(20)),
            recorded: mneme_core::RecordedTime::new(mneme_core::Timestamp::from_nanos(21), 21),
            summary: "attempted external step".to_owned(),
            source: None,
            related: Vec::new(),
            verified: false,
        }],
        observations: Vec::new(),
        outcomes: Vec::new(),
        other: Vec::new(),
        verified_outcomes: Vec::new(),
        unresolved_attempts: vec![attempt],
    };
    let state = State {
        checkpoints: vec![mneme_desktop::model::CheckpointSummary {
            checkpoint,
            goal: "resume external task".to_owned(),
            state: "paused".to_owned(),
        }],
        checkpoint: Some(inspection),
        message: "ready".to_owned(),
        ..State::initial()
    };
    let mut surface = iced_widgets::headless::HeadlessSurface::new(900, 600, iced::Color::WHITE)
        .expect("headless surface");
    let capture = surface.render::<()>(
        views::engine::checkpoint_section(&state).map(|_| ()),
        &iced::Theme::Light,
    );
    assert_eq!(capture.width(), 900);
    assert_eq!(capture.height(), 600);
    assert!(capture.rgba().iter().any(|byte| *byte != 255));
    assert!(!capture.blake3().is_empty());
}

#[test]
fn recall_panel_renders_timeout_and_coverage_separately() {
    let scope = parse_scope("project:cedar").expect("scope");
    let revision = mneme_core::WorkspaceRevisionId::from_bytes([1; 16]);
    let response = mneme_recall::Response {
        context: mneme_recall::Context {
            schema_version: 1,
            scope,
            requested_revision: revision,
            served_revision: revision,
            current_revision: revision,
            stale: false,
            eligibility_generation: 1,
            temporal: mneme_recall::TemporalMode::Current,
            at: mneme_core::Timestamp::from_nanos(0),
            index_versions: std::collections::BTreeMap::new(),
            fusion_policy: "synthetic".to_owned(),
        },
        status: mneme_recall::Execution::Timeout,
        modes: Vec::new(),
        candidates: Vec::new(),
        exhaustive: false,
        absence_established: false,
        truncated: true,
        // The fixture never runs the engine: nothing was returned, and the
        // one limit it reports as spent is the time budget the timeout
        // ended on.
        budget: mneme_recall::BudgetUse {
            items_used: 0,
            items_allowed: 8,
            text_bytes_used: 0,
            text_bytes_allowed: 4096,
            excerpt_bytes_used: 0,
            excerpt_bytes_allowed: 1024,
            elapsed_ms_used: 500,
            elapsed_ms_allowed: 500,
            work_used: 0,
            work_allowed: 20_000_000,
        },
        omissions: Vec::new(),
        reason: Some("synthetic timeout".to_owned()),
        boundary: mneme_recall::DataBoundary::default(),
    };
    let mut session = mneme_desktop::model::RecallSession::new();
    let (query_id, _) = session.begin("timeout query");
    assert!(session.finish(query_id, "timeout query", Ok(response)));
    let state = State {
        recall: session,
        recall_query: "timeout query".to_owned(),
        message: "ready".to_owned(),
        ..State::initial()
    };
    let mut surface = iced_widgets::headless::HeadlessSurface::new(900, 500, iced::Color::WHITE)
        .expect("headless surface");
    let capture = surface.render::<()>(
        views::engine::recall_section(&state).map(|_| ()),
        &iced::Theme::Light,
    );
    assert_eq!(capture.width(), 900);
    assert_eq!(capture.height(), 500);
    assert!(capture.rgba().iter().any(|byte| *byte != 255));
    assert!(!capture.blake3().is_empty());
}

fn key_event(
    key: iced::keyboard::Key,
    modifiers: iced::keyboard::Modifiers,
) -> iced::keyboard::Event {
    iced::keyboard::Event::KeyPressed {
        key: key.clone(),
        modified_key: key,
        physical_key: iced::keyboard::key::Physical::Code(iced::keyboard::key::Code::KeyS),
        location: iced::keyboard::Location::Standard,
        modifiers,
        text: None,
        repeat: false,
    }
}

#[test]
fn keyboard_shortcuts_cover_focus_save_recall_and_return() {
    assert!(matches!(
        navigation::chords::shortcut_for(&key_event(
            iced::keyboard::Key::Character("s".into()),
            iced::keyboard::Modifiers::CTRL
        )),
        Some(Message::Save)
    ));
    assert!(matches!(
        navigation::chords::shortcut_for(&key_event(
            iced::keyboard::Key::Character("d".into()),
            iced::keyboard::Modifiers::CTRL | iced::keyboard::Modifiers::ALT
        )),
        Some(Message::Navigation(navigation::Action::OpenToday))
    ));
    assert!(matches!(
        navigation::chords::shortcut_for(&key_event(
            iced::keyboard::Key::Character("2".into()),
            iced::keyboard::Modifiers::CTRL
        )),
        Some(Message::Focus(FocusTarget::PropertyName))
    ));
    assert!(matches!(
        navigation::chords::shortcut_for(&key_event(
            iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter),
            iced::keyboard::Modifiers::CTRL
        )),
        Some(Message::RunRecall)
    ));
    assert!(matches!(
        navigation::chords::shortcut_for(&key_event(
            iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowLeft),
            iced::keyboard::Modifiers::ALT
        )),
        Some(Message::ReturnToResult)
    ));
    assert!(matches!(
        navigation::chords::shortcut_for(&key_event(
            iced::keyboard::Key::Character("j".into()),
            iced::keyboard::Modifiers::ALT
        )),
        Some(Message::GraphNextNode)
    ));
    assert!(matches!(
        navigation::chords::shortcut_for(&key_event(
            iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter),
            iced::keyboard::Modifiers::ALT
        )),
        Some(Message::InspectSelectedResult)
    ));
    assert!(matches!(
        navigation::chords::shortcut_for(&key_event(
            iced::keyboard::Key::Character("a".into()),
            iced::keyboard::Modifiers::ALT
        )),
        Some(Message::AcceptProposal)
    ));
    assert!(
        navigation::chords::shortcut_for(&key_event(
            iced::keyboard::Key::Character("x".into()),
            iced::keyboard::Modifiers::NONE
        ))
        .is_none()
    );
}

#[test]
fn return_to_result_clears_evidence_and_sets_focus_target() {
    let scope = parse_scope("project:cedar").expect("scope");
    let metadata = mneme_desktop::model::ViewMetadata {
        revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
        generation: 1,
        scope,
        schema_version: 1,
        rule_version: "none".to_owned(),
        index_version: "direct-workspace".to_owned(),
    };
    let inspector = |metadata: mneme_desktop::model::ViewMetadata| {
        mneme_desktop::model::ClaimInspector::Unavailable {
            metadata,
            target: mneme_core::RecordId::from_bytes([0x71; 16]),
            reason: "unavailable".to_owned(),
        }
    };
    let closed = "inspector closed; the originating graph selection is still shown";

    // The return target is rendered by the current tab, so focus moves to
    // it and the status names it.
    let mut present = State {
        focus_return: Some(FocusTarget::NoteFilter),
        claim_inspector: Some(inspector(metadata.clone())),
        message: "ready".to_owned(),
        ..State::initial()
    };
    let _ = update(&mut present, Message::ReturnToResult);
    assert!(present.claim_inspector.is_none());
    assert_eq!(present.claim_message, closed);
    assert_eq!(present.focus_status, "focus: note filter");

    // The graph filter is not rendered outside the Engine tab, so the
    // status names the retained graph selection instead of a missing input.
    let mut absent = State {
        focus_return: Some(FocusTarget::GraphFilter),
        claim_inspector: Some(inspector(metadata)),
        message: "ready".to_owned(),
        ..State::initial()
    };
    let _ = update(&mut absent, Message::ReturnToResult);
    assert!(absent.claim_inspector.is_none());
    assert_eq!(absent.claim_message, closed);
    assert_eq!(absent.focus_status, "focus: graph node selection");
}

pub(super) fn demo_state() -> (tempfile::TempDir, State) {
    let temp = tempfile::tempdir().expect("temp");
    mneme_store::Workspace::create(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let vault = mneme_desktop::notes::Vault::open(
        temp.path(),
        "ui-test",
        parse_scope("project:cedar").expect("scope"),
    );
    vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    vault
        .create_note("Beta", mneme_notes::Format::AsciiDoc)
        .expect("beta");
    let state = State::new(Config {
        workspace: temp.path().to_path_buf(),
        scope: parse_scope("project:cedar").expect("scope"),
        document: None,
        is_folder: false,
        settings: None,
    });
    (temp, state)
}

fn template_daily_state() -> (tempfile::TempDir, State) {
    let temp = tempfile::tempdir().expect("temp");
    mneme_store::Workspace::create(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let scope = parse_scope("project:cedar").expect("scope");
    let vault = mneme_desktop::notes::Vault::open(temp.path(), "ui-test", scope.clone());
    vault
        .create_note_at_path(
            "Daily",
            "templates/Daily.md",
            mneme_notes::Format::Markdown,
            "---\ntags: [daily]\n---\n# {{date}}\n\n{{title}} at {{time}} {{unknown}}\n",
        )
        .expect("daily template");
    let document = vault
        .create_note_at_path(
            "Source",
            "source.md",
            mneme_notes::Format::Markdown,
            "# Source\n\nEnd.\n",
        )
        .expect("source note");
    let state = State::new(Config {
        workspace: temp.path().to_path_buf(),
        scope,
        document: Some(document),
        is_folder: false,
        settings: None,
    });
    (temp, state)
}

#[test]
fn opening_today_twice_creates_one_template_filled_daily_note() {
    let (_temp, mut state) = template_daily_state();
    let local = mneme_desktop::notes::daily::now().expect("system local time");
    let path = state
        .daily_settings
        .date_path(local.date_time.date)
        .expect("daily path");
    navigate(&mut state, navigation::Action::OpenToday);
    let first = opened(&state).expect("daily note");
    let index = state.vault.as_ref().expect("vault").index().expect("index");
    let source = index.source(first).expect("daily source");
    assert_eq!(index.at_path(&path).map(|note| note.document), Some(first));
    assert!(source.starts_with("---\ntags: [daily]\n---\n"));
    assert!(source.contains(&local.date_time.date_text()));
    assert!(source.contains("at "));
    assert!(source.contains("{{unknown}}"));
    assert!(
        state
            .message
            .contains("unknown template variables left as written")
    );
    navigate(&mut state, navigation::Action::OpenToday);
    assert_eq!(opened(&state), Some(first));
    let again = state.vault.as_ref().expect("vault").index().expect("index");
    assert_eq!(again.at_path(&path).map(|note| note.document), Some(first));
}

#[test]
fn daily_previous_and_next_skip_missing_dates() {
    let (_temp, mut state) = template_daily_state();
    let today = mneme_desktop::notes::daily::now()
        .expect("system local time")
        .date_time
        .date;
    let settings = state.daily_settings.clone();
    let vault = state.vault.as_ref().expect("vault");
    let earlier_date = today.add_days(-3).expect("earlier date");
    let later_date = today.add_days(4).expect("later date");
    let earlier_path = settings.date_path(earlier_date).expect("earlier path");
    let later_path = settings.date_path(later_date).expect("later path");
    let earlier = vault
        .create_note_at_path(
            &earlier_date.iso(),
            &earlier_path,
            mneme_notes::Format::Markdown,
            "earlier\n",
        )
        .expect("earlier daily note");
    let later = vault
        .create_note_at_path(
            &later_date.iso(),
            &later_path,
            mneme_notes::Format::Markdown,
            "later\n",
        )
        .expect("later daily note");
    navigate(&mut state, navigation::Action::OpenToday);
    let current = opened(&state).expect("today");
    navigate(&mut state, navigation::Action::PreviousDay);
    assert_eq!(opened(&state), Some(earlier));
    navigate(&mut state, navigation::Action::NextDay);
    assert_eq!(opened(&state), Some(current));
    navigate(&mut state, navigation::Action::NextDay);
    assert_eq!(opened(&state), Some(later));
}

#[test]
fn utc_fallback_is_reported_only_once_per_window() {
    let (_temp, mut state) = demo_state();
    assert!(navigation::should_report_utc_fallback(&mut state, true));
    assert!(!navigation::should_report_utc_fallback(&mut state, true));
    assert!(!navigation::should_report_utc_fallback(&mut state, false));
}

#[test]
fn palette_creates_a_note_from_a_template_with_front_matter() {
    let (_temp, mut state) = template_daily_state();
    navigate(&mut state, navigation::Action::OpenPalette);
    navigate(
        &mut state,
        navigation::Action::Query("New note from template".to_owned()),
    );
    navigate(&mut state, navigation::Action::Choose(None));
    assert_eq!(
        state.navigation.picker.as_ref().map(|picker| picker.kind),
        Some(navigation::PickerKind::TemplateForNew)
    );
    navigate(&mut state, navigation::Action::Query("Daily".to_owned()));
    navigate(&mut state, navigation::Action::Choose(None));
    assert_eq!(
        state.navigation.picker.as_ref().map(|picker| picker.kind),
        Some(navigation::PickerKind::TemplateTitle)
    );
    navigate(
        &mut state,
        navigation::Action::Query("Friday note".to_owned()),
    );
    navigate(&mut state, navigation::Action::Choose(None));
    let document = opened(&state).expect("new note");
    let index = state.vault.as_ref().expect("vault").index().expect("index");
    let note = index.note(document).expect("note summary");
    let source = index.source(document).expect("note source");
    assert_eq!(note.path, "friday-note.md");
    assert!(source.starts_with("---\ntags: [daily]\n---\n"));
    assert!(source.contains("Friday note at "));
    assert!(source.contains("{{unknown}}"));
    assert!(
        state
            .message
            .contains("unknown template variables left as written")
    );
}

#[test]
fn rendered_and_source_template_insertion_are_one_undoable_body_edit() {
    let (_temp, mut state) = template_daily_state();
    let original = state.editor.text();
    edit_part(&mut state, 0);
    navigate(&mut state, navigation::Action::InsertTemplate);
    navigate(&mut state, navigation::Action::Query("Daily".to_owned()));
    navigate(&mut state, navigation::Action::Choose(None));
    let rendered = state.editor.text();
    assert!(rendered.find("# Source").expect("source") < rendered.find("# 20").expect("inserted"));
    assert!(rendered.find("# 20").expect("inserted") < rendered.find("End.").expect("end"));
    assert!(!rendered.contains("tags: [daily]"));
    assert!(
        state
            .message
            .contains("unknown template variables left as written")
    );
    let _ = update(&mut state, Message::Editor(editing::EditorMessage::Undo));
    assert_eq!(state.editor.text(), original);

    let _ = update(&mut state, Message::ToggleSource);
    state.editor.move_to(iced::widget::text_editor::Cursor {
        position: iced::widget::text_editor::Position { line: 2, column: 0 },
        selection: None,
    });
    navigate(&mut state, navigation::Action::InsertTemplate);
    navigate(&mut state, navigation::Action::Query("Daily".to_owned()));
    navigate(&mut state, navigation::Action::Choose(None));
    let source = state.editor.text();
    assert!(source.find("# 20").expect("inserted") < source.find("End.").expect("end"));
    assert!(!source.contains("tags: [daily]"));
    let _ = update(&mut state, Message::Editor(editing::EditorMessage::Undo));
    assert_eq!(state.editor.text(), original);
}

#[test]
fn daily_settings_edit_in_the_palette_persist_per_vault() {
    let workspace = tempfile::tempdir().expect("workspace directory");
    let config = tempfile::tempdir().expect("configuration directory");
    mneme_store::Workspace::create(
        workspace.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let scope = parse_scope("project:cedar").expect("scope");
    let config = Config {
        workspace: workspace.path().to_path_buf(),
        scope: scope.clone(),
        document: None,
        is_folder: false,
        settings: Some(config.path().to_path_buf()),
    };
    let mut state = State::new(config.clone());
    navigate(
        &mut state,
        navigation::Action::SetDailyFolder(String::new()),
    );
    navigate(
        &mut state,
        navigation::Action::Query("journal/notes/".to_owned()),
    );
    navigate(&mut state, navigation::Action::Choose(None));
    navigate(
        &mut state,
        navigation::Action::SetDailyDateFormat(String::new()),
    );
    navigate(
        &mut state,
        navigation::Action::Query("YYYY/MM/DD".to_owned()),
    );
    navigate(&mut state, navigation::Action::Choose(None));
    assert_eq!(state.daily_settings.folder, "journal/notes");
    assert_eq!(state.daily_settings.date_format, "YYYY/MM/DD");
    let reopened = State::new(config);
    assert_eq!(reopened.daily_settings, state.daily_settings);
    assert_eq!(scope, parse_scope("project:cedar").expect("scope"));
}

#[test]
fn image_import_appends_to_edits_made_in_flight_without_saving_the_note() {
    let (_temp, mut state) = demo_state();
    let document = state
        .controller
        .as_ref()
        .expect("open note")
        .state()
        .document;
    let scope = state
        .controller
        .as_ref()
        .expect("open note")
        .state()
        .scope
        .clone();
    let base = state
        .controller
        .as_ref()
        .expect("open note")
        .state()
        .revision;
    let committed_source = state
        .controller
        .as_ref()
        .expect("open note")
        .state()
        .source
        .clone();
    let instruction = commands::CommandInstruction::ImageImport {
        images: vec![commands::ImageSource {
            origin: commands::ImageOrigin::File(std::path::PathBuf::from("unused.png")),
            caption: "captured ] caption".to_owned(),
        }],
        scope,
        base,
        key: "image-import-test".to_owned(),
    };
    state.work.command.instruction = Some(instruction.clone());
    state.work.command.generation = 4;
    state.work.command.edit_mark = state.edit_sequence;
    let _ = update(
        &mut state,
        Message::Edit(iced::widget::text_editor::Action::Move(
            iced::widget::text_editor::Motion::DocumentEnd,
        )),
    );
    let _ = update(
        &mut state,
        Message::Edit(iced::widget::text_editor::Action::Edit(
            iced::widget::text_editor::Edit::Insert('x'),
        )),
    );
    let pin = mneme_doc::SourcePin {
        source: mneme_core::RecordId::from_bytes([0x31; 16]),
        revision: mneme_core::RevisionId::from_bytes([0x42; 16]),
    };
    let imported = mneme_doc::images::Imported {
        pin,
        digest: mneme_core::ContentDigest::of_source_bytes(b"image bytes"),
        media_type: "image/png",
        width: 1,
        height: 1,
        workspace_revision: base,
    };
    let result = commands::CommandResult {
        generation: 4,
        subject: Some(document),
        label: "importing the image",
        outcome: Ok(commands::CommandOutcome::ImagesImported {
            imported: vec![imported],
            failure: None,
        }),
    };
    let _ = commands::apply_command(&mut state, result);
    let current = state.editor.text();
    assert!(current.contains('x'));
    assert!(current.contains(&mneme_doc::images::target(pin)));
    assert_eq!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .draft_source(),
        current
    );
    assert_eq!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .source,
        committed_source
    );
    assert!(state.preview.iter().any(|block| matches!(
        block,
        mneme_desktop::preview::Block::Image {
            pin: Some(parsed),
            caption,
            ..
        } if *parsed == pin && caption == "captured ] caption"
    )));
}

fn pixel_image() -> mneme_doc::images::Decoded {
    mneme_doc::images::Decoded {
        media_type: "image/png",
        width: 1,
        height: 1,
        rgba: vec![230, 20, 10, 255],
    }
}

fn image_read_result(
    document: mneme_core::RecordId,
    scope: mneme_core::ScopeId,
    eligibility_generation: u64,
    read_generation: u64,
    target: String,
) -> reads::ReadResult {
    reads::ReadResult {
        kind: reads::ReadKind::Images,
        generation: read_generation,
        outcome: reads::ReadOutcome::Images(reads::ImageReadOutcome {
            document: Some(document),
            scope: Some(scope),
            eligibility_generation: Some(eligibility_generation),
            observed_generation: Some(eligibility_generation),
            images: vec![(target, Ok(pixel_image()))],
        }),
    }
}

#[test]
fn superseded_or_mis_scoped_image_deliveries_never_create_handles() {
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    let document = state
        .controller
        .as_ref()
        .expect("open note")
        .state()
        .document;
    let scope = state
        .controller
        .as_ref()
        .expect("open note")
        .state()
        .scope
        .clone();
    let eligibility_generation = state
        .controller
        .as_ref()
        .expect("open note")
        .state()
        .generation;
    let first_pin = mneme_doc::SourcePin {
        source: mneme_core::RecordId::from_bytes([0x41; 16]),
        revision: mneme_core::RevisionId::from_bytes([0x51; 16]),
    };
    let first_target = mneme_doc::images::target(first_pin);
    state.preview = vec![mneme_desktop::preview::Block::Image {
        target: first_target.clone(),
        pin: Some(first_pin),
        caption: "first".to_owned(),
    }];
    let _first_task = reads::begin_images(&mut state);
    let first_generation = state.work.reads.generation(reads::ReadKind::Images);

    let second_pin = mneme_doc::SourcePin {
        source: mneme_core::RecordId::from_bytes([0x42; 16]),
        revision: mneme_core::RevisionId::from_bytes([0x52; 16]),
    };
    let second_target = mneme_doc::images::target(second_pin);
    state.preview = vec![mneme_desktop::preview::Block::Image {
        target: second_target.clone(),
        pin: Some(second_pin),
        caption: "second".to_owned(),
    }];
    let _second_task = reads::begin_images(&mut state);
    let second_generation = state.work.reads.generation(reads::ReadKind::Images);
    assert!(second_generation > first_generation);

    let stale = image_read_result(
        document,
        scope.clone(),
        eligibility_generation,
        first_generation,
        first_target.clone(),
    );
    let _ = update(
        &mut state,
        Message::ReadFinished {
            result: Delivery::new(stale),
        },
    );
    assert!(!state.attachments.cache.contains_key(&first_target));
    assert!(matches!(
        state.attachments.cache.get(&second_target),
        Some(PreviewImage::Loading)
    ));

    let wrong_scope = parse_scope("project:other").expect("other scope");
    let mis_scoped = image_read_result(
        document,
        wrong_scope,
        eligibility_generation,
        second_generation,
        second_target.clone(),
    );
    let _ = update(
        &mut state,
        Message::ReadFinished {
            result: Delivery::new(mis_scoped),
        },
    );
    assert!(matches!(
        state.attachments.cache.get(&second_target),
        Some(PreviewImage::Unavailable)
    ));
}

#[test]
fn native_preview_renders_decoded_rgba_through_iced_image_widget() {
    let pin = mneme_doc::SourcePin {
        source: mneme_core::RecordId::from_bytes([0x61; 16]),
        revision: mneme_core::RevisionId::from_bytes([0x71; 16]),
    };
    let target = mneme_doc::images::target(pin);
    let state = State {
        preview: vec![mneme_desktop::preview::Block::Image {
            target: target.clone(),
            pin: Some(pin),
            caption: "sample".to_owned(),
        }],
        preview_parts: vec![mneme_desktop::preview::Part {
            lines: 0..1,
            blocks: 0..1,
            is_hidden: false,
        }],
        attachments: Attachments {
            cache: std::collections::BTreeMap::from([(
                target,
                PreviewImage::Ready {
                    handle: iced::widget::image::Handle::from_rgba(1, 1, vec![230, 20, 10, 255]),
                    rgba_bytes: 4,
                },
            )]),
            ..Attachments::default()
        },
        ..State::initial()
    };
    let mut surface = iced_widgets::headless::HeadlessSurface::new(320, 360, iced::Color::WHITE)
        .expect("headless surface");
    let capture = surface.render::<()>(
        views::rendered_parts(&state).map(|_| ()),
        &iced::Theme::Light,
    );
    assert!(
        capture
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| { pixel[0] > 180 && pixel[0] > pixel[1].saturating_mul(3) })
    );
}

#[test]
fn creating_a_note_opens_it() {
    let (_temp, mut state) = demo_state();
    assert_eq!(state.notes.len(), 2);
    assert_eq!(
        state.controller.as_ref().expect("controller").state().title,
        "Alpha"
    );
    state.new_note_title = "Reading list".to_owned();
    let _ = update(&mut state, Message::CreateNote);
    assert_eq!(state.notes.len(), 3);
    assert!(state.notes.iter().any(|note| note.title == "Reading list"));
    let controller = state.controller.as_ref().expect("controller");
    assert_eq!(controller.state().title, "Reading list");
    assert!(state.editor.text().contains("= Reading list"));
    assert!(!state.preview_limited);
    assert!(!state.preview.is_empty());
}

#[test]
fn empty_and_duplicate_titles_are_refused() {
    let (_temp, mut state) = demo_state();
    let _ = update(&mut state, Message::CreateNote);
    assert_eq!(state.notes.len(), 2);
    assert!(state.message.contains("title is required"));
    state.new_note_title = "Alpha".to_owned();
    let _ = update(&mut state, Message::CreateNote);
    assert_eq!(state.notes.len(), 2);
    assert!(state.message.contains("already exists"));
}

#[test]
fn save_conflict_keeps_the_draft_and_rendered_preview() {
    let (_temp, mut state) = demo_state();
    let alpha = state
        .notes
        .iter()
        .find(|note| note.title == "Alpha")
        .expect("alpha note")
        .document;
    let _ = update(&mut state, Message::OpenNote(alpha));
    let external = state.vault.clone().expect("vault");
    let mut controller = external.open_note(alpha).expect("external controller");
    controller
        .set_draft("= Alpha\n\nexternal revision\n")
        .expect("external draft");
    controller.save_draft().expect("external save");

    state.editor = iced::widget::text_editor::Content::with_text("= Alpha\n\nlocal words\n");
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Alpha\n\nlocal words\n")
        .expect("local draft");
    state.refresh_preview();
    let _ = update(&mut state, Message::Save);

    assert!(state.message.contains("conflict"));
    assert!(state.editor.text().contains("local words"));
    assert!(!state.preview.is_empty());
    let canonical = external.open_note(alpha).expect("canonical");
    assert!(canonical.state().source.contains("external revision"));
}

#[test]
fn preview_link_opens_the_resolved_note() {
    let (_temp, mut state) = demo_state();
    let beta = state
        .notes
        .iter()
        .find(|note| note.title == "Beta")
        .expect("beta note")
        .document;
    let alpha = state
        .notes
        .iter()
        .find(|note| note.title == "Alpha")
        .expect("alpha note")
        .document;
    let _ = update(&mut state, Message::OpenNote(beta));
    state.editor = iced::widget::text_editor::Content::with_text("= Beta\n\nSee [[Alpha]].\n");
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Beta\n\nSee [[Alpha]].\n")
        .expect("draft");
    state.refresh_preview();
    let _ = update(&mut state, Message::Save);
    assert!(state.links.is_some());
    let _ = update(&mut state, Message::OpenLink("Alpha".to_owned()));
    assert_eq!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .document,
        alpha
    );
}

#[test]
fn unsaved_draft_link_still_opens_a_committed_note() {
    let (_temp, mut state) = demo_state();
    let beta = state
        .notes
        .iter()
        .find(|note| note.title == "Beta")
        .expect("beta note")
        .document;
    let alpha = state
        .notes
        .iter()
        .find(|note| note.title == "Alpha")
        .expect("alpha note")
        .document;
    let _ = update(&mut state, Message::OpenNote(beta));
    state.editor = iced::widget::text_editor::Content::with_text("= Beta\n\nDraft [[Alpha]].\n");
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Beta\n\nDraft [[Alpha]].\n")
        .expect("draft");
    state.refresh_preview();
    assert!(state.links.as_ref().expect("links").outgoing.is_empty());
    let _ = update(&mut state, Message::OpenLink("Alpha".to_owned()));
    assert_eq!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .document,
        alpha
    );
}

fn commit_source_through_updates(state: &mut State, document: mneme_core::RecordId, source: &str) {
    let _ = update(state, Message::OpenNote(document));
    state.editor = iced::widget::text_editor::Content::with_text(source);
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft(source)
        .expect("draft");
    state.refresh_preview();
    let _ = update(state, Message::Save);
}

#[test]
fn alias_links_open_the_owner_and_appear_as_backlinks() {
    let (_temp, mut state) = demo_state();
    let alpha = note_document(&state, "Alpha");
    let beta = note_document(&state, "Beta");
    commit_source_through_updates(&mut state, alpha, "= Alpha\n:aliases: Garden Alias\n\n");
    commit_source_through_updates(&mut state, beta, "= Beta\n\nSee [[garden alias]].\n");
    let _ = update(&mut state, Message::OpenLink("Garden Alias".to_owned()));
    assert_eq!(
        opened(&state),
        Some(alpha),
        "the alias link opens its note through the shell update"
    );
    let backlinks: Vec<&str> = state
        .links
        .as_ref()
        .expect("links")
        .backlinks
        .iter()
        .map(|note| note.title.as_str())
        .collect();
    assert_eq!(backlinks, vec!["Beta"]);
}

#[test]
fn linking_a_mention_commits_one_link_and_refreshes_backlinks() {
    let (_temp, mut state) = demo_state();
    let alpha = note_document(&state, "Alpha");
    let beta = note_document(&state, "Beta");
    commit_source_through_updates(&mut state, beta, "= Beta\n\nAlpha appears here.\n");
    let _ = update(&mut state, Message::OpenNote(alpha));
    let occurrence = state
        .links
        .as_ref()
        .expect("links")
        .mentions
        .occurrences
        .first()
        .cloned()
        .expect("listed mention");
    let before = state.index.as_ref().expect("index").key().revision;
    let vault = state.vault.clone().expect("vault");
    let _ = update(
        &mut state,
        Message::LinkMention {
            target: alpha,
            occurrence,
        },
    );
    if state.work.command.instruction.is_some() {
        deliver_command(&mut state, Some(alpha));
    }
    let read_generation = state.work.reads.generation(reads::ReadKind::Notes);
    deliver_read(&mut state, reads::ReadKind::Notes, read_generation, None);
    assert_ne!(
        state
            .index
            .as_ref()
            .expect("refreshed index")
            .key()
            .revision,
        before
    );
    assert_eq!(
        vault.open_note(beta).expect("source note").state().source,
        "= Beta\n\n[[Alpha]] appears here.\n"
    );
    assert!(
        state
            .links
            .as_ref()
            .expect("refreshed links")
            .backlinks
            .iter()
            .any(|note| note.document == beta)
    );
}

#[test]
fn linking_a_mention_is_refused_when_its_source_has_a_draft() {
    let (_temp, mut state) = demo_state();
    let alpha = note_document(&state, "Alpha");
    let beta = note_document(&state, "Beta");
    let committed = "= Beta\n\nAlpha appears here.\n";
    commit_source_through_updates(&mut state, beta, committed);
    let _ = update(&mut state, Message::OpenNote(alpha));
    let occurrence = state
        .links
        .as_ref()
        .expect("links")
        .mentions
        .occurrences
        .first()
        .cloned()
        .expect("listed mention");
    let vault = state.vault.clone().expect("vault");
    let mut source = vault.open_note(beta).expect("source note");
    let draft = "= Beta\n\nAlpha is in an unsaved draft.\n";
    source.set_draft(draft).expect("persisted draft");
    let _ = update(
        &mut state,
        Message::LinkMention {
            target: alpha,
            occurrence,
        },
    );
    assert!(
        state.message.contains("unsaved changes"),
        "{}",
        state.message
    );
    let reopened = vault.open_note(beta).expect("reopened source");
    assert_eq!(reopened.state().source, committed);
    assert!(
        reopened
            .available_drafts()
            .expect("draft inventory")
            .candidates
            .iter()
            .any(|candidate| candidate.draft.source == draft)
    );
    assert_eq!(
        vault.index().expect("unchanged index").source(beta),
        Some(committed)
    );
    assert_eq!(source.draft_source(), draft);
    assert!(source.state().draft.is_some());
}

#[test]
fn notes_window_renders_sidebar_editor_and_context() {
    let (_temp, state) = demo_state();
    // DesktopAudit-8: render the real shell and require content in every
    // pane, not merely a non-empty surface.
    let render =
        mneme_desktop::design::render_shell(SHELL_RENDER_WIDTH, SHELL_RENDER_HEIGHT, || {
            view(&state)
        })
        .expect("shell render");
    for region in [
        mneme_desktop::design::ShellRegion::Header,
        mneme_desktop::design::ShellRegion::Sidebar,
        mneme_desktop::design::ShellRegion::Main,
        mneme_desktop::design::ShellRegion::Context,
    ] {
        assert!(
            render.dark_ink.get(region) >= mneme_desktop::design::SHELL_MIN_REGION_INK,
            "{} pane rendered no content",
            region.label()
        );
        assert!(
            render.light_ink.get(region) >= mneme_desktop::design::SHELL_MIN_REGION_INK,
            "{} pane rendered no content in the light theme",
            region.label()
        );
    }
    assert_ne!(render.dark_digest, render.light_digest);
}

#[test]
fn notes_window_renders_in_both_themes() {
    let (_temp, state) = demo_state();
    let dark = mneme_desktop::design::render_shell(SHELL_RENDER_WIDTH, SHELL_RENDER_HEIGHT, || {
        view(&state)
    })
    .expect("shell render");
    let mut light_state_theme = state;
    light_state_theme.dark = false;
    let light =
        mneme_desktop::design::render_shell(SHELL_RENDER_WIDTH, SHELL_RENDER_HEIGHT, || {
            view(&light_state_theme)
        })
        .expect("light shell render");
    assert_ne!(dark.dark_digest, light.dark_digest);
    assert_ne!(dark.light_digest, light.light_digest);
    const {
        assert!(
            mneme_desktop::design::SHELL_MIN_REGION_INK > 0,
            "the ink floor must be a real bound"
        );
    }
}

#[test]
fn theme_toggle_preserves_note_draft_and_projection() {
    let (_temp, mut state) = demo_state();
    let alpha = state
        .notes
        .iter()
        .find(|note| note.title == "Alpha")
        .expect("alpha")
        .document;
    let _ = update(&mut state, Message::OpenNote(alpha));
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Alpha\n\nunsaved theme draft\n")
        .expect("draft");
    state.editor =
        iced::widget::text_editor::Content::with_text("= Alpha\n\nunsaved theme draft\n");
    state.refresh_preview();
    let before = state
        .controller
        .as_ref()
        .expect("controller")
        .state()
        .clone();
    let _ = update(&mut state, Message::ToggleTheme);
    assert!(!state.dark);
    let after = state.controller.as_ref().expect("controller").state();
    assert_eq!(after.document, before.document);
    assert_eq!(after.revision, before.revision);
    assert_eq!(after.draft, before.draft);
    assert_eq!(state.editor.text(), "= Alpha\n\nunsaved theme draft\n");
    let _ = update(&mut state, Message::ToggleTheme);
    assert!(state.dark);
}

#[test]
fn rename_updates_title_path_and_identity() {
    let (_temp, mut state) = demo_state();
    let alpha = state
        .notes
        .iter()
        .find(|note| note.title == "Alpha")
        .expect("alpha")
        .document;
    let _ = update(&mut state, Message::OpenNote(alpha));
    state.rename_title = "Renamed Alpha".to_owned();
    state.rename_path = "notes/renamed-alpha.adoc".to_owned();
    let _ = update(&mut state, Message::RenameNote);
    let controller = state.controller.as_ref().expect("controller");
    assert_eq!(controller.state().document, alpha);
    assert_eq!(controller.state().title, "Renamed Alpha");
    assert_eq!(controller.state().path, "notes/renamed-alpha.adoc");
    let note = state
        .notes
        .iter()
        .find(|note| note.document == alpha)
        .expect("renamed note");
    assert_eq!(note.path, "notes/renamed-alpha.adoc");
    assert!(state.message.contains("renamed"));
}

#[test]
fn rename_or_archive_with_a_draft_is_refused() {
    let (_temp, mut state) = demo_state();
    let alpha = state
        .notes
        .iter()
        .find(|note| note.title == "Alpha")
        .expect("alpha")
        .document;
    let _ = update(&mut state, Message::OpenNote(alpha));
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Alpha\n\nunsaved\n")
        .expect("draft");
    state.refresh_preview();
    state.rename_title = "Renamed".to_owned();
    let _ = update(&mut state, Message::RenameNote);
    assert!(state.settings_message.contains("Save or discard"));
    let _ = update(&mut state, Message::ArchiveNote);
    assert!(state.settings_message.contains("Save or discard"));
    let note = state
        .notes
        .iter()
        .find(|note| note.document == alpha)
        .expect("alpha note");
    assert_eq!(note.path, "alpha.adoc");
}

#[test]
fn archive_and_restore_move_the_note_path() {
    let (_temp, mut state) = demo_state();
    let alpha = state
        .notes
        .iter()
        .find(|note| note.title == "Alpha")
        .expect("alpha")
        .document;
    let _ = update(&mut state, Message::OpenNote(alpha));
    let _ = update(&mut state, Message::ArchiveNote);
    assert_eq!(
        state.controller.as_ref().expect("controller").state().path,
        "archive/alpha.adoc"
    );
    assert_eq!(state.archived_count, 1);
    assert!(!state.show_archived);
    let _ = update(&mut state, Message::ToggleArchived);
    assert!(state.show_archived);
    let _ = update(&mut state, Message::RestoreNote);
    assert_eq!(
        state.controller.as_ref().expect("controller").state().path,
        "alpha.adoc"
    );
    assert_eq!(state.archived_count, 0);
}

#[test]
fn content_search_opens_a_hit() {
    let (_temp, mut state) = demo_state();
    let alpha = state
        .notes
        .iter()
        .find(|note| note.title == "Alpha")
        .expect("alpha")
        .document;
    let beta = state
        .notes
        .iter()
        .find(|note| note.title == "Beta")
        .expect("beta")
        .document;
    let _ = update(&mut state, Message::OpenNote(alpha));
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Alpha\n\nthe quick brown fox\n")
        .expect("draft");
    state.refresh_preview();
    let _ = update(&mut state, Message::Save);
    let _ = update(&mut state, Message::OpenNote(beta));
    state.note_filter = "quick brown".to_owned();
    let _ = update(&mut state, Message::SearchNotes);
    let hit = {
        let search = state.search.as_ref().expect("search");
        assert_eq!(search.hits.len(), 1);
        assert_eq!(search.hits[0].note.document, alpha);
        assert_eq!(search.hits[0].lines[0].line, 3);
        (search.hits[0].note.document, search.hits[0].lines[0].line)
    };
    let _ = update(
        &mut state,
        Message::OpenSearchLine {
            document: hit.0,
            line: hit.1,
        },
    );
    assert_eq!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .document,
        alpha
    );
    assert_eq!(state.editor.cursor().position.line, 2);
}

#[test]
fn search_results_stay_while_their_notes_are_opened() {
    let (_temp, mut state) = demo_state();
    let beta = note_document(&state, "Beta");
    state.note_filter = "beta".to_owned();
    let _ = update(&mut state, Message::SearchNotes);
    let has_hits = |state: &State| {
        state
            .search
            .as_ref()
            .is_some_and(|search| search.hits.iter().any(|hit| hit.note.document == beta))
    };
    assert!(has_hits(&state), "the search must find Beta first");
    let _ = update(&mut state, Message::OpenNote(beta));
    assert_eq!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .document,
        beta
    );
    assert!(has_hits(&state), "opening a found note emptied the results");
}

#[test]
fn a_note_load_across_an_erasure_barrier_clears_search_results() {
    let (_temp, mut state) = demo_state();
    let beta = note_document(&state, "Beta");
    state.note_filter = "beta".to_owned();
    let _ = update(&mut state, Message::SearchNotes);
    assert!(state.search.is_some());
    let mut workspace = mneme_store::Workspace::open(
        state.vault.as_ref().expect("vault").root(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    workspace.advance_eligibility_barrier().expect("barrier");
    let _ = update(&mut state, Message::OpenNote(beta));
    assert!(state.search.is_none(), "snippets outlived the erasure");
    assert!(
        state.search_message.contains("cleared"),
        "{}",
        state.search_message
    );
}

#[test]
fn a_deleted_notes_snippets_are_cleared_when_the_next_note_loads() {
    let (_temp, mut state) = demo_state();
    let alpha = note_document(&state, "Alpha");
    let beta = note_document(&state, "Beta");
    let _ = update(&mut state, Message::OpenNote(alpha));
    navigate(&mut state, navigation::Action::ArmDelete);
    navigate(&mut state, navigation::Action::ConfirmDelete);
    state.note_filter = "beta".to_owned();
    let _ = update(&mut state, Message::SearchNotes);
    let shows_beta = |state: &State| {
        state
            .search
            .as_ref()
            .is_some_and(|search| search.hits.iter().any(|hit| hit.note.document == beta))
    };
    assert!(shows_beta(&state), "the search must find Beta first");
    // Deleting the last note leaves none open, so the next load cannot
    // compare generations with an open note.
    navigate(&mut state, navigation::Action::ArmDelete);
    navigate(&mut state, navigation::Action::ConfirmDelete);
    state.new_note_title = "Gamma".to_owned();
    let _ = update(&mut state, Message::CreateNote);
    assert!(state.controller.is_some(), "Gamma opened");
    assert!(
        !shows_beta(&state),
        "a deleted note's snippet outlived its erasure"
    );
}

fn parse(items: &[&str]) -> Result<Startup, String> {
    parse_arguments(items.iter().map(|item| (*item).to_owned()))
}

#[test]
fn arguments_refuse_a_flag_with_a_missing_value() {
    // DesktopAudit-12: `--workspace --help` used to start the GUI and
    // create a workspace named after the flag.
    let error = parse(&["--workspace", "--help"]).expect_err("missing value");
    assert!(error.contains("--workspace requires a value"), "{error}");
    let error = parse(&["--workspace", "--scope=user:default"]).expect_err("missing value");
    assert!(error.contains("requires a value"), "{error}");
    let error = parse(&["--workspace", ""]).expect_err("empty value");
    assert!(error.contains("requires a value"), "{error}");
    let error = parse(&["--workspace="]).expect_err("empty inline value");
    assert!(error.contains("requires a value"), "{error}");
    let error = parse(&["--workspace=--help"]).expect_err("flag as value");
    assert!(error.contains("requires a value"), "{error}");
    let error = parse(&["--render-shell"]).expect_err("missing render root");
    assert!(error.contains("--render-shell requires a value"), "{error}");
    let error = parse(&["--scope", "--document", "x"]).expect_err("missing scope");
    assert!(error.contains("--scope requires a value"), "{error}");
    let error = parse(&["--document"]).expect_err("missing document");
    assert!(error.contains("--document requires a value"), "{error}");
}

#[test]
fn arguments_accept_real_values_in_either_form() {
    let startup = parse(&["--workspace", "/tmp/ws", "--scope=project:cedar"]).expect("run");
    assert!(matches!(startup, Startup::Run(_)), "{startup:?}");
    if let Startup::Run(config) = startup {
        assert_eq!(config.workspace, std::path::PathBuf::from("/tmp/ws"));
        assert_eq!(config.scope.to_string(), "project:cedar");
        assert!(config.document.is_none());
        assert!(!config.is_folder);
    }
    let folder = parse(&["--folder", "/tmp/notes"]).expect("folder");
    if let Startup::Run(config) = folder {
        assert_eq!(config.workspace, std::path::PathBuf::from("/tmp/notes"));
        assert!(config.is_folder, "--folder opens the folder in place");
    } else {
        assert!(matches!(folder, Startup::Run(_)), "{folder:?}");
    }
    assert!(matches!(
        parse(&["--workspace=/tmp/ws"]).expect("run"),
        Startup::Run(_)
    ));
    assert!(matches!(parse(&["--help"]).expect("help"), Startup::Help));
    assert!(matches!(
        parse(&["--render-shell=/tmp/ws"]).expect("render"),
        Startup::RenderShell(_)
    ));
    assert!(matches!(parse(&[]).expect("defaults"), Startup::Run(_)));
}

#[test]
fn workspace_default_order_skips_empty_and_relative_values() {
    // DesktopAudit-13 / EvalSuitesAudit-16: the launcher's documented
    // order must ignore empty and relative environment values.
    let home = std::path::PathBuf::from("/home/u");
    let fallback = home.join(".local/share/mneme");
    assert_eq!(
        mneme_desktop::notes::workspace_path_for(
            None,
            Some(std::path::PathBuf::from("")),
            Some(home.clone())
        ),
        fallback
    );
    assert_eq!(
        mneme_desktop::notes::workspace_path_for(
            Some(std::path::PathBuf::from("")),
            Some(std::path::PathBuf::from("/var/data")),
            Some(home.clone())
        ),
        std::path::PathBuf::from("/var/data/mneme")
    );
    assert_eq!(
        mneme_desktop::notes::workspace_path_for(
            None,
            Some(std::path::PathBuf::from("relative/data")),
            Some(home.clone())
        ),
        fallback
    );
    assert_eq!(
        mneme_desktop::notes::workspace_path_for(None, None, Some(std::path::PathBuf::from(""))),
        std::path::PathBuf::from("./mneme")
    );
    assert_eq!(
        mneme_desktop::notes::workspace_path_for(
            Some(std::path::PathBuf::from("/explicit")),
            Some(std::path::PathBuf::from("/var/data")),
            Some(home)
        ),
        std::path::PathBuf::from("/explicit")
    );
}

#[test]
fn keyboard_shortcuts_cover_tabs_notes_commit_and_cancel() {
    assert!(matches!(
        navigation::chords::shortcut_for(&key_event(
            iced::keyboard::Key::Character("2".into()),
            iced::keyboard::Modifiers::ALT
        )),
        Some(Message::SetContextTab(ContextTab::Properties))
    ));
    assert!(matches!(
        navigation::chords::shortcut_for(&key_event(
            iced::keyboard::Key::Character("3".into()),
            iced::keyboard::Modifiers::ALT
        )),
        Some(Message::SetContextTab(ContextTab::Engine))
    ));
    assert!(matches!(
        navigation::chords::shortcut_for(&key_event(
            iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowDown),
            iced::keyboard::Modifiers::ALT
        )),
        Some(Message::NextNote(true))
    ));
    assert!(matches!(
        navigation::chords::shortcut_for(&key_event(
            iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowUp),
            iced::keyboard::Modifiers::ALT
        )),
        Some(Message::NextNote(false))
    ));
    assert!(matches!(
        navigation::chords::shortcut_for(&key_event(
            iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter),
            iced::keyboard::Modifiers::CTRL | iced::keyboard::Modifiers::SHIFT
        )),
        Some(Message::CommitForm)
    ));
    assert!(matches!(
        navigation::chords::shortcut_for(&key_event(
            iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
            iced::keyboard::Modifiers::NONE
        )),
        Some(Message::Escape)
    ));
    for (character, modifiers, change) in [
        ("=", iced::keyboard::Modifiers::CTRL, ZoomChange::In),
        (
            "+",
            iced::keyboard::Modifiers::CTRL | iced::keyboard::Modifiers::SHIFT,
            ZoomChange::In,
        ),
        ("-", iced::keyboard::Modifiers::CTRL, ZoomChange::Out),
        ("0", iced::keyboard::Modifiers::CTRL, ZoomChange::Reset),
    ] {
        assert!(
            matches!(
                navigation::chords::shortcut_for(&key_event(
                    iced::keyboard::Key::Character(character.into()),
                    modifiers
                )),
                Some(Message::Zoom(found)) if found == change
            ),
            "Ctrl+{character}"
        );
    }
}

#[test]
fn escape_without_an_inspector_reports_nothing_to_return_from() {
    let mut state = State::initial();
    let _ = update(&mut state, Message::Escape);
    assert_eq!(state.message, "nothing to return from");
    assert!(state.focus_status.is_empty());
    let _ = update(&mut state, Message::ReturnToResult);
    assert_eq!(state.message, "nothing to return from");
}

#[test]
fn focus_targets_only_name_controls_the_current_tab_renders() {
    let (_temp, mut state) = demo_state();
    // The default tab is Links: the Engine inputs are not rendered.
    let _ = update(&mut state, Message::Focus(FocusTarget::TableFilter));
    assert!(state.message.contains("not visible in this tab"));
    assert!(state.focus_status.is_empty());
    state.context_tab = ContextTab::Engine;
    let _ = update(&mut state, Message::Focus(FocusTarget::TableFilter));
    assert_eq!(state.focus_status, "focus: table filter");
    // The graph filter only exists once a graph page is loaded.
    state.graph = None;
    let _ = update(&mut state, Message::Focus(FocusTarget::GraphFilter));
    assert!(state.message.contains("not visible in this tab"));
    let _ = update(&mut state, Message::Focus(FocusTarget::Editor));
    assert!(state.message.contains("not visible in this tab"));
    // Ctrl+Tab names the control it actually focuses.
    state.context_tab = ContextTab::Links;
    let _ = update(&mut state, Message::FocusNext(true));
    assert_eq!(state.focus_status, "focus: source editor");
}

#[test]
fn proposal_shortcuts_need_a_visible_inspector() {
    let (_temp, mut state) = demo_state();
    let _ = update(
        &mut state,
        Message::Keyboard(key_event(
            iced::keyboard::Key::Character("a".into()),
            iced::keyboard::Modifiers::ALT,
        )),
    );
    assert!(state.proposal_message.contains("open a proposal"));
    assert!(!state.proposal_message.contains("decided"));
}

#[test]
fn cursor_moves_do_not_persist_a_draft() {
    // DesktopAudit-9: only editing actions may write a draft.
    let (_temp, mut state) = demo_state();
    let _ = update(
        &mut state,
        Message::Edit(iced::widget::text_editor::Action::Move(
            iced::widget::text_editor::Motion::Right,
        )),
    );
    assert!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .draft
            .is_none()
    );
    let _ = update(&mut state, Message::ArchiveNote);
    assert!(!state.settings_message.contains("Save or discard"));
    let _ = update(
        &mut state,
        Message::Edit(iced::widget::text_editor::Action::Select(
            iced::widget::text_editor::Motion::DocumentEnd,
        )),
    );
    assert!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .draft
            .is_none()
    );
}

#[test]
fn an_editing_action_persists_a_draft_and_reparses_once() {
    let (_temp, mut state) = demo_state();
    let parses = state.preview_parses;
    let _ = update(
        &mut state,
        Message::Edit(iced::widget::text_editor::Action::Edit(
            iced::widget::text_editor::Edit::Insert('x'),
        )),
    );
    assert!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .draft
            .is_some()
    );
    assert_eq!(state.preview_parses, parses + 1);
    // A second non-edit action must not re-parse the preview.
    let _ = update(
        &mut state,
        Message::Edit(iced::widget::text_editor::Action::Move(
            iced::widget::text_editor::Motion::Left,
        )),
    );
    assert_eq!(state.preview_parses, parses + 1);
    // A refresh that finds the same draft text reuses the cached blocks.
    state.refresh_preview();
    assert_eq!(state.preview_parses, parses + 1);
}

#[test]
fn background_refresh_preserves_editor_text_and_cursor() {
    // DesktopAudit-11: an external commit must not reset the editor.
    let (_temp, mut state) = demo_state();
    let _ = update(
        &mut state,
        Message::Edit(iced::widget::text_editor::Action::Move(
            iced::widget::text_editor::Motion::DocumentEnd,
        )),
    );
    let before = state.editor.cursor();
    let text_before = state.editor.text().to_owned();
    state
        .vault
        .clone()
        .expect("vault")
        .create_note("Gamma", mneme_notes::Format::AsciiDoc)
        .expect("external note");
    let _ = update(&mut state, Message::Revalidate);
    assert_eq!(state.editor.cursor(), before);
    assert_eq!(state.editor.text(), text_before);
}

#[test]
fn generation_change_invalidates_cached_content() {
    // DesktopAudit-1 / SnapshotCompleteness-12: a new erasure generation
    // must clear cached snippets and responses.
    let (_temp, mut state) = demo_state();
    let alpha = state
        .notes
        .iter()
        .find(|note| note.title == "Alpha")
        .expect("alpha")
        .document;
    let _ = update(&mut state, Message::OpenNote(alpha));
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Alpha\n\nsecret phrase\n")
        .expect("draft");
    let _ = update(&mut state, Message::Save);
    state.note_filter = "secret phrase".to_owned();
    let _ = update(&mut state, Message::SearchNotes);
    assert!(
        state
            .search
            .as_ref()
            .is_some_and(|search| !search.hits.is_empty()),
        "the search control case must find the snippet first"
    );
    let mut workspace = mneme_store::Workspace::open(
        state.vault.as_ref().expect("vault").root(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    workspace.advance_eligibility_barrier().expect("barrier");
    let _ = update(&mut state, Message::Revalidate);
    assert!(
        state.search.is_none(),
        "search snippets survived an erasure generation change"
    );
    assert!(state.search_message.contains("cleared"));
    assert!(state.recall_message.contains("cleared"));
    let generation = state
        .controller
        .as_ref()
        .expect("controller")
        .state()
        .generation;
    assert!(
        state
            .links
            .as_ref()
            .is_some_and(|links| links.metadata.generation == generation),
        "links must be rebuilt at the current generation"
    );
}

#[test]
fn table_filter_edits_do_not_reread_the_workspace() {
    // DesktopAudit-10: a keystroke in the table filter must not run a
    // whole-workspace query; applying the filter does.
    let (_temp, mut state) = demo_state();
    let alpha = state
        .notes
        .iter()
        .find(|note| note.title == "Alpha")
        .expect("alpha")
        .document;
    let _ = update(&mut state, Message::OpenNote(alpha));
    state.context_tab = ContextTab::Engine;
    reload_table(&mut state);
    assert!(state.table.is_some());
    state.table = None;
    let _ = update(&mut state, Message::TableFilter("al".to_owned()));
    assert!(
        state.table.is_none(),
        "editing the filter reloaded the table"
    );
    assert!(state.table_message.contains("press Enter"));
    let _ = update(&mut state, Message::ApplyTableFilter);
    assert!(state.table.is_some());
}

/// Run the note load a background dispatch would run and deliver its message.
///
/// The message is cloned and processed twice: iced may hand a cloned message
/// to the runtime more than once, and the second delivery must be a no-op
/// because the first copy took the result out of the shared cell.
fn deliver_note_load(state: &mut State, document: mneme_core::RecordId, generation: u64) {
    let input = note_load_input(state, document, generation).expect("note load inputs");
    let result = load_note(input);
    let message = Message::NoteLoaded {
        result: Delivery::new(result),
        announcement: open_announcement(),
    };
    let clone = message.clone();
    let _ = update(state, clone);
    let _ = update(state, message);
}

#[test]
fn a_cloned_background_message_delivers_its_value_once() {
    let delivery = Delivery::new("once");
    let copy = delivery.clone();
    assert_eq!(copy.take(), Some("once"));
    assert!(delivery.take().is_none());
    assert_eq!(format!("{delivery:?}"), "Delivery { is_pending: false }");
}

fn history_sequence_for_source(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    entries: &[mneme_desktop::notes::NoteHistoryEntry],
    expected: &str,
) -> u64 {
    entries
        .iter()
        .find_map(|entry| {
            vault
                .read_history_revision(document, entry.sequence)
                .ok()
                .filter(|version| version.source == expected)
                .map(|_| entry.sequence)
        })
        .expect("history version")
}

fn seed_history_panel_state(
    state: &mut State,
    older: &str,
    later: &str,
) -> (mneme_desktop::notes::Vault, mneme_core::RecordId, u64, u64) {
    let document = note_document(state, "Alpha");
    {
        let controller = state.controller.as_mut().expect("controller");
        controller.set_draft(older).expect("older draft");
        controller.save_draft().expect("older version");
        controller.set_draft(later).expect("later draft");
        controller.save_draft().expect("later version");
    }
    state.editor = iced::widget::text_editor::Content::with_text(later);
    let vault = state.vault.clone().expect("vault");
    let _ = update(state, Message::SetContextTab(ContextTab::History));
    assert!(!state.history_pages.is_empty());
    let current_sequence =
        history_sequence_for_source(&vault, document, &state.history_pages[0].entries, later);
    let older_sequence =
        history_sequence_for_source(&vault, document, &state.history_pages[0].entries, older);
    assert_eq!(state.history_pages[0].entries[0].sequence, current_sequence);
    (vault, document, older_sequence, current_sequence)
}

fn select_history_comparison(state: &mut State, sequence: u64, older: &str) {
    let _ = update(state, Message::HistorySelect(sequence));
    let comparison = state.history_comparison.as_ref().expect("comparison");
    assert_eq!(comparison.source, older);
    assert!(comparison.lines.iter().any(|line| {
        line.kind == mneme_notes::listing::revisions::Kind::Removed
            && line.text == "old history text"
    }));
    assert!(comparison.lines.iter().any(|line| {
        line.kind == mneme_notes::listing::revisions::Kind::Added && line.text == "new current text"
    }));
}

#[test]
fn history_panel_compares_refuses_dirty_restore_and_restores_as_a_new_revision() {
    let (_temp, mut state) = demo_state();
    let older = "= Alpha\n\nold history text\n";
    let later = "= Alpha\n\nnew current text\n";
    let (vault, document, older_sequence, current_sequence) =
        seed_history_panel_state(&mut state, older, later);
    select_history_comparison(&mut state, older_sequence, older);
    state.editor = iced::widget::text_editor::Content::with_text("= Alpha\n\nunsaved text\n");
    let _ = update(&mut state, Message::RestoreHistory);
    assert!(state.history_comparison_message.contains("save or discard"));
    state.editor = iced::widget::text_editor::Content::with_text(later);
    let _ = update(&mut state, Message::RestoreHistory);
    assert_eq!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .source,
        older
    );
    let restored = vault
        .history_page(document, None)
        .expect("restored history");
    let newest = restored.entries.first().expect("new revision");
    assert!(newest.sequence > current_sequence);
    assert_eq!(
        vault
            .read_history_revision(document, newest.sequence)
            .expect("restored source")
            .source,
        older
    );
    assert_eq!(
        vault
            .read_history_revision(document, current_sequence)
            .expect("later revision remains")
            .source,
        later
    );
}

fn note_document(state: &State, title: &str) -> mneme_core::RecordId {
    state
        .notes
        .iter()
        .find(|note| note.title == title)
        .expect("note")
        .document
}

#[test]
fn background_note_load_stages_the_screen_until_its_result_arrives() {
    // DesktopAudit-10: a note load runs as a task, so the handler must not
    // touch the screen before the result message arrives.
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    let beta = note_document(&state, "Beta");
    let title_before = state
        .controller
        .as_ref()
        .expect("controller")
        .state()
        .title
        .clone();
    let editor_before = state.editor.text();
    let _task = update(&mut state, Message::OpenNote(beta));
    assert_eq!(
        state.controller.as_ref().expect("controller").state().title,
        title_before
    );
    assert_eq!(state.editor.text(), editor_before);
    assert!(
        state.work.load_status.contains("loading"),
        "{}",
        state.work.load_status
    );
    assert!(
        state.work.load_status.contains("Esc cancels"),
        "{}",
        state.work.load_status
    );
    assert_eq!(state.work.load_wait, LoadWait::Note(beta));
    let generation = state.work.load_generation;
    deliver_note_load(&mut state, beta, generation);
    assert_eq!(
        state.controller.as_ref().expect("controller").state().title,
        "Beta"
    );
    assert!(state.editor.text().starts_with("= Beta"));
    assert!(
        state.message.contains("opened \"Beta\""),
        "{}",
        state.message
    );
    assert_eq!(state.work.load_wait, LoadWait::Idle);
}

#[test]
fn stale_background_result_keeps_the_newer_note_and_its_draft() {
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    let alpha = note_document(&state, "Alpha");
    let beta = note_document(&state, "Beta");
    let draft = "= Alpha\n\nunsaved alpha draft\n";
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft(draft)
        .expect("draft");
    // A load for Beta is started, then returning to the already-open Alpha
    // takes the refresh path and must supersede that pending note load.
    let _beta_task = update(&mut state, Message::OpenNote(beta));
    let beta_generation = state.work.load_generation;
    let _alpha_task = update(&mut state, Message::OpenNote(alpha));
    assert!(state.work.load_generation > beta_generation);
    assert_eq!(state.work.load_wait, LoadWait::Idle);
    assert!(matches!(
        state.work.command.instruction.as_ref(),
        Some(commands::CommandInstruction::Document(
            commands::DocumentInstruction::Refresh(_)
        ))
    ));
    // The older result arrives while the refresh command is still running.
    deliver_note_load(&mut state, beta, beta_generation);
    assert_eq!(
        state.controller.as_ref().expect("controller").state().title,
        "Alpha"
    );
    assert_eq!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .draft_source(),
        draft
    );
    // The refresh completion also leaves the current note and draft intact.
    deliver_command(&mut state, Some(alpha));
    assert_eq!(
        state.controller.as_ref().expect("controller").state().title,
        "Alpha"
    );
    assert_eq!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .draft_source(),
        draft
    );
    // The Engine tab is hidden, so the refresh defers the panel reads.
    assert_eq!(state.work.load_wait, LoadWait::Idle);
    assert!(!state.panels_loaded);
}

#[test]
fn engine_panels_are_read_only_when_the_engine_tab_is_shown() {
    let (_temp, mut state) = model_state();
    assert_eq!(state.context_tab, ContextTab::Links);
    assert!(!state.panels_loaded, "a note load read the hidden panels");
    assert!(state.table.is_none());
    let _ = update(&mut state, Message::SetContextTab(ContextTab::Engine));
    assert!(state.panels_loaded);
    let page = state
        .table
        .as_ref()
        .expect("table page read for the Engine tab");
    assert!(!page.rows.is_empty());
    // A commit while the Engine tab is hidden leaves the panels to be reread.
    let _ = update(&mut state, Message::SetContextTab(ContextTab::Links));
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Cedar Notes\n\nedited\n")
        .expect("draft");
    let _ = update(&mut state, Message::Save);
    assert!(!state.panels_loaded);
    let _ = update(&mut state, Message::SetContextTab(ContextTab::Engine));
    assert!(state.panels_loaded);
    assert_eq!(
        state
            .table
            .as_ref()
            .expect("reread table")
            .metadata
            .revision,
        state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .revision
    );
}

#[test]
fn failed_background_load_reports_the_error_and_keeps_the_draft() {
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    let draft = "= Alpha\n\nkept draft\n";
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft(draft)
        .expect("draft");
    let missing = mneme_core::RecordId::from_bytes([0xEE; 16]);
    let _task = update(&mut state, Message::OpenNote(missing));
    let generation = state.work.load_generation;
    deliver_note_load(&mut state, missing, generation);
    assert!(state.message.contains("is missing"), "{}", state.message);
    assert_eq!(
        state.controller.as_ref().expect("controller").state().title,
        "Alpha"
    );
    assert_eq!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .draft_source(),
        draft
    );
    assert_eq!(state.work.load_wait, LoadWait::Idle);
}

#[test]
fn escape_cancels_a_running_background_load() {
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    let beta = note_document(&state, "Beta");
    let _task = update(&mut state, Message::OpenNote(beta));
    let generation = state.work.load_generation;
    assert_eq!(state.work.load_wait, LoadWait::Note(beta));
    let _ = update(&mut state, Message::Escape);
    assert_eq!(state.work.load_wait, LoadWait::Idle);
    assert!(
        state.work.load_status.contains("cancelled"),
        "{}",
        state.work.load_status
    );
    deliver_note_load(&mut state, beta, generation);
    assert_eq!(
        state.controller.as_ref().expect("controller").state().title,
        "Alpha"
    );
    assert!(
        state.work.load_status.contains("superseded"),
        "{}",
        state.work.load_status
    );
}

#[test]
fn recall_panel_labels_cover_cut_text_and_candidate_counts() {
    // The panel cuts text at RECALL_TEXT_CHARS, so the fixture is longer.
    const CANDIDATE_CHARS: usize = RECALL_TEXT_CHARS + 10;
    const CANDIDATE_BYTES: u64 = 250;
    let revision = mneme_core::WorkspaceRevisionId::from_bytes([1; 16]);
    let candidate = mneme_recall::Candidate {
        id: "candidate".to_owned(),
        content_kind: mneme_recall::ContentKind::SourceExcerpt,
        text: "x".repeat(CANDIDATE_CHARS),
        text_truncated: false,
        source: None,
        source_revision: None,
        span: None,
        field_path: "body".to_owned(),
        assertion: None,
        episode: None,
        entity: None,
        claim_status: None,
        quote: false,
        evidence: Vec::new(),
        derivations: Vec::new(),
        ancestry_roots: std::collections::BTreeSet::new(),
        independent_support: true,
        support_limited: false,
        origins: std::collections::BTreeSet::new(),
        score: 0.5,
        score_components: std::collections::BTreeMap::new(),
        media_locations: Vec::new(),
    };
    let response = mneme_recall::Response {
        context: mneme_recall::Context {
            schema_version: 1,
            scope: parse_scope("project:cedar").expect("scope"),
            requested_revision: revision,
            served_revision: revision,
            current_revision: revision,
            stale: false,
            eligibility_generation: 3,
            temporal: mneme_recall::TemporalMode::Current,
            at: mneme_core::Timestamp::from_nanos(0),
            index_versions: std::collections::BTreeMap::new(),
            fusion_policy: "synthetic".to_owned(),
        },
        status: mneme_recall::Execution::Complete,
        modes: Vec::new(),
        candidates: vec![candidate],
        exhaustive: false,
        absence_established: false,
        truncated: false,
        // One candidate of 250 bytes was returned, so the used amounts are
        // the counted ones against the lexical request's limits.
        budget: mneme_recall::BudgetUse {
            items_used: 1,
            items_allowed: 8,
            text_bytes_used: CANDIDATE_BYTES,
            text_bytes_allowed: 4096,
            excerpt_bytes_used: CANDIDATE_BYTES,
            excerpt_bytes_allowed: 1024,
            elapsed_ms_used: 1,
            elapsed_ms_allowed: 500,
            work_used: 1_000,
            work_allowed: 20_000_000,
        },
        omissions: Vec::new(),
        reason: None,
        boundary: mneme_recall::DataBoundary::default(),
    };
    let line = views::engine::recall_candidate_line(&response.candidates[0]);
    assert!(line.contains("text cut by the panel"), "{line}");
    let label = views::engine::recall_candidates_label(&response);
    assert!(label.contains("Showing 1 of 1"), "{label}");
    assert!(label.contains("truncated false"), "{label}");
    let budget = views::engine::recall_budget_label(&response.budget);
    assert!(budget.contains("items 1/8"), "{budget}");
    assert!(budget.contains("text bytes 250/4096"), "{budget}");
    assert!(budget.contains("time 1ms/500ms"), "{budget}");
}

/// A workspace whose document is bound to an entity with two properties:
/// `nested` (a sequence, read-only) and `owner` (a string, editable).
fn model_state() -> (tempfile::TempDir, State) {
    let temp = tempfile::tempdir().expect("temp");
    let root = temp.path().to_path_buf();
    let scope = parse_scope("project:cedar").expect("scope");
    let mut workspace = entity_workspace(&root, &scope);
    let source = format!(
        "= Cedar Notes\n:entity-id: {}\n\nExact source bytes.\n",
        mneme_core::fixtures::entity_id().to_hex()
    );
    mneme_store::payload::publish_working_file(&root, "docs/notes.adoc", source.as_bytes())
        .expect("working file");
    import_notes_document(&mut workspace, &scope);
    let state = State::new(Config {
        workspace: root,
        scope,
        document: None,
        is_folder: false,
        settings: None,
    });
    (temp, state)
}

/// A workspace holding one entity fixture with an editable and a typed
/// property.
fn entity_workspace(root: &std::path::Path, scope: &mneme_core::ScopeId) -> mneme_store::Workspace {
    let mut workspace = mneme_store::Workspace::create(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let base = workspace.current_revision().expect("base");
    let mut payload = mneme_core::fixtures::entity().payload;
    payload.insert(
        mneme_core::Symbol::from("properties"),
        mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("owner"),
                mneme_core::Value::string("alice"),
            ),
            (
                mneme_core::Symbol::from("nested"),
                mneme_core::Value::sequence(vec![mneme_core::Value::integer(1)]),
            ),
        ]),
    );
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "ui-test".to_owned(),
            scope: scope.clone(),
            idempotency_key: "entity".to_owned(),
            records: vec![mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Entity,
                record_id: mneme_core::fixtures::entity_id(),
                revision_id: mneme_core::RevisionId::from_bytes([0x0b; 16]),
                predecessor: None,
                scope: scope.clone(),
                payload,
            }],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("entity");
    workspace
}

/// Import `docs/notes.adoc` as the scope's one bound document.
fn import_notes_document(workspace: &mut mneme_store::Workspace, scope: &mneme_core::ScopeId) {
    let base = workspace.current_revision().expect("base");
    mneme_doc::Documents::new(workspace)
        .import_working_file(mneme_doc::ImportRequest {
            actor: "ui-test".to_owned(),
            scope: scope.clone(),
            base_revision: base,
            idempotency_key: "document".to_owned(),
            document_id: None,
            path: "docs/notes.adoc".to_owned(),
            title: Some("Cedar Notes".to_owned()),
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
        .expect("document");
}

fn entity_property(state: &State, name: &str) -> mneme_core::Value {
    let controller = state.controller.as_ref().expect("controller");
    let entity = bound_entity(controller.state()).expect("bound entity");
    entity
        .editable_properties
        .iter()
        .find(|property| property.name == name)
        .expect("property")
        .value
        .clone()
}

#[test]
fn property_form_loads_the_editable_control_without_preserves_quoting() {
    let (_temp, state) = model_state();
    assert_eq!(state.property_name, "owner");
    // DesktopAudit-2: a string control is shown as its text, not `"alice"`.
    assert_eq!(state.property_value, "alice");
    assert!(!state.property_read_only);
    assert!(state.property_selection.is_some());
}

#[test]
fn property_commit_preserves_the_control_type() {
    let (_temp, mut state) = model_state();
    state.property_name = "owner".to_owned();
    state.property_value = "carol".to_owned();
    state.property_dirty = true;
    let _ = update(&mut state, Message::CommitProperty);
    assert!(state.message.contains("committed"), "{}", state.message);
    assert_eq!(
        entity_property(&state, "owner"),
        mneme_core::Value::string("carol")
    );
}

#[test]
fn read_only_typed_property_is_never_coerced_to_a_string() {
    let (_temp, mut state) = model_state();
    // The list marks `nested` = [1] read-only; the form must refuse it.
    assert!(
        bound_entity(state.controller.as_ref().expect("controller").state())
            .expect("entity")
            .editable_properties
            .iter()
            .any(|property| property.name == "nested" && !property.editable)
    );
    state.property_name = "nested".to_owned();
    state.property_value = "[1]".to_owned();
    state.property_dirty = true;
    let _ = update(&mut state, Message::CommitProperty);
    assert_eq!(state.message, "property value type is not editable");
    assert!(matches!(
        entity_property(&state, "nested"),
        mneme_core::Value::Sequence(_)
    ));
}

#[test]
fn stale_property_form_is_refused_after_a_concurrent_commit() {
    let (_temp, mut state) = model_state();
    let document = state
        .controller
        .as_ref()
        .expect("controller")
        .state()
        .document;
    let root = state.vault.as_ref().expect("vault").root().to_path_buf();
    let mut other = mneme_desktop::model::WorkspaceController::open(
        &root,
        "agent",
        parse_scope("project:cedar").expect("scope"),
        document,
    )
    .expect("other controller");
    // The concurrent commit changes the entity property, not the document
    // source: a source rewrite would drop the `:entity-id:` binding and
    // leave nothing to compare against.
    let projection = other.projection().expect("projection");
    let entity = projection
        .entities
        .iter()
        .find(|entity| Some(entity.canonical) == other.state().entity)
        .expect("bound entity");
    let selection = mneme_desktop::model::Selection {
        projection: entity.projection.clone(),
        canonical: entity.canonical,
        revision: projection.revision,
        generation: projection.generation,
    };
    let outcome = other
        .apply(mneme_desktop::model::UiIntent::EditProperty {
            selection,
            name: "owner".to_owned(),
            value: mneme_core::Value::string("agent"),
        })
        .expect("agent property edit");
    assert!(outcome.is_some(), "the agent edit produced no outcome");
    // The user typed into the form before the refresh arrived.
    state.property_dirty = true;
    state.property_value = "ui".to_owned();
    let _ = update(&mut state, Message::Revalidate);
    assert!(state.property_stale);
    let _ = update(&mut state, Message::CommitProperty);
    assert!(state.message.contains("stale"), "{}", state.message);
    assert_eq!(
        entity_property(&state, "owner"),
        mneme_core::Value::string("agent")
    );
    assert_eq!(state.property_value, "ui");
}

#[test]
fn draft_actions_discard_rebase_and_save_as_copy() {
    let (_temp, mut state) = model_state();
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Cedar Notes\n\ndraft body\n")
        .expect("draft");
    let _ = update(&mut state, Message::DiscardDraft);
    assert!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .draft
            .is_none()
    );
    assert_eq!(
        state.editor.text(),
        state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .source
    );
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Cedar Notes\n\ncopy body\n")
        .expect("draft");
    let _ = update(&mut state, Message::RebaseDraft);
    assert!(
        state.settings_message.contains("rebased"),
        "{}",
        state.settings_message
    );
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Cedar Notes\n\ncopy body\n")
        .expect("draft");
    let before = state.notes.len();
    let _ = update(&mut state, Message::SaveAsCopy);
    assert!(
        state.settings_message.contains("new note"),
        "{}",
        state.settings_message
    );
    assert!(state.notes.len() > before);
}

#[test]
fn draft_versions_are_listed_and_one_is_recovered_explicitly() {
    let (_temp, mut state) = model_state();
    let document = state
        .controller
        .as_ref()
        .expect("controller")
        .state()
        .document;
    let mut other = state
        .vault
        .as_ref()
        .expect("vault")
        .open_note(document)
        .expect("independent controller");
    let source = "= Cedar Notes\n\nrecovered from another session\n";
    other.set_draft(source).expect("persist other session");

    let _ = update(&mut state, Message::FindDrafts);
    let inventory = state.draft_inventory.as_ref().expect("cached inventory");
    assert!(inventory.complete, "{inventory:?}");
    assert_eq!(inventory.candidates.len(), 1);
    let candidate = inventory.candidates[0].clone();
    assert!(candidate.session_id.is_some());
    assert!(candidate.version > 0);

    let _ = update(&mut state, Message::RecoverDraft(candidate));
    assert_eq!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .draft_source(),
        source
    );
    assert_eq!(state.editor.text(), source);
}

#[test]
fn late_draft_recovery_does_not_replace_text_typed_while_it_runs() {
    let (_temp, mut state) = model_state();
    let document = state
        .controller
        .as_ref()
        .expect("controller")
        .state()
        .document;
    let mut other = state
        .vault
        .as_ref()
        .expect("vault")
        .open_note(document)
        .expect("independent controller");
    other
        .set_draft("= Cedar Notes\n\nrecovery candidate\n")
        .expect("persist other session");
    let candidate = state
        .controller
        .as_ref()
        .expect("controller")
        .available_drafts()
        .expect("inventory")
        .candidates
        .into_iter()
        .next()
        .expect("candidate");

    state.work.dispatch = LoadDispatch::Background;
    let _task = update(&mut state, Message::RecoverDraft(candidate));
    let dispatched = state.controller.clone();
    let typed = "= Cedar Notes\n\nnewer text stays\n";
    state.editor = iced::widget::text_editor::Content::with_text(typed);
    state.edit_sequence = state.edit_sequence.saturating_add(1);
    let subject = Some(document);
    deliver_command_from(&mut state, subject, dispatched);
    assert_eq!(state.editor.text(), typed);
    assert!(state.draft_inventory_message.contains("newer editor input"));
    assert!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .draft
            .is_none()
    );
}

fn opened(state: &State) -> Option<mneme_core::RecordId> {
    state
        .controller
        .as_ref()
        .map(|controller| controller.state().document)
}

fn navigate(state: &mut State, message: navigation::Action) {
    let _ = update(state, Message::Navigation(message));
}

#[test]
fn back_forward_and_tabs_follow_the_notes_opened() {
    let (_temp, mut state) = demo_state();
    let alpha = note_document(&state, "Alpha");
    let beta = note_document(&state, "Beta");
    let _ = update(&mut state, Message::OpenNote(alpha));
    let _ = update(&mut state, Message::OpenNote(beta));
    assert_eq!(opened(&state), Some(beta));
    assert_eq!(state.navigation.tabs.open(), &[alpha, beta]);
    navigate(&mut state, navigation::Action::Back);
    assert_eq!(opened(&state), Some(alpha));
    assert!(state.navigation.trail.can_go_forward());
    assert_eq!(
        state.navigation.tabs.open(),
        &[alpha, beta],
        "going back shows a tab; it opens none"
    );
    navigate(&mut state, navigation::Action::Forward);
    assert_eq!(opened(&state), Some(beta));
    assert!(!state.navigation.trail.can_go_forward());
    navigate(&mut state, navigation::Action::Forward);
    assert!(state.message.contains("no later note"), "{}", state.message);
    navigate(&mut state, navigation::Action::CloseActiveTab);
    assert_eq!(
        opened(&state),
        Some(alpha),
        "closing a tab shows its neighbour"
    );
    assert_eq!(state.navigation.tabs.open(), &[alpha]);
}

#[test]
fn the_switcher_opens_the_best_match_and_the_palette_runs_a_command() {
    let (_temp, mut state) = demo_state();
    let alpha = note_document(&state, "Alpha");
    let beta = note_document(&state, "Beta");
    let _ = update(&mut state, Message::OpenNote(alpha));
    navigate(&mut state, navigation::Action::OpenSwitcher);
    navigate(&mut state, navigation::Action::Query("bta".to_owned()));
    navigate(&mut state, navigation::Action::Choose(None));
    assert!(state.navigation.picker.is_none());
    assert_eq!(opened(&state), Some(beta), "a fuzzy title match opens");
    let writing = state.editing.writing;
    navigate(&mut state, navigation::Action::OpenPalette);
    navigate(
        &mut state,
        navigation::Action::Query("edit the source".to_owned()),
    );
    navigate(&mut state, navigation::Action::Choose(None));
    assert_ne!(state.editing.writing, writing, "the command ran");
    navigate(&mut state, navigation::Action::OpenPalette);
    navigate(
        &mut state,
        navigation::Action::Query("show version history".to_owned()),
    );
    navigate(&mut state, navigation::Action::Choose(None));
    assert_eq!(state.context_tab, ContextTab::History);
    assert!(!state.history_pages.is_empty());
    navigate(&mut state, navigation::Action::OpenPalette);
    navigate(&mut state, navigation::Action::Query("zzzz".to_owned()));
    navigate(&mut state, navigation::Action::Choose(None));
    assert_eq!(state.message, "nothing matches");
    assert_eq!(opened(&state), Some(beta));
}

#[test]
fn graph_imports_are_offered_in_the_palette_and_open_the_folder_form() {
    let (_temp, mut state) = demo_state();
    let choices = [
        (
            "Import Logseq graph…",
            mneme_notes::vault::imports::SourceKind::Logseq,
        ),
        (
            "Import Notion export…",
            mneme_notes::vault::imports::SourceKind::Notion,
        ),
    ];
    for (label, kind) in choices {
        assert!(
            navigation::commands(&state)
                .iter()
                .any(|command| command.label == label)
        );
        navigate(&mut state, navigation::Action::OpenPalette);
        navigate(&mut state, navigation::Action::Query(label.to_owned()));
        navigate(&mut state, navigation::Action::Choose(None));
        assert_eq!(state.import_kind, Some(kind));
        assert!(state.import_path.is_empty());
        let _ = update(&mut state, Message::CancelImport);
    }
}

/// A workspace whose Markdown "Plan" embeds and links headings of "Seeds".
fn heading_state() -> (
    tempfile::TempDir,
    State,
    mneme_core::RecordId,
    mneme_core::RecordId,
) {
    let (temp, _) = demo_state();
    let vault = mneme_desktop::notes::Vault::open(
        temp.path(),
        "ui-test",
        parse_scope("project:cedar").expect("scope"),
    );
    let seeds = vault
        .create_note("Seeds", mneme_notes::Format::Markdown)
        .expect("seeds");
    let mut controller = vault.open_note(seeds).expect("open seeds");
    controller
        .set_draft("# Seeds\n\n## Beans\n\nBroad beans.\n\n## Peas\n\nSugar snap.\n")
        .expect("draft");
    controller.save_draft().expect("save seeds");
    let plan = vault
        .create_note("Plan", mneme_notes::Format::Markdown)
        .expect("plan");
    let mut controller = vault.open_note(plan).expect("open plan");
    controller
        .set_draft("# Plan\n\n![[Seeds#Beans]]\n\nSee [[Seeds#Peas]].\n")
        .expect("draft");
    controller.save_draft().expect("save plan");
    let state = State::new(Config {
        workspace: temp.path().to_path_buf(),
        scope: parse_scope("project:cedar").expect("scope"),
        document: Some(plan),
        is_folder: false,
        settings: None,
    });
    (temp, state, plan, seeds)
}

#[test]
fn embeds_show_the_named_section_and_heading_links_move_the_caret() {
    let (_temp, mut state, plan, seeds) = heading_state();
    assert_eq!(opened(&state), Some(plan));
    let (title, blocks) = match state.embeds.get("Seeds#Beans").expect("the embed") {
        mneme_desktop::preview::transclusion::Embedded::Note { title, blocks } => {
            (title.clone(), blocks.clone())
        }
        mneme_desktop::preview::transclusion::Embedded::Missing(reason) => {
            (reason.clone(), Vec::new())
        }
    };
    assert_eq!(title, "Seeds");
    assert_eq!(
        blocks,
        vec![
            mneme_desktop::preview::Block::Heading {
                level: 2,
                text: "Beans".to_owned()
            },
            mneme_desktop::preview::Block::Paragraph(vec![mneme_desktop::preview::Span::Text(
                "Broad beans.".to_owned()
            )]),
        ],
        "the section stops at the next heading of its level"
    );
    let _ = update(&mut state, Message::OpenLink("Seeds#Peas".to_owned()));
    assert_eq!(opened(&state), Some(seeds));
    assert_eq!(state.editor.cursor().position.line, 6, "the Peas heading");
    let _ = update(&mut state, Message::OpenLink("#Beans".to_owned()));
    assert_eq!(
        opened(&state),
        Some(seeds),
        "a same-note heading link stays"
    );
    assert_eq!(state.editor.cursor().position.line, 2);
    let _ = update(&mut state, Message::OpenLink("Seeds#Nowhere".to_owned()));
    assert!(state.message.contains("no heading"), "{}", state.message);
    let outline: Vec<(u8, &str)> = state
        .headings
        .iter()
        .map(|heading| (heading.level, heading.text.as_str()))
        .collect();
    assert_eq!(outline, vec![(1, "Seeds"), (2, "Beans"), (2, "Peas")]);
    navigate(&mut state, navigation::Action::JumpToLine(6));
    assert_eq!(state.editor.cursor().position.line, 6);
}

#[test]
fn deleting_the_open_note_asks_first_then_opens_another() {
    let (_temp, mut state) = demo_state();
    let alpha = note_document(&state, "Alpha");
    let beta = note_document(&state, "Beta");
    let _ = update(&mut state, Message::OpenNote(alpha));
    navigate(&mut state, navigation::Action::ArmDelete);
    assert!(state.navigation.is_delete_armed);
    let _ = update(&mut state, Message::Escape);
    assert!(!state.navigation.is_delete_armed, "Escape cancels");
    assert_eq!(state.notes.len(), 2);
    navigate(&mut state, navigation::Action::ArmDelete);
    navigate(&mut state, navigation::Action::ConfirmDelete);
    assert_eq!(opened(&state), Some(beta));
    assert!(state.notes.iter().all(|note| note.document != alpha));
    assert!(state.message.contains("deleted"), "{}", state.message);
    assert!(!state.navigation.tabs.open().contains(&alpha));
}

#[test]
fn a_background_deletion_reloads_the_list_after_opening_the_next_note() {
    let (_temp, mut state) = demo_state();
    let alpha = note_document(&state, "Alpha");
    let beta = note_document(&state, "Beta");
    let _ = update(&mut state, Message::OpenNote(alpha));
    state.work.dispatch = LoadDispatch::Background;
    navigate(&mut state, navigation::Action::ArmDelete);
    navigate(&mut state, navigation::Action::ConfirmDelete);
    let dispatched = state.controller.clone();
    deliver_command_from(&mut state, Some(alpha), dispatched);
    assert_ne!(opened(&state), Some(alpha), "forgotten note stayed open");
    assert!(state.notes.iter().all(|note| note.document != alpha));
    let successor = state.work.load_generation;
    // Revalidation ticks even while the successor's background read is pending.
    // Deliver its metadata first if the shell still issued a read for Alpha.
    let before_poll = state.work.reads.generation(reads::ReadKind::Metadata);
    let _poll = update(&mut state, Message::Revalidate);
    let after_poll = state.work.reads.generation(reads::ReadKind::Metadata);
    if before_poll != after_poll {
        deliver_read(&mut state, reads::ReadKind::Metadata, after_poll, None);
    }
    deliver_note_load(&mut state, beta, successor);
    assert_eq!(opened(&state), Some(beta), "{}", state.message);
    // The next note's load cancels the reads in flight; the list reload must
    // start after it, or the deleted note stays listed.
    assert!(
        !state.notes_message.is_empty(),
        "a list reload is pending after the next note's load started"
    );
    let generation = state.work.reads.generation(reads::ReadKind::Notes);
    deliver_read(&mut state, reads::ReadKind::Notes, generation, None);
    assert!(state.notes.iter().all(|note| note.document != alpha));
    assert_eq!(state.notes.len(), 1);
}

#[test]
fn folders_and_tags_narrow_the_sidebar() {
    let (_temp, mut state, plan, seeds) = heading_state();
    navigate(
        &mut state,
        navigation::Action::SetSidebar(navigation::SidebarMode::Folders),
    );
    let names = |state: &State| -> Vec<String> {
        navigation::folder_rows(state)
            .iter()
            .map(|row| match row {
                mneme_notes::listing::tree::Row::Folder { name, .. } => format!("dir:{name}"),
                mneme_notes::listing::tree::Row::Note { summary, .. } => summary.title.clone(),
            })
            .collect()
    };
    assert_eq!(names(&state), vec!["Alpha", "Beta", "Plan", "Seeds"]);
    let vault = state.vault.clone().expect("vault");
    vault
        .rename_note(seeds, "Seeds", "garden/seeds.md")
        .expect("move into a folder");
    let mut controller = vault.open_note(plan).expect("plan");
    controller
        .set_draft("# Plan\n\n#garden work\n")
        .expect("draft");
    controller.save_draft().expect("save");
    let _ = reads::apply_notes(&mut state, vault.index().map_err(|error| error.to_string()));
    assert_eq!(
        names(&state),
        vec!["dir:garden", "Seeds", "Alpha", "Beta", "Plan"]
    );
    navigate(
        &mut state,
        navigation::Action::ToggleFolder("garden".to_owned()),
    );
    assert_eq!(names(&state), vec!["dir:garden", "Alpha", "Beta", "Plan"]);
    navigate(
        &mut state,
        navigation::Action::FilterTag(Some("garden".to_owned())),
    );
    let listed: Vec<_> = navigation::visible_positions(&state, None)
        .into_iter()
        .filter_map(|position| state.notes.get(position))
        .map(|note| note.title.clone())
        .collect();
    assert_eq!(listed, vec!["Plan"]);
}

/// Commit an entity labelled "Cedar" and an agent's proposal about it.
fn propose_from_an_agent(root: &std::path::Path) -> mneme_core::RecordId {
    let mut workspace = mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let scope = parse_scope("project:cedar").expect("scope");
    let mut entity = mneme_core::fixtures::entity().payload;
    entity.insert(
        mneme_core::Symbol::from("label"),
        mneme_core::Value::string("Cedar"),
    );
    let claim = mneme_core::RecordId::from_bytes([0x71; 16]);
    let records = vec![
        mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: mneme_core::fixtures::entity_id(),
            revision_id: mneme_core::RevisionId::from_bytes([0x70; 16]),
            predecessor: None,
            scope: scope.clone(),
            payload: entity,
        },
        mneme_memory::build_proposed_assertion(
            claim,
            mneme_core::RevisionId::from_bytes([0x71; 16]),
            &scope,
            mneme_memory::ProposedAssertionOptions {
                subject: mneme_core::fixtures::entity_id(),
                predicate: "storage-engine",
                value: mneme_core::Value::string("SQLite"),
                stance: mneme_memory::Stance::Affirm,
                origin: mneme_memory::Origin::AuthoredStatement,
                asserted_by: "agent-a",
                valid_time: mneme_core::ValidTime::since(mneme_core::Timestamp::from_nanos(10)),
                evidence: &[],
                extraction: None,
                superseded_by: None,
            },
        ),
    ];
    mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .commit(mneme_memory::Batch {
            actor: "agent-a".to_owned(),
            scope,
            idempotency_key: "agent-proposal".to_owned(),
            records,
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })
        .expect("proposal");
    claim
}

#[test]
fn the_inbox_reviews_a_proposal_and_drops_it_once_decided() {
    let (temp, mut state) = demo_state();
    assert_eq!(
        state.inbox.as_ref().map(|inbox| inbox.proposals.total),
        Some(0),
        "the inbox is read at startup"
    );
    let claim = propose_from_an_agent(temp.path());
    navigate(&mut state, navigation::Action::OpenInbox);
    assert!(state.navigation.is_inbox_open);
    let inbox = state.inbox.as_ref().expect("inbox");
    assert_eq!(inbox.proposals.total, 1);
    assert_eq!(
        inbox.proposals.items.first().map(|proposal| proposal.claim),
        Some(claim)
    );
    navigate(&mut state, navigation::Action::ReviewClaim(claim));
    assert_eq!(
        state
            .claim_inspector
            .as_ref()
            .and_then(|inspector| inspector.claim()),
        Some(claim)
    );
    let _ = update(&mut state, Message::AcceptProposal);
    assert_eq!(
        state.inbox.as_ref().map(|inbox| inbox.proposals.total),
        Some(0),
        "the inbox is read again after the decision"
    );
    assert!(state.claim_inspector.is_none(), "the review card closes");
    assert_eq!(
        state.claim_message,
        "Accepted: Cedar — storage-engine: \"SQLite\""
    );
    let _ = update(&mut state, Message::Escape);
    assert!(!state.navigation.is_inbox_open, "Escape leaves the inbox");
}

fn structured(state: &mut State, action: navigation::Structured) {
    let _ = update(state, Message::Structured(action));
}

/// A workspace whose Markdown notes carry a status, and a board over them.
fn board_state() -> (
    tempfile::TempDir,
    State,
    mneme_core::RecordId,
    mneme_core::RecordId,
) {
    let (temp, _) = demo_state();
    let vault = mneme_desktop::notes::Vault::open(
        temp.path(),
        "ui-test",
        parse_scope("project:cedar").expect("scope"),
    );
    let save = |title: &str, source: &str| {
        let document = vault
            .create_note(title, mneme_notes::Format::Markdown)
            .expect("note");
        let mut controller = vault.open_note(document).expect("open");
        controller.set_draft(source).expect("draft");
        controller.save_draft().expect("save");
        document
    };
    let beds = save("Beds", "---\nstatus: todo\n---\n# Beds\n");
    let board = save(
        "Board",
        "# Board\n\n\x60\x60\x60mneme-view\nlayout: board\nfrom: all\nwhere: status exists\ngroup: status\nlanes: todo, done\n\x60\x60\x60\n",
    );
    let state = State::new(Config {
        workspace: temp.path().to_path_buf(),
        scope: parse_scope("project:cedar").expect("scope"),
        document: Some(board),
        is_folder: false,
        settings: None,
    });
    (temp, state, board, beds)
}

/// A task view over one note, with a task view inside that same note too.
fn tasks_state() -> (
    tempfile::TempDir,
    State,
    mneme_core::RecordId,
    mneme_core::RecordId,
) {
    let (temp, _) = demo_state();
    let vault = mneme_desktop::notes::Vault::open(
        temp.path(),
        "ui-test",
        parse_scope("project:cedar").expect("scope"),
    );
    let save = |title: &str, source: &str| {
        let document = vault
            .create_note(title, mneme_notes::Format::Markdown)
            .expect("note");
        let mut controller = vault.open_note(document).expect("open");
        controller.set_draft(source).expect("draft");
        controller.save_draft().expect("save");
        document
    };
    let work = save(
        "Work",
        "#work\n* [ ] Review the plan 📅 2026-05-15\n\n```mneme-view\nlayout: tasks\nfrom: #work\n```\n",
    );
    let list = save(
        "Tasks",
        "# Task list\n\n```mneme-view\nlayout: tasks\nfrom: #work\n```\n",
    );
    let state = State::new(Config {
        workspace: temp.path().to_path_buf(),
        scope: parse_scope("project:cedar").expect("scope"),
        document: Some(list),
        is_folder: false,
        settings: None,
    });
    (temp, state, list, work)
}

fn lanes_of(state: &State) -> Vec<(String, Vec<String>)> {
    state
        .views
        .values()
        .filter_map(|shown| shown.as_ref().ok())
        .flat_map(|shown| shown.lanes.iter())
        .map(|lane| {
            (
                lane.value.clone(),
                lane.rows.iter().map(|row| row.note.title.clone()).collect(),
            )
        })
        .collect()
}

#[test]
fn a_board_card_moves_another_note_to_the_next_lane() {
    let (_temp, mut state, _board, beds) = board_state();
    assert_eq!(
        lanes_of(&state),
        vec![
            ("todo".to_owned(), vec!["Beds".to_owned()]),
            ("done".to_owned(), Vec::new()),
        ]
    );
    structured(
        &mut state,
        navigation::Structured::MoveCard {
            document: beds,
            name: "status".to_owned(),
            value: "done".to_owned(),
        },
    );
    assert_eq!(state.message, "moved \"Beds\" to status done");
    assert_eq!(
        lanes_of(&state),
        vec![
            ("todo".to_owned(), Vec::new()),
            ("done".to_owned(), vec!["Beds".to_owned()]),
        ],
        "the board follows the committed move"
    );
}

#[test]
fn a_task_view_ticks_another_note_and_reloads_its_rows() {
    let (_temp, mut state, _list, work) = tasks_state();
    let task = state
        .views
        .values()
        .filter_map(|shown| shown.as_ref().ok())
        .flat_map(|shown| shown.tasks.iter())
        .find(|row| row.note.document == work)
        .cloned()
        .expect("listed task from Work");
    structured(&mut state, navigation::Structured::ToggleTask(task));
    let source = state
        .index
        .as_deref()
        .and_then(|index| index.source(work))
        .expect("refreshed task source");
    assert!(source.contains("* [x] Review the plan"), "{source}");
    let is_done = state
        .views
        .values()
        .filter_map(|shown| shown.as_ref().ok())
        .flat_map(|shown| shown.tasks.iter())
        .find(|row| row.note.document == work)
        .is_some_and(|row| row.item.is_done);
    assert!(is_done, "the note list refresh updates the task view");
}

#[test]
fn a_task_view_tick_in_the_open_note_is_one_undo_step() {
    let (_temp, mut state, _list, work) = tasks_state();
    let task = state
        .views
        .values()
        .filter_map(|shown| shown.as_ref().ok())
        .flat_map(|shown| shown.tasks.iter())
        .find(|row| row.note.document == work)
        .cloned()
        .expect("listed task from Work");
    let _ = update(&mut state, Message::OpenNote(work));
    let before = state.editor.text();
    structured(&mut state, navigation::Structured::ToggleTask(task));
    assert!(state.editor.text().contains("* [x] Review the plan"));
    let _ = update(&mut state, Message::Editor(editing::EditorMessage::Undo));
    assert_eq!(state.editor.text(), before, "the tick is one undo step");
}

#[test]
fn a_task_view_refuses_to_commit_over_another_notes_draft() {
    let (_temp, mut state, _list, work) = tasks_state();
    let task = state
        .views
        .values()
        .filter_map(|shown| shown.as_ref().ok())
        .flat_map(|shown| shown.tasks.iter())
        .find(|row| row.note.document == work)
        .cloned()
        .expect("listed task from Work");
    let mut controller = state
        .vault
        .as_ref()
        .expect("vault")
        .open_note(work)
        .expect("open work");
    let draft = controller.draft_source().to_owned();
    controller
        .set_draft(format!("{draft}\nUnsaved change.\n"))
        .expect("draft");
    structured(&mut state, navigation::Structured::ToggleTask(task));
    assert!(
        state.message.contains("unsaved changes"),
        "{}",
        state.message
    );
    let source = state
        .vault
        .as_ref()
        .expect("vault")
        .open_note(work)
        .expect("reopen work")
        .state()
        .source
        .clone();
    assert!(source.contains("* [ ] Review the plan"), "{source}");
}

#[test]
fn properties_are_edited_added_and_removed_as_source_edits() {
    let (_temp, mut state, _board, beds) = board_state();
    let _ = update(&mut state, Message::OpenNote(beds));
    let shown = |state: &State| -> Vec<(String, String)> {
        state
            .note_properties
            .iter()
            .map(|property| (property.name.clone(), property.value.clone()))
            .collect()
    };
    assert_eq!(
        shown(&state),
        vec![("status".to_owned(), "todo".to_owned())]
    );
    structured(
        &mut state,
        navigation::Structured::PropertyValue("status".to_owned(), "doing".to_owned()),
    );
    structured(
        &mut state,
        navigation::Structured::CommitProperty("status".to_owned()),
    );
    structured(
        &mut state,
        navigation::Structured::NewPropertyName("due".to_owned()),
    );
    structured(
        &mut state,
        navigation::Structured::NewPropertyValue("2026-05-01".to_owned()),
    );
    structured(&mut state, navigation::Structured::AddProperty);
    assert_eq!(
        state.editor.text(),
        "---\nstatus: doing\ndue: 2026-05-01\n---\n# Beds\n"
    );
    structured(
        &mut state,
        navigation::Structured::RemoveProperty("status".to_owned()),
    );
    assert_eq!(state.editor.text(), "---\ndue: 2026-05-01\n---\n# Beds\n");
    let _ = update(&mut state, Message::Editor(editing::EditorMessage::Undo));
    assert_eq!(
        state.editor.text(),
        "---\nstatus: doing\ndue: 2026-05-01\n---\n# Beds\n",
        "each property change is one undoable edit"
    );
    structured(
        &mut state,
        navigation::Structured::NewPropertyName("bad:name".to_owned()),
    );
    structured(&mut state, navigation::Structured::AddProperty);
    assert!(
        state.message.contains("a property is one line"),
        "{}",
        state.message
    );
}

#[test]
fn a_view_block_is_inserted_and_the_graph_follows_the_open_note() {
    let (_temp, mut state) = demo_state();
    let alpha = note_document(&state, "Alpha");
    let _ = update(&mut state, Message::OpenNote(alpha));
    structured(
        &mut state,
        navigation::Structured::InsertView(mneme_notes::listing::query::Layout::Table),
    );
    assert_eq!(state.message, "views are written in Markdown notes");
    structured(&mut state, navigation::Structured::OpenGraph);
    assert_eq!(
        state.navigation.link_graph,
        Some(navigation::GraphScope::Around)
    );
    let titles = |state: &State| -> Vec<String> {
        state
            .link_graph
            .iter()
            .flat_map(|graph| graph.nodes.iter())
            .map(|node| node.title.clone())
            .collect()
    };
    assert_eq!(titles(&state), vec!["Alpha".to_owned()]);
    structured(
        &mut state,
        navigation::Structured::SetGraphScope(navigation::GraphScope::Whole),
    );
    assert_eq!(titles(&state), vec!["Alpha".to_owned(), "Beta".to_owned()]);
    let _ = update(&mut state, Message::Escape);
    assert!(
        state.navigation.link_graph.is_none(),
        "Escape leaves the graph"
    );
}

#[test]
fn the_palette_inserts_task_and_agenda_views() {
    let (_temp, mut state, _list, _work) = tasks_state();
    structured(
        &mut state,
        navigation::Structured::InsertView(mneme_notes::listing::query::Layout::Tasks),
    );
    assert!(state.editor.text().contains("layout: tasks"));
    structured(&mut state, navigation::Structured::InsertAgendaView);
    assert!(state.editor.text().contains("group: agenda"));
}

/// Add `block` to the rendered view as a part of its own after the note.
fn rendered(state: &mut State, block: mneme_desktop::preview::Block) {
    let first = state.preview.len();
    state.preview.push(block);
    let line = 1_000 + first;
    state.preview_parts.push(mneme_desktop::preview::Part {
        lines: line..line + 1,
        blocks: first..first + 1,
        is_hidden: false,
    });
}

#[test]
fn window_renders_each_panel_content_the_acceptance_suite_credits() {
    // DesktopAudit-8: each required panel must change the rendered shell;
    // a shell that drops the panel leaves the digest equal.
    fn changes(name: &str, mutate: impl FnOnce(&mut State)) {
        let (_temp, mut state) = demo_state();
        let before = window_digest(&state).expect("before render");
        mutate(&mut state);
        let after = window_digest(&state).expect("after render");
        assert_ne!(before, after, "the shell did not render {name}");
    }
    changes("the status message", |state| {
        state.message = "status: saved".to_owned()
    });
    changes("the focus status", |state| {
        state.focus_status = "focus: source editor".to_owned()
    });
    changes("a sidebar note row", |state| {
        state.notes.push(mneme_notes::vault::NoteSummary {
            document: mneme_core::RecordId::from_bytes([0x44; 16]),
            title: "Gamma".to_owned(),
            path: "gamma.adoc".to_owned(),
            pending_draft: false,
        })
    });
    changes("the draft badge", |state| {
        state
            .controller
            .as_mut()
            .expect("controller")
            .set_draft("= Alpha\n\ndraft words\n")
            .expect("draft");
    });
    changes("the preview blocks", |state| {
        rendered(
            state,
            mneme_desktop::preview::Block::Heading {
                level: 2,
                text: "Rendered heading".to_owned(),
            },
        );
    });
    // A host without an italic, bold or monospaced face must still draw
    // these spans, and must not stop in the text shaper.
    changes("an emphasised preview span", |state| {
        rendered(
            state,
            mneme_desktop::preview::Block::Paragraph(vec![mneme_desktop::preview::Span::Emphasis(
                "slanted words".to_owned(),
            )]),
        );
    });
    changes("a strong preview span", |state| {
        rendered(
            state,
            mneme_desktop::preview::Block::Paragraph(vec![mneme_desktop::preview::Span::Strong(
                "heavy words".to_owned(),
            )]),
        );
    });
    changes("a preview code span", |state| {
        rendered(
            state,
            mneme_desktop::preview::Block::Paragraph(vec![mneme_desktop::preview::Span::Code(
                "inline code".to_owned(),
            )]),
        );
    });
    changes("the search panel", |state| {
        state.search = Some(mneme_desktop::notes::NoteSearch {
            metadata: state
                .controller
                .as_ref()
                .expect("controller")
                .view_metadata()
                .expect("metadata"),
            query: "alpha".to_owned(),
            hits: vec![mneme_notes::search::Hit {
                note: mneme_notes::vault::NoteSummary {
                    document: mneme_core::RecordId::from_bytes([0x45; 16]),
                    title: "Alpha".to_owned(),
                    path: "alpha.adoc".to_owned(),
                    pending_draft: false,
                },
                kind: mneme_notes::search::MatchKind::Source,
                matches: 1,
                lines: vec![mneme_notes::search::LineMatch {
                    line: 1,
                    text: "a snippet".to_owned(),
                }],
                lines_total: 1,
                passages: Vec::new(),
                passages_total: 0,
            }],
            scanned: 1,
            total: 1,
            index_truncated: false,
            skipped: Vec::new(),
            truncated: false,
            exhaustive: true,
        });
    });
    changes("the links panel", |state| {
        state.context_tab = ContextTab::Links;
        state.links = Some(mneme_desktop::notes::NoteLinks {
            metadata: state
                .controller
                .as_ref()
                .expect("controller")
                .view_metadata()
                .expect("metadata"),
            outgoing: vec![mneme_notes::linking::NoteLink {
                label: "Alpha".to_owned(),
                target: "Alpha".to_owned(),
                resolved: None,
                problem: Some(mneme_notes::linking::LinkProblem::Unresolved),
            }],
            blocks: Vec::new(),
            backlinks: Vec::new(),
            mentions: mneme_notes::linking::mentions::ScanReport {
                target: state
                    .controller
                    .as_ref()
                    .expect("controller")
                    .state()
                    .document,
                occurrences: Vec::new(),
                scanned: 1,
                total_in_scope: 2,
                skipped: Vec::new(),
                truncated: false,
                exhaustive: true,
            },
            outgoing_unavailable: None,
            scanned: 1,
            total_in_scope: 2,
            skipped: Vec::new(),
            truncated: false,
            exhaustive: true,
        });
    });
    changes("the properties tab", |state| {
        state.context_tab = ContextTab::Properties;
        state.settings_message = "note settings are available".to_owned();
    });
    // Engine details stay out of the note until asked for.
    changes("the image attachment form, once asked for", |state| {
        state.navigation.is_attach_form_shown = true;
    });
    changes("the draft versions box, once asked for", |state| {
        state.navigation.is_draft_versions_shown = true;
    });
    changes("the inbox", |state| {
        state.navigation.is_inbox_open = true;
    });
}

#[test]
fn views_identify_the_erasure_generation() {
    let (_temp, state) = demo_state();
    let before = window_digest(&state).expect("before render");
    let mut bumped = state;
    // The note header renders `revision … erasure generation …`, so a
    // changed generation must change the rendered shell (DesktopAudit-15).
    let mut workspace = mneme_store::Workspace::open(
        bumped.vault.as_ref().expect("vault").root(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let generation = workspace.advance_eligibility_barrier().expect("barrier");
    let _ = update(&mut bumped, Message::Refresh);
    assert_eq!(
        bumped
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .generation,
        generation
    );
    let after = window_digest(&bumped).expect("after render");
    assert_ne!(before, after);
}

/// Run the read a background dispatch would run and deliver its message.
fn deliver_read(
    state: &mut State,
    kind: reads::ReadKind,
    generation: u64,
    target: Option<mneme_core::RecordId>,
) {
    let vault = state.vault.clone().expect("vault");
    let request = reads::ReadRequest {
        kind,
        generation,
        vault,
        controller: state.controller.clone(),
        target,
        images: Vec::new(),
        image_pixel_budget: 0,
        index: state.index.clone(),
        history_action: None,
    };
    let result = reads::run_read(request);
    let message = Message::ReadFinished {
        result: Delivery::new(result),
    };
    let clone = message.clone();
    let _ = update(state, clone);
    let _ = update(state, message);
}

/// Run the command in flight and deliver its message for `subject`.
///
/// The command runs on the controller as it is now. A test that changes
/// the shell between dispatch and delivery uses [`deliver_command_from`]
/// with the controller it captured at dispatch.
fn deliver_command(state: &mut State, subject: Option<mneme_core::RecordId>) {
    let controller = state.controller.clone();
    deliver_command_from(state, subject, controller);
}

/// Run the command in flight on the controller captured at dispatch, as the
/// background task does, and deliver its message for `subject`.
fn deliver_command_from(
    state: &mut State,
    subject: Option<mneme_core::RecordId>,
    controller: Option<mneme_desktop::model::WorkspaceController>,
) {
    let instruction = state
        .work
        .command
        .instruction
        .clone()
        .expect("command in flight");
    let vault = state.vault.clone().expect("vault");
    let control = state.work.command.control.clone().unwrap_or_default();
    let request = commands::CommandRequest {
        generation: state.work.command.generation,
        document: subject,
        vault,
        controller,
        instruction,
        control,
    };
    let result = commands::run_command(request);
    let message = Message::CommandFinished {
        result: Delivery::new(result),
    };
    let clone = message.clone();
    let _ = update(state, clone);
    let _ = update(state, message);
}

#[test]
fn background_save_stages_the_pending_state_then_applies_the_new_revision() {
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Alpha\n\nsaved body\n")
        .expect("draft");
    let before = state
        .controller
        .as_ref()
        .expect("controller")
        .state()
        .revision;
    let _task = update(&mut state, Message::Save);
    assert!(state.work.command.instruction.is_some());
    assert!(
        state.work.command.status.contains("saving"),
        "{}",
        state.work.command.status
    );
    assert_eq!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .revision,
        before
    );
    let subject = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    deliver_command(&mut state, subject);
    assert!(state.work.command.instruction.is_none());
    assert!(
        state.work.command.status.is_empty(),
        "{}",
        state.work.command.status
    );
    assert!(state.message.contains("committed"), "{}", state.message);
    assert_ne!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .revision,
        before
    );
    assert_eq!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .source,
        "= Alpha\n\nsaved body\n"
    );
}

#[test]
fn text_typed_during_a_background_save_stays_a_draft() {
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Alpha\n\nsaved body\n")
        .expect("draft");
    state.editor = iced::widget::text_editor::Content::with_text("= Alpha\n\nsaved body\n");
    let _task = update(&mut state, Message::Save);
    // The background task owns the controller as it was at dispatch.
    let dispatched = state.controller.clone();
    let marks = state.work.command.edit_mark;
    // The real edit path: an inserted character moves the edit counter, so
    // the decision cannot be a text comparison.
    let _edit = update(
        &mut state,
        Message::Edit(iced::widget::text_editor::Action::Edit(
            iced::widget::text_editor::Edit::Insert('Z'),
        )),
    );
    assert!(
        state.edit_sequence > marks,
        "the edit did not move the counter"
    );
    let subject = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    deliver_command_from(&mut state, subject, dispatched);
    assert!(state.editor.text().contains('Z'), "{}", state.editor.text());
    assert!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .draft_source()
            .contains('Z')
    );
}

#[test]
fn a_second_command_is_refused_while_one_is_in_flight() {
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Alpha\n\none commit\n")
        .expect("draft");
    let _first = update(&mut state, Message::Save);
    let generation = state.work.command.generation;
    let _second = update(&mut state, Message::Save);
    assert!(
        state.message.contains("already running"),
        "{}",
        state.message
    );
    assert_eq!(state.work.command.generation, generation);
    let subject = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    deliver_command(&mut state, subject);
    assert!(state.work.command.instruction.is_none());
    assert!(state.message.contains("committed"), "{}", state.message);
}

#[test]
fn failed_background_save_reports_the_error_and_keeps_the_draft() {
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Alpha\n:entity-id!:\n")
        .expect("draft");
    let _task = update(&mut state, Message::Save);
    let subject = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    deliver_command(&mut state, subject);
    assert!(state.work.command.instruction.is_none());
    assert!(!state.message.contains("committed"), "{}", state.message);
    assert!(!state.message.is_empty());
    assert!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .state()
            .draft
            .is_some()
    );
}

#[test]
fn a_failed_refresh_clears_the_cached_panels_and_keeps_the_note() {
    // When the current state cannot be established, panels derived from the
    // earlier state may not stay on screen; a transient failure is not an
    // erasure, so the open note and its text stay.
    let (temp, mut state) = demo_state();
    let alpha = note_document(&state, "Alpha");
    let _ = update(&mut state, Message::OpenNote(alpha));
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Alpha\n\nsecret phrase\n")
        .expect("draft");
    let _ = update(&mut state, Message::Save);
    state.note_filter = "secret phrase".to_owned();
    let _ = update(&mut state, Message::SearchNotes);
    assert!(
        state
            .search
            .as_ref()
            .is_some_and(|search| !search.hits.is_empty()),
        "the search control case must find the snippet first"
    );
    let ledger = temp.path().join(mneme_store::LEDGER_FILE);
    let moved = temp.path().join("ledger.moved");
    std::fs::rename(&ledger, &moved).expect("hide the ledger");
    let _ = update(&mut state, Message::Refresh);
    std::fs::rename(&moved, &ledger).expect("restore the ledger");
    assert!(
        state.search.is_none(),
        "search results survived a failed refresh"
    );
    assert!(
        state.search_message.contains("refresh failed"),
        "{}",
        state.search_message
    );
    let controller = state.controller.as_ref().expect("controller");
    assert!(controller.state().unavailable.is_none());
    assert!(state.editor.text().contains("secret phrase"));
}

#[test]
fn a_failed_create_keeps_the_typed_title_and_a_created_title_is_cleared() {
    let (_temp, mut state) = demo_state();
    state.new_note_title = "Alpha".to_owned();
    let _ = update(&mut state, Message::CreateNote);
    assert!(
        state.message.contains("already exists"),
        "{}",
        state.message
    );
    assert_eq!(
        state.new_note_title, "Alpha",
        "a refused title must stay in the field so it can be corrected"
    );
    state.new_note_title = "Reading list".to_owned();
    let _ = update(&mut state, Message::CreateNote);
    assert!(state.new_note_title.is_empty(), "{}", state.new_note_title);
}

#[test]
fn a_title_typed_during_a_background_create_is_not_cleared() {
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    state.new_note_title = "Reading list".to_owned();
    let _create = update(&mut state, Message::CreateNote);
    // The command was refused or is still running: the field is untouched.
    assert_eq!(state.new_note_title, "Reading list");
    state.new_note_title = "Second idea".to_owned();
    let subject = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    deliver_command(&mut state, subject);
    assert_eq!(state.new_note_title, "Second idea");
}

#[test]
fn a_failed_draft_action_is_reported_beside_the_draft_controls() {
    let (_temp, mut state) = demo_state();
    let header = state.message.clone();
    // There is no draft, so a rebase is refused.
    let _ = update(&mut state, Message::RebaseDraft);
    assert!(
        state.settings_message.contains("no unsaved draft"),
        "{}",
        state.settings_message
    );
    assert_eq!(state.message, header, "the header message was overwritten");
}

#[test]
fn a_failed_rename_is_reported_in_the_note_settings() {
    let (_temp, mut state) = demo_state();
    let header = state.message.clone();
    state.rename_title = String::new();
    state.rename_path = "alpha.adoc".to_owned();
    let _ = update(&mut state, Message::RenameNote);
    assert!(
        state.settings_message.contains("title is required"),
        "{}",
        state.settings_message
    );
    assert_eq!(state.message, header, "the header message was overwritten");
}

/// Select the first authored cell of the loaded table page.
fn select_authored_cell(state: &mut State) -> (mneme_core::RecordId, String) {
    let page = state.table.clone().expect("table page");
    let (row, column) = page
        .rows
        .iter()
        .find_map(|row| {
            row.cells
                .iter()
                .find(|cell| cell.mapping.is_some())
                .map(|cell| (row.canonical, cell.column.clone()))
        })
        .expect("an authored cell");
    let _ = update(
        state,
        Message::TableCell {
            row,
            column: column.clone(),
        },
    );
    (row, column)
}

#[test]
fn a_table_cell_commit_is_reported_in_the_table_panel() {
    let (_temp, mut state) = model_state();
    state.context_tab = ContextTab::Engine;
    reload_table(&mut state);
    let (row, column) = select_authored_cell(&mut state);
    let header = state.message.clone();
    let _ = update(&mut state, Message::TableValue("carol".to_owned()));
    let _ = update(&mut state, Message::CommitTableCell);
    assert!(
        state.table_message.contains("at revision"),
        "{}",
        state.table_message
    );
    assert_eq!(state.message, header, "the header message was overwritten");
    let page = state.table.as_ref().expect("reloaded table page");
    assert_eq!(page.cell(row, &column).expect("cell").display, "carol");
}

#[test]
fn a_failed_table_cell_commit_is_reported_in_the_table_panel() {
    let (_temp, mut state) = model_state();
    state.context_tab = ContextTab::Engine;
    reload_table(&mut state);
    let _selected = select_authored_cell(&mut state);
    let header = state.message.clone();
    // The page the edit names is from an older revision: another commit landed.
    let vault = state.vault.clone().expect("vault");
    vault
        .create_note("Gamma", mneme_notes::Format::AsciiDoc)
        .expect("external commit");
    let _ = update(&mut state, Message::TableValue("carol".to_owned()));
    let _ = update(&mut state, Message::CommitTableCell);
    assert!(
        !state.table_message.contains("at revision"),
        "{}",
        state.table_message
    );
    assert!(!state.table_message.is_empty());
    assert_eq!(state.message, header, "the header message was overwritten");
}

/// Advance the erasure generation of the shell's workspace from outside it.
fn advance_generation(state: &State) {
    let mut workspace = mneme_store::Workspace::open(
        state.vault.as_ref().expect("vault").root(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    workspace.advance_eligibility_barrier().expect("barrier");
}

/// Open Alpha, commit a phrase and leave a search and a recall response for it
/// on screen.
fn state_with_cached_phrase() -> (tempfile::TempDir, State) {
    let (temp, mut state) = demo_state();
    let alpha = note_document(&state, "Alpha");
    let _ = update(&mut state, Message::OpenNote(alpha));
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Alpha\n\nsecret phrase\n")
        .expect("draft");
    let _ = update(&mut state, Message::Save);
    state.note_filter = "secret phrase".to_owned();
    let _ = update(&mut state, Message::SearchNotes);
    assert!(
        state
            .search
            .as_ref()
            .is_some_and(|search| !search.hits.is_empty()),
        "the search control case must find the snippet first"
    );
    (temp, state)
}

#[test]
fn a_command_that_crosses_an_erasure_generation_clears_cached_content() {
    // DesktopAudit-1: the periodic poll is not the only way the shell learns
    // of a new generation. A command that runs after the change returns a
    // controller at the new generation, and the poll then sees no difference.
    let (_temp, mut state) = state_with_cached_phrase();
    let before = state
        .controller
        .as_ref()
        .expect("controller")
        .state()
        .generation;
    let draft = "= Alpha\n\nsecret phrase\n\nmore\n";
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft(draft)
        .expect("pre-barrier draft");
    state.editor = iced::widget::text_editor::Content::with_text(draft);
    advance_generation(&state);
    let mut stale_controller = state.controller.as_ref().expect("controller").clone();
    assert!(matches!(
        stale_controller.set_draft("= Alpha\n\npost-barrier edit\n"),
        Err(mneme_desktop::model::UiError::Store(
            mneme_store::Failure::BarrierAdvanced { pinned, current }
        )) if pinned == before && current == before.saturating_add(1)
    ));
    let _ = update(&mut state, Message::Save);
    // The model refuses the save, reloads the document at the new generation
    // and keeps the draft.
    assert!(
        state.message.contains("generation changed"),
        "{}",
        state.message
    );
    let generation = state
        .controller
        .as_ref()
        .expect("controller")
        .state()
        .generation;
    assert_ne!(
        generation, before,
        "the control case must cross a generation"
    );
    assert!(
        state.search.is_none(),
        "search snippets survived a command across an erasure generation"
    );
    assert!(
        state.search_message.contains("cleared"),
        "{}",
        state.search_message
    );
    assert!(
        state
            .links
            .as_ref()
            .is_some_and(|links| links.metadata.generation == generation),
        "links must be rebuilt at the current generation"
    );
    assert_eq!(
        state.editor.text(),
        draft,
        "the unsaved draft left the editor"
    );
}

#[test]
fn opening_a_note_across_an_erasure_generation_clears_recall_responses() {
    // A note load replaces every pane except the recall responses, which are
    // not tied to the open note.
    let (_temp, mut state) = state_with_cached_phrase();
    state.recall_message = "1 response".to_owned();
    let beta = note_document(&state, "Beta");
    let _ = update(&mut state, Message::OpenNote(beta));
    assert_eq!(
        state.recall_message, "1 response",
        "a note load within one generation must keep recall responses"
    );
    advance_generation(&state);
    let alpha = note_document(&state, "Alpha");
    let _ = update(&mut state, Message::OpenNote(alpha));
    assert!(
        state.recall_message.contains("cleared"),
        "{}",
        state.recall_message
    );
    assert!(state.search.is_none());
}

/// A window state over an existing workspace that holds no notes.
fn empty_workspace_config() -> (tempfile::TempDir, Config) {
    let temp = tempfile::tempdir().expect("temp");
    mneme_store::Workspace::create(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let config = Config {
        workspace: temp.path().to_path_buf(),
        scope: parse_scope("project:cedar").expect("scope"),
        document: None,
        is_folder: false,
        settings: None,
    };
    (temp, config)
}

#[test]
fn the_periodic_poll_is_silent_without_an_open_note() {
    // The poll runs every two seconds: with no note open it has nothing to
    // compare and must not write a status.
    let (_temp, config) = empty_workspace_config();
    let mut state = State::new(config);
    assert!(state.controller.is_none());
    let message = state.message.clone();
    let _ = update(&mut state, Message::Revalidate);
    assert_eq!(state.message, message);
    assert!(
        state.work.load_status.is_empty(),
        "{}",
        state.work.load_status
    );
}

#[test]
fn the_window_starts_before_the_workspace_is_opened() {
    // Opening a workspace can run recovery over all of it, so the running
    // window dispatches it instead of blocking before the first frame.
    let (_temp, state_config) = {
        let (temp, state) = demo_state();
        let config = Config {
            workspace: temp.path().to_path_buf(),
            scope: parse_scope("project:cedar").expect("scope"),
            document: None,
            is_folder: false,
            settings: None,
        };
        drop(state);
        (temp, config)
    };
    let (mut state, _task) = State::with_dispatch(state_config.clone(), LoadDispatch::Background);
    assert!(
        state.vault.is_none(),
        "the workspace was opened before the window started"
    );
    assert!(state.message.contains("opening"), "{}", state.message);
    // Nothing else can run until the workspace is open, and the poll is silent.
    let _ = update(&mut state, Message::Revalidate);
    assert!(state.message.contains("opening"), "{}", state.message);
    deliver_boot(&mut state, state_config);
    assert!(state.vault.is_some());
    assert_eq!(state.notes.len(), 2);
    let document = match state.work.load_wait {
        LoadWait::Note(document) => Some(document),
        LoadWait::Idle | LoadWait::Panels => None,
    }
    .expect("the first note was requested");
    let generation = state.work.load_generation;
    deliver_note_load(&mut state, document, generation);
    assert!(state.controller.is_some());
    assert!(state.message.contains("opened"), "{}", state.message);
}

#[test]
fn a_workspace_that_cannot_be_opened_is_reported_after_a_background_start() {
    let temp = tempfile::tempdir().expect("temp");
    let blocked = temp.path().join("not-a-directory");
    std::fs::write(&blocked, b"file").expect("file");
    let config = Config {
        workspace: blocked,
        scope: parse_scope("project:cedar").expect("scope"),
        document: None,
        is_folder: false,
        settings: None,
    };
    let (mut state, _task) = State::with_dispatch(config.clone(), LoadDispatch::Background);
    deliver_boot(&mut state, config);
    assert!(state.vault.is_none());
    assert!(state.message.contains("workspace"), "{}", state.message);
    assert!(!state.message.contains("opening"), "{}", state.message);
}

/// Run the startup read a background dispatch would run and deliver its message.
fn deliver_boot(state: &mut State, config: Config) {
    let message = Message::Booted {
        result: Delivery::new(boot(config)),
    };
    let clone = message.clone();
    let _ = update(state, clone);
    let _ = update(state, message);
}

/// Width of the surface the real-widget key tests dispatch on.
const KEY_SURFACE_WIDTH: u32 = 1360;
/// Height of the surface the real-widget key tests dispatch on.
const KEY_SURFACE_HEIGHT: u32 = 860;

/// One character key press as the window delivers it.
fn key_press(
    character: &str,
    modifiers: iced::keyboard::Modifiers,
    text: Option<&str>,
) -> iced::Event {
    iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
        key: iced::keyboard::Key::Character(character.into()),
        modified_key: iced::keyboard::Key::Character(character.into()),
        physical_key: iced::keyboard::key::Physical::Unidentified(
            iced::keyboard::key::NativeCode::Unidentified,
        ),
        location: iced::keyboard::Location::Standard,
        modifiers,
        text: text.map(Into::into),
        repeat: false,
    })
}

/// Click `point` and then deliver `key` to the real widget tree of the shell.
fn click_then_press(state: &State, point: iced::Point, key: iced::Event) -> Vec<Message> {
    let mut surface = iced_widgets::headless::HeadlessSurface::new(
        KEY_SURFACE_WIDTH,
        KEY_SURFACE_HEIGHT,
        iced::Color::WHITE,
    )
    .expect("headless surface");
    let events = [
        iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
            iced::mouse::Button::Left,
        )),
        key,
    ];
    surface.dispatch(view(state), &events, iced::mouse::Cursor::Available(point))
}

/// Find a point in column `x` where a click focuses a field that takes a plain
/// character, so the tests do not depend on exact layout positions.
fn field_point(state: &State, x: f32, is_typed: impl Fn(&Message) -> bool) -> iced::Point {
    let plain = || key_press("z", iced::keyboard::Modifiers::empty(), Some("z"));
    (8..80)
        .map(|step| iced::Point::new(x, step as f32 * 10.0))
        .find(|point| {
            click_then_press(state, *point, plain())
                .iter()
                .any(&is_typed)
        })
        .expect("a field that accepts typed text in this column")
}

fn is_filter_input(message: &Message) -> bool {
    matches!(message, Message::NoteFilter(_))
}

fn is_editor_insert(message: &Message) -> bool {
    matches!(
        message,
        Message::Edit(iced::widget::text_editor::Action::Edit(
            iced::widget::text_editor::Edit::Insert(_)
        )) | Message::Editor(editing::EditorMessage::PartAction(
            iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Insert(_))
        ))
    )
}

/// The demo shell with the note's end open in the rendered view, so a part
/// editor is on screen.
fn writing_state() -> (tempfile::TempDir, State) {
    let (temp, mut state) = demo_state();
    let _ = update(&mut state, Message::Editor(editing::EditorMessage::EditEnd));
    assert!(
        state.editing.active_part.is_some(),
        "the end of the note is open"
    );
    (temp, state)
}

fn is_shortcut(message: &Message) -> bool {
    matches!(message, Message::Keyboard(_))
}

#[test]
fn an_alt_chord_is_a_shortcut_and_is_not_typed_into_a_focused_field() {
    // The window delivers Alt+1 with the text "1". The focused filter field
    // must not receive it, and the shortcut must fire.
    let (_temp, state) = demo_state();
    let filter = field_point(&state, 140.0, is_filter_input);
    let messages = click_then_press(
        &state,
        filter,
        key_press("1", iced::keyboard::Modifiers::ALT, Some("1")),
    );
    assert!(
        !messages.iter().any(is_filter_input),
        "Alt+1 was typed into the filter field: {messages:?}"
    );
    assert!(
        messages.iter().any(is_shortcut),
        "Alt+1 did not reach the shortcut handler: {messages:?}"
    );
}

#[test]
fn a_control_digit_chord_is_a_shortcut_and_is_not_typed_into_the_editor() {
    // The window delivers Ctrl+2 with the text "2" on X11. The focused source
    // editor must not insert it into the note.
    let (_temp, state) = writing_state();
    let editor = field_point(&state, 450.0, is_editor_insert);
    let messages = click_then_press(
        &state,
        editor,
        key_press("2", iced::keyboard::Modifiers::CTRL, Some("2")),
    );
    assert!(
        !messages.iter().any(is_editor_insert),
        "Ctrl+2 was inserted into the note: {messages:?}"
    );
    assert!(
        messages.iter().any(is_shortcut),
        "Ctrl+2 did not reach the shortcut handler: {messages:?}"
    );
}

#[test]
fn a_plain_character_is_still_typed_and_is_not_a_shortcut() {
    let (_temp, state) = writing_state();
    let editor = field_point(&state, 450.0, is_editor_insert);
    let messages = click_then_press(
        &state,
        editor,
        key_press("1", iced::keyboard::Modifiers::empty(), Some("1")),
    );
    assert!(messages.iter().any(is_editor_insert), "{messages:?}");
    assert!(!messages.iter().any(is_shortcut), "{messages:?}");
}

#[test]
fn refresh_reports_why_it_ran() {
    let (_temp, mut state) = demo_state();
    let _ = update(&mut state, Message::Refresh);
    assert_eq!(state.message, "reloaded the note");
    let vault = state.vault.clone().expect("vault");
    vault
        .create_note("Gamma", mneme_notes::Format::AsciiDoc)
        .expect("external commit");
    let _ = update(&mut state, Message::Revalidate);
    assert_eq!(state.message, "updated to the vault's latest revision");
}

#[test]
fn save_result_for_another_note_does_not_replace_the_open_note() {
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Alpha\n\nslow commit\n")
        .expect("draft");
    let alpha = note_document(&state, "Alpha");
    let _save = update(&mut state, Message::Save);
    // The background task owns the Alpha controller as it was at dispatch.
    let dispatched = state.controller.clone();
    let beta = note_document(&state, "Beta");
    let _open = update(&mut state, Message::OpenNote(beta));
    let beta_generation = state.work.load_generation;
    deliver_note_load(&mut state, beta, beta_generation);
    deliver_command_from(&mut state, Some(alpha), dispatched);
    assert_eq!(
        state.controller.as_ref().expect("controller").state().title,
        "Beta"
    );
    assert!(
        state.message.contains("no longer open"),
        "{}",
        state.message
    );
}

#[test]
fn an_index_read_in_flight_does_not_repopulate_after_an_erasure_generation_change() {
    // DesktopAudit-1: content read before the generation changed must not
    // come back on screen after the caches were cleared. The note index holds
    // committed source text, and search and links are derived from it.
    let (_temp, mut state) = demo_state();
    let alpha = note_document(&state, "Alpha");
    let _ = update(&mut state, Message::OpenNote(alpha));
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Alpha\n\nsecret phrase\n")
        .expect("draft");
    let _ = update(&mut state, Message::Save);
    state.work.dispatch = LoadDispatch::Background;
    let _index = reads::begin_read(&mut state, reads::ReadKind::Notes, None);
    let index_generation = state.work.reads.generation(reads::ReadKind::Notes);
    let mut workspace = mneme_store::Workspace::open(
        state.vault.as_ref().expect("vault").root(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    workspace.advance_eligibility_barrier().expect("barrier");
    let _revalidate = update(&mut state, Message::Revalidate);
    let metadata_generation = state.work.reads.generation(reads::ReadKind::Metadata);
    deliver_read(
        &mut state,
        reads::ReadKind::Metadata,
        metadata_generation,
        None,
    );
    assert!(
        state.index.is_none(),
        "the generation change kept the index of the older generation"
    );
    deliver_read(&mut state, reads::ReadKind::Notes, index_generation, None);
    assert!(
        state.index.is_none(),
        "an index read that started before the generation change was installed"
    );
    state.note_filter = "secret phrase".to_owned();
    let _search = update(&mut state, Message::SearchNotes);
    assert!(state.search.is_none(), "search ran over a superseded index");
    assert!(
        state.search_message.contains("index is still loading"),
        "{}",
        state.search_message
    );
}

#[test]
fn an_evidence_read_supersedes_a_pending_claim_read() {
    // Both reads fill the one inspector panel: the older request must not
    // replace the newer one just because it is of the other kind.
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    let claim = mneme_core::RecordId::from_bytes([0x11; 16]);
    let evidence = mneme_core::RecordId::from_bytes([0x22; 16]);
    let _claim = update(&mut state, Message::InspectClaim(claim));
    let claim_generation = state.work.reads.generation(reads::ReadKind::Claim);
    let _evidence = update(&mut state, Message::InspectEvidence(evidence));
    assert!(
        state.claim_message.contains("evidence inspector"),
        "{}",
        state.claim_message
    );
    deliver_read(
        &mut state,
        reads::ReadKind::Claim,
        claim_generation,
        Some(claim),
    );
    assert!(
        state
            .claim_message
            .contains("loading the evidence inspector"),
        "the older claim read replaced the pending evidence read: {}",
        state.claim_message
    );
}

#[test]
fn a_superseded_inspector_read_is_ignored() {
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    let first = mneme_core::RecordId::from_bytes([0x11; 16]);
    let second = mneme_core::RecordId::from_bytes([0x22; 16]);
    let _first = update(&mut state, Message::InspectClaim(first));
    let first_generation = state.work.reads.generation(reads::ReadKind::Claim);
    assert!(
        state.claim_message.contains("loading"),
        "{}",
        state.claim_message
    );
    let _second = update(&mut state, Message::InspectClaim(second));
    deliver_read(
        &mut state,
        reads::ReadKind::Claim,
        first_generation,
        Some(first),
    );
    assert!(
        state.claim_message.contains("loading"),
        "{}",
        state.claim_message
    );
    let generation = state.work.reads.generation(reads::ReadKind::Claim);
    deliver_read(&mut state, reads::ReadKind::Claim, generation, Some(second));
    assert!(
        !state.claim_message.contains("loading"),
        "{}",
        state.claim_message
    );
    assert!(state.claim_inspector.is_none());
}

#[test]
fn a_cancelled_note_list_read_is_dropped() {
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    let notes = state.notes.len();
    let _read = update(&mut state, Message::Revalidate);
    let _ = update(&mut state, Message::Escape);
    let generation = state.work.reads.generation(reads::ReadKind::Notes);
    deliver_read(&mut state, reads::ReadKind::Notes, generation, None);
    assert_eq!(state.notes.len(), notes);
    assert!(state.notes_message.is_empty(), "{}", state.notes_message);
}

#[test]
fn revalidation_without_changes_dispatches_nothing() {
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    let message = state.message.clone();
    let _read = update(&mut state, Message::Revalidate);
    let generation = state.work.reads.generation(reads::ReadKind::Metadata);
    deliver_read(&mut state, reads::ReadKind::Metadata, generation, None);
    assert!(state.work.command.instruction.is_none());
    assert_eq!(state.message, message);
}

/// Forget one note's retained source through the retention engine.
fn forget_document(root: &std::path::Path, document: mneme_core::RecordId) {
    let mut workspace = mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let source = mneme_doc::Documents::new(&mut workspace)
        .document(document)
        .expect("document")
        .source
        .source;
    let base = workspace.current_revision().expect("base");
    mneme_retention::Engine::new(&mut workspace)
        .execute(mneme_retention::Request {
            actor: "ui-test".to_owned(),
            scope: parse_scope("project:cedar").expect("scope"),
            base_revision: base,
            idempotency_key: "forget-alpha".to_owned(),
            operation: mneme_retention::OperationKind::Forget,
            selector: mneme_retention::Selector::Source(source),
            effective: None,
            policy: mneme_retention::Policy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        })
        .expect("forget");
}

/// Prepare a note whose committed source holds a unique phrase.
fn erased_phrase_state(is_background: bool) -> (tempfile::TempDir, State, String) {
    let (temp, mut state) = demo_state();
    let phrase = "zz-erased-phrase-zz".to_owned();
    let body = format!("= Alpha\n\n{phrase}\n");
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft(body.as_str())
        .expect("draft");
    let _ = update(&mut state, Message::Save);
    let root = state.vault.as_ref().expect("vault").root().to_path_buf();
    forget_document(&root, note_document(&state, "Alpha"));
    state.work.dispatch = if is_background {
        LoadDispatch::Background
    } else {
        LoadDispatch::Inline
    };
    (temp, state, phrase)
}

#[test]
fn erased_open_note_leaves_the_screen_inline() {
    let (_temp, mut state, phrase) = erased_phrase_state(false);
    let _ = update(&mut state, Message::Revalidate);
    let controller = state.controller.as_ref().expect("controller");
    assert!(controller.state().unavailable.is_some());
    assert!(
        !state.editor.text().contains(&phrase),
        "{}",
        state.editor.text()
    );
    assert!(!controller.state().source.contains(&phrase));
    assert!(
        !controller
            .state()
            .cached_snippets
            .iter()
            .any(|snippet| snippet.contains(&phrase))
    );
    assert!(!format!("{:?}", state.preview).contains(&phrase));
    assert!(!format!("{:?}", state.links).contains(&phrase));
    assert!(!format!("{:?}", state.search).contains(&phrase));
}

#[test]
fn erased_open_note_leaves_the_screen_in_the_background() {
    let (_temp, mut state, phrase) = erased_phrase_state(true);
    let _read = update(&mut state, Message::Revalidate);
    let generation = state.work.reads.generation(reads::ReadKind::Metadata);
    deliver_read(&mut state, reads::ReadKind::Metadata, generation, None);
    let subject = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    deliver_command(&mut state, subject);
    let controller = state.controller.as_ref().expect("controller");
    assert!(controller.state().unavailable.is_some());
    assert!(
        !state.editor.text().contains(&phrase),
        "{}",
        state.editor.text()
    );
    assert!(!controller.state().source.contains(&phrase));
}

#[test]
fn typing_during_a_background_revalidation_refresh_stays() {
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    let vault = state.vault.clone().expect("vault");
    vault
        .create_note("Gamma", mneme_notes::Format::AsciiDoc)
        .expect("external commit");
    let _read = update(&mut state, Message::Revalidate);
    let generation = state.work.reads.generation(reads::ReadKind::Metadata);
    deliver_read(&mut state, reads::ReadKind::Metadata, generation, None);
    assert!(
        state.work.command.instruction.is_some(),
        "the revision change did not refresh"
    );
    // The background task owns the controller as it was at dispatch.
    let dispatched = state.controller.clone();
    let _edit = update(
        &mut state,
        Message::Edit(iced::widget::text_editor::Action::Edit(
            iced::widget::text_editor::Edit::Insert('Q'),
        )),
    );
    let subject = state
        .controller
        .as_ref()
        .map(|controller| controller.state().document);
    deliver_command_from(&mut state, subject, dispatched);
    assert!(state.editor.text().contains('Q'), "{}", state.editor.text());
    assert!(
        state
            .controller
            .as_ref()
            .expect("controller")
            .draft_source()
            .contains('Q')
    );
}

#[test]
fn failed_command_for_another_note_reports_the_failure() {
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Alpha\n:entity-id!:\n")
        .expect("draft");
    let alpha = note_document(&state, "Alpha");
    let _save = update(&mut state, Message::Save);
    // The background task owns the Alpha controller as it was at dispatch.
    let dispatched = state.controller.clone();
    let beta = note_document(&state, "Beta");
    let _open = update(&mut state, Message::OpenNote(beta));
    let generation = state.work.load_generation;
    deliver_note_load(&mut state, beta, generation);
    deliver_command_from(&mut state, Some(alpha), dispatched);
    assert_eq!(
        state.controller.as_ref().expect("controller").state().title,
        "Beta"
    );
    assert!(state.message.contains("failed"), "{}", state.message);
    assert!(!state.message.contains("finished"), "{}", state.message);
}

#[test]
fn revalidation_while_a_command_runs_dispatches_nothing() {
    let (_temp, mut state) = demo_state();
    state.work.dispatch = LoadDispatch::Background;
    state
        .controller
        .as_mut()
        .expect("controller")
        .set_draft("= Alpha\n\ncommitted after a while\n")
        .expect("draft");
    let _save = update(&mut state, Message::Save);
    let generation = state.work.command.generation;
    let message = state.message.clone();
    let mark = state.work.command.edit_mark;
    let _poll = update(&mut state, Message::Revalidate);
    assert_eq!(state.work.command.generation, generation);
    assert_eq!(state.message, message);
    assert_eq!(state.work.command.edit_mark, mark);
}

fn draft_source(state: &State) -> Option<String> {
    state
        .controller
        .as_ref()
        .expect("controller")
        .state()
        .draft
        .as_ref()
        .map(|draft| draft.source.clone())
}

#[test]
fn the_inbox_lists_and_settles_what_a_sync_tool_left() {
    let temp = tempfile::tempdir().expect("temp");
    let folder = temp.path();
    let copy = "Beds.sync-conflict-20260501-101010-ABCDEFG.md";
    std::fs::write(folder.join("Beds.md"), "# Beds\n\nPeas.\n").expect("beds");
    std::fs::write(folder.join(copy), "# Beds\n\nBeans.\n").expect("copy");
    std::fs::write(
        folder.join("Plan.md"),
        "# Plan\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> other\n",
    )
    .expect("plan");
    let mut state = State::new(Config {
        workspace: folder.to_path_buf(),
        scope: parse_scope("project:cedar").expect("scope"),
        document: None,
        is_folder: true,
        settings: None,
    });
    let copies: Vec<&str> = state
        .conflicts
        .iter()
        .map(|item| item.conflict.copy.as_str())
        .collect();
    assert_eq!(copies, vec![copy]);
    let unmerged: Vec<&str> = state
        .unmerged
        .iter()
        .map(|note| note.title.as_str())
        .collect();
    assert_eq!(unmerged, vec!["Plan"]);

    let syncing = |state: &mut State, action: navigation::Syncing| {
        let _ = update(state, Message::Syncing(action));
    };
    syncing(&mut state, navigation::Syncing::Compare(copy.to_owned()));
    assert_eq!(state.compared_copy.as_deref(), Some(copy));
    let old_review = state.conflicts[0].review().expect("compare").clone();
    std::fs::write(folder.join(copy), "# Beds\n\nNew beans.\n").expect("update copy");
    syncing(
        &mut state,
        navigation::Syncing::Settle(
            Box::new(old_review.clone()),
            mneme_desktop::notes::folder::Resolution::KeepCurrent,
        ),
    );
    assert!(state.message.contains("changed since the comparison"));
    let review = state.conflicts[0]
        .review()
        .expect("refreshed comparison")
        .clone();
    assert_ne!(review, old_review);
    syncing(
        &mut state,
        navigation::Syncing::Settle(
            Box::new(review),
            mneme_desktop::notes::folder::Resolution::UseOther,
        ),
    );
    assert_eq!(state.message, "Beds.md now holds the other version");
    assert!(state.conflicts.is_empty());
    assert_eq!(state.compared_copy, None);
    assert_eq!(
        std::fs::read_to_string(folder.join("Beds.md")).expect("beds"),
        "# Beds\n\nNew beans.\n"
    );
    assert!(!folder.join(copy).exists());
    syncing(
        &mut state,
        navigation::Syncing::Settle(
            Box::new(old_review),
            mneme_desktop::notes::folder::Resolution::KeepCurrent,
        ),
    );
    assert!(state.message.contains("review the current versions"));
    syncing(&mut state, navigation::Syncing::IgnoreWorkspace);
    assert_eq!(
        state.message,
        "the workspace has rules in .gitignore and .stignore"
    );
}

#[test]
fn forgetting_a_missing_note_needs_its_own_confirmation() {
    let directory = tempfile::tempdir().expect("folder");
    let root = directory.path();
    let missing = root.join("Beds.md");
    std::fs::write(&missing, "# Beds\nPeas.\n").expect("note");
    let config = || Config {
        workspace: root.to_path_buf(),
        scope: parse_scope("project:cedar").expect("scope"),
        document: None,
        is_folder: true,
        settings: None,
    };
    let before = State::new(config());
    assert!(before.controller.is_some());
    drop(before);
    std::fs::remove_file(missing).expect("remove working file");
    let mut state = State::new(config());
    navigate(&mut state, navigation::Action::OpenInbox);
    let review = state.missing_files.first().expect("missing in Inbox");
    let action = |choice| {
        Message::Syncing(navigation::Syncing::Missing(
            Box::new(review.clone()),
            choice,
        ))
    };
    let ask = action(navigation::MissingChoice::AskForget);
    let confirm = action(navigation::MissingChoice::ConfirmForget);
    drop(update(&mut state, confirm.clone()));
    assert_eq!(state.missing_files.len(), 1);
    drop(update(&mut state, ask.clone()));
    assert!(state.missing_confirmation.is_some());
    drop(update(
        &mut state,
        Message::Syncing(navigation::Syncing::CancelMissingForget),
    ));
    drop(update(&mut state, confirm.clone()));
    assert_eq!(state.missing_files.len(), 1);
    drop(update(&mut state, ask));
    drop(update(&mut state, confirm));
    assert!(state.missing_files.is_empty());
    assert!(state.message.contains("forgotten"));
}

fn edit_part(state: &mut State, index: usize) {
    let _ = update(
        state,
        Message::Editor(editing::EditorMessage::EditPart(index)),
    );
}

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
            _ => None,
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
        .find_map(|block| match block {
            mneme_desktop::preview::Block::Query { key, .. } => Some(key.clone()),
            _ => None,
        })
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
    let fake_outcome = mneme_desktop::model::cluster::EdgeDecisionOutcome {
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
            mneme_desktop::model::cluster::ClusterMode::Proposals,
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
