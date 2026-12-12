//! View-model DTOs and event enum for the Explore desktop UI surfaces.
//!
//! Covers all seven exploration capabilities independently of workspace storage
//! and projects directly into upstream `ratcore` state primitives
//! (`BreadcrumbTrail`, `PopoverState`, `TimelineStrip`) with zero duplicated
//! mirror state.

use crate::design;
use ratcore::breadcrumb::{BreadcrumbItem, BreadcrumbTrail};
use ratcore::popover::PopoverState;
use ratcore::timeline_strip::{MarkerTone, TimelineMarker, TimelineSlot, TimelineStrip};

/// Saturating `u32` count of `len` items for display.
#[allow(unknown_lints, fallible_int_fallback)] // display counts saturate; no on-screen count reaches u32::MAX
pub(crate) fn display_count(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX)
}

/// Top-level Explore workspace tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum ExploreTab {
    /// Capability #1: Federated Cross-Vault Resonance Rail.
    #[default]
    Resonance,
    /// Capability #3 + #2: Epistemic Leverage Frontier & Counterfactuals.
    Frontier,
    /// Capability #4: Living Standing-Query Atlas Notes.
    LivingAtlas,
    /// Capability #6: Belief Weather Map timeline strip.
    Weather,
    /// Capability #7: Memex Trail breadcrumb ribbon & crystallization.
    Trail,
}

impl ExploreTab {
    /// All tabs in display order.
    pub const ALL: [ExploreTab; 5] = [
        ExploreTab::Resonance,
        ExploreTab::Frontier,
        ExploreTab::LivingAtlas,
        ExploreTab::Weather,
        ExploreTab::Trail,
    ];

    /// Short tab label.
    pub const fn label(self) -> &'static str {
        match self {
            ExploreTab::Resonance => "Resonance",
            ExploreTab::Frontier => "Frontier",
            ExploreTab::LivingAtlas => "Living Atlas",
            ExploreTab::Weather => "Weather",
            ExploreTab::Trail => "Trail",
        }
    }

    /// Compact keyboard shortcut hint shown beside the tab bar.
    pub const fn shortcut(self) -> &'static str {
        match self {
            ExploreTab::Resonance => "1",
            ExploreTab::Frontier => "2",
            ExploreTab::LivingAtlas => "3",
            ExploreTab::Weather => "4",
            ExploreTab::Trail => "5",
        }
    }
}

/// Complete view model consumed by the Explore surface renderers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExploreViewModel {
    pub active_tab: ExploreTab,
    pub resonance: ResonanceView,
    pub frontier: FrontierView,
    pub living_atlas: LivingAtlasView,
    pub glass: Option<GlassCitationOverlay>,
    pub weather: WeatherMapView,
    pub trail: MemexTrailView,
    pub status_banner: Option<String>,
}

