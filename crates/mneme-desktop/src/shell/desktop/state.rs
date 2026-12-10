//! Desktop shell state, vault adoption, preferences, and preview refresh.

use super::*;

/// Debounce and serial tracking for read-only inline `[mneme-query]` previews.
#[derive(Default)]
pub(super) struct DatalogPreviewState {
    pub(super) serial: u64,
    pub(super) note_id: Option<mneme_core::RecordId>,
    pub(super) pending: Option<(mneme_core::RecordId, u64, Option<std::time::Instant>)>,
    pub(super) in_flight: bool,
}

impl DatalogPreviewState {
    pub(super) fn is_waiting(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn is_busy(&self) -> bool {
        self.pending.is_some() || self.in_flight
    }
}

#[derive(Default)]
pub(super) struct Attachments {
    /// Bounded decoded handles keyed by the canonical pinned target.
    pub(super) cache: std::collections::BTreeMap<String, PreviewImage>,
    /// Targets in the newest image-load request, avoiding duplicate work.
    pub(super) pending: Vec<String>,
    pub(super) path: String,
    pub(super) caption: String,
    pub(super) message: String,
    /// Images dropped or pasted while a command ran, imported together when
    /// it finishes.
    pub(super) queue: Vec<commands::ImageSource>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ExportKind {
    NoteHtml,
    NotePdf,
    Site,
}

pub(super) struct ExportForm {
    pub(super) kind: ExportKind,
    pub(super) destination: String,
    pub(super) selection: String,
    pub(super) message: String,
    pub(super) is_running: bool,
}

#[derive(Default)]
pub(super) struct AssistantPanel {
    pub(super) query: String,
    pub(super) message: String,
    pub(super) output: Option<mneme_desktop::notes::workers::assistant::Output>,
    pub(super) active: Option<AssistantRun>,
    pub(super) next_id: u64,
}

#[derive(Clone)]
pub(super) struct AssistantRun {
    pub(super) id: u64,
    pub(super) control: mneme_recall::inference::InvocationControl,
}

impl AssistantPanel {
    pub(super) fn is_running(&self) -> bool {
        self.active.is_some()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum CanvasMode {
    #[default]
    Closed,
    New,
    Open,
    Drawing,
}

#[derive(Default)]
pub(super) struct CanvasPane {
    pub(super) directory: Option<std::path::PathBuf>,
    pub(super) mode: CanvasMode,
    pub(super) path: String,
    pub(super) document: Option<mneme_desktop::model::canvas::Document>,
    pub(super) selected: Option<String>,
    pub(super) note_query: String,
    pub(super) text: iced::widget::text_editor::Content,
    pub(super) undo: Vec<mneme_desktop::model::canvas::Document>,
    pub(super) message: String,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) research: research::Panel,
    pub(super) dark: bool,
    pub(super) vault_created: bool,
    pub(super) vault: Option<mneme_desktop::notes::Vault>,
    pub(super) folder_open: onboarding::Session,
    /// The open vault's settings in the configuration directory, when there
    /// is one and it could be read.
    pub(super) prefs: Option<mneme_desktop::notes::prefs::Store>,
    /// The window's own settings, which remember the zoom, theme and sidebar.
    pub(super) window_prefs: Option<mneme_desktop::notes::prefs::Store>,
    /// Why the window settings could not be read, until the boot reports it.
    pub(super) window_problem: Option<String>,
    /// Mneme's configuration directory, when there is one.
    pub(super) settings_dir: Option<std::path::PathBuf>,
    /// Opt-in assistant worker settings loaded from the user config directory.
    pub(super) assistant_settings: Option<mneme_desktop::notes::workers::assistant::Settings>,
    /// Why an assistant settings file could not be used, if present.
    pub(super) assistant_config_problem: Option<String>,
    /// Spellcheck dictionary found in the system Hunspell paths, if any.
    pub(super) dictionary: Option<std::sync::Arc<mneme_notes::editing::Dictionary>>,
    pub(super) dictionary_location: Option<std::path::PathBuf>,
    pub(super) dictionary_problem: Option<String>,
    /// Validated application shortcuts and any refused remap report.
    pub(super) keymap: mneme_desktop::keys::Keymap,
    pub(super) keymap_problem: String,
    /// Spellcheck setting and user words for the open vault.
    pub(super) spelling: mneme_desktop::notes::prefs::Spelling,
    /// Shared snapshot for the editor highlighter, cloned only by pointer.
    pub(super) spelling_words: std::sync::Arc<Vec<String>>,
    /// The theme file this vault uses, when it uses one.
    pub(super) custom_theme: Option<mneme_desktop::design::Palettes>,
    /// The theme files found the last time the palette opened.
    pub(super) themes_found: Vec<String>,
    /// Per-vault daily-note location and date pattern.
    pub(super) daily_settings: mneme_desktop::notes::daily::Settings,
    /// Whether missing-zone UTC fallback has been reported this session.
    pub(super) is_utc_fallback_reported: bool,
    /// The note index of the newest catalog read; listing, links, backlinks,
    /// search and link resolution are derived from it without another read.
    pub(super) index: Option<std::sync::Arc<mneme_notes::vault::NoteIndex>>,
    pub(super) notes: Vec<mneme_notes::vault::NoteSummary>,
    pub(super) notes_total: usize,
    pub(super) notes_truncated: bool,
    pub(super) notes_message: String,
    pub(super) note_filter: String,
    /// The sidebar list's scrolled viewport, once the list reported one.
    pub(super) sidebar_viewport: Option<mneme_notes::listing::Viewport>,
    pub(super) new_note_title: String,
    pub(super) import_path: String,
    pub(super) import_kind: Option<mneme_notes::vault::imports::SourceKind>,
    /// The last walk of a folder vault's files, so the next sync reads only
    /// changed files; `None` when the vault does not keep its notes in a folder.
    pub(super) folder_scan: Option<mneme_desktop::notes::folder::Scan>,
    /// Revalidation ticks since the last folder sync.
    pub(super) folder_ticks: u32,
    /// The name of the folder a folder vault keeps its notes in.
    pub(super) folder_name: Option<String>,
    /// What the last folder sync that changed or found something reported.
    pub(super) folder_status: String,
    /// Copies a file-sync tool left beside notes, as the last folder sync
    /// found them.
    pub(super) conflicts: Vec<mneme_desktop::notes::folder::Conflicted>,
    /// Missing working files from the last complete folder comparison.
    pub(super) missing_files: Vec<mneme_desktop::notes::folder::MissingFile>,
    /// Only this version of a missing note may be forgotten after confirmation.
    pub(super) missing_confirmation: Option<Box<mneme_desktop::notes::folder::MissingFile>>,
    /// The copy whose differences the inbox shows.
    pub(super) compared_copy: Option<String>,
    /// How large the interface is drawn.
    pub(super) zoom: mneme_desktop::design::Zoom,
    /// The window's logical size at 100% zoom, once the window reported it.
    pub(super) unzoomed_window: Option<iced::Size>,
    /// Notes whose committed source holds an unfinished git merge.
    pub(super) unmerged: Vec<mneme_notes::vault::NoteSummary>,
    /// The format the user picked for new notes; `None` follows the vault's
    /// preferred format.
    pub(super) new_note_format: Option<mneme_notes::Format>,
    pub(super) clip_url: String,
    pub(super) is_clip_form_open: bool,
    pub(super) clip_message: String,
    pub(super) show_archived: bool,
    pub(super) archived_count: usize,
    pub(super) rename_title: String,
    pub(super) rename_path: String,
    /// Whether the user edited the rename fields since they were populated.
    pub(super) rename_dirty: bool,
    pub(super) settings_message: String,
    pub(super) search: Option<mneme_desktop::notes::query::NoteSearch>,
    pub(super) search_message: String,
    /// Per-vault note, heading and search targets; in-memory without prefs.
    pub(super) bookmarks: Vec<mneme_desktop::notes::pins::Target>,
    pub(super) bookmarks_message: String,
    /// First note hit shown by the Search sidebar's current result page.
    pub(super) search_offset: usize,
    pub(super) replacement_find: String,
    pub(super) replacement_text: String,
    pub(super) replacement_preview:
        Option<std::sync::Arc<mneme_desktop::notes::replace::ReplacementPreview>>,
    pub(super) replacement_offset: usize,
    pub(super) replacement_message: String,
    /// One-based result line to place under the editor caret after a note load.
    pub(super) pending_search_line: Option<(mneme_core::RecordId, usize)>,
    pub(super) controller: Option<mneme_desktop::model::WorkspaceController>,
    pub(super) editor: editing::EditorText,
    pub(super) preview: Vec<mneme_desktop::preview::Block>,
    /// The parts of the rendered view and the blocks each one renders.
    pub(super) preview_parts: Vec<mneme_desktop::preview::Part>,
    /// Source text of the cached preview; an unchanged draft reuses the blocks.
    pub(super) preview_source: String,
    /// The format the cached preview was read in.
    pub(super) preview_format: Option<mneme_notes::Format>,
    /// Number of preview parses performed, so tests can prove reuse.
    pub(super) preview_parses: usize,
    pub(super) preview_limited: bool,
    pub(super) attachments: Attachments,
    pub(super) export_form: Option<ExportForm>,
    pub(super) links: Option<mneme_desktop::notes::query::NoteLinks>,
    pub(super) links_message: String,
    pub(super) backlink_limit: usize,
    pub(super) context_tab: ContextTab,
    pub(super) direction: direction::Panel,
    pub(super) explore: explore::Panel,
    pub(super) epistemics: views::epistemics::Panel,
    pub(super) sync_panel: views::sync::Panel,
    /// Bounded pages of the open note's retained committed history.
    pub(super) history_pages: Vec<mneme_desktop::notes::revisions::NoteHistoryPage>,
    pub(super) history_page_index: usize,
    pub(super) history_selected_sequence: Option<u64>,
    pub(super) history_comparison: Option<mneme_desktop::notes::revisions::NoteHistoryComparison>,
    pub(super) history_message: String,
    /// The open note's comments, when the Comments tab read them.
    pub(super) comments: Option<mneme_desktop::model::comments::Discussion>,
    pub(super) comments_message: String,
    /// The Media tab: the open note's media and their recognized text.
    pub(super) media: editing::media::Panel,
    pub(super) voice: editing::voice::Panel,
    pub(super) pages: editing::pages::Panel,
    pub(super) ink: editing::ink::State,
    pub(super) dictating: editing::dictating::Panel,
    /// The comment being written, and the comment it replies to.
    pub(super) comment_draft: String,
    pub(super) comment_reply: Option<mneme_core::RecordId>,
    pub(super) history_comparison_message: String,
    pub(super) property_name: String,
    pub(super) property_value: String,
    /// The projection selection the property form was populated from.
    pub(super) property_selection: Option<mneme_desktop::model::views::entities::Selection>,
    /// Whether the loaded control is read-only (unsupported typed value).
    pub(super) property_read_only: bool,
    /// Whether the user changed the form since it was populated.
    pub(super) property_dirty: bool,
    /// Set when the document changed under an edited form.
    pub(super) property_stale: bool,
    pub(super) table: Option<mneme_desktop::model::views::tables::TablePage>,
    /// Whether the table, graph and checkpoint panels describe the open
    /// note's current view; they are read only while the Engine tab is shown.
    pub(super) panels_loaded: bool,
    pub(super) table_filter: String,
    pub(super) table_sort: Option<mneme_desktop::model::views::tables::TableSort>,
    pub(super) table_offset: usize,
    pub(super) table_limit: usize,
    pub(super) table_selection: Option<(mneme_core::RecordId, String)>,
    pub(super) table_value: String,
    pub(super) table_message: String,
    pub(super) graph: Option<mneme_desktop::model::views::relations::GraphPage>,
    pub(super) graph_selection: Option<GraphSelection>,
    pub(super) graph_message: String,
    pub(super) graph_filter: String,
    pub(super) graph_detail_limit: usize,
    pub(super) focus_status: String,
    pub(super) focus_target: Option<FocusTarget>,
    pub(super) focus_return: Option<FocusTarget>,
    pub(super) accessibility: accessibility::AccessibilityState,
    pub(super) claim_inspector: Option<mneme_desktop::model::views::audit::ClaimInspector>,
    pub(super) claim_message: String,
    pub(super) proposal_rationale: String,
    pub(super) proposal_message: String,
    pub(super) checkpoints: Vec<mneme_desktop::model::views::audit::CheckpointSummary>,
    pub(super) checkpoint_limit: usize,
    pub(super) checkpoint: Option<mneme_desktop::model::views::audit::CheckpointInspection>,
    pub(super) checkpoint_message: String,
    pub(super) recall: mneme_desktop::model::views::search::RecallSession,
    pub(super) recall_runner: Option<mneme_desktop::model::views::search::RecallRunner>,
    pub(super) recall_query: String,
    pub(super) recall_message: String,
    /// The optional note assistant panel and its one active bounded call.
    pub(super) assistant: AssistantPanel,
    /// Workspace recovery report from startup, when recovery ran.
    pub(super) recovery: Option<String>,
    /// Cached non-mutating inventory of this document's recoverable versions.
    pub(super) draft_inventory: Option<mneme_desktop::model::views::persistence::DraftInventory>,
    pub(super) draft_inventory_message: String,
    /// Storage work this shell dispatched and how its results are matched.
    pub(super) work: Work,
    /// How many editor edits the user made; a command compares it on arrival.
    pub(super) edit_sequence: u64,
    /// Undo history, find bar, link completion and autosave state.
    pub(super) editing: editing::EditorState,
    /// Back and forward, tabs, the pickers, sidebar views and deletion.
    pub(super) navigation: navigation::Navigator,
    /// What each `![[Note]]` embed of the preview shows, by target.
    pub(super) embeds:
        std::collections::BTreeMap<String, mneme_desktop::preview::transclusion::Embedded>,
    /// The open note's headings, parsed with its preview.
    pub(super) headings: Vec<mneme_notes::editing::outline::Heading>,
    /// The last inbox read: proposals waiting and other actors' activity.
    pub(super) inbox: Option<mneme_desktop::model::review::Inbox>,
    pub(super) inbox_message: String,
    /// The open note's properties, parsed with its preview.
    pub(super) note_properties: Vec<mneme_notes::vault::properties::Property>,
    /// Property values typed but not yet applied, by property name.
    pub(super) property_edits: std::collections::BTreeMap<String, String>,
    /// Property values typed but not yet applied from a view cell.
    pub(super) view_cell_edits: std::collections::BTreeMap<(mneme_core::RecordId, String), String>,
    /// Declared kinds kept in this vault's settings section.
    pub(super) property_types: std::collections::BTreeMap<String, String>,
    pub(super) new_property_name: String,
    pub(super) new_property_value: String,
    /// The spatial editor and its currently open JSON Canvas document.
    pub(super) canvas: CanvasPane,
    /// What each view block of the preview shows, by its definition.
    pub(super) views: std::collections::BTreeMap<String, mneme_desktop::preview::queries::Shown>,
    pub(super) datalog_queries:
        std::collections::BTreeMap<String, mneme_doc::datalog::QueryOutcome>,
    /// Shared verified-record cache for strictly read-only `[mneme-query]` previews.
    pub(super) datalog_query_cache: mneme_store::SharedRecordCache,
    /// Debounce and in-flight state keyed by `(note_id, preview_serial)`.
    pub(super) datalog_preview: DatalogPreviewState,
    /// Counts the times `views` was recomputed, so plugin layouts rerun only then.
    pub(super) views_revision: u64,
    /// Installed plugins, this vault's grants, layouts, imports and waiting edits.
    pub(super) plugins: plugins::Hosting,
    /// The system's local date for task agenda groups.
    pub(super) local_today: Option<String>,
    /// Revalidation ticks since the agenda date was last checked.
    pub(super) local_date_ticks: u8,
    /// The link graph the graph pane shows.
    pub(super) link_graph: Option<mneme_notes::listing::graph::Drawing>,
    /// Interactive SQLite-backed graph & cluster explorer panel.
    pub(super) cluster: cluster::Panel,
    pub(super) message: String,
}

impl State {
    pub(super) fn initial() -> Self {
        let (dictionary, dictionary_location, dictionary_problem) = find_hunspell_dictionary();
        let (keymap, _) =
            mneme_desktop::keys::Keymap::resolve(mneme_desktop::keys::DEFAULT_SHORTCUTS, None);
        State {
            local_today: local_today_from_system_clock(),
            dictionary,
            dictionary_location,
            dictionary_problem,
            keymap,
            ..Self::shell_defaults()
        }
    }

