//! Mobile P2P sync, pairing tickets, scoped peer trust, and three-way merge view.
//!
//! All P2P sync state and peer trust entries stay strictly inside app-private
//! storage (`self.private_configuration().join("p2p")`), never inside the
//! shared note folder. All policy and ticket operations fail closed without
//! embedding or echoing secret key material.

use crate::notes::p2p::{
    DEFAULT_TICKET_TTL_SECS, DiscoveryMode, P2pDiscoveryMode, P2pSyncState, P2pSyncStore,
    PairingTicket, PeerAuthority, RelayMode, SyncStatusSummary, TicketValidationContext,
    epoch_secs_from_clock, format_cli_preview, normalize_endpoint_id, validate_private_relay_url,
};

/// Maximum enrolled peer cards rendered inline in the mobile view.
const MAX_RENDERED_PEERS: usize = 64;

/// Maximum directory depth walked when checking canonical containment before creation.
const MAX_PATH_ANCESTOR_STEPS: usize = 64;

#[derive(Clone, Debug)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum Event {
    Open,
    ExportTicket,
    TicketInput(String),
    PeerLabelInput(String),
    ImportTicket,
    GrantScope { endpoint_id: String, scope: String },
    RevokeScope { endpoint_id: String, scope: String },
    RevokePeer(String),
    RemovePeer(String),
    SetDiscoveryMode(P2pDiscoveryMode),
    SetPrivateOnly(bool),
    CustomRelayInput(String),
    AddCustomRelay,
    RendezvousUrlInput(String),
    SetRendezvousUrl,
    RendezvousPeerInput(String),
    AddRendezvousPeer,
    CheckMerges,
    OpenConflictInbox,
}

#[derive(Default)]
pub(super) struct Pane {
    pub state: Option<P2pSyncState>,
    pub store_dir: Option<std::path::PathBuf>,
    pub erasure_generation: u64,
    pub last_auto_merged: u32,
    pub exported_ticket: Option<String>,
    pub ticket_input: String,
    pub peer_label_input: String,
    pub custom_relay_input: String,
    pub rendezvous_url_input: String,
    pub rendezvous_peer_input: String,
    pub merge_summary: String,
    pub report: String,
}

impl Pane {
    pub(super) fn clear(&mut self) {
        self.state = None;
        self.store_dir = None;
        self.erasure_generation = 0;
        self.last_auto_merged = 0;
        self.exported_ticket = None;
        self.ticket_input.clear();
        self.peer_label_input.clear();
        self.custom_relay_input.clear();
        self.rendezvous_url_input.clear();
        self.rendezvous_peer_input.clear();
        self.merge_summary.clear();
        self.report.clear();
    }
}

impl super::State {
    pub(super) fn observe_p2p_folder_report(&mut self, report: &crate::notes::folder::Report) {
        let added = count_u32(report.merged.iter());
        self.p2p.last_auto_merged = self.p2p.last_auto_merged.saturating_add(added);
        self.p2p.merge_summary = format_merge_summary(report, self.p2p.last_auto_merged);
    }

    pub(super) fn sync_event(&mut self, event: Event) {
        if let Err(error) = self.sync_action(event) {
            self.p2p.report = error.clone();
            self.status = Some(error);
        }
    }

    fn sync_action(&mut self, event: Event) -> Result<(), String> {
        match event {
            Event::Open => self.sync_open(),
            Event::ExportTicket => self.sync_export_ticket(),
            Event::TicketInput(text) => {
                self.p2p.ticket_input = text;
                Ok(())
            }
            Event::PeerLabelInput(text) => {
                self.p2p.peer_label_input = text;
                Ok(())
            }
            Event::ImportTicket => self.sync_import_ticket(),
            Event::GrantScope { endpoint_id, scope } => self.sync_grant_scope(&endpoint_id, &scope),
            Event::RevokeScope { endpoint_id, scope } => {
                self.sync_revoke_scope(&endpoint_id, &scope)
            }
            Event::RevokePeer(endpoint_id) => self.sync_revoke_peer(&endpoint_id),
            Event::RemovePeer(endpoint_id) => self.sync_remove_peer(&endpoint_id),
            Event::SetDiscoveryMode(mode) => self.sync_set_discovery_mode(mode),
            Event::SetPrivateOnly(enabled) => self.sync_set_private_only(enabled),
            Event::CustomRelayInput(text) => {
                self.p2p.custom_relay_input = text;
                Ok(())
            }
            Event::AddCustomRelay => self.sync_add_custom_relay(),
            Event::RendezvousUrlInput(text) => {
                self.p2p.rendezvous_url_input = text;
                Ok(())
            }
            Event::SetRendezvousUrl => self.sync_set_rendezvous_url(),
            Event::RendezvousPeerInput(text) => {
                self.p2p.rendezvous_peer_input = text;
                Ok(())
            }
            Event::AddRendezvousPeer => self.sync_add_rendezvous_peer(),
            Event::CheckMerges => {
                self.sync_check_merges();
                Ok(())
            }
            Event::OpenConflictInbox => {
                self.open_inbox();
                Ok(())
            }
        }
    }