impl ExploreViewModel {
    /// Apply purely UI-local state transitions and report whether the state changed.
    ///
    /// Workspace reads/mutations (running queries, computing contraction, opening
    /// notes, crystallizing trails) are left to the coordinator's shell handler.
    pub fn apply_local_event(&mut self, event: &ExploreEvent) -> bool {
        match event {
            ExploreEvent::SelectTab(tab) => {
                let changed = self.active_tab != *tab;
                self.active_tab = *tab;
                changed
            }
            ExploreEvent::ResonanceQueryChanged(text) => {
                self.resonance.query_input.clone_from(text);
                true
            }
            ExploreEvent::ResonanceFilterVault(vault) => {
                let changed = self.resonance.active_vault_filter != *vault;
                self.resonance.active_vault_filter.clone_from(vault);
                changed
            }
            ExploreEvent::FrontierSelectSection(section) => {
                let changed = self.frontier.active_section != *section;
                self.frontier.active_section = *section;
                changed
            }
            ExploreEvent::DismissCounterfactual => self.frontier.counterfactual.take().is_some(),
            ExploreEvent::ToggleWhyNot => {
                self.frontier.is_why_not_open = !self.frontier.is_why_not_open;
                true
            }
            ExploreEvent::WhyNotPredicateChanged(text) => {
                self.frontier.why_not.predicate_input.clone_from(text);
                true
            }
            ExploreEvent::WhyNotTermsChanged(text) => {
                self.frontier.why_not.terms_input.clone_from(text);
                true
            }
            ExploreEvent::LivingSelectBlock(id) => {
                let changed = self.living_atlas.selected_block_id.as_deref() != Some(id.as_str());
                self.living_atlas.selected_block_id = Some(id.clone());
                changed
            }
            ExploreEvent::LivingToggleQuerySource => {
                self.living_atlas.show_query_source = !self.living_atlas.show_query_source;
                true
            }
            ExploreEvent::GlassToggleDiff => {
                if let Some(glass) = self.glass.as_mut() {
                    glass.show_diff = !glass.show_diff;
                    true
                } else {
                    false
                }
            }
            ExploreEvent::GlassSetDiffMode(mode) => {
                if let Some(glass) = self.glass.as_mut() {
                    let changed = glass.diff_mode != *mode || !glass.show_diff;
                    glass.diff_mode = *mode;
                    glass.show_diff = true;
                    changed
                } else {
                    false
                }
            }
            ExploreEvent::GlassClose => self.glass.take().is_some(),
            ExploreEvent::WeatherScrubSequence(seq) => self.weather.select_sequence(*seq),
            ExploreEvent::WeatherJumpLive => self.weather.jump_live(),
            ExploreEvent::WeatherStepEarlier => self.weather.step_earlier(),
            ExploreEvent::WeatherStepLater => self.weather.step_later(),
            ExploreEvent::TrailJumpHop(index) => self.trail.select_hop(*index),
            ExploreEvent::TrailQuestionChanged(text) => {
                self.trail.crystallize_question.clone_from(text);
                true
            }
            ExploreEvent::RefreshActive
            | ExploreEvent::CloseExplore
            | ExploreEvent::ResonanceRunQuery
            | ExploreEvent::ResonanceJump { .. }
            | ExploreEvent::ResonanceFilterEntity(_)
            | ExploreEvent::FrontierInspectTension(_)
            | ExploreEvent::AssumeFalse(_)
            | ExploreEvent::RunWhyNot
            | ExploreEvent::FrontierOpenSpark(_)
            | ExploreEvent::FrontierLinkSpark(_)
            | ExploreEvent::FrontierBindUnboundGold(_)
            | ExploreEvent::FrontierOpenDocument(_)
            | ExploreEvent::LivingRefreshQueries
            | ExploreEvent::LivingGenerateAtlasNote
            | ExploreEvent::LivingOpenRowTarget(_)
            | ExploreEvent::GlassOpenCitation(_)
            | ExploreEvent::GlassJumpToSource { .. }
            | ExploreEvent::GlassJumpToHead(_)
            | ExploreEvent::GlassAddToTrail(_)
            | ExploreEvent::TrailRemoveHop(_)
            | ExploreEvent::TrailClear
            | ExploreEvent::TrailCrystallize
            | ExploreEvent::TrailOpenResearch(_) => false,
        }
    }
}

// ---------------------------------------------------------------------------
// Capability #1: Federated Cross-Vault Resonance Rail
// ---------------------------------------------------------------------------

/// Availability of a peer vault configured in the Vault Atlas.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum VaultStatus {
    Online,
    Unavailable { reason: String },
}

/// Summary badge for one vault in the atlas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultAtlasBadge {
    pub name: String,
    pub role: String,
    pub status: VaultStatus,
    pub document_count: u64,
    pub entity_count: u64,
}

/// Record category for a federated resonance hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum ResonanceKind {
    Document,
    Entity,
    Assertion,
}

impl ResonanceKind {
    pub const fn label(self) -> &'static str {
        match self {
            ResonanceKind::Document => "doc",
            ResonanceKind::Entity => "entity",
            ResonanceKind::Assertion => "claim",
        }
    }

    pub const fn tone(self) -> iced_widgets::badge::BadgeTone {
        match self {
            ResonanceKind::Document => iced_widgets::badge::BadgeTone::Neutral,
            ResonanceKind::Entity => iced_widgets::badge::BadgeTone::Positive,
            ResonanceKind::Assertion => iced_widgets::badge::BadgeTone::Warning,
        }
    }
}

