//! Desktop shell bridge connecting `mneme_desktop::model::explore` (all 7
//! headless exploration engines) to `views::explore` (built on upstream `rats`
//! theme-adaptive primitives).

mod compute;

use super::*;
use compute::{
    canonical_path, compute_assume_false_payload, compute_frontier_payload,
    compute_living_atlas_payload, compute_resonance_payload, compute_weather_payload,
    compute_why_not_payload, load_default_atlas, short_hex,
};
use mneme_desktop::model;
use views::explore::dto::{
    self, DiffViewMode, ExploreEvent, ExploreTab, ExploreViewModel, GlassCitationOverlay,
    GlassDiffLine, TrailHopItem, WeatherMapView,
};

pub(in crate::shell::desktop) use compute::ExplorePayload;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct VaultChoice {
    pub(super) vault_name: String,
    pub(super) role: String,
    pub(super) root: std::path::PathBuf,
    pub(super) scope: mneme_core::ScopeId,
    pub(super) document_count: u32,
}

#[derive(Default)]
pub(super) struct Panel {
    pub(super) vm: ExploreViewModel,
    initialized: bool,
    generation: u64,
    pub(super) switcher_open: bool,
    pub(super) vault_choices: Vec<VaultChoice>,
}

pub(super) fn view(state: &State) -> iced::Element<'_, Message> {
    views::explore::explore_pane(&state.explore.vm).map(Message::Explore)
}

pub(super) fn toggle_switcher(state: &mut State) {
    state.explore.switcher_open = !state.explore.switcher_open;
    if state.explore.switcher_open {
        state.explore.vault_choices = discover_vault_choices(state);
    }
}

pub(super) fn switch_vault(
    state: &mut State,
    root: std::path::PathBuf,
    scope: mneme_core::ScopeId,
    document: Option<mneme_core::RecordId>,
) -> iced::Task<Message> {
    let settings = state.settings_dir.clone();
    let config = launch::Config {
        workspace: root,
        scope,
        document,
        is_folder: false,
        settings,
    };
    onboarding::reset_vault_state(state);
    state.context_tab = ContextTab::Links;
    let dispatch = state.work.dispatch;
    dispatch.dispatch_with(
        state,
        config,
        |state, config| {
            let result = launch::boot(config, launch::WorkspaceChoice::ExplicitPath);
            launch::apply_boot(state, result)
        },
        |state, config| {
            state.message = format!(
                "opening workspace {} ({}) …",
                config.workspace.display(),
                config.scope
            );
            iced::Task::perform(
                async move { launch::boot(config, launch::WorkspaceChoice::ExplicitPath) },
                |result| Message::Booted {
                    result: Delivery::new(result),
                },
            )
        },
    )
}

