//! Accessibility tree projection for research, graph, context panes, and dialogs.

use super::*;

pub(super) fn project_research_main(builder: &mut TreeBuilder, root: NodeId, state: &State) {
    let summary = state.research.summary();
    let main = builder.add_child(
        root,
        "mneme.main",
        Role::Main,
        "Research workspace",
        NodeSpec {
            state: NodeState {
                is_busy: summary.is_busy,
                ..NodeState::default()
            },
            ..NodeSpec::landmark()
        },
    );
    builder.add_child(
        main,
        "mneme.research.heading",
        Role::Heading,
        "Research",
        NodeSpec::heading(1),
    );
    builder.add_child(
        main,
        FocusControl::ResearchClose.semantic_key(),
        Role::Button,
        "Close research",
        NodeSpec::button(),
    );
    builder.add_child(
        main,
        FocusControl::ResearchReload.semantic_key(),
        Role::Button,
        "Reload research",
        NodeSpec::button(),
    );
    builder.add_child(
        main,
        FocusControl::ResearchFilter.semantic_key(),
        Role::TextInput,
        "Filter research results",
        NodeSpec::text_input(summary.result_query),
    );
    builder.add_child(
        main,
        FocusControl::ResearchNew.semantic_key(),
        Role::Button,
        "New research entry",
        NodeSpec::button(),
    );
    builder.add_child(
        main,
        FocusControl::ResearchEdit.semantic_key(),
        Role::Button,
        "Edit research entry",
        NodeSpec::button(),
    );
    if summary.is_editing {
        builder.add_child(
            main,
            FocusControl::ResearchSave.semantic_key(),
            Role::Button,
            "Save research entry",
            NodeSpec {
                state: NodeState {
                    is_focusable: true,
                    is_dirty: summary.is_dirty,
                    ..NodeState::default()
                },
                actions: vec![NodeAction::Focus, NodeAction::Click],
                ..NodeSpec::default()
            },
        );
    }
    let results = builder.add_child(
        main,
        "mneme.research.results",
        Role::List,
        "Research results",
        NodeSpec::default(),
    );
    for (index, item) in summary
        .items
        .into_iter()
        .take(MAX_CONTEXT_LIST_ITEMS)
        .enumerate()
    {
        builder.add_child(
            results,
            format!("mneme.research.item.{index}"),
            Role::ListItem,
            non_empty(&item.title, "Research record").to_owned(),
            NodeSpec {
                state: NodeState {
                    is_selected: Some(item.is_selected),
                    ..NodeState::default()
                },
                ..NodeSpec::default()
            },
        );
    }
}

pub(super) fn project_graph_main(
    builder: &mut TreeBuilder,
    root: NodeId,
    state: &State,
    scope: navigation::GraphScope,
) {
    let title = if scope == navigation::GraphScope::Cluster {
        "Graph and clusters"
    } else {
        "Link graph"
    };
    let main = builder.add_child(root, "mneme.main", Role::Main, title, NodeSpec::landmark());
    builder.add_child(
        main,
        "mneme.graph.heading",
        Role::Heading,
        title,
        NodeSpec::heading(1),
    );
    let scopes = builder.add_child(
        main,
        "mneme.graph.scopes",
        Role::TabList,
        "Graph scope",
        NodeSpec::default(),
    );
    let current = GraphScopeKey::from_internal(scope);
    for choice in GraphScopeKey::ALL {
        builder.add_child(
            scopes,
            FocusControl::GraphScopeTab(choice).semantic_key(),
            Role::Tab,
            choice.label(),
            NodeSpec::tab(choice == current),
        );
    }
    builder.add_child(
        main,
        FocusControl::GraphBackToNotes.semantic_key(),
        Role::Button,
        "Back to notes",
        NodeSpec::button(),
    );
    if scope == navigation::GraphScope::Cluster {
        builder.add_child(
            main,
            FocusControl::ClusterFilter.semantic_key(),
            Role::TextInput,
            "Filter cluster graph",
            NodeSpec::text_input(state.cluster.query.filter_text.clone()),
        );
        let toggle_label = if state.cluster.query.show_coverage_overlay {
            "Coverage: On"
        } else {
            "Coverage overlay"
        };
        builder.add_child(
            main,
            FocusControl::ClusterCoverageToggle.semantic_key(),
            Role::Button,
            toggle_label,
            NodeSpec {
                state: NodeState {
                    is_focusable: true,
                    is_selected: Some(state.cluster.query.show_coverage_overlay),
                    ..NodeState::default()
                },
                actions: vec![NodeAction::Focus, NodeAction::Click],
                ..NodeSpec::default()
            },
        );
        if let Some(summary) = state
            .cluster
            .graph
            .as_ref()
            .and_then(|graph| graph.coverage_overlay.as_ref())
        {
            let region = builder.add_child(
                main,
                "mneme.cluster.coverage",
                Role::Region,
                "Dual-Graph coverage overlay",
                NodeSpec::landmark(),
            );
            builder.add_child(
                region,
                "mneme.cluster.coverage.summary",
                Role::Label,
                summary.summary_line(),
                NodeSpec {
                    description: Some(format!(
                        "{} proven goals · {} unproven goals · {}",
                        summary.proven_goals,
                        summary.unproven_goals,
                        if summary.is_complete {
                            "complete"
                        } else {
                            "partial"
                        }
                    )),
                    ..NodeSpec::default()
                },
            );
        }
    }
}

