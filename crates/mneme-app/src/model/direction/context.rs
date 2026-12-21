use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    pub version: u32,
    pub direction: String,
    pub direction_revision: Option<String>,
    pub problem: String,
    pub at: String,
    pub handoff_scope: String,
    pub policy: String,
    pub limits: mneme_notes::direction::selection::Limits,
    /// Caller-observed selection signals, never evidence or accepted state.
    pub exposure: Vec<mneme_notes::direction::selection::Exposure>,
    pub current_work: Option<mneme_notes::direction::NativeRef>,
    /// A requested comparison target, not an attestation of current host state.
    pub requested_subject: Option<mneme_notes::direction::Subject>,
}

impl Query {
    pub fn new(direction: String, problem: String, at: String, handoff_scope: String) -> Self {
        Self {
            version: 1,
            direction,
            direction_revision: None,
            problem,
            at,
            handoff_scope,
            policy: mneme_notes::direction::selection::POLICY.to_owned(),
            limits: mneme_notes::direction::selection::Limits::STANDARD,
            exposure: Vec::new(),
            current_work: None,
            requested_subject: None,
        }
    }

    fn validate(&self) -> Result<mneme_core::Timestamp, crate::model::UiError> {
        if self.version != 1
            || self.policy != mneme_notes::direction::selection::POLICY
            || self.exposure.len() > 128
        {
            return Err(crate::model::direction::invalid(
                "unsupported direction context version/policy/exposure bound",
            ));
        }
        crate::model::direction::record_id(&self.direction)?;
        if let Some(revision) = &self.direction_revision {
            mneme_core::RevisionId::from_hex(revision).map_err(crate::model::direction::invalid)?;
        }
        for value in [&self.problem, &self.handoff_scope] {
            if value.trim().is_empty() || value.len() > 4096 {
                return Err(crate::model::direction::invalid(
                    "context choice/scope must contain 1–4096 bytes",
                ));
            }
        }
        self.limits
            .validate()
            .map_err(crate::model::direction::invalid)?;
        let mut exposures = std::collections::BTreeSet::new();
        for exposure in &self.exposure {
            exposure
                .pin
                .validate()
                .map_err(crate::model::direction::invalid)?;
            if !exposures.insert(&exposure.pin) {
                return Err(crate::model::direction::invalid(
                    "duplicate exposure identity",
                ));
            }
        }
        if let Some(work) = &self.current_work {
            work.validate().map_err(crate::model::direction::invalid)?;
        }
        if let Some(subject) = &self.requested_subject {
            subject
                .validate()
                .map_err(crate::model::direction::invalid)?;
        }
        mneme_core::Timestamp::parse(&self.at).map_err(crate::model::direction::invalid)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordedAnswer {
    pub pin: mneme_notes::direction::Pin,
    pub actor: String,
    pub answer: mneme_notes::direction::Answer,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecallObservation {
    pub execution: String,
    pub coverage: String,
    pub returned_items: u64,
    pub returned_bytes: u64,
    pub work_used: u64,
    pub work_limit: u64,
    pub elapsed_ms: u64,
    pub elapsed_limit_ms: u64,
    pub preparation_work: Option<u64>,
    pub preparation_unit: Option<String>,
    pub modes: Vec<RecallMode>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecallMode {
    pub mode: String,
    pub execution: String,
    pub revision: Option<String>,
    pub index_version: Option<String>,
    pub index_complete: bool,
    pub indexed_documents: usize,
    pub skipped_documents: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format: String,
    pub version: u32,
    pub query: Query,
    pub workspace: String,
    pub workspace_digest: String,
    pub generation: u64,
    pub scope: String,
    pub direction: mneme_notes::direction::Pin,
    pub profile: Option<mneme_notes::direction::Profile>,
    pub selected: mneme_notes::direction::selection::Selected,
    pub impacts: Vec<mneme_notes::direction::Impact>,
    pub answers: Vec<RecordedAnswer>,
    pub answers_complete: bool,
    pub questions: Vec<mneme_notes::direction::Question>,
    pub recall: RecallObservation,
    pub semantic_identity: String,
    /// Compact semantic JSON bytes, including this field. Pretty-printing,
    /// transport framing and export whitespace are not included in this unit.
    pub serialized_bytes: usize,
    pub non_claims: Vec<String>,
}

pub(super) fn profile_safe(
    view: &mneme_memory::View,
    profile: &mneme_notes::direction::Profile,
    scope: &mneme_core::ScopeId,
) -> bool {
    profile
        .pins()
        .iter()
        .all(|pin| crate::model::direction::records::resolve(view, pin, scope).is_ok())
}

struct Builder<'a> {
    view: &'a mneme_memory::View,
    scope: &'a mneme_core::ScopeId,
    query: &'a Query,
    items: Vec<mneme_notes::direction::selection::Item>,
    omissions: Vec<mneme_notes::direction::selection::Omission>,
    seen: std::collections::BTreeSet<(mneme_notes::direction::Pin, mneme_notes::direction::Role)>,
    visits: usize,
    bytes: usize,
    applicable: Option<std::collections::BTreeSet<mneme_core::RecordId>>,
}

pub(super) fn assemble(
    service: &crate::model::direction::Service,
    query: &Query,
) -> Result<Manifest, crate::model::UiError> {
    let at = query.validate()?;
    let mut workspace = service.open()?;
    let generation = workspace.eligibility_generation()?;
    let view =
        mneme_memory::Engine::new(&mut workspace, service.access()).view_at(Some(generation))?;
    let direction = chosen_profiles(&workspace, &view, service, query)?;
    let (mut builder, is_safe) = prepare_builder(&view, service, query, &direction, at)?;
    let mut scan = scan_owners(&mut builder, &workspace, &direction, is_safe)?;
    let recall = recall_evidence(&mut workspace, &builder, service, at)?;
    let recall_observation = observe_recall(&recall);
    add_recall(&mut builder, &recall)?;
    let questions = open_questions(&mut builder, &direction.profile, &mut scan, is_safe);
    let is_complete = scan.is_complete && recall.status == mneme_recall::Execution::Complete;
    let selected = pack_selection(builder, is_complete)?;
    let mut manifest = Manifest {
        format: "mneme.direction-context".to_owned(),
        version: 1,
        query: query.clone(),
        workspace: view.revision().to_hex(),
        workspace_digest: view.snapshot().manifest_digest.to_hex(),
        generation,
        scope: service.scope.to_string(),
        direction: direction.pin,
        profile: is_safe.then_some(direction.profile),
        selected,
        impacts: scan.impacts,
        answers: scan.answers,
        answers_complete: is_safe && scan.is_complete,
        questions,
        recall: recall_observation,
        semantic_identity: String::new(),
        serialized_bytes: 0,
        non_claims: NON_CLAIMS.iter().map(|claim| (*claim).to_owned()).collect(),
    };
    identify(&mut manifest)?;
    let _guard = workspace.eligibility_guard(generation)?;
    super::current_revision(&workspace, &view)?;
    Ok(manifest)
}

/// What a context manifest does not establish.
const NON_CLAIMS: [&str; 6] = [
    "selection/exposure is not independent support, accepted belief, authority or completeness",
    "inspection never executes a plan, repeats an unknown action, expands a campaign or waives approval",
    "native work/ADR/policy/verifier owners alone admit subsequent actions and acceptance",
    "requested subject/work values are comparisons, not observed live owner state",
    "backend index/history/belief/access-check preparation cost unmeasured; final context bytes are not total work",
    "external Kiln/Lattice/Memory Lab consumers not qualified by this local manifest",
];

/// The direction record now and the revision the query selects, both
/// eligible, with their decoded profiles.
struct Profiles<'v> {
    current: &'v mneme_core::RecordEnvelope,
    current_profile: mneme_notes::direction::Profile,
    profile: mneme_notes::direction::Profile,
    pin: mneme_notes::direction::Pin,
}

fn chosen_profiles<'v>(
    workspace: &mneme_store::Workspace,
    view: &'v mneme_memory::View,
    service: &crate::model::direction::Service,
    query: &Query,
) -> Result<Profiles<'v>, crate::model::UiError> {
    let current = view.record(crate::model::direction::record_id(&query.direction)?)?;
    crate::model::direction::records::eligible(view, current, &service.scope)?;
    let selected_revision = match &query.direction_revision {
        Some(revision) if current.revision_id.to_hex() != *revision => workspace
            .record_revisions(current.record_id)?
            .into_iter()
            .find(|record| record.revision_id.to_hex() == *revision)
            .ok_or_else(|| {
                crate::model::direction::invalid("selected direction revision is not retained")
            })?,
        _ => current.clone(),
    };
    crate::model::direction::records::eligible(view, &selected_revision, &service.scope)?;
    let current_profile: mneme_notes::direction::Profile =
        crate::model::direction::records::decode(current, super::PROFILE_TYPE)?;
    let profile: mneme_notes::direction::Profile =
        crate::model::direction::records::decode(&selected_revision, super::PROFILE_TYPE)?;
    profile
        .validate()
        .map_err(crate::model::direction::invalid)?;
    let pin = mneme_notes::direction::Pin::of(&selected_revision);
    Ok(Profiles {
        current,
        current_profile,
        profile,
        pin,
    })
}

