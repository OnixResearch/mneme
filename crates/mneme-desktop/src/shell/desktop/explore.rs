//! Desktop shell bridge connecting `mneme_desktop::model::explore` (all 7
//! headless exploration engines) to `views::explore` (built on upstream `rats`
//! theme-adaptive primitives).

use super::*;
use mneme_desktop::model::explore as model;
use views::explore::dto::{
    BridgeSpark as UiBridgeSpark, CounterfactualImpact, CounterfactualView,
    DiffLineKind as UiDiffLineKind, DiffViewMode, ExploreEvent, ExploreTab, ExploreViewModel,
    FrontierSeverity, GlassCitationOverlay, GlassDiffLine, LivingQueryBlock, LivingQueryStatus,
    ResonanceKind as UiResonanceKind, ResonanceMatch, TensionHotspot as UiTensionHotspot,
    TrailHopItem, TrailHopKind as UiTrailHopKind, UnboundGoldItem, VaultAtlasBadge,
    VaultStatus as UiVaultStatus, WeatherMapView, WeatherRevisionCell,
};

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
    let result = launch::boot(config, launch::WorkspaceChoice::ExplicitPath);
    onboarding::reset_vault_state(state);
    launch::apply_boot(state, result)
}

fn discover_vault_choices(state: &State) -> Vec<VaultChoice> {
    let mut choices = Vec::new();
    let mut seen: std::collections::BTreeSet<(std::path::PathBuf, String)> =
        std::collections::BTreeSet::new();

    // Include every scope in the currently open vault first.
    if let Some(vault) = state.vault.as_ref() {
        let root = vault.root().to_path_buf();
        let name = vault_name(state);
        let scopes = launch::list_workspace_scopes(&root);
        if scopes.is_empty() {
            let scope = vault.scope().clone();
            if seen.insert((root.clone(), scope.to_string())) {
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
                if seen.insert((root.clone(), scope.to_string())) {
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

    // Include every available vault and scope listed in ~/.config/mneme/vaults.json.
    let atlas = load_default_atlas();
    for entry in atlas.vaults {
        let role = entry.role.unwrap_or_else(|| "atlas".to_owned());
        let scopes = launch::list_workspace_scopes(&entry.path);
        for (scope, count) in scopes {
            if seen.insert((entry.path.clone(), scope.to_string())) {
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

pub(super) fn vault_switcher_overlay(state: &State) -> Option<iced::Element<'_, Message>> {
    if !state.explore.switcher_open {
        return None;
    }
    let active_root = state.vault.as_ref().map(|v| v.root().to_path_buf());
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
            let is_active = active_root.as_deref() == Some(choice.root.as_path())
                && active_scope.as_ref() == Some(&choice.scope);
            let mut row = iced::widget::row![
                iced::widget::text(format!("{} · {}", choice.vault_name, choice.scope))
                    .size(mneme_desktop::design::TEXT_SM)
                    .width(iced::Length::Fill),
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
                .padding([6, 10])
                .style(if is_active {
                    mneme_desktop::design::primary_button
                } else {
                    mneme_desktop::design::secondary_button
                })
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

    let card = iced::widget::container(
        iced::widget::column![
            header,
            iced::widget::text(
                "Loaded from ~/.config/mneme/vaults.json and active workspace scopes."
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
    .width(iced::Length::Fixed(520.0))
    .max_height(420.0)
    .style(mneme_desktop::design::card);

    Some(
        iced::widget::container(card)
            .width(iced::Length::Fill)
            .height(iced::Length::Fill)
            .padding(iced::Padding {
                top: 52.0,
                right: 16.0,
                bottom: 16.0,
                left: 16.0,
            })
            .into(),
    )
}

pub(super) fn ensure_loaded(state: &mut State) {
    if !state.explore.initialized {
        state.explore.initialized = true;
        refresh_active_tab(state);
    }
}

pub(super) fn update(state: &mut State, event: ExploreEvent) -> iced::Task<Message> {
    let tab_before = state.explore.vm.active_tab;
    let _ = state.explore.vm.apply_local_event(&event);
    match event {
        ExploreEvent::SelectTab(tab) if tab != tab_before => {
            refresh_active_tab(state);
        }
        ExploreEvent::RefreshActive => {
            refresh_active_tab(state);
        }
        ExploreEvent::CloseExplore => {
            state.context_tab = ContextTab::Links;
        }
        ExploreEvent::ResonanceRunQuery => {
            refresh_resonance(state);
        }
        ExploreEvent::ResonanceJump {
            vault,
            record_id,
            path,
        } => {
            push_hop(
                &mut state.explore.vm,
                UiTrailHopKind::Resonance,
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
        }
        ExploreEvent::AssumeFalse(record_id) => {
            run_assume_false(state, &record_id);
        }
        ExploreEvent::FrontierInspectTension(record_id) => {
            let vname = vault_name(state);
            push_hop(
                &mut state.explore.vm,
                UiTrailHopKind::Assertion,
                vname,
                record_id.clone(),
                format!("claim {}", short_hex(&record_id)),
                None,
            );
            run_assume_false(state, &record_id);
        }
        ExploreEvent::FrontierOpenDocument(record_id)
        | ExploreEvent::FrontierBindUnboundGold(record_id)
        | ExploreEvent::LivingOpenRowTarget(record_id)
        | ExploreEvent::GlassJumpToHead(record_id) => {
            let vname = vault_name(state);
            push_hop(
                &mut state.explore.vm,
                UiTrailHopKind::Document,
                vname,
                record_id.clone(),
                format!("doc {}", short_hex(&record_id)),
                None,
            );
            if let Ok(id) = mneme_core::RecordId::from_hex(&record_id) {
                return super::open_note(state, id);
            }
        }
        ExploreEvent::GlassOpenCitation(uri) => {
            open_glass_citation(state, &uri);
        }
        ExploreEvent::GlassAddToTrail(uri) => {
            let vname = vault_name(state);
            let label = state
                .explore
                .vm
                .glass
                .as_ref()
                .map_or_else(|| "cited passage".to_owned(), |g| g.document_title.clone());
            push_hop(
                &mut state.explore.vm,
                UiTrailHopKind::Passage,
                vname,
                short_hex(&uri).to_owned(),
                label,
                Some(uri),
            );
            state.explore.vm.status_banner = Some("Pinned passage added to Memex trail".to_owned());
        }
        ExploreEvent::TrailRemoveHop(index) => {
            state.explore.vm.trail.hops.retain(|hop| hop.index != index);
        }
        ExploreEvent::TrailClear => {
            state.explore.vm.trail.hops.clear();
            state.explore.vm.trail.active_hop_index = None;
            state.explore.vm.status_banner = Some("Cleared Memex trail".to_owned());
        }
        ExploreEvent::TrailCrystallize => {
            crystallize_current_trail(state);
        }
        ExploreEvent::LivingRefreshQueries => {
            refresh_living_atlas(state);
        }
        _ => {}
    }
    iced::Task::none()
}

fn load_default_atlas() -> model::VaultAtlas {
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from);
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    model::VaultAtlas::default_path(xdg.as_deref(), home.as_deref())
        .and_then(|path| model::VaultAtlas::load_optional(&path).ok())
        .unwrap_or_default()
}

fn active_document_id(state: &State) -> Option<mneme_core::RecordId> {
    state.controller.as_ref().map(|c| c.state().document)
}

fn vault_name(state: &State) -> String {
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

fn short_hex(text: &str) -> &str {
    text.get(..8).unwrap_or(text)
}

fn push_hop(
    vm: &mut ExploreViewModel,
    kind: UiTrailHopKind,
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

fn refresh_active_tab(state: &mut State) {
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
        }
    }
}

fn refresh_resonance(state: &mut State) {
    let Some(vault) = state.vault.as_ref() else {
        state.explore.vm.resonance.status_note =
            Some("Open a vault to scan resonances.".to_owned());
        return;
    };
    let atlas = load_default_atlas();
    let summaries = model::inspect_atlas(&atlas);
    state.explore.vm.resonance.vaults = summaries
        .into_iter()
        .map(|s| VaultAtlasBadge {
            name: s.name,
            role: s.role.unwrap_or_else(|| "peer".to_owned()),
            status: match s.status {
                model::VaultStatusKind::Available => UiVaultStatus::Online,
                model::VaultStatusKind::Unavailable => UiVaultStatus::Unavailable {
                    reason: s
                        .unavailable_reason
                        .unwrap_or_else(|| "unavailable".to_owned()),
                },
            },
            document_count: u64::from(s.document_count),
            entity_count: u64::from(s.entity_count),
        })
        .collect();

    let query = state.explore.vm.resonance.query_input.trim().to_owned();
    let target = if !query.is_empty() {
        state.explore.vm.resonance.target_label = format!("query: {query}");
        model::ResonanceTarget::Query {
            text: query,
            entity_labels: Vec::new(),
            external_ids: Vec::new(),
        }
    } else if let Some(doc_id) = active_document_id(state) {
        state.explore.vm.resonance.target_label = format!("note {}", short_hex(&doc_id.to_hex()));
        model::ResonanceTarget::Document {
            root: vault.root().to_path_buf(),
            scope: vault.scope().clone(),
            document: doc_id,
        }
    } else {
        state.explore.vm.resonance.status_note =
            Some("Enter a query or open a note to discover cross-vault resonances.".to_owned());
        return;
    };

    let req = model::ResonanceRequest {
        target,
        atlas,
        scope_filter: None,
        limit: 12,
        exclude_vault_name: Some(vault_name(state)),
    };
    match model::query_resonance(&req) {
        Ok(report) => {
            state.explore.vm.resonance.matches = report
                .hits
                .into_iter()
                .map(|hit| ResonanceMatch {
                    vault: hit.vault,
                    scope: hit.scope.to_string(),
                    kind: match hit.kind {
                        model::ResonanceKind::Document => UiResonanceKind::Document,
                        model::ResonanceKind::Entity => UiResonanceKind::Entity,
                    },
                    record_id: hit.record_id.to_hex(),
                    path: hit.path.unwrap_or_default(),
                    title: hit.title,
                    score_percent: u8::try_from((hit.score_milli / 10).min(100)).unwrap_or(100),
                    reasons: hit.reasons,
                    shared_entities: hit.shared_entities,
                    snippet: hit.snippet,
                })
                .collect();
            state.explore.vm.resonance.status_note =
                Some(format!("Scanned {} peer vaults", report.vaults_scanned));
        }
        Err(error) => {
            state.explore.vm.resonance.status_note = Some(error.to_string());
        }
    }
}

fn refresh_frontier(state: &mut State) {
    let Some(vault) = state.vault.as_ref() else {
        return;
    };
    let atlas = load_default_atlas();
    let req = model::FrontierRequest {
        root: vault.root().to_path_buf(),
        scope: vault.scope().clone(),
        atlas: (!atlas.vaults.is_empty()).then_some(atlas),
        at: None,
        limit_per_lens: 12,
    };
    state.explore.vm.frontier.vault_label = vault_name(state);
    state.explore.vm.frontier.scope_label = vault.scope().to_string();
    match model::compute_frontier(&req) {
        Ok(report) => {
            state.explore.vm.frontier.revision_label =
                short_hex(&report.revision.to_hex()).to_owned();
            state.explore.vm.frontier.tensions = report
                .tension_hotspots
                .into_iter()
                .map(|t| UiTensionHotspot {
                    record_id: t.record_id.to_hex(),
                    label: format!("{} = {}", t.predicate, t.value),
                    kind: t.lifecycle,
                    severity: match t.severity {
                        model::TensionSeverity::High => FrontierSeverity::Critical,
                        model::TensionSeverity::Medium => FrontierSeverity::Elevated,
                        model::TensionSeverity::Low => FrontierSeverity::Opportunity,
                    },
                    independent_roots: t.corroboration_roots,
                    conflict_count: t.defeater_count,
                    detail: t.reasons.join(" · "),
                    can_assume_false: true,
                })
                .collect();
            state.explore.vm.frontier.sparks = report
                .near_bridge_sparks
                .into_iter()
                .enumerate()
                .map(|(idx, s)| UiBridgeSpark {
                    id: format!("spark-{idx}"),
                    label: s.label,
                    left_vault: vault_name(state),
                    left_scope: s.local_scope.to_string(),
                    right_vault: s.peer_vault,
                    right_scope: s.peer_scope.to_string(),
                    shared_terms: vec![s.reason],
                    confidence_percent: u8::try_from((s.spark_score / 10).min(100)).unwrap_or(100),
                    severity: FrontierSeverity::Opportunity,
                })
                .collect();
            state.explore.vm.frontier.unbound_gold = report
                .unbound_gold
                .into_iter()
                .map(|u| UnboundGoldItem {
                    record_id: u.document_id.to_hex(),
                    title: u.title,
                    path: u.path.unwrap_or_default(),
                    word_count: u.term_count,
                    candidate_entities: u32::try_from(u.top_terms.len()).unwrap_or(u32::MAX),
                    detail: u.top_terms.join(", "),
                })
                .collect();
            state.explore.vm.frontier.status_note = None;
        }
        Err(error) => {
            state.explore.vm.frontier.status_note = Some(error.to_string());
        }
    }
}

fn run_assume_false(state: &mut State, record_hex: &str) {
    let Some(vault) = state.vault.as_ref() else {
        return;
    };
    let Ok(target) = mneme_core::RecordId::from_hex(record_hex) else {
        return;
    };
    let req = model::AssumeFalseRequest {
        root: vault.root().to_path_buf(),
        scope: vault.scope().clone(),
        target,
        max_ancestry_nodes: Some(256),
        max_items: 32,
    };
    match model::assume_false(&req) {
        Ok(report) => {
            state.explore.vm.frontier.counterfactual = Some(CounterfactualView {
                target_id: report.target.record_id.to_hex(),
                target_label: format!("{} = {}", report.target.predicate, report.target.value),
                target_status: report.target.lifecycle,
                collapsed: report
                    .collapsed_assertions
                    .into_iter()
                    .map(|a| CounterfactualImpact {
                        record_id: a.record_id.to_hex(),
                        label: format!("{} = {}", a.predicate, a.value),
                        kind: "assertion".to_owned(),
                        alternative_roots: 0,
                        reason: a.reason,
                    })
                    .collect(),
                surviving: report
                    .surviving_with_alt_support
                    .into_iter()
                    .map(|s| {
                        let roots = u32::try_from(s.surviving_roots.len()).unwrap_or(u32::MAX);
                        CounterfactualImpact {
                            record_id: s.record_id.to_hex(),
                            label: format!("{} = {}", s.predicate, s.value),
                            kind: "assertion".to_owned(),
                            alternative_roots: roots,
                            reason: format!("{roots} alternative support roots remain"),
                        }
                    })
                    .collect(),
                affected_decisions: report
                    .affected_decisions
                    .into_iter()
                    .map(|d| CounterfactualImpact {
                        record_id: d.record_id.to_hex(),
                        label: format!("{} ({})", d.kind, d.outcome),
                        kind: "decision".to_owned(),
                        alternative_roots: 0,
                        reason: d.rationale,
                    })
                    .collect(),
                contraction_summary: format!(
                    "Hansson kernel contraction: {} incised, {} derivations invalidated",
                    report.kernel_plan.incised_premises.len(),
                    report.kernel_plan.invalidated_derivations.len()
                ),
                is_computing: false,
            });
        }
        Err(error) => {
            state.explore.vm.frontier.status_note = Some(error.to_string());
        }
    }
}

fn refresh_living_atlas(state: &mut State) {
    let Some(vault) = state.vault.as_ref() else {
        return;
    };
    let source = state.preview_source.clone();
    let format = state
        .preview_format
        .unwrap_or(mneme_notes::Format::AsciiDoc);
    state.explore.vm.living_atlas.scope_label = vault.scope().to_string();
    state.explore.vm.living_atlas.note_title = active_document_id(state)
        .and_then(|id| state.notes.iter().find(|n| n.document == id))
        .map_or_else(|| "Current note".to_owned(), |n| n.title.clone());
    match model::evaluate_living_preview(vault.root(), vault.scope(), format, &source) {
        Ok(preview) => {
            state.explore.vm.living_atlas.revision_label = preview
                .queries
                .iter()
                .find_map(|q| q.revision.map(|r| short_hex(&r.to_hex()).to_owned()))
                .unwrap_or_else(|| "head".to_owned());
            state.explore.vm.living_atlas.blocks = preview
                .queries
                .into_iter()
                .enumerate()
                .map(|(idx, q)| {
                    let rev_label = q
                        .revision
                        .map_or_else(|| "head".to_owned(), |r| short_hex(&r.to_hex()).to_owned());
                    LivingQueryBlock {
                        id: format!("q-{idx}"),
                        title: q.relation.clone(),
                        query_source: q.bundle.unwrap_or_default(),
                        columns: q.columns,
                        rows: q.sample_rows,
                        total_rows: q.row_count,
                        status: match q.status {
                            model::StandingQueryStatus::Ok
                            | model::StandingQueryStatus::Empty
                            | model::StandingQueryStatus::Truncated => LivingQueryStatus::Live,
                            model::StandingQueryStatus::Pending => {
                                LivingQueryStatus::Stale { behind_revs: 0 }
                            }
                            model::StandingQueryStatus::Failed => LivingQueryStatus::Error {
                                message: q.diagnostic.unwrap_or_else(|| "query failed".to_owned()),
                            },
                        },
                        evaluated_at_revision: rev_label,
                        truncated: q.truncated,
                    }
                })
                .collect();
            state.explore.vm.living_atlas.status_note = None;
        }
        Err(error) => {
            state.explore.vm.living_atlas.status_note = Some(error.to_string());
        }
    }
}

fn refresh_weather(state: &mut State) {
    let Some(vault) = state.vault.as_ref() else {
        return;
    };
    let req = model::WeatherRequest {
        root: vault.root().to_path_buf(),
        scope: vault.scope().clone(),
        from_sequence: None,
        to_sequence: None,
        max_steps: 48,
    };
    match model::compute_weather_map(&req) {
        Ok(map) => {
            let cells = map
                .steps
                .into_iter()
                .map(|step| {
                    let mut highlights: Vec<String> = step
                        .triggering_documents
                        .into_iter()
                        .take(3)
                        .map(|d| d.title)
                        .collect();
                    if highlights.is_empty() && !step.ignited.is_empty() {
                        highlights.push(format!("{} ignited", step.ignited.len()));
                    }
                    WeatherRevisionCell {
                        sequence: step.sequence,
                        revision_short: short_hex(&step.revision.to_hex()).to_owned(),
                        committed_at: step.committed_at_ns.to_string(),
                        actor: step.actor,
                        active_assertions: step.active_assertions,
                        ignited: u32::try_from(step.ignited.len()).unwrap_or(u32::MAX),
                        accepted: u32::try_from(step.promoted.len()).unwrap_or(u32::MAX),
                        disputed: u32::try_from(step.disputed.len()).unwrap_or(u32::MAX),
                        retracted: u32::try_from(step.retracted.len()).unwrap_or(u32::MAX),
                        conflict_count: step.conflict_count,
                        highlights,
                    }
                })
                .collect();
            state.explore.vm.weather = WeatherMapView::from_cells(vault.scope().to_string(), cells);
        }
        Err(error) => {
            state.explore.vm.status_banner = Some(error.to_string());
        }
    }
}

fn open_glass_citation(state: &mut State, uri: &str) {
    let Some(vault) = state.vault.as_ref() else {
        return;
    };
    let req = match model::GlassCitationRequest::from_uri(
        vault.root(),
        vault.scope().clone(),
        uri,
        model::glass::DEFAULT_CONTEXT_LINES,
    ) {
        Ok(req) => req,
        Err(error) => {
            state.explore.vm.status_banner = Some(error.to_string());
            return;
        }
    };
    match model::resolve_glass_citation(&req) {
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
                            model::DiffLineKind::Unchanged => UiDiffLineKind::Context,
                            model::DiffLineKind::Removed => UiDiffLineKind::Removed,
                            model::DiffLineKind::Added => UiDiffLineKind::Added,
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

fn crystallize_current_trail(state: &mut State) {
    let Some(vault) = state.vault.as_mut() else {
        return;
    };
    let trail_name = if state.explore.vm.trail.trail_name.trim().is_empty() {
        "session-trail"
    } else {
        state.explore.vm.trail.trail_name.trim()
    };
    let mut trail = match model::MemexTrail::new(trail_name, vault.scope(), "session") {
        Ok(trail) => trail,
        Err(error) => {
            state.explore.vm.trail.status_note = Some(error.to_string());
            return;
        }
    };
    for hop in &state.explore.vm.trail.hops {
        let kind = match hop.kind {
            UiTrailHopKind::Document => model::TrailHopKind::Document,
            UiTrailHopKind::Passage => model::TrailHopKind::Passage,
            UiTrailHopKind::Entity => model::TrailHopKind::Entity,
            UiTrailHopKind::Assertion => model::TrailHopKind::Assertion,
            UiTrailHopKind::Counterfactual => model::TrailHopKind::Counterfactual,
            UiTrailHopKind::Resonance => model::TrailHopKind::Resonance,
        };
        if let Err(error) = trail.record_hop(model::NewTrailHop {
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
    match model::crystallize_trail(vault, &trail, question_opt) {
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
}