    fn p2p_store_dir(&self, vault_id: &str) -> Result<std::path::PathBuf, String> {
        if !self.workspaces.is_absolute() {
            return Err("Android reported no app storage for Mneme's P2P sync state.".to_owned());
        }
        let base = self.private_configuration().join("p2p");
        if base.starts_with(&self.root)
            || self.root.starts_with(&base)
            || self.workspaces.starts_with(&self.root)
            || self.root.starts_with(&self.workspaces)
        {
            return Err(
                "P2P sync configuration must stay separate from shared note storage".to_owned(),
            );
        }
        // Check canonical containment on existing ancestors BEFORE creating any directories,
        // so a symlinked workspace cannot create `p2p/` inside shared storage.
        let pre_base = resolve_against_existing_ancestor(&base)?;
        let pre_root = resolve_against_existing_ancestor(&self.root)?;
        if pre_base.starts_with(&pre_root) || pre_root.starts_with(&pre_base) {
            return Err(
                "P2P sync configuration resolves inside or above shared note storage".to_owned(),
            );
        }
        super::capture::private_directory(&base)?;
        if self.root.exists() {
            let canonical_base = base.canonicalize().map_err(|error| error.to_string())?;
            let canonical_root = self
                .root
                .canonicalize()
                .map_err(|error| error.to_string())?;
            if canonical_base.starts_with(&canonical_root)
                || canonical_root.starts_with(&canonical_base)
            {
                return Err(
                    "P2P sync configuration resolves inside or above shared note storage"
                        .to_owned(),
                );
            }
        }
        let bucket: String = vault_id.chars().take(16).collect();
        if bucket.is_empty() {
            return Err("vault identifier is empty".to_owned());
        }
        let dir = base.join(bucket);
        super::capture::private_directory(&dir)?;
        Ok(dir)
    }

    fn ensure_p2p_loaded(&mut self) -> Result<(crate::notes::Vault, std::path::PathBuf), String> {
        let vault = self
            .vault
            .clone()
            .ok_or_else(|| "Open a folder vault before configuring P2P sync.".to_owned())?;
        let vault_id = vault.p2p_vault_id();
        let store_dir = self.p2p_store_dir(&vault_id)?;
        let generation = vault
            .p2p_erasure_generation()
            .map_err(|error| format!("Could not read erasure generation: {error}"))?;
        self.p2p.erasure_generation = generation;
        let needs_load = self
            .p2p
            .state
            .as_ref()
            .is_none_or(|state| state.vault_id != vault_id)
            || self.p2p.store_dir.as_ref() != Some(&store_dir);
        if needs_load {
            let switching_vault = self.p2p.state.is_some();
            let loaded = P2pSyncStore::load(&store_dir, vault.p2p_local_endpoint_id(), vault_id)
                .map_err(|error| format!("Could not load P2P sync state: {error}"))?;
            if switching_vault {
                self.p2p.exported_ticket = None;
                self.p2p.ticket_input.clear();
                self.p2p.peer_label_input.clear();
                self.p2p.custom_relay_input.clear();
                self.p2p.rendezvous_url_input.clear();
                self.p2p.rendezvous_peer_input.clear();
            }
            self.p2p.state = Some(loaded);
            self.p2p.store_dir = Some(store_dir.clone());
        }
        Ok((vault, store_dir))
    }

    fn sync_open(&mut self) -> Result<(), String> {
        let _ = self.ensure_p2p_loaded()?;
        if let Some(report) = &self.folder_report {
            self.p2p.merge_summary = format_merge_summary(report, self.p2p.last_auto_merged);
        } else if self.p2p.merge_summary.is_empty() {
            self.p2p.merge_summary = "No folder merge scan recorded yet.".to_owned();
        }
        self.p2p.report =
            "P2P sync settings loaded from app-private storage (zero secrets shared).".to_owned();
        self.push_route(super::Route::Sync);
        Ok(())
    }

    fn sync_export_ticket(&mut self) -> Result<(), String> {
        let (vault, _) = self.ensure_p2p_loaded()?;
        let p2p = self
            .p2p
            .state
            .as_ref()
            .ok_or_else(|| "P2P sync state is not loaded.".to_owned())?;
        let now = epoch_secs_from_clock(&mneme_store::SystemClock);
        let encoded = p2p
            .issue_pairing_ticket(
                vec![vault.scope().to_string()],
                now,
                DEFAULT_TICKET_TTL_SECS,
            )
            .and_then(|ticket| ticket.encode_text())
            .map_err(|error| format!("Could not export pairing ticket: {error}"))?;
        self.p2p.exported_ticket = Some(encoded);
        let msg =
            "Exported mneme.pairing-ticket/v1 descriptor (public metadata only; zero secrets)."
                .to_owned();
        self.p2p.report = msg.clone();
        self.status = Some(msg);
        Ok(())
    }