/// A builder holding the selected direction's exact references, and whether
/// every record the profile binds is still current.
fn prepare_builder<'a>(
    view: &'a mneme_memory::View,
    service: &'a crate::model::direction::Service,
    query: &'a Query,
    direction: &Profiles<'_>,
    at: mneme_core::Timestamp,
) -> Result<(Builder<'a>, bool), crate::model::UiError> {
    let applicable = view
        .current_beliefs(&mneme_memory::BeliefView {
            scope: service.scope.clone(),
            at,
            include_hypothetical: false,
            include_disputed: false,
        })
        .ok()
        .map(|assertions| {
            assertions
                .into_iter()
                .map(|assertion| assertion.record.record_id)
                .collect()
        });
    let mut builder = Builder {
        view,
        scope: &service.scope,
        query,
        items: Vec::new(),
        omissions: Vec::new(),
        seen: std::collections::BTreeSet::new(),
        visits: 0,
        bytes: 0,
        applicable,
    };
    for reference in &direction.profile.references {
        builder.reference(&reference.pin, reference.role, "exact direction reference")?;
    }
    let is_safe = profile_safe(view, &direction.profile, &service.scope);
    if !is_safe {
        builder
            .omissions
            .push(mneme_notes::direction::selection::Omission {
            pin: Some(direction.pin.clone()),
            reason:
                "direction prose/questions withheld: a bound record changed or became unavailable"
                    .to_owned(),
        });
    }
    Ok((builder, is_safe))
}

