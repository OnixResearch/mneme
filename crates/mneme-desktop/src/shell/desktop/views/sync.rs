//! Desktop P2P Sync, Peer Pairing, Scoped Trust, and Three-Way Merge Status panel.
//!
//! Renders a keyboard-accessible main-pane view over the pure functional
//! [`mneme_desktop::notes::p2p`] model. All policy updates fail closed before
//! mutating persisted state, and no secret key material is ever embedded or
//! echoed in pairing tickets, status messages, or dry-run CLI previews.

use super::*;

pub(in crate::shell::desktop) const FOCUS_TICKET_INPUT: &str = "mneme.focus.sync.ticket";
pub(in crate::shell::desktop) const FOCUS_LABEL_INPUT: &str = "mneme.focus.sync.label";
pub(in crate::shell::desktop) const FOCUS_RELAY_INPUT: &str = "mneme.focus.sync.relay";
pub(in crate::shell::desktop) const FOCUS_RENDEZVOUS_INPUT: &str = "mneme.focus.sync.rendezvous";

/// Maximum enrolled peer cards rendered inline in the panel.
const MAX_RENDERED_PEERS: usize = 64;

#[derive(Default)]
pub(in crate::shell::desktop) struct Panel {
    is_open: bool,
    pub(in crate::shell::desktop) state: Option<mneme_desktop::notes::p2p::P2pSyncState>,
    pub(in crate::shell::desktop) erasure_generation: u64,
    pub(in crate::shell::desktop) last_auto_merged: u32,
    pub(in crate::shell::desktop) exported_ticket: String,
    pub(in crate::shell::desktop) import_ticket_input: String,
    pub(in crate::shell::desktop) import_label_input: String,
    pub(in crate::shell::desktop) import_authority: mneme_desktop::notes::p2p::PeerAuthority,
    pub(in crate::shell::desktop) relay_url_input: String,
    pub(in crate::shell::desktop) rendezvous_peer_input: String,
    pub(in crate::shell::desktop) message: String,
}

impl Panel {
    pub(in crate::shell::desktop) fn is_open(&self) -> bool {
        self.is_open
    }

    pub(in crate::shell::desktop) fn close(&mut self) {
        self.is_open = false;
    }
}

#[derive(Clone, Debug)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(in crate::shell::desktop) enum Action {
    Open,
    Close,
    Refresh,
    ExportTicket,
    ImportTicketInput(String),
    ImportLabelInput(String),
    SelectAuthority(mneme_desktop::notes::p2p::PeerAuthority),
    EnrollTicket,
    AttenuatePeerReadOnly(String),
    RevokePeer(String),
    SetDiscoveryMode(mneme_desktop::notes::p2p::DiscoveryMode),
    SetRelayMode(mneme_desktop::notes::p2p::RelayMode),
    RelayUrlInput(String),
    AddRelayUrl,
    RendezvousPeerInput(String),
    AddRendezvousPeer,
    CheckConflicts,
}

/// Record auto-merged counts observed from a completed folder sync report.
pub(in crate::shell::desktop) fn observe_folder_report(
    state: &mut State,
    report: &mneme_desktop::notes::folder::Report,
) {
    let added = count_u32(report.merged.iter());
    state.sync_panel.last_auto_merged = state.sync_panel.last_auto_merged.saturating_add(added);
}

/// Update the cached erasure generation whenever a vault read observes one.
pub(in crate::shell::desktop) fn observe_generation(state: &mut State, generation: u64) {
    state.sync_panel.erasure_generation = generation;
}

/// Compute the live [`mneme_desktop::notes::p2p::SyncStatusSummary`] for the
/// open vault when P2P state is loaded.
pub(in crate::shell::desktop) fn status_summary(
    state: &State,
) -> Option<mneme_desktop::notes::p2p::SyncStatusSummary> {
    let vault = state.vault.as_ref()?;
    let p2p = state.sync_panel.state.as_ref()?;
    let three_way_conflicts = count_u32(
        state
            .conflicts
            .iter()
            .filter(|item| item.three_way.is_some()),
    );
    let total_conflicts = count_u32(state.conflicts.iter());
    Some(p2p.status_summary(
        vault.root(),
        &vault.scope().to_string(),
        state.sync_panel.erasure_generation,
        three_way_conflicts,
        total_conflicts,
        state.sync_panel.last_auto_merged,
    ))
}

