//! One-pane mobile presentation over the shared folder-vault APIs.
//!
//! The phone view owns navigation and transient form state only. Listing,
//! indexing, search, capture, Inbox reads, proposal decisions and conflict
//! settlement stay in the existing desktop library and vault model.

pub mod capture;
mod ink;
pub mod media;
pub mod sync;
pub mod transport;
mod views;
use views::*;

pub const DEFAULT_VAULT_PATH: &str = "/sdcard/Sync/Mneme";
const MOBILE_ACTOR: &str = "android-user";
const SEARCH_LIMIT: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Access,
    List,
    Note,
    Details,
    Search,
    Capture,
    Inbox,
    Proposal,
    Ink,
    MediaCapture,
    Media,
    Exchange,
    Sync,
}

#[derive(Clone, Debug)]
pub enum Message {
    Back,
    RequestStorageAccess,
    FolderPath(String),
    Scope(String),
    StorageSettingsFailed(String),
    PreferencesFailed(String),
    RetryAccess,
    Refresh,
    OpenNote(mneme_core::RecordId),
    ShowDetails,
    OpenSearch,
    SearchInput(String),
    RunSearch,
    StartCapture,
    CaptureTitle(String),
    CaptureEdit(iced::widget::text_editor::Action),
    SaveCapture,
    OpenInbox,
    OpenProposal(mneme_core::RecordId),
    DecideProposal {
        should_accept: bool,
    },
    SettleConflict {
        review: Box<crate::notes::folder::ConflictReview>,
        resolution: crate::notes::folder::Resolution,
    },
    SettleConflictMergedKeepBoth {
        review: Box<crate::notes::folder::ConflictReview>,
    },
    /// Show the open note's source instead of its rendered blocks, or back.
    ToggleSource,
    /// Follow a link in the rendered note.
    OpenLink(String),
    NewInk,
    OpenInk {
        capture: mneme_core::SourcePin,
        location: Option<mneme_core::MediaLocation>,
    },
    Ink(super::ink::Event),
    OpenMediaCapture,
    BeginMediaCapture(capture::Kind),
    StopMediaCapture(String),
    SaveMediaCapture(String),
    DiscardMediaCapture(String),
    NativeEvents(String),
    PlatformFailed(String),
    Media(media::Event),
    Exchange(transport::Event),
    Sync(sync::Event),
    OpenPassage {
        document: mneme_core::RecordId,
        passage: mneme_notes::search::PassageMatch,
    },
    Resumed,
    Suspended,
    Tick,
}

/// What a tap in a rendered note means on the phone: links open notes;
/// footnotes, checklist boxes and hover cards are desktop-only.
impl crate::preview::view::Messages for Message {
    fn open_link(target: String) -> Self {
        Message::OpenLink(target)
    }

    fn footnote(_source: Option<String>) -> Option<Self> {
        None
    }

    fn toggle_task(_line: usize) -> Option<Self> {
        None
    }

    fn glance() -> Option<crate::preview::view::Glance<Self>> {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    OpenAllFilesSettings,
    NativeMedia(Vec<String>),
}

pub struct State {
    root: std::path::PathBuf,
    /// Where the workspaces of opened folders live, apart from the folders:
    /// a sync tool never sees them, and shared storage needs no file locks.
    workspaces: std::path::PathBuf,
    scope_text: String,
    route: Route,
    routes: Vec<Route>,
    vault: Option<crate::notes::Vault>,
    listing: Option<crate::notes::query::NoteListing>,
    folder_scan: crate::notes::folder::Scan,
    folder_report: Option<crate::notes::folder::Report>,
    status: Option<String>,
    is_access_denied: bool,
    query: String,
    search: Option<crate::notes::query::NoteSearch>,
    controller: Option<crate::model::WorkspaceController>,
    capture_title: String,
    capture_source: iced::widget::text_editor::Content,
    inbox: Option<crate::model::review::Inbox>,
    proposal: Option<crate::model::views::audit::ClaimInspector>,
    /// The open note's blocks as the rendered view shows them.
    rendered: Vec<crate::preview::Block>,
    is_source_shown: bool,
    /// The notes a followed link left, newest last, for Back.
    trail: Vec<mneme_core::RecordId>,
    ink: Option<super::ink::Panel>,
    ink_touch: Option<u64>,
    capture_store: capture::Store,
    captures: Vec<capture::JournalEntry>,
    /// The admission worker; what it returns is the capture and its outcome.
    capture_save: Option<
        std::thread::JoinHandle<(capture::JournalEntry, Result<mneme_core::RecordId, String>)>,
    >,
    discard_capture: Option<String>,
    native_effects: Vec<String>,
    media: media::Pane,
    transport: transport::Pane,
    p2p: sync::Pane,
    poll_ticks: u8,
}

impl State {
    pub fn open_folder(
        root: impl Into<std::path::PathBuf>,
        workspaces: impl Into<std::path::PathBuf>,
    ) -> State {
        State::open_folder_with_scope(root, workspaces, "user:default")
    }

