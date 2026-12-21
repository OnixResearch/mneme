//! Ephyra-style deterministic seeded stateful workspace/CLI invariant tests (`#96`).
//!
//! Drives real Mneme workspaces across multi-step randomized operation sequences
//! covering `record` (sources, episodes, assertions), `accept`, `retract`,
//! `supersede`, `checkpoint`, `recall`, `explain`, `verify`, `export`/`import`,
//! `retain`/suppression, and idempotent replay across multiple scopes, asserting
//! strict invariants after every step.

use std::collections::{BTreeMap, BTreeSet};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const SCOPE_NAMES: [&str; 3] = ["alpha", "beta", "gamma"];
const ACTOR: &str = "ephyra-fuzzer";
const AS_OF_NANOS: i64 = 10_000_000;

/// Deterministic SplitMix64 PRNG so every fuzz seed replays identically.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_usize(&mut self, bound: usize) -> TestResult<usize> {
        let bound_u64 = u64::try_from(bound)?;
        if bound_u64 == 0 {
            return Ok(0);
        }
        Ok(usize::try_from(self.next_u64() % bound_u64)?)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModelLifecycle {
    Proposed,
    Accepted,
    Retracted,
    Superseded,
}

#[derive(Clone, Debug)]
struct ModelSource {
    scope_idx: usize,
    rev: mneme_core::RevisionId,
    token: String,
    forgotten: bool,
}

#[derive(Clone, Debug)]
struct ModelAssertion {
    scope_idx: usize,
    source_id: mneme_core::RecordId,
    lifecycle: ModelLifecycle,
    token: String,
    predicate: String,
}

#[derive(Clone)]
struct ReplayableBatch {
    scope: mneme_core::ScopeId,
    idempotency_key: String,
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SequenceExpectation {
    Unchanged,
    StrictlyIncreased,
}

struct StateMachine {
    root: std::path::PathBuf,
    scopes: Vec<mneme_core::ScopeId>,
    entities: Vec<mneme_core::RecordId>,
    rng: Rng,
    next_id_counter: u64,
    last_sequence: u64,
    last_revision: mneme_core::WorkspaceRevisionId,
    sources: BTreeMap<mneme_core::RecordId, ModelSource>,
    assertions: BTreeMap<mneme_core::RecordId, ModelAssertion>,
    episodes: Vec<(usize, mneme_core::RecordId)>,
    checkpoints: Vec<(usize, mneme_core::RecordId)>,
    replay_log: Vec<ReplayableBatch>,
    op_counts: BTreeMap<&'static str, u64>,
}

impl StateMachine {
    fn create(root: std::path::PathBuf, seed: u64) -> TestResult<Self> {
        let scopes: Vec<mneme_core::ScopeId> = SCOPE_NAMES
            .iter()
            .map(|name| mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, *name))
            .collect::<Result<Vec<_>, _>>()?;

        let mut ws = mneme_store::Workspace::create(&root, fixed_workspace_config())?;
        let mut entities = Vec::with_capacity(scopes.len());
        let mut next_id_counter = 1_u64;

        for (idx, sc) in scopes.iter().enumerate() {
            let entity_id = make_record_id(next_id_counter);
            next_id_counter = next_id_counter.saturating_add(1);
            let entity_rev = make_revision_id(next_id_counter);
            next_id_counter = next_id_counter.saturating_add(1);

            let template = mneme_core::fixtures::entity();
            let mut payload = template.payload;
            let _ = payload.insert(
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string(format!("entity-{}", SCOPE_NAMES[idx])),
            );
            let draft = mneme_store::RecordDraft {
                schema_version: template.schema_version,
                kind: mneme_core::RecordKind::Entity,
                record_id: entity_id,
                revision_id: entity_rev,
                predecessor: None,
                scope: sc.clone(),
                payload,
            };
            let mut engine = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
            let _ = engine.commit(mneme_memory::Batch {
                actor: ACTOR.to_owned(),
                scope: sc.clone(),
                idempotency_key: format!("seed-entity-{seed}-{idx}"),
                records: vec![draft],
                source_blobs: Vec::new(),
                publications: Vec::new(),
            })?;
            entities.push(entity_id);
        }

        let status = ws.status()?;
        Ok(Self {
            root,
            scopes,
            entities,
            rng: Rng::new(seed),
            next_id_counter,
            last_sequence: status.sequence,
            last_revision: status.revision,
            sources: BTreeMap::new(),
            assertions: BTreeMap::new(),
            episodes: Vec::new(),
            checkpoints: Vec::new(),
            replay_log: Vec::new(),
            op_counts: BTreeMap::new(),
        })
    }

    fn alloc_record_id(&mut self) -> mneme_core::RecordId {
        let id = make_record_id(self.next_id_counter);
        self.next_id_counter = self.next_id_counter.saturating_add(1);
        id
    }

    fn alloc_revision_id(&mut self) -> mneme_core::RevisionId {
        let id = make_revision_id(self.next_id_counter);
        self.next_id_counter = self.next_id_counter.saturating_add(1);
        id
    }

    fn bump_op(&mut self, name: &'static str) {
        let count = self.op_counts.entry(name).or_insert(0);
        *count = count.saturating_add(1);
    }

