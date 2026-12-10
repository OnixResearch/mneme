//! Capability #6: Belief Weather Map timeline strip for the epistemic scrubber.
//!
//! Walks committed workspace revisions strictly read-only, samples
//! deterministically when the window exceeds `max_steps` (always keeping both
//! endpoints), honors current eligibility generation and active suppressions,
//! and diffs assertion lifecycles & conflict counts across steps to produce
//! ignited / promoted / disputed / retracted weather markers.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use super::{bounded_usize, len_u32, load_scoped_view_at, open_read_only};
use crate::model::UiError;

/// Default maximum sampled revisions in one Belief Weather Map strip.
pub const DEFAULT_MAX_STEPS: u32 = 64;
/// Hard ceiling on sampled revisions in one Belief Weather Map strip.
pub const MAX_WEATHER_STEPS: u32 = 256;
/// Maximum transition events retained per category per step.
const MAX_EVENTS_PER_STEP: usize = 32;
/// Maximum triggering documents retained per step.
const MAX_TRIGGER_DOCS_PER_STEP: usize = 16;

/// Request for [`compute_weather_map`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeatherRequest {
    pub root: PathBuf,
    pub scope: mneme_core::ScopeId,
    pub from_sequence: Option<u64>,
    pub to_sequence: Option<u64>,
    pub max_steps: u32,
}

/// Dominant epistemic weather indicator for one revision marker on the strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeatherCondition {
    Calm,
    Ignited,
    Promoted,
    Disputed,
    Retracted,
    Storm,
}

impl WeatherCondition {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Calm => "calm",
            Self::Ignited => "ignited",
            Self::Promoted => "promoted",
            Self::Disputed => "disputed",
            Self::Retracted => "retracted",
            Self::Storm => "storm",
        }
    }
}

/// One assertion lifecycle transition observed at a weather step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeatherEvent {
    pub record_id: mneme_core::RecordId,
    pub subject: mneme_core::RecordId,
    pub predicate: String,
    pub value: String,
}

/// One document added or updated at a weather step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeatherTriggerDoc {
    pub document_id: mneme_core::RecordId,
    pub path: Option<String>,
    pub title: String,
}

/// One sampled revision step on the Belief Weather Map timeline strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeatherStep {
    pub ordinal: u32,
    pub sequence: u64,
    pub revision: mneme_core::WorkspaceRevisionId,
    pub committed_at_ns: i64,
    pub actor: String,
    pub condition: WeatherCondition,
    pub active_documents: u32,
    pub active_assertions: u32,
    pub accepted_count: u32,
    pub proposed_count: u32,
    pub disputed_count: u32,
    pub retracted_count: u32,
    pub conflict_count: u32,
    pub ignited: Vec<WeatherEvent>,
    pub promoted: Vec<WeatherEvent>,
    pub disputed: Vec<WeatherEvent>,
    pub retracted: Vec<WeatherEvent>,
    pub triggering_documents: Vec<WeatherTriggerDoc>,
}

/// Aggregate weather statistics across the sampled timeline window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WeatherSummary {
    pub total_steps: u32,
    pub total_ignited: u32,
    pub total_promoted: u32,
    pub total_disputed: u32,
    pub total_retracted: u32,
    pub peak_conflicts: u32,
    pub sampled: bool,
}

/// Complete Belief Weather Map timeline strip for one authorized scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BeliefWeatherMap {
    pub scope: mneme_core::ScopeId,
    pub head_revision: mneme_core::WorkspaceRevisionId,
    pub head_sequence: u64,
    pub steps: Vec<WeatherStep>,
    pub summary: WeatherSummary,
}

#[derive(Clone)]
struct AssertionState {
    lifecycle: mneme_core::Lifecycle,
    is_withdrawn: bool,
    is_conflicted: bool,
    event: WeatherEvent,
}