    pub fn open_folder_with_scope(
        root: impl Into<std::path::PathBuf>,
        workspaces: impl Into<std::path::PathBuf>,
        scope_text: impl Into<String>,
    ) -> State {
        let workspaces = workspaces.into();
        let capture_root = workspaces.join("phone-media");
        let mut state = State {
            root: root.into(),
            workspaces,
            scope_text: scope_text.into(),
            route: Route::Access,
            routes: Vec::new(),
            vault: None,
            listing: None,
            folder_scan: crate::notes::folder::Scan::empty(),
            folder_report: None,
            status: None,
            is_access_denied: false,
            query: String::new(),
            search: None,
            controller: None,
            capture_title: String::new(),
            capture_source: iced::widget::text_editor::Content::new(),
            inbox: None,
            proposal: None,
            rendered: Vec::new(),
            is_source_shown: false,
            trail: Vec::new(),
            ink: None,
            ink_touch: None,
            capture_store: capture::Store::new(capture_root),
            captures: Vec::new(),
            capture_save: None,
            discard_capture: None,
            native_effects: Vec::new(),
            media: media::Pane::default(),
            transport: transport::Pane::default(),
            p2p: sync::Pane::default(),
            poll_ticks: 0,
        };
        state.open_selected_folder();
        if let Err(error) = state.reload_captures(true) {
            state.status = Some(error);
        }
        state
    }

    pub fn route(&self) -> Route {
        self.route
    }

    pub fn is_root_route(&self) -> bool {
        self.routes.is_empty()
    }

    pub fn folder_path(&self) -> &std::path::Path {
        &self.root
    }

    pub fn scope_text(&self) -> &str {
        &self.scope_text
    }

    pub fn listing(&self) -> Option<&crate::notes::query::NoteListing> {
        self.listing.as_ref()
    }

    pub fn search_results(&self) -> Option<&crate::notes::query::NoteSearch> {
        self.search.as_ref()
    }

    pub fn inbox(&self) -> Option<&crate::model::review::Inbox> {
        self.inbox.as_ref()
    }

    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    /// The title of the open note.
    pub fn open_title(&self) -> Option<&str> {
        self.controller
            .as_ref()
            .map(|controller| controller.state().title.as_str())
    }

    /// The open note's rendered blocks.
    pub fn rendered(&self) -> &[crate::preview::Block] {
        &self.rendered
    }

    /// Whether the note shows its source rather than its rendered blocks.
    pub fn is_source_shown(&self) -> bool {
        self.is_source_shown
    }

    /// Loaded mobile P2P sync settings and peer trust table, when initialized.
    pub fn p2p_state(&self) -> Option<&crate::notes::p2p::P2pSyncState> {
        self.p2p.state.as_ref()
    }

    /// Most recently exported `mneme.pairing-ticket/v1` text, when available.
    pub fn p2p_exported_ticket(&self) -> Option<&str> {
        self.p2p.exported_ticket.as_deref()
    }

    /// Number of unresolved sync conflicts reported by the last folder scan.
    pub fn p2p_merge_conflicts(&self) -> u32 {
        self.folder_report.as_ref().map_or(0, |report| {
            report
                .conflicts
                .iter()
                .fold(0u32, |count, _| count.saturating_add(1))
        })
    }

    /// Cumulative notes cleanly auto-merged via three-way Merkle-ancestor merge.
    pub fn p2p_auto_merged_count(&self) -> u32 {
        self.p2p.last_auto_merged
    }

    /// Live P2P sync status and zero-secret CLI preview summary, when loaded.
    pub fn p2p_status_summary(&self) -> Option<crate::notes::p2p::SyncStatusSummary> {
        self.p2p_summary()
    }

    /// App-private directory holding this vault's persisted P2P sync state.
    pub fn p2p_state_dir(&self) -> Option<&std::path::Path> {
        self.p2p.store_dir.as_deref()
    }

    /// Unresolved folder conflicts from the latest folder scan.
    pub fn folder_conflicts(&self) -> &[crate::notes::folder::Conflicted] {
        self.folder_report
            .as_ref()
            .map_or(&[], |report| report.conflicts.as_slice())
    }