/// What the scan of bindings and human answers found.
struct Scan {
    impacts: Vec<mneme_notes::direction::Impact>,
    answers: Vec<RecordedAnswer>,
    answer_bytes: usize,
    is_complete: bool,
}

/// Visit the scope's records once within the visit limit: open bindings of
/// this direction yield impacts and, while the profile is safe, attributed
/// human answers to its questions are recorded.
fn scan_owners(
    builder: &mut Builder<'_>,
    workspace: &mneme_store::Workspace,
    direction: &Profiles<'_>,
    is_safe: bool,
) -> Result<Scan, crate::model::UiError> {
    let (view, query) = (builder.view, builder.query);
    // Each visited record yields at most one impact; answers stop at the item bound.
    let mut scan = Scan {
        impacts: Vec::with_capacity(query.limits.visits),
        answers: Vec::with_capacity(mneme_notes::direction::selection::MAX_ITEMS),
        answer_bytes: 0,
        is_complete: true,
    };
    for record in &view.snapshot().records {
        if record.scope != *builder.scope {
            continue;
        }
        if builder.visits >= query.limits.visits {
            scan.is_complete = false;
            builder
                .omissions
                .push(mneme_notes::direction::selection::Omission {
                pin: None,
                reason:
                    "binding/answer scan visit-limit; additional affected work/questions unknown"
                        .to_owned(),
            });
            break;
        }
        builder.visits += 1;
        if crate::model::direction::records::eligible(view, record, builder.scope).is_err() {
            continue;
        }
        if crate::model::direction::records::is_type(record, super::BINDING_TYPE) {
            scan_binding(builder, record, direction, &mut scan.impacts)?;
        } else if is_safe && crate::model::direction::records::is_type(record, super::ANSWER_TYPE) {
            scan_answer(builder, workspace, record, &direction.profile, &mut scan)?;
        }
    }
    Ok(scan)
}

/// An open binding of the queried direction yields one impact, unless the
/// impact item limit is reached.
fn scan_binding(
    builder: &mut Builder<'_>,
    record: &mneme_core::RecordEnvelope,
    direction: &Profiles<'_>,
    impacts: &mut Vec<mneme_notes::direction::Impact>,
) -> Result<(), crate::model::UiError> {
    let binding: mneme_notes::direction::Binding =
        crate::model::direction::records::decode(record, super::BINDING_TYPE)?;
    binding
        .validate()
        .map_err(crate::model::direction::invalid)?;
    if binding.direction.record != builder.query.direction || !binding.open {
        return Ok(());
    }
    if impacts.len() >= builder.query.limits.items {
        builder
            .omissions
            .push(mneme_notes::direction::selection::Omission {
                pin: None,
                reason: "impact item-limit; additional affected open work unknown".to_owned(),
            });
        return Ok(());
    }
    let states = dependency_states(builder.view, builder.scope, &binding)?;
    impacts.push(mneme_notes::direction::impact(
        mneme_notes::direction::ImpactFacts {
            binding_pin: &mneme_notes::direction::Pin::of(record),
            binding: &binding,
            direction: &mneme_notes::direction::Pin::of(direction.current),
            profile: &direction.current_profile,
            workspace: &builder.view.revision().to_hex(),
            current_work: builder.query.current_work.as_ref(),
            requested_subject: builder.query.requested_subject.as_ref(),
            unavailable: &states.unavailable,
            changed: &states.changed,
            superseded: &states.superseded,
        },
    ));
    Ok(())
}

