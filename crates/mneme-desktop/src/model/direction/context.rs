use mneme_notes::direction::{self, Answer, Binding, Pin, Profile, Role};
use mneme_notes::direction::selection::{self, Authority, Citation, Derivation, Exposure, Item, Limits, Omission, Support};
use serde::{Deserialize, Serialize};
use super::{Service, invalid, record_id, records};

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
    pub limits: Limits,
    /// Caller-observed selection signals, never evidence or accepted state.
    pub exposure: Vec<Exposure>,
    pub current_work: Option<direction::NativeRef>,
    /// A requested comparison target, not an attestation of current host state.
    pub requested_subject: Option<direction::Subject>,
}

impl Query {
    pub fn new(direction: String, problem: String, at: String, handoff_scope: String) -> Self {
        Self { version: 1, direction, direction_revision: None, problem, at, handoff_scope,
            policy: selection::POLICY.to_owned(), limits: Limits::default(), exposure: Vec::new(),
            current_work: None, requested_subject: None }
    }

    fn validate(&self) -> Result<mneme_core::Timestamp, crate::model::UiError> {
        if self.version != 1 || self.policy != selection::POLICY || self.exposure.len() > 128 {
            return Err(invalid("unsupported direction context version/policy/exposure bound"));
        }
        record_id(&self.direction)?;
        if let Some(revision) = &self.direction_revision {
            mneme_core::RevisionId::from_hex(revision).map_err(invalid)?;
        }
        for value in [&self.problem, &self.handoff_scope] {
            if value.trim().is_empty() || value.len() > 4096 { return Err(invalid("context choice/scope must contain 1–4096 bytes")); }
        }
        self.limits.validate().map_err(invalid)?;
        let mut exposures = std::collections::BTreeSet::new();
        for exposure in &self.exposure {
            exposure.pin.validate().map_err(invalid)?;
            if !exposures.insert(&exposure.pin) { return Err(invalid("duplicate exposure identity")); }
        }
        if let Some(work) = &self.current_work { work.validate().map_err(invalid)?; }
        if let Some(subject) = &self.requested_subject { subject.validate().map_err(invalid)?; }
        mneme_core::Timestamp::parse(&self.at).map_err(invalid)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordedAnswer {
    pub pin: Pin,
    pub actor: String,
    pub answer: Answer,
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
    pub direction: Pin,
    pub profile: Option<Profile>,
    pub selected: selection::Selected,
    pub impacts: Vec<direction::Impact>,
    pub answers: Vec<RecordedAnswer>,
    pub answers_complete: bool,
    pub questions: Vec<direction::Question>,
    pub recall: RecallObservation,
    pub semantic_identity: String,
    /// Compact semantic JSON bytes, including this field. Pretty-printing,
    /// transport framing and export whitespace are not included in this unit.
    pub serialized_bytes: usize,
    pub non_claims: Vec<String>,
}

pub(super) fn profile_safe(view: &mneme_memory::View, profile: &Profile, scope: &mneme_core::ScopeId) -> bool {
    profile.pins().iter().all(|pin| records::resolve(view, pin, scope).is_ok())
}

struct Builder<'a> {
    view: &'a mneme_memory::View,
    scope: &'a mneme_core::ScopeId,
    query: &'a Query,
    items: Vec<Item>,
    omissions: Vec<Omission>,
    seen: std::collections::BTreeSet<(Pin, Role)>,
    visits: usize,
    bytes: usize,
    applicable: Option<std::collections::BTreeSet<mneme_core::RecordId>>,
}

pub(super) fn assemble(service: &Service, query: &Query) -> Result<Manifest, crate::model::UiError> {
    let at = query.validate()?;
    let mut workspace = service.open()?;
    let generation = workspace.eligibility_generation()?;
    let view = mneme_memory::Engine::new(&mut workspace, service.access()).view_at(Some(generation))?;
    let current = view.record(record_id(&query.direction)?)?;
    records::eligible(&view, current, &service.scope)?;
    let selected_revision = match &query.direction_revision {
        Some(revision) if current.revision_id.to_hex() != *revision => workspace.record_revisions(current.record_id)?
            .into_iter().find(|record| record.revision_id.to_hex() == *revision)
            .ok_or_else(|| invalid("selected direction revision is not retained"))?,
        _ => current.clone(),
    };
    records::eligible(&view, &selected_revision, &service.scope)?;
    let current_profile: Profile = records::decode(current, super::PROFILE_TYPE)?;
    let profile: Profile = records::decode(&selected_revision, super::PROFILE_TYPE)?;
    profile.validate().map_err(invalid)?;
    let pin = Pin::of(&selected_revision);
    let applicable = view.current_beliefs(&mneme_memory::BeliefView {
        scope: service.scope.clone(), at, include_hypothetical: false, include_disputed: false,
    }).ok().map(|assertions| assertions.into_iter().map(|assertion| assertion.record.record_id).collect());
    let mut builder = Builder { view: &view, scope: &service.scope, query, items: Vec::new(),
        omissions: Vec::new(), seen: std::collections::BTreeSet::new(),
        visits: 0, bytes: 0, applicable };
    for reference in &profile.references { builder.reference(&reference.pin, reference.role, "exact direction reference")?; }
    let safe = profile_safe(&view, &profile, &service.scope);
    if !safe {
        builder.omissions.push(Omission { pin: Some(pin.clone()),
            reason: "direction prose/questions withheld: a bound record changed or became unavailable".to_owned() });
    }
    let mut impacts = Vec::new();
    let mut answers = Vec::new();
    let mut answer_bytes = 0;
    let mut owner_scan_complete = true;
    for record in &view.snapshot().records {
        if record.scope != service.scope { continue; }
        if builder.visits >= query.limits.visits {
            owner_scan_complete = false;
            builder.omissions.push(Omission { pin: None, reason: "binding/answer scan visit-limit; additional affected work/questions unknown".to_owned() });
            break;
        }
        builder.visits += 1;
        if records::eligible(&view, record, &service.scope).is_err() { continue; }
        if records::is_type(record, super::BINDING_TYPE) {
            let binding: Binding = records::decode(record, super::BINDING_TYPE)?;
            binding.validate().map_err(invalid)?;
            if binding.direction.record != query.direction || !binding.open { continue; }
            if impacts.len() >= query.limits.items {
                builder.omissions.push(Omission { pin: None, reason: "impact item-limit; additional affected open work unknown".to_owned() });
                continue;
            }
            let mut changed = std::collections::BTreeSet::new();
            let mut unavailable = std::collections::BTreeSet::new();
            let mut superseded = std::collections::BTreeSet::new();
            for dependency in binding.decisions.iter().chain(&binding.assumptions) {
                match view.record(record_id(&dependency.record)?) {
                    Ok(current) if current.scope == service.scope
                        && view.suppression_for(current).is_none()
                        && current.assertion_lifecycle() == Some(mneme_core::Lifecycle::Superseded) => {
                        superseded.insert(dependency.clone());
                    }
                    Ok(current) if records::eligible(&view, current, &service.scope).is_ok() => {
                        if Pin::of(current) != *dependency { changed.insert(dependency.clone()); }
                    }
                    _ => { unavailable.insert(dependency.clone()); }
                }
            }
            impacts.push(direction::impact(direction::ImpactFacts { binding_pin: &Pin::of(record),
                binding: &binding, direction: &Pin::of(current), profile: &current_profile,
                workspace: &view.revision().to_hex(), current_work: query.current_work.as_ref(),
                requested_subject: query.requested_subject.as_ref(), unavailable: &unavailable,
                changed: &changed, superseded: &superseded }));
        } else if safe && records::is_type(record, super::ANSWER_TYPE) {
            let Some(actor) = records::human_answer_actor(&workspace, record)? else {
                builder.omissions.push(Omission { pin: None, reason: "answer is not attributed to a canonical local human-operator commit".to_owned() });
                continue;
            };
            let answer: Answer = records::decode(record, super::ANSWER_TYPE)?;
            answer.validate().map_err(invalid)?;
            if profile.questions.iter().any(|question| answer.applies(&query.direction, question, &query.handoff_scope))
                && answer.question.validity.iter().all(|pin| records::resolve(&view, pin, &service.scope).is_ok()) {
                let bytes = records::property(record, super::JSON_PROPERTY).map_or(0, str::len);
                if bytes > selection::MAX_BYTES.saturating_sub(answer_bytes) || answers.len() >= selection::MAX_ITEMS {
                    owner_scan_complete = false;
                    builder.omissions.push(Omission { pin: None, reason: "answer preparation bound; human answer resolution unknown, do not repeat the question".to_owned() });
                    continue;
                }
                answer_bytes += bytes;
                answers.push(RecordedAnswer { pin: Pin::of(record), actor, answer });
            }
        }
    }
    // The existing recall owner provides authorized ranking, exact quote/claim
    // classifications, coverage and observed work. No private index or belief store.
    let mut request = mneme_recall::Request::lexical(&service.actor, service.scope.clone(), view.revision(), at, &query.problem);
    request.max_items = query.limits.items.min(query.limits.visits.saturating_sub(builder.visits));
    request.max_items = request.max_items.max(1);
    request.max_context_bytes = query.limits.bytes;
    request.max_quote_bytes = query.limits.bytes.min(4096);
    request.max_time_ms = 1000;
    let recall = mneme_recall::Service::new(&mut workspace).recall(request)
        .map_err(|error| invalid(format!("authorized recall unavailable: {error}")))?;
    let recall_observation = RecallObservation {
        execution: recall.status.name().to_owned(),
        coverage: format!("ranked non-exhaustive; {} packing omissions; {} incomplete modes",
            recall.omissions.len(), recall.modes.iter().filter(|mode| !mode.coverage.complete).count()),
        returned_items: recall.budget.items_used, returned_bytes: recall.budget.text_bytes_used,
        work_used: recall.budget.work_used, work_limit: recall.budget.work_allowed,
        elapsed_ms: recall.budget.elapsed_ms_used, elapsed_limit_ms: recall.budget.elapsed_ms_allowed,
        preparation_work: None, preparation_unit: None,
        modes: recall.modes.iter().map(|mode| RecallMode { mode: mode.mode.name().to_owned(),
            execution: mode.status.name().to_owned(), revision: mode.revision.map(|revision| revision.to_hex()),
            index_version: mode.index_version.clone(), index_complete: mode.coverage.complete,
            indexed_documents: mode.coverage.documents_indexed, skipped_documents: mode.coverage.documents_skipped }).collect(),
    };
    for omission in &recall.omissions {
        builder.omissions.push(Omission { pin: None, reason: format!("recall packing: {}", omission.reason) });
    }
    for candidate in &recall.candidates {
        let id = candidate.assertion.or(candidate.episode).or(candidate.source).or(candidate.entity);
        let Some(id) = id else {
            builder.omissions.push(Omission { pin: None, reason: "recall candidate has no exact record identity".to_owned() });
            continue;
        };
        let Ok(record) = view.record(id) else { continue; };
        // These records already have dedicated, current-fenced fields below.
        // Fuzzy recall must not reintroduce a stale profile or answer as text.
        if [super::PROFILE_TYPE, super::BINDING_TYPE, super::ANSWER_TYPE].iter()
            .any(|kind| records::is_type(record, kind)) { continue; }
        // Reconstruct from the exact canonical record instead of trusting a
        // cached candidate's text. Current corrections are checked a second time.
        if candidate.source == Some(id) && candidate.quote {
            builder.quote(record, candidate)?;
        } else {
            builder.reference(&Pin::of(record), Role::Evidence, "authorized lexical recall; ranking is not support")?;
        }
    }
    let mut questions = if safe && owner_scan_complete { profile.questions.clone() } else { Vec::new() };
    if safe && !owner_scan_complete && !profile.questions.is_empty() {
        builder.omissions.push(Omission { pin: None, reason: "answer coverage incomplete; preference resolution unknown, no repeated question cue issued".to_owned() });
    }
    // Conflicting attributed answers are not resolved by digest ordering or
    // exposure. Keep the question open until its owner reconciles the choice.
    answers.sort_by(|left, right| left.pin.cmp(&right.pin));
    questions.retain(|question| {
        let choices: std::collections::BTreeSet<_> = answers.iter()
            .filter(|answer| answer.answer.question == *question)
            .map(|answer| &answer.answer.selected).collect();
        choices.len() != 1
    });
    impacts.sort_by(|left, right| left.binding.cmp(&right.binding));
    let selected = selection::select(builder.items, &query.limits, builder.omissions,
        builder.visits, builder.bytes, owner_scan_complete && recall.status == mneme_recall::Execution::Complete)
        .map_err(invalid)?;
    let mut manifest = Manifest { format: "mneme.direction-context".to_owned(), version: 1,
        query: query.clone(), workspace: view.revision().to_hex(),
        workspace_digest: view.snapshot().manifest_digest.to_hex(), generation,
        scope: service.scope.to_string(), direction: pin, profile: safe.then_some(profile),
        selected, impacts, answers, answers_complete: safe && owner_scan_complete, questions, recall: recall_observation,
        semantic_identity: String::new(), serialized_bytes: 0, non_claims: vec![
            "selection/exposure is not independent support, accepted belief, authority or completeness".to_owned(),
            "inspection never executes a plan, repeats an unknown action, expands a campaign or waives approval".to_owned(),
            "native work/ADR/policy/verifier owners alone admit subsequent actions and acceptance".to_owned(),
            "requested subject/work values are comparisons, not observed live owner state".to_owned(),
            "backend index/history/belief/access-check preparation cost unmeasured; final context bytes are not total work".to_owned(),
            "external Kiln/Lattice/Memory Lab consumers not qualified by this local manifest".to_owned(),
        ] };
    // Exclude host elapsed/cold-cache cost from semantic identity, not from the
    // observed-cost report. Equivalent completed selections keep one identity.
    let semantic = serde_json::to_vec(&(&manifest.query, &manifest.workspace,
        &manifest.workspace_digest, manifest.generation, &manifest.scope, &manifest.direction,
        &manifest.profile, &manifest.selected.items, &manifest.selected.omissions,
        &manifest.impacts, (&manifest.answers, manifest.answers_complete), &manifest.questions,
        &manifest.selected.execution, &manifest.selected.coverage,
        (&manifest.recall.execution, &manifest.recall.coverage, &manifest.recall.modes)))?;
    manifest.semantic_identity = mneme_core::ContentDigest::of_source_bytes(&semantic).to_hex();
    // The size field contributes its own decimal width. Three passes suffice
    // under the fixed 2 MiB structural bound (at most seven decimal digits).
    for _ in 0..3 { manifest.serialized_bytes = serde_json::to_vec(&manifest)?.len(); }
    if manifest.serialized_bytes > 2 * 1024 * 1024 {
        return Err(invalid("context manifest exceeds 2 MiB structural bound"));
    }
    let _guard = workspace.eligibility_guard(generation)?;
    super::current_revision(&workspace, &view)?;
    Ok(manifest)
}

impl Builder<'_> {
    fn quote(&mut self, record: &mneme_core::RecordEnvelope, candidate: &mneme_recall::Candidate)
        -> Result<(), crate::model::UiError> {
        let pin = Pin::of(record);
        if self.visits >= self.query.limits.visits || records::eligible(self.view, record, self.scope).is_err()
            || candidate.source_revision != Some(record.revision_id) {
            self.omissions.push(Omission { pin: None, reason: "quote revised/ineligible or visit-limit".to_owned() });
            return Ok(());
        }
        if !self.seen.insert((pin.clone(), Role::Evidence)) { return Ok(()); }
        self.visits += 1;
        if candidate.text.len() > selection::MAX_BYTES.saturating_sub(self.bytes) {
            self.omissions.push(Omission { pin: Some(pin), reason: "quote preparation-byte-limit".to_owned() });
            return Ok(());
        }
        self.bytes += candidate.text.len();
        let exposure = self.query.exposure.iter().find(|item| item.pin == pin).map_or(0, |item| item.selections);
        self.items.push(Item { pin, role: Role::Evidence, text: candidate.text.clone(),
            quote: true, quote_span: candidate.span.map(|span| (span.start(), span.end())),
            authority: Authority::ProjectFact, owner: None,
            support: Support { status: "source-quote; not acceptance".to_owned(), applicable: None,
                independent: None, shared_ancestry: None, roots: Vec::new(), citations: Vec::new(),
                derivations: Vec::new(), complete: !candidate.text_truncated },
            selection_reason: "authorized exact source excerpt; source revision rechecked".to_owned(), exposure });
        Ok(())
    }