/// Command palette entries for P2P Sync, Pairing Tickets, and Three-Way Merge.
pub(in crate::shell::desktop) fn palette(state: &State) -> Vec<navigation::Command> {
    let mut commands = Vec::with_capacity(4);
    commands.push(navigation::Command {
        label: "Open P2P Sync & Pairing",
        message: Message::P2pSync(Action::Open),
    });
    commands.push(navigation::Command {
        label: "Export Pairing Ticket",
        message: Message::P2pSync(Action::ExportTicket),
    });
    commands.push(navigation::Command {
        label: "Check Three-Way Merge Conflicts",
        message: Message::P2pSync(Action::CheckConflicts),
    });
    if state.sync_panel.is_open() {
        commands.push(navigation::Command {
            label: "Close P2P Sync & Pairing",
            message: Message::P2pSync(Action::Close),
        });
    }
    commands
}

/// Handle one P2P Sync & Pairing panel action.
pub(in crate::shell::desktop) fn update(state: &mut State, action: Action) -> iced::Task<Message> {
    match action {
        Action::Open => open(state),
        Action::Close => {
            state.sync_panel.close();
            iced::Task::none()
        }
        Action::Refresh => {
            reload_state(state);
            iced::Task::none()
        }
        Action::ExportTicket => export_ticket(state),
        Action::ImportTicketInput(text) => {
            state.sync_panel.import_ticket_input = text;
            iced::Task::none()
        }
        Action::ImportLabelInput(text) => {
            state.sync_panel.import_label_input = text;
            iced::Task::none()
        }
        Action::SelectAuthority(authority) => {
            state.sync_panel.import_authority = authority;
            iced::Task::none()
        }
        Action::EnrollTicket => {
            enroll_ticket(state);
            iced::Task::none()
        }
        Action::AttenuatePeerReadOnly(peer_id) => {
            attenuate_peer_read_only(state, &peer_id);
            iced::Task::none()
        }
        Action::RevokePeer(peer_id) => {
            revoke_peer(state, &peer_id);
            iced::Task::none()
        }
        Action::SetDiscoveryMode(mode) => {
            update_policy(state, |settings| settings.discovery_mode = mode);
            iced::Task::none()
        }
        Action::SetRelayMode(mode) => {
            update_policy(state, |settings| settings.relay_mode = mode);
            iced::Task::none()
        }
        Action::RelayUrlInput(text) => {
            state.sync_panel.relay_url_input = text;
            iced::Task::none()
        }
        Action::AddRelayUrl => {
            add_relay_url(state);
            iced::Task::none()
        }
        Action::RendezvousPeerInput(text) => {
            state.sync_panel.rendezvous_peer_input = text;
            iced::Task::none()
        }
        Action::AddRendezvousPeer => {
            add_rendezvous_peer(state);
            iced::Task::none()
        }
        Action::CheckConflicts => check_conflicts(state),
    }
}

fn is_editor_open(state: &State) -> bool {
    state.ink.is_open() || state.canvas.mode != CanvasMode::Closed
}

fn open(state: &mut State) -> iced::Task<Message> {
    if is_editor_open(state) {
        state.message = "close the ink or canvas editor to open P2P Sync & Pairing".to_owned();
        return iced::Task::none();
    }
    state.research.is_open = false;
    state.navigation.link_graph = None;
    state.plugins.is_panel_open = false;
    state.navigation.is_inbox_open = false;
    let close_epistemics = views::epistemics::update(state, views::epistemics::Action::Close);
    state.sync_panel.is_open = true;
    reload_state(state);
    close_epistemics
}