    fn run_step(&mut self, step: usize) -> TestResult {
        let scope_idx = self.rng.next_usize(self.scopes.len())?;
        let roll = self.rng.next_usize(100)?;
        let expectation = if step < 6 || roll < 28 {
            self.op_record_source_and_assertion(scope_idx, step)?
        } else if roll < 42 {
            self.op_accept_assertion(step)?
        } else if roll < 52 {
            self.op_retract_assertion(step)?
        } else if roll < 62 {
            self.op_supersede_assertion(step)?
        } else if roll < 70 {
            self.op_record_episode(scope_idx, step)?
        } else if roll < 77 {
            self.op_record_checkpoint(scope_idx, step)?
        } else if roll < 84 {
            self.op_explain_and_recall(scope_idx)?
        } else if roll < 90 {
            self.op_retain_suppress(step)?
        } else if roll < 95 {
            self.op_export_and_restore(scope_idx)?
        } else {
            self.op_replay_idempotent()?
        };

        self.assert_all_invariants(expectation, step)?;
        Ok(())
    }

    fn op_record_source_and_assertion(
        &mut self,
        scope_idx: usize,
        step: usize,
    ) -> TestResult<SequenceExpectation> {
        self.bump_op("record");
        let sc = self.scopes[scope_idx].clone();
        let entity_id = self.entities[scope_idx];
        let src_id = self.alloc_record_id();
        let src_rev = self.alloc_revision_id();
        let ev_id = self.alloc_record_id();
        let ev_rev = self.alloc_revision_id();
        let assertion_id = self.alloc_record_id();
        let assertion_rev = self.alloc_revision_id();

        let token = format!(
            "scope_{}_tok_{step}_{}",
            SCOPE_NAMES[scope_idx], self.next_id_counter
        );
        let predicate = format!("fact_{step}");
        let body = format!(
            "= Note {step}\n\nScoped claim for {} carries unique token {token}.\n",
            SCOPE_NAMES[scope_idx]
        );
        let path_hint = format!(
            "notes/{}-{step}-{}.adoc",
            SCOPE_NAMES[scope_idx], self.next_id_counter
        );
        let (src_draft, src_blob) = mneme_memory::build_source(
            src_id,
            src_rev,
            &sc,
            mneme_memory::SourceOptions {
                bytes: body.as_bytes(),
                media_type: "text/asciidoc",
                entity: Some(entity_id),
                path_hint: Some(&path_hint),
            },
        )?;
        let ev_draft = mneme_memory::build_evidence(
            ev_id,
            ev_rev,
            &sc,
            mneme_memory::EvidenceOptions {
                assertion: assertion_id,
                source: src_id,
                source_revision: src_rev,
                span: None,
                anchor: Some("body"),
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::AuthoredStatement,
                ancestry: &[],
            },
        );
        let ev_ref = [mneme_core::Reference::local(
            ev_id,
            mneme_core::RecordKind::Evidence,
        )];
        let assertion_draft = mneme_memory::build_proposed_assertion(
            assertion_id,
            assertion_rev,
            &sc,
            mneme_memory::ProposedAssertionOptions {
                subject: entity_id,
                predicate: &predicate,
                value: mneme_core::Value::string(&token),
                stance: mneme_memory::Stance::Affirm,
                origin: mneme_core::Origin::AuthoredStatement,
                asserted_by: ACTOR,
                valid_time: mneme_core::ValidTime::Bounded {
                    start: Some(mneme_core::Timestamp::from_nanos(1_000)),
                    end: None,
                },
                evidence: &ev_ref,
                extraction: None,
                superseded_by: None,
            },
        );

        let key = format!("op-record-{step}-{}", self.next_id_counter);
        let replayable = ReplayableBatch {
            scope: sc.clone(),
            idempotency_key: key.clone(),
            records: vec![src_draft, ev_draft, assertion_draft],
            source_blobs: vec![src_blob],
        };
        let mut ws = open_workspace(&self.root)?;
        let mut engine = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
        let _ = engine.commit(mneme_memory::Batch {
            actor: ACTOR.to_owned(),
            scope: sc,
            idempotency_key: key,
            records: replayable.records.clone(),
            source_blobs: replayable.source_blobs.clone(),
            publications: Vec::new(),
        })?;

        self.sources.insert(
            src_id,
            ModelSource {
                scope_idx,
                rev: src_rev,
                token: token.clone(),
                forgotten: false,
            },
        );
        self.assertions.insert(
            assertion_id,
            ModelAssertion {
                scope_idx,
                source_id: src_id,
                lifecycle: ModelLifecycle::Proposed,
                token,
                predicate,
            },
        );
        self.replay_log.push(replayable);
        Ok(SequenceExpectation::StrictlyIncreased)
    }