struct StepSnapshot {
    assertions: BTreeMap<mneme_core::RecordId, AssertionState>,
    documents: BTreeMap<mneme_core::RecordId, (mneme_core::RevisionId, WeatherTriggerDoc)>,
    accepted_count: u32,
    proposed_count: u32,
    disputed_count: u32,
    retracted_count: u32,
    conflict_count: u32,
}

/// Compute a strictly read-only Belief Weather Map timeline strip for
/// `request.scope`.
pub fn compute_weather_map(request: &WeatherRequest) -> Result<BeliefWeatherMap, UiError> {
    let workspace = open_read_only(&request.root)?;
    let head_sequence = workspace.current_sequence()?;
    let head_revision = workspace.current_revision()?;

    let to_seq = request
        .to_sequence
        .unwrap_or(head_sequence)
        .min(head_sequence);
    let from_seq = request.from_sequence.unwrap_or(0).min(to_seq);
    let max_steps = bounded_usize(request.max_steps, DEFAULT_MAX_STEPS, MAX_WEATHER_STEPS);

    let (sequences, sampled) = sample_sequences(from_seq, to_seq, max_steps);
    let mut revisions_by_seq: Vec<(u64, mneme_core::WorkspaceRevisionId)> =
        Vec::with_capacity(sequences.len());
    let mut rev_set = BTreeSet::new();
    for seq in sequences {
        if let Some(rev) = workspace.revision_at_sequence(seq)? {
            revisions_by_seq.push((seq, rev));
            rev_set.insert(rev);
        }
    }
    let commits = workspace.revision_commits_for(&rev_set)?;

    let mut steps = Vec::with_capacity(revisions_by_seq.len());
    let mut summary = WeatherSummary {
        sampled,
        ..WeatherSummary::default()
    };
    let mut previous: Option<StepSnapshot> = None;

    for (idx, (sequence, revision)) in revisions_by_seq.into_iter().enumerate() {
        let commit_info = commits.get(&revision);
        let committed_at_ns = commit_info.map_or(0, |commit| commit.committed_at_ns);
        let actor = commit_info.map_or_else(String::new, |commit| commit.actor.clone());

        let view = load_scoped_view_at(&workspace, &request.scope, Some(revision))?;
        let current = capture_step_snapshot(&view, &request.scope, committed_at_ns);
        let transitions = diff_step_snapshots(previous.as_ref(), &current);

        let condition = classify_weather_condition(&transitions, current.conflict_count);

        summary.total_steps = summary.total_steps.saturating_add(1);
        summary.total_ignited = summary
            .total_ignited
            .saturating_add(len_u32(transitions.ignited.len()));
        summary.total_promoted = summary
            .total_promoted
            .saturating_add(len_u32(transitions.promoted.len()));
        summary.total_disputed = summary
            .total_disputed
            .saturating_add(len_u32(transitions.disputed.len()));
        summary.total_retracted = summary
            .total_retracted
            .saturating_add(len_u32(transitions.retracted.len()));
        summary.peak_conflicts = summary.peak_conflicts.max(current.conflict_count);

        steps.push(WeatherStep {
            ordinal: len_u32(idx.saturating_add(1)),
            sequence,
            revision,
            committed_at_ns,
            actor,
            condition,
            active_documents: len_u32(current.documents.len()),
            active_assertions: len_u32(current.assertions.len()),
            accepted_count: current.accepted_count,
            proposed_count: current.proposed_count,
            disputed_count: current.disputed_count,
            retracted_count: current.retracted_count,
            conflict_count: current.conflict_count,
            ignited: transitions.ignited,
            promoted: transitions.promoted,
            disputed: transitions.disputed,
            retracted: transitions.retracted,
            triggering_documents: transitions.triggering_documents,
        });
        previous = Some(current);
    }

    Ok(BeliefWeatherMap {
        scope: request.scope.clone(),
        head_revision,
        head_sequence,
        steps,
        summary,
    })
}