/// One ranked cross-vault match shown in the resonance rail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResonanceMatch {
    pub vault: String,
    pub scope: String,
    pub kind: ResonanceKind,
    pub record_id: String,
    pub path: String,
    pub title: String,
    /// Normalized relevance score in `0..=100`.
    pub score_percent: u8,
    pub reasons: Vec<String>,
    pub shared_entities: Vec<String>,
    pub snippet: String,
}

/// View model for the Federated Cross-Vault Resonance side rail.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResonanceView {
    pub target_label: String,
    pub query_input: String,
    pub vaults: Vec<VaultAtlasBadge>,
    pub active_vault_filter: Option<String>,
    pub matches: Vec<ResonanceMatch>,
    pub is_loading: bool,
    pub status_note: Option<String>,
}

// ---------------------------------------------------------------------------
// Capability #2 & #3: Epistemic Leverage Frontier + Interactive Counterfactuals
// ---------------------------------------------------------------------------

/// Filter lens for the Frontier pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum FrontierSection {
    #[default]
    All,
    Tensions,
    Sparks,
    Unbound,
}

impl FrontierSection {
    pub const ALL: [FrontierSection; 4] = [
        FrontierSection::All,
        FrontierSection::Tensions,
        FrontierSection::Sparks,
        FrontierSection::Unbound,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            FrontierSection::All => "All lenses",
            FrontierSection::Tensions => "Tensions",
            FrontierSection::Sparks => "Sparks",
            FrontierSection::Unbound => "Unbound Gold",
        }
    }
}

/// Visual severity cue mapped onto Mneme's amber/coral/teal palette roles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum FrontierSeverity {
    /// Coral (`Danger`): active contradiction, single-point-of-failure collapse.
    Critical,
    /// Amber (`Warning`): weak corroboration, open defeater, pending bridge.
    Elevated,
    /// Teal (`Positive`): high-leverage synthesis or binding opportunity.
    Opportunity,
}

impl FrontierSeverity {
    pub const fn role(self) -> design::Role {
        match self {
            FrontierSeverity::Critical => design::Role::Danger,
            FrontierSeverity::Elevated => design::Role::Warning,
            FrontierSeverity::Opportunity => design::Role::Success,
        }
    }

    pub const fn tone(self) -> iced_widgets::badge::BadgeTone {
        match self {
            FrontierSeverity::Critical => iced_widgets::badge::BadgeTone::Danger,
            FrontierSeverity::Elevated => iced_widgets::badge::BadgeTone::Warning,
            FrontierSeverity::Opportunity => iced_widgets::badge::BadgeTone::Positive,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            FrontierSeverity::Critical => "critical",
            FrontierSeverity::Elevated => "elevated",
            FrontierSeverity::Opportunity => "opportunity",
        }
    }
}

/// A disputed, conflicted, or weakly corroborated assertion in the frontier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TensionHotspot {
    pub record_id: String,
    pub label: String,
    pub kind: String,
    pub severity: FrontierSeverity,
    pub independent_roots: u32,
    pub conflict_count: u32,
    pub detail: String,
    pub can_assume_false: bool,
}

/// An unlinked cross-scope or cross-vault conceptual overlap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSpark {
    pub id: String,
    pub label: String,
    pub left_vault: String,
    pub left_scope: String,
    pub right_vault: String,
    pub right_scope: String,
    pub shared_terms: Vec<String>,
    pub confidence_percent: u8,
    pub severity: FrontierSeverity,
}

/// A dense committed note lacking entity bindings or outgoing relations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnboundGoldItem {
    pub record_id: String,
    pub title: String,
    pub path: String,
    pub word_count: u32,
    pub candidate_entities: u32,
    pub detail: String,
}

/// One impacted record in an "Assume False" counterfactual blast radius.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CounterfactualImpact {
    pub record_id: String,
    pub label: String,
    pub kind: String,
    pub alternative_roots: u32,
    pub reason: String,
}

/// Inline "Assume False" blast-radius simulation card (Capability #2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CounterfactualView {
    pub target_id: String,
    pub target_label: String,
    pub target_status: String,
    pub collapsed: Vec<CounterfactualImpact>,
    pub surviving: Vec<CounterfactualImpact>,
    pub affected_decisions: Vec<CounterfactualImpact>,
    pub contraction_summary: String,
    pub is_computing: bool,
}

