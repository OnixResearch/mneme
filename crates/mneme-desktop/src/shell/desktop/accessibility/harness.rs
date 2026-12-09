//! Headless desktop accessibility session harness for integration testing
//! and CLI accessibility auditing.

use super::super::*;
use super::focus::{
    ContextTabKey, FocusControl, FocusKeyRouting, FocusStep, GraphScopeKey, active_focus,
    claim_focus_key, focus_order,
};
use super::project::project_tree;
use super::schema::{AccessibilityTree, LivePoliteness};
use super::validate::{AccessibilityViolation, ContrastAudit, audit_contrast, validate_tree};
use super::{Action, LiveAnnouncement};

/// Structured result of auditing one desktop shell state.
#[derive(Clone, Debug, serde::Serialize)]
pub struct AuditReport {
    pub node_count: u32,
    pub focusable_count: u32,
    pub landmark_count: u32,
    pub live_region_count: u32,
    pub focused_key: Option<String>,
    pub violations: Vec<AccessibilityViolation>,
    pub contrast: Option<ContrastAudit>,
    pub contrast_errors: Vec<String>,
}

impl AuditReport {
    /// Whether both the semantic tree validator and the WCAG contrast checks passed.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.violations.is_empty() && self.contrast_errors.is_empty()
    }
}

/// Audit a live desktop [`State`] without requiring a display server.
pub(in crate::shell::desktop) fn audit_state(state: &State) -> AuditReport {
    let tree = project_tree(state);
    let violations = validate_tree(&tree);
    let focused_key = tree
        .focused_node_id
        .and_then(|id| tree.node(id))
        .map(|node| node.semantic_key.clone());
    let node_count = count_u32(tree.nodes.iter());
    let focusable_count = count_u32(tree.focusable_nodes().into_iter());
    let landmark_count = count_u32(tree.nodes.iter().filter(|node| node.role.is_landmark()));
    let live_region_count = count_u32(tree.live_nodes().into_iter());
    let (contrast, contrast_errors) = match audit_contrast() {
        Ok(audit) => (Some(audit), Vec::new()),
        Err(errors) => (None, errors),
    };
    AuditReport {
        node_count,
        focusable_count,
        landmark_count,
        live_region_count,
        focused_key,
        violations,
        contrast,
        contrast_errors,
    }
}

fn count_u32<T>(iter: impl Iterator<Item = T>) -> u32 {
    iter.fold(0u32, |count, _| count.saturating_add(1))
}

/// Headless driver wrapping a real desktop shell [`State`] for end-to-end
/// accessibility-tree, keyboard-focus, and live-announcement verification.
pub struct HeadlessShell {
    state: State,
}

impl HeadlessShell {
    /// Boot the real desktop shell synchronously over `workspace` in `scope`.
    pub fn open(workspace: &std::path::Path, scope: &str) -> Result<Self, String> {
        let scope = parse_scope(scope)?;
        let state = State::new(Config {
            workspace: workspace.to_path_buf(),
            scope,
            document: None,
            is_folder: false,
            settings: None,
        });
        Ok(Self { state })
    }

    /// Project the live AccessKit-aligned semantic accessibility tree.
    #[must_use]
    pub fn accessibility_tree(&self) -> AccessibilityTree {
        project_tree(&self.state)
    }

    /// Run both tree validation and WCAG contrast checks on the current state.
    #[must_use]
    pub fn audit(&self) -> AuditReport {
        audit_state(&self.state)
    }

    /// Deterministic keyboard focus order of currently visible interactive controls.
    #[must_use]
    pub fn focus_order(&self) -> Vec<FocusControl> {
        focus_order(&self.state)
    }

    /// Currently focused interactive control, if any.
    #[must_use]
    pub fn active_focus(&self) -> Option<FocusControl> {
        active_focus(&self.state)
    }

    /// Recorded live announcements (polite and assertive).
    #[must_use]
    pub fn live_announcements(&self) -> Vec<LiveAnnouncement> {
        self.state.accessibility.announcements().to_vec()
    }