    fn op_accept_assertion(&mut self, step: usize) -> TestResult<SequenceExpectation> {
        let candidates: Vec<mneme_core::RecordId> = self
            .assertions
            .iter()
            .filter(|(_, a)| {
                a.lifecycle == ModelLifecycle::Proposed
                    && self.sources.get(&a.source_id).is_some_and(|s| !s.forgotten)
            })
            .map(|(id, _)| *id)
            .collect();
        if candidates.is_empty() {
            let scope_idx = self.rng.next_usize(self.scopes.len())?;
            return self.op_record_source_and_assertion(scope_idx, step);
        }
        self.bump_op("accept");
        let target_id = candidates[self.rng.next_usize(candidates.len())?];
        let scope_idx = self.assertions[&target_id].scope_idx;
        let sc = self.scopes[scope_idx].clone();
        let dec_id = self.alloc_record_id();
        let dec_rev = self.alloc_revision_id();
        let new_rev = self.alloc_revision_id();

        let mut ws = open_workspace(&self.root)?;
        let base = ws.current_revision()?;
        let current = ws
            .record_revisions(target_id)?
            .last()
            .cloned()
            .ok_or("missing assertion revision")?;
        let decision = mneme_memory::build_decision(
            dec_id,
            dec_rev,
            &sc,
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::Acceptance,
                target: target_id,
                actor: ACTOR,
                policy: "ephyra/v1",
                input_revision: base,
                outcome: mneme_core::Lifecycle::Accepted.symbol(),
                rationale: "ephyra accept",
                evidence: &[],
                related: &[],
            },
        );
        let updated = mneme_memory::build_assertion_revision(
            &current,
            new_rev,
            mneme_core::Lifecycle::Accepted,
            mneme_core::Reference::local(dec_id, mneme_core::RecordKind::Decision),
            None,
        );
        let key = format!("op-accept-{step}-{}", self.next_id_counter);
        let replayable = ReplayableBatch {
            scope: sc.clone(),
            idempotency_key: key.clone(),
            records: vec![decision, updated],
            source_blobs: Vec::new(),
        };
        let mut engine = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
        let _ = engine.commit(mneme_memory::Batch {
            actor: ACTOR.to_owned(),
            scope: sc,
            idempotency_key: key,
            records: replayable.records.clone(),
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })?;
        if let Some(entry) = self.assertions.get_mut(&target_id) {
            entry.lifecycle = ModelLifecycle::Accepted;
        }
        self.replay_log.push(replayable);
        Ok(SequenceExpectation::StrictlyIncreased)
    }

    fn op_retract_assertion(&mut self, step: usize) -> TestResult<SequenceExpectation> {
        let candidates: Vec<mneme_core::RecordId> = self
            .assertions
            .iter()
            .filter(|(_, a)| a.lifecycle == ModelLifecycle::Accepted)
            .map(|(id, _)| *id)
            .collect();
        if candidates.is_empty() {
            return self.op_accept_assertion(step);
        }
        self.bump_op("retract");
        let target_id = candidates[self.rng.next_usize(candidates.len())?];
        let scope_idx = self.assertions[&target_id].scope_idx;
        let sc = self.scopes[scope_idx].clone();
        let dec_id = self.alloc_record_id();
        let dec_rev = self.alloc_revision_id();
        let new_rev = self.alloc_revision_id();

        let mut ws = open_workspace(&self.root)?;
        let base = ws.current_revision()?;
        let current = ws
            .record_revisions(target_id)?
            .last()
            .cloned()
            .ok_or("missing assertion revision")?;
        let decision = mneme_memory::build_decision(
            dec_id,
            dec_rev,
            &sc,
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::Retraction,
                target: target_id,
                actor: ACTOR,
                policy: "ephyra/v1",
                input_revision: base,
                outcome: mneme_core::Lifecycle::Retracted.symbol(),
                rationale: "ephyra retract",
                evidence: &[],
                related: &[],
            },
        );
        let updated = mneme_memory::build_assertion_revision(
            &current,
            new_rev,
            mneme_core::Lifecycle::Retracted,
            mneme_core::Reference::local(dec_id, mneme_core::RecordKind::Decision),
            None,
        );
        let key = format!("op-retract-{step}-{}", self.next_id_counter);
        let mut engine = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
        let _ = engine.commit(mneme_memory::Batch {
            actor: ACTOR.to_owned(),
            scope: sc,
            idempotency_key: key,
            records: vec![decision, updated],
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })?;
        if let Some(entry) = self.assertions.get_mut(&target_id) {
            entry.lifecycle = ModelLifecycle::Retracted;
        }
        Ok(SequenceExpectation::StrictlyIncreased)
    }

    fn op_supersede_assertion(&mut self, step: usize) -> TestResult<SequenceExpectation> {
        let candidates: Vec<mneme_core::RecordId> = self
            .assertions
            .iter()
            .filter(|(_, a)| a.lifecycle == ModelLifecycle::Accepted)
            .map(|(id, _)| *id)
            .collect();
        if candidates.is_empty() {
            return self.op_accept_assertion(step);
        }
        self.bump_op("supersede");
        let old_id = candidates[self.rng.next_usize(candidates.len())?];
        let old_info = self.assertions[&old_id].clone();
        let sc = self.scopes[old_info.scope_idx].clone();
        let entity_id = self.entities[old_info.scope_idx];

        let new_src_id = self.alloc_record_id();
        let new_src_rev = self.alloc_revision_id();
        let new_ev_id = self.alloc_record_id();
        let new_ev_rev = self.alloc_revision_id();
        let new_assertion_id = self.alloc_record_id();
        let new_assertion_v1 = self.alloc_revision_id();
        let acc_dec_id = self.alloc_record_id();
        let acc_dec_rev = self.alloc_revision_id();
        let new_assertion_v2 = self.alloc_revision_id();
        let sup_dec_id = self.alloc_record_id();
        let sup_dec_rev = self.alloc_revision_id();
        let old_sup_rev = self.alloc_revision_id();

        let new_token = format!(
            "scope_{}_super_{step}_{}",
            SCOPE_NAMES[old_info.scope_idx], self.next_id_counter
        );
        let body =
            format!("= Replacement {step}\n\nSuperseding evidence with token {new_token}.\n");
        let sup_path_hint = format!("notes/supersede-{step}-{}.adoc", self.next_id_counter);
        let (src_draft, src_blob) = mneme_memory::build_source(
            new_src_id,
            new_src_rev,
            &sc,
            mneme_memory::SourceOptions {
                bytes: body.as_bytes(),
                media_type: "text/asciidoc",
                entity: Some(entity_id),
                path_hint: Some(&sup_path_hint),
            },
        )?;
        let ev_draft = mneme_memory::build_evidence(
            new_ev_id,
            new_ev_rev,
            &sc,
            mneme_memory::EvidenceOptions {
                assertion: new_assertion_id,
                source: new_src_id,
                source_revision: new_src_rev,
                span: None,
                anchor: Some("replacement"),
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::AuthoredStatement,
                ancestry: &[],
            },
        );
        let ev_refs = [mneme_core::Reference::local(
            new_ev_id,
            mneme_core::RecordKind::Evidence,
        )];
        let replacement_proposed = mneme_memory::build_proposed_assertion(
            new_assertion_id,
            new_assertion_v1,
            &sc,
            mneme_memory::ProposedAssertionOptions {
                subject: entity_id,
                predicate: &old_info.predicate,
                value: mneme_core::Value::string(&new_token),
                stance: mneme_memory::Stance::Affirm,
                origin: mneme_core::Origin::AuthoredStatement,
                asserted_by: ACTOR,
                valid_time: mneme_core::ValidTime::Bounded {
                    start: Some(mneme_core::Timestamp::from_nanos(1_000)),
                    end: None,
                },
                evidence: &ev_refs,
                extraction: None,
                superseded_by: None,
            },
        );

        let mut ws = open_workspace(&self.root)?;
        {
            let mut engine = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
            let _ = engine.commit(mneme_memory::Batch {
                actor: ACTOR.to_owned(),
                scope: sc.clone(),
                idempotency_key: format!("op-super-seed-{step}-{}", self.next_id_counter),
                records: vec![src_draft, ev_draft, replacement_proposed],
                source_blobs: vec![src_blob],
                publications: Vec::new(),
            })?;
        }
        let base_after_seed = ws.current_revision()?;
        let new_current = ws
            .record_revisions(new_assertion_id)?
            .last()
            .cloned()
            .ok_or("missing new assertion")?;
        let old_current = ws
            .record_revisions(old_id)?
            .last()
            .cloned()
            .ok_or("missing old assertion")?;
        let accept_dec = mneme_memory::build_decision(
            acc_dec_id,
            acc_dec_rev,
            &sc,
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::Acceptance,
                target: new_assertion_id,
                actor: ACTOR,
                policy: "ephyra/v1",
                input_revision: base_after_seed,
                outcome: mneme_core::Lifecycle::Accepted.symbol(),
                rationale: "accept replacement",
                evidence: &[],
                related: &[],
            },
        );
        let replacement_accepted = mneme_memory::build_assertion_revision(
            &new_current,
            new_assertion_v2,
            mneme_core::Lifecycle::Accepted,
            mneme_core::Reference::local(acc_dec_id, mneme_core::RecordKind::Decision),
            None,
        );
        let sup_dec = mneme_memory::build_decision(
            sup_dec_id,
            sup_dec_rev,
            &sc,
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::Supersession,
                target: old_id,
                actor: ACTOR,
                policy: "ephyra/v1",
                input_revision: base_after_seed,
                outcome: mneme_core::Lifecycle::Superseded.symbol(),
                rationale: "superseded by newer claim",
                evidence: &[],
                related: &[mneme_core::Reference::local(
                    new_assertion_id,
                    mneme_core::RecordKind::Assertion,
                )],
            },
        );
        let old_superseded = mneme_memory::build_assertion_revision(
            &old_current,
            old_sup_rev,
            mneme_core::Lifecycle::Superseded,
            mneme_core::Reference::local(sup_dec_id, mneme_core::RecordKind::Decision),
            Some(mneme_core::Reference::local(
                new_assertion_id,
                mneme_core::RecordKind::Assertion,
            )),
        );
        let mut engine = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
        let _ = engine.commit(mneme_memory::Batch {
            actor: ACTOR.to_owned(),
            scope: sc,
            idempotency_key: format!("op-super-apply-{step}-{}", self.next_id_counter),
            records: vec![accept_dec, replacement_accepted, sup_dec, old_superseded],
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })?;

        self.sources.insert(
            new_src_id,
            ModelSource {
                scope_idx: old_info.scope_idx,
                rev: new_src_rev,
                token: new_token.clone(),
                forgotten: false,
            },
        );
        if let Some(entry) = self.assertions.get_mut(&old_id) {
            entry.lifecycle = ModelLifecycle::Superseded;
        }
        self.assertions.insert(
            new_assertion_id,
            ModelAssertion {
                scope_idx: old_info.scope_idx,
                source_id: new_src_id,
                lifecycle: ModelLifecycle::Accepted,
                token: new_token,
                predicate: old_info.predicate,
            },
        );
        Ok(SequenceExpectation::StrictlyIncreased)
    }

    fn op_record_episode(
        &mut self,
        scope_idx: usize,
        step: usize,
    ) -> TestResult<SequenceExpectation> {
        self.bump_op("episode");
        let sc = self.scopes[scope_idx].clone();
        let ep_id = self.alloc_record_id();
        let ep_rev = self.alloc_revision_id();
        let ts = mneme_core::Timestamp::from_nanos(
            i64::try_from(step.saturating_add(1))?.saturating_mul(1_000),
        );
        let draft = mneme_memory::build_episode(
            ep_id,
            ep_rev,
            &sc,
            mneme_memory::EpisodeOptions {
                actor: ACTOR,
                episode_type: "observation",
                occurred: mneme_core::ValidTime::Bounded {
                    start: Some(ts),
                    end: Some(ts),
                },
                summary: &format!("Episode {step} in {}", SCOPE_NAMES[scope_idx]),
                source: None,
                related: &[],
            },
        );
        let mut ws = open_workspace(&self.root)?;
        let mut engine = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
        let _ = engine.commit(mneme_memory::Batch {
            actor: ACTOR.to_owned(),
            scope: sc,
            idempotency_key: format!("op-episode-{step}-{}", self.next_id_counter),
            records: vec![draft],
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })?;
        self.episodes.push((scope_idx, ep_id));
        Ok(SequenceExpectation::StrictlyIncreased)
    }

    fn op_record_checkpoint(
        &mut self,
        scope_idx: usize,
        step: usize,
    ) -> TestResult<SequenceExpectation> {
        self.bump_op("checkpoint");
        let sc = self.scopes[scope_idx].clone();
        let cp_id = self.alloc_record_id();
        let cp_rev = self.alloc_revision_id();
        let scope_episodes: Vec<mneme_core::Reference> = self
            .episodes
            .iter()
            .filter(|(idx, _)| *idx == scope_idx)
            .take(3)
            .map(|(_, id)| mneme_core::Reference::local(*id, mneme_core::RecordKind::Episode))
            .collect();

        let mut ws = open_workspace(&self.root)?;
        let current_rev = ws.current_revision()?;
        let draft = mneme_memory::build_checkpoint(
            cp_id,
            cp_rev,
            &sc,
            mneme_memory::CheckpointOptions {
                goal: &format!("checkpoint-{step}-{}", SCOPE_NAMES[scope_idx]),
                state: "in-progress",
                episodes: &scope_episodes,
                verified_outcomes: &[],
                revision: current_rev,
                note: Some("ephyra state checkpoint"),
            },
        );
        let mut engine = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
        let _ = engine.commit(mneme_memory::Batch {
            actor: ACTOR.to_owned(),
            scope: sc,
            idempotency_key: format!("op-checkpoint-{step}-{}", self.next_id_counter),
            records: vec![draft],
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })?;
        self.checkpoints.push((scope_idx, cp_id));
        Ok(SequenceExpectation::StrictlyIncreased)
    }

    fn op_explain_and_recall(&mut self, scope_idx: usize) -> TestResult<SequenceExpectation> {
        self.bump_op("explain_recall");
        let mut ws = open_workspace(&self.root)?;
        let head = ws.current_revision()?;
        let sc = self.scopes[scope_idx].clone();

        // Explain an accepted assertion in this scope if one exists.
        if let Some((&assertion_id, model)) = self
            .assertions
            .iter()
            .find(|(_, a)| a.scope_idx == scope_idx && a.lifecycle == ModelLifecycle::Accepted)
        {
            let engine = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
            let explanation = engine.explain(
                assertion_id,
                mneme_memory::Policy {
                    max_explanation_nodes: 32,
                    max_excerpt_bytes: 256,
                },
            )?;
            assert_eq!(explanation.assertion.record.record_id, assertion_id);
            assert_eq!(explanation.assertion.record.scope, sc);
            assert_eq!(
                explanation.assertion.lifecycle,
                mneme_core::Lifecycle::Accepted
            );

            // Recall this accepted assertion's token if its backing source is not forgotten.
            if self
                .sources
                .get(&model.source_id)
                .is_some_and(|s| !s.forgotten)
            {
                let mut recall = mneme_recall::Service::new(&mut ws);
                let mut req = mneme_recall::Request::lexical(
                    ACTOR,
                    sc.clone(),
                    head,
                    mneme_core::Timestamp::from_nanos(AS_OF_NANOS),
                    &model.token,
                );
                req.access = mneme_memory::Access::Operator;
                let recalled = recall.recall(req)?;
                assert!(
                    recalled
                        .candidates
                        .iter()
                        .any(|candidate| candidate.text.contains(&model.token)),
                    "expected recall hit containing {}",
                    model.token
                );
                for candidate in &recalled.candidates {
                    if let Some(src_id) = candidate.source
                        && let Some(src_model) = self.sources.get(&src_id)
                    {
                        assert_eq!(src_model.scope_idx, scope_idx);
                    }
                    for (foreign_idx, foreign_name) in SCOPE_NAMES.iter().enumerate() {
                        if foreign_idx != scope_idx {
                            let foreign_marker = format!("scope_{foreign_name}_");
                            assert!(!candidate.text.contains(&foreign_marker));
                        }
                    }
                }
            }
        }
        Ok(SequenceExpectation::Unchanged)
    }

    fn op_retain_suppress(&mut self, step: usize) -> TestResult<SequenceExpectation> {
        let candidates: Vec<(mneme_core::RecordId, usize)> = self
            .sources
            .iter()
            .filter(|(_, src)| !src.forgotten)
            .map(|(id, src)| (*id, src.scope_idx))
            .collect();
        if candidates.is_empty() {
            return Ok(SequenceExpectation::Unchanged);
        }
        self.bump_op("retain");
        let (src_id, scope_idx) = candidates[self.rng.next_usize(candidates.len())?];
        let sc = self.scopes[scope_idx].clone();

        let mut ws = open_workspace(&self.root)?;
        let base_revision = ws.current_revision()?;
        let mut retention = mneme_retention::Engine::new(&mut ws);
        let _ = retention.execute(mneme_retention::Request {
            actor: ACTOR.to_owned(),
            scope: sc,
            base_revision,
            idempotency_key: format!("op-retain-forget-{step}-{}", self.next_id_counter),
            operation: mneme_retention::OperationKind::Forget,
            selector: mneme_retention::Selector::Source(src_id),
            effective: None,
            policy: mneme_retention::Policy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: false,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        })?;

        if let Some(src) = self.sources.get_mut(&src_id) {
            src.forgotten = true;
        }
        // Any assertion solely backed by this forgotten source is no longer expected active
        // if retention retracted it; verify exact belief state dynamically in model sync.
        let view = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator).view()?;
        for (aid, model) in &mut self.assertions {
            if model.source_id == src_id
                && let Ok(assertion) = view.assertion(*aid)
                && assertion.lifecycle == mneme_core::Lifecycle::Retracted
            {
                model.lifecycle = ModelLifecycle::Retracted;
            }
        }
        Ok(SequenceExpectation::StrictlyIncreased)
    }

    fn op_export_and_restore(&mut self, scope_idx: usize) -> TestResult<SequenceExpectation> {
        self.bump_op("export_restore");
        let sc = self.scopes[scope_idx].clone();
        let scratch = tempfile::tempdir()?;
        let archive = scratch.path().join("backup.tar");
        let restored_root = scratch.path().join("restored");

        let scope_has_forgotten = self
            .sources
            .values()
            .any(|src| src.scope_idx == scope_idx && src.forgotten);
        let export_result = {
            let ws = open_workspace(&self.root)?;
            ws.export_portable(&archive, &sc)
        };
        match export_result {
            Ok(report) => {
                assert_eq!(report.scope, sc);
                self.bump_op("export_restore_ok");
            }
            Err(mneme_store::Failure::PortableArchive(_)) if scope_has_forgotten => {
                // Fail-closed invariant: when a forgotten source omits a record still referenced
                // by an earlier batch, export refuses rather than emitting an unrestorable archive.
                assert!(!archive.exists());
                return Ok(SequenceExpectation::Unchanged);
            }
            Err(other) => return Err(other.into()),
        }

        let restore_report =
            mneme_store::portability::restore(&archive, &restored_root, fixed_workspace_config())?;
        assert_eq!(restore_report.scope, sc);

        // Restored workspace must pass full cryptographic verification.
        let verify = mneme_store::verify_workspace(&restored_root, mneme_store::VerifyMode::Full)?;
        assert!(verify.is_healthy());
        assert!(verify.issues.is_empty());

        // Zero foreign-scope records may exist in the restored backup, and every
        // exported current record in `sc` roundtrips with identical identity, revision, and lifecycle.
        let primary_ws = open_workspace(&self.root)?;
        let primary_snap = primary_ws.snapshot()?;
        let restored_ws = open_workspace(&restored_root)?;
        let restored_snap = restored_ws.snapshot()?;
        for record in &restored_snap.records {
            assert_eq!(
                record.scope, sc,
                "foreign scope record leaked into portable backup!"
            );
        }

        if !scope_has_forgotten {
            let primary_scope_records: BTreeMap<_, _> = primary_snap
                .records
                .iter()
                .filter(|r| r.scope == sc)
                .map(|r| {
                    (
                        r.record_id,
                        (r.revision_id, r.kind, r.assertion_lifecycle()),
                    )
                })
                .collect();
            let restored_scope_records: BTreeMap<_, _> = restored_snap
                .records
                .iter()
                .map(|r| {
                    (
                        r.record_id,
                        (r.revision_id, r.kind, r.assertion_lifecycle()),
                    )
                })
                .collect();
            assert_eq!(restored_scope_records, primary_scope_records);
        }

        // Retracted and superseded assertions are never active beliefs in the restored workspace.
        let restored_active = active_belief_ids(&restored_root, &sc)?;
        for (&aid, model) in &self.assertions {
            if model.scope_idx == scope_idx
                && matches!(
                    model.lifecycle,
                    ModelLifecycle::Retracted
                        | ModelLifecycle::Superseded
                        | ModelLifecycle::Proposed
                )
            {
                assert!(!restored_active.contains(&aid));
            }
        }
        Ok(SequenceExpectation::Unchanged)
    }

    fn op_replay_idempotent(&mut self) -> TestResult<SequenceExpectation> {
        if self.replay_log.is_empty() {
            return Ok(SequenceExpectation::Unchanged);
        }
        self.bump_op("replay");
        let entry = self.replay_log[self.rng.next_usize(self.replay_log.len())?].clone();
        let mut ws = open_workspace(&self.root)?;
        let before = ws.status()?;
        let mut engine = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
        let _ = engine.commit(mneme_memory::Batch {
            actor: ACTOR.to_owned(),
            scope: entry.scope,
            idempotency_key: entry.idempotency_key,
            records: entry.records,
            source_blobs: entry.source_blobs,
            publications: Vec::new(),
        })?;
        let after = ws.status()?;
        assert_eq!(after.sequence, before.sequence);
        assert_eq!(after.revision, before.revision);
        Ok(SequenceExpectation::Unchanged)
    }

    fn assert_all_invariants(
        &mut self,
        expectation: SequenceExpectation,
        step: usize,
    ) -> TestResult {
        // 1. Monotonic revision sequence check.
        let mut ws = open_workspace(&self.root)?;
        let status = ws.status()?;
        match expectation {
            SequenceExpectation::Unchanged => {
                assert_eq!(status.sequence, self.last_sequence, "step {step}");
                assert_eq!(status.revision, self.last_revision, "step {step}");
            }
            SequenceExpectation::StrictlyIncreased => {
                assert!(
                    status.sequence > self.last_sequence,
                    "step {step}: expected sequence > {}, got {}",
                    self.last_sequence,
                    status.sequence
                );
                assert_ne!(status.revision, self.last_revision, "step {step}");
            }
        }
        self.last_sequence = status.sequence;
        self.last_revision = status.revision;

        // 2. Cryptographic `workspace verify` soundness after EVERY step.
        let verify = mneme_store::verify_workspace(&self.root, mneme_store::VerifyMode::Full)?;
        assert!(
            verify.is_healthy(),
            "step {step}: workspace verify unhealthy: {:?}",
            verify.issues
        );
        assert!(verify.issues.is_empty());

        // 3. Per-scope belief invariants & zero cross-scope leakage.
        let view = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator).view()?;
        for (scope_idx, sc) in self.scopes.iter().enumerate() {
            let belief_view = mneme_memory::BeliefView {
                scope: sc.clone(),
                at: mneme_core::Timestamp::from_nanos(AS_OF_NANOS),
                include_hypothetical: false,
                include_disputed: true,
            };
            let active =
                view.current_beliefs_in_layer(&belief_view, mneme_memory::QueryLayer::Certain)?;
            let mut active_ids = BTreeSet::new();
            for (assertion, _) in &active {
                // Zero cross-scope leakage in beliefs.
                assert_eq!(assertion.record.scope, *sc);
                assert_eq!(assertion.lifecycle, mneme_core::Lifecycle::Accepted);
                active_ids.insert(assertion.record.record_id);
            }

            // Retracted, superseded, and proposed assertions must NEVER be active beliefs.
            for (&aid, model) in &self.assertions {
                if model.scope_idx != scope_idx {
                    assert!(
                        !active_ids.contains(&aid),
                        "step {step}: foreign assertion leaked into scope {sc}"
                    );
                    continue;
                }
                match model.lifecycle {
                    ModelLifecycle::Proposed
                    | ModelLifecycle::Retracted
                    | ModelLifecycle::Superseded => {
                        assert!(
                            !active_ids.contains(&aid),
                            "step {step}: {:?} assertion {} must never be active belief",
                            model.lifecycle,
                            aid.to_hex()
                        );
                    }
                    ModelLifecycle::Accepted => {
                        let source_live = self
                            .sources
                            .get(&model.source_id)
                            .is_some_and(|src| !src.forgotten);
                        if source_live {
                            assert!(
                                active_ids.contains(&aid),
                                "step {step}: accepted assertion {} missing from active beliefs",
                                aid.to_hex()
                            );
                        } else {
                            assert!(
                                !active_ids.contains(&aid),
                                "step {step}: assertion {} backed by forgotten source must not be active belief",
                                aid.to_hex()
                            );
                        }
                    }
                }
            }
        }

        // 4. Zero cross-scope leakage in lexical recall (and forgotten sources never returned).
        let head = ws.current_revision()?;
        let mut recall = mneme_recall::Service::new(&mut ws);
        for (scope_idx, sc) in self.scopes.iter().enumerate() {
            for (foreign_idx, foreign_name) in SCOPE_NAMES.iter().enumerate() {
                if foreign_idx == scope_idx {
                    continue;
                }
                let probe = format!("scope_{foreign_name}_tok_");
                let mut req = mneme_recall::Request::lexical(
                    ACTOR,
                    sc.clone(),
                    head,
                    mneme_core::Timestamp::from_nanos(AS_OF_NANOS),
                    &probe,
                );
                req.access = mneme_memory::Access::Operator;
                let recalled = recall.recall(req)?;
                for candidate in &recalled.candidates {
                    assert!(
                        !candidate.text.contains(&probe),
                        "step {step}: cross-scope recall leaked {probe} into {sc}"
                    );
                }
            }
            for (&src_id, src) in &self.sources {
                if src.scope_idx == scope_idx && src.forgotten {
                    let mut req = mneme_recall::Request::lexical(
                        ACTOR,
                        sc.clone(),
                        head,
                        mneme_core::Timestamp::from_nanos(AS_OF_NANOS),
                        &src.token,
                    );
                    req.access = mneme_memory::Access::Operator;
                    let recalled = recall.recall(req)?;
                    for candidate in &recalled.candidates {
                        assert_ne!(
                            candidate.source,
                            Some(src_id),
                            "step {step}: forgotten source {} leaked into recall",
                            src_id.to_hex()
                        );
                        let _ = src.rev;
                    }
                }
            }
        }

        Ok(())
    }
}

