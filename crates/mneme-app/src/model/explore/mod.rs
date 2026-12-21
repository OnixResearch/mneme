//! Headless Exploration Model covering all 7 exploration capabilities in
//! `mneme-desktop`'s pure model layer:
//!
//! 1. [`atlas`] — Vault Atlas loader & Federated Cross-Vault Resonance Rail;
//! 2. [`counterfactual`] — "Assume False" Hansson contraction blast radius &
//!    "Why Not?" explain-missing model;
//! 3. [`frontier`] — Epistemic Leverage Frontier (tension hotspots, near-bridge
//!    sparks, unbound gold);
//! 4. [`glass`] — Living Standing-Query preview summaries (#4) & Zoomable Glass
//!    Citations with current-head drift & compact line diff (#5);
//! 5. [`weather`] — Belief Weather Map timeline strip for the epistemic
//!    scrubber (#6);
//! 6. [`trail`] — Memex Trail breadcrumb recorder with safe atomic persistence
//!    & one-click crystallization into [`crate::model::research`] (#7).
//!
//! Every read entrypoint opens workspaces strictly read-only
//! (`Workspace::open_read_only`), enforces explicit item/byte/visit bounds,
//! respects active retention suppressions and scope access, and produces
//! deterministic results.

pub mod atlas;
pub mod counterfactual;
pub mod frontier;
pub mod glass;
pub mod trail;
pub mod weather;

#[cfg(test)]
mod tests;

pub use atlas::{
    ResonanceHit, ResonanceKind, ResonanceReport, ResonanceRequest, ResonanceTarget, VaultAtlas,
    VaultEntry, VaultStatusKind, VaultSummary, inspect_atlas, query_resonance,
};
pub use counterfactual::{
    AffectedDecisionSummary, AssumeFalseReport, AssumeFalseRequest, CounterfactualAssertionSummary,
    EntrenchmentEntry, KernelContractionSummary, SurvivingAssertionSummary, WhyNotReasonSummary,
    WhyNotReport, WhyNotRequest, assume_false, explain_why_not,
};
pub use frontier::{
    BridgeSpark, BridgeSparkKind, FrontierReport, FrontierRequest, TensionHotspot, TensionSeverity,
    UnboundGoldEntry, compute_frontier,
};
pub use glass::{
    DiffLineKind, GlassCitation, GlassCitationRequest, GlassDiffLine, LivingPreviewSummary,
    StandingQueryLayout, StandingQueryStatus, StandingQuerySummary, evaluate_living_preview,
    extract_standing_queries, resolve_glass_citation,
};
pub use trail::{
    CrystallizationPlan, CrystallizedResearch, MemexTrail, NewTrailHop, PassageAttachmentPlan,
    SkippedPassage, TrailHop, TrailHopKind, TrailListingEntry, TrailStore, crystallize_to_research,
    crystallize_trail,
};
pub use weather::{
    BeliefWeatherMap, WeatherCondition, WeatherEvent, WeatherRequest, WeatherStep, WeatherSummary,
    WeatherTriggerDoc, compute_weather_map,
};

/// Re-exported passage citation type shared with [`crate::model::research`].
pub type PassageCitation = crate::model::research::passage::Citation;

/// Re-exported research edit type shared with [`crate::model::research`].
pub type ResearchEdit = crate::model::research::Edit;

const STOP_WORDS: &[&str] = &[
    "about", "above", "after", "again", "against", "also", "been", "before", "being", "below",
    "between", "both", "could", "does", "doing", "down", "during", "each", "even", "every",
    "first", "from", "good", "have", "here", "http", "https", "into", "just", "know", "last",
    "like", "link", "made", "make", "many", "more", "most", "much", "need", "note", "notes",
    "only", "other", "over", "really", "same", "should", "some", "still", "such", "than", "that",
    "their", "them", "then", "there", "these", "they", "think", "this", "those", "through", "time",
    "under", "used", "using", "very", "want", "were", "what", "when", "where", "which", "while",
    "will", "with", "work", "working", "works", "would", "year", "years", "your",
];

/// Open one workspace strictly read-only with default clock and no faults.
pub(super) fn open_read_only(
    root: &std::path::Path,
) -> Result<mneme_store::Workspace, crate::model::UiError> {
    let config = mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    );
    Ok(mneme_store::Workspace::open_read_only(root, config)?)
}

/// Build a strictly read-only, scope-authorized, retention-fenced memory view
/// at `revision` (or current head when `None`).
pub(super) fn load_scoped_view_at(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: Option<mneme_core::WorkspaceRevisionId>,
) -> Result<mneme_memory::View, crate::model::UiError> {
    let generation = workspace.eligibility_generation()?;
    let target_revision = match revision {
        Some(rev) => rev,
        None => workspace.current_revision()?,
    };
    let snapshot = workspace.snapshot_at(target_revision, Some(generation))?;
    let context = mneme_memory::view_context(workspace, &snapshot)?;
    let suppressions = workspace.active_suppressions()?;
    Ok(mneme_memory::View::with_retention(
        snapshot,
        workspace.root(),
        context.history,
        context.revision_sequences,
        suppressions,
    )
    .with_access(mneme_memory::Access::scopes([scope.clone()])))
}

