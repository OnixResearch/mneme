//! Android controls for the same CLI folder exchange; keys and trust stay private.

#[derive(Clone, Debug)]
pub enum Event {
    Open,
    Folder(String),
    Peer(String),
    Key(String),
    Trust,
    Export,
    Import,
}

#[derive(Default)]
pub(super) struct Pane {
    pub device: String,
    pub public_key: String,
    pub folder: String,
    pub peer: String,
    pub key: String,
    pub report: String,
    /// The exchange worker; what it returns is the exchange report.
    pub work: Option<std::thread::JoinHandle<Result<serde_json::Value, String>>>,
    pub work_owner: Option<(std::path::PathBuf, String)>,
}

impl super::State {
    pub(super) fn transport_event(&mut self, event: Event) {
        if let Err(error) = self.transport_action(event) {
            self.status = Some(error);
        }
    }
    fn transport_action(&mut self, event: Event) -> Result<(), String> {
        match event {
            Event::Open => {
                let config = self.private_configuration().join("exchange");
                super::capture::private_directory(&config)?;
                let id_path = config.join("device-id");
                let device = if id_path.exists() {
                    String::from_utf8(super::capture::bounded_file(&id_path, 64)?)
                        .map_err(|e| e.to_string())?
                } else {
                    let device = format!(
                        "phone-{}",
                        mneme_store::payload::random_hex(8).map_err(|e| e.to_string())?
                    );
                    super::capture::write_private(&id_path, device.as_bytes())?;
                    device
                };
                let identity = crate::notes::exchange::identity(&config, &device)
                    .map_err(|e| e.to_string())?;
                self.transport.device = device;
                self.transport.public_key = identity["publicKey"]
                    .as_str()
                    .ok_or("identity has no public key")?
                    .to_owned();
                let selected = self.exchange_preference()?;
                self.transport.folder = if selected.exists() {
                    String::from_utf8(super::capture::bounded_file(&selected, 16 * 1024)?)
                        .map_err(|e| e.to_string())?
                } else {
                    self.root.join(".mneme-exchange").display().to_string()
                };
                self.push_route(super::Route::Exchange);
            }
            Event::Folder(folder) => self.transport.folder = folder,
            Event::Peer(peer) => self.transport.peer = peer,
            Event::Key(key) => self.transport.key = key,
            Event::Trust => {
                if self.transport.work.is_some() {
                    return Err(
                        "wait for the running exchange before changing peer trust".to_owned()
                    );
                }
                let scopes =
                    std::collections::BTreeSet::from([super::parse_scope(&self.scope_text)?]);
                let report = crate::notes::exchange::trust(
                    &self.private_configuration().join("exchange"),
                    self.transport.peer.trim(),
                    self.transport.key.trim(),
                    scopes,
                )
                .map_err(|e| e.to_string())?;
                self.transport.report =
                    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
            }
            Event::Export | Event::Import => {
                self.transport_action_import(event)?;
            }
        }
        Ok(())
    }