fn fixed_workspace_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig {
        clock: Box::new(mneme_store::FixedClock::new(
            mneme_core::Timestamp::from_nanos(5_000),
        )),
        faults: Box::new(mneme_store::NoFaults),
    }
}

fn open_workspace(root: &std::path::Path) -> TestResult<mneme_store::Workspace> {
    Ok(mneme_store::Workspace::open(
        root,
        fixed_workspace_config(),
    )?)
}

fn active_belief_ids(
    root: &std::path::Path,
    sc: &mneme_core::ScopeId,
) -> TestResult<BTreeSet<mneme_core::RecordId>> {
    let mut ws = open_workspace(root)?;
    let view = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator).view()?;
    let belief_view = mneme_memory::BeliefView {
        scope: sc.clone(),
        at: mneme_core::Timestamp::from_nanos(AS_OF_NANOS),
        include_hypothetical: false,
        include_disputed: true,
    };
    let beliefs = view.current_beliefs_in_layer(&belief_view, mneme_memory::QueryLayer::Certain)?;
    Ok(beliefs
        .into_iter()
        .map(|(assertion, _)| assertion.record.record_id)
        .collect())
}

fn make_record_id(counter: u64) -> mneme_core::RecordId {
    let mut bytes = [0_u8; 16];
    bytes[..8].copy_from_slice(&counter.to_be_bytes());
    bytes[8..].copy_from_slice(&0x0000_0000_cafe_babe_u64.to_be_bytes());
    mneme_core::RecordId::from_bytes(bytes)
}