fn reload_state(state: &mut State) {
    let Some(vault) = state.vault.as_ref() else {
        state.sync_panel.message = "open a vault before configuring P2P sync".to_owned();
        return;
    };
    match vault.p2p_erasure_generation() {
        Ok(generation) => state.sync_panel.erasure_generation = generation,
        Err(error) => {
            state.sync_panel.message = format!("could not read erasure generation: {error}");
        }
    }
    match vault.load_p2p_state() {
        Ok(loaded) => {
            state.sync_panel.state = Some(loaded);
            if state.sync_panel.message.is_empty() {
                state.sync_panel.message = "P2P sync settings loaded.".to_owned();
            }
        }
        Err(error) => {
            state.sync_panel.message = format!("could not load P2P sync state: {error}");
            state.message = state.sync_panel.message.clone();
        }
    }
}

fn export_ticket(state: &mut State) -> iced::Task<Message> {
    let open_task = if state.sync_panel.is_open() {
        iced::Task::none()
    } else {
        open(state)
    };
    let Some(scope) = state.vault.as_ref().map(|vault| vault.scope().to_string()) else {
        state.sync_panel.message = "open a vault before exporting a pairing ticket".to_owned();
        return open_task;
    };
    if state.sync_panel.state.is_none() {
        reload_state(state);
    }
    let Some(p2p) = state.sync_panel.state.as_ref() else {
        return open_task;
    };
    let now = mneme_desktop::notes::p2p::epoch_secs_from_clock(&mneme_store::SystemClock);
    match p2p
        .issue_pairing_ticket(
            vec![scope],
            now,
            mneme_desktop::notes::p2p::DEFAULT_TICKET_TTL_SECS,
        )
        .and_then(|ticket| ticket.encode_text())
    {
        Ok(encoded) => {
            state.sync_panel.exported_ticket = encoded;
            state.sync_panel.message =
                "Exported mneme.pairing-ticket/v1 descriptor (public metadata only; zero secrets)."
                    .to_owned();
            state.message = "pairing ticket exported".to_owned();
        }
        Err(error) => {
            state.sync_panel.message = format!("could not export pairing ticket: {error}");
            state.message = state.sync_panel.message.clone();
        }
    }
    open_task
}

fn enroll_ticket(state: &mut State) {
    let Some(vault) = state.vault.clone() else {
        state.sync_panel.message = "open a vault before enrolling a peer".to_owned();
        return;
    };
    if state.sync_panel.state.is_none() {
        reload_state(state);
    }
    let Some(mut p2p) = state.sync_panel.state.clone() else {
        return;
    };
    let ctx = mneme_desktop::notes::p2p::TicketValidationContext {
        expected_vault_id: vault.p2p_vault_id(),
        allowed_scopes: vec![vault.scope().to_string()],
        now_epoch_secs: mneme_desktop::notes::p2p::epoch_secs_from_clock(&mneme_store::SystemClock),
        settings: p2p.settings.clone(),
    };
    let label = if state.sync_panel.import_label_input.trim().is_empty() {
        "Paired device"
    } else {
        state.sync_panel.import_label_input.trim()
    };
    let authority = state.sync_panel.import_authority;
    let generation = state.sync_panel.erasure_generation;
    let result = mneme_desktop::notes::p2p::PairingTicket::decode_and_validate(
        &state.sync_panel.import_ticket_input,
        &ctx,
    )
    .and_then(|ticket| {
        let _ = p2p.enroll_peer(&ticket, label, authority, generation)?;
        vault.save_p2p_state(&p2p)?;
        Ok(ticket.endpoint_id)
    });
    match result {
        Ok(peer_id) => {
            state.sync_panel.state = Some(p2p);
            state.sync_panel.import_ticket_input.clear();
            state.sync_panel.import_label_input.clear();
            let short = short_id(&peer_id);
            state.sync_panel.message = format!("Enrolled peer {short} ({}).", authority.label());
            state.message = state.sync_panel.message.clone();
        }
        Err(error) => {
            state.sync_panel.message = format!("enrollment refused: {error}");
            state.message = state.sync_panel.message.clone();
        }
    }
}

