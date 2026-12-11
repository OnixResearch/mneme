//! View construction for the desktop shell.
//!
//! The state machine, message loop and state type live in `desktop`; these
//! submodules read `State` and build widgets for each pane.

use super::*;

mod blocks;
mod comments;
mod context_pane;
mod context_properties;
mod editor_pane;
pub(super) mod engine;
pub(super) mod epistemics;
pub(super) mod explore;
mod graph_pane;
mod inbox_pane;
mod layouts;
mod media;
mod modals;
mod pages;
mod sidebar;
mod spatial;
pub(super) mod sync;
mod voice;

pub(super) use blocks::*;
pub(super) use context_pane::*;
use context_properties::*;
pub(super) use editor_pane::*;
pub(super) use graph_pane::*;
use inbox_pane::*;
pub(super) use modals::*;
pub(super) use sidebar::*;

pub(super) fn canvas_pane(state: &State) -> iced::Element<'_, Message> {
    spatial::pane(state)
}

pub(super) fn header_bar(
    state: &State,
    layout: mneme_desktop::design::ShellLayout,
) -> iced::Element<'_, Message> {
    // The vault is named by its folder, then by its scope.
    let place = state.folder_name.clone().or_else(|| {
        state
            .vault
            .as_ref()
            .and_then(|vault| vault.root().file_name())
            .map(|name| name.to_string_lossy().into_owned())
    });
    let scope = state
        .vault
        .as_ref()
        .map(|vault| match place.as_deref() {
            Some(place) => format!("{place} · {}", vault.scope()),
            None => vault.scope().to_string(),
        })
        .unwrap_or_default();
    let theme_label = if state.dark {
        "Light mode"
    } else {
        "Dark mode"
    };
    let mut row = iced::widget::row![
        iced::widget::container(iced::widget::space())
            .width(10)
            .height(10)
            .style(mneme_desktop::design::brand_dot),
        iced::widget::text("Mneme")
            .size(mneme_desktop::design::TEXT_LG)
            .font(bold_font()),
        iced::widget::button(
            iced::widget::text(if scope.is_empty() {
                "Vaults ▾".to_owned()
            } else {
                format!("{scope} ▾")
            })
            .size(mneme_desktop::design::TEXT_SM),
        )
        .padding([4, 9])
        .style(mneme_desktop::design::secondary_button)
        .on_press(Message::ToggleVaultSwitcher),
        iced::widget::text(footer(state))
            .size(mneme_desktop::design::TEXT_SM)
            .width(iced::Length::Fill)
            .style(mneme_desktop::design::muted_text),
    ]
    .spacing(mneme_desktop::design::SPACE_MD)
    .align_y(iced::Alignment::Center);
    if let Some(cancel) = cancel_work_button(state) {
        row = row.push(cancel);
    }
    let legend = iced::widget::text(navigation::chords::shortcut_hint(state))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text);
    let theme_button =
        iced::widget::button(iced::widget::text(theme_label).size(mneme_desktop::design::TEXT_SM))
            .padding([5, 10])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::ToggleTheme);
    let content: iced::Element<'_, Message> = match layout {
        mneme_desktop::design::ShellLayout::Wide => row.push(legend).push(theme_button).into(),
        // The legend takes its own line: beside the status text it would take
        // all the width and leave the status none.
        mneme_desktop::design::ShellLayout::Compact => {
            iced::widget::column![row.push(theme_button), legend.width(iced::Length::Fill),]
                .spacing(mneme_desktop::design::SPACE_XS)
                .into()
        }
    };
    iced::widget::container(content)
        .padding([10, 14])
        .style(mneme_desktop::design::header)
        .into()
}

/// The work a Cancel control would stop, if any is running.
pub(super) fn running_work(state: &State) -> Option<&'static str> {
    if state.work.job.is_command_running() {
        Some("Cancel job")
    } else if state.work.job.is_export_running() {
        Some("Cancel export")
    } else if editing::voice::is_transcribing(state) {
        Some("Stop transcription")
    } else if state.datalog_preview.is_busy() {
        Some("Cancel query")
    } else if state.work.has_active_read() {
        Some("Cancel load")
    } else if state.work.has_active_commit() {
        Some("Cancel command")
    } else {
        None
    }
}

/// The button that stops the work that is running.
fn cancel_work_button(state: &State) -> Option<iced::Element<'_, Message>> {
    let label = running_work(state)?;
    Some(
        iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_SM))
            .padding([5, 10])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::CancelWork)
            .into(),
    )
}

pub(in crate::shell::desktop) fn bold_font() -> iced::Font {
    mneme_desktop::design::typeface::support().bold()
}

/// Identify the revision and erasure generation a panel was built from.
///
/// Panels must use one revision or mark the difference, and a view of an
/// erased scope must name the generation it reflects (DesktopAudit-15).
fn metadata_label(metadata: &mneme_desktop::model::views::ViewMetadata, state: &State) -> String {
    let mut label = format!(
        "revision {} · erasure generation {} · scope {}",
        metadata.revision, metadata.generation, metadata.scope
    );
    if let Some(current) = state
        .controller
        .as_ref()
        .map(|controller| controller.state())
        && (current.revision != metadata.revision || current.generation != metadata.generation)
    {
        label.push_str(&format!(
            " · differs from the open note (revision {} generation {})",
            current.revision, current.generation
        ));
    }
    label
}

fn monospace_font() -> iced::Font {
    mneme_desktop::design::typeface::support().monospace()
}

pub(super) fn main_pane(
    state: &State,
    layout: mneme_desktop::design::ShellLayout,
) -> iced::Element<'_, Message> {
    if let Some(pane) = focused_editor_pane(state) {
        return pane;
    }
    if state.navigation.link_graph.is_some() {
        return graph_pane(state);
    }
    if state.plugins.is_panel_open {
        return plugins::panel(state);
    }
    if state.navigation.is_inbox_open {
        return inbox_pane(state);
    }
    if state.epistemics.is_open() {
        return epistemics::pane(state);
    }
    if state.sync_panel.is_open() {
        return sync::pane(state);
    }
    if state.context_tab == ContextTab::Engine {
        return engine::memory_pane(state);
    }
    note_pane(state, layout)
}

pub(super) fn footer(state: &State) -> String {
    // The outcome-and-focus status is exactly the text this footer rendered
    // before work could be in progress; the progress statuses are only prefixes
    // while a command or a read runs.
    let status = match (state.message.is_empty(), state.focus_status.is_empty()) {
        (true, true) => String::new(),
        (true, false) => state.focus_status.clone(),
        (false, true) => state.message.clone(),
        (false, false) => format!("{} · {}", state.message, state.focus_status),
    };
    let mut parts = state.work.status_fragments();
    if !status.is_empty() {
        parts.push(status);
    }
    parts.join(" · ")
}

fn tab_button(
    label: &'static str,
    tab: ContextTab,
    current: ContextTab,
) -> iced::Element<'static, Message> {
    let marker = if tab == current { "▸ " } else { "" };
    iced::widget::button(
        iced::widget::text(format!("{marker}{label}")).size(mneme_desktop::design::TEXT_SM),
    )
    .padding([5, 10])
    .style(mneme_desktop::design::selectable(if tab == current {
        mneme_desktop::design::Selected::Yes
    } else {
        mneme_desktop::design::Selected::No
    }))
    .on_press(Message::SetContextTab(tab))
    .into()
}