    pub fn update(&mut self, message: Message) -> Effect {
        match message {
            Message::Back => self.back(),
            Message::RequestStorageAccess => return Effect::OpenAllFilesSettings,
            Message::FolderPath(path) => self.update_folder_path(path),
            Message::Scope(scope) => self.update_scope_text(scope),
            Message::StorageSettingsFailed(error) => self.update_storage_settings_failed(error),
            Message::PreferencesFailed(error) => self.update_preferences_failed(error),
            Message::RetryAccess => self.open_selected_folder(),
            Message::Refresh => self.refresh_folder(),
            Message::OpenNote(document) => self.open_note(document),
            Message::ShowDetails => self.push_route(Route::Details),
            Message::OpenSearch => self.push_route(Route::Search),
            Message::SearchInput(query) => {
                self.query = query;
                self.search = None;
            }
            Message::RunSearch => self.run_search(),
            Message::StartCapture => self.start_capture(),
            Message::CaptureTitle(title) => self.capture_title = title,
            Message::CaptureEdit(action) => self.capture_source.perform(action),
            Message::SaveCapture => self.save_capture(),
            Message::OpenInbox => self.open_inbox(),
            Message::OpenProposal(claim) => self.open_proposal(claim),
            Message::DecideProposal { should_accept } => self.decide_proposal(should_accept),
            Message::SettleConflict { review, resolution } => {
                self.settle_conflict(&review, resolution)
            }
            Message::SettleConflictMergedKeepBoth { review } => {
                self.settle_conflict_merged_keep_both(&review)
            }
            Message::ToggleSource => self.is_source_shown = !self.is_source_shown,
            Message::OpenLink(target) => self.follow_link(&target),
            Message::NewInk => self.new_ink(),
            Message::OpenInk { capture, location } => self.open_ink(capture, location.as_ref()),
            Message::Ink(event) => self.ink_event(event),
            Message::OpenMediaCapture => self.update_open_media_capture(),
            Message::BeginMediaCapture(kind) => self.update_begin_media_capture(kind),
            Message::StopMediaCapture(id) => self.update_stop_media_capture(id),
            Message::SaveMediaCapture(id) => self.update_save_media_capture(id),
            Message::DiscardMediaCapture(id) => {
                if let Some(effect) = self.update_discard_media_capture(id) {
                    return effect;
                }
            }
            Message::NativeEvents(json) => self.update_native_media_events(&json),
            Message::PlatformFailed(error) => self.update_platform_failed(error),
            Message::Media(event) => self.media_event(event),
            Message::Exchange(event) => self.transport_event(event),
            Message::Sync(event) => self.sync_event(event),
            Message::OpenPassage { document, passage } => {
                self.update_open_passage(document, passage);
            }
            Message::Resumed => self.resume_media(),
            Message::Suspended => self.suspend_media(),
            Message::Tick => self.update_tick(),
        }
        self.native_effect()
    }

    /// A vault path or scope change ends the open ink session first: that
    /// canvas belongs to the vault being left.
    fn update_folder_path(&mut self, path: String) {
        self.leave_vault();
        self.ink = None;
        self.ink_touch = None;
        self.root = std::path::PathBuf::from(path);
    }

    fn update_scope_text(&mut self, scope: String) {
        self.leave_vault();
        self.ink = None;
        self.ink_touch = None;
        self.scope_text = scope;
    }

    fn update_storage_settings_failed(&mut self, error: String) {
        self.status = Some(format!("Cannot open Android storage settings: {error}"));
    }

    fn update_preferences_failed(&mut self, error: String) {
        self.status = Some(format!("Cannot save mobile vault preference: {error}"));
    }

    fn update_open_media_capture(&mut self) {
        self.push_route(Route::MediaCapture);
        if let Err(error) = self.reload_captures(false) {
            self.status = Some(error);
        }
    }

    fn update_begin_media_capture(&mut self, kind: capture::Kind) {
        if let Err(error) = self.begin_media_capture(kind) {
            self.status = Some(error);
        }
    }

    fn update_save_media_capture(&mut self, id: String) {
        if let Err(error) = self.save_media_capture(&id) {
            self.status = Some(error);
        }
    }

    fn update_native_media_events(&mut self, json: &str) {
        if let Err(error) = self.native_media_events(json) {
            self.status = Some(error);
        }
    }

    fn update_open_passage(
        &mut self,
        document: mneme_core::RecordId,
        passage: mneme_notes::search::PassageMatch,
    ) {
        self.open_note(document);
        if self
            .controller
            .as_ref()
            .is_some_and(|controller| controller.state().document == document)
        {
            self.media_event(media::Event::Located(passage));
        }
    }

    fn update_stop_media_capture(&mut self, id: String) {
        if let Some(capture) = self.captures.iter().find(|c| c.id == id) {
            let op = if capture.kind == capture::Kind::Record {
                "stop-recording"
            } else {
                "abandon"
            };
            self.native_effects
                .push(serde_json::json!({"op":op,"id":id}).to_string());
        }
    }

    fn update_tick(&mut self) {
        self.capture_tick();
        self.media_tick();
        self.transport_tick();
        self.poll_ticks = self.poll_ticks.wrapping_add(1);
        if self.poll_ticks.is_multiple_of(8)
            && self.media.review.is_some()
            && let Err(error) = self.reload_media()
        {
            self.clear_media();
            self.status = Some(error);
        }
    }

    fn update_platform_failed(&mut self, error: String) {
        for capture in &mut self.captures {
            if matches!(
                capture.phase,
                capture::Phase::Waiting | capture::Phase::Recording
            ) {
                capture.phase = capture::Phase::Uncertain;
                capture.detail = format!(
                    "Native request has no completion receipt; wait for a terminal result, stop it, or restart before recovering: {error}"
                );
                if let Err(failure) = self.capture_store.write(capture) {
                    self.status = Some(failure);
                }
            }
        }
        self.status = Some(error);
    }