fn make_revision_id(counter: u64) -> mneme_core::RevisionId {
    let mut bytes = [0_u8; 16];
    bytes[..8].copy_from_slice(&counter.to_be_bytes());
    bytes[8..].copy_from_slice(&0x0000_0000_beef_f00d_u64.to_be_bytes());
    mneme_core::RevisionId::from_bytes(bytes)
}

#[test]
fn ephyra_seeded_state_machine_invariants_hold_across_all_seeds() -> TestResult {
    let seeds = [0x1001_u64, 0x2002_u64, 0x3003_u64, 0x4004_u64];
    let steps_per_seed = 32_usize;

    let mut total_ops: BTreeMap<&'static str, u64> = BTreeMap::new();
    for seed in seeds {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join(format!("ws-{seed:x}"));
        let mut sm = StateMachine::create(root, seed)?;
        for step in 0..steps_per_seed {
            sm.run_step(step)?;
        }
        for (name, count) in sm.op_counts {
            let entry = total_ops.entry(name).or_insert(0);
            *entry = entry.saturating_add(count);
        }
    }

    // Verify the randomized state machine exercised every major operation family.
    for required in [
        "record",
        "accept",
        "retract",
        "supersede",
        "episode",
        "checkpoint",
        "explain_recall",
        "retain",
        "export_restore",
        "export_restore_ok",
        "replay",
    ] {
        let count = total_ops.get(required).copied().unwrap_or(0);
        assert!(count > 0, "expected state machine to execute {required}");
    }
    Ok(())
}