fn attenuate_peer_read_only(state: &mut State, peer_id: &str) {
    let Some(vault) = state.vault.clone() else {
        return;
    };
    let Some(mut p2p) = state.sync_panel.state.clone() else {
        return;
    };
    let scopes = p2p
        .peers
        .iter()
        .find(|peer| peer.peer_id == peer_id)
        .map(|peer| peer.scopes.clone())
        .unwrap_or_default();
    let result = match p2p.attenuate_peer(
        peer_id,
        scopes,
        mneme_desktop::notes::p2p::PeerAuthority::ReadOnly,
    ) {
        Ok(_) => vault.save_p2p_state(&p2p),
        Err(error) => Err(error),
    };
    match result {
        Ok(()) => {
            state.sync_panel.state = Some(p2p);
            state.sync_panel.message =
                format!("Attenuated peer {} to Read-Only.", short_id(peer_id));
            state.message = state.sync_panel.message.clone();
        }
        Err(error) => {
            state.sync_panel.message = format!("attenuation refused: {error}");
            state.message = state.sync_panel.message.clone();
        }
    }
}

fn revoke_peer(state: &mut State, peer_id: &str) {
    let Some(vault) = state.vault.clone() else {
        return;
    };
    let Some(mut p2p) = state.sync_panel.state.clone() else {
        return;
    };
    let generation = state.sync_panel.erasure_generation;
    let result = match p2p.revoke_peer(peer_id, generation) {
        Ok(_) => vault.save_p2p_state(&p2p),
        Err(error) => Err(error),
    };
    match result {
        Ok(()) => {
            state.sync_panel.state = Some(p2p);
            state.sync_panel.message = format!(
                "Revoked peer {} at erasure generation {generation}.",
                short_id(peer_id)
            );
            state.message = state.sync_panel.message.clone();
        }
        Err(error) => {
            state.sync_panel.message = format!("revocation failed: {error}");
            state.message = state.sync_panel.message.clone();
        }
    }
}

fn update_policy(
    state: &mut State,
    mutate: impl FnOnce(&mut mneme_desktop::notes::p2p::P2pSyncSettings),
) {
    let Some(vault) = state.vault.clone() else {
        return;
    };
    if state.sync_panel.state.is_none() {
        reload_state(state);
    }
    let Some(mut p2p) = state.sync_panel.state.clone() else {
        return;
    };
    let mut candidate = p2p.settings.clone();
    mutate(&mut candidate);
    match p2p
        .update_settings(candidate)
        .and_then(|()| vault.save_p2p_state(&p2p))
    {
        Ok(()) => {
            state.sync_panel.state = Some(p2p);
            state.sync_panel.message = "Updated P2P sync policy.".to_owned();
            state.message = state.sync_panel.message.clone();
        }
        Err(error) => {
            state.sync_panel.message = format!("policy refused: {error}");
            state.message = state.sync_panel.message.clone();
        }
    }
}

fn add_relay_url(state: &mut State) {
    let raw = state.sync_panel.relay_url_input.trim().to_owned();
    if raw.is_empty() {
        state.sync_panel.message = "enter an https:// relay URL first".to_owned();
        return;
    }
    let validated = match mneme_desktop::notes::p2p::validate_private_relay_url(&raw) {
        Ok(url) => url,
        Err(error) => {
            state.sync_panel.message = format!("relay URL refused: {error}");
            return;
        }
    };
    update_policy(state, |settings| {
        if !settings
            .private_relay_urls
            .iter()
            .any(|existing| existing == &validated)
        {
            settings.private_relay_urls.push(validated);
        }
    });
    if !state.sync_panel.message.starts_with("policy refused") {
        state.sync_panel.relay_url_input.clear();
    }
}

fn add_rendezvous_peer(state: &mut State) {
    let raw = state.sync_panel.rendezvous_peer_input.trim().to_owned();
    if raw.is_empty() {
        state.sync_panel.message = "enter a 64-hex rendezvous endpoint id first".to_owned();
        return;
    }
    let validated = match mneme_desktop::notes::p2p::normalize_endpoint_id(&raw) {
        Ok(id) => id,
        Err(error) => {
            state.sync_panel.message = format!("rendezvous peer refused: {error}");
            return;
        }
    };
    update_policy(state, |settings| {
        if !settings
            .rendezvous_peers
            .iter()
            .any(|existing| existing == &validated)
        {
            settings.rendezvous_peers.push(validated);
        }
    });
    if !state.sync_panel.message.starts_with("policy refused") {
        state.sync_panel.rendezvous_peer_input.clear();
    }
}