    pub(super) fn shell_defaults() -> Self {
        State {
            dark: true,
            backlink_limit: BACKLINK_PAGE,
            table_limit: mneme_desktop::model::views::limits::TABLE_DEFAULT_LIMIT,
            graph_detail_limit: GRAPH_DETAIL_PAGE,
            checkpoint_limit: CHECKPOINT_PAGE,
            ..State::default()
        }
    }

    pub(super) fn new(config: Config) -> Self {
        let (state, _task) =
            Self::with_dispatch(config, LoadDispatch::Inline, WorkspaceChoice::ExplicitPath);
        state
    }

    /// Start the running window: storage reads run in background tasks.
    pub(super) fn start(config: Config, choice: WorkspaceChoice) -> (Self, iced::Task<Message>) {
        let (state, task) = Self::with_dispatch(config, LoadDispatch::Background, choice);
        // The window reports its size only when it changes, so the zoom bound
        // reads the size it opened with.
        let size = iced::window::latest()
            .and_then(iced::window::size)
            .map(Message::WindowResized);
        (state, iced::Task::batch([task, size]))
    }

    /// Build the window state and open the workspace as `dispatch` says.
    ///
    /// Opening a workspace may run recovery over all of it, so the running
    /// window dispatches it and shows its first frame at once; the inline path
    /// opens it before returning.
    pub(super) fn with_dispatch(
        config: Config,
        dispatch: LoadDispatch,
        choice: WorkspaceChoice,
    ) -> (Self, iced::Task<Message>) {
        let mut state = Self::launch_state(&config, dispatch, choice);
        let task = dispatch.dispatch_with(
            &mut state,
            (config, choice),
            |state, (config, choice)| launch::apply_boot(state, launch::boot(config, choice)),
            |state, (config, choice)| {
                state.message = format!("opening workspace {} …", config.workspace.display());
                iced::Task::perform(async move { launch::boot(config, choice) }, |result| {
                    Message::Booted {
                        result: Delivery::new(result),
                    }
                })
            },
        );
        (state, task)
    }