#[test]
fn ephyra_deterministic_replay_produces_identical_workspace_revisions() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root_a = dir.path().join("replay-a");
    let root_b = dir.path().join("replay-b");

    let mut sm_a = StateMachine::create(root_a.clone(), 0x7777_u64)?;
    let mut sm_b = StateMachine::create(root_b.clone(), 0x7777_u64)?;

    for step in 0..20 {
        sm_a.run_step(step)?;
        sm_b.run_step(step)?;
        assert_eq!(sm_a.last_sequence, sm_b.last_sequence);
    }

    let ws_a = open_workspace(&root_a)?;
    let ws_b = open_workspace(&root_b)?;
    let snap_a = ws_a.snapshot()?;
    let snap_b = ws_b.snapshot()?;
    assert_eq!(snap_a.sequence, snap_b.sequence);
    assert_eq!(snap_a.records.len(), snap_b.records.len());

    // Every record identity, revision, kind, scope, and assertion lifecycle matches identically.
    let summarize = |records: &[mneme_core::RecordEnvelope]| {
        let mut out: Vec<_> = records
            .iter()
            .map(|r| {
                (
                    r.record_id,
                    r.revision_id,
                    r.kind,
                    r.scope.clone(),
                    r.assertion_lifecycle(),
                )
            })
            .collect();
        out.sort_by_key(|(id, rev, _, _, _)| (*id, *rev));
        out
    };
    assert_eq!(summarize(&snap_a.records), summarize(&snap_b.records));

    for sc in &sm_a.scopes {
        assert_eq!(
            active_belief_ids(&root_a, sc)?,
            active_belief_ids(&root_b, sc)?
        );
    }
    Ok(())
}