/// A binding's decision and assumption dependencies that were superseded,
/// changed since they were pinned, or are no longer available.
struct DependencyStates {
    changed: std::collections::BTreeSet<mneme_notes::direction::Pin>,
    unavailable: std::collections::BTreeSet<mneme_notes::direction::Pin>,
    superseded: std::collections::BTreeSet<mneme_notes::direction::Pin>,
}

fn dependency_states(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    binding: &mneme_notes::direction::Binding,
) -> Result<DependencyStates, crate::model::UiError> {
    let mut states = DependencyStates {
        changed: std::collections::BTreeSet::new(),
        unavailable: std::collections::BTreeSet::new(),
        superseded: std::collections::BTreeSet::new(),
    };
    for dependency in binding.decisions.iter().chain(&binding.assumptions) {
        match view.record(crate::model::direction::record_id(&dependency.record)?) {
            Ok(current)
                if current.scope == *scope
                    && view.suppression_for(current).is_none()
                    && current.assertion_lifecycle() == Some(mneme_core::Lifecycle::Superseded) =>
            {
                states.superseded.insert(dependency.clone());
            }
            Ok(current)
                if crate::model::direction::records::eligible(view, current, scope).is_ok() =>
            {
                if mneme_notes::direction::Pin::of(current) != *dependency {
                    states.changed.insert(dependency.clone());
                }
            }
            _ => {
                states.unavailable.insert(dependency.clone());
            }
        }
    }
    Ok(states)
}

/// Record an attributed human answer to one of the profile's questions while
/// its validity pins still resolve and the answer bounds allow. An answer
/// without a canonical human attribution, or past the bounds, is an omission.
fn scan_answer(
    builder: &mut Builder<'_>,
    workspace: &mneme_store::Workspace,
    record: &mneme_core::RecordEnvelope,
    profile: &mneme_notes::direction::Profile,
    scan: &mut Scan,
) -> Result<(), crate::model::UiError> {
    let Some(actor) = crate::model::direction::records::human_answer_actor(workspace, record)?
    else {
        builder
            .omissions
            .push(mneme_notes::direction::selection::Omission {
                pin: None,
                reason: "answer is not attributed to a canonical local human-operator commit"
                    .to_owned(),
            });
        return Ok(());
    };
    let answer: mneme_notes::direction::Answer =
        crate::model::direction::records::decode(record, super::ANSWER_TYPE)?;
    answer
        .validate()
        .map_err(crate::model::direction::invalid)?;
    let query = builder.query;
    if !profile
        .questions
        .iter()
        .any(|question| answer.applies(&query.direction, question, &query.handoff_scope))
        || !answer.question.validity.iter().all(|pin| {
            crate::model::direction::records::resolve(builder.view, pin, builder.scope).is_ok()
        })
    {
        return Ok(());
    }
    let bytes = crate::model::direction::records::property(record, super::JSON_PROPERTY)
        .map_or(0, str::len);
    if bytes > mneme_notes::direction::selection::MAX_BYTES.saturating_sub(scan.answer_bytes)
        || scan.answers.len() >= mneme_notes::direction::selection::MAX_ITEMS
    {
        scan.is_complete = false;
        builder
            .omissions
            .push(mneme_notes::direction::selection::Omission {
                pin: None,
                reason: "answer preparation bound; human answer resolution unknown, do not repeat the question".to_owned(),
            });
        return Ok(());
    }
    scan.answer_bytes += bytes;
    scan.answers.push(RecordedAnswer {
        pin: mneme_notes::direction::Pin::of(record),
        actor,
        answer,
    });
    Ok(())
}

/// Authorized lexical recall for the problem, within the visits the scan left.
fn recall_evidence(
    workspace: &mut mneme_store::Workspace,
    builder: &Builder<'_>,
    service: &crate::model::direction::Service,
    at: mneme_core::Timestamp,
) -> Result<mneme_recall::Response, crate::model::UiError> {
    let (view, query) = (builder.view, builder.query);
    // The existing recall owner provides authorized ranking, exact quote/claim
    // classifications, coverage and observed work. No private index or belief store.
    let mut request = mneme_recall::Request::lexical(
        &service.actor,
        service.scope.clone(),
        view.revision(),
        at,
        &query.problem,
    );
    request.max_items = query
        .limits
        .items
        .min(query.limits.visits.saturating_sub(builder.visits));
    request.max_items = request.max_items.max(1);
    request.max_context_bytes = query.limits.bytes;
    request.max_quote_bytes = query.limits.bytes.min(4096);
    request.max_time_ms = 1000;
    mneme_recall::Service::new(workspace)
        .recall(request)
        .map_err(|error| {
            crate::model::direction::invalid(format!("authorized recall unavailable: {error}"))
        })
}