    /// The shell state a launch starts from, before the workspace opens.
    pub(super) fn launch_state(
        config: &Config,
        dispatch: LoadDispatch,
        choice: WorkspaceChoice,
    ) -> Self {
        let mut state = State::initial();
        state.work.dispatch = dispatch;
        if choice == WorkspaceChoice::DefaultPath {
            state.folder_open = onboarding::Session::AwaitingDefault;
        }
        state.canvas.directory = launch::canvas_directory(config);
        if let Some(directory) = config.settings.as_deref() {
            navigation::remembered::recall_window(&mut state, directory);
        }
        state.settings_dir = config.settings.clone();
        navigation::remembered::load_assistant_settings(&mut state, config.settings.as_deref());
        state
    }

    /// Append one clause to the header message.
    pub(super) fn append_message(&mut self, text: &str) {
        self.message = if self.message.is_empty() {
            text.to_owned()
        } else {
            format!("{} · {text}", self.message)
        };
    }

    /// Record a new load generation, its status and the read that may apply.
    ///
    /// The progress status is kept apart from the outcome message so a load
    /// never overwrites the recorded result of the action that started it.
    pub(super) fn begin_load(&mut self, wait: LoadWait, status: &str) -> u64 {
        self.work.load_generation = self.work.load_generation.saturating_add(1);
        self.work.load_wait = wait;
        self.work.load_status = status.to_owned();
        self.work.load_generation
    }