pub(super) fn project_epistemics_main(builder: &mut TreeBuilder, root: NodeId, state: &State) {
    let main = builder.add_child(
        root,
        "mneme.main",
        Role::Main,
        "Epistemics time-travel explorer",
        NodeSpec::landmark(),
    );
    builder.add_child(
        main,
        "mneme.epistemics.heading",
        Role::Heading,
        "Epistemics time-travel explorer",
        NodeSpec::heading(1),
    );
    for (control, label) in [
        (FocusControl::EpistemicsEarlier, "Earlier timeline stop"),
        (FocusControl::EpistemicsLater, "Later timeline stop"),
        (FocusControl::EpistemicsLive, "Jump to live timeline"),
        (
            FocusControl::EpistemicsTogglePreview,
            "Toggle blast-radius preview",
        ),
        (FocusControl::EpistemicsClose, "Close epistemics"),
    ] {
        builder.add_child(
            main,
            control.semantic_key(),
            Role::Button,
            label,
            NodeSpec::button(),
        );
    }
    let command_count = views::epistemics::palette(state).len();
    builder.add_child(
        main,
        "mneme.epistemics.summary",
        Role::Label,
        format!("Epistemics controls available: {command_count}"),
        NodeSpec::default(),
    );
}

pub(super) fn project_sync_main(builder: &mut TreeBuilder, root: NodeId, state: &State) {
    let main = builder.add_child(
        root,
        "mneme.main",
        Role::Main,
        "P2P Sync and Pairing",
        NodeSpec::landmark(),
    );
    builder.add_child(
        main,
        "mneme.sync.heading",
        Role::Heading,
        "P2P Sync & Pairing",
        NodeSpec::heading(1),
    );
    for (control, label) in [
        (FocusControl::SyncRefresh, "Refresh P2P sync status"),
        (
            FocusControl::SyncCheckConflicts,
            "Check three-way merge conflicts",
        ),
        (FocusControl::SyncClose, "Close P2P sync panel"),
    ] {
        builder.add_child(
            main,
            control.semantic_key(),
            Role::Button,
            label,
            NodeSpec::button(),
        );
    }
    let summary = views::sync::status_summary(state);
    if summary.is_some() {
        builder.add_child(
            main,
            FocusControl::SyncExportTicket.semantic_key(),
            Role::Button,
            "Export pairing ticket",
            NodeSpec::button(),
        );
        builder.add_child(
            main,
            FocusControl::SyncTicketInput.semantic_key(),
            Role::TextInput,
            "Pairing ticket input",
            NodeSpec::text_input(state.sync_panel.import_ticket_input.clone()),
        );
        builder.add_child(
            main,
            FocusControl::SyncLabelInput.semantic_key(),
            Role::TextInput,
            "Peer label",
            NodeSpec::text_input(state.sync_panel.import_label_input.clone()),
        );
        builder.add_child(
            main,
            FocusControl::SyncEnrollPeer.semantic_key(),
            Role::Button,
            "Enroll peer from ticket",
            NodeSpec::button(),
        );
    }

    let status_region = builder.add_child(
        main,
        "mneme.sync.status",
        Role::Region,
        "P2P sync status and forget-barrier summary",
        NodeSpec::landmark(),
    );
    let summary_text = match summary {
        Some(summary) => format!(
            "Peers: {} enrolled ({} active, {} revoked) · erasure generation {} · pending three-way conflicts {}",
            summary.enrolled_peers,
            summary.active_peers,
            summary.revoked_peers,
            summary.current_erasure_generation,
            summary.pending_three_way_conflicts,
        ),
        None => "No workspace P2P sync state loaded".to_owned(),
    };
    builder.add_child(
        status_region,
        "mneme.sync.status.summary",
        Role::Label,
        summary_text,
        NodeSpec::default(),
    );

    let peers_list = builder.add_child(
        main,
        "mneme.sync.peers",
        Role::List,
        "Enrolled P2P peers",
        NodeSpec::default(),
    );
    if let Some(p2p) = state.sync_panel.state.as_ref() {
        for (index, peer) in p2p.peers.iter().take(MAX_CONTEXT_LIST_ITEMS).enumerate() {
            let status = if peer.revoked { "revoked" } else { "active" };
            let label = format!(
                "{} ({}, {})",
                non_empty(&peer.label, "Paired peer"),
                peer.authority.label(),
                status,
            );
            builder.add_child(
                peers_list,
                format!("mneme.sync.peer.{index}"),
                Role::ListItem,
                label,
                NodeSpec::default(),
            );
        }
    }
}