    fn update_discard_media_capture(&mut self, id: String) -> Option<Effect> {
        if self.capture_save.is_some() {
            self.status = Some(
                "Wait for the capture's admission receipt before discarding staging.".to_owned(),
            );
            return Some(self.native_effect());
        }
        if self.discard_capture.as_ref() == Some(&id) {
            if let Some(capture) = self.captures.iter_mut().find(|c| c.id == id)
                && let Err(error) = self.capture_store.discard(capture)
            {
                self.status = Some(error);
            }
            self.discard_capture = None;
        } else {
            self.discard_capture = Some(id);
        }
        None
    }

    pub fn view(&self) -> iced::Element<'_, Message> {
        let body = match self.route {
            Route::Access => self.access_view(),
            Route::List => self.list_view(),
            Route::Note => self.note_view(),
            Route::Details => self.details_view(),
            Route::Search => self.search_view(),
            Route::Capture => self.capture_view(),
            Route::Inbox => self.inbox_view(),
            Route::Proposal => self.proposal_view(),
            Route::Ink => self.ink.as_ref().map_or_else(
                || iced::widget::text("Ink unavailable; return to notes.").into(),
                |panel| panel.view().map(Message::Ink),
            ),
            Route::MediaCapture => self.capture_media_view(),
            Route::Media => self.media_view(),
            Route::Exchange => self.exchange_view(),
            Route::Sync => self.sync_view(),
        };
        let page = iced::widget::column![self.header(), self.status_view(), body]
            .spacing(crate::design::SPACE_SM)
            .padding(crate::design::SPACE_MD);
        iced::widget::container(page)
            .width(iced::Length::Fill)
            .height(iced::Length::Fill)
            .style(crate::design::card)
            .into()
    }

    fn open_selected_folder(&mut self) {
        self.is_access_denied = false;
        if !self.root.is_absolute() {
            self.status = Some("The vault path must be absolute.".to_owned());
            self.route = Route::Access;
            return;
        }
        match std::fs::read_dir(&self.root) {
            Ok(_) => self.open_vault(),
            Err(error) => self.folder_access_failed(error),
        }
    }

    fn leave_vault(&mut self) {
        self.clear_media();
        self.vault = None;
        self.controller = None;
        self.listing = None;
        self.search = None;
        self.inbox = None;
        self.proposal = None;
        self.rendered.clear();
        self.trail.clear();
        self.captures.clear();
        self.transport.folder.clear();
        self.transport.report.clear();
        self.p2p.clear();
        self.folder_scan = crate::notes::folder::Scan::empty();
        self.folder_report = None;
        self.routes.clear();
        self.route = Route::Access;
    }

    fn folder_access_failed(&mut self, error: std::io::Error) {
        self.is_access_denied = error.kind() == std::io::ErrorKind::PermissionDenied;
        self.status = Some(if self.is_access_denied {
            "Android has not granted Mneme All files access. Grant it only if you want Mneme to read and write the configured Syncthing folder.".to_owned()
        } else if error.kind() == std::io::ErrorKind::NotFound {
            "The configured folder does not exist. Create or sync it with your file-sync app, then retry.".to_owned()
        } else {
            format!("Cannot open the configured folder: {error}")
        });
        self.route = Route::Access;
    }

    fn open_vault(&mut self) {
        let scope = match parse_scope(&self.scope_text) {
            Ok(scope) => scope,
            Err(error) => {
                self.status = Some(error);
                return;
            }
        };
        let vault = match self.workspace_path().and_then(|workspace| {
            crate::notes::Vault::ensure_external_folder(&workspace, &self.root, MOBILE_ACTOR, scope)
                .map_err(|error| error.to_string())
        }) {
            Ok(vault) => vault,
            Err(error) => {
                self.status = Some(format!("Cannot open folder vault: {error}"));
                self.route = Route::Access;
                return;
            }
        };
        self.vault = Some(vault);
        self.ink = None;
        self.ink_touch = None;
        self.route = Route::List;
        self.routes.clear();
        self.refresh_folder();
    }

    /// The workspace of the selected folder: one per folder path, so choosing
    /// another folder never reuses the first folder's notes.
    fn workspace_path(&self) -> Result<std::path::PathBuf, String> {
        if !self.workspaces.is_absolute() {
            return Err("Android reported no app storage for Mneme's workspaces.".to_owned());
        }
        let key =
            mneme_core::ContentDigest::of_source_bytes(self.root.as_os_str().as_encoded_bytes());
        Ok(self.workspaces.join(&key.to_hex()[..16]))
    }

    fn refresh_folder(&mut self) {
        self.revalidate_ink();
        let result = match self.vault.as_ref() {
            Some(vault) => vault.sync_folder(&self.folder_scan),
            None => return,
        };
        match result {
            Ok(report) => {
                self.folder_scan = report.scan.clone();
                self.status = report.summary();
                self.observe_p2p_folder_report(&report);
                self.folder_report = Some(report);
                self.reload_listing();
            }
            Err(error) => self.status = Some(format!("Vault refresh failed: {error}")),
        }
    }