    pub(super) fn sync_settings(&mut self) {
        if self.rename_dirty {
            return;
        }
        if let Some(controller) = self.controller.as_ref() {
            self.rename_title = controller.state().title.clone();
            self.rename_path = controller.state().path.clone();
        }
    }

    /// Populate the property form from a selection captured with the note load.
    pub(super) fn load_property_form_from(
        &mut self,
        selection: Result<mneme_desktop::model::views::entities::Selection, String>,
    ) {
        self.property_selection = None;
        self.property_read_only = false;
        self.property_dirty = false;
        self.property_stale = false;
        self.property_name.clear();
        self.property_value.clear();
        let control = self.controller.as_ref().and_then(|controller| {
            let state = controller.state();
            bound_entity(state).and_then(|entity| {
                entity
                    .editable_properties
                    .iter()
                    .find(|property| property.editable)
                    .or_else(|| entity.editable_properties.first())
                    .cloned()
            })
        });
        match selection {
            Ok(selection) => self.property_selection = Some(selection),
            Err(error) => self.settings_message = error,
        }
        if let Some(control) = control {
            self.property_name = control.name;
            self.property_value = property_input_text(&control.value);
            self.property_read_only = !control.editable;
        }
    }

    pub(super) fn clear_datalog_queries(&mut self) {
        self.datalog_preview.serial = self.datalog_preview.serial.saturating_add(1);
        self.datalog_preview.note_id = None;
        self.datalog_preview.pending = None;
        self.datalog_preview.in_flight = false;
        self.datalog_queries.clear();
    }