pub(super) fn vault_display_name(state: &State) -> String {
    if let Some(vault) = state.vault.as_ref() {
        let active_canon = canonical_path(vault.root());
        if let Some(entry) = load_default_atlas()
            .vaults
            .into_iter()
            .find(|entry| canonical_path(&entry.path) == active_canon)
        {
            return entry.name;
        }
    }
    state
        .folder_name
        .clone()
        .or_else(|| {
            state
                .vault
                .as_ref()
                .and_then(|v| v.root().file_name())
                .map(|n| n.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "current".to_owned())
}

fn discover_vault_choices(state: &State) -> Vec<VaultChoice> {
    let mut choices = Vec::new();
    let mut seen: std::collections::BTreeSet<(std::path::PathBuf, String)> =
        std::collections::BTreeSet::new();

    if let Some(vault) = state.vault.as_ref() {
        let root = vault.root().to_path_buf();
        let canon = canonical_path(&root);
        let name = vault_display_name(state);
        let scopes = launch::list_workspace_scopes(&root);
        if scopes.is_empty() {
            let scope = vault.scope().clone();
            if seen.insert((canon, scope.to_string())) {
                choices.push(VaultChoice {
                    vault_name: name,
                    role: "current".to_owned(),
                    root,
                    scope,
                    document_count: 0,
                });
            }
        } else {
            for (scope, count) in scopes {
                if seen.insert((canon.clone(), scope.to_string())) {
                    choices.push(VaultChoice {
                        vault_name: name.clone(),
                        role: "current".to_owned(),
                        root: root.clone(),
                        scope,
                        document_count: count,
                    });
                }
            }
        }
    }

    let atlas = load_default_atlas();
    for entry in atlas.vaults {
        let role = entry.role.unwrap_or_else(|| "atlas".to_owned());
        let canon = canonical_path(&entry.path);
        let scopes = launch::list_workspace_scopes(&entry.path);
        for (scope, count) in scopes {
            if seen.insert((canon.clone(), scope.to_string())) {
                choices.push(VaultChoice {
                    vault_name: entry.name.clone(),
                    role: role.clone(),
                    root: entry.path.clone(),
                    scope,
                    document_count: count,
                });
            }
        }
    }
    choices
}

fn switcher_backdrop(theme: &iced::Theme) -> iced::widget::container::Style {
    let is_dark = theme.extended_palette().is_dark;
    iced::widget::container::Style {
        background: Some(
            iced::Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: if is_dark { 0.45 } else { 0.16 },
            }
            .into(),
        ),
        ..iced::widget::container::Style::default()
    }
}

pub(super) fn vault_switcher_overlay(state: &State) -> Option<iced::Element<'_, Message>> {
    if !state.explore.switcher_open {
        return None;
    }
    let active_canon = state.vault.as_ref().map(|v| canonical_path(v.root()));
    let active_scope = state.vault.as_ref().map(|v| v.scope().clone());

    let mut list = iced::widget::column![].spacing(mneme_desktop::design::SPACE_XS);
    if state.explore.vault_choices.is_empty() {
        list = list.push(
            iced::widget::text("No vaults configured in ~/.config/mneme/vaults.json")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
        );
    } else {
        for choice in &state.explore.vault_choices {
            let is_active = active_canon.as_deref() == Some(canonical_path(&choice.root).as_path())
                && active_scope.as_ref() == Some(&choice.scope);
            let label = iced::widget::text(format!("{} · {}", choice.vault_name, choice.scope))
                .size(mneme_desktop::design::TEXT_SM)
                .width(iced::Length::Fill);
            let label = if is_active {
                label.font(views::bold_font())
            } else {
                label
            };
            let mut row = iced::widget::row![
                label,
                iced_widgets::badge::pill_themed(
                    format!("{} docs", choice.document_count),
                    if choice.document_count > 0 {
                        iced_widgets::badge::BadgeTone::Accent
                    } else {
                        iced_widgets::badge::BadgeTone::Neutral
                    },
                ),
            ]
            .spacing(mneme_desktop::design::SPACE_XS)
            .align_y(iced::Alignment::Center);
            if is_active {
                row = row.push(iced_widgets::badge::pill_themed(
                    "active",
                    iced_widgets::badge::BadgeTone::Positive,
                ));
            }
            let btn = iced::widget::button(row)
                .width(iced::Length::Fill)
                .padding([7, 10])
                .style(mneme_desktop::design::selectable(if is_active {
                    mneme_desktop::design::Selected::Yes
                } else {
                    mneme_desktop::design::Selected::No
                }))
                .on_press(Message::SwitchVault {
                    root: choice.root.clone(),
                    scope: choice.scope.clone(),
                    document: None,
                });
            list = list.push(btn);
        }
    }

    let header = iced::widget::row![
        iced::widget::text("Switch Vault & Scope")
            .size(mneme_desktop::design::TEXT_MD)
            .font(views::bold_font())
            .width(iced::Length::Fill),
        iced::widget::button(iced::widget::text("Close").size(mneme_desktop::design::TEXT_XS))
            .padding([3, 8])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::ToggleVaultSwitcher),
    ]
    .align_y(iced::Alignment::Center);

    let card = iced::widget::opaque(
        iced::widget::container(
            iced::widget::column![
                header,
                iced::widget::text(
                    "Loaded from ~/.config/mneme/vaults.json and active workspace scopes · Esc to close."
                )
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::muted_text),
                iced::widget::scrollable(list)
                    .style(mneme_desktop::design::scrollable_style)
                    .height(iced::Length::Shrink),
            ]
            .spacing(mneme_desktop::design::SPACE_SM)
            .padding(mneme_desktop::design::SPACE_MD),
        )
        .width(iced::Length::Fixed(540.0))
        .max_height(440.0)
        .style(mneme_desktop::design::popover),
    );

    let backdrop = iced::widget::mouse_area(
        iced::widget::container(iced::widget::space())
            .width(iced::Length::Fill)
            .height(iced::Length::Fill)
            .style(switcher_backdrop),
    )
    .on_press(Message::ToggleVaultSwitcher);

    let placed = iced::widget::container(card)
        .width(iced::Length::Fill)
        .height(iced::Length::Fill)
        .padding(iced::Padding {
            top: 56.0,
            right: 16.0,
            bottom: 16.0,
            left: 16.0,
        });

    Some(iced::widget::stack![backdrop, placed].into())
}

pub(super) fn ensure_loaded(state: &mut State) -> iced::Task<Message> {
    if state.vault.is_none() {
        state.explore.vm.resonance.status_note =
            Some("Waiting for workspace to finish opening…".to_owned());
        return iced::Task::none();
    }
    if !state.explore.initialized {
        state.explore.initialized = true;
        return refresh_active_tab(state);
    }
    iced::Task::none()
}

pub(super) fn on_note_or_boot_ready(state: &mut State) -> iced::Task<Message> {
    if state.vault.is_none() {
        return iced::Task::none();
    }
    if !state.explore.initialized
        || (state.explore.vm.active_tab == ExploreTab::Resonance
            && state.explore.vm.resonance.query_input.trim().is_empty())
        || state.explore.vm.active_tab == ExploreTab::LivingAtlas
    {
        state.explore.initialized = true;
        return refresh_active_tab(state);
    }
    iced::Task::none()
}