fn check_conflicts(state: &mut State) -> iced::Task<Message> {
    let three_way = state
        .conflicts
        .iter()
        .filter(|item| item.three_way.is_some())
        .count();
    let total = state.conflicts.len();
    if total > 0 {
        state.sync_panel.close();
        state.message = format!(
            "{total} sync conflict(s) pending ({three_way} with structured three-way hunks)"
        );
        return navigation::open_inbox(state);
    }
    let msg = if state.sync_panel.last_auto_merged > 0 {
        format!(
            "No pending three-way merge conflicts ({} note(s) auto-merged cleanly).",
            state.sync_panel.last_auto_merged
        )
    } else {
        "No pending three-way merge conflicts.".to_owned()
    };
    state.sync_panel.message = msg.clone();
    state.message = msg;
    if let Some(scan) = state.folder_scan.clone()
        && state.work.command.instruction.is_none()
    {
        return commands::begin_command(
            state,
            commands::CommandInstruction::FolderSync(Box::new(scan)),
        );
    }
    iced::Task::none()
}

/// Render the P2P Sync & Pairing main-pane view.
pub(in crate::shell::desktop) fn pane(state: &State) -> iced::Element<'_, Message> {
    let header = iced::widget::row![
        iced::widget::text("P2P Sync & Pairing")
            .size(mneme_desktop::design::TEXT_LG)
            .font(bold_font())
            .width(iced::Length::Fill),
        iced::widget::button(iced::widget::text("Refresh").size(mneme_desktop::design::TEXT_SM))
            .padding([5, 10])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::P2pSync(Action::Refresh)),
        iced::widget::button(
            iced::widget::text("Check Conflicts").size(mneme_desktop::design::TEXT_SM)
        )
        .padding([5, 10])
        .style(mneme_desktop::design::secondary_button)
        .on_press(Message::P2pSync(Action::CheckConflicts)),
        iced::widget::button(iced::widget::text("Close").size(mneme_desktop::design::TEXT_SM))
            .padding([5, 10])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::P2pSync(Action::Close)),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .align_y(iced::Alignment::Center);

    let mut body = iced::widget::column![header].spacing(mneme_desktop::design::SPACE_MD);

    if !state.sync_panel.message.is_empty() {
        body = body.push(
            iced::widget::text(&state.sync_panel.message)
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
        );
    }

    if let Some(summary) = status_summary(state) {
        body = body.push(status_card(&summary));
        body = body.push(policy_card(state));
        body = body.push(pairing_card(state));
        body = body.push(peers_card(state));
        body = body.push(cli_preview_card(&summary));
    } else {
        body = body.push(
            iced::widget::text("No workspace P2P sync state loaded yet.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
        );
    }

    iced::widget::container(
        iced::widget::scrollable(body.padding(mneme_desktop::design::SPACE_MD))
            .style(mneme_desktop::design::scrollable_style)
            .height(iced::Length::Fill),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .style(mneme_desktop::design::card)
    .into()
}

fn status_card(
    summary: &mneme_desktop::notes::p2p::SyncStatusSummary,
) -> iced::Element<'static, Message> {
    let lines = iced::widget::column![
        iced::widget::text("Sync Status & Forget-Barrier Propagation")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text(format!(
            "Local Endpoint: {} · Vault: {}",
            short_id(&summary.local_endpoint_id),
            short_id(&summary.vault_id),
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .font(monospace_font())
        .style(mneme_desktop::design::muted_text),
        iced::widget::text(format!(
            "Peers: {} enrolled ({} active, {} revoked) · Erasure generation: {} · Behind barrier: {}",
            summary.enrolled_peers,
            summary.active_peers,
            summary.revoked_peers,
            summary.current_erasure_generation,
            summary.peers_behind_forget_barrier,
        ))
        .size(mneme_desktop::design::TEXT_SM),
        iced::widget::text(format!(
            "Three-way merge: {} auto-merged · {} structured conflict(s) · {} total conflict(s)",
            summary.auto_merged_count,
            summary.pending_three_way_conflicts,
            summary.pending_total_conflicts,
        ))
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::muted_text),
        iced::widget::text(format!("Last sync: {}", summary.last_sync_outcome))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    iced::widget::container(lines)
        .padding(mneme_desktop::design::SPACE_MD)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

fn policy_card(state: &State) -> iced::Element<'_, Message> {
    let current = state.sync_panel.state.as_ref().map(|p2p| &p2p.settings);
    let current_discovery = current
        .map(|settings| settings.discovery_mode)
        .unwrap_or(mneme_desktop::notes::p2p::DiscoveryMode::OfflineLoopback);
    let current_relay = current
        .map(|settings| settings.relay_mode)
        .unwrap_or(mneme_desktop::notes::p2p::RelayMode::Default);

    let mut discovery_row = iced::widget::row![].spacing(mneme_desktop::design::SPACE_XS);
    for mode in mneme_desktop::notes::p2p::DiscoveryMode::ALL {
        discovery_row = discovery_row.push(
            iced::widget::button(
                iced::widget::text(mode.label()).size(mneme_desktop::design::TEXT_XS),
            )
            .padding([4, 8])
            .style(mneme_desktop::design::selectable(
                if mode == current_discovery {
                    mneme_desktop::design::Selected::Yes
                } else {
                    mneme_desktop::design::Selected::No
                },
            ))
            .on_press(Message::P2pSync(Action::SetDiscoveryMode(mode))),
        );
    }

    let mut relay_row = iced::widget::row![].spacing(mneme_desktop::design::SPACE_XS);
    for mode in mneme_desktop::notes::p2p::RelayMode::ALL {
        relay_row = relay_row.push(
            iced::widget::button(
                iced::widget::text(mode.label()).size(mneme_desktop::design::TEXT_XS),
            )
            .padding([4, 8])
            .style(mneme_desktop::design::selectable(
                if mode == current_relay {
                    mneme_desktop::design::Selected::Yes
                } else {
                    mneme_desktop::design::Selected::No
                },
            ))
            .on_press(Message::P2pSync(Action::SetRelayMode(mode))),
        );
    }

    let relays_list = current
        .map(|settings| {
            if settings.private_relay_urls.is_empty() {
                "None configured".to_owned()
            } else {
                settings.private_relay_urls.join(", ")
            }
        })
        .unwrap_or_else(|| "None configured".to_owned());

    let rv_list = current
        .map(|settings| {
            if settings.rendezvous_peers.is_empty() {
                "None configured".to_owned()
            } else {
                settings
                    .rendezvous_peers
                    .iter()
                    .map(|peer| short_id(peer))
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        })
        .unwrap_or_else(|| "None configured".to_owned());

    let content = iced::widget::column![
        iced::widget::text("Discovery & Relay Confinement Policy")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text("Discovery mode")
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::muted_text),
        discovery_row.wrap(),
        iced::widget::text(
            "Relay policy (Private Only refuses ambient mDNS/DHT and unlisted relays)"
        )
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::muted_text),
        relay_row.wrap(),
        iced::widget::text(format!("Private relays: {relays_list}"))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        iced::widget::row![
            iced::widget::text_input(
                "https://relay.example.org",
                &state.sync_panel.relay_url_input
            )
            .id(FOCUS_RELAY_INPUT)
            .on_input(|text| Message::P2pSync(Action::RelayUrlInput(text)))
            .on_submit(Message::P2pSync(Action::AddRelayUrl))
            .style(mneme_desktop::design::text_input_style),
            iced::widget::button(
                iced::widget::text("Add relay").size(mneme_desktop::design::TEXT_XS)
            )
            .padding([5, 10])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::P2pSync(Action::AddRelayUrl)),
        ]
        .spacing(mneme_desktop::design::SPACE_XS),
        iced::widget::text(format!("Rendezvous peers: {rv_list}"))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        iced::widget::row![
            iced::widget::text_input(
                "64-hex rendezvous endpoint id",
                &state.sync_panel.rendezvous_peer_input
            )
            .id(FOCUS_RENDEZVOUS_INPUT)
            .on_input(|text| Message::P2pSync(Action::RendezvousPeerInput(text)))
            .on_submit(Message::P2pSync(Action::AddRendezvousPeer))
            .style(mneme_desktop::design::text_input_style),
            iced::widget::button(
                iced::widget::text("Add rendezvous").size(mneme_desktop::design::TEXT_XS)
            )
            .padding([5, 10])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::P2pSync(Action::AddRendezvousPeer)),
        ]
        .spacing(mneme_desktop::design::SPACE_XS),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);

    iced::widget::container(content)
        .padding(mneme_desktop::design::SPACE_MD)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

