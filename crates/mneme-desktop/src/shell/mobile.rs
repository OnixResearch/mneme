//! One-pane mobile presentation over the shared folder-vault APIs.
//!
//! The phone view owns navigation and transient form state only. Listing,
//! indexing, search, capture, Inbox reads, proposal decisions and conflict
//! settlement stay in the existing desktop library and vault model.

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
        copy_path: String,
        resolution: crate::notes::folder::Resolution,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    OpenAllFilesSettings,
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
    listing: Option<crate::notes::NoteListing>,
    folder_scan: crate::notes::folder::Scan,
    folder_report: Option<crate::notes::folder::Report>,
    status: Option<String>,
    is_access_denied: bool,
    query: String,
    search: Option<crate::notes::NoteSearch>,
    controller: Option<crate::model::WorkspaceController>,
    capture_title: String,
    capture_source: iced::widget::text_editor::Content,
    inbox: Option<crate::model::review::Inbox>,
    proposal: Option<crate::model::ClaimInspector>,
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
        let mut state = State {
            root: root.into(),
            workspaces: workspaces.into(),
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
        };
        state.open_selected_folder();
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

    pub fn listing(&self) -> Option<&crate::notes::NoteListing> {
        self.listing.as_ref()
    }

    pub fn search_results(&self) -> Option<&crate::notes::NoteSearch> {
        self.search.as_ref()
    }

    pub fn inbox(&self) -> Option<&crate::model::review::Inbox> {
        self.inbox.as_ref()
    }

    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    pub fn update(&mut self, message: Message) -> Effect {
        match message {
            Message::Back => self.back(),
            Message::RequestStorageAccess => return Effect::OpenAllFilesSettings,
            Message::FolderPath(path) => self.root = std::path::PathBuf::from(path),
            Message::Scope(scope) => self.scope_text = scope,
            Message::StorageSettingsFailed(error) => {
                self.status = Some(format!("Cannot open Android storage settings: {error}"));
            }
            Message::PreferencesFailed(error) => {
                self.status = Some(format!("Cannot save mobile vault preference: {error}"));
            }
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
            Message::SettleConflict {
                copy_path,
                resolution,
            } => self.settle_conflict(&copy_path, resolution),
        }
        Effect::None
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
        let result = match self.vault.as_ref() {
            Some(vault) => vault.sync_folder(&self.folder_scan),
            None => return,
        };
        match result {
            Ok(report) => {
                self.folder_scan = report.scan.clone();
                self.status = report.summary();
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
        let title = self.capture_title.trim().to_owned();
        let source = self.capture_source.text();
        let created = match self.vault.as_ref() {
            Some(vault) => {
                vault.create_note_from_source(&title, mneme_notes::Format::Markdown, &source)
            }
            None => {
                self.status = Some("Open a folder vault before capturing a note.".to_owned());
                return;
            }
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

    fn open_note(&mut self, document: mneme_core::RecordId) {
        let result = self
            .vault
            .as_ref()
            .ok_or_else(|| "Open a folder vault before opening a note.".to_owned())
            .and_then(|vault| vault.open_note(document).map_err(|error| error.to_string()));
        match result {
            Ok(controller) => {
                self.controller = Some(controller);
                self.push_route(Route::Note);
            }
            Err(error) => self.status = Some(format!("Cannot open note: {error}")),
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

    fn settle_conflict(&mut self, copy_path: &str, resolution: crate::notes::folder::Resolution) {
        let result = match (self.vault.as_ref(), self.folder_report.as_ref()) {
            (Some(vault), Some(report)) => report
                .conflicts
                .iter()
                .find(|item| item.conflict.copy == copy_path)
                .map(|item| vault.settle_conflict(&item.conflict, resolution))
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
            Err(error) => self.status = Some(format!("Conflict decision refused: {error}")),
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
        if let Some(route) = self.routes.pop() {
            self.route = route;
        }
    }

    fn header(&self) -> iced::Element<'_, Message> {
        let title = match self.route {
            Route::Access => "Folder access",
            Route::List => "Notes",
            Route::Note => "Note",
            Route::Details => "Details",
            Route::Search => "Search",
            Route::Capture => "Quick capture",
            Route::Inbox => "Inbox",
            Route::Proposal => "Review proposal",
        };
        let mut row = iced::widget::row![iced::widget::text(title).size(crate::design::TEXT_TITLE)]
            .spacing(crate::design::SPACE_SM)
            .align_y(iced::Alignment::Center);
        if !self.is_root_route() {
            row = row.push(
                iced::widget::button("Back")
                    .style(crate::design::secondary_button)
                    .on_press(Message::Back),
            );
        }
        row.into()
    }

    fn status_view(&self) -> iced::Element<'_, Message> {
        match self.status.as_deref() {
            Some(status) => iced::widget::container(
                iced::widget::text(status)
                    .size(crate::design::TEXT_SM)
                    .style(crate::design::muted_text),
            )
            .padding(crate::design::SPACE_SM)
            .style(crate::design::card)
            .into(),
            None => iced::widget::Space::new().into(),
        }
    }

    fn access_view(&self) -> iced::Element<'_, Message> {
        let path = self.root.display().to_string();
        let detail = if self.is_access_denied {
            "Mneme needs Android's special All files access permission to read and write this configured folder. Android will show a separate system screen; you can leave permission off and return without granting it."
        } else {
            "Mneme only opens the folder path below. It does not choose another folder, change Syncthing, or claim that files have synced. Create this folder in your sync app first."
        };
        iced::widget::column![
            iced::widget::text("Connect an existing folder vault")
                .size(crate::design::TEXT_LG),
            iced::widget::text(detail).size(crate::design::TEXT_BODY),
            iced::widget::text("Folder path").size(crate::design::TEXT_SM),
            iced::widget::text_input(DEFAULT_VAULT_PATH, &path)
                .on_input(Message::FolderPath)
                .style(crate::design::text_input_style)
                .width(iced::Length::Fill),
            iced::widget::text_input("Scope: class:local", &self.scope_text)
                .on_input(Message::Scope)
                .style(crate::design::text_input_style)
                .width(iced::Length::Fill),
            iced::widget::button("Open Android All files access settings")
                .style(crate::design::primary_button)
                .on_press(Message::RequestStorageAccess),
            iced::widget::button("Check access and open folder")
                .style(crate::design::secondary_button)
                .on_press(Message::RetryAccess),
            iced::widget::text("Mneme keeps this folder's workspace in its own app storage, so only the note files sync. The note files remain in the selected folder.")
                .size(crate::design::TEXT_SM)
                .style(crate::design::muted_text),
        ]
        .spacing(crate::design::SPACE_MD)
        .into()
    }

    fn list_view(&self) -> iced::Element<'_, Message> {
        let actions = iced::widget::row![
            action_button("Search", Message::OpenSearch, false),
            action_button("Capture", Message::StartCapture, true),
            action_button("Inbox", Message::OpenInbox, false),
            action_button("Refresh", Message::Refresh, false),
        ]
        .spacing(crate::design::SPACE_XS);
        let mut rows = iced::widget::column![].spacing(crate::design::SPACE_SM);
        if let Some(listing) = &self.listing {
            for note in &listing.notes {
                rows = rows.push(note_button(&note.title, &note.path, note.document));
            }
            if listing.notes.is_empty() {
                rows = rows.push(iced::widget::text("No notes in this folder vault yet."));
            }
            if listing.truncated {
                rows = rows.push(iced::widget::text(format!(
                    "Listing bounded at {} notes.",
                    listing.notes.len()
                )));
            }
        }
        iced::widget::column![
            iced::widget::text(format!(
                "{} notes · {}",
                self.listing.as_ref().map_or(0, |list| list.total),
                self.root.display()
            ))
            .size(crate::design::TEXT_SM)
            .style(crate::design::muted_text),
            actions,
            iced::widget::scrollable(rows).height(iced::Length::Fill),
        ]
        .spacing(crate::design::SPACE_SM)
        .into()
    }

    fn note_view(&self) -> iced::Element<'_, Message> {
        let Some(controller) = self.controller.as_ref() else {
            return iced::widget::text("No note is open.").into();
        };
        let document = controller.state();
        iced::widget::column![
            iced::widget::text(&document.title).size(crate::design::TEXT_XL),
            iced::widget::text(&document.path)
                .size(crate::design::TEXT_SM)
                .style(crate::design::muted_text),
            iced::widget::button("Details")
                .style(crate::design::secondary_button)
                .on_press(Message::ShowDetails),
            iced::widget::scrollable(
                iced::widget::text(controller.draft_source())
                    .size(crate::design::TEXT_BODY)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
            )
            .height(iced::Length::Fill),
        ]
        .spacing(crate::design::SPACE_SM)
        .into()
    }

    fn details_view(&self) -> iced::Element<'_, Message> {
        let Some(controller) = self.controller.as_ref() else {
            return iced::widget::text("No note details are available.").into();
        };
        let note = controller.state();
        iced::widget::column![
            detail_line("Title", &note.title),
            detail_line("Path", &note.path),
            detail_line_owned("Document", note.document.to_string()),
            detail_line_owned("Scope", note.scope.to_string()),
            detail_line_owned("Revision", note.revision.to_string()),
            detail_line("Status", &note.status),
            detail_line("Publication", &note.publication),
        ]
        .spacing(crate::design::SPACE_SM)
        .into()
    }

    fn search_view(&self) -> iced::Element<'_, Message> {
        let mut rows = iced::widget::column![].spacing(crate::design::SPACE_SM);
        if let Some(search) = &self.search {
            for hit in &search.hits {
                let snippet = hit
                    .lines
                    .first()
                    .map_or(hit.kind.label(), |line| line.text.as_str());
                rows = rows.push(note_button(&hit.note.title, snippet, hit.note.document));
            }
            if search.hits.is_empty() {
                rows = rows.push(iced::widget::text("No matching notes."));
            }
        }
        iced::widget::column![
            iced::widget::text_input("Search titles, paths and note text", &self.query)
                .on_input(Message::SearchInput)
                .on_submit(Message::RunSearch)
                .style(crate::design::text_input_style)
                .width(iced::Length::Fill),
            iced::widget::button("Search")
                .style(crate::design::primary_button)
                .on_press(Message::RunSearch),
            iced::widget::scrollable(rows).height(iced::Length::Fill),
        ]
        .spacing(crate::design::SPACE_SM)
        .into()
    }

    fn capture_view(&self) -> iced::Element<'_, Message> {
        iced::widget::column![
            iced::widget::text_input("Note title", &self.capture_title)
                .on_input(Message::CaptureTitle)
                .style(crate::design::text_input_style)
                .width(iced::Length::Fill),
            iced::widget::text_editor(&self.capture_source)
                .on_action(Message::CaptureEdit)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                .height(iced::Length::Fill),
            iced::widget::button("Save note")
                .style(crate::design::primary_button)
                .on_press(Message::SaveCapture),
        ]
        .spacing(crate::design::SPACE_SM)
        .into()
    }

    fn inbox_view(&self) -> iced::Element<'_, Message> {
        let content = iced::widget::column![
            iced::widget::button("Refresh Inbox")
                .style(crate::design::secondary_button)
                .on_press(Message::OpenInbox),
            self.inbox_proposals_view(),
            self.inbox_activity_view(),
            self.folder_conflicts_view(),
        ]
        .spacing(crate::design::SPACE_MD);
        iced::widget::scrollable(content)
            .height(iced::Length::Fill)
            .into()
    }

    fn inbox_proposals_view(&self) -> iced::Element<'_, Message> {
        let mut items =
            iced::widget::column![iced::widget::text("Proposals").size(crate::design::TEXT_MD)];
        if let Some(inbox) = &self.inbox {
            for proposal in &inbox.proposals.items {
                items = items.push(
                    iced::widget::button(iced::widget::column![
                        iced::widget::text(&proposal.subject),
                        iced::widget::text(&proposal.predicate),
                        iced::widget::text(&proposal.value)
                            .size(crate::design::TEXT_SM)
                            .style(crate::design::muted_text),
                        iced::widget::text(&proposal.proposed_by)
                            .size(crate::design::TEXT_SM)
                            .style(crate::design::muted_text),
                    ])
                    .style(crate::design::secondary_button)
                    .width(iced::Length::Fill)
                    .on_press(Message::OpenProposal(proposal.claim)),
                );
            }
            if inbox.proposals.items.is_empty() {
                items = items.push(iced::widget::text("No pending proposals."));
            }
            items = items.push(
                iced::widget::text(format!(
                    "{} proposal(s) · total {}",
                    inbox.proposals.items.len(),
                    inbox.proposals.total
                ))
                .size(crate::design::TEXT_XS)
                .style(crate::design::muted_text),
            );
        }
        items.spacing(crate::design::SPACE_XS).into()
    }

    fn inbox_activity_view(&self) -> iced::Element<'_, Message> {
        let mut items =
            iced::widget::column![iced::widget::text("Activity").size(crate::design::TEXT_MD)];
        if let Some(inbox) = &self.inbox {
            for event in &inbox.activity.items {
                items = items.push(
                    iced::widget::column![
                        iced::widget::text(event.act.verb()).size(crate::design::TEXT_XS),
                        iced::widget::text(&event.summary).size(crate::design::TEXT_SM),
                        iced::widget::text(&event.actor)
                            .size(crate::design::TEXT_XS)
                            .style(crate::design::muted_text),
                    ]
                    .spacing(crate::design::SPACE_XS),
                );
            }
            if inbox.activity.items.is_empty() {
                items = items.push(iced::widget::text("No other-actor activity."));
            }
        }
        items.spacing(crate::design::SPACE_XS).into()
    }

    fn folder_conflicts_view(&self) -> iced::Element<'_, Message> {
        let mut items = iced::widget::column![
            iced::widget::text("Syncthing conflict copies").size(crate::design::TEXT_MD)
        ];
        if let Some(report) = &self.folder_report {
            for conflict in &report.conflicts {
                items = items.push(conflict_card(conflict));
            }
            if report.conflicts.is_empty() {
                items = items.push(iced::widget::text(
                    "No conflict copies found in the last folder scan.",
                ));
            }
        }
        items.spacing(crate::design::SPACE_SM).into()
    }

    fn proposal_view(&self) -> iced::Element<'_, Message> {
        let Some(inspector) = self.proposal.as_ref() else {
            return iced::widget::text("No proposal is open.").into();
        };
        match inspector {
            crate::model::ClaimInspector::Unavailable { target, reason, .. } => {
                iced::widget::column![
                    iced::widget::text(format!("Claim {target} is unavailable.")),
                    iced::widget::text(reason.clone()).style(crate::design::muted_text),
                ]
                .spacing(crate::design::SPACE_SM)
                .into()
            }
            crate::model::ClaimInspector::Available {
                metadata,
                explanation,
                evidence,
                ..
            } => {
                let claim = &explanation.assertion;
                let mut content = iced::widget::column![
                    iced::widget::text(format!("{} · {}", claim.subject, claim.predicate))
                        .size(crate::design::TEXT_LG),
                    iced::widget::text(format!(
                        "Value: {}",
                        mneme_core::text::render(&claim.value)
                    )),
                    iced::widget::text(format!(
                        "Proposed by {} · {} · evidence {}",
                        claim.asserted_by,
                        claim.lifecycle.symbol(),
                        evidence.len()
                    )),
                    iced::widget::text(format!(
                        "Base revision {} · generation {}",
                        metadata.revision, metadata.generation
                    ))
                    .size(crate::design::TEXT_SM)
                    .style(crate::design::muted_text),
                ]
                .spacing(crate::design::SPACE_SM);
                if claim.lifecycle == mneme_core::Lifecycle::Proposed {
                    content = content.push(
                        iced::widget::row![
                            iced::widget::button("Accept")
                                .style(crate::design::primary_button)
                                .on_press(Message::DecideProposal {
                                    should_accept: true
                                }),
                            iced::widget::button("Reject")
                                .style(crate::design::secondary_button)
                                .on_press(Message::DecideProposal {
                                    should_accept: false
                                }),
                        ]
                        .spacing(crate::design::SPACE_SM),
                    );
                }
                content.into()
            }
        }
    }
}