pub(super) fn update(state: &mut State, event: ExploreEvent) -> iced::Task<Message> {
    let tab_before = state.explore.vm.active_tab;
    let _ = state.explore.vm.apply_local_event(&event);
    match event {
        ExploreEvent::SelectTab(tab) if tab != tab_before => refresh_active_tab(state),
        ExploreEvent::RefreshActive => refresh_active_tab(state),
        ExploreEvent::CloseExplore => {
            state.context_tab = ContextTab::Links;
            iced::Task::none()
        }
        ExploreEvent::ResonanceRunQuery => refresh_resonance(state),
        ExploreEvent::ResonanceFilterEntity(entity) => {
            state.explore.vm.resonance.query_input = entity;
            state.explore.vm.resonance.active_vault_filter = None;
            refresh_resonance(state)
        }
        ExploreEvent::ResonanceJump {
            vault,
            record_id,
            path,
        } => {
            push_hop(
                &mut state.explore.vm,
                dto::TrailHopKind::Resonance,
                vault.clone(),
                record_id.clone(),
                if path.is_empty() {
                    record_id.clone()
                } else {
                    path.clone()
                },
                None,
            );
            if let Ok(id) = mneme_core::RecordId::from_hex(&record_id)
                && state.notes.iter().any(|note| note.document == id)
            {
                state.context_tab = ContextTab::Links;
                return super::open_note(state, id);
            }
            if let Some(peer) = load_default_atlas()
                .vaults
                .into_iter()
                .find(|entry| entry.name == vault)
            {
                let target_scope = state
                    .explore
                    .vm
                    .resonance
                    .matches
                    .iter()
                    .find(|m| m.vault == vault && m.record_id == record_id)
                    .and_then(|m| super::parse_scope(&m.scope).ok())
                    .or_else(|| launch::detect_default_scope(&peer.path, false).ok());
                if let Some(scope) = target_scope {
                    let doc = mneme_core::RecordId::from_hex(&record_id).ok();
                    return switch_vault(state, peer.path, scope, doc);
                }
            }
            state.explore.vm.status_banner = Some(format!(
                "Added peer resonance [{vault}] {path} to Memex trail"
            ));
            iced::Task::none()
        }
        ExploreEvent::AssumeFalse(record_id) => run_assume_false(state, &record_id),
        ExploreEvent::RunWhyNot => run_why_not(state),
        ExploreEvent::FrontierInspectTension(record_id) => {
            let vname = vault_display_name(state);
            push_hop(
                &mut state.explore.vm,
                dto::TrailHopKind::Assertion,
                vname,
                record_id.clone(),
                format!("claim {}", short_hex(&record_id)),
                None,
            );
            run_assume_false(state, &record_id)
        }
        ExploreEvent::FrontierOpenSpark(spark_id) => open_bridge_spark(state, &spark_id, false),
        ExploreEvent::FrontierLinkSpark(spark_id) => open_bridge_spark(state, &spark_id, true),
        ExploreEvent::FrontierOpenDocument(record_id)
        | ExploreEvent::FrontierBindUnboundGold(record_id)
        | ExploreEvent::LivingOpenRowTarget(record_id)
        | ExploreEvent::GlassJumpToHead(record_id) => {
            let vname = vault_display_name(state);
            push_hop(
                &mut state.explore.vm,
                dto::TrailHopKind::Document,
                vname,
                record_id.clone(),
                format!("doc {}", short_hex(&record_id)),
                None,
            );
            if let Ok(id) = mneme_core::RecordId::from_hex(&record_id) {
                state.context_tab = ContextTab::Links;
                return super::open_note(state, id);
            }
            iced::Task::none()
        }
        ExploreEvent::GlassOpenCitation(uri) => {
            open_glass_citation(state, &uri);
            iced::Task::none()
        }
        ExploreEvent::GlassJumpToSource {
            document_id,
            revision,
        } => {
            state.explore.vm.glass = None;
            state.explore.vm.status_banner = Some(format!(
                "Opened document {} at History tab (cited rev {revision})",
                short_hex(&document_id)
            ));
            if let Ok(id) = mneme_core::RecordId::from_hex(&document_id) {
                state.context_tab = ContextTab::History;
                return super::open_note(state, id);
            }
            iced::Task::none()
        }
        ExploreEvent::GlassAddToTrail(uri) => {
            let vname = vault_display_name(state);
            let label = state
                .explore
                .vm
                .glass
                .as_ref()
                .map_or_else(|| "cited passage".to_owned(), |g| g.document_title.clone());
            push_hop(
                &mut state.explore.vm,
                dto::TrailHopKind::Passage,
                vname,
                short_hex(&uri).to_owned(),
                label,
                Some(uri),
            );
            state.explore.vm.status_banner = Some("Pinned passage added to Memex trail".to_owned());
            iced::Task::none()
        }
        ExploreEvent::TrailJumpHop(index) => jump_to_trail_hop(state, index),
        ExploreEvent::TrailRemoveHop(index) => {
            state.explore.vm.trail.hops.retain(|hop| hop.index != index);
            iced::Task::none()
        }
        ExploreEvent::TrailClear => {
            state.explore.vm.trail.hops.clear();
            state.explore.vm.trail.active_hop_index = None;
            state.explore.vm.status_banner = Some("Cleared Memex trail".to_owned());
            iced::Task::none()
        }
        ExploreEvent::TrailCrystallize => {
            crystallize_current_trail(state);
            iced::Task::none()
        }
        ExploreEvent::TrailOpenResearch(_research_id) => {
            state.context_tab = ContextTab::Links;
            super::research::update(state, super::research::Event::Open)
        }
        ExploreEvent::LivingRefreshQueries => refresh_living_atlas(state),
        ExploreEvent::LivingGenerateAtlasNote => generate_living_atlas_note(state),
        _ => iced::Task::none(),
    }
}