    fn reload_listing(&mut self) {
        let listing = self.vault.as_ref().map(crate::notes::Vault::notes);
        match listing {
            Some(Ok(listing)) => self.listing = Some(listing),
            Some(Err(error)) => self.status = Some(format!("Note list failed: {error}")),
            None => self.status = Some("No folder vault is open.".to_owned()),
        }
    }

    fn run_search(&mut self) {
        let Some(vault) = self.vault.as_ref() else {
            self.status = Some("Open a folder vault before searching.".to_owned());
            return;
        };
        match vault.search_notes(&self.query, SEARCH_LIMIT) {
            Ok(search) => {
                self.status = Some(format!(
                    "Searched {} notes · {} results{}",
                    search.scanned,
                    search.hits.len(),
                    if search.exhaustive {
                        " · complete"
                    } else {
                        " · bounded"
                    }
                ));
                self.search = Some(search);
            }
            Err(error) => self.status = Some(format!("Search refused: {error}")),
        }
    }

    fn start_capture(&mut self) {
        self.capture_title.clear();
        self.capture_source = iced::widget::text_editor::Content::new();
        self.push_route(Route::Capture);
    }

    fn save_capture(&mut self) {
        let Some(created) = self.capture_note() else {
            return;
        };
        match created {
            Ok(document) => {
                self.refresh_folder();
                self.status = Some("Note captured in the selected folder vault.".to_owned());
                self.open_note(document);
            }
            Err(error) => self.status = Some(format!("Capture refused: {error}")),
        }
    }

    /// Create the note from the capture form, or say why it cannot.
    fn capture_note(&mut self) -> Option<Result<mneme_core::RecordId, crate::model::UiError>> {
        let title = self.capture_title.trim().to_owned();
        let source = self.capture_source.text();
        let Some(vault) = self.vault.as_ref() else {
            self.status = Some("Open a folder vault before capturing a note.".to_owned());
            return None;
        };
        Some(
            vault.create_note_from_source(crate::notes::creation::AuthoredNote {
                title: &title,
                format: mneme_notes::Format::Markdown,
                source: &source,
            }),
        )
    }

    /// Open a note from the list, search or Inbox: a new trail of links.
    fn open_note(&mut self, document: mneme_core::RecordId) {
        self.trail.clear();
        self.show_note(document);
    }

    /// Open a note and render it.
    fn show_note(&mut self, document: mneme_core::RecordId) {
        self.ink = None;
        self.ink_touch = None;
        self.clear_media();
        self.controller = None;
        self.rendered.clear();
        let result = self
            .vault
            .as_ref()
            .ok_or_else(|| "Open a folder vault before opening a note.".to_owned())
            .and_then(|vault| vault.open_note(document).map_err(|error| error.to_string()));
        match result {
            Ok(controller) => {
                let format = mneme_notes::Format::of_path(&controller.state().path);
                let blocks = crate::preview::parse_in(format, controller.draft_source());
                self.rendered = match self.vault.as_ref().map(crate::notes::Vault::index) {
                    Some(Ok(index)) => {
                        crate::preview::transclusion::labelled(blocks, &index, document)
                    }
                    Some(Err(_)) | None => blocks,
                };
                self.controller = Some(controller);
                self.push_route(Route::Note);
            }
            Err(error) => self.status = Some(format!("Cannot open note: {error}")),
        }
    }

    /// Open the note, or the note holding the block, a link names; Back
    /// returns to the note the link was in.
    fn follow_link(&mut self, target: &str) {
        if let Ok(capture) = crate::model::media::ink::parse_target(target) {
            self.open_ink(capture, None);
            return;
        } else if let Some(reference) = mneme_notes::linking::media::parse_target(target) {
            self.media_event(media::Event::Open(Some(mneme_core::SourcePin::new(
                reference.source,
                reference.revision,
            ))));
            return;
        }
        if target.starts_with("https://") || target.starts_with("http://") {
            self.status = Some(format!("Web links do not open on the phone yet: {target}"));
            return;
        }
        let Some(current) = self
            .controller
            .as_ref()
            .map(|controller| controller.state().document)
        else {
            return;
        };
        let index = match self.vault.as_ref().map(crate::notes::Vault::index) {
            Some(Ok(index)) => index,
            Some(Err(error)) => {
                self.status = Some(format!("Cannot follow the link: {error}"));
                return;
            }
            None => return,
        };
        match linked_document(&index, current, target) {
            Ok(document) if document == current => {}
            Ok(document) => {
                self.trail.push(current);
                self.show_note(document);
            }
            Err(reason) => self.status = Some(reason),
        }
    }

    fn open_inbox(&mut self) {
        self.refresh_folder();
        let inbox = self.vault.as_ref().map(crate::notes::Vault::inbox);
        match inbox {
            Some(Ok(inbox)) => {
                self.inbox = Some(inbox);
                self.proposal = None;
                self.push_route(Route::Inbox);
            }
            Some(Err(error)) => self.status = Some(format!("Inbox read failed: {error}")),
            None => {
                self.status = Some("Open a folder vault before reviewing the Inbox.".to_owned())
            }
        }
    }