/// Inline "Why Not?" explain-missing card (Capability #2).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WhyNotView {
    pub predicate_input: String,
    pub terms_input: String,
    pub predicate: String,
    pub terms: Vec<String>,
    pub derived: bool,
    pub missing_witnesses: Vec<String>,
    pub undefeated_defeaters: Vec<String>,
    pub blocking_rules: Vec<String>,
    pub explanation_note: Option<String>,
    pub is_computing: bool,
}

/// Combined view model for the Frontier + Counterfactuals pane.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FrontierView {
    pub vault_label: String,
    pub scope_label: String,
    pub revision_label: String,
    pub active_section: FrontierSection,
    pub tensions: Vec<TensionHotspot>,
    pub sparks: Vec<BridgeSpark>,
    pub unbound_gold: Vec<UnboundGoldItem>,
    pub counterfactual: Option<CounterfactualView>,
    pub why_not: WhyNotView,
    pub is_why_not_open: bool,
    pub is_loading: bool,
    pub status_note: Option<String>,
}

// ---------------------------------------------------------------------------
// Capability #4: Living Standing-Query Atlas Notes
// ---------------------------------------------------------------------------

/// Evaluation freshness of an inline Datalog standing-query block.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum LivingQueryStatus {
    Live,
    Stale { behind_revs: u64 },
    Error { message: String },
}

/// One evaluated inline standing-query block rendered as a badge + compact table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LivingQueryBlock {
    pub id: String,
    pub title: String,
    pub query_source: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub total_rows: u32,
    pub status: LivingQueryStatus,
    pub evaluated_at_revision: String,
    pub truncated: bool,
}

/// View model for Living Standing-Query Atlas blocks.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LivingAtlasView {
    pub note_title: String,
    pub scope_label: String,
    pub revision_label: String,
    pub blocks: Vec<LivingQueryBlock>,
    pub selected_block_id: Option<String>,
    pub show_query_source: bool,
    pub is_previewing: bool,
    pub status_note: Option<String>,
}

// ---------------------------------------------------------------------------
// Capability #5: Zoomable Glass Citation Portal (`ratcore::popover`)
// ---------------------------------------------------------------------------

/// Presentation layout for source drift diffs inside the glass portal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum DiffViewMode {
    #[default]
    Unified,
    SideBySide,
}

impl DiffViewMode {
    pub const fn label(self) -> &'static str {
        match self {
            DiffViewMode::Unified => "Unified",
            DiffViewMode::SideBySide => "Side-by-side",
        }
    }
}

/// Diff line classification between cited revision and current HEAD.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum DiffLineKind {
    Context,
    Removed,
    Added,
}

/// One line in a citation drift diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlassDiffLine {
    pub kind: DiffLineKind,
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
    pub text: String,
}

/// View model for the Zoomable Glass Citation portal modal/popover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlassCitationOverlay {
    pub passage_uri: String,
    pub document_id: String,
    pub document_title: String,
    pub document_path: String,
    pub cited_revision: String,
    pub current_revision: String,
    pub span_label: String,
    pub cited_quote: String,
    pub current_excerpt: String,
    pub drift_revisions: u64,
    pub diff_lines: Vec<GlassDiffLine>,
    pub diff_mode: DiffViewMode,
    pub show_diff: bool,
}

impl GlassCitationOverlay {
    /// Whether the cited source document has moved past the cited revision.
    pub const fn has_drift(&self) -> bool {
        self.drift_revisions > 0
    }

    /// Canonical amber drift badge text (`drifted +N revs · diff`) or pinned label.
    pub fn drift_pill_label(&self) -> String {
        if self.has_drift() {
            format!("drifted +{} revs · diff", self.drift_revisions)
        } else {
            "pinned · exact match".to_owned()
        }
    }

    /// Project into an upstream [`ratcore::popover::PopoverState`] for rendering.
    pub fn to_popover_state(&self) -> PopoverState {
        let subtitle = format!("{} · {}", self.document_path, self.span_label);
        let mut popover = PopoverState::open_with(self.document_title.clone(), Some(subtitle));
        if self.has_drift() && self.show_diff {
            popover.toggle_secondary();
        }
        popover
    }
}