    fn sync_import_ticket(&mut self) -> Result<(), String> {
        let (vault, store_dir) = self.ensure_p2p_loaded()?;
        let mut candidate = self
            .p2p
            .state
            .clone()
            .ok_or_else(|| "P2P sync state is not loaded.".to_owned())?;
        let ctx = TicketValidationContext {
            expected_vault_id: vault.p2p_vault_id(),
            allowed_scopes: vec![vault.scope().to_string()],
            now_epoch_secs: epoch_secs_from_clock(&mneme_store::SystemClock),
            settings: candidate.settings.clone(),
        };
        let label = if self.p2p.peer_label_input.trim().is_empty() {
            "Paired device"
        } else {
            self.p2p.peer_label_input.trim()
        };
        let generation = self.p2p.erasure_generation;
        let ticket = PairingTicket::decode_and_validate(&self.p2p.ticket_input, &ctx)
            .map_err(|error| format!("Enrollment refused: {error}"))?;
        let peer_id = ticket.endpoint_id.clone();
        let _ = candidate
            .enroll_peer(&ticket, label, PeerAuthority::SyncPull, generation)
            .map_err(|error| format!("Enrollment refused: {error}"))?;
        P2pSyncStore::save(&store_dir, &candidate)
            .map_err(|error| format!("Could not persist peer trust: {error}"))?;
        self.p2p.state = Some(candidate);
        self.p2p.ticket_input.clear();
        self.p2p.peer_label_input.clear();
        let msg = format!("Enrolled trusted peer {}.", short_id(&peer_id));
        self.p2p.report = msg.clone();
        self.status = Some(msg);
        Ok(())
    }

    fn sync_grant_scope(&mut self, endpoint_id: &str, scope: &str) -> Result<(), String> {
        let (_, store_dir) = self.ensure_p2p_loaded()?;
        let mut candidate = self
            .p2p
            .state
            .clone()
            .ok_or_else(|| "P2P sync state is not loaded.".to_owned())?;
        let _ = candidate
            .grant_peer_scope(endpoint_id, scope)
            .map_err(|error| format!("Scope grant refused: {error}"))?;
        P2pSyncStore::save(&store_dir, &candidate)
            .map_err(|error| format!("Could not persist scope grant: {error}"))?;
        self.p2p.state = Some(candidate);
        let msg = format!(
            "Granted scope {scope} to peer {}.",
            short_id(endpoint_id.trim())
        );
        self.p2p.report = msg.clone();
        self.status = Some(msg);
        Ok(())
    }

    fn sync_revoke_scope(&mut self, endpoint_id: &str, scope: &str) -> Result<(), String> {
        let (_, store_dir) = self.ensure_p2p_loaded()?;
        let mut candidate = self
            .p2p
            .state
            .clone()
            .ok_or_else(|| "P2P sync state is not loaded.".to_owned())?;
        let _ = candidate
            .revoke_peer_scope(endpoint_id, scope)
            .map_err(|error| format!("Scope revocation refused: {error}"))?;
        P2pSyncStore::save(&store_dir, &candidate)
            .map_err(|error| format!("Could not persist scope revocation: {error}"))?;
        self.p2p.state = Some(candidate);
        let msg = format!(
            "Revoked scope {scope} from peer {}.",
            short_id(endpoint_id.trim())
        );
        self.p2p.report = msg.clone();
        self.status = Some(msg);
        Ok(())
    }

    fn sync_revoke_peer(&mut self, endpoint_id: &str) -> Result<(), String> {
        let (_, store_dir) = self.ensure_p2p_loaded()?;
        let mut candidate = self
            .p2p
            .state
            .clone()
            .ok_or_else(|| "P2P sync state is not loaded.".to_owned())?;
        let generation = self.p2p.erasure_generation;
        let _ = candidate
            .revoke_peer(endpoint_id, generation)
            .map_err(|error| format!("Peer revocation refused: {error}"))?;
        P2pSyncStore::save(&store_dir, &candidate)
            .map_err(|error| format!("Could not persist peer revocation: {error}"))?;
        self.p2p.state = Some(candidate);
        let msg = format!(
            "Revoked peer {} at erasure generation {generation}.",
            short_id(endpoint_id.trim())
        );
        self.p2p.report = msg.clone();
        self.status = Some(msg);
        Ok(())
    }