    fn open_proposal(&mut self, claim: mneme_core::RecordId) {
        if self.controller.is_none()
            && let Err(error) = self.ensure_review_controller()
        {
            self.status = Some(error);
            return;
        }
        let result = self
            .controller
            .as_ref()
            .map(|controller| controller.claim_inspector(claim));
        match result {
            Some(Ok(inspector)) => {
                self.proposal = Some(inspector);
                self.push_route(Route::Proposal);
            }
            Some(Err(error)) => self.status = Some(format!("Proposal inspection failed: {error}")),
            None => self.status = Some("No workspace is open.".to_owned()),
        }
    }

    fn ensure_review_controller(&mut self) -> Result<(), String> {
        if self.controller.is_some() {
            return Ok(());
        }
        let document = self
            .listing
            .as_ref()
            .and_then(|listing| listing.notes.first())
            .map(|note| note.document)
            .ok_or_else(|| "Open a note before inspecting Inbox proposals.".to_owned())?;
        let vault = self
            .vault
            .as_ref()
            .ok_or_else(|| "Open a folder vault before inspecting proposals.".to_owned())?;
        self.controller = Some(
            vault
                .open_note(document)
                .map_err(|error| format!("Cannot open proposal workspace: {error}"))?,
        );
        Ok(())
    }

    fn decide_proposal(&mut self, should_accept: bool) {
        let result = match (self.controller.as_mut(), self.proposal.as_ref()) {
            (Some(controller), Some(inspector)) => {
                if should_accept {
                    controller.accept_proposal(inspector, "")
                } else {
                    controller.reject_proposal(inspector, "")
                }
            }
            _ => {
                self.status = Some("Open a proposal in an active workspace first.".to_owned());
                return;
            }
        };
        match result {
            Ok(outcome) => {
                let status = outcome.status;
                self.load_inbox();
                self.status = Some(status);
                self.back();
            }
            Err(error) => self.status = Some(format!("Proposal decision refused: {error}")),
        }
    }

    fn settle_conflict(
        &mut self,
        review: &crate::notes::folder::ConflictReview,
        resolution: crate::notes::folder::Resolution,
    ) {
        let result = match (self.vault.as_ref(), self.folder_report.as_ref()) {
            (Some(vault), Some(report)) => report
                .conflicts
                .iter()
                .find(|item| item.review() == Some(review))
                .map(|_| vault.settle_conflict(review, resolution))
                .unwrap_or_else(|| {
                    Err(crate::model::UiError::State(
                        "that conflict is no longer in the current folder report".to_owned(),
                    ))
                }),
            _ => Err(crate::model::UiError::State(
                "the folder conflict report is unavailable".to_owned(),
            )),
        };
        match result {
            Ok(status) => {
                self.load_inbox();
                self.status = Some(status);
            }
            Err(error) => {
                self.folder_scan = crate::notes::folder::Scan::empty();
                self.load_inbox();
                self.status = Some(format!("Conflict decision refused: {error}"));
            }
        }
    }

    fn settle_conflict_merged_keep_both(&mut self, review: &crate::notes::folder::ConflictReview) {
        let resolved = self
            .folder_report
            .as_ref()
            .and_then(|report| {
                report
                    .conflicts
                    .iter()
                    .find(|item| item.review() == Some(review))
            })
            .and_then(|conflict| conflict.three_way.as_ref())
            .ok_or_else(|| {
                "structured three-way conflict data is unavailable for this copy".to_owned()
            })
            .and_then(|three_way| {
                let choices =
                    vec![crate::notes::folder::merge::HunkChoice::KeepBoth; three_way.hunks.len()];
                three_way.resolve_hunks(&choices)
            });
        match resolved {
            Ok(merged) => {
                self.settle_conflict(review, crate::notes::folder::Resolution::UseMerged(merged))
            }
            Err(error) => {
                self.status = Some(format!("Three-way merge resolution failed: {error}"));
            }
        }
    }

    fn load_inbox(&mut self) {
        self.refresh_folder();
        match self.vault.as_ref().map(crate::notes::Vault::inbox) {
            Some(Ok(inbox)) => self.inbox = Some(inbox),
            Some(Err(error)) => self.status = Some(format!("Inbox refresh failed: {error}")),
            None => self.status = Some("No folder vault is open.".to_owned()),
        }
    }

    fn push_route(&mut self, route: Route) {
        if route != self.route {
            self.routes.push(self.route);
            self.route = route;
        }
    }

    fn back(&mut self) {
        if self.route == Route::Ink {
            self.ink = None;
            self.ink_touch = None;
            self.routes.pop();
            self.route = Route::Note;
            if let Some(document) = self
                .controller
                .as_ref()
                .map(|controller| controller.state().document)
            {
                self.show_note(document);
            }
            return;
        }
        if self.route == Route::Media {
            self.clear_media();
        }
        if self.route == Route::Note
            && let Some(previous) = self.trail.pop()
        {
            self.show_note(previous);
            return;
        }
        if let Some(route) = self.routes.pop() {
            self.route = route;
        }
    }