fn parse_scope(input: &str) -> Result<mneme_core::ScopeId, String> {
    let (class, local) = input
        .split_once(':')
        .ok_or_else(|| "scope must be class:local".to_owned())?;
    let class =
        mneme_core::ScopeClass::parse(class).ok_or_else(|| "unknown scope class".to_owned())?;
    mneme_core::ScopeId::new(class, local).map_err(str::to_owned)
}

fn action_button(
    label: &'static str,
    message: Message,
    is_primary: bool,
) -> iced::Element<'static, Message> {
    let style = if is_primary {
        crate::design::primary_button
    } else {
        crate::design::secondary_button
    };
    iced::widget::button(iced::widget::text(label).size(crate::design::TEXT_SM))
        .style(style)
        .on_press(message)
        .into()
}

fn note_button<'a>(
    title: &'a str,
    subtitle: &'a str,
    document: mneme_core::RecordId,
) -> iced::Element<'a, Message> {
    iced::widget::button(
        iced::widget::column![
            iced::widget::text(title).size(crate::design::TEXT_MD),
            iced::widget::text(subtitle)
                .size(crate::design::TEXT_SM)
                .style(crate::design::muted_text),
        ]
        .spacing(crate::design::SPACE_XS),
    )
    .style(crate::design::secondary_button)
    .width(iced::Length::Fill)
    .on_press(Message::OpenNote(document))
    .into()
}