    fn reference(&mut self, pin: &Pin, role: Role, reason: &str) -> Result<(), crate::model::UiError> {
        if !self.seen.insert((pin.clone(), role)) { return Ok(()); }
        if self.visits >= self.query.limits.visits {
            self.omissions.push(Omission { pin: Some(pin.clone()), reason: "reference visit-limit".to_owned() });
            return Ok(());
        }
        self.visits += 1;
        let record = match records::resolve(self.view, pin, self.scope) {
            Ok(record) => record,
            Err(_) => {
                self.omissions.push(Omission { pin: None, reason: "referenced record revised, missing or ineligible; identity withheld".to_owned() });
                return Ok(());
            }
        };
        let mut support = Support { status: "authored-record; not empirical acceptance".to_owned(),
            applicable: None, independent: None, shared_ancestry: None, roots: Vec::new(),
            citations: Vec::new(), derivations: Vec::new(), complete: true };
        let text = match record.kind {
            mneme_core::RecordKind::Assertion => {
                let remaining = self.query.limits.visits.saturating_sub(self.visits);
                if remaining == 0 {
                    self.omissions.push(Omission { pin: Some(pin.clone()), reason: "explanation visit-limit".to_owned() });
                    return Ok(());
                }
                let explanation = self.view.explain(record.record_id, mneme_memory::Policy {
                    max_explanation_nodes: remaining.min(64), max_excerpt_bytes: 0 })?;
                self.visits += usize::try_from(explanation.visited_nodes).map_err(|_| invalid("explanation work exceeds host range"))?;
                support.status = explanation.assertion.lifecycle.symbol().to_owned();
                support.applicable = self.applicable.as_ref().map(|set| set.contains(&record.record_id));
                support.complete = !explanation.truncated;
                support.independent = (!explanation.truncated).then_some(explanation.corroboration.independent_supports);
                support.shared_ancestry = (!explanation.truncated).then_some(explanation.corroboration.shared_ancestry);
                for (source, revision) in &explanation.corroboration.roots {
                    if let Ok(source) = self.view.source_at(*source, *revision)
                        && records::eligible(self.view, &source.record, self.scope).is_ok() {
                        support.roots.push(Pin::of(&source.record));
                    } else { support.complete = false; }
                }
                for evidence in &explanation.evidence {
                    if evidence.inaccessible { support.complete = false; continue; }
                    let Ok(record) = self.view.record(evidence.evidence) else { support.complete = false; continue; };
                    let source = self.view.source_at(evidence.source, evidence.source_revision)?;
                    if records::eligible(self.view, record, self.scope).is_err()
                        || records::resolve(self.view, &Pin::of(&source.record), self.scope).is_err() {
                        support.complete = false; continue;
                    }
                    let typed = self.view.evidence(evidence.evidence)?;
                    support.citations.push(Citation { evidence: Pin::of(record), source: Pin::of(&source.record),
                        source_digest: source.digest().map(|digest| digest.to_hex()),
                        byte_start: evidence.span_start, byte_end: evidence.span_end,
                        relation: match typed.relation { mneme_memory::SupportRelation::Supports => "supports",
                            mneme_memory::SupportRelation::Challenges => "challenges" }.to_owned(),
                        eligible: evidence.eligible });
                }
                for alternative in &explanation.derivations {
                    if let Ok(record) = self.view.record(alternative.derivation)
                        && records::eligible(self.view, record, self.scope).is_ok() {
                        support.derivations.push(Derivation { pin: Pin::of(record),
                            rule: alternative.rule_id.clone(), rule_version: alternative.rule_version,
                            eligible: alternative.eligible });
                    } else { support.complete = false; }
                }
                // Assertion text remains a claim, never an exact source quote.
                format!("{} {} {}", explanation.assertion.subject,
                    explanation.assertion.predicate, mneme_core::text::render(&explanation.assertion.value))
            }
            mneme_core::RecordKind::SourceRevision => {
                let source = self.view.source(record.record_id)?;
                // No unbounded original read to produce a small context.
                // Production recall supplies exact bounded quotes separately.
                format!("exact source reference {}; availability {}; content digest {}",
                    pin.record, format!("{:?}", source.availability),
                    source.digest().map(|digest| digest.to_hex()).unwrap_or_else(|| "unavailable".to_owned()))
            }
            mneme_core::RecordKind::Episode => {
                let episode = self.view.episode(record.record_id)?;
                format!("{} by {}: {}", episode.episode_type.name(), episode.actor, episode.summary)
            }
            mneme_core::RecordKind::Checkpoint => {
                let (_, episodes, outcomes) = self.view.checkpoint_revision(record.record_id)?;
                let text = mneme_core::text::render(&record.payload.to_value());
                for id in episodes.into_iter().chain(outcomes) {
                    let episode = self.view.episode(id)?;
                    let role = match episode.episode_type {
                        mneme_memory::EpisodeType::Intent => Role::IntendedAction,
                        mneme_memory::EpisodeType::Attempt => Role::Attempt,
                        mneme_memory::EpisodeType::Outcome => Role::ObservedOutcome,
                        _ => Role::Evidence,
                    };
                    self.reference(&Pin::of(&episode.record), role, "checkpoint episode; recorded kind is not a completion inference")?;
                }
                text
            }
            _ => mneme_core::text::render(&record.payload.to_value()),
        };
        // Bound preparation independently of the final packed result.
        if text.len() > self.query.limits.bytes || text.len() > selection::MAX_BYTES.saturating_sub(self.bytes) {
            self.omissions.push(Omission { pin: Some(pin.clone()), reason: "preparation-byte-limit".to_owned() });
            return Ok(());
        }
        self.bytes += text.len();
        let exposure = self.query.exposure.iter().find(|item| item.pin == *pin).map_or(0, |item| item.selections);
        self.items.push(Item { pin: pin.clone(), role, text, quote: false, quote_span: None, authority: Authority::ProjectFact,
            owner: None, support, selection_reason: reason.to_owned(), exposure });
        Ok(())
    }
}