    /// Dispatch a real `Tab` or `Shift+Tab` key event through the shell's focus routing.
    pub fn press_tab(&mut self, step: FocusStep) {
        let modifiers = match step {
            FocusStep::Next => iced::keyboard::Modifiers::empty(),
            FocusStep::Previous => iced::keyboard::Modifiers::SHIFT,
        };
        self.dispatch_named_key(iced::keyboard::key::Named::Tab, modifiers);
    }

    /// Dispatch a real `Enter` key event through the shell's focus routing.
    pub fn press_enter(&mut self) {
        self.dispatch_named_key(
            iced::keyboard::key::Named::Enter,
            iced::keyboard::Modifiers::empty(),
        );
    }

    /// Dispatch a real `Space` key event through the shell's focus routing.
    pub fn press_space(&mut self) {
        self.dispatch_named_key(
            iced::keyboard::key::Named::Space,
            iced::keyboard::Modifiers::empty(),
        );
    }

    /// Dispatch a real `Escape` key event.
    pub fn press_escape(&mut self) {
        let _ = update(&mut self.state, Message::Escape);
    }

    /// Move focus directly to one interactive control.
    pub fn focus_control(&mut self, control: FocusControl) {
        let _ = update(
            &mut self.state,
            Message::Accessibility(Action::FocusControl(control)),
        );
    }

    /// Toggle between source editor and rendered preview mode.
    pub fn toggle_source_view(&mut self) {
        let _ = update(&mut self.state, Message::ToggleSource);
    }

    /// Insert `text` at the end of the active note editor as a live draft edit.
    pub fn append_editor_text(&mut self, text: &str) {
        let _ = update(
            &mut self.state,
            Message::Edit(iced::widget::text_editor::Action::Move(
                iced::widget::text_editor::Motion::DocumentEnd,
            )),
        );
        for character in text.chars() {
            let edit = if character == '\n' {
                iced::widget::text_editor::Edit::Enter
            } else {
                iced::widget::text_editor::Edit::Insert(character)
            };
            let _ = update(
                &mut self.state,
                Message::Edit(iced::widget::text_editor::Action::Edit(edit)),
            );
        }
    }

    /// Open the Inbox view.
    pub fn open_inbox(&mut self) {
        let _ = update(
            &mut self.state,
            Message::Navigation(navigation::Action::OpenInbox),
        );
    }

    /// Close the Inbox view.
    pub fn close_inbox(&mut self) {
        let _ = update(
            &mut self.state,
            Message::Navigation(navigation::Action::CloseInbox),
        );
    }

    /// Open the first pending proposal in the Inbox for review, if any exists.
    pub fn review_first_proposal(&mut self) {
        let first = self
            .state
            .inbox
            .as_ref()
            .and_then(|inbox| inbox.proposals.items.first())
            .map(|item| item.claim);
        if let Some(claim) = first {
            let _ = update(
                &mut self.state,
                Message::Navigation(navigation::Action::ReviewClaim(claim)),
            );
        }
    }

    /// Open the Research workspace.
    pub fn open_research(&mut self) {
        let _ = update(&mut self.state, Message::Research(research::Event::Open));
    }

    /// Close the Research workspace.
    pub fn close_research(&mut self) {
        let _ = update(&mut self.state, Message::Research(research::Event::Close));
    }

    /// Open the Graph / Cluster Explorer with the requested scope.
    pub fn open_graph(&mut self, scope: GraphScopeKey) {
        let _ = update(
            &mut self.state,
            Message::Structured(navigation::Structured::OpenGraph),
        );
        let _ = update(
            &mut self.state,
            Message::Structured(navigation::Structured::SetGraphScope(scope.to_internal())),
        );
    }

    /// Close the Graph / Cluster Explorer.
    pub fn close_graph(&mut self) {
        let _ = update(
            &mut self.state,
            Message::Structured(navigation::Structured::CloseGraph),
        );
    }

    /// Whether the Dual-Graph coverage overlay is currently enabled in the Cluster Explorer.
    #[must_use]
    pub fn is_coverage_overlay_enabled(&self) -> bool {
        self.state.cluster.query.show_coverage_overlay
    }