    fn transport_action_import(&mut self, event: Event) -> Result<(), String> {
        if self.transport.work.is_some() {
            return Err("one folder exchange is already running".to_owned());
        }
        let is_export = matches!(event, Event::Export);
        let config = self.private_configuration().join("exchange");
        let root = self.workspace_path()?;
        let folder = std::path::PathBuf::from(self.transport.folder.trim());
        if !folder.is_absolute() {
            return Err("exchange folder must be absolute".to_owned());
        }
        let private = &self.workspaces;
        if folder.starts_with(private) || private.starts_with(&folder) {
            return Err("exchange folder must be separate from private app storage".to_owned());
        }
        if is_export {
            std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        }
        let folder = folder.canonicalize().map_err(|e| e.to_string())?;
        let private = private.canonicalize().map_err(|e| e.to_string())?;
        if folder.starts_with(&private) || private.starts_with(&folder) {
            return Err("exchange folder resolves inside/above private app storage".to_owned());
        }
        let preference = self.exchange_preference()?;
        super::capture::private_directory(
            preference
                .parent()
                .ok_or("exchange preference has no private directory")?,
        )?;
        super::capture::write_private(
            &preference.with_extension("tmp"),
            folder.to_string_lossy().as_bytes(),
        )?;
        std::fs::rename(preference.with_extension("tmp"), &preference)
            .map_err(|e| e.to_string())?;
        let device = self.transport.device.clone();
        let scopes = std::collections::BTreeSet::from([super::parse_scope(&self.scope_text)?]);
        let owner = (root.clone(), self.scope_text.clone());
        let worker = std::thread::Builder::new()
            .name("mneme-phone-exchange".to_owned())
            .spawn(move || {
                let result = if is_export {
                    crate::notes::exchange::export(&config, &root, &folder, &device, &scopes)
                } else {
                    crate::notes::exchange::import(
                        &config,
                        &root,
                        &folder,
                        &device,
                        super::MOBILE_ACTOR,
                    )
                };
                result.map_err(|e| e.to_string())
            })
            .map_err(|e| e.to_string())?;
        self.transport.work = Some(worker);
        self.transport.work_owner = Some(owner);
        self.transport.report = "Folder exchange running; no database is synchronized".to_owned();
        Ok(())
    }
    pub(super) fn transport_tick(&mut self) {
        let done = self
            .transport
            .work
            .take_if(|worker| worker.is_finished())
            .map(|worker| {
                worker.join().unwrap_or_else(|_| {
                    Err("exchange interrupted; retry from its retained transfer state".to_owned())
                })
            });
        if let Some(done) = done {
            let owner = self.transport.work_owner.take();
            if owner.as_ref().is_none_or(|(workspace, scope)| {
                self.workspace_path().as_ref() != Ok(workspace) || scope != &self.scope_text
            }) {
                return;
            }
            self.transport.report = match done {
                Ok(report) => {
                    serde_json::to_string_pretty(&report).unwrap_or_else(|e| e.to_string())
                }
                Err(error) => error,
            };
            self.refresh_folder();
            if self.controller.is_some()
                && let Err(error) = self.reload_media()
            {
                self.clear_media();
                self.status = Some(error);
            }
        }
    }

    fn exchange_preference(&self) -> Result<std::path::PathBuf, String> {
        let workspace = self.workspace_path()?;
        let name = workspace
            .file_name()
            .ok_or("workspace has no private identity")?;
        Ok(self
            .private_configuration()
            .join("exchange/folders")
            .join(name)
            .with_extension("path"))
    }
    pub(super) fn exchange_view(&self) -> iced::Element<'_, super::Message> {
        let mut column = iced::widget::column![
            iced::widget::text("Signed media folder exchange").size(crate::design::TEXT_LG),
            iced::widget::text(format!("Device: {}\nPublic key: {}", self.transport.device, self.transport.public_key)),
            iced::widget::text("Verify the peer public key outside this shared folder. Trust is local and scope-bound; bundles cannot supply a trusted key. Shared media is signed, not encrypted."),
            iced::widget::text_input("Absolute synchronized exchange folder", &self.transport.folder).on_input(|value| super::Message::Exchange(Event::Folder(value))),
            iced::widget::text_input("Peer device identity", &self.transport.peer).on_input(|value| super::Message::Exchange(Event::Peer(value))),
            iced::widget::text_input("Verified peer Ed25519 public key (64 hex)", &self.transport.key).on_input(|value| super::Message::Exchange(Event::Key(value))),
            iced::widget::text(format!("Trust this exact peer/key for {} only", self.scope_text)),
            iced::widget::button("Trust entered peer for this scope").on_press(super::Message::Exchange(Event::Trust)),
            iced::widget::text("Export originals for the explicitly configured trusted worker device; recognize there, export its results, then Import here. A local adapter may also be configured under app-private configuration/. No network/model is needed to save."),
            iced::widget::text("SQLite workspace, keys and trust are never synchronized. Note files alone do not mean their media has arrived."),
        ].spacing(crate::design::SPACE_SM);
        if self.transport.work.is_none() {
            column = column.push(
                iced::widget::button("Export signed records and immutable media")
                    .on_press(super::Message::Exchange(Event::Export)),
            );
            column = column.push(
                iced::widget::button("Import / retry arriving media")
                    .on_press(super::Message::Exchange(Event::Import)),
            );
        }
        column = column.push(
            iced::widget::text(&self.transport.report)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
        );
        iced::widget::scrollable(column)
            .height(iced::Length::Fill)
            .into()
    }
}