    pub(super) fn refresh_preview(&mut self) {
        let Some(controller) = self.controller.as_ref() else {
            self.clear_preview();
            return;
        };
        let format = mneme_notes::Format::of_path(&controller.state().path);
        let source_len = controller.draft_source().len();
        if source_len > mneme_desktop::preview::PREVIEW_SOURCE_LIMIT {
            self.clear_preview();
            self.preview_limited = true;
            return;
        }
        if self.preview_matches(controller.draft_source(), format) {
            // The draft text and its format are unchanged: reuse the parsed
            // blocks instead of re-parsing on every non-edit editor action
            // (DesktopAudit-6).
            return;
        }
        self.parse_preview(format);
    }

    /// Whether the parsed preview still belongs to `source` and `format`.
    pub(super) fn preview_matches(&self, source: &str, format: mneme_notes::Format) -> bool {
        !self.preview_limited
            && self.preview_source == source
            && self.preview_format == Some(format)
    }

    /// Drop every derived view of the note.
    pub(super) fn clear_preview(&mut self) {
        self.preview.clear();
        self.preview_parts.clear();
        self.preview_source.clear();
        self.preview_limited = false;
        self.embeds.clear();
        self.headings.clear();
        self.note_properties.clear();
        self.views.clear();
        self.clear_datalog_queries();
    }

    /// Parse the open draft afresh and resolve its embeds.
    pub(super) fn parse_preview(&mut self, format: mneme_notes::Format) {
        let Some(source) = self
            .controller
            .as_ref()
            .map(|controller| controller.draft_source())
        else {
            return;
        };
        let rendered = mneme_desktop::preview::parse_parts(format, source);
        let headings = mneme_notes::editing::outline::headings(source, format);
        let properties = mneme_notes::vault::properties::of_source(source, format);
        self.preview_source.clear();
        self.preview_source.push_str(source);
        self.apply_parsed_preview(rendered, headings, properties, format);
    }