    pub(in crate::shell::mobile) fn reload_captures(
        &mut self,
        is_restart: bool,
    ) -> Result<(), String> {
        if is_restart {
            self.clear_media();
        }
        let workspace = self.workspace_path()?;
        let mut captures = self
            .capture_store
            .all()?
            .into_iter()
            .filter(|c| c.workspace == workspace && c.scope == self.scope_text)
            .collect::<Vec<_>>();
        self.capture_store.refresh(&mut captures)?;
        if is_restart {
            for capture in &mut captures {
                if matches!(
                    capture.phase,
                    crate::shell::mobile::capture::Phase::Waiting
                        | crate::shell::mobile::capture::Phase::Recording
                        | crate::shell::mobile::capture::Phase::Uncertain
                ) && capture.kind == crate::shell::mobile::capture::Kind::Record
                {
                    capture.phase = crate::shell::mobile::capture::Phase::Interrupted;
                    capture.detail = "Recording interrupted by activity/process loss; recover complete frames or discard".to_owned();
                    self.capture_store.write(capture)?;
                }
                if capture.phase == crate::shell::mobile::capture::Phase::Saved {
                    self.capture_store.release_saved(capture)?;
                }
            }
        }
        self.captures = captures;
        Ok(())
    }

    pub(in crate::shell::mobile) fn begin_media_capture(
        &mut self,
        kind: crate::shell::mobile::capture::Kind,
    ) -> Result<(), String> {
        if self.capture_save.is_some() {
            return Err("wait for the captured original to finish saving".to_owned());
        }
        if self.captures.iter().any(|c| {
            matches!(
                c.phase,
                crate::shell::mobile::capture::Phase::Waiting
                    | crate::shell::mobile::capture::Phase::Recording
                    | crate::shell::mobile::capture::Phase::Uncertain
            )
        }) {
            return Err("another capture is active; stop or cancel it first".to_owned());
        }
        self.vault.as_ref().ok_or("open a vault before capturing")?;
        let capture = self.capture_store.begin(
            &self.root,
            &self.workspace_path()?,
            &self.scope_text,
            &self.capture_title,
            kind,
        )?;
        let request = self.capture_store.request(&capture)?;
        self.captures.push(capture);
        self.native_effects.push(request);
        self.status = Some(
            "Capture staged privately. A permission request or picker is not a saved original."
                .to_owned(),
        );
        Ok(())
    }

    pub(in crate::shell::mobile) fn save_media_capture(&mut self, id: &str) -> Result<(), String> {
        if self.capture_save.is_some() {
            return Err("another capture is being saved".to_owned());
        }
        let mut capture = self
            .captures
            .iter()
            .find(|c| c.id == id)
            .ok_or("capture no longer exists")?
            .clone();
        if !capture.recoverable() {
            return Err("capture has no finalized/recoverable original; denial and cancellation cannot be retried as successful captures".to_owned());
        }
        let vault = crate::notes::Vault::open(
            self.workspace_path()?,
            crate::shell::mobile::MOBILE_ACTOR,
            crate::shell::mobile::parse_scope(&self.scope_text)?,
        );
        let store = self.capture_store.clone();
        let worker = std::thread::Builder::new()
            .name("mneme-phone-admission".to_owned())
            .spawn(move || {
                let mut result = store.admit(&mut capture, &vault);
                if let Err(error) = &result
                    && capture.phase != crate::shell::mobile::capture::Phase::Saved
                {
                    let refusal = error.clone();
                    capture.detail = refusal.clone();
                    if let Err(journal) = store.write(&capture) {
                        result = Err(format!(
                            "{refusal}; the capture journal could not record it: {journal}"
                        ));
                    }
                }
                (capture, result)
            })
            .map_err(|e| e.to_string())?;
        self.capture_save = Some(worker);
        self.status =
            Some("Admitting original bytes through the core; not yet reported saved".to_owned());
        Ok(())
    }

    pub(in crate::shell::mobile) fn capture_tick(&mut self) {
        let completed = self
            .capture_save
            .take_if(|worker| worker.is_finished())
            .map(|worker| worker.join().map_err(|_| "Capture completion is uncertain; restart/recover its owned journal, do not capture again".to_owned()));
        if let Some(result) = completed {
            match result {
                Ok((capture, outcome)) => self.capture_completed(capture, outcome),
                Err(error) => self.status = Some(error),
            }
        }
        if let Err(error) = self.capture_store.refresh(&mut self.captures) {
            self.status = Some(error);
        }
    }

    /// Adopt a finished admission, unless the reader moved to another vault
    /// or scope meanwhile.
    fn capture_completed(
        &mut self,
        capture: crate::shell::mobile::capture::JournalEntry,
        outcome: Result<mneme_core::RecordId, String>,
    ) {
        let is_same_vault = capture.workspace == self.workspace_path().unwrap_or_default()
            && capture.scope == self.scope_text;
        if !is_same_vault {
            return;
        }
        if let Some(existing) = self.captures.iter_mut().find(|c| c.id == capture.id) {
            *existing = capture;
        }
        match outcome {
            Ok(document) => {
                self.reload_listing();
                self.open_note(document);
                self.status = Some("Original saved. Recognition pending; local/peer processing can be configured later.".to_owned());
            }
            Err(error) => self.status = Some(format!("Capture remains in recovery: {error}")),
        }
    }