/// What recall reported about its own execution, coverage and work.
fn observe_recall(recall: &mneme_recall::Response) -> RecallObservation {
    RecallObservation {
        execution: recall.status.name().to_owned(),
        coverage: format!(
            "ranked non-exhaustive; {} packing omissions; {} incomplete modes",
            recall.omissions.len(),
            recall
                .modes
                .iter()
                .filter(|mode| !mode.coverage.complete)
                .count()
        ),
        returned_items: recall.budget.items_used,
        returned_bytes: recall.budget.text_bytes_used,
        work_used: recall.budget.work_used,
        work_limit: recall.budget.work_allowed,
        elapsed_ms: recall.budget.elapsed_ms_used,
        elapsed_limit_ms: recall.budget.elapsed_ms_allowed,
        preparation_work: None,
        preparation_unit: None,
        modes: recall
            .modes
            .iter()
            .map(|mode| RecallMode {
                mode: mode.mode.name().to_owned(),
                execution: mode.status.name().to_owned(),
                revision: mode.revision.map(|revision| revision.to_hex()),
                index_version: mode.index_version.clone(),
                index_complete: mode.coverage.complete,
                indexed_documents: mode.coverage.documents_indexed,
                skipped_documents: mode.coverage.documents_skipped,
            })
            .collect(),
    }
}

/// Recall's packing omissions, and each candidate as an exact quote or as a
/// reference to its current record.
fn add_recall(
    builder: &mut Builder<'_>,
    recall: &mneme_recall::Response,
) -> Result<(), crate::model::UiError> {
    let view = builder.view;
    for omission in &recall.omissions {
        builder
            .omissions
            .push(mneme_notes::direction::selection::Omission {
                pin: None,
                reason: format!("recall packing: {}", omission.reason),
            });
    }
    for candidate in &recall.candidates {
        let id = candidate
            .assertion
            .or(candidate.episode)
            .or(candidate.source)
            .or(candidate.entity);
        let Some(id) = id else {
            builder
                .omissions
                .push(mneme_notes::direction::selection::Omission {
                    pin: None,
                    reason: "recall candidate has no exact record identity".to_owned(),
                });
            continue;
        };
        let Ok(record) = view.record(id) else {
            continue;
        };
        // These records already have dedicated, current-fenced fields below.
        // Fuzzy recall must not reintroduce a stale profile or answer as text.
        if [super::PROFILE_TYPE, super::BINDING_TYPE, super::ANSWER_TYPE]
            .iter()
            .any(|kind| crate::model::direction::records::is_type(record, kind))
        {
            continue;
        }
        // Reconstruct from the exact canonical record instead of trusting a
        // cached candidate's text. Current corrections are checked a second time.
        if candidate.source == Some(id) && candidate.quote {
            builder.quote(record, candidate)?;
        } else {
            builder.reference(
                &mneme_notes::direction::Pin::of(record),
                mneme_notes::direction::Role::Evidence,
                "authorized lexical recall; ranking is not support",
            )?;
        }
    }
    Ok(())
}

/// The profile's questions still open. None are cued while the profile is
/// unsafe or answer coverage is incomplete, and a question answered by a
/// single attributed choice is closed.
fn open_questions(
    builder: &mut Builder<'_>,
    profile: &mneme_notes::direction::Profile,
    scan: &mut Scan,
    is_safe: bool,
) -> Vec<mneme_notes::direction::Question> {
    let is_owner_scan_complete = scan.is_complete;
    let mut questions = if is_safe && is_owner_scan_complete {
        profile.questions.clone()
    } else {
        Vec::new()
    };
    if is_safe && !is_owner_scan_complete && !profile.questions.is_empty() {
        builder.omissions.push(mneme_notes::direction::selection::Omission { pin: None, reason: "answer coverage incomplete; preference resolution unknown, no repeated question cue issued".to_owned() });
    }
    // Conflicting attributed answers are not resolved by digest ordering or
    // exposure. Keep the question open until its owner reconciles the choice.
    scan.answers.sort_by(|left, right| left.pin.cmp(&right.pin));
    questions.retain(|question| {
        let choices: std::collections::BTreeSet<_> = scan
            .answers
            .iter()
            .filter(|answer| answer.answer.question == *question)
            .map(|answer| &answer.answer.selected)
            .collect();
        choices.len() != 1
    });
    scan.impacts
        .sort_by(|left, right| left.binding.cmp(&right.binding));
    questions
}

