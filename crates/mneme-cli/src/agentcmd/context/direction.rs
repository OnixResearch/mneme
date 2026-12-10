//! Active project direction and its open questions, projected strictly
//! read-only from the shared pin of the context compiler.
//!
//! Nothing here opens a workspace: profiles, answers and every pinned input
//! are read from the pinned scope-filtered view, and the human attribution of
//! an answer from the pinned read-only handle's commit history. No DDL, no
//! migration, no writable handle and no eligibility guard on a writable
//! handle. The rules mirror the desktop direction context boundary
//! (`mneme-desktop` `model::direction`): a profile is listed only while every
//! record it pins still reads exactly as pinned (nested episode, checkpoint
//! and investigation inputs included); an answer counts only when its
//! canonical human-operator commit attributes it; and questions are cued only
//! when answer coverage is complete, closing a question exactly one attributed
//! choice answers. An attributed answer the compiler cannot decode or
//! validate leaves coverage incomplete, exactly like unreadable history: what
//! the operator answered is unknown, so no question is cued again.

/// The projected direction items and what the projection withheld.
#[derive(Default)]
pub(super) struct Projection {
    pub(super) items: Vec<serde_json::Value>,
    /// Counted omissions under the `direction` section, by reason.
    pub(super) omitted: std::collections::BTreeMap<&'static str, u64>,
    /// Coverage that is missing without a countable item.
    pub(super) gaps: std::collections::BTreeSet<&'static str>,
}

const PROFILE_TYPE: &str = "mneme-project-direction-v1";
const ANSWER_TYPE: &str = "mneme-direction-answer-v1";
const RESEARCH_TYPE: &str = "research-investigation";
const JSON_PROPERTY: &str = "direction-json";
const HUMAN_ACTORS: [&str; 2] = ["desktop-user", "local-operator"];
const MAX_DIRECTIONS: usize = 4;
const MAX_RESEARCH_INPUTS: usize = 512;

type Pinned = super::super::pinned::Snapshot;
type Pin = mneme_notes::direction::Pin;

/// Project the scope's active direction profiles with their open questions.
/// `handoff_scope` is the narrower identity an answer must name to apply.
pub(super) fn project(
    pinned: &Pinned,
    scope: &mneme_core::ScopeId,
    handoff_scope: &str,
) -> Projection {
    let mut projection = Projection::default();
    let profiles = profiles(pinned, scope, &mut projection);
    let answers = answers(pinned, scope, &mut projection);
    debug_assert!(profiles.len() <= MAX_DIRECTIONS);
    for (pin, profile) in &profiles {
        let item = item(
            &Selection {
                pinned,
                scope,
                handoff_scope,
                answers: &answers,
            },
            pin,
            profile,
            &mut projection,
        );
        projection.items.push(item);
    }
    debug_assert_eq!(projection.items.len(), profiles.len());
    projection
}

impl Projection {
    fn omit(&mut self, reason: &'static str, count: u64) {
        if count == 0 {
            return;
        }
        let total = self.omitted.entry(reason).or_insert(0);
        *total = total.saturating_add(count);
    }
}

/// The eligible, safe profiles of the scope in pin order, at most
/// `MAX_DIRECTIONS`. An unreadable profile and one whose pins no longer read
/// exactly as pinned are counted, never shown.
fn profiles(
    pinned: &Pinned,
    scope: &mneme_core::ScopeId,
    projection: &mut Projection,
) -> Vec<(Pin, mneme_notes::direction::Profile)> {
    let view = &pinned.view;
    let mut found = Vec::with_capacity(MAX_DIRECTIONS);
    for record in &view.snapshot().records {
        if !is_type(record, PROFILE_TYPE) || !eligible(view, record, scope) {
            continue;
        }
        let Some(profile) = decode::<mneme_notes::direction::Profile>(record, PROFILE_TYPE)
            .filter(|profile| profile.validate().is_ok())
        else {
            projection.omit("direction_profile_unreadable", 1);
            continue;
        };
        if !profile
            .pins()
            .iter()
            .all(|pin| resolve(view, pin, scope).is_some())
        {
            projection.omit("direction_profile_withheld", 1);
            continue;
        }
        if found.len() == MAX_DIRECTIONS {
            // At least one more profile exists; no count is invented.
            projection.gaps.insert("direction:direction_limit");
            break;
        }
        found.push((Pin::of(record), profile));
    }
    found.sort_by(|left, right| left.0.cmp(&right.0));
    debug_assert!(found.len() <= MAX_DIRECTIONS);
    debug_assert!(found.windows(2).all(|pair| pair[0].0 <= pair[1].0));
    found
}