pub(super) fn project_engine_main(builder: &mut TreeBuilder, root: NodeId, state: &State) {
    let main = builder.add_child(
        root,
        "mneme.main",
        Role::Main,
        "Memory and engine workspace",
        NodeSpec::landmark(),
    );
    builder.add_child(
        main,
        "mneme.engine.heading",
        Role::Heading,
        "Memory & Engine",
        NodeSpec::heading(1),
    );
    let table = builder.add_child(
        main,
        "mneme.engine.table",
        Role::Region,
        "Entity table",
        NodeSpec::landmark(),
    );
    builder.add_child(
        table,
        FocusControl::EngineTableFilter.semantic_key(),
        Role::TextInput,
        "Table filter",
        NodeSpec::text_input(state.table_filter.clone()),
    );
    if state.graph.is_some() {
        let graph = builder.add_child(
            main,
            "mneme.engine.graph",
            Role::Region,
            "Entity relation graph",
            NodeSpec::landmark(),
        );
        builder.add_child(
            graph,
            FocusControl::EngineGraphFilter.semantic_key(),
            Role::TextInput,
            "Graph filter",
            NodeSpec::text_input(state.graph_filter.clone()),
        );
    }
    let recall = builder.add_child(
        main,
        "mneme.engine.recall",
        Role::Region,
        "Memory recall",
        NodeSpec::landmark(),
    );
    builder.add_child(
        recall,
        FocusControl::EngineRecallQuery.semantic_key(),
        Role::TextInput,
        "Recall query",
        NodeSpec::text_input(state.recall_query.clone()),
    );
    builder.add_child(
        recall,
        FocusControl::EngineRunRecall.semantic_key(),
        Role::Button,
        "Run recall",
        NodeSpec::button(),
    );
    if state.recall.is_running() {
        builder.add_child(
            recall,
            FocusControl::EngineCancelRecall.semantic_key(),
            Role::Button,
            "Cancel recall",
            NodeSpec::button(),
        );
    }
}