    fn sync_remove_peer(&mut self, endpoint_id: &str) -> Result<(), String> {
        let (_, store_dir) = self.ensure_p2p_loaded()?;
        let mut candidate = self
            .p2p
            .state
            .clone()
            .ok_or_else(|| "P2P sync state is not loaded.".to_owned())?;
        let removed = candidate
            .remove_peer(endpoint_id)
            .map_err(|error| format!("Peer removal refused: {error}"))?;
        P2pSyncStore::save(&store_dir, &candidate)
            .map_err(|error| format!("Could not persist peer removal: {error}"))?;
        self.p2p.state = Some(candidate);
        let msg = format!("Removed peer {}.", short_id(&removed.peer_id));
        self.p2p.report = msg.clone();
        self.status = Some(msg);
        Ok(())
    }

    fn sync_set_discovery_mode(&mut self, mode: P2pDiscoveryMode) -> Result<(), String> {
        let (_, store_dir) = self.ensure_p2p_loaded()?;
        let mut candidate = self
            .p2p
            .state
            .clone()
            .ok_or_else(|| "P2P sync state is not loaded.".to_owned())?;
        let mut settings = candidate.settings.clone();
        settings.discovery_mode = mode;
        candidate
            .update_settings(settings)
            .map_err(|error| format!("Policy refused: {error}"))?;
        P2pSyncStore::save(&store_dir, &candidate)
            .map_err(|error| format!("Could not persist discovery mode: {error}"))?;
        self.p2p.state = Some(candidate);
        self.p2p.exported_ticket = None;
        let msg = format!("Discovery mode set to {}.", mode.label());
        self.p2p.report = msg.clone();
        self.status = Some(msg);
        Ok(())
    }

    fn sync_set_private_only(&mut self, enabled: bool) -> Result<(), String> {
        let (_, store_dir) = self.ensure_p2p_loaded()?;
        let mut candidate = self
            .p2p
            .state
            .clone()
            .ok_or_else(|| "P2P sync state is not loaded.".to_owned())?;
        let mut settings = candidate.settings.clone();
        settings.relay_mode = if enabled {
            RelayMode::PrivateOnly
        } else {
            RelayMode::Default
        };
        candidate
            .update_settings(settings)
            .map_err(|error| format!("Policy refused: {error}"))?;
        P2pSyncStore::save(&store_dir, &candidate)
            .map_err(|error| format!("Could not persist relay policy: {error}"))?;
        self.p2p.state = Some(candidate);
        self.p2p.exported_ticket = None;
        let msg = if enabled {
            "Enabled Private Only relay confinement.".to_owned()
        } else {
            "Disabled Private Only relay confinement (Default relays).".to_owned()
        };
        self.p2p.report = msg.clone();
        self.status = Some(msg);
        Ok(())
    }

    fn sync_add_custom_relay(&mut self) -> Result<(), String> {
        let raw = self.p2p.custom_relay_input.trim().to_owned();
        if raw.is_empty() {
            return Err("Enter an https:// relay URL first.".to_owned());
        }
        let validated = validate_private_relay_url(&raw)
            .map_err(|error| format!("Relay URL refused: {error}"))?;
        let (_, store_dir) = self.ensure_p2p_loaded()?;
        let mut candidate = self
            .p2p
            .state
            .clone()
            .ok_or_else(|| "P2P sync state is not loaded.".to_owned())?;
        let mut settings = candidate.settings.clone();
        if !settings
            .private_relay_urls
            .iter()
            .any(|existing| existing == &validated)
        {
            settings.private_relay_urls.push(validated.clone());
        }
        candidate
            .update_settings(settings)
            .map_err(|error| format!("Policy refused: {error}"))?;
        P2pSyncStore::save(&store_dir, &candidate)
            .map_err(|error| format!("Could not persist relay URL: {error}"))?;
        self.p2p.state = Some(candidate);
        self.p2p.exported_ticket = None;
        self.p2p.custom_relay_input.clear();
        let msg = format!("Added private relay {validated}.");
        self.p2p.report = msg.clone();
        self.status = Some(msg);
        Ok(())
    }

    fn sync_set_rendezvous_url(&mut self) -> Result<(), String> {
        let raw = self.p2p.rendezvous_url_input.trim().to_owned();
        let (_, store_dir) = self.ensure_p2p_loaded()?;
        let mut candidate = self
            .p2p
            .state
            .clone()
            .ok_or_else(|| "P2P sync state is not loaded.".to_owned())?;
        let arg = if raw.is_empty() {
            None
        } else {
            Some(raw.as_str())
        };
        candidate
            .set_rendezvous_url(arg)
            .map_err(|error| format!("Rendezvous URL refused: {error}"))?;
        P2pSyncStore::save(&store_dir, &candidate)
            .map_err(|error| format!("Could not persist rendezvous URL: {error}"))?;
        let saved_url = candidate.rendezvous_url.clone();
        self.p2p.state = Some(candidate);
        self.p2p.exported_ticket = None;
        self.p2p.rendezvous_url_input.clear();
        let msg = match saved_url {
            Some(url) => format!("Set private rendezvous URL to {url}."),
            None => "Cleared private rendezvous URL.".to_owned(),
        };
        self.p2p.report = msg.clone();
        self.status = Some(msg);
        Ok(())
    }