/// The packed selection under the query's limits, with what preparing it
/// cost and whether retrieval was complete.
fn pack_selection(
    builder: Builder<'_>,
    is_complete: bool,
) -> Result<mneme_notes::direction::selection::Selected, crate::model::UiError> {
    let query = builder.query;
    let preparation = mneme_notes::direction::selection::Preparation {
        visits: u64::try_from(builder.visits)
            .map_err(|error| crate::model::direction::invalid(error.to_string()))?,
        bytes: u64::try_from(builder.bytes)
            .map_err(|error| crate::model::direction::invalid(error.to_string()))?,
        retrieval: if is_complete {
            mneme_notes::direction::selection::Retrieval::Complete
        } else {
            mneme_notes::direction::selection::Retrieval::Partial
        },
    };
    mneme_notes::direction::selection::select(
        builder.items,
        &query.limits,
        builder.omissions,
        preparation,
    )
    .map_err(crate::model::direction::invalid)
}

/// Bind the manifest's semantic identity and its own serialized size.
fn identify(manifest: &mut Manifest) -> Result<(), crate::model::UiError> {
    // Exclude host elapsed/cold-cache cost from semantic identity, not from the
    // observed-cost report. Equivalent completed selections keep one identity.
    let semantic = serde_json::to_vec(&(
        &manifest.query,
        &manifest.workspace,
        &manifest.workspace_digest,
        manifest.generation,
        &manifest.scope,
        &manifest.direction,
        &manifest.profile,
        &manifest.selected.items,
        &manifest.selected.omissions,
        &manifest.impacts,
        (&manifest.answers, manifest.answers_complete),
        &manifest.questions,
        &manifest.selected.execution,
        &manifest.selected.coverage,
        (
            &manifest.recall.execution,
            &manifest.recall.coverage,
            &manifest.recall.modes,
        ),
    ))?;
    manifest.semantic_identity = mneme_core::ContentDigest::of_source_bytes(&semantic).to_hex();
    // The size field contributes its own decimal width. Three passes suffice
    // under the fixed 2 MiB structural bound (at most seven decimal digits).
    for _ in 0..3 {
        manifest.serialized_bytes = serde_json::to_vec(manifest)?.len();
    }
    if manifest.serialized_bytes > 2 * 1024 * 1024 {
        return Err(crate::model::direction::invalid(
            "context manifest exceeds 2 MiB structural bound",
        ));
    }
    Ok(())
}