/// Attributed human answers of the scope, and whether coverage is complete.
struct Answers {
    recorded: Vec<mneme_notes::direction::Answer>,
    complete: bool,
}

fn answers(pinned: &Pinned, scope: &mneme_core::ScopeId, projection: &mut Projection) -> Answers {
    let view = &pinned.view;
    let mut answers = Answers {
        recorded: Vec::new(),
        complete: true,
    };
    let mut total_bytes = 0usize;
    for record in &view.snapshot().records {
        if !is_type(record, ANSWER_TYPE) || !eligible(view, record, scope) {
            continue;
        }
        match human_attributed(&pinned.workspace, record) {
            Some(true) => {}
            Some(false) => {
                projection.omit("answer_unattributed", 1);
                continue;
            }
            None => {
                answers.complete = false;
                continue;
            }
        }
        let Some(answer) = decode::<mneme_notes::direction::Answer>(record, ANSWER_TYPE)
            .filter(|answer| answer.validate().is_ok())
        else {
            projection.omit("answer_unreadable", 1);
            answers.complete = false;
            continue;
        };
        let answer_bytes = property(record, JSON_PROPERTY).map_or(0, str::len);
        if answers.recorded.len() >= mneme_notes::direction::selection::MAX_ITEMS
            || answer_bytes
                > mneme_notes::direction::selection::MAX_BYTES.saturating_sub(total_bytes)
        {
            answers.complete = false;
            continue;
        }
        total_bytes = total_bytes.saturating_add(answer_bytes);
        answers.recorded.push(answer);
    }
    debug_assert!(answers.recorded.len() <= mneme_notes::direction::selection::MAX_ITEMS);
    debug_assert!(total_bytes <= mneme_notes::direction::selection::MAX_BYTES);
    answers
}

/// Whether the canonical commit that introduced `record` names the human
/// operator the answer claims, read from the pinned read-only handle; `None`
/// when the history cannot be read.
fn human_attributed(
    workspace: &mneme_store::Workspace,
    record: &mneme_core::RecordEnvelope,
) -> Option<bool> {
    let Some(claimed) = property(record, "actor") else {
        return Some(false);
    };
    if !HUMAN_ACTORS.contains(&claimed) {
        return Some(false);
    }
    let page = workspace
        .record_revision_commits(record.record_id, None)
        .ok()?;
    Some(
        page.entries
            .iter()
            .any(|entry| entry.record == *record && entry.commit.actor == claimed),
    )
}

/// What one profile's item is selected against.
struct Selection<'a> {
    pinned: &'a Pinned,
    scope: &'a mneme_core::ScopeId,
    handoff_scope: &'a str,
    answers: &'a Answers,
}

fn item(
    selection: &Selection<'_>,
    pin: &Pin,
    profile: &mneme_notes::direction::Profile,
    projection: &mut Projection,
) -> serde_json::Value {
    let is_complete = selection.answers.complete;
    let mut questions = if is_complete {
        profile.questions.clone()
    } else {
        // Preference resolution is unknown: no question is cued again.
        for _ in &profile.questions {
            projection.omit("question_withheld", 1);
        }
        projection.gaps.insert("direction:answers_incomplete");
        Vec::new()
    };
    // Conflicting attributed answers leave the question open.
    questions.retain(|question| {
        let choices = selection
            .answers
            .recorded
            .iter()
            .filter(|answer| answer.applies(&pin.record, question, selection.handoff_scope))
            .filter(|answer| {
                answer.question.validity.iter().all(|validity| {
                    resolve(&selection.pinned.view, validity, selection.scope).is_some()
                })
            })
            .map(|answer| &answer.selected)
            .collect::<std::collections::BTreeSet<_>>();
        choices.len() != 1
    });
    debug_assert!(questions.len() <= profile.questions.len());
    if !is_complete {
        debug_assert!(questions.is_empty());
    }
    let questions = questions
        .iter()
        .map(|question| {
            serde_json::json!({
                "id": question.id,
                "choice": question.choice,
                "options": question.options,
                "recommendation": question.recommendation,
                "meanwhile": question.meanwhile,
            })
        })
        .collect::<Vec<_>>();
    serde_json::json!({
        "data_only": true,
        "direction": pin,
        "profile": { "objective": profile.objective, "interpretation": profile.interpretation },
        "open_questions": questions,
        "answers_complete": is_complete,
    })
}