pub(super) fn apply_payload(state: &mut State, generation: u64, payload: ExplorePayload) {
    if generation != state.explore.generation {
        return;
    }
    match payload {
        ExplorePayload::Resonance {
            vaults,
            target_label,
            result,
        } => {
            state.explore.vm.resonance.is_loading = false;
            state.explore.vm.resonance.vaults = vaults;
            if !target_label.is_empty() {
                state.explore.vm.resonance.target_label = target_label;
            }
            match result {
                Ok((matches, scanned)) => {
                    state.explore.vm.resonance.matches = matches;
                    state.explore.vm.resonance.status_note =
                        Some(format!("Scanned {scanned} peer vaults"));
                }
                Err(error) => {
                    state.explore.vm.resonance.status_note = Some(error);
                }
            }
        }
        ExplorePayload::Frontier {
            vault_label,
            scope_label,
            result,
        } => {
            state.explore.vm.frontier.is_loading = false;
            state.explore.vm.frontier.vault_label = vault_label;
            state.explore.vm.frontier.scope_label = scope_label;
            match result {
                Ok(data) => {
                    state.explore.vm.frontier.revision_label = data.revision_label;
                    state.explore.vm.frontier.tensions = data.tensions;
                    state.explore.vm.frontier.sparks = data.sparks;
                    state.explore.vm.frontier.unbound_gold = data.unbound_gold;
                    state.explore.vm.frontier.status_note = None;
                }
                Err(error) => {
                    state.explore.vm.frontier.status_note = Some(error);
                }
            }
        }
        ExplorePayload::Weather {
            scope_label,
            result,
        } => {
            state.explore.vm.weather.is_loading = false;
            match result {
                Ok(cells) => {
                    state.explore.vm.weather = WeatherMapView::from_cells(scope_label, cells);
                }
                Err(error) => {
                    state.explore.vm.status_banner = Some(error);
                }
            }
        }
        ExplorePayload::LivingAtlas {
            scope_label,
            note_title,
            result,
        } => {
            state.explore.vm.living_atlas.is_previewing = false;
            state.explore.vm.living_atlas.scope_label = scope_label;
            state.explore.vm.living_atlas.note_title = note_title;
            match result {
                Ok((rev, blocks)) => {
                    state.explore.vm.living_atlas.revision_label = rev;
                    state.explore.vm.living_atlas.blocks = blocks;
                    state.explore.vm.living_atlas.status_note = None;
                }
                Err(error) => {
                    state.explore.vm.living_atlas.status_note = Some(error);
                }
            }
        }
        ExplorePayload::AssumeFalse(result) => match result {
            Ok(cf) => {
                state.explore.vm.frontier.counterfactual = Some(cf);
            }
            Err(error) => {
                state.explore.vm.frontier.counterfactual = None;
                state.explore.vm.frontier.status_note = Some(error);
            }
        },
        ExplorePayload::WhyNot {
            predicate,
            raw_terms,
            result,
        } => {
            let wn = &mut state.explore.vm.frontier.why_not;
            wn.is_computing = false;
            match result {
                Ok(report) => {
                    wn.predicate = report.predicate;
                    wn.terms = report.terms;
                    wn.derived = report.is_derived;
                    wn.missing_witnesses = report
                        .missing_witnesses
                        .into_iter()
                        .map(|r| r.detail)
                        .collect();
                    wn.undefeated_defeaters = report
                        .undefeated_defeaters
                        .into_iter()
                        .map(|r| r.detail)
                        .collect();
                    wn.blocking_rules = report.blocking_rules;
                    wn.explanation_note = Some(format!(
                        "Status: {} · build: {} · {} work steps",
                        report.status, report.build_status, report.work
                    ));
                }
                Err(error) => {
                    wn.predicate = predicate;
                    wn.terms = raw_terms;
                    wn.derived = false;
                    wn.missing_witnesses.clear();
                    wn.undefeated_defeaters.clear();
                    wn.blocking_rules.clear();
                    wn.explanation_note = Some(error);
                }
            }
        }
    }
}