    /// Install one parsed preview and resolve its embeds.
    pub(super) fn apply_parsed_preview(
        &mut self,
        rendered: mneme_desktop::preview::Rendered,
        headings: Vec<mneme_notes::editing::outline::Heading>,
        properties: Vec<mneme_notes::vault::properties::Property>,
        format: mneme_notes::Format,
    ) {
        self.preview = rendered.blocks;
        self.preview_parts = rendered.parts;
        self.headings = headings;
        self.note_properties = properties;
        self.preview_format = Some(format);
        self.preview_parses = self.preview_parses.saturating_add(1);
        self.preview_limited = false;
        self.refresh_embeds();
    }

    /// Resolve every embed of the preview through the note index.
    pub(super) fn refresh_embeds(&mut self) {
        match self.index.clone() {
            Some(index) => {
                self.embeds =
                    mneme_desktop::preview::transclusion::of_blocks(&index, &self.preview);
                self.views = mneme_desktop::preview::queries::of_blocks(&index, &self.preview);
                let note_id = self
                    .controller
                    .as_ref()
                    .map(|controller| controller.state().document);
                let has_datalog_blocks = self
                    .preview
                    .iter()
                    .any(|block| matches!(block, mneme_desktop::preview::Block::Query { .. }));
                if let Some(doc_id) = note_id
                    && self.vault.is_some()
                    && has_datalog_blocks
                {
                    if self.datalog_preview.note_id != Some(doc_id) {
                        self.datalog_queries.clear();
                    }
                    self.datalog_preview.serial = self.datalog_preview.serial.saturating_add(1);
                    let serial = self.datalog_preview.serial;
                    self.datalog_preview.note_id = Some(doc_id);
                    let dispatch = self.work.dispatch;
                    dispatch.dispatch_with(
                        self,
                        (),
                        |state, ()| {
                            state.datalog_preview.pending = None;
                            state.datalog_preview.in_flight = false;
                            state.datalog_queries =
                                mneme_desktop::preview::queries::of_datalog_blocks_with_cache(
                                    state.vault.as_ref(),
                                    state.datalog_query_cache.clone(),
                                    &state.preview,
                                );
                        },
                        |state, ()| {
                            // Never execute Datalog queries synchronously on the UI thread:
                            // arm the ~200 ms debounce timer keyed by `(note_id, serial)`.
                            state.datalog_preview.pending = Some((doc_id, serial, None));
                            state.datalog_preview.in_flight = false;
                        },
                    );
                } else {
                    self.clear_datalog_queries();
                }
                self.views_revision = self.views_revision.wrapping_add(1);
                if let Some(document) = note_id {
                    self.preview = mneme_desktop::preview::transclusion::labelled(
                        std::mem::take(&mut self.preview),
                        &index,
                        document,
                    );
                }
            }
            None => {
                self.embeds.clear();
                self.views.clear();
                self.clear_datalog_queries();
                self.views_revision = self.views_revision.wrapping_add(1);
            }
        }
    }