fn is_type(record: &mneme_core::RecordEnvelope, kind: &str) -> bool {
    record.kind == mneme_core::RecordKind::Entity
        && record
            .payload
            .get("entity-type")
            .and_then(mneme_core::Value::as_symbol)
            .is_some_and(|symbol| symbol.as_str() == kind)
}

fn property<'a>(record: &'a mneme_core::RecordEnvelope, key: &str) -> Option<&'a str> {
    record
        .payload
        .get("properties")?
        .as_dictionary()?
        .get(&mneme_core::Value::symbol(key))?
        .as_string()
}

fn decode<T: serde::de::DeserializeOwned>(
    record: &mneme_core::RecordEnvelope,
    kind: &str,
) -> Option<T> {
    if !is_type(record, kind) {
        return None;
    }
    let json = property(record, JSON_PROPERTY)?;
    if json.len() > mneme_notes::direction::MAX_PROFILE_BYTES {
        return None;
    }
    serde_json::from_str(json).ok()
}

/// In the scope, unsuppressed, not withdrawn, and current without being
/// retracted or superseded.
fn eligible(
    view: &mneme_memory::View,
    record: &mneme_core::RecordEnvelope,
    scope: &mneme_core::ScopeId,
) -> bool {
    if record.scope != *scope
        || view.suppression_for(record).is_some()
        || view.is_withdrawn(record.record_id)
    {
        return false;
    }
    let Ok(current) = view.record(record.record_id) else {
        return false;
    };
    current.scope == *scope
        && view.suppression_for(current).is_none()
        && !matches!(
            current.assertion_lifecycle(),
            Some(mneme_core::Lifecycle::Retracted | mneme_core::Lifecycle::Superseded)
        )
}

/// The current record `pin` names, while it reads exactly as pinned and every
/// input it transitively depends on is current and eligible.
fn resolve<'v>(
    view: &'v mneme_memory::View,
    pin: &Pin,
    scope: &mneme_core::ScopeId,
) -> Option<&'v mneme_core::RecordEnvelope> {
    pin.validate().ok()?;
    let record = view
        .record(mneme_core::RecordId::from_hex(&pin.record).ok()?)
        .ok()?;
    if !eligible(view, record, scope) || Pin::of(record) != *pin {
        return None;
    }
    inputs_current(view, record, scope).then_some(record)
}

/// Every authored input reachable from `root` is current and eligible,
/// within the desktop boundary's visit bound.
fn inputs_current(
    view: &mneme_memory::View,
    root: &mneme_core::RecordEnvelope,
    scope: &mneme_core::ScopeId,
) -> bool {
    let mut pending = vec![root];
    let mut seen = std::collections::BTreeSet::new();
    while let Some(record) = pending.pop() {
        if !seen.insert(record.record_id) {
            continue;
        }
        if seen.len() > mneme_notes::direction::selection::MAX_VISITS {
            return false;
        }
        let Some(inputs) = direct_inputs(view, record, scope) else {
            return false;
        };
        pending.extend(inputs);
    }
    true
}

/// The authored inputs one record depends on, each current and eligible:
/// a profile's pins, an episode's source and related records, a checkpoint's
/// episodes and outcomes, or an investigation's typed inputs.
fn direct_inputs<'v>(
    view: &'v mneme_memory::View,
    record: &mneme_core::RecordEnvelope,
    scope: &mneme_core::ScopeId,
) -> Option<Vec<&'v mneme_core::RecordEnvelope>> {
    if is_type(record, PROFILE_TYPE) {
        return profile_inputs(view, record, scope);
    }
    let references = authored_references(record)?;
    let named = references.len();
    let inputs = references
        .into_iter()
        .map(|reference| current_input(view, reference, scope))
        .collect::<Option<Vec<_>>>()?;
    debug_assert_eq!(inputs.len(), named);
    debug_assert!(inputs.iter().all(|input| input.scope == *scope));
    Some(inputs)
}