#[test]
fn ephyra_cli_end_to_end_invariants_across_scopes_verify_backup_and_retain() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("cli-vault");
    let root_str = root.to_str().ok_or("utf8 root")?;

    // Drive workspace lifecycle through the real `mneme` CLI binary.
    let run = |args: &[&str]| -> TestResult<serde_json::Value> {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
            .args(args)
            .output()?;
        if !output.status.success() {
            return Err(format!(
                "mneme {:?} failed: {}",
                args,
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
        Ok(serde_json::from_slice(&output.stdout)?)
    };

    let init = run(&["workspace", "init", root_str])?;
    assert_eq!(init["sequence"], 0);

    // Seed two scopes with deterministic state machine steps, then verify via CLI commands.
    let mut sm = StateMachine::create(dir.path().join("cli-seeded"), 0x9999_u64)?;
    let seeded_root = sm.root.clone();
    let seeded_str = seeded_root.to_str().ok_or("utf8 seeded root")?;
    for step in 0..16 {
        sm.run_step(step)?;
    }

    let verify = run(&["workspace", "verify", seeded_str])?;
    assert_eq!(verify["healthy"], true);

    let status = run(&["workspace", "status", seeded_str])?;
    assert_eq!(status["sequence"].as_u64(), Some(sm.last_sequence));

    // CLI beliefs query per scope must strictly respect scope isolation & lifecycle.
    for (idx, name) in SCOPE_NAMES.iter().enumerate() {
        let scope_arg = format!("project:{name}");
        let beliefs = run(&[
            "memory",
            "beliefs",
            seeded_str,
            "--scope",
            &scope_arg,
            "--at",
            "1970-01-01T00:00:00.010000Z",
        ])?;
        let items = beliefs["beliefs"].as_array().ok_or("beliefs array")?;
        for item in items {
            assert_eq!(item["scope"].as_str(), Some(scope_arg.as_str()));
            assert_eq!(item["lifecycle"].as_str(), Some("accepted"));
            let _ = idx;
        }
    }

    // CLI portable backup + restore-backup + verify roundtrip.
    let archive = dir.path().join("alpha-cli.tar");
    let restored = dir.path().join("alpha-restored");
    let backup = run(&[
        "workspace",
        "backup",
        seeded_str,
        "--scope",
        "project:alpha",
        "--out",
        archive.to_str().ok_or("utf8 archive")?,
    ])?;
    assert_eq!(backup["scope"], "project:alpha");

    let restore = run(&[
        "workspace",
        "restore-backup",
        restored.to_str().ok_or("utf8 restored")?,
        "--archive",
        archive.to_str().ok_or("utf8 archive")?,
    ])?;
    assert_eq!(restore["scope"], "project:alpha");

    let restored_verify = run(&[
        "workspace",
        "verify",
        restored.to_str().ok_or("utf8 restored")?,
    ])?;
    assert_eq!(restored_verify["healthy"], true);
    Ok(())
}