pub(super) fn project_context(builder: &mut TreeBuilder, root: NodeId, state: &State) {
    let context = builder.add_child(
        root,
        "mneme.context",
        Role::Complementary,
        "Context inspector",
        NodeSpec::landmark(),
    );
    let tabs = builder.add_child(
        context,
        "mneme.context.tabs",
        Role::TabList,
        "Context tabs",
        NodeSpec::default(),
    );
    let current = ContextTabKey::from_internal(state.context_tab);
    for tab in ContextTabKey::ALL {
        builder.add_child(
            tabs,
            FocusControl::ContextTabControl(tab).semantic_key(),
            Role::Tab,
            tab.label(),
            NodeSpec::tab(tab == current),
        );
    }
    let panel = builder.add_child(
        context,
        format!("mneme.context.panel.{}", current.key_slug()),
        Role::Region,
        format!("{} panel", current.label()),
        NodeSpec::landmark(),
    );
    match state.context_tab {
        ContextTab::Links => project_links_panel(builder, panel, state),
        ContextTab::Outline => project_outline_panel(builder, panel, state),
        ContextTab::Properties => project_properties_panel(builder, panel, state),
        ContextTab::Engine => {
            builder.add_child(
                panel,
                "mneme.context.engine.hint",
                Role::Label,
                "Memory tables, relation graph, recall, and checkpoints are shown in the main pane",
                NodeSpec::default(),
            );
        }
        ContextTab::Assistant => project_assistant_panel(builder, panel, state),
        ContextTab::History => project_history_panel(builder, panel, state),
        ContextTab::Comments => project_comments_panel(builder, panel, state),
        ContextTab::Media => project_media_panel(builder, panel, state),
        ContextTab::Direction => project_direction_panel(builder, panel, state),
        ContextTab::Explore => {
            builder.add_child(
                panel,
                "mneme.context.explore.summary",
                Role::Label,
                format!(
                    "Explore {}: {} resonances, {} tensions, {} trail hops",
                    state.explore.vm.active_tab.label(),
                    state.explore.vm.resonance.matches.len(),
                    state.explore.vm.frontier.tensions.len(),
                    state.explore.vm.trail.hops.len(),
                ),
                NodeSpec::default(),
            );
        }
    }
}

pub(super) fn project_links_panel(builder: &mut TreeBuilder, panel: NodeId, state: &State) {
    let Some(links) = state.links.as_ref() else {
        builder.add_child(
            panel,
            "mneme.links.empty",
            Role::Label,
            "No note links loaded",
            NodeSpec::default(),
        );
        return;
    };
    let list = builder.add_child(
        panel,
        "mneme.links.outgoing",
        Role::List,
        "Outgoing links",
        NodeSpec::default(),
    );
    for (index, link) in links
        .outgoing
        .iter()
        .take(MAX_CONTEXT_LIST_ITEMS)
        .enumerate()
    {
        builder.add_child(
            list,
            format!("mneme.links.out.{index}"),
            Role::Link,
            non_empty(&link.target, "Link").to_owned(),
            NodeSpec {
                state: NodeState {
                    is_focusable: true,
                    ..NodeState::default()
                },
                actions: vec![NodeAction::Focus, NodeAction::Click],
                ..NodeSpec::default()
            },
        );
    }
}

pub(super) fn project_outline_panel(builder: &mut TreeBuilder, panel: NodeId, state: &State) {
    let list = builder.add_child(
        panel,
        "mneme.outline.headings",
        Role::List,
        "Document outline",
        NodeSpec::default(),
    );
    for (index, heading) in state
        .headings
        .iter()
        .take(MAX_CONTEXT_LIST_ITEMS)
        .enumerate()
    {
        builder.add_child(
            list,
            format!("mneme.outline.item.{index}"),
            Role::ListItem,
            non_empty(&heading.text, "Heading").to_owned(),
            NodeSpec::default(),
        );
    }
}