fn detail_line<'a>(label: &'a str, value: &'a str) -> iced::Element<'a, Message> {
    iced::widget::container(
        iced::widget::column![
            iced::widget::text(label)
                .size(crate::design::TEXT_XS)
                .style(crate::design::muted_text),
            iced::widget::text(value).size(crate::design::TEXT_BODY),
        ]
        .spacing(crate::design::SPACE_XS),
    )
    .padding(crate::design::SPACE_SM)
    .width(iced::Length::Fill)
    .style(crate::design::card)
    .into()
}

fn detail_line_owned(label: &'static str, value: String) -> iced::Element<'static, Message> {
    iced::widget::container(
        iced::widget::column![
            iced::widget::text(label)
                .size(crate::design::TEXT_XS)
                .style(crate::design::muted_text),
            iced::widget::text(value).size(crate::design::TEXT_BODY),
        ]
        .spacing(crate::design::SPACE_XS),
    )
    .padding(crate::design::SPACE_SM)
    .width(iced::Length::Fill)
    .style(crate::design::card)
    .into()
}

fn conflict_card(conflict: &crate::notes::folder::Conflicted) -> iced::Element<'static, Message> {
    let copy_path = conflict.conflict.copy.clone();
    let comparison = match &conflict.comparison {
        Ok(lines) => format!("{} changed line(s) compared", lines.len()),
        Err(reason) => reason.clone(),
    };
    let buttons = iced::widget::row![
        conflict_action(
            "Keep current",
            &copy_path,
            crate::notes::folder::Resolution::KeepCurrent
        ),
        conflict_action(
            "Use other",
            &copy_path,
            crate::notes::folder::Resolution::UseOther
        ),
        conflict_action(
            "Keep both",
            &copy_path,
            crate::notes::folder::Resolution::KeepBoth
        ),
    ]
    .spacing(crate::design::SPACE_XS);
    iced::widget::container(
        iced::widget::column![
            iced::widget::text(format!(
                "{} · copy of {}",
                copy_path, conflict.conflict.original
            ))
            .size(crate::design::TEXT_SM),
            iced::widget::text(comparison)
                .size(crate::design::TEXT_XS)
                .style(crate::design::muted_text),
            buttons,
        ]
        .spacing(crate::design::SPACE_XS),
    )
    .padding(crate::design::SPACE_SM)
    .style(crate::design::card)
    .into()
}