    /// Current Dual-Graph coverage overlay summary projected in the Cluster Explorer, if loaded.
    #[must_use]
    pub fn cluster_coverage_overlay(
        &self,
    ) -> Option<&mneme_desktop::model::cluster::surface::CoverageOverlaySummary> {
        self.state
            .cluster
            .graph
            .as_ref()
            .and_then(|graph| graph.coverage_overlay.as_ref())
    }

    /// Open the Epistemics time-travel explorer.
    pub fn open_epistemics(&mut self) {
        let _ = update(
            &mut self.state,
            Message::Epistemics(views::epistemics::Action::Open),
        );
    }

    /// Close the Epistemics time-travel explorer.
    pub fn close_epistemics(&mut self) {
        let _ = update(
            &mut self.state,
            Message::Epistemics(views::epistemics::Action::Close),
        );
    }

    /// Open the P2P Sync & Pairing panel.
    pub fn open_sync_panel(&mut self) {
        let _ = update(&mut self.state, Message::P2pSync(views::sync::Action::Open));
    }

    /// Close the P2P Sync & Pairing panel.
    pub fn close_sync_panel(&mut self) {
        let _ = update(
            &mut self.state,
            Message::P2pSync(views::sync::Action::Close),
        );
    }

    /// Whether the P2P Sync & Pairing panel is currently open.
    #[must_use]
    pub fn is_sync_panel_open(&self) -> bool {
        self.state.sync_panel.is_open()
    }

    /// The most recently exported pairing ticket text from the Sync & Pairing panel.
    #[must_use]
    pub fn exported_pairing_ticket(&self) -> &str {
        &self.state.sync_panel.exported_ticket
    }

    /// Open the command palette, filter by `query`, execute the first matching
    /// command, and return its label.
    pub fn run_palette_command(&mut self, query: &str) -> Result<String, String> {
        self.open_palette();
        let _ = update(
            &mut self.state,
            Message::Navigation(navigation::Action::Query(query.to_owned())),
        );
        let Some(picker) = self.state.navigation.picker.as_ref() else {
            return Err("command palette did not open".to_owned());
        };
        let rows = navigation::picker_rows(&self.state, picker);
        let Some((label, _, _)) = rows.first().cloned() else {
            self.press_escape();
            return Err(format!("no command palette entry matched {query:?}"));
        };
        let _ = update(
            &mut self.state,
            Message::Navigation(navigation::Action::Choose(Some(0))),
        );
        Ok(label)
    }

    /// Render the current desktop shell state through Iced's headless software
    /// renderer (the same path `--render-shell` exercises) and return its digest.
    pub fn render_headless(&self) -> Result<String, String> {
        let render =
            mneme_desktop::design::render_shell(SHELL_RENDER_WIDTH, SHELL_RENDER_HEIGHT, || {
                view(&self.state)
            })?;
        Ok(render.dark_digest)
    }

    /// Switch the context inspector tab (including `Engine`/Memory, `Direction`, `Media`, etc.).
    pub fn set_context_tab(&mut self, tab: ContextTabKey) {
        let _ = update(&mut self.state, Message::SetContextTab(tab.to_internal()));
    }

    /// Open the Command Palette dialog.
    pub fn open_palette(&mut self) {
        let _ = update(
            &mut self.state,
            Message::Navigation(navigation::Action::OpenPalette),
        );
    }

    /// Open the Quick Switcher dialog.
    pub fn open_switcher(&mut self) {
        let _ = update(
            &mut self.state,
            Message::Navigation(navigation::Action::OpenSwitcher),
        );
    }

    /// Open the Export HTML modal dialog.
    pub fn open_export_html(&mut self) {
        let _ = update(&mut self.state, Message::OpenExport(ExportKind::NoteHtml));
    }

    /// Record a polite status banner message.
    pub fn announce_status(&mut self, text: &str) {
        self.state.message = text.to_owned();
        self.state.accessibility.announce_polite(text);
    }

    /// Record an assertive error/denial banner message.
    pub fn announce_error(&mut self, text: &str) {
        self.state.message = text.to_owned();
        self.state
            .accessibility
            .record(LivePoliteness::Assertive, text);
    }

    /// Whether the shell is currently in dark theme mode.
    #[must_use]
    pub fn is_dark_theme(&self) -> bool {
        self.state.dark
    }