/// Parse a `<class>:<local>` scope string into a canonical [`mneme_core::ScopeId`].
pub(super) fn parse_scope(raw: &str) -> Result<mneme_core::ScopeId, crate::model::UiError> {
    let trimmed = raw.trim();
    let Some((class_text, local)) = trimmed.split_once(':') else {
        return Err(crate::model::UiError::State(format!(
            "invalid scope {raw:?}: expected <class>:<local>"
        )));
    };
    let Some(class) = mneme_core::ScopeClass::parse(class_text) else {
        return Err(crate::model::UiError::State(format!(
            "unknown scope class {class_text:?}"
        )));
    };
    mneme_core::ScopeId::new(class, local)
        .map_err(|message| crate::model::UiError::State(message.to_owned()))
}

/// Deterministically extract up to `max_terms` lowercase alphanumeric salient
/// terms from `text`, skipping short tokens and stopwords.
pub(super) fn extract_terms(
    text: &str,
    max_terms: usize,
) -> std::collections::BTreeMap<String, u32> {
    let mut counts = std::collections::BTreeMap::new();
    let mut token = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() || ch == '_' || ch == '-' {
            for lower in ch.to_lowercase() {
                token.push(lower);
            }
        } else if !token.is_empty() {
            record_token(&mut counts, &mut token, max_terms);
        }
    }
    if !token.is_empty() {
        record_token(&mut counts, &mut token, max_terms);
    }
    counts
}

fn record_token(
    counts: &mut std::collections::BTreeMap<String, u32>,
    token: &mut String,
    max_terms: usize,
) {
    let trimmed = token.trim_matches(|ch| ch == '-' || ch == '_');
    let is_salient = trimmed.chars().count() >= 3
        && trimmed.chars().count() <= 48
        && !trimmed.chars().all(|ch| ch.is_ascii_digit())
        && !STOP_WORDS.contains(&trimmed);
    if is_salient {
        if let Some(existing) = counts.get_mut(trimmed) {
            *existing = existing.saturating_add(1);
        } else if counts.len() < max_terms {
            counts.insert(trimmed.to_owned(), 1);
        }
    }
    token.clear();
}

/// Return a bounded single-line plain-text snippet of at most `max_chars`
/// characters, preserving UTF-8 boundaries.
pub(super) fn bounded_snippet(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut char_count = 0_usize;
    let mut prev_space = true;
    for ch in text.chars() {
        let normalized = if ch.is_whitespace() { ' ' } else { ch };
        if normalized == ' ' && prev_space {
            continue;
        }
        prev_space = normalized == ' ';
        if char_count >= max_chars {
            out.push('…');
            break;
        }
        out.push(normalized);
        char_count = char_count.saturating_add(1);
    }
    out.trim_end().to_owned()
}

/// Read retained UTF-8 source text for `source_pin` through a retention-fenced
/// view, returning `None` if suppressed, unavailable, non-UTF-8, or over bound.
pub(super) fn read_bounded_source_text(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    pin: mneme_core::SourcePin,
    max_bytes: usize,
) -> Option<String> {
    let source = view.source_at(pin.source(), pin.revision()).ok()?;
    if source.record.scope != *scope {
        return None;
    }
    if view
        .suppression_for(&source.record)
        .is_some_and(|suppression| suppression.mode == mneme_store::SuppressionMode::Forgotten)
    {
        return None;
    }
    match view.source_status_for(&source).ok()? {
        mneme_memory::SourceStatus::Retained(bytes) => {
            if bytes.len() <= max_bytes {
                String::from_utf8(bytes).ok()
            } else {
                let prefix = bytes.get(..max_bytes)?;
                Some(String::from_utf8_lossy(prefix).into_owned())
            }
        }
        mneme_memory::SourceStatus::Pruned
        | mneme_memory::SourceStatus::Erased
        | mneme_memory::SourceStatus::Inaccessible(_)
        | mneme_memory::SourceStatus::Corrupt(_) => None,
    }
}

/// Saturating `u32` count of items yielded by an iterator.
pub(super) fn count_u32<T>(iter: impl Iterator<Item = T>) -> u32 {
    iter.fold(0_u32, |total, _| total.saturating_add(1))
}

/// Saturating `u32` conversion of a slice length.
#[allow(unknown_lints, fallible_int_fallback)] // display counts saturate; no on-screen count reaches u32::MAX
pub(super) fn len_u32(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX)
}

/// Saturating `u64` conversion of a byte length.
#[allow(unknown_lints, fallible_int_fallback)] // usize is at most 64 bits on every supported target
pub(super) fn len_u64(len: usize) -> u64 {
    u64::try_from(len).unwrap_or(u64::MAX)
}

/// Extract a bounded `usize` limit from a `u32` caller bound.
#[allow(unknown_lints, fallible_int_fallback)] // usize is at least 32 bits on every supported target
pub(super) fn bounded_usize(value: u32, default: u32, max: u32) -> usize {
    let effective = if value == 0 { default } else { value.min(max) };
    usize::try_from(effective).unwrap_or(usize::MAX)
}