fn pairing_card(state: &State) -> iced::Element<'_, Message> {
    let mut authority_row = iced::widget::row![].spacing(mneme_desktop::design::SPACE_XS);
    for authority in mneme_desktop::notes::p2p::PeerAuthority::ALL {
        authority_row = authority_row.push(
            iced::widget::button(
                iced::widget::text(authority.label()).size(mneme_desktop::design::TEXT_XS),
            )
            .padding([4, 8])
            .style(mneme_desktop::design::selectable(
                if authority == state.sync_panel.import_authority {
                    mneme_desktop::design::Selected::Yes
                } else {
                    mneme_desktop::design::Selected::No
                },
            ))
            .on_press(Message::P2pSync(Action::SelectAuthority(authority))),
        );
    }

    let mut content = iced::widget::column![
        iced::widget::text("Peer Pairing (mneme.pairing-ticket/v1)")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::button(
            iced::widget::text("Export Pairing Ticket").size(mneme_desktop::design::TEXT_SM)
        )
        .padding([6, 12])
        .style(mneme_desktop::design::primary_button)
        .on_press(Message::P2pSync(Action::ExportTicket)),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);

    if !state.sync_panel.exported_ticket.is_empty() {
        content = content.push(
            iced::widget::text(&state.sync_panel.exported_ticket)
                .size(mneme_desktop::design::TEXT_XS)
                .font(monospace_font())
                .style(mneme_desktop::design::muted_text),
        );
    }

    content = content
        .push(
            iced::widget::text_input(
                "Paste peer mneme.pairing-ticket/v1 JSON",
                &state.sync_panel.import_ticket_input,
            )
            .id(FOCUS_TICKET_INPUT)
            .on_input(|text| Message::P2pSync(Action::ImportTicketInput(text)))
            .style(mneme_desktop::design::text_input_style),
        )
        .push(
            iced::widget::text_input(
                "Peer label (e.g. Laptop)",
                &state.sync_panel.import_label_input,
            )
            .id(FOCUS_LABEL_INPUT)
            .on_input(|text| Message::P2pSync(Action::ImportLabelInput(text)))
            .on_submit(Message::P2pSync(Action::EnrollTicket))
            .style(mneme_desktop::design::text_input_style),
        )
        .push(authority_row.wrap())
        .push(
            iced::widget::button(
                iced::widget::text("Enroll Peer from Ticket").size(mneme_desktop::design::TEXT_SM),
            )
            .padding([6, 12])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::P2pSync(Action::EnrollTicket)),
        );

    iced::widget::container(content)
        .padding(mneme_desktop::design::SPACE_MD)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