/// Sample `[from..=to]` deterministically with at most `max_steps` entries,
/// always preserving both `from` and `to`.
pub(super) fn sample_sequences(from: u64, to: u64, max_steps: usize) -> (Vec<u64>, bool) {
    let cap = max_steps.max(1);
    let span = to.saturating_sub(from);
    let total = span.saturating_add(1);
    let cap_u64 = u64::try_from(cap).unwrap_or(u64::MAX);
    if total <= cap_u64 {
        return ((from..=to).collect(), false);
    }
    if cap == 1 {
        return (vec![to], true);
    }
    let slots = cap_u64.saturating_sub(1).max(1);
    let mut result = Vec::with_capacity(cap);
    for step_u64 in 0..cap_u64 {
        let offset = u128::from(span)
            .saturating_mul(u128::from(step_u64))
            .checked_div(u128::from(slots))
            .unwrap_or(0);
        let offset_u64 = u64::try_from(offset).unwrap_or(span);
        let seq = from.saturating_add(offset_u64).min(to);
        if result.last().copied() != Some(seq) {
            result.push(seq);
        }
    }
    if result.last().copied() != Some(to) {
        result.push(to);
    }
    (result, true)
}

fn capture_step_snapshot(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    committed_at_ns: i64,
) -> StepSnapshot {
    let belief_query = mneme_memory::BeliefView {
        scope: scope.clone(),
        at: mneme_core::Timestamp::from_nanos(committed_at_ns),
        include_hypothetical: false,
        include_disputed: true,
    };
    let conflict_groups = view.conflicts(&belief_query).unwrap_or_default();
    let conflict_count = len_u32(conflict_groups.len());
    let conflicted_ids: BTreeSet<mneme_core::RecordId> = conflict_groups
        .into_iter()
        .flat_map(|group| group.assertions.into_iter().map(|a| a.record.record_id))
        .collect();

    let mut assertions = BTreeMap::new();
    let mut documents = BTreeMap::new();
    let mut accepted_count = 0_u32;
    let mut proposed_count = 0_u32;
    let mut disputed_count = 0_u32;
    let mut retracted_count = 0_u32;

    for record in &view.snapshot().records {
        if record.scope != *scope {
            continue;
        }
        let suppression = view.suppression_for(record);
        if suppression.is_some_and(|s| s.mode == mneme_store::SuppressionMode::Forgotten) {
            continue;
        }
        let is_withdrawn =
            suppression.is_some_and(|s| s.mode == mneme_store::SuppressionMode::Withdrawn);

        match record.kind {
            mneme_core::RecordKind::Assertion => {
                let Ok(assertion) = mneme_memory::AssertionView::parse(record.clone()) else {
                    continue;
                };
                let is_conflicted = conflicted_ids.contains(&record.record_id);
                if is_withdrawn {
                    retracted_count = retracted_count.saturating_add(1);
                } else {
                    match assertion.lifecycle {
                        mneme_core::Lifecycle::Accepted => {
                            accepted_count = accepted_count.saturating_add(1);
                        }
                        mneme_core::Lifecycle::Proposed => {
                            proposed_count = proposed_count.saturating_add(1);
                        }
                        mneme_core::Lifecycle::Disputed => {
                            disputed_count = disputed_count.saturating_add(1);
                        }
                        mneme_core::Lifecycle::Retracted | mneme_core::Lifecycle::Superseded => {
                            retracted_count = retracted_count.saturating_add(1);
                        }
                    }
                }
                let event = WeatherEvent {
                    record_id: record.record_id,
                    subject: assertion.subject,
                    predicate: assertion.predicate,
                    value: mneme_core::text::render(&assertion.value),
                };
                assertions.insert(
                    record.record_id,
                    AssertionState {
                        lifecycle: assertion.lifecycle,
                        is_withdrawn,
                        is_conflicted,
                        event,
                    },
                );
            }
            mneme_core::RecordKind::Document => {
                let Ok(doc) = mneme_doc::DocumentView::parse(record.clone()) else {
                    continue;
                };
                documents.insert(
                    record.record_id,
                    (
                        record.revision_id,
                        WeatherTriggerDoc {
                            document_id: record.record_id,
                            path: doc.path,
                            title: doc.title,
                        },
                    ),
                );
            }
            _ => {}
        }
    }

    StepSnapshot {
        assertions,
        documents,
        accepted_count,
        proposed_count,
        disputed_count,
        retracted_count,
        conflict_count,
    }
}