fn dispatch_explore(
    state: &mut State,
    work: impl FnOnce() -> ExplorePayload + Send + 'static,
) -> iced::Task<Message> {
    state.explore.generation = state.explore.generation.saturating_add(1);
    let generation = state.explore.generation;
    let dispatch = state.work.dispatch;
    dispatch.dispatch_with(
        state,
        work,
        move |state, work| {
            let payload = work();
            apply_payload(state, generation, payload);
            iced::Task::none()
        },
        move |_state, work| {
            iced::Task::perform(async move { work() }, move |payload| {
                Message::ExploreLoaded {
                    generation,
                    payload: Delivery::new(payload),
                }
            })
        },
    )
}

fn active_document_id(state: &State) -> Option<mneme_core::RecordId> {
    state.controller.as_ref().map(|c| c.state().document)
}

fn push_hop(
    vm: &mut ExploreViewModel,
    kind: dto::TrailHopKind,
    vault: String,
    target_id: String,
    label: String,
    passage_uri: Option<String>,
) {
    let next_index = vm
        .trail
        .hops
        .iter()
        .map(|h| h.index)
        .max()
        .map_or(0, |m| m.saturating_add(1));
    vm.trail.hops.push(TrailHopItem {
        index: next_index,
        kind,
        vault,
        target_id,
        label,
        passage_uri,
        note: None,
        recorded_at: "session".to_owned(),
    });
    vm.trail.active_hop_index = Some(next_index);
}

fn refresh_active_tab(state: &mut State) -> iced::Task<Message> {
    match state.explore.vm.active_tab {
        ExploreTab::Resonance => refresh_resonance(state),
        ExploreTab::Frontier => refresh_frontier(state),
        ExploreTab::LivingAtlas => refresh_living_atlas(state),
        ExploreTab::Weather => refresh_weather(state),
        ExploreTab::Trail => {
            if state.explore.vm.trail.trail_name.is_empty() {
                state.explore.vm.trail.trail_name = "session-trail".to_owned();
            }
            if let Some(vault) = state.vault.as_ref() {
                state.explore.vm.trail.scope_label = vault.scope().to_string();
            }
            iced::Task::none()
        }
    }
}

fn refresh_resonance(state: &mut State) -> iced::Task<Message> {
    let Some(vault) = state.vault.as_ref() else {
        state.explore.vm.resonance.status_note =
            Some("Open a vault to scan resonances.".to_owned());
        return iced::Task::none();
    };
    let root = vault.root().to_path_buf();
    let scope = vault.scope().clone();
    let active_name = vault_display_name(state);
    let query = state.explore.vm.resonance.query_input.trim().to_owned();
    let doc_id = active_document_id(state);

    state.explore.vm.resonance.is_loading = true;
    state.explore.vm.resonance.status_note = Some("Scanning peer vaults…".to_owned());
    dispatch_explore(state, move || {
        compute_resonance_payload(root, scope, active_name, query, doc_id)
    })
}

fn refresh_frontier(state: &mut State) -> iced::Task<Message> {
    let Some(vault) = state.vault.as_ref() else {
        return iced::Task::none();
    };
    let root = vault.root().to_path_buf();
    let scope = vault.scope().clone();
    let active_name = vault_display_name(state);

    state.explore.vm.frontier.is_loading = true;
    state.explore.vm.frontier.vault_label = active_name.clone();
    state.explore.vm.frontier.scope_label = scope.to_string();
    state.explore.vm.frontier.status_note =
        Some("Computing Epistemic Leverage Frontier…".to_owned());
    dispatch_explore(state, move || {
        compute_frontier_payload(root, scope, active_name)
    })
}

fn refresh_weather(state: &mut State) -> iced::Task<Message> {
    let Some(vault) = state.vault.as_ref() else {
        return iced::Task::none();
    };
    let root = vault.root().to_path_buf();
    let scope = vault.scope().clone();

    state.explore.vm.weather.is_loading = true;
    state.explore.vm.weather.scope_label = scope.to_string();
    dispatch_explore(state, move || compute_weather_payload(root, scope))
}

fn refresh_living_atlas(state: &mut State) -> iced::Task<Message> {
    let Some(vault) = state.vault.as_ref() else {
        return iced::Task::none();
    };
    let root = vault.root().to_path_buf();
    let scope = vault.scope().clone();
    let source = state.preview_source.clone();
    let format = state
        .preview_format
        .unwrap_or(mneme_notes::Format::AsciiDoc);
    let note_title = active_document_id(state)
        .and_then(|id| state.notes.iter().find(|n| n.document == id))
        .map_or_else(|| "Current note".to_owned(), |n| n.title.clone());

    state.explore.vm.living_atlas.is_previewing = true;
    state.explore.vm.living_atlas.scope_label = scope.to_string();
    state.explore.vm.living_atlas.note_title = note_title.clone();
    dispatch_explore(state, move || {
        compute_living_atlas_payload(root, scope, format, source, note_title)
    })
}