pub(super) fn project_properties_panel(builder: &mut TreeBuilder, panel: NodeId, state: &State) {
    let has_note = state
        .controller
        .as_ref()
        .is_some_and(|controller| controller.state().unavailable.is_none());
    if !has_note {
        builder.add_child(
            panel,
            "mneme.properties.empty",
            Role::Label,
            "Open a note to inspect properties",
            NodeSpec::default(),
        );
        return;
    }
    builder.add_child(
        panel,
        FocusControl::PropertyName.semantic_key(),
        Role::TextInput,
        "Property name",
        NodeSpec::text_input(state.property_name.clone()),
    );
    if !state.property_read_only {
        builder.add_child(
            panel,
            FocusControl::PropertyValue.semantic_key(),
            Role::TextInput,
            "Property value",
            NodeSpec::text_input(state.property_value.clone()),
        );
        builder.add_child(
            panel,
            FocusControl::CommitProperty.semantic_key(),
            Role::Button,
            "Commit property",
            NodeSpec::button(),
        );
    }
}

pub(super) fn project_assistant_panel(builder: &mut TreeBuilder, panel: NodeId, state: &State) {
    builder.add_child(
        panel,
        FocusControl::AssistantQuery.semantic_key(),
        Role::TextInput,
        "Assistant question",
        NodeSpec::text_input(state.assistant.query.clone()),
    );
    builder.add_child(
        panel,
        FocusControl::AssistantAsk.semantic_key(),
        Role::Button,
        "Ask assistant",
        NodeSpec::button(),
    );
    builder.add_child(
        panel,
        FocusControl::AssistantSummarize.semantic_key(),
        Role::Button,
        "Summarize note",
        NodeSpec::button(),
    );
    builder.add_child(
        panel,
        FocusControl::AssistantDraftSelection.semantic_key(),
        Role::Button,
        "Draft selection",
        NodeSpec::button(),
    );
    if state.assistant.is_running() {
        builder.add_child(
            panel,
            FocusControl::AssistantCancel.semantic_key(),
            Role::Button,
            "Cancel assistant",
            NodeSpec::button(),
        );
    }
}

pub(super) fn project_history_panel(builder: &mut TreeBuilder, panel: NodeId, state: &State) {
    builder.add_child(
        panel,
        FocusControl::HistoryOlder.semantic_key(),
        Role::Button,
        "Older revisions",
        NodeSpec::button(),
    );
    builder.add_child(
        panel,
        FocusControl::HistoryNewer.semantic_key(),
        Role::Button,
        "Newer revisions",
        NodeSpec::button(),
    );
    builder.add_child(
        panel,
        FocusControl::HistoryReload.semantic_key(),
        Role::Button,
        "Reload history",
        NodeSpec::button(),
    );
    let list = builder.add_child(
        panel,
        "mneme.history.revisions",
        Role::List,
        "Revision history",
        NodeSpec::default(),
    );
    if let Some(page) = state.history_pages.get(state.history_page_index) {
        for (index, entry) in page.entries.iter().take(MAX_CONTEXT_LIST_ITEMS).enumerate() {
            builder.add_child(
                list,
                format!("mneme.history.entry.{index}"),
                Role::ListItem,
                format!("Revision sequence {}", entry.sequence),
                NodeSpec::default(),
            );
        }
    }
}

pub(super) fn project_comments_panel(builder: &mut TreeBuilder, panel: NodeId, state: &State) {
    let count = state
        .comments
        .as_ref()
        .map_or(0, |discussion| discussion.threads.len());
    builder.add_child(
        panel,
        "mneme.comments.summary",
        Role::Label,
        format!("Comment threads: {count}"),
        NodeSpec::default(),
    );
}