struct StepTransitions {
    ignited: Vec<WeatherEvent>,
    promoted: Vec<WeatherEvent>,
    disputed: Vec<WeatherEvent>,
    retracted: Vec<WeatherEvent>,
    triggering_documents: Vec<WeatherTriggerDoc>,
}

fn diff_step_snapshots(previous: Option<&StepSnapshot>, current: &StepSnapshot) -> StepTransitions {
    let mut ignited = Vec::new();
    let mut promoted = Vec::new();
    let mut disputed = Vec::new();
    let mut retracted = Vec::new();
    let mut triggering_documents = Vec::new();

    for (id, state) in &current.assertions {
        let prev = previous.and_then(|snap| snap.assertions.get(id));
        match prev {
            None => {
                push_event(&mut ignited, state.event.clone());
                if !state.is_withdrawn && state.lifecycle == mneme_core::Lifecycle::Accepted {
                    push_event(&mut promoted, state.event.clone());
                }
                if !state.is_withdrawn
                    && (state.lifecycle == mneme_core::Lifecycle::Disputed || state.is_conflicted)
                {
                    push_event(&mut disputed, state.event.clone());
                }
                if is_retracted_state(state) {
                    push_event(&mut retracted, state.event.clone());
                }
            }
            Some(old) => {
                if !state.is_withdrawn
                    && state.lifecycle == mneme_core::Lifecycle::Accepted
                    && (old.is_withdrawn || old.lifecycle != mneme_core::Lifecycle::Accepted)
                {
                    push_event(&mut promoted, state.event.clone());
                }
                let now_disputed = !state.is_withdrawn
                    && (state.lifecycle == mneme_core::Lifecycle::Disputed || state.is_conflicted);
                let was_disputed = !old.is_withdrawn
                    && (old.lifecycle == mneme_core::Lifecycle::Disputed || old.is_conflicted);
                if now_disputed && !was_disputed {
                    push_event(&mut disputed, state.event.clone());
                }
                if is_retracted_state(state) && !is_retracted_state(old) {
                    push_event(&mut retracted, state.event.clone());
                }
            }
        }
    }

    for (doc_id, (rev_id, doc_info)) in &current.documents {
        let changed = match previous.and_then(|snap| snap.documents.get(doc_id)) {
            None => true,
            Some((old_rev, _)) => old_rev != rev_id,
        };
        if changed && triggering_documents.len() < MAX_TRIGGER_DOCS_PER_STEP {
            triggering_documents.push(doc_info.clone());
        }
    }

    StepTransitions {
        ignited,
        promoted,
        disputed,
        retracted,
        triggering_documents,
    }
}

fn is_retracted_state(state: &AssertionState) -> bool {
    state.is_withdrawn
        || matches!(
            state.lifecycle,
            mneme_core::Lifecycle::Retracted | mneme_core::Lifecycle::Superseded
        )
}

fn classify_weather_condition(
    transitions: &StepTransitions,
    conflict_count: u32,
) -> WeatherCondition {
    let has_dispute = !transitions.disputed.is_empty() || conflict_count > 0;
    let has_retract = !transitions.retracted.is_empty();
    if has_dispute && has_retract {
        WeatherCondition::Storm
    } else if !transitions.disputed.is_empty() {
        WeatherCondition::Disputed
    } else if has_retract {
        WeatherCondition::Retracted
    } else if !transitions.promoted.is_empty() {
        WeatherCondition::Promoted
    } else if !transitions.ignited.is_empty() {
        WeatherCondition::Ignited
    } else {
        WeatherCondition::Calm
    }
}

fn push_event(list: &mut Vec<WeatherEvent>, event: WeatherEvent) {
    if list.len() < MAX_EVENTS_PER_STEP {
        list.push(event);
    }
}