    /// Whether the Inbox main view is currently open.
    #[must_use]
    pub fn is_inbox_open(&self) -> bool {
        self.state.navigation.is_inbox_open
    }

    /// Whether a picker dialog (palette or switcher) is open.
    #[must_use]
    pub fn is_picker_open(&self) -> bool {
        self.state.navigation.picker.is_some()
    }

    /// Active context inspector tab.
    #[must_use]
    pub fn active_context_tab(&self) -> ContextTabKey {
        ContextTabKey::from_internal(self.state.context_tab)
    }

    /// Whether the note view is currently in rendered preview mode.
    #[must_use]
    pub fn is_rendered_mode(&self) -> bool {
        self.state.editing.writing == editing::Writing::Rendered
    }

    /// Whether the currently open note has an unsaved draft.
    #[must_use]
    pub fn has_unsaved_draft(&self) -> bool {
        self.state
            .controller
            .as_ref()
            .is_some_and(|controller| controller.state().draft.is_some())
    }

    /// Simulate clicking into the source editor widget.
    pub fn click_source_editor(&mut self) {
        let _ = update(
            &mut self.state,
            Message::Edit(iced::widget::text_editor::Action::Click(
                iced::Point::ORIGIN,
            )),
        );
    }

    /// Simulate typing into the sidebar note-filter `text_input`.
    pub fn type_note_filter(&mut self, query: &str) {
        let _ = update(&mut self.state, Message::NoteFilter(query.to_owned()));
    }

    /// Simulate opening Find and typing into the find-bar `text_input`.
    pub fn type_find_query(&mut self, query: &str) {
        let _ = update(
            &mut self.state,
            Message::Editor(editing::EditorMessage::OpenFind),
        );
        let _ = update(
            &mut self.state,
            Message::Editor(editing::EditorMessage::FindQuery(query.to_owned())),
        );
    }

    /// Simulate a pointer button press clearing stale non-text keyboard focus.
    pub fn simulate_pointer_press(&mut self) {
        let _ = update(
            &mut self.state,
            Message::Accessibility(Action::ClearNonTextFocus),
        );
    }

    /// Whether `Space` would currently be claimed by `ActivateFocused`.
    #[must_use]
    pub fn claims_space_for_activation(&self) -> bool {
        self.would_claim_named_key(iced::keyboard::key::Named::Space)
    }

    /// Whether `Enter` would currently be claimed by `ActivateFocused`.
    #[must_use]
    pub fn claims_enter_for_activation(&self) -> bool {
        self.would_claim_named_key(iced::keyboard::key::Named::Enter)
    }

    fn would_claim_named_key(&self, named: iced::keyboard::key::Named) -> bool {
        let event = iced::keyboard::Event::KeyPressed {
            key: iced::keyboard::Key::Named(named),
            modified_key: iced::keyboard::Key::Named(named),
            physical_key: iced::keyboard::key::Physical::Unidentified(
                iced::keyboard::key::NativeCode::Unidentified,
            ),
            location: iced::keyboard::Location::Standard,
            modifiers: iced::keyboard::Modifiers::empty(),
            text: None,
            repeat: false,
        };
        let routing = FocusKeyRouting::from_state(&self.state);
        claim_focus_key(&event, routing).is_some()
    }

    fn dispatch_named_key(
        &mut self,
        named: iced::keyboard::key::Named,
        modifiers: iced::keyboard::Modifiers,
    ) {
        let event = iced::keyboard::Event::KeyPressed {
            key: iced::keyboard::Key::Named(named),
            modified_key: iced::keyboard::Key::Named(named),
            physical_key: iced::keyboard::key::Physical::Unidentified(
                iced::keyboard::key::NativeCode::Unidentified,
            ),
            location: iced::keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        };
        let routing = FocusKeyRouting::from_state(&self.state);
        if let Some(claim) = claim_focus_key(&event, routing) {
            let message = match claim {
                mneme_desktop::keys::Claim::Take(message)
                | mneme_desktop::keys::Claim::Share(message) => message,
            };
            let _ = update(&mut self.state, message);
        }
    }
}