    fn sync_add_rendezvous_peer(&mut self) -> Result<(), String> {
        let raw = self.p2p.rendezvous_peer_input.trim().to_owned();
        if raw.is_empty() {
            return Err("Enter a 64-hex rendezvous endpoint id first.".to_owned());
        }
        let validated = normalize_endpoint_id(&raw)
            .map_err(|error| format!("Rendezvous peer refused: {error}"))?;
        let (_, store_dir) = self.ensure_p2p_loaded()?;
        let mut candidate = self
            .p2p
            .state
            .clone()
            .ok_or_else(|| "P2P sync state is not loaded.".to_owned())?;
        let mut settings = candidate.settings.clone();
        if !settings
            .rendezvous_peers
            .iter()
            .any(|existing| existing == &validated)
        {
            settings.rendezvous_peers.push(validated.clone());
        }
        candidate
            .update_settings(settings)
            .map_err(|error| format!("Policy refused: {error}"))?;
        P2pSyncStore::save(&store_dir, &candidate)
            .map_err(|error| format!("Could not persist rendezvous peer: {error}"))?;
        self.p2p.state = Some(candidate);
        self.p2p.exported_ticket = None;
        self.p2p.rendezvous_peer_input.clear();
        let msg = format!("Added rendezvous peer {}.", short_id(&validated));
        self.p2p.report = msg.clone();
        self.status = Some(msg);
        Ok(())
    }

    fn sync_check_merges(&mut self) {
        self.refresh_folder();
        let summary = match &self.folder_report {
            Some(report) => format_merge_summary(report, self.p2p.last_auto_merged),
            None => "Folder merge scan unavailable; open a vault first.".to_owned(),
        };
        self.p2p.merge_summary = summary.clone();
        self.p2p.report = summary.clone();
        self.status = Some(summary);
    }

    pub(super) fn p2p_summary(&self) -> Option<SyncStatusSummary> {
        let vault = self.vault.as_ref()?;
        let p2p = self.p2p.state.as_ref()?;
        let conflicts = self.folder_conflicts();
        let three_way_conflicts =
            count_u32(conflicts.iter().filter(|item| item.three_way.is_some()));
        let total_conflicts = count_u32(conflicts.iter());
        Some(p2p.status_summary(
            vault.root(),
            &vault.scope().to_string(),
            self.p2p.erasure_generation,
            three_way_conflicts,
            total_conflicts,
            self.p2p.last_auto_merged,
        ))
    }

    pub(super) fn sync_view(&self) -> iced::Element<'_, super::Message> {
        let mut column = iced::widget::column![
            iced::widget::text("P2P Sync, Pairing & Three-Way Merge").size(crate::design::TEXT_LG),
            iced::widget::text(
                "Peer trust and confinement settings live strictly in app-private storage, never inside the shared note folder. Tickets carry zero secrets."
            )
            .size(crate::design::TEXT_SM)
            .style(crate::design::muted_text),
        ]
        .spacing(crate::design::SPACE_SM);

        if let Some(summary) = self.p2p_summary() {
            column = column
                .push(self.sync_status_section(&summary))
                .push(self.sync_merge_section())
                .push(self.sync_policy_section())
                .push(self.sync_pairing_section())
                .push(self.sync_peers_section())
                .push(sync_cli_preview_section(&summary));
        } else {
            column = column.push(
                iced::widget::text("Open a folder vault to initialize P2P sync settings.")
                    .size(crate::design::TEXT_SM)
                    .style(crate::design::muted_text),
            );
        }

        if !self.p2p.report.is_empty() {
            column = column.push(
                iced::widget::text(&self.p2p.report)
                    .size(crate::design::TEXT_SM)
                    .style(crate::design::muted_text)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
            );
        }