pub(super) fn project_media_panel(builder: &mut TreeBuilder, panel: NodeId, state: &State) {
    for (control, label) in [
        (
            FocusControl::MediaPrevPassage,
            "Previous recognized passage",
        ),
        (FocusControl::MediaNextPassage, "Next recognized passage"),
        (FocusControl::MediaTogglePlay, "Play or stop passage"),
        (FocusControl::MediaEditPassage, "Correct passage"),
    ] {
        builder.add_child(
            panel,
            control.semantic_key(),
            Role::Button,
            label,
            NodeSpec::button(),
        );
    }
    let captures = builder.add_child(
        panel,
        "mneme.media.captures",
        Role::List,
        "Media and voice captures",
        NodeSpec::default(),
    );
    if let Some(review) = state.media.review.as_ref() {
        for (index, item) in review.media.iter().take(MAX_CONTEXT_LIST_ITEMS).enumerate() {
            let label = item
                .media_type
                .as_deref()
                .map(|media_type| format!("{:?} ({media_type})", item.kind))
                .unwrap_or_else(|| format!("{:?} capture", item.kind));
            builder.add_child(
                captures,
                format!("mneme.media.item.{index}"),
                Role::ListItem,
                label,
                NodeSpec::default(),
            );
        }
    }
    let voice_status = if state.voice.recording.is_some() {
        "Voice capture recording in progress".to_owned()
    } else if !state.voice.transcriptions.is_empty() {
        format!(
            "Voice transcriptions active: {}",
            state.voice.transcriptions.len()
        )
    } else {
        "Voice capture ready".to_owned()
    };
    builder.add_child(
        panel,
        "mneme.media.voice-status",
        Role::Label,
        voice_status,
        NodeSpec::default(),
    );
}

pub(super) fn project_direction_panel(builder: &mut TreeBuilder, panel: NodeId, state: &State) {
    let summary = state.direction.summary();
    let mode_tabs = builder.add_child(
        panel,
        "mneme.direction.modes",
        Role::TabList,
        "Direction mode",
        NodeSpec::default(),
    );
    let current = DirectionModeKey::from_internal(summary.mode);
    for mode in DirectionModeKey::ALL {
        builder.add_child(
            mode_tabs,
            FocusControl::DirectionModeTab(mode).semantic_key(),
            Role::Tab,
            mode.label(),
            NodeSpec::tab(mode == current),
        );
    }
    for (control, label) in [
        (FocusControl::DirectionList, "List directions"),
        (FocusControl::DirectionNew, "New direction"),
        (FocusControl::DirectionInspect, "Inspect handoff"),
        (FocusControl::DirectionHistory, "Direction history"),
        (FocusControl::DirectionSave, "Save direction"),
        (FocusControl::DirectionDiscard, "Discard direction draft"),
    ] {
        builder.add_child(
            panel,
            control.semantic_key(),
            Role::Button,
            label,
            NodeSpec::button(),
        );
    }
    let heading_text = if summary.id.trim().is_empty() {
        "Direction workspace".to_owned()
    } else {
        format!("Direction {}", summary.id)
    };
    builder.add_child(
        panel,
        "mneme.direction.summary",
        Role::Label,
        heading_text,
        NodeSpec {
            state: NodeState {
                is_dirty: summary.is_dirty,
                is_busy: summary.is_busy,
                ..NodeState::default()
            },
            ..NodeSpec::default()
        },
    );
}

pub(super) fn project_picker_dialog(
    builder: &mut TreeBuilder,
    root: NodeId,
    state: &State,
    picker: &navigation::Picker,
) {
    let dialog_name = match picker.kind {
        navigation::PickerKind::Switcher => "Quick switcher",
        navigation::PickerKind::Palette => "Command palette",
        navigation::PickerKind::TemplateForNew => "New note from template",
        navigation::PickerKind::TemplateForInsert => "Insert template",
        navigation::PickerKind::TemplateTitle => "Template title",
        navigation::PickerKind::DailyFolder => "Daily notes folder",
        navigation::PickerKind::DailyDateFormat => "Daily notes date format",
    };
    let dialog = builder.add_child(
        root,
        "mneme.dialog.picker",
        Role::Dialog,
        dialog_name,
        NodeSpec {
            state: NodeState {
                is_modal: true,
                ..NodeState::default()
            },
            ..NodeSpec::default()
        },
    );
    builder.add_child(
        dialog,
        FocusControl::PickerQuery.semantic_key(),
        Role::TextInput,
        navigation::picker_placeholder(picker.kind),
        NodeSpec::text_input(picker.query.clone()),
    );
    let results = builder.add_child(
        dialog,
        "mneme.picker.results",
        Role::List,
        format!("{dialog_name} results"),
        NodeSpec::default(),
    );
    let rows = navigation::picker_rows(state, picker);
    for (index, (label, detail, _)) in rows.into_iter().enumerate() {
        let Ok(row_index) = u32::try_from(index) else {
            break;
        };
        builder.add_child(
            results,
            FocusControl::PickerRow(row_index).semantic_key(),
            Role::ListItem,
            non_empty(&label, "Option").to_owned(),
            NodeSpec {
                description: (!detail.is_empty()).then_some(detail),
                ..NodeSpec::selectable_item(index == picker.selected)
            },
        );
    }
    builder.add_child(
        dialog,
        FocusControl::PickerCloseButton.semantic_key(),
        Role::Button,
        "Close dialog",
        NodeSpec::button(),
    );
}