impl Builder<'_> {
    fn quote(
        &mut self,
        record: &mneme_core::RecordEnvelope,
        candidate: &mneme_recall::Candidate,
    ) -> Result<(), crate::model::UiError> {
        let pin = mneme_notes::direction::Pin::of(record);
        if self.visits >= self.query.limits.visits
            || crate::model::direction::records::eligible(self.view, record, self.scope).is_err()
            || candidate.source_revision != Some(record.revision_id)
        {
            self.omissions
                .push(mneme_notes::direction::selection::Omission {
                    pin: None,
                    reason: "quote revised/ineligible or visit-limit".to_owned(),
                });
            return Ok(());
        }
        if !self
            .seen
            .insert((pin.clone(), mneme_notes::direction::Role::Evidence))
        {
            return Ok(());
        }
        self.visits += 1;
        if candidate.text.len()
            > mneme_notes::direction::selection::MAX_BYTES.saturating_sub(self.bytes)
        {
            self.omissions
                .push(mneme_notes::direction::selection::Omission {
                    pin: Some(pin),
                    reason: "quote preparation-byte-limit".to_owned(),
                });
            return Ok(());
        }
        self.bytes += candidate.text.len();
        let exposure = self
            .query
            .exposure
            .iter()
            .find(|item| item.pin == pin)
            .map_or(0, |item| item.selections);
        self.items.push(mneme_notes::direction::selection::Item {
            pin,
            role: mneme_notes::direction::Role::Evidence,
            text: candidate.text.clone(),
            quote: true,
            quote_span: candidate.span.map(|span| (span.start(), span.end())),
            authority: mneme_notes::direction::selection::Authority::ProjectFact,
            owner: None,
            support: mneme_notes::direction::selection::Support {
                status: "source-quote; not acceptance".to_owned(),
                applicable: None,
                independent: None,
                shared_ancestry: None,
                roots: Vec::new(),
                citations: Vec::new(),
                derivations: Vec::new(),
                complete: !candidate.text_truncated,
            },
            selection_reason: "authorized exact source excerpt; source revision rechecked"
                .to_owned(),
            exposure,
        });
        Ok(())
    }

    fn reference(
        &mut self,
        pin: &mneme_notes::direction::Pin,
        role: mneme_notes::direction::Role,
        reason: &str,
    ) -> Result<(), crate::model::UiError> {
        if !self.seen.insert((pin.clone(), role)) {
            return Ok(());
        }
        if self.visits >= self.query.limits.visits {
            self.omissions
                .push(mneme_notes::direction::selection::Omission {
                    pin: Some(pin.clone()),
                    reason: "reference visit-limit".to_owned(),
                });
            return Ok(());
        }
        self.visits += 1;
        let Ok(record) = crate::model::direction::records::resolve(self.view, pin, self.scope)
        else {
            self.omissions
                .push(mneme_notes::direction::selection::Omission {
                    pin: None,
                    reason: "referenced record revised, missing or ineligible; identity withheld"
                        .to_owned(),
                });
            return Ok(());
        };
        let mut support = mneme_notes::direction::selection::Support {
            status: "authored-record; not empirical acceptance".to_owned(),
            applicable: None,
            independent: None,
            shared_ancestry: None,
            roots: Vec::new(),
            citations: Vec::new(),
            derivations: Vec::new(),
            complete: true,
        };
        let text = match record.kind {
            mneme_core::RecordKind::Assertion => {
                let Some(text) = self.reference_assertion(pin, record, &mut support)? else {
                    return Ok(());
                };
                text
            }
            mneme_core::RecordKind::SourceRevision => {
                self.reference_source_revision(pin, record)?
            }
            mneme_core::RecordKind::Episode => self.reference_episode(record)?,
            mneme_core::RecordKind::Checkpoint => self.reference_checkpoint(record)?,
            _ => mneme_core::text::render(&record.payload.to_value()),
        };
        self.keep(mneme_notes::direction::selection::Item {
            pin: pin.clone(),
            role,
            text,
            quote: false,
            quote_span: None,
            authority: mneme_notes::direction::selection::Authority::ProjectFact,
            owner: None,
            support,
            selection_reason: reason.to_owned(),
            exposure: 0,
        });
        Ok(())
    }

    /// Charge a prepared item's text to the preparation bounds, independently
    /// of the final packed result, and keep it with its reported exposure.
    fn keep(&mut self, mut item: mneme_notes::direction::selection::Item) {
        if item.text.len() > self.query.limits.bytes
            || item.text.len()
                > mneme_notes::direction::selection::MAX_BYTES.saturating_sub(self.bytes)
        {
            self.omissions
                .push(mneme_notes::direction::selection::Omission {
                    pin: Some(item.pin),
                    reason: "preparation-byte-limit".to_owned(),
                });
            return;
        }
        self.bytes += item.text.len();
        item.exposure = self
            .query
            .exposure
            .iter()
            .find(|exposure| exposure.pin == item.pin)
            .map_or(0, |exposure| exposure.selections);
        self.items.push(item);
    }

    /// An assertion's claim text, filling `support` from its bounded
    /// explanation; none, with an omission, once no visits remain for it.
    fn reference_assertion(
        &mut self,
        pin: &mneme_notes::direction::Pin,
        record: &mneme_core::RecordEnvelope,
        support: &mut mneme_notes::direction::selection::Support,
    ) -> Result<Option<String>, crate::model::UiError> {
        let remaining = self.query.limits.visits.saturating_sub(self.visits);
        if remaining == 0 {
            self.omissions
                .push(mneme_notes::direction::selection::Omission {
                    pin: Some(pin.clone()),
                    reason: "explanation visit-limit".to_owned(),
                });
            return Ok(None);
        }
        let explanation = self.view.explain(
            record.record_id,
            mneme_memory::Policy {
                max_explanation_nodes: remaining.min(64),
                max_excerpt_bytes: 0,
            },
        )?;
        self.visits += usize::try_from(explanation.visited_nodes)
            .map_err(|_| crate::model::direction::invalid("explanation work exceeds host range"))?;
        support.status = explanation.assertion.lifecycle.symbol().to_owned();
        support.applicable = self
            .applicable
            .as_ref()
            .map(|set| set.contains(&record.record_id));
        support.complete = !explanation.truncated;
        support.independent =
            (!explanation.truncated).then_some(explanation.corroboration.independent_supports);
        support.shared_ancestry =
            (!explanation.truncated).then_some(explanation.corroboration.shared_ancestry);
        self.support_roots(&explanation, support);
        self.support_citations(&explanation, support)?;
        self.support_derivations(&explanation, support);
        // Assertion text remains a claim, never an exact source quote.
        Ok(Some(format!(
            "{} {} {}",
            explanation.assertion.subject,
            explanation.assertion.predicate,
            mneme_core::text::render(&explanation.assertion.value)
        )))
    }

    /// Corroborating roots that are still eligible; any other root leaves the
    /// support incomplete.
    fn support_roots(
        &self,
        explanation: &mneme_memory::Explanation,
        support: &mut mneme_notes::direction::selection::Support,
    ) {
        support.roots.reserve(explanation.corroboration.roots.len());
        for (source, revision) in &explanation.corroboration.roots {
            if let Ok(source) = self.view.source_at(*source, *revision)
                && crate::model::direction::records::eligible(self.view, &source.record, self.scope)
                    .is_ok()
            {
                support
                    .roots
                    .push(mneme_notes::direction::Pin::of(&source.record));
            } else {
                support.complete = false;
            }
        }
    }

    /// Evidence citations whose record and source are both still current; an
    /// inaccessible or changed one leaves the support incomplete.
    fn support_citations(
        &self,
        explanation: &mneme_memory::Explanation,
        support: &mut mneme_notes::direction::selection::Support,
    ) -> Result<(), crate::model::UiError> {
        support.citations.reserve(explanation.evidence.len());
        for evidence in &explanation.evidence {
            if evidence.inaccessible {
                support.complete = false;
                continue;
            }
            let Ok(record) = self.view.record(evidence.evidence) else {
                support.complete = false;
                continue;
            };
            let source = self
                .view
                .source_at(evidence.source, evidence.source_revision)?;
            if crate::model::direction::records::eligible(self.view, record, self.scope).is_err()
                || crate::model::direction::records::resolve(
                    self.view,
                    &mneme_notes::direction::Pin::of(&source.record),
                    self.scope,
                )
                .is_err()
            {
                support.complete = false;
                continue;
            }
            let typed = self.view.evidence(evidence.evidence)?;
            support
                .citations
                .push(mneme_notes::direction::selection::Citation {
                    evidence: mneme_notes::direction::Pin::of(record),
                    source: mneme_notes::direction::Pin::of(&source.record),
                    source_digest: source.digest().map(|digest| digest.to_hex()),
                    byte_start: evidence.span_start,
                    byte_end: evidence.span_end,
                    relation: match typed.relation {
                        mneme_memory::SupportRelation::Supports => "supports",
                        mneme_memory::SupportRelation::Challenges => "challenges",
                    }
                    .to_owned(),
                    eligible: evidence.eligible,
                });
        }
        Ok(())
    }

    /// Alternative derivations that are still eligible; any other leaves the
    /// support incomplete.
    fn support_derivations(
        &self,
        explanation: &mneme_memory::Explanation,
        support: &mut mneme_notes::direction::selection::Support,
    ) {
        support.derivations.reserve(explanation.derivations.len());
        for alternative in &explanation.derivations {
            if let Ok(record) = self.view.record(alternative.derivation)
                && crate::model::direction::records::eligible(self.view, record, self.scope).is_ok()
            {
                support
                    .derivations
                    .push(mneme_notes::direction::selection::Derivation {
                        pin: mneme_notes::direction::Pin::of(record),
                        rule: alternative.rule_id.clone(),
                        rule_version: alternative.rule_version,
                        eligible: alternative.eligible,
                    });
            } else {
                support.complete = false;
            }
        }
    }

    fn reference_episode(
        &mut self,
        record: &mneme_core::RecordEnvelope,
    ) -> Result<String, crate::model::UiError> {
        let episode = self.view.episode(record.record_id)?;
        Ok(format!(
            "{} by {}: {}",
            episode.episode_type.name(),
            episode.actor,
            episode.summary
        ))
    }

    fn reference_source_revision(
        &mut self,
        pin: &mneme_notes::direction::Pin,
        record: &mneme_core::RecordEnvelope,
    ) -> Result<String, crate::model::UiError> {
        let source = self.view.source(record.record_id)?;
        Ok(format!(
            "exact source reference {}; availability {:?}; content digest {}",
            pin.record,
            source.availability,
            source
                .digest()
                .map(|digest| digest.to_hex())
                .unwrap_or_else(|| "unavailable".to_owned())
        ))
    }

    fn reference_checkpoint(
        &mut self,
        record: &mneme_core::RecordEnvelope,
    ) -> Result<String, crate::model::UiError> {
        let (_, episodes, outcomes) = self.view.checkpoint_revision(record.record_id)?;
        let text = mneme_core::text::render(&record.payload.to_value());
        for id in episodes.into_iter().chain(outcomes) {
            let episode = self.view.episode(id)?;
            let role = match episode.episode_type {
                mneme_memory::EpisodeType::Intent => mneme_notes::direction::Role::IntendedAction,
                mneme_memory::EpisodeType::Attempt => mneme_notes::direction::Role::Attempt,
                mneme_memory::EpisodeType::Outcome => mneme_notes::direction::Role::ObservedOutcome,
                _ => mneme_notes::direction::Role::Evidence,
            };
            self.reference(
                &mneme_notes::direction::Pin::of(&episode.record),
                role,
                "checkpoint episode; recorded kind is not a completion inference",
            )?;
        }
        Ok(text)
    }
}