        iced::widget::scrollable(column)
            .height(iced::Length::Fill)
            .into()
    }

    fn sync_status_section(
        &self,
        summary: &SyncStatusSummary,
    ) -> iced::Element<'_, super::Message> {
        iced::widget::container(
            iced::widget::column![
                iced::widget::text("Device & Vault Binding").size(crate::design::TEXT_MD),
                iced::widget::text(format!(
                    "Endpoint: {} · Vault: {}",
                    short_id(&summary.local_endpoint_id),
                    short_id(&summary.vault_id),
                ))
                .size(crate::design::TEXT_XS)
                .style(crate::design::muted_text),
                iced::widget::text(format!(
                    "Peers: {} enrolled ({} active, {} revoked) · Erasure gen: {} · Behind barrier: {}",
                    summary.enrolled_peers,
                    summary.active_peers,
                    summary.revoked_peers,
                    summary.current_erasure_generation,
                    summary.peers_behind_forget_barrier,
                ))
                .size(crate::design::TEXT_SM),
            ]
            .spacing(crate::design::SPACE_XS),
        )
        .padding(crate::design::SPACE_SM)
        .width(iced::Length::Fill)
        .style(crate::design::card)
        .into()
    }

    fn sync_merge_section(&self) -> iced::Element<'_, super::Message> {
        let conflicts = self.p2p_merge_conflicts();
        let mut section = iced::widget::column![
            iced::widget::text("Three-Way Merkle-Ancestor Merge").size(crate::design::TEXT_MD),
            iced::widget::text(format!(
                "Auto-merged: {} · Pending conflicts: {}",
                self.p2p.last_auto_merged, conflicts
            ))
            .size(crate::design::TEXT_SM),
            iced::widget::text(&self.p2p.merge_summary)
                .size(crate::design::TEXT_XS)
                .style(crate::design::muted_text)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
            iced::widget::button("Check three-way merges")
                .style(crate::design::secondary_button)
                .on_press(super::Message::Sync(Event::CheckMerges)),
        ]
        .spacing(crate::design::SPACE_XS);

        if conflicts > 0 {
            section = section.push(
                iced::widget::button("Open Inbox to resolve conflicts")
                    .style(crate::design::primary_button)
                    .on_press(super::Message::Sync(Event::OpenConflictInbox)),
            );
        }

        iced::widget::container(section)
            .padding(crate::design::SPACE_SM)
            .width(iced::Length::Fill)
            .style(crate::design::card)
            .into()
    }

    fn sync_policy_section(&self) -> iced::Element<'_, super::Message> {
        let p2p = self.p2p.state.as_ref();
        let current_discovery = p2p
            .map(|state| state.settings.discovery_mode)
            .unwrap_or(DiscoveryMode::OfflineLoopback);
        let is_private_only =
            p2p.is_some_and(|state| state.settings.relay_mode == RelayMode::PrivateOnly);

        let mut discovery_row = iced::widget::row![].spacing(crate::design::SPACE_XS);
        for mode in DiscoveryMode::ALL {
            discovery_row = discovery_row.push(
                iced::widget::button(iced::widget::text(mode.label()).size(crate::design::TEXT_XS))
                    .style(crate::design::selectable(if mode == current_discovery {
                        crate::design::Selected::Yes
                    } else {
                        crate::design::Selected::No
                    }))
                    .on_press(super::Message::Sync(Event::SetDiscoveryMode(mode))),
            );
        }

        let relays_text = p2p
            .map(|state| {
                if state.settings.private_relay_urls.is_empty() {
                    "None configured".to_owned()
                } else {
                    state.settings.private_relay_urls.join(", ")
                }
            })
            .unwrap_or_else(|| "None configured".to_owned());

        let rv_url_text = p2p
            .and_then(|state| state.rendezvous_url.as_deref())
            .unwrap_or("None configured");

        let rv_peers_text = p2p
            .map(|state| {
                if state.settings.rendezvous_peers.is_empty() {
                    "None configured".to_owned()
                } else {
                    state
                        .settings
                        .rendezvous_peers
                        .iter()
                        .map(|peer| short_id(peer))
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            })
            .unwrap_or_else(|| "None configured".to_owned());

        let section = iced::widget::column![
            iced::widget::text("Discovery & Relay Confinement").size(crate::design::TEXT_MD),
            discovery_row.wrap(),
            iced::widget::button(if is_private_only {
                "Private Only: ON (tap to disable)"
            } else {
                "Private Only: OFF (tap to enforce)"
            })
            .style(if is_private_only {
                crate::design::primary_button
            } else {
                crate::design::secondary_button
            })
            .on_press(super::Message::Sync(Event::SetPrivateOnly(
                !is_private_only
            ))),
            iced::widget::text(format!("Custom relays: {relays_text}"))
                .size(crate::design::TEXT_XS)
                .style(crate::design::muted_text),
            iced::widget::text_input("https://relay.example.org", &self.p2p.custom_relay_input)
                .on_input(|value| super::Message::Sync(Event::CustomRelayInput(value)))
                .on_submit(super::Message::Sync(Event::AddCustomRelay))
                .style(crate::design::text_input_style),
            iced::widget::button("Add custom relay")
                .style(crate::design::secondary_button)
                .on_press(super::Message::Sync(Event::AddCustomRelay)),
            iced::widget::text(format!("Private rendezvous URL: {rv_url_text}"))
                .size(crate::design::TEXT_XS)
                .style(crate::design::muted_text),
            iced::widget::text_input(
                "https://rendezvous.example.org (blank clears)",
                &self.p2p.rendezvous_url_input,
            )
            .on_input(|value| super::Message::Sync(Event::RendezvousUrlInput(value)))
            .on_submit(super::Message::Sync(Event::SetRendezvousUrl))
            .style(crate::design::text_input_style),
            iced::widget::button("Set rendezvous URL")
                .style(crate::design::secondary_button)
                .on_press(super::Message::Sync(Event::SetRendezvousUrl)),
            iced::widget::text(format!("Rendezvous peers: {rv_peers_text}"))
                .size(crate::design::TEXT_XS)
                .style(crate::design::muted_text),
            iced::widget::text_input(
                "64-hex rendezvous endpoint id",
                &self.p2p.rendezvous_peer_input,
            )
            .on_input(|value| super::Message::Sync(Event::RendezvousPeerInput(value)))
            .on_submit(super::Message::Sync(Event::AddRendezvousPeer))
            .style(crate::design::text_input_style),
            iced::widget::button("Add rendezvous peer")
                .style(crate::design::secondary_button)
                .on_press(super::Message::Sync(Event::AddRendezvousPeer)),
        ]
        .spacing(crate::design::SPACE_XS);

        iced::widget::container(section)
            .padding(crate::design::SPACE_SM)
            .width(iced::Length::Fill)
            .style(crate::design::card)
            .into()
    }

    fn sync_pairing_section(&self) -> iced::Element<'_, super::Message> {
        let mut section = iced::widget::column![
            iced::widget::text("Pairing Tickets (mneme.pairing-ticket/v1)")
                .size(crate::design::TEXT_MD),
            iced::widget::button("Export pairing ticket")
                .style(crate::design::primary_button)
                .on_press(super::Message::Sync(Event::ExportTicket)),
        ]
        .spacing(crate::design::SPACE_XS);

        if let Some(ticket) = self.p2p.exported_ticket.as_deref() {
            section = section.push(
                iced::widget::text(ticket)
                    .size(crate::design::TEXT_XS)
                    .style(crate::design::muted_text)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
            );
        }

        section = section
            .push(
                iced::widget::text_input(
                    "Paste peer mneme.pairing-ticket/v1 JSON",
                    &self.p2p.ticket_input,
                )
                .on_input(|value| super::Message::Sync(Event::TicketInput(value)))
                .style(crate::design::text_input_style),
            )
            .push(
                iced::widget::text_input("Peer label (e.g. Desktop)", &self.p2p.peer_label_input)
                    .on_input(|value| super::Message::Sync(Event::PeerLabelInput(value)))
                    .on_submit(super::Message::Sync(Event::ImportTicket))
                    .style(crate::design::text_input_style),
            )
            .push(
                iced::widget::button("Import peer ticket")
                    .style(crate::design::secondary_button)
                    .on_press(super::Message::Sync(Event::ImportTicket)),
            );

        iced::widget::container(section)
            .padding(crate::design::SPACE_SM)
            .width(iced::Length::Fill)
            .style(crate::design::card)
            .into()
    }

    fn sync_peers_section(&self) -> iced::Element<'_, super::Message> {
        let mut section = iced::widget::column![
            iced::widget::text("Scoped Peer Trust").size(crate::design::TEXT_MD),
        ]
        .spacing(crate::design::SPACE_XS);

        let active_scope = self
            .vault
            .as_ref()
            .map(|vault| vault.scope().to_string())
            .unwrap_or_else(|| self.scope_text.clone());
        let peers = self
            .p2p
            .state
            .as_ref()
            .map(|state| state.peers.as_slice())
            .unwrap_or(&[]);

        if peers.is_empty() {
            section = section.push(
                iced::widget::text("No trusted peers enrolled yet.")
                    .size(crate::design::TEXT_SM)
                    .style(crate::design::muted_text),
            );
        } else {
            for peer in peers.iter().take(MAX_RENDERED_PEERS) {
                let status = if peer.revoked { "REVOKED" } else { "ACTIVE" };
                let mut card = iced::widget::column![
                    iced::widget::text(format!(
                        "{} · {} · {} · {}",
                        peer.label,
                        short_id(&peer.peer_id),
                        peer.authority.label(),
                        status,
                    ))
                    .size(crate::design::TEXT_SM),
                    iced::widget::text(format!(
                        "Scopes: {} · Forget barrier gen: {}",
                        peer.scopes.join(", "),
                        peer.forget_barrier_generation,
                    ))
                    .size(crate::design::TEXT_XS)
                    .style(crate::design::muted_text),
                ]
                .spacing(crate::design::SPACE_XS);

                let mut controls = iced::widget::row![].spacing(crate::design::SPACE_XS);
                if !peer.revoked {
                    let has_active_scope = peer.scopes.iter().any(|scope| scope == &active_scope);
                    if !has_active_scope {
                        controls =
                            controls.push(
                                iced::widget::button(
                                    iced::widget::text("Grant active scope")
                                        .size(crate::design::TEXT_XS),
                                )
                                .style(crate::design::secondary_button)
                                .on_press(super::Message::Sync(Event::GrantScope {
                                    endpoint_id: peer.peer_id.clone(),
                                    scope: active_scope.clone(),
                                })),
                            );
                    } else if peer.scopes.len() > 1 {
                        controls =
                            controls.push(
                                iced::widget::button(
                                    iced::widget::text("Revoke active scope")
                                        .size(crate::design::TEXT_XS),
                                )
                                .style(crate::design::secondary_button)
                                .on_press(super::Message::Sync(Event::RevokeScope {
                                    endpoint_id: peer.peer_id.clone(),
                                    scope: active_scope.clone(),
                                })),
                            );
                    }
                    controls = controls.push(
                        iced::widget::button(
                            iced::widget::text("Revoke").size(crate::design::TEXT_XS),
                        )
                        .style(crate::design::secondary_button)
                        .on_press(super::Message::Sync(Event::RevokePeer(
                            peer.peer_id.clone(),
                        ))),
                    );
                    controls = controls.push(
                        iced::widget::button(
                            iced::widget::text("Remove").size(crate::design::TEXT_XS),
                        )
                        .style(crate::design::ghost_button)
                        .on_press(super::Message::Sync(Event::RemovePeer(
                            peer.peer_id.clone(),
                        ))),
                    );
                    card = card.push(controls.wrap());
                }
                section = section.push(card);
            }
        }

        iced::widget::container(section)
            .padding(crate::design::SPACE_SM)
            .width(iced::Length::Fill)
            .style(crate::design::card)
            .into()
    }
}