// ---------------------------------------------------------------------------
// Capability #6: Belief Weather Map (`ratcore::timeline_strip`)
// ---------------------------------------------------------------------------

/// Epistemic transition markers shown per revision on the weather strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum WeatherEventKind {
    Ignited,
    Accepted,
    Disputed,
    Retracted,
}

impl WeatherEventKind {
    pub const fn label(self) -> &'static str {
        match self {
            WeatherEventKind::Ignited => "ignited",
            WeatherEventKind::Accepted => "accepted",
            WeatherEventKind::Disputed => "disputed",
            WeatherEventKind::Retracted => "retracted",
        }
    }

    pub const fn role(self) -> design::Role {
        match self {
            WeatherEventKind::Ignited => design::Role::Accent,
            WeatherEventKind::Accepted => design::Role::Success,
            WeatherEventKind::Disputed => design::Role::Warning,
            WeatherEventKind::Retracted => design::Role::Danger,
        }
    }

    pub const fn marker_tone(self) -> MarkerTone {
        match self {
            WeatherEventKind::Ignited => MarkerTone::Accent,
            WeatherEventKind::Accepted => MarkerTone::Positive,
            WeatherEventKind::Disputed => MarkerTone::Warning,
            WeatherEventKind::Retracted => MarkerTone::Danger,
        }
    }
}

/// One revision column in the Belief Weather Map sparkline/event strip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeatherRevisionCell {
    pub sequence: u64,
    pub revision_short: String,
    pub committed_at: String,
    pub actor: String,
    pub active_assertions: u32,
    pub ignited: u32,
    pub accepted: u32,
    pub disputed: u32,
    pub retracted: u32,
    pub conflict_count: u32,
    pub highlights: Vec<String>,
}

impl WeatherRevisionCell {
    /// Total transition events recorded in this revision.
    pub const fn total_events(&self) -> u32 {
        self.ignited
            .saturating_add(self.accepted)
            .saturating_add(self.disputed)
            .saturating_add(self.retracted)
    }

    /// Dominant transition marker for compact summary roles.
    pub const fn dominant_event(&self) -> Option<WeatherEventKind> {
        if self.retracted > 0 {
            Some(WeatherEventKind::Retracted)
        } else if self.disputed > 0 {
            Some(WeatherEventKind::Disputed)
        } else if self.accepted > 0 {
            Some(WeatherEventKind::Accepted)
        } else if self.ignited > 0 {
            Some(WeatherEventKind::Ignited)
        } else {
            None
        }
    }

    /// Project this revision into an upstream [`TimelineSlot`] for `rats`.
    pub fn to_timeline_slot(&self) -> TimelineSlot {
        let mut markers = Vec::with_capacity(4);
        if self.ignited > 0 {
            markers.push(TimelineMarker::new(MarkerTone::Accent, self.ignited));
        }
        if self.accepted > 0 {
            markers.push(TimelineMarker::new(MarkerTone::Positive, self.accepted));
        }
        if self.disputed > 0 {
            markers.push(TimelineMarker::new(MarkerTone::Warning, self.disputed));
        }
        if self.retracted > 0 {
            markers.push(TimelineMarker::new(MarkerTone::Danger, self.retracted));
        }
        if markers.is_empty() {
            markers.push(TimelineMarker::new(MarkerTone::Neutral, 1));
        }
        TimelineSlot::new(
            self.revision_short.clone(),
            format!("#{}", self.sequence),
            markers,
        )
    }
}

/// View model for the Belief Weather Map strip and detail readout.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WeatherMapView {
    pub scope_label: String,
    pub cells: Vec<WeatherRevisionCell>,
    pub selected_sequence: Option<u64>,
    pub total_ignited: u32,
    pub total_accepted: u32,
    pub total_disputed: u32,
    pub total_retracted: u32,
    pub peak_conflicts: u32,
    pub is_loading: bool,
}