    /// Whether a cached panel still belongs to the current document view.
    pub(super) fn panel_is_current(
        &self,
        metadata: &mneme_desktop::model::views::ViewMetadata,
    ) -> bool {
        let Some(controller) = self.controller.as_ref() else {
            return false;
        };
        controller.panel_is_current(metadata)
    }
}

/// The projected entities bound to this document, when one is bound.
pub(super) fn bound_entity(
    state: &mneme_desktop::model::views::runtime::DocumentState,
) -> Option<&mneme_desktop::model::views::entities::ProjectedEntity> {
    let entity = state.entity?;
    state
        .cached_rows
        .iter()
        .find(|candidate| candidate.canonical == entity)
}

/// The form text for a typed value, without Preserves quoting.
pub(super) fn property_input_text(value: &mneme_core::Value) -> String {
    match value {
        mneme_core::Value::String(text) => text.clone(),
        mneme_core::Value::Boolean(flag) => flag.to_string(),
        mneme_core::Value::SignedInteger(number) => number.as_bigint().to_string(),
        mneme_core::Value::Double(number) => number.value().to_string(),
        other => mneme_core::text::render(other),
    }
}

/// Parse form text into the control's original scalar type.
///
/// Typing is preserved: a boolean stays a boolean, an integer stays an
/// integer, and an unsupported value is never coerced into a string
/// (DesktopAudit-2).
pub(super) fn parse_property_text(
    original: &mneme_core::Value,
    text: &str,
) -> Result<mneme_core::Value, String> {
    match original {
        mneme_core::Value::String(_) => Ok(mneme_core::Value::string(text.to_owned())),
        mneme_core::Value::Boolean(_) => match text.trim() {
            "true" => Ok(mneme_core::Value::Boolean(true)),
            "false" => Ok(mneme_core::Value::Boolean(false)),
            _ => Err("boolean property value must be true or false".to_owned()),
        },
        mneme_core::Value::SignedInteger(_) => text
            .trim()
            .parse::<num_bigint::BigInt>()
            .map(mneme_core::Value::integer)
            .map_err(|_| "integer property value is not a decimal integer".to_owned()),
        mneme_core::Value::Double(_) => text
            .trim()
            .parse::<f64>()
            .map(mneme_core::Value::double)
            .map_err(|_| "double property value is not a number".to_owned()),
        mneme_core::Value::ByteString(_)
        | mneme_core::Value::Symbol(_)
        | mneme_core::Value::Record(_)
        | mneme_core::Value::Sequence(_)
        | mneme_core::Value::Set(_)
        | mneme_core::Value::Dictionary(_)
        | mneme_core::Value::Embedded(_) => Err("property value type is not editable".to_owned()),
    }
}

/// Capture the projection selection for the document's bound entity from the
/// rows the open document was loaded with, without reading another snapshot.
pub(super) fn capture_selection_from(
    controller: &mneme_desktop::model::WorkspaceController,
) -> Result<mneme_desktop::model::views::entities::Selection, String> {
    let loaded = controller.state();
    let entity = loaded
        .cached_rows
        .iter()
        .find(|entity| Some(entity.canonical) == loaded.entity)
        .ok_or_else(|| "document has no bound entity".to_owned())?;
    Ok(mneme_desktop::model::views::entities::Selection {
        projection: entity.projection.clone(),
        canonical: entity.canonical,
        revision: loaded.revision,
        generation: loaded.generation,
    })
}

/// Install the opened vault and load its per-vault features. Returns the
/// spelling problem, the inbox read and the first non-template note.
pub(super) fn adopt_vault(
    state: &mut State,
    vault: crate::notes::Vault,
    index: Result<mneme_notes::vault::NoteIndex, reads::NotesFailure>,
) -> (
    Option<String>,
    iced::Task<Message>,
    Option<mneme_core::RecordId>,
) {
    let spell_problem = navigation::remembered::recall_spelling(state);
    editing::outliner::recall(state);
    state.vault = Some(vault);
    state.datalog_query_cache = mneme_store::SharedRecordCache::new();
    editing::voice::load(state);
    editing::pages::load(state);
    let inbox = reads::apply_notes(state, index);
    let first = state
        .notes
        .iter()
        .find(|note| !mneme_notes::vault::templates::is_path(&note.path))
        .map(|note| note.document);
    (spell_problem, inbox, first)
}

pub(super) fn adopt_vault_paths(state: &mut State, vault: &mneme_desktop::notes::Vault) {
    state.canvas.directory = vault.canvas_directory().map(std::path::Path::to_path_buf);
    adopt_folder(state, vault);
}

/// The settings section that remembers the window between runs.
pub(super) const WINDOW_SECTION: &str = "window";

/// Maximum directories and dictionary pairs inspected at startup.
pub(super) const HUNSPELL_DIRECTORY_LIMIT: usize = 16;
pub(super) const HUNSPELL_CANDIDATE_LIMIT: usize = 64;

/// Search the configured Hunspell directories and read the first usable pair.
#[allow(unknown_lints, ambient_env)] // the OS dictionary search boundary
pub(super) fn find_hunspell_dictionary() -> (
    Option<std::sync::Arc<mneme_notes::editing::Dictionary>>,
    Option<std::path::PathBuf>,
    Option<String>,
) {
    let mut directories = std::env::var_os("DICPATH")
        .map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .unwrap_or_default();
    directories.push(std::path::PathBuf::from("/usr/share/hunspell"));
    if let Some(home) = std::env::var_os("HOME").filter(|home| !home.is_empty()) {
        directories.push(std::path::PathBuf::from(home).join(".nix-profile/share/hunspell"));
    }
    directories.push(std::path::PathBuf::from(
        "/run/current-system/sw/share/hunspell",
    ));
    if let Some(user) = std::env::var_os("USER").filter(|user| !user.is_empty()) {
        directories.push(
            std::path::PathBuf::from("/etc/profiles/per-user")
                .join(user)
                .join("share/hunspell"),
        );
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut candidates = 0usize;
    let mut failure = None;
    for directory in directories
        .into_iter()
        .filter(|directory| !directory.as_os_str().is_empty())
        .filter(|directory| seen.insert(directory.clone()))
        .take(HUNSPELL_DIRECTORY_LIMIT)
    {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        let mut dictionaries: Vec<std::path::PathBuf> = entries
            .take(4_096)
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .and_then(std::ffi::OsStr::to_str)
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("dic"))
            })
            .collect();
        dictionaries.sort();
        for path in dictionaries {
            if candidates >= HUNSPELL_CANDIDATE_LIMIT {
                break;
            }
            candidates = candidates.saturating_add(1);
            match read_hunspell_pair(&path) {
                Ok(dictionary) => {
                    return (Some(std::sync::Arc::new(dictionary)), Some(path), None);
                }
                Err(error) => failure.get_or_insert(error),
            };
        }
    }
    // No dictionary at all is the usual state and the editor's status line
    // says so; only a dictionary that is present but unusable is a problem to
    // report when the window starts.
    let message = failure.map(|error| format!("no usable Hunspell dictionary was found: {error}"));
    (None, None, message)
}

pub(super) fn read_hunspell_pair(
    dictionary_path: &std::path::Path,
) -> Result<mneme_notes::editing::Dictionary, String> {
    let affix_path = dictionary_path.with_extension("aff");
    let affix = read_hunspell_file(&affix_path)?;
    let dictionary = read_hunspell_file(dictionary_path)?;
    mneme_notes::editing::Dictionary::parse_hunspell(&affix, &dictionary)
}

pub(super) fn read_hunspell_file(path: &std::path::Path) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if metadata.len() > mneme_notes::editing::SPELLING_FILE_LIMIT as u64 {
        return Err(format!(
            "{} exceeds the 4 MiB dictionary file limit",
            path.display()
        ));
    }
    let mut reader =
        std::io::Read::take(file, mneme_notes::editing::SPELLING_FILE_LIMIT as u64 + 1);
    let capacity =
        usize::try_from(metadata.len()).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut bytes = Vec::with_capacity(capacity);
    std::io::Read::read_to_end(&mut reader, &mut bytes)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if bytes.len() > mneme_notes::editing::SPELLING_FILE_LIMIT {
        return Err(format!(
            "{} exceeds the 4 MiB dictionary file limit",
            path.display()
        ));
    }
    String::from_utf8(bytes).map_err(|error| format!("{}: {error}", path.display()))
}