fn sync_cli_preview_section(summary: &SyncStatusSummary) -> iced::Element<'static, super::Message> {
    let ticket = summary.ticket_command.as_deref().map_or_else(
        || "Fix policy settings above to build command.".to_owned(),
        format_cli_preview,
    );
    let ping = summary.ping_command.as_deref().map_or_else(
        || "Enroll an active peer to preview `mneme sync ping`.".to_owned(),
        format_cli_preview,
    );
    let doctor = summary.doctor_command.as_deref().map_or_else(
        || "Fix policy settings above to build command.".to_owned(),
        format_cli_preview,
    );
    iced::widget::container(
        iced::widget::column![
            iced::widget::text("CLI Command Previews (Zero Secrets)").size(crate::design::TEXT_MD),
            iced::widget::text(format!("Ticket: {ticket}"))
                .size(crate::design::TEXT_XS)
                .style(crate::design::muted_text)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
            iced::widget::text(format!("Ping:   {ping}"))
                .size(crate::design::TEXT_XS)
                .style(crate::design::muted_text)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
            iced::widget::text(format!("Doctor: {doctor}"))
                .size(crate::design::TEXT_XS)
                .style(crate::design::muted_text)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
        ]
        .spacing(crate::design::SPACE_XS),
    )
    .padding(crate::design::SPACE_SM)
    .width(iced::Length::Fill)
    .style(crate::design::card)
    .into()
}