fn run_assume_false(state: &mut State, record_hex: &str) -> iced::Task<Message> {
    let Some(vault) = state.vault.as_ref() else {
        return iced::Task::none();
    };
    let Ok(target) = mneme_core::RecordId::from_hex(record_hex) else {
        return iced::Task::none();
    };
    let root = vault.root().to_path_buf();
    let scope = vault.scope().clone();
    if let Some(cf) = state.explore.vm.frontier.counterfactual.as_mut() {
        cf.is_computing = true;
    }
    dispatch_explore(state, move || {
        compute_assume_false_payload(root, scope, target)
    })
}

fn run_why_not(state: &mut State) -> iced::Task<Message> {
    let Some(vault) = state.vault.as_ref() else {
        state.explore.vm.frontier.why_not.explanation_note =
            Some("Open a vault to evaluate Why Not? explanations.".to_owned());
        state.explore.vm.frontier.why_not.is_computing = false;
        return iced::Task::none();
    };
    let predicate = state
        .explore
        .vm
        .frontier
        .why_not
        .predicate_input
        .trim()
        .to_owned();
    if predicate.is_empty() {
        state.explore.vm.frontier.why_not.explanation_note = Some(
            "Enter a predicate name (for example: undefeated_belief, open_conflict, or known_entity)."
                .to_owned(),
        );
        state.explore.vm.frontier.why_not.is_computing = false;
        return iced::Task::none();
    }
    let raw_terms: Vec<String> = state
        .explore
        .vm
        .frontier
        .why_not
        .terms_input
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let root = vault.root().to_path_buf();
    let scope = vault.scope().clone();
    state.explore.vm.frontier.why_not.is_computing = true;
    dispatch_explore(state, move || {
        compute_why_not_payload(root, scope, predicate, raw_terms)
    })
}

fn open_glass_citation(state: &mut State, uri: &str) {
    let Some(vault) = state.vault.as_ref() else {
        return;
    };
    let req = match model::explore::GlassCitationRequest::from_uri(
        vault.root(),
        vault.scope().clone(),
        uri,
        model::explore::glass::DEFAULT_CONTEXT_LINES,
    ) {
        Ok(req) => req,
        Err(error) => {
            state.explore.vm.status_banner = Some(error.to_string());
            return;
        }
    };
    match model::explore::resolve_glass_citation(&req) {
        Ok(resolved) => {
            state.explore.vm.glass = Some(GlassCitationOverlay {
                passage_uri: uri.to_owned(),
                document_id: resolved.document_id.to_hex(),
                document_title: resolved.document_title,
                document_path: resolved.document_path.unwrap_or_default(),
                cited_revision: short_hex(&resolved.cited_workspace_revision.to_hex()).to_owned(),
                current_revision: short_hex(&resolved.current_workspace_revision.to_hex())
                    .to_owned(),
                span_label: format!(
                    "L{}-L{}",
                    resolved.cited_line_start, resolved.cited_line_end
                ),
                cited_quote: resolved.cited_quote,
                current_excerpt: resolved.current_excerpt,
                drift_revisions: resolved.drift_revisions,
                diff_lines: resolved
                    .diff_lines
                    .into_iter()
                    .map(|line| GlassDiffLine {
                        kind: match line.kind {
                            model::explore::DiffLineKind::Unchanged => dto::DiffLineKind::Context,
                            model::explore::DiffLineKind::Removed => dto::DiffLineKind::Removed,
                            model::explore::DiffLineKind::Added => dto::DiffLineKind::Added,
                        },
                        old_line: None,
                        new_line: None,
                        text: line.text,
                    })
                    .collect(),
                diff_mode: DiffViewMode::Unified,
                show_diff: resolved.source_drifted,
            });
        }
        Err(error) => {
            state.explore.vm.status_banner = Some(error.to_string());
        }
    }
}

fn open_bridge_spark(
    state: &mut State,
    spark_id: &str,
    record_link_intent: bool,
) -> iced::Task<Message> {
    let Some(spark) = state
        .explore
        .vm
        .frontier
        .sparks
        .iter()
        .find(|s| s.id == spark_id)
        .cloned()
    else {
        return iced::Task::none();
    };
    push_hop(
        &mut state.explore.vm,
        dto::TrailHopKind::Entity,
        spark.right_vault.clone(),
        spark.id.clone(),
        format!(
            "{} ({} ↔ {})",
            spark.label, spark.left_vault, spark.right_vault
        ),
        None,
    );
    state.explore.vm.active_tab = ExploreTab::Resonance;
    state.explore.vm.resonance.query_input = spark.label.clone();
    state.explore.vm.resonance.active_vault_filter = Some(spark.right_vault.clone());
    state.explore.vm.status_banner = Some(if record_link_intent {
        format!(
            "Pinned bridge spark \"{}\" ({} ↔ {}) to Memex trail and filtered peer resonance in {}",
            spark.label, spark.left_vault, spark.right_vault, spark.right_vault
        )
    } else {
        format!(
            "Inspecting bridge spark \"{}\" in peer vault {}",
            spark.label, spark.right_vault
        )
    });
    refresh_resonance(state)
}