fn peers_card(state: &State) -> iced::Element<'_, Message> {
    let mut section = iced::widget::column![
        iced::widget::text("Scoped Peer Trust Table")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);

    let peers = state
        .sync_panel
        .state
        .as_ref()
        .map(|p2p| p2p.peers.as_slice())
        .unwrap_or(&[]);
    if peers.is_empty() {
        section = section.push(
            iced::widget::text("No peers enrolled yet. Export or paste a pairing ticket above.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
        );
    } else {
        for peer in peers.iter().take(MAX_RENDERED_PEERS) {
            let status = if peer.revoked { "REVOKED" } else { "ACTIVE" };
            let rev = peer
                .last_synced_revision
                .as_deref()
                .unwrap_or("never synced");
            let mut row = iced::widget::column![
                iced::widget::text(format!(
                    "{} · {} · {} · {}",
                    peer.label,
                    short_id(&peer.peer_id),
                    peer.authority.label(),
                    status,
                ))
                .size(mneme_desktop::design::TEXT_SM)
                .font(bold_font()),
                iced::widget::text(format!(
                    "Scopes: {} · Last rev: {rev} · Forget barrier gen: {}",
                    peer.scopes.join(", "),
                    peer.forget_barrier_generation,
                ))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::muted_text),
            ]
            .spacing(mneme_desktop::design::SPACE_XS);
            if !peer.revoked {
                row = row.push(
                    iced::widget::row![
                        iced::widget::button(
                            iced::widget::text("Attenuate Read-Only")
                                .size(mneme_desktop::design::TEXT_XS)
                        )
                        .padding([3, 8])
                        .style(mneme_desktop::design::secondary_button)
                        .on_press(Message::P2pSync(
                            Action::AttenuatePeerReadOnly(peer.peer_id.clone())
                        )),
                        iced::widget::button(
                            iced::widget::text("Revoke").size(mneme_desktop::design::TEXT_XS)
                        )
                        .padding([3, 8])
                        .style(mneme_desktop::design::ghost_button)
                        .on_press(Message::P2pSync(Action::RevokePeer(peer.peer_id.clone()))),
                    ]
                    .spacing(mneme_desktop::design::SPACE_XS),
                );
            }
            section = section.push(
                iced::widget::container(row)
                    .padding(mneme_desktop::design::SPACE_SM)
                    .width(iced::Length::Fill)
                    .style(mneme_desktop::design::card),
            );
        }
    }

    iced::widget::container(section)
        .padding(mneme_desktop::design::SPACE_MD)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