pub(super) fn project_export_dialog(builder: &mut TreeBuilder, root: NodeId, form: &ExportForm) {
    let dialog_name = match form.kind {
        ExportKind::NoteHtml => "Export note as HTML",
        ExportKind::NotePdf => "Export note as PDF",
        ExportKind::Site => "Export site",
    };
    let dialog = builder.add_child(
        root,
        "mneme.dialog.export",
        Role::Dialog,
        dialog_name,
        NodeSpec {
            state: NodeState {
                is_modal: true,
                is_busy: form.is_running,
                ..NodeState::default()
            },
            ..NodeSpec::default()
        },
    );
    builder.add_child(
        dialog,
        FocusControl::ExportDestination.semantic_key(),
        Role::TextInput,
        "Export destination",
        NodeSpec::text_input(form.destination.clone()),
    );
    builder.add_child(
        dialog,
        FocusControl::ExportRunButton.semantic_key(),
        Role::Button,
        "Run export",
        NodeSpec::button(),
    );
    builder.add_child(
        dialog,
        FocusControl::ExportCancelButton.semantic_key(),
        Role::Button,
        "Cancel export",
        NodeSpec::button(),
    );
}

pub(super) fn project_onboarding_dialog(
    builder: &mut TreeBuilder,
    root: NodeId,
    dialog: &onboarding::Dialog,
) {
    let node = builder.add_child(
        root,
        "mneme.dialog.onboarding",
        Role::Dialog,
        "Open existing folder",
        NodeSpec {
            state: NodeState {
                is_modal: true,
                ..NodeState::default()
            },
            ..NodeSpec::default()
        },
    );
    match dialog {
        onboarding::Dialog::Entry { path, error } => {
            builder.add_child(
                node,
                FocusControl::OnboardingFolderPath.semantic_key(),
                Role::TextInput,
                "Folder path",
                NodeSpec::text_input(path.clone()),
            );
            builder.add_child(
                node,
                FocusControl::OnboardingOpenButton.semantic_key(),
                Role::Button,
                "Open folder",
                NodeSpec::button(),
            );
            builder.add_child(
                node,
                FocusControl::OnboardingCancelButton.semantic_key(),
                Role::Button,
                "Cancel",
                NodeSpec::button(),
            );
            if !error.trim().is_empty() {
                builder.add_child(
                    node,
                    "mneme.dialog.onboarding.error",
                    Role::Alert,
                    "Folder error",
                    NodeSpec {
                        value: Some(error.clone()),
                        live: LivePoliteness::Assertive,
                        ..NodeSpec::default()
                    },
                );
            }
        }
        onboarding::Dialog::Opening { path } => {
            builder.add_child(
                node,
                "mneme.dialog.onboarding.status",
                Role::Status,
                "Opening folder",
                NodeSpec {
                    value: Some(format!("Opening folder {path}")),
                    live: LivePoliteness::Polite,
                    ..NodeSpec::default()
                },
            );
        }
    }
}

pub(super) fn note_title_for(state: &State, document: mneme_core::RecordId) -> String {
    state
        .notes
        .iter()
        .find(|note| note.document == document)
        .map(|note| non_empty(&note.title, non_empty(&note.path, "Note")).to_owned())
        .or_else(|| {
            state
                .controller
                .as_ref()
                .filter(|controller| controller.state().document == document)
                .map(|controller| non_empty(&controller.state().title, "Note").to_owned())
        })
        .unwrap_or_else(|| "Note".to_owned())
}
