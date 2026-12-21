//! Headless integration tests for the AccessKit-aligned desktop semantic
//! accessibility tree, keyboard focus traversal, live announcements,
//! strict tree validation, and WCAG 3:1 focus-ring / 4.5:1 text contrast gate.
#![allow(clippy::expect_used)]

use mneme_desktop::shell::accessibility::{
    AccessKitBridge, ContextTabKey, FocusControl, FocusStep, GraphScopeKey, HeadlessShell,
    LivePoliteness, MIN_NON_TEXT_CONTRAST, Node, NodeAction, NodeId, NodeState, RecordingBridge,
    Role, ViolationKind, audit_contrast, validate_tree,
};

const TEST_SCOPE: &str = "project:cedar";
const SEED_ACTOR: &str = "a11y-test";
const PROPOSAL_ACTOR: &str = "agent-reviewer";

fn seeded_workspace() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");
    let vault =
        mneme_desktop::notes::Vault::ensure(dir.path(), SEED_ACTOR, scope.clone()).expect("vault");

    let alpha = vault
        .create_note("Alpha Architecture", mneme_notes::Format::Markdown)
        .expect("alpha note");
    let mut controller = vault.open_note(alpha).expect("open alpha");
    controller
        .set_draft(
            "# Alpha Architecture\n\n## Goals\n\n- [ ] Verify focus order\n- [x] Verify contrast\n\nSee [[Beta Notes]].\n",
        )
        .expect("draft alpha");
    controller.save_draft().expect("save alpha");

    let beta = vault
        .create_note("Beta Notes", mneme_notes::Format::Markdown)
        .expect("beta note");
    let mut beta_ctrl = vault.open_note(beta).expect("open beta");
    beta_ctrl
        .set_draft("# Beta Notes\n\nLinked from [[Alpha Architecture]].\n")
        .expect("draft beta");
    beta_ctrl.save_draft().expect("save beta");

    // Seed one real pending proposal so the Inbox review surface has live proposal items & actions.
    let mut workspace = mneme_store::Workspace::open(
        dir.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("open workspace");
    let source = mneme_doc::Documents::new(&mut workspace)
        .document(alpha)
        .expect("alpha doc")
        .source;
    let entity_draft = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: mneme_core::fixtures::entity_id(),
        revision_id: mneme_core::RevisionId::from_bytes([0x40; 16]),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::fixtures::entity().payload,
    };
    let assertion = mneme_core::RecordId::from_bytes([0x41; 16]);
    let evidence = mneme_core::RecordId::from_bytes([0x42; 16]);
    let span = mneme_core::SourceSpan::new(0, 6).expect("span");
    let assertion_draft = mneme_memory::build_proposed_assertion(
        assertion,
        mneme_core::RevisionId::from_bytes([0x41; 16]),
        &scope,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: "accessibility-support",
            value: mneme_core::Value::string("keyboard-navigation"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_memory::Origin::AuthoredStatement,
            asserted_by: PROPOSAL_ACTOR,
            valid_time: mneme_core::ValidTime::since(mneme_core::Timestamp::from_nanos(10)),
            evidence: &[mneme_core::Reference::local(
                evidence,
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    let evidence_draft = mneme_memory::build_evidence(
        evidence,
        mneme_core::RevisionId::from_bytes([0x42; 16]),
        &scope,
        mneme_memory::EvidenceOptions {
            assertion,
            source: source.source,
            source_revision: source.revision,
            span: Some(span),
            anchor: None,
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_memory::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .commit(mneme_memory::Batch {
            actor: PROPOSAL_ACTOR.to_owned(),
            scope,
            idempotency_key: "a11y-seed-proposal".to_owned(),
            records: vec![entity_draft, assertion_draft, evidence_draft],
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })
        .expect("seed proposal");

    dir
}

fn assert_tree_valid(shell: &HeadlessShell, context: &str) {
    let tree = shell.accessibility_tree();
    let violations = validate_tree(&tree);
    assert!(
        violations.is_empty(),
        "{context}: expected zero accessibility violations, got {violations:?}"
    );
}

#[test]
fn every_primary_desktop_mode_projects_a_valid_semantic_tree() {
    let dir = seeded_workspace();
    let mut shell = HeadlessShell::open(dir.path(), TEST_SCOPE).expect("open shell");

    // 1. Notes / Rendered & Source Editor mode (including dirty state & headings & tasks)
    assert_tree_valid(&shell, "initial boot");
    if !shell.is_rendered_mode() {
        shell.toggle_source_view();
    }
    assert!(shell.is_rendered_mode());
    let rendered_tree = shell.accessibility_tree();
    assert_tree_valid(&shell, "rendered note mode");
    assert!(
        rendered_tree
            .find_by_key("mneme.note.rendered-preview")
            .is_some()
    );
    assert!(!rendered_tree.nodes_with_role(Role::CheckBox).is_empty());
    assert!(!rendered_tree.nodes_with_role(Role::Heading).is_empty());

    shell.toggle_source_view();
    assert!(!shell.is_rendered_mode());
    shell.append_editor_text("\nAdditional accessibility test line.");
    assert!(shell.has_unsaved_draft());
    let source_tree = shell.accessibility_tree();
    assert_tree_valid(&shell, "source editor dirty mode");
    let editor_node = source_tree
        .find_by_key("mneme.focus.editor")
        .expect("editor node");
    assert_eq!(editor_node.role, Role::TextInput);
    assert!(editor_node.state.is_dirty);
    let doc_node = source_tree
        .find_by_key("mneme.note.document")
        .expect("document node");
    assert_eq!(doc_node.role, Role::Document);
    assert!(doc_node.state.is_dirty);

    // 2. Inbox mode with live pending proposal & review actions
    shell.open_inbox();
    assert!(shell.is_inbox_open());
    assert_tree_valid(&shell, "inbox open");
    shell.review_first_proposal();
    let inbox_tree = shell.accessibility_tree();
    assert_tree_valid(&shell, "inbox proposal review");
    assert!(inbox_tree.find_by_key("mneme.inbox.proposals").is_some());
    assert!(inbox_tree.find_by_key("mneme.inbox.accept").is_some());
    assert!(inbox_tree.find_by_key("mneme.inbox.reject").is_some());
    assert!(inbox_tree.find_by_key("mneme.inbox.rationale").is_some());
    shell.close_inbox();

    // 3. Research workspace
    shell.open_research();
    let research_tree = shell.accessibility_tree();
    assert_tree_valid(&shell, "research workspace");
    assert!(
        research_tree
            .find_by_key("mneme.research.heading")
            .is_some()
    );
    assert!(research_tree.find_by_key("mneme.research.filter").is_some());
    shell.close_research();

    // 4. Graph & Cluster Explorer (Cluster, Around, Whole)
    for scope in [
        GraphScopeKey::Cluster,
        GraphScopeKey::Around,
        GraphScopeKey::Whole,
    ] {
        shell.open_graph(scope);
        let graph_tree = shell.accessibility_tree();
        assert_tree_valid(&shell, "graph scope");
        assert!(graph_tree.find_by_key("mneme.graph.scopes").is_some());
    }
    shell.close_graph();

    // 5. Epistemics time-travel explorer
    shell.open_epistemics();
    let epistemics_tree = shell.accessibility_tree();
    assert_tree_valid(&shell, "epistemics explorer");
    assert!(
        epistemics_tree
            .find_by_key("mneme.epistemics.heading")
            .is_some()
    );
    shell.close_epistemics();

    // 6. Memory / Engine panel
    shell.set_context_tab(ContextTabKey::Engine);
    let engine_tree = shell.accessibility_tree();
    assert_tree_valid(&shell, "memory engine workspace");
    assert!(engine_tree.find_by_key("mneme.engine.table").is_some());
    assert!(engine_tree.find_by_key("mneme.engine.recall").is_some());

    // 7. Direction workspace
    shell.set_context_tab(ContextTabKey::Direction);
    let direction_tree = shell.accessibility_tree();
    assert_tree_valid(&shell, "direction workspace");
    assert!(
        direction_tree
            .find_by_key("mneme.direction.modes")
            .is_some()
    );
    assert!(direction_tree.find_by_key("mneme.direction.save").is_some());

    // 8. Media / Voice / Capture panel
    shell.set_context_tab(ContextTabKey::Media);
    let media_tree = shell.accessibility_tree();
    assert_tree_valid(&shell, "media voice capture panel");
    assert!(media_tree.find_by_key("mneme.media.captures").is_some());
    assert!(media_tree.find_by_key("mneme.media.voice-status").is_some());

    // 9. Remaining context tabs (Links, Outline, Properties, Assistant, History, Comments)
    for tab in [
        ContextTabKey::Links,
        ContextTabKey::Outline,
        ContextTabKey::Properties,
        ContextTabKey::Assistant,
        ContextTabKey::History,
        ContextTabKey::Comments,
    ] {
        shell.set_context_tab(tab);
        assert_tree_valid(&shell, tab.label());
    }

    // 10. Command Palette, Quick Switcher, and Export Modal Dialogs
    shell.open_palette();
    let palette_tree = shell.accessibility_tree();
    assert_tree_valid(&shell, "command palette dialog");
    let palette_dialog = palette_tree
        .find_by_key("mneme.dialog.picker")
        .expect("palette dialog");
    assert_eq!(palette_dialog.role, Role::Dialog);
    assert!(palette_dialog.state.is_modal);
    shell.press_escape();

    shell.open_switcher();
    assert_tree_valid(&shell, "quick switcher dialog");
    shell.press_escape();

    shell.open_export_html();
    let export_tree = shell.accessibility_tree();
    assert_tree_valid(&shell, "export dialog");
    assert!(export_tree.find_by_key("mneme.dialog.export").is_some());
    shell.press_escape();
}

#[test]
fn keyboard_tab_shift_tab_enter_and_space_traverse_and_activate_controls() {
    let dir = seeded_workspace();
    let mut shell = HeadlessShell::open(dir.path(), TEST_SCOPE).expect("open shell");

    let order = shell.focus_order();
    assert!(order.len() >= 10);

    // Step forward through the first 8 controls with Tab and verify tree sync at every step.
    let steps = order.len().min(8);
    let mut visited = Vec::with_capacity(steps);
    for _ in 0..steps {
        shell.press_tab(FocusStep::Next);
        let active = shell.active_focus().expect("active focus after Tab");
        let tree = shell.accessibility_tree();
        assert_tree_valid(&shell, "during Tab traversal");
        let focused_id = tree.focused_node_id.expect("focused_node_id");
        let focused_node = tree.node(focused_id).expect("focused node exists");
        assert_eq!(focused_node.semantic_key, active.semantic_key());
        assert!(focused_node.state.is_focused);
        visited.push(active);
    }
    assert_eq!(visited, order[..steps]);

    // Step backward with Shift+Tab and verify reverse order + wraparound.
    shell.press_tab(FocusStep::Previous);
    assert_eq!(shell.active_focus(), Some(order[steps - 2].clone()));

    shell.focus_control(order[0].clone());
    shell.press_tab(FocusStep::Previous);
    assert_eq!(shell.active_focus(), order.last().cloned());

    // Enter activates focused Theme toggle button.
    let was_dark = shell.is_dark_theme();
    shell.focus_control(FocusControl::HeaderThemeToggle);
    shell.press_enter();
    assert_ne!(shell.is_dark_theme(), was_dark);

    // Space activates focused Inbox toggle button.
    assert!(!shell.is_inbox_open());
    shell.focus_control(FocusControl::SidebarInboxToggle);
    shell.press_space();
    assert!(shell.is_inbox_open());
    assert_tree_valid(&shell, "after Space opened inbox");

    // Enter activates Direction context tab.
    shell.focus_control(FocusControl::ContextTabControl(ContextTabKey::Direction));
    shell.press_enter();
    assert_eq!(shell.active_context_tab(), ContextTabKey::Direction);

    // Modal focus trapping inside Command Palette.
    shell.open_palette();
    assert!(shell.is_picker_open());
    let dialog_order = shell.focus_order();
    assert!(dialog_order.contains(&FocusControl::PickerQuery));
    assert!(dialog_order.contains(&FocusControl::PickerCloseButton));
    assert!(!dialog_order.contains(&FocusControl::HeaderThemeToggle));

    // Step inside modal dialog and close via Enter on PickerCloseButton.
    shell.focus_control(FocusControl::PickerCloseButton);
    shell.press_enter();
    assert!(!shell.is_picker_open());
}

#[test]
fn live_status_and_error_banners_emit_polite_and_assertive_announcements() {
    let dir = seeded_workspace();
    let mut shell = HeadlessShell::open(dir.path(), TEST_SCOPE).expect("open shell");

    shell.announce_status("note saved at revision 2");
    let status_tree = shell.accessibility_tree();
    assert_tree_valid(&shell, "polite status banner");
    let status_node = status_tree
        .find_by_key("mneme.live.status")
        .expect("polite status node");
    assert_eq!(status_node.role, Role::Status);
    assert_eq!(status_node.live, LivePoliteness::Polite);
    assert!(
        status_node
            .value
            .as_deref()
            .is_some_and(|value| value.contains("note saved at revision 2"))
    );

    shell.announce_error("permission denied: workspace scope is read-only");
    let error_tree = shell.accessibility_tree();
    assert_tree_valid(&shell, "assertive error banner");
    let alert_node = error_tree
        .find_by_key("mneme.live.alert")
        .expect("assertive alert node");
    assert_eq!(alert_node.role, Role::Alert);
    assert_eq!(alert_node.live, LivePoliteness::Assertive);
    assert!(
        alert_node
            .value
            .as_deref()
            .is_some_and(|value| value.contains("permission denied"))
    );

    let log = shell.live_announcements();
    assert!(
        log.iter()
            .any(|entry| entry.politeness == LivePoliteness::Polite)
    );
    assert!(
        log.iter()
            .any(|entry| entry.politeness == LivePoliteness::Assertive)
    );
}

#[test]
fn accesskit_tree_update_and_incremental_diff_bridge_cleanly() {
    let dir = seeded_workspace();
    let mut shell = HeadlessShell::open(dir.path(), TEST_SCOPE).expect("open shell");
    let mut bridge = RecordingBridge::default();

    let first = shell.accessibility_tree();
    assert!(!first.native_bridge.is_native_supported);
    assert!(
        first
            .native_bridge
            .limitation
            .contains("no accessibility API")
    );
    bridge.apply_update(first.to_tree_update());
    assert_eq!(bridge.updates.len(), 1);
    assert!(bridge.updates[0].tree.is_some());

    shell.focus_control(FocusControl::HeaderThemeToggle);
    let second = shell.accessibility_tree();
    let diff = second.diff_update(&first);
    assert!(diff.tree.is_none());
    assert_eq!(
        diff.focus,
        NodeId::from_key(&FocusControl::HeaderThemeToggle.semantic_key())
    );
    assert!(!diff.nodes.is_empty());
    bridge.apply_update(diff);
    assert_eq!(bridge.updates.len(), 2);
}

#[test]
fn validator_catches_missing_names_landmarks_cycles_duplicates_focus_and_live_errors() {
    let dir = seeded_workspace();
    let shell = HeadlessShell::open(dir.path(), TEST_SCOPE).expect("open shell");
    let baseline = shell.accessibility_tree();
    assert!(validate_tree(&baseline).is_empty());

    // 1. Interactive control missing accessible name
    let mut missing_name = baseline.clone();
    let button = missing_name
        .nodes
        .iter_mut()
        .find(|node| node.role == Role::Button)
        .expect("button");
    button.name.clear();
    let violations = validate_tree(&missing_name);
    assert!(
        violations
            .iter()
            .any(|v| v.kind == ViolationKind::MissingAccessibleName)
    );

    // 2. Landmark missing label
    let mut unlabeled_landmark = baseline.clone();
    let nav = unlabeled_landmark
        .nodes
        .iter_mut()
        .find(|node| node.role == Role::Navigation)
        .expect("navigation landmark");
    nav.name.clear();
    let violations = validate_tree(&unlabeled_landmark);
    assert!(
        violations
            .iter()
            .any(|v| v.kind == ViolationKind::MissingLandmarkLabel)
    );
    assert!(
        violations
            .iter()
            .any(|v| v.kind == ViolationKind::MissingPrimaryLandmark)
    );

    // 3. Duplicate NodeId
    let mut duplicate = baseline.clone();
    let cloned = duplicate.nodes[1].clone();
    duplicate.nodes.push(cloned);
    let violations = validate_tree(&duplicate);
    assert!(
        violations
            .iter()
            .any(|v| v.kind == ViolationKind::DuplicateNodeId)
    );

    // 4. Broken child reference
    let mut broken_child = baseline.clone();
    broken_child.nodes[0].children.push(NodeId(999_999));
    let violations = validate_tree(&broken_child);
    assert!(
        violations
            .iter()
            .any(|v| v.kind == ViolationKind::MissingChild)
    );

    // 5. Cycle detection
    let mut cyclic = baseline.clone();
    let root_id = cyclic.root_id;
    let child_id = cyclic.nodes[0].children[0];
    if let Some(child) = cyclic.nodes.iter_mut().find(|node| node.id == child_id) {
        child.children.push(root_id);
    }
    let violations = validate_tree(&cyclic);
    assert!(
        violations
            .iter()
            .any(|v| v.kind == ViolationKind::CycleDetected)
    );

    // 6. Focus pointing to missing node
    let mut missing_focus = baseline.clone();
    missing_focus.focused_node_id = Some(NodeId(42_424_242));
    let violations = validate_tree(&missing_focus);
    assert!(
        violations
            .iter()
            .any(|v| v.kind == ViolationKind::InvalidFocusTarget)
    );

    // 7. Focus pointing to non-focusable landmark
    let mut non_focusable = baseline.clone();
    let banner_id = non_focusable
        .find_by_key("mneme.banner")
        .expect("banner")
        .id;
    non_focusable.focused_node_id = Some(banner_id);
    let violations = validate_tree(&non_focusable);
    assert!(
        violations
            .iter()
            .any(|v| v.kind == ViolationKind::NonFocusableTarget)
    );

    // 8. Live alert with wrong politeness and empty text
    let mut bad_live = baseline;
    let alert_id = NodeId::from_key("mneme.test.bad-alert");
    bad_live.nodes[0].children.push(alert_id);
    bad_live.nodes.push(Node {
        id: alert_id,
        semantic_key: "mneme.test.bad-alert".to_owned(),
        role: Role::Alert,
        name: String::new(),
        description: None,
        value: None,
        level: None,
        state: NodeState::default(),
        live: LivePoliteness::Polite,
        actions: vec![NodeAction::Focus],
        children: Vec::new(),
        parent: Some(bad_live.root_id),
    });
    let violations = validate_tree(&bad_live);
    assert!(
        violations
            .iter()
            .any(|v| v.kind == ViolationKind::InvalidLiveRegion)
    );
}

#[test]
fn wcag_contrast_audit_verifies_text_and_non_text_focus_ring_thresholds() {
    let audit = audit_contrast().expect("WCAG 4.5:1 text and 3:1 focus-ring contrast audit");
    assert!(audit.text_tokens_passed);
    assert!(!audit.samples.is_empty());
    for sample in &audit.samples {
        assert!(
            sample.ratio >= MIN_NON_TEXT_CONTRAST,
            "{} {} on {} contrast {:.2}:1 is below {:.1}:1",
            sample.theme,
            sample.control,
            sample.surface,
            sample.ratio,
            MIN_NON_TEXT_CONTRAST
        );
    }

    let dir = seeded_workspace();
    let shell = HeadlessShell::open(dir.path(), TEST_SCOPE).expect("open shell");
    let report = shell.audit();
    assert!(report.is_clean());
    assert!(report.node_count > 0);
    assert!(report.focusable_count > 0);
    assert!(report.landmark_count >= 4);
}

#[test]
fn cli_audit_accessibility_flag_succeeds_headlessly() {
    let dir = seeded_workspace();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_mneme-desktop"))
        .arg("--audit-accessibility")
        .arg(dir.path())
        .arg("--scope")
        .arg(TEST_SCOPE)
        .output()
        .expect("run mneme-desktop --audit-accessibility");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "expected exit 0, got {:?}\nstdout: {stdout}\nstderr: {stderr}",
        output.status
    );
    assert!(stdout.contains("accessibility nodes="), "{stdout}");
    assert!(stdout.contains("violations=0"), "{stdout}");
    assert!(stdout.contains("contrast_errors=0"), "{stdout}");
}

#[test]
fn clicking_or_typing_in_editor_and_text_inputs_after_tab_does_not_steal_space_or_enter() {
    let dir = seeded_workspace();
    let mut shell = HeadlessShell::open(dir.path(), TEST_SCOPE).expect("open shell");

    // Tab onto a non-text button (`HeaderThemeToggle`); Space/Enter activate it.
    shell.focus_control(FocusControl::HeaderThemeToggle);
    assert!(shell.claims_space_for_activation());
    assert!(shell.claims_enter_for_activation());

    // Clicking into Source Editor syncs focus to SourceEditor and stops claiming Space/Enter.
    let theme_before_editor = shell.is_dark_theme();
    shell.click_source_editor();
    assert_eq!(shell.active_focus(), Some(FocusControl::SourceEditor));
    assert!(!shell.claims_space_for_activation());
    assert!(!shell.claims_enter_for_activation());
    shell.press_space();
    shell.press_enter();
    assert_eq!(shell.is_dark_theme(), theme_before_editor);
    assert_tree_valid(&shell, "after clicking source editor from button focus");

    // Tab back onto button, then type into a tracked text_input (`NoteFilter`).
    shell.focus_control(FocusControl::HeaderThemeToggle);
    assert!(shell.claims_space_for_activation());
    shell.type_note_filter("alpha");
    assert_eq!(shell.active_focus(), Some(FocusControl::SidebarNoteFilter));
    assert!(!shell.claims_space_for_activation());
    assert!(!shell.claims_enter_for_activation());
    shell.press_space();
    assert_eq!(shell.is_dark_theme(), theme_before_editor);

    // Tab back onto button, then type into an untracked text_input (Find bar).
    shell.focus_control(FocusControl::HeaderThemeToggle);
    assert!(shell.claims_space_for_activation());
    shell.type_find_query("goal");
    assert!(!shell.claims_space_for_activation());
    assert!(!shell.claims_enter_for_activation());
    shell.press_space();
    assert_eq!(shell.is_dark_theme(), theme_before_editor);

    // Tab back onto button, then click elsewhere with mouse pointer.
    shell.focus_control(FocusControl::HeaderThemeToggle);
    assert!(shell.claims_space_for_activation());
    shell.simulate_pointer_press();
    assert!(!shell.claims_space_for_activation());
    assert!(!shell.claims_enter_for_activation());
    shell.press_space();
    assert_eq!(shell.is_dark_theme(), theme_before_editor);
}

#[test]
fn validator_catches_focus_escaping_open_modal_dialog() {
    let dir = seeded_workspace();
    let mut shell = HeadlessShell::open(dir.path(), TEST_SCOPE).expect("open shell");

    shell.open_palette();
    let mut palette_tree = shell.accessibility_tree();
    assert!(validate_tree(&palette_tree).is_empty());

    // Force focus onto a background button outside the modal dialog.
    let bg_id = palette_tree
        .find_by_key(&FocusControl::HeaderThemeToggle.semantic_key())
        .expect("background theme toggle")
        .id;
    for node in &mut palette_tree.nodes {
        node.state.is_focused = node.id == bg_id;
    }
    palette_tree.focused_node_id = Some(bg_id);

    let violations = validate_tree(&palette_tree);
    assert!(
        violations
            .iter()
            .any(|v| v.kind == ViolationKind::FocusOutsideModalDialog),
        "expected FocusOutsideModalDialog, got {violations:?}"
    );
}