fn conflict_action(
    label: &'static str,
    copy_path: &str,
    resolution: crate::notes::folder::Resolution,
) -> iced::Element<'static, Message> {
    iced::widget::button(iced::widget::text(label).size(crate::design::TEXT_XS))
        .style(crate::design::secondary_button)
        .on_press(Message::SettleConflict {
            copy_path: copy_path.to_owned(),
            resolution,
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inbox_proposal_uses_first_note_as_workspace_controller() {
        let folder = tempfile::tempdir().expect("folder vault");
        std::fs::write(folder.path().join("Existing.md"), "# Existing\n")
            .expect("seed synced note");
        let workspaces = tempfile::tempdir().expect("workspaces");
        let mut state = State::open_folder(folder.path(), workspaces.path());

        assert!(state.controller.is_none());
        assert!(state.ensure_review_controller().is_ok());
        assert!(state.controller.is_some());
    }

    #[test]
    fn folder_vault_lists_searches_captures_and_navigates_back() {
        let folder = tempfile::tempdir().expect("folder vault");
        std::fs::write(
            folder.path().join("Existing.md"),
            "# Existing\n\nneedle in the synced folder\n",
        )
        .expect("seed synced note");
        let workspaces = tempfile::tempdir().expect("workspaces");
        let mut state = State::open_folder(folder.path(), workspaces.path());
        assert_eq!(state.route(), Route::List);
        assert_eq!(state.listing().map(|listing| listing.total), Some(1));
        assert!(
            !folder.path().join(".mneme").exists(),
            "the workspace lives outside the synced folder"
        );

        let document = state.listing().expect("note listing").notes[0].document;
        state.update(Message::OpenNote(document));
        state.update(Message::ShowDetails);
        assert_eq!(state.route(), Route::Details);
        state.update(Message::Back);
        assert_eq!(state.route(), Route::Note);
        state.update(Message::Back);
        assert_eq!(state.route(), Route::List);

        state.update(Message::OpenInbox);
        assert_eq!(state.route(), Route::Inbox);
        assert!(state.inbox().is_some());
        state.update(Message::Back);

        state.update(Message::OpenSearch);
        state.update(Message::SearchInput("needle".to_owned()));
        state.update(Message::RunSearch);
        assert_eq!(
            state.search_results().map(|search| search.hits.len()),
            Some(1)
        );
        state.update(Message::Back);

        state.update(Message::StartCapture);
        state.update(Message::CaptureTitle("Phone capture".to_owned()));
        state.update(Message::CaptureEdit(
            iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(
                std::sync::Arc::new("phone capture body".to_owned()),
            )),
        ));
        state.update(Message::SaveCapture);
        assert_eq!(state.listing().map(|listing| listing.total), Some(2));
        assert_eq!(
            std::fs::read_to_string(folder.path().join("phone-capture.md")).expect("captured note"),
            "phone capture body"
        );
    }
}