fn jump_to_trail_hop(state: &mut State, index: u32) -> iced::Task<Message> {
    let Some(hop) = state
        .explore
        .vm
        .trail
        .hops
        .iter()
        .find(|h| h.index == index)
        .cloned()
    else {
        return iced::Task::none();
    };
    if let Some(uri) = hop.passage_uri.as_deref() {
        open_glass_citation(state, uri);
        return iced::Task::none();
    }
    if let Ok(id) = mneme_core::RecordId::from_hex(&hop.target_id) {
        if state.notes.iter().any(|note| note.document == id) {
            state.context_tab = ContextTab::Links;
            return super::open_note(state, id);
        }
        if let Some(peer) = load_default_atlas()
            .vaults
            .into_iter()
            .find(|entry| entry.name == hop.vault)
            && let Ok(scope) = launch::detect_default_scope(&peer.path, false)
        {
            return switch_vault(state, peer.path, scope, Some(id));
        }
    }
    state.explore.vm.status_banner = Some(format!(
        "Selected trail hop #{}: [{}] {}",
        hop.index.saturating_add(1),
        hop.vault,
        hop.label
    ));
    iced::Task::none()
}

fn generate_living_atlas_note(state: &mut State) -> iced::Task<Message> {
    let Some(vault) = state.vault.as_ref() else {
        state.explore.vm.living_atlas.status_note =
            Some("Open a vault before generating a Living Atlas note.".to_owned());
        return iced::Task::none();
    };
    let scope = vault.scope().clone();
    let title = format!("Living Atlas — {scope}");
    let source = format!(
        "= {title}\n\
:mneme-kind: living-atlas-note\n\
:mneme-scope: {scope}\n\
\n\
Living standing-query atlas for scope `{scope}`.\n\
Every query block below evaluates read-only against the pinned workspace revision.\n\
\n\
== Active Entities\n\
\n\
[mneme-query, relation=entity, limit=50]\n\
\n\
== Active Relations\n\
\n\
[mneme-query, relation=relation, limit=50]\n\
\n\
== Undefeated Beliefs\n\
\n\
[mneme-query, relation=undefeated_belief, limit=50]\n\
----\n\
denied_claim(Subject, Predicate, Value) :- denial(Subject, Predicate, Value, _).\n\
undefeated_belief(Subject, Predicate, Value, Assertion) :- assertion(Subject, Predicate, Value, Assertion), not denied_claim(Subject, Predicate, Value).\n\
----\n\
\n\
== Open Conflicts and Disputes\n\
\n\
[mneme-query, relation=open_conflict, limit=50]\n\
----\n\
open_conflict(Subject, Predicate, Value, Assertion) :- assertion(Subject, Predicate, Value, Assertion), denial(Subject, Predicate, Value, _).\n\
----\n"
    );
    match vault.create_note_from_source(mneme_desktop::notes::creation::AuthoredNote {
        title: &title,
        format: mneme_notes::Format::AsciiDoc,
        source: &source,
    }) {
        Ok(document_id) => {
            state.preview_source = source;
            state.preview_format = Some(mneme_notes::Format::AsciiDoc);
            let refresh = refresh_living_atlas(state);
            state.explore.vm.living_atlas.note_title = title;
            state.explore.vm.living_atlas.status_note = Some(format!(
                "Created Living Atlas note {} — evaluating standing queries.",
                short_hex(&document_id.to_hex()),
            ));
            iced::Task::batch([refresh, super::open_note(state, document_id)])
        }
        Err(error) => {
            state.explore.vm.living_atlas.status_note = Some(error.to_string());
            iced::Task::none()
        }
    }
}

fn crystallize_current_trail(state: &mut State) {
    let Some(vault) = state.vault.as_mut() else {
        return;
    };
    let trail_name = if state.explore.vm.trail.trail_name.trim().is_empty() {
        "session-trail"
    } else {
        state.explore.vm.trail.trail_name.trim()
    };
    let mut trail = match model::explore::MemexTrail::new(trail_name, vault.scope(), "session") {
        Ok(trail) => trail,
        Err(error) => {
            state.explore.vm.trail.status_note = Some(error.to_string());
            return;
        }
    };
    for hop in &state.explore.vm.trail.hops {
        let kind = match hop.kind {
            dto::TrailHopKind::Document => model::explore::TrailHopKind::Document,
            dto::TrailHopKind::Passage => model::explore::TrailHopKind::Passage,
            dto::TrailHopKind::Entity => model::explore::TrailHopKind::Entity,
            dto::TrailHopKind::Assertion => model::explore::TrailHopKind::Assertion,
            dto::TrailHopKind::Counterfactual => model::explore::TrailHopKind::Counterfactual,
            dto::TrailHopKind::Resonance => model::explore::TrailHopKind::Resonance,
        };
        if let Err(error) = trail.record_hop(model::explore::NewTrailHop {
            at: hop.recorded_at.clone(),
            kind,
            vault: hop.vault.clone(),
            target_id: hop.target_id.clone(),
            label: hop.label.clone(),
            passage_uri: hop.passage_uri.clone(),
            note: hop.note.clone(),
        }) {
            state.explore.vm.trail.status_note = Some(error.to_string());
            return;
        }
    }
    let question = state
        .explore
        .vm
        .trail
        .crystallize_question
        .trim()
        .to_owned();
    let question_opt = (!question.is_empty()).then_some(question.as_str());
    match model::explore::crystallize_trail(vault, &trail, question_opt) {
        Ok(result) => {
            let research_hex = result.saved.id;
            state.explore.vm.trail.last_crystallized_id = Some(research_hex.clone());
            state.explore.vm.trail.status_note = Some(format!(
                "Crystallized into research {} ({} passages pinned)",
                short_hex(&research_hex),
                result.attached_passages
            ));
        }
        Err(error) => {
            state.explore.vm.trail.status_note = Some(error.to_string());
        }
    }
}