impl WeatherMapView {
    /// Build a [`WeatherMapView`] from revision cells, computing summary totals.
    pub fn from_cells(scope_label: String, cells: Vec<WeatherRevisionCell>) -> Self {
        let mut total_ignited = 0_u32;
        let mut total_accepted = 0_u32;
        let mut total_disputed = 0_u32;
        let mut total_retracted = 0_u32;
        let mut peak_conflicts = 0_u32;
        for cell in &cells {
            total_ignited = total_ignited.saturating_add(cell.ignited);
            total_accepted = total_accepted.saturating_add(cell.accepted);
            total_disputed = total_disputed.saturating_add(cell.disputed);
            total_retracted = total_retracted.saturating_add(cell.retracted);
            peak_conflicts = peak_conflicts.max(cell.conflict_count);
        }
        let selected_sequence = cells.last().map(|cell| cell.sequence);
        Self {
            scope_label,
            cells,
            selected_sequence,
            total_ignited,
            total_accepted,
            total_disputed,
            total_retracted,
            peak_conflicts,
            is_loading: false,
        }
    }

    /// Project into an upstream [`TimelineStrip`] for rendering.
    pub fn to_timeline_strip(&self) -> TimelineStrip {
        let slots = self
            .cells
            .iter()
            .map(WeatherRevisionCell::to_timeline_slot)
            .collect();
        let mut strip = TimelineStrip::new(slots);
        if let Some(seq) = self.selected_sequence
            && let Some(idx) = self.cells.iter().position(|cell| cell.sequence == seq)
        {
            strip.select(idx);
        }
        strip
    }

    /// Select a revision by sequence number.
    pub fn select_sequence(&mut self, sequence: u64) -> bool {
        if !self.cells.iter().any(|cell| cell.sequence == sequence) {
            return false;
        }
        let changed = self.selected_sequence != Some(sequence);
        self.selected_sequence = Some(sequence);
        changed
    }

    /// Step backward one revision.
    pub fn step_earlier(&mut self) -> bool {
        let mut strip = self.to_timeline_strip();
        if strip.step_prev().is_none() {
            return false;
        }
        let next = strip
            .selected_index()
            .and_then(|idx| self.cells.get(idx))
            .map(|cell| cell.sequence);
        let changed = self.selected_sequence != next;
        self.selected_sequence = next;
        changed
    }

    /// Step forward one revision.
    pub fn step_later(&mut self) -> bool {
        let mut strip = self.to_timeline_strip();
        if strip.step_next().is_none() {
            return false;
        }
        let next = strip
            .selected_index()
            .and_then(|idx| self.cells.get(idx))
            .map(|cell| cell.sequence);
        let changed = self.selected_sequence != next;
        self.selected_sequence = next;
        changed
    }

    /// Jump selection to the latest revision stop.
    pub fn jump_live(&mut self) -> bool {
        let Some(last_seq) = self.cells.last().map(|cell| cell.sequence) else {
            return false;
        };
        self.select_sequence(last_seq)
    }
}

// ---------------------------------------------------------------------------
// Capability #7: Memex Trail Breadcrumb Ribbon (`ratcore::breadcrumb`)
// ---------------------------------------------------------------------------

/// Hop category in a Memex exploration trail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum TrailHopKind {
    Document,
    Passage,
    Entity,
    Assertion,
    Counterfactual,
    Resonance,
}

impl TrailHopKind {
    pub const fn tag(self) -> &'static str {
        match self {
            TrailHopKind::Document => "doc",
            TrailHopKind::Passage => "quote",
            TrailHopKind::Entity => "entity",
            TrailHopKind::Assertion => "claim",
            TrailHopKind::Counterfactual => "what-if",
            TrailHopKind::Resonance => "peer",
        }
    }

    pub const fn tone(self) -> iced_widgets::badge::BadgeTone {
        match self {
            TrailHopKind::Document => iced_widgets::badge::BadgeTone::Neutral,
            TrailHopKind::Passage => iced_widgets::badge::BadgeTone::Accent,
            TrailHopKind::Entity => iced_widgets::badge::BadgeTone::Positive,
            TrailHopKind::Assertion => iced_widgets::badge::BadgeTone::Warning,
            TrailHopKind::Counterfactual => iced_widgets::badge::BadgeTone::Danger,
            TrailHopKind::Resonance => iced_widgets::badge::BadgeTone::Accent,
        }
    }
}