fn format_merge_summary(report: &crate::notes::folder::Report, total_auto_merged: u32) -> String {
    let conflicts = report.conflicts.len();
    let three_way = report
        .conflicts
        .iter()
        .filter(|item| item.three_way.is_some())
        .count();
    if conflicts > 0 {
        format!(
            "{conflicts} sync conflict(s) pending ({three_way} with structured three-way hunks); open Inbox to resolve."
        )
    } else if total_auto_merged > 0 {
        format!(
            "Clean: 0 conflicts ({total_auto_merged} note(s) auto-merged via three-way Merkle ancestor)."
        )
    } else {
        "Clean: 0 pending merge conflicts.".to_owned()
    }
}

fn short_id(id: &str) -> String {
    let prefix: String = id.chars().take(12).collect();
    if id.len() > 12 {
        format!("{prefix}…")
    } else {
        prefix
    }
}

fn count_u32<T>(iter: impl Iterator<Item = T>) -> u32 {
    iter.fold(0u32, |count, _| count.saturating_add(1))
}

/// Resolve `path` against the canonical form of its deepest existing ancestor
/// without creating any directories, catching symlinked workspaces/ancestors
/// before `create_dir_all` can touch shared storage.
fn resolve_against_existing_ancestor(path: &std::path::Path) -> Result<std::path::PathBuf, String> {
    let mut missing = Vec::with_capacity(MAX_PATH_ANCESTOR_STEPS);
    let mut cursor = path;
    loop {
        if cursor.exists() {
            let mut resolved = cursor.canonicalize().map_err(|error| error.to_string())?;
            for segment in missing.into_iter().rev() {
                resolved.push(segment);
            }
            return Ok(resolved);
        }
        if missing.len() >= MAX_PATH_ANCESTOR_STEPS {
            return Err("P2P storage path depth exceeds bound".to_owned());
        }
        let Some(name) = cursor.file_name() else {
            return Err("P2P storage path has no existing ancestor".to_owned());
        };
        missing.push(name.to_os_string());
        let Some(parent) = cursor.parent() else {
            return Err("P2P storage path has no existing ancestor".to_owned());
        };
        cursor = parent;
    }
}