fn cli_preview_card(
    summary: &mneme_desktop::notes::p2p::SyncStatusSummary,
) -> iced::Element<'static, Message> {
    let doctor = summary.doctor_command.as_deref().map_or_else(
        || "Fix policy validation error above to build command.".to_owned(),
        format_cli,
    );
    let serve = summary.serve_command.as_deref().map_or_else(
        || "Fix policy validation error above to build command.".to_owned(),
        format_cli,
    );
    let pull = summary.pull_command.as_deref().map_or_else(
        || "Enroll an active peer to preview `mneme sync pull`.".to_owned(),
        format_cli,
    );
    let ping = summary.ping_command.as_deref().map_or_else(
        || "Enroll an active peer to preview `mneme sync ping`.".to_owned(),
        format_cli,
    );
    let ticket = summary.ticket_command.as_deref().map_or_else(
        || "Fix policy validation error above to build command.".to_owned(),
        format_cli,
    );
    let content = iced::widget::column![
        iced::widget::text("Dry-Run CLI Commands (Zero Secrets)")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text(format!("Doctor: {doctor}"))
            .size(mneme_desktop::design::TEXT_XS)
            .font(monospace_font())
            .style(mneme_desktop::design::muted_text),
        iced::widget::text(format!("Ticket: {ticket}"))
            .size(mneme_desktop::design::TEXT_XS)
            .font(monospace_font())
            .style(mneme_desktop::design::muted_text),
        iced::widget::text(format!("Ping:   {ping}"))
            .size(mneme_desktop::design::TEXT_XS)
            .font(monospace_font())
            .style(mneme_desktop::design::muted_text),
        iced::widget::text(format!("Serve:  {serve}"))
            .size(mneme_desktop::design::TEXT_XS)
            .font(monospace_font())
            .style(mneme_desktop::design::muted_text),
        iced::widget::text(format!("Pull:   {pull}"))
            .size(mneme_desktop::design::TEXT_XS)
            .font(monospace_font())
            .style(mneme_desktop::design::muted_text),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    iced::widget::container(content)
        .padding(mneme_desktop::design::SPACE_MD)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

fn format_cli(argv: &[String]) -> String {
    if argv.is_empty() {
        "Fix policy validation error above to build command.".to_owned()
    } else {
        mneme_desktop::notes::p2p::format_cli_preview(argv)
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