/// A profile's pinned records, which must still read exactly as pinned.
fn profile_inputs<'v>(
    view: &'v mneme_memory::View,
    record: &mneme_core::RecordEnvelope,
    scope: &mneme_core::ScopeId,
) -> Option<Vec<&'v mneme_core::RecordEnvelope>> {
    let profile = decode::<mneme_notes::direction::Profile>(record, PROFILE_TYPE)?;
    profile
        .pins()
        .into_iter()
        .map(|pin| {
            let target = view
                .record(mneme_core::RecordId::from_hex(&pin.record).ok()?)
                .ok()?;
            (eligible(view, target, scope) && Pin::of(target) == *pin).then_some(target)
        })
        .collect()
}

/// The typed references one record's authored inputs are named by: an
/// episode's source and related records, a checkpoint's episodes and
/// outcomes, an investigation's bounded input inventory. Every record kind is
/// named, so a new kind cannot silently lose its inputs.
fn authored_references(record: &mneme_core::RecordEnvelope) -> Option<Vec<&mneme_core::Value>> {
    if is_type(record, RESEARCH_TYPE) {
        let inputs = inventory(record, "research-inputs")?;
        return (inputs.len() <= MAX_RESEARCH_INPUTS).then(|| inputs.iter().collect());
    }
    let references: Vec<&mneme_core::Value> = match record.kind {
        mneme_core::RecordKind::Episode => {
            let related = record
                .payload
                .get("related")
                .and_then(mneme_core::Value::as_set);
            record
                .payload
                .get("source")
                .into_iter()
                .chain(related.into_iter().flatten())
                .collect()
        }
        mneme_core::RecordKind::Checkpoint => inventory(record, "episodes")?
            .iter()
            .chain(inventory(record, "verified-outcomes")?)
            .collect(),
        mneme_core::RecordKind::Entity
        | mneme_core::RecordKind::Relation
        | mneme_core::RecordKind::Document
        | mneme_core::RecordKind::SourceRevision
        | mneme_core::RecordKind::Assertion
        | mneme_core::RecordKind::Evidence
        | mneme_core::RecordKind::Derivation
        | mneme_core::RecordKind::Proposal
        | mneme_core::RecordKind::Decision
        | mneme_core::RecordKind::RetentionDirective
        | mneme_core::RecordKind::DocumentBinding
        | mneme_core::RecordKind::DocumentAnchor
        | mneme_core::RecordKind::Comment
        | mneme_core::RecordKind::RecognitionRun
        | mneme_core::RecordKind::RecognitionSegment
        | mneme_core::RecordKind::OracleVerdict => Vec::new(),
    };
    let is_referencing_kind = matches!(
        record.kind,
        mneme_core::RecordKind::Episode | mneme_core::RecordKind::Checkpoint
    );
    if !is_referencing_kind {
        debug_assert!(references.is_empty());
    }
    debug_assert!(!is_type(record, PROFILE_TYPE));
    Some(references)
}

fn inventory<'r>(
    record: &'r mneme_core::RecordEnvelope,
    field: &str,
) -> Option<&'r std::collections::BTreeSet<mneme_core::Value>> {
    record
        .payload
        .get(field)
        .and_then(mneme_core::Value::as_set)
}

/// The current, eligible record one typed local or pinned reference names,
/// while it keeps the kind and (when pinned) the revision it names.
fn current_input<'v>(
    view: &'v mneme_memory::View,
    input: &mneme_core::Value,
    scope: &mneme_core::ScopeId,
) -> Option<&'v mneme_core::RecordEnvelope> {
    let reference = mneme_core::Reference::from_value(input, &mneme_core::Path::root()).ok()?;
    let (id, revision, kind) = match reference {
        mneme_core::Reference::Local { target, kind } => (target, None, kind),
        mneme_core::Reference::Pinned {
            target,
            revision,
            kind,
        } => (target, Some(revision), kind),
        mneme_core::Reference::External { .. } | mneme_core::Reference::Unresolved { .. } => {
            return None;
        }
    };
    let target = view.record(id).ok()?;
    let is_same =
        target.kind == kind && revision.is_none_or(|revision| revision == target.revision_id);
    (eligible(view, target, scope) && is_same).then_some(target)
}