    pub(in crate::shell::mobile) fn capture_media_view(
        &self,
    ) -> iced::Element<'_, crate::shell::mobile::Message> {
        let mut column = iced::widget::column![
            iced::widget::text_input("Capture title (optional)", &self.capture_title).on_input(crate::shell::mobile::Message::CaptureTitle),
            iced::widget::text("Only foreground audio is recorded. Leaving the activity finalizes what was heard; picker/camera denial or cancellation does not save a capture."),
            iced::widget::button("Record voice memo").on_press(crate::shell::mobile::Message::BeginMediaCapture(crate::shell::mobile::capture::Kind::Record)),
            iced::widget::button("Pick image, PDF or audio").on_press(crate::shell::mobile::Message::BeginMediaCapture(crate::shell::mobile::capture::Kind::Pick)),
            iced::widget::button("Capture page with system camera").on_press(crate::shell::mobile::Message::BeginMediaCapture(crate::shell::mobile::capture::Kind::Camera)),
        ].spacing(crate::design::SPACE_SM);
        for item in self.captures.iter().rev() {
            if item.phase == crate::shell::mobile::capture::Phase::Discarded {
                continue;
            }
            column = column.push(iced::widget::text(format!(
                "{} · {:?}\n{}",
                item.title, item.phase, item.detail
            )));
            if matches!(
                item.phase,
                crate::shell::mobile::capture::Phase::Waiting
                    | crate::shell::mobile::capture::Phase::Recording
                    | crate::shell::mobile::capture::Phase::Uncertain
            ) {
                column = column.push(
                    iced::widget::button("Stop / cancel platform capture").on_press(
                        crate::shell::mobile::Message::StopMediaCapture(item.id.clone()),
                    ),
                );
            } else if item.phase == crate::shell::mobile::capture::Phase::Saved {
                if let Some(document) = item
                    .document
                    .as_deref()
                    .and_then(|id| mneme_core::RecordId::from_hex(id).ok())
                {
                    column = column.push(
                        iced::widget::button("Open saved capture note")
                            .on_press(crate::shell::mobile::Message::OpenNote(document)),
                    );
                }
            } else {
                if item.recoverable() {
                    column = column.push(
                        iced::widget::button("Save / recover original (recognition can wait)")
                            .on_press_maybe(self.capture_save.is_none().then(|| {
                                crate::shell::mobile::Message::SaveMediaCapture(item.id.clone())
                            })),
                    );
                }
                column = column.push(
                    iced::widget::button(if self.discard_capture.as_deref() == Some(&item.id) {
                        "Confirm discard staged bytes"
                    } else {
                        "Discard staged bytes…"
                    })
                    .on_press(
                        crate::shell::mobile::Message::DiscardMediaCapture(item.id.clone()),
                    ),
                );
            }
        }
        iced::widget::scrollable(column)
            .height(iced::Length::Fill)
            .into()
    }

    pub(in crate::shell::mobile) fn private_configuration(&self) -> std::path::PathBuf {
        self.workspaces.join("configuration")
    }

    pub(in crate::shell::mobile) fn native_effect(&mut self) -> crate::shell::mobile::Effect {
        if self.native_effects.is_empty() {
            crate::shell::mobile::Effect::None
        } else {
            crate::shell::mobile::Effect::NativeMedia(std::mem::take(&mut self.native_effects))
        }
    }

    pub(in crate::shell::mobile) fn resume_media(&mut self) {
        if self.vault.is_none() {
            self.open_selected_folder();
        } else {
            self.refresh_folder();
            if self.controller.is_some()
                && let Err(error) = self.reload_media()
            {
                self.clear_media();
                self.status = Some(error);
            }
        }
        if let Err(error) = self.reload_captures(false) {
            self.status = Some(error);
        }
    }

    pub(in crate::shell::mobile) fn suspend_media(&mut self) {
        self.clear_media();
        // Java owns the lifecycle stop. Do not offer recovery until its
        // terminal receipt says the writer has closed, or a fresh process
        // explicitly recovers a journal left by the dead process.
        for capture in &mut self.captures {
            if capture.kind == crate::shell::mobile::capture::Kind::Record
                && matches!(
                    capture.phase,
                    crate::shell::mobile::capture::Phase::Waiting
                        | crate::shell::mobile::capture::Phase::Recording
                )
            {
                capture.detail = "Foreground ended; waiting for finalized input, or recover complete frames after restart".to_owned();
                if let Err(error) = self.capture_store.write(capture) {
                    self.status = Some(error);
                }
            }
        }
        if self.route == crate::shell::mobile::Route::Media {
            self.media.image = None;
        }
    }
}

#[cfg(test)]
mod tests;
