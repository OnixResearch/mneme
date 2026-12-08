//! Desktop semantic accessibility tree, keyboard focus traversal, live
//! announcements, and automated accessibility-tree verification gate.

use super::*;

mod focus;
mod harness;
mod project;
mod schema;
mod validate;

pub use focus::{
    ContextTabKey, DirectionModeKey, FocusControl, FocusStep, GraphScopeKey, SidebarModeKey,
};
pub use harness::{AuditReport, HeadlessShell};
pub use schema::{
    AccessKitBridge, AccessibilityTree, LivePoliteness, NativeBridgeStatus, Node, NodeAction,
    NodeId, NodeState, RecordingBridge, Role, TreeHeader, TreeUpdate,
};
pub use validate::{
    AccessibilityViolation, ContrastAudit, ContrastSample, MIN_NON_TEXT_CONTRAST,
    MIN_TEXT_CONTRAST, ViolationKind, audit_contrast, focus_ring_color, validate_tree,
};

pub(super) use focus::{FocusKeyRouting, claim_focus_key};

/// Maximum retained live announcements in the bounded shell log.
const MAX_LIVE_ANNOUNCEMENTS: usize = 32;

/// One live-region announcement recorded by the desktop shell.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct LiveAnnouncement {
    pub sequence: u64,
    pub politeness: LivePoliteness,
    pub text: String,
}

/// Accessibility state kept on the desktop shell [`State`].
#[derive(Clone, Debug, Default)]
pub(super) struct AccessibilityState {
    pub(super) focused_control: Option<FocusControl>,
    announcements: Vec<LiveAnnouncement>,
    next_sequence: u64,
    last_observed_message: String,
}

impl AccessibilityState {
    /// Record a polite live announcement if `text` is non-empty.
    pub(super) fn announce_polite(&mut self, text: impl Into<String>) {
        self.record(LivePoliteness::Polite, text);
    }

    /// Record a live announcement with explicit politeness, keeping the log bounded.
    pub(super) fn record(&mut self, politeness: LivePoliteness, text: impl Into<String>) {
        let text = text.into();
        let trimmed = text.trim();
        if trimmed.is_empty() || politeness == LivePoliteness::Off {
            return;
        }
        if self
            .announcements
            .last()
            .is_some_and(|entry| entry.politeness == politeness && entry.text == trimmed)
        {
            return;
        }
        self.next_sequence = self.next_sequence.saturating_add(1);
        if self.announcements.len() >= MAX_LIVE_ANNOUNCEMENTS {
            let _ = self.announcements.remove(0);
        }
        self.announcements.push(LiveAnnouncement {
            sequence: self.next_sequence,
            politeness,
            text: trimmed.to_owned(),
        });
    }

    /// Most recent announcement for `politeness`, if any.
    pub(super) fn latest_announcement(
        &self,
        politeness: LivePoliteness,
    ) -> Option<&LiveAnnouncement> {
        self.announcements
            .iter()
            .rev()
            .find(|entry| entry.politeness == politeness)
    }

    /// All retained live announcements in chronological order.
    pub(super) fn announcements(&self) -> &[LiveAnnouncement] {
        &self.announcements
    }

    /// Synchronize the focus ring after a text-input `FocusTarget` changed.
    pub(super) fn sync_focus_target(&mut self, target: Option<FocusTarget>) {
        if let Some(target) = target {
            self.focused_control = Some(FocusControl::from_focus_target(target));
        }
    }

    /// Observe status/error message changes after a desktop shell update.
    pub(super) fn observe_message(&mut self, message: &str) {
        let trimmed = message.trim();
        if trimmed.is_empty() || trimmed == self.last_observed_message {
            return;
        }
        self.last_observed_message = trimmed.to_owned();
        let politeness = if is_error_message(trimmed) {
            LivePoliteness::Assertive
        } else {
            LivePoliteness::Polite
        };
        self.record(politeness, trimmed);
    }
}

/// Interactive focus traversal actions handled by the desktop shell update loop.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum Action {
    StepFocus(FocusStep),
    ActivateFocused,
    FocusControl(FocusControl),
}

/// Handle one accessibility focus action on the live desktop shell state.
pub(super) fn update(state: &mut State, action: Action) -> iced::Task<Message> {
    match action {
        Action::StepFocus(step) => focus::step_focus(state, step),
        Action::ActivateFocused => focus::activate_focused(state),
        Action::FocusControl(control) => focus::apply_focus(state, control),
    }
}

/// Synchronize live announcements and modal focus state after any update message.
pub(super) fn observe_after_update(state: &mut State) {
    let message = state.message.clone();
    state.accessibility.observe_message(&message);
    if let Some(controller) = state.controller.as_ref()
        && let Some(unavailable) = controller.state().unavailable.as_ref()
    {
        state.accessibility.record(
            LivePoliteness::Assertive,
            format!("document unavailable: {unavailable:?}"),
        );
    }
    if let Some(focus) = state.focus_target
        && state
            .accessibility
            .focused_control
            .as_ref()
            .and_then(FocusControl::as_focus_target)
            != Some(focus)
    {
        state.accessibility.sync_focus_target(Some(focus));
    }
}

/// Heuristic classification for error, refusal, denial, and conflict messages
/// so assertive live alerts fire automatically on failures.
pub(super) fn is_error_message(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "error",
        "failed",
        "denied",
        "refused",
        "unavailable",
        "conflict",
        "stale",
        "invalid",
        "cannot",
        "could not",
        "not visible",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Run the headless `--audit-accessibility` CLI gate over `config`.
pub(super) fn audit_headless_report(config: &Config) -> Result<String, String> {
    let state = State::new(config.clone());
    let report = harness::audit_state(&state);
    let summary = format!(
        "accessibility nodes={} focusable={} landmarks={} live_regions={} violations={} contrast_errors={}",
        report.node_count,
        report.focusable_count,
        report.landmark_count,
        report.live_region_count,
        report.violations.len(),
        report.contrast_errors.len(),
    );
    if report.is_clean() {
        Ok(summary)
    } else {
        let mut details = vec![summary];
        for violation in report.violations {
            details.push(format!(
                "violation [{:?}]: {}",
                violation.kind, violation.detail
            ));
        }
        for error in report.contrast_errors {
            details.push(format!("contrast: {error}"));
        }
        Err(details.join("\n"))
    }
}