/// What the window remembers between runs.
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Remembered {
    pub(super) zoom_percent: u16,
    pub(super) is_dark: bool,
    /// `list` or `folders`.
    pub(super) sidebar: String,
}

pub(super) fn remember_vim(state: &mut State) -> Option<String> {
    let Some(store) = state.window_prefs.as_mut() else {
        return Some("no window settings store; this change lasts for the session".to_owned());
    };
    store
        .put(
            "vim",
            &mneme_desktop::notes::prefs::Vim {
                is_enabled: state.editing.vim.is_enabled(),
            },
        )
        .err()
        .map(|error| format!("Vim setting not saved: {error}"))
}

/// The settings section that names the theme file a vault uses.
pub(super) const THEME_SECTION: &str = "theme";
/// Theme files the palette lists at most.
pub(super) const THEME_LIMIT: usize = 64;

/// The theme file a vault uses, by name.
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct ChosenTheme {
    pub(super) name: String,
}

/// Note a folder vault's folder name and start its scan from nothing.
pub(super) fn adopt_folder(state: &mut State, vault: &mneme_desktop::notes::Vault) {
    if let Some(folder) = vault.folder() {
        state.folder_scan = Some(mneme_desktop::notes::folder::Scan::empty());
        state.folder_name = folder
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
    }
}

/// Keep a folder sync's walk for the next sync and return its status line,
/// if it changed or found anything.
pub(super) fn apply_folder_report(
    state: &mut State,
    synced: Result<mneme_desktop::notes::folder::Report, String>,
) -> Option<String> {
    match synced {
        Ok(report) => {
            views::sync::observe_folder_report(state, &report);
            let summary = report.summary();
            if state.compared_copy.as_ref().is_some_and(|copy| {
                !report
                    .conflicts
                    .iter()
                    .any(|item| item.conflict.copy == *copy)
            }) {
                state.compared_copy = None;
            }
            state.conflicts = report.conflicts;
            let has_resolved_missing = !state.missing_files.is_empty() && report.missing.is_empty();
            state.missing_files = report.missing;
            if state
                .missing_confirmation
                .as_ref()
                .is_some_and(|file| !state.missing_files.contains(file))
            {
                state.missing_confirmation = None;
            }
            state.folder_scan = Some(report.scan);
            summary.or_else(|| has_resolved_missing.then(|| "notes: no missing files".to_owned()))
        }
        Err(error) => {
            state.missing_files.clear();
            state.missing_confirmation = None;
            Some(format!("folder not synced: {error}"))
        }
    }
}