/// One breadcrumb hop in a Memex trail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrailHopItem {
    pub index: u32,
    pub kind: TrailHopKind,
    pub vault: String,
    pub target_id: String,
    pub label: String,
    pub passage_uri: Option<String>,
    pub note: Option<String>,
    pub recorded_at: String,
}

/// View model for the Memex Trail breadcrumb ribbon and crystallization bar.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MemexTrailView {
    pub trail_name: String,
    pub scope_label: String,
    pub hops: Vec<TrailHopItem>,
    pub active_hop_index: Option<u32>,
    pub crystallize_question: String,
    pub is_crystallizing: bool,
    pub last_crystallized_id: Option<String>,
    pub status_note: Option<String>,
}

impl MemexTrailView {
    /// Project into an upstream [`BreadcrumbTrail`] for rendering.
    pub fn to_breadcrumb_trail(&self) -> BreadcrumbTrail {
        let mut trail = BreadcrumbTrail::new();
        for hop in &self.hops {
            let unique_id = format!("{}:{}:{}", hop.index, hop.vault, hop.target_id);
            let item = BreadcrumbItem::new(unique_id, hop.label.clone()).with_badge(hop.kind.tag());
            trail.push(item);
        }
        if let Some(active) = self.active_hop_index
            && let Some(pos) = self.hops.iter().position(|hop| hop.index == active)
        {
            trail.select(pos);
        }
        trail
    }

    /// Select a hop by its `index`.
    pub fn select_hop(&mut self, index: u32) -> bool {
        if !self.hops.iter().any(|hop| hop.index == index) {
            return false;
        }
        let changed = self.active_hop_index != Some(index);
        self.active_hop_index = Some(index);
        changed
    }

    /// Number of hops carrying a revision-pinned `mneme-passage:` URI.
    pub fn passage_count(&self) -> u32 {
        let count = self
            .hops
            .iter()
            .filter(|hop| hop.passage_uri.is_some())
            .count();
        display_count(count)
    }

    /// Whether the trail has at least one hop and is not currently crystallizing.
    pub fn can_crystallize(&self) -> bool {
        !self.hops.is_empty() && !self.is_crystallizing
    }
}

// ---------------------------------------------------------------------------
// Unified Explore Event Enum
// ---------------------------------------------------------------------------

/// All UI events emitted by the Explore views across all 7 capabilities.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum ExploreEvent {
    // Top-level navigation
    SelectTab(ExploreTab),
    RefreshActive,
    CloseExplore,

    // Capability #1: Federated Cross-Vault Resonance Rail
    ResonanceQueryChanged(String),
    ResonanceRunQuery,
    ResonanceFilterVault(Option<String>),
    ResonanceJump {
        vault: String,
        record_id: String,
        path: String,
    },
    ResonanceFilterEntity(String),

    // Capability #2 & #3: Epistemic Leverage Frontier & Counterfactuals
    FrontierSelectSection(FrontierSection),
    FrontierInspectTension(String),
    AssumeFalse(String),
    DismissCounterfactual,
    ToggleWhyNot,
    WhyNotPredicateChanged(String),
    WhyNotTermsChanged(String),
    RunWhyNot,
    FrontierOpenSpark(String),
    FrontierLinkSpark(String),
    FrontierBindUnboundGold(String),
    FrontierOpenDocument(String),

    // Capability #4: Living Standing-Query Atlas Notes
    LivingSelectBlock(String),
    LivingToggleQuerySource,
    LivingRefreshQueries,
    LivingGenerateAtlasNote,
    LivingOpenRowTarget(String),

    // Capability #5: Zoomable Glass Citation Portal
    GlassOpenCitation(String),
    GlassToggleDiff,
    GlassSetDiffMode(DiffViewMode),
    GlassJumpToSource {
        document_id: String,
        revision: String,
    },
    GlassJumpToHead(String),
    GlassAddToTrail(String),
    GlassClose,

    // Capability #6: Belief Weather Map
    WeatherScrubSequence(u64),
    WeatherJumpLive,
    WeatherStepEarlier,
    WeatherStepLater,

    // Capability #7: Memex Trail Breadcrumb Ribbon
    TrailJumpHop(u32),
    TrailRemoveHop(u32),
    TrailClear,
    TrailQuestionChanged(String),
    TrailCrystallize,
    TrailOpenResearch(String),
}