#[cfg(test)]
mod switcher_tests {
    use super::*;

    #[test]
    fn detect_default_scope_picks_populated_scope_when_user_default_is_empty() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rsi = super::super::parse_scope("project:rsi-lab").expect("scope");
        let vault =
            mneme_desktop::notes::Vault::ensure(dir.path(), "tester", rsi.clone()).expect("vault");
        vault
            .create_note("Hello RSI", mneme_notes::Format::AsciiDoc)
            .expect("save");
        let detected = launch::detect_default_scope(dir.path(), false).expect("detect");
        assert_eq!(detected, rsi);
    }

    #[test]
    fn detect_default_scope_keeps_user_default_when_populated() {
        let dir = tempfile::tempdir().expect("tempdir");
        let default_scope = super::super::parse_scope("user:default").expect("scope");
        let vault =
            mneme_desktop::notes::Vault::ensure(dir.path(), "tester", default_scope.clone())
                .expect("vault");
        vault
            .create_note("Hello Default", mneme_notes::Format::AsciiDoc)
            .expect("save");
        let detected = launch::detect_default_scope(dir.path(), false).expect("detect");
        assert_eq!(detected, default_scope);
    }

    #[test]
    fn escape_closes_vault_switcher_and_glass_overlay() {
        let dir = tempfile::tempdir().expect("tempdir");
        let scope = super::super::parse_scope("user:default").expect("scope");
        let vault = mneme_desktop::notes::Vault::ensure(dir.path(), "tester", scope.clone())
            .expect("vault");
        vault
            .create_note("Seed Note", mneme_notes::Format::AsciiDoc)
            .expect("save");
        let mut state = State::new(launch::Config {
            workspace: dir.path().to_path_buf(),
            scope,
            document: None,
            is_folder: false,
            settings: None,
        });

        let _ = runtime::update(&mut state, Message::ToggleVaultSwitcher);
        assert!(state.explore.switcher_open);
        let _ = runtime::update(&mut state, Message::Escape);
        assert!(!state.explore.switcher_open);
    }

    #[test]
    fn ensure_loaded_does_not_lock_initialized_before_vault_boot() {
        let mut state = State::initial();
        let _ = runtime::update(&mut state, Message::SetContextTab(ContextTab::Explore));
        assert!(!state.explore.initialized);
    }

    #[test]
    fn explore_events_execute_why_not_and_generate_living_atlas() {
        let dir = tempfile::tempdir().expect("tempdir");
        let scope = super::super::parse_scope("user:default").expect("scope");
        let vault = mneme_desktop::notes::Vault::ensure(dir.path(), "tester", scope.clone())
            .expect("vault");
        vault
            .create_note("Seed Note", mneme_notes::Format::AsciiDoc)
            .expect("save");
        let mut state = State::new(launch::Config {
            workspace: dir.path().to_path_buf(),
            scope,
            document: None,
            is_folder: false,
            settings: None,
        });

        let _ = runtime::update(&mut state, Message::SetContextTab(ContextTab::Explore));
        let _ = runtime::update(
            &mut state,
            Message::Explore(ExploreEvent::WhyNotPredicateChanged(
                "known_entity".to_owned(),
            )),
        );
        let _ = runtime::update(
            &mut state,
            Message::Explore(ExploreEvent::WhyNotTermsChanged("e1, Alpha".to_owned())),
        );
        let _ = runtime::update(&mut state, Message::Explore(ExploreEvent::RunWhyNot));
        assert_eq!(state.explore.vm.frontier.why_not.predicate, "known_entity");
        assert!(state.explore.vm.frontier.why_not.explanation_note.is_some());

        let _ = runtime::update(
            &mut state,
            Message::Explore(ExploreEvent::LivingGenerateAtlasNote),
        );
        assert!(
            state.explore.vm.living_atlas.blocks.len() >= 4,
            "generated Living Atlas note must evaluate standing query blocks"
        );
    }

    #[test]
    fn format_timestamp_ns_renders_readable_utc() {
        let ns = 1_796_932_800_i64 * 1_000_000_000;
        assert_eq!(compute::format_timestamp_ns(ns), "2026-12-10 20:00 UTC");
    }
}
