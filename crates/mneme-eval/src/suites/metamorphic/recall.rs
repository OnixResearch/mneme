//! Metamorphic relations for `mneme-recall`:
//! 1. Foreign-Scope Non-Interference
//! 2. Idempotent Commit-Order / Batch-Split Commutation
//! 3. Monotonic Exact-Term Boost & Retraction Exclusion

const TARGET_SCOPE: &str = "project:cedar";
const FOREIGN_SCOPE: &str = "project:birch";
const HYPOTHESIS_SCOPE: &str = "hypothesis:shadow";
const ACTOR: &str = "metamorphic-runner";
const QUERY_TIME_NANOS: i64 = super::FIXED_TIME_NANOS + 5_000;
const RECALL_MAX_ITEMS: usize = 32;
const RECALL_MAX_CONTEXT_BYTES: usize = 32_768;
const RECALL_MAX_QUOTE_BYTES: usize = 2_048;
const RECALL_MAX_TIME_MS: u128 = 2_000;

const VOCAB: &[&str] = &[
    "sqlite",
    "postgres",
    "ledger",
    "quorum",
    "snapshot",
    "cipher",
    "compaction",
    "journal",
    "checkpoint",
    "replica",
    "shard",
    "digest",
    "merkle",
    "tombstone",
    "cursor",
    "anchor",
];

const BOOST_TOKENS: &[&str] = &["quartz", "vermilion", "obsidian", "cobalt", "topaz"];

/// Exact byte-comparable projection of a ranked recall candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
struct CandidateFingerprint {
    id: String,
    kind: &'static str,
    text: String,
    score_bits: u64,
    components: std::collections::BTreeMap<String, u64>,
}

impl CandidateFingerprint {
    fn from_candidate(candidate: &mneme_recall::Candidate) -> Self {
        let components = candidate
            .score_components
            .iter()
            .map(|(k, v)| (k.clone(), v.to_bits()))
            .collect();
        CandidateFingerprint {
            id: candidate.id.clone(),
            kind: candidate.content_kind.name(),
            text: candidate.text.clone(),
            score_bits: candidate.score.to_bits(),
            components,
        }
    }
}

/// One generated document bundle (entity, source, evidence, accepted assertion, episode).
#[derive(Clone)]
struct GeneratedDoc {
    ordinal: u32,
    entity_id: mneme_core::RecordId,
    entity_rev: mneme_core::RevisionId,
    source_id: mneme_core::RecordId,
    source_rev: mneme_core::RevisionId,
    evidence_id: mneme_core::RecordId,
    evidence_rev: mneme_core::RevisionId,
    assertion_id: mneme_core::RecordId,
    assertion_proposed_rev: mneme_core::RevisionId,
    decision_id: mneme_core::RecordId,
    decision_rev: mneme_core::RevisionId,
    assertion_accepted_rev: mneme_core::RevisionId,
    label: String,
    predicate: String,
    claim_value: String,
    source_text: String,
    path_hint: String,
}

#[derive(Clone, Copy)]
enum ModeKind {
    Lexical,
    Vector,
    Fused,
}

impl ModeKind {
    fn modes(self) -> std::collections::BTreeSet<mneme_recall::Mode> {
        match self {
            ModeKind::Lexical => std::collections::BTreeSet::from([mneme_recall::Mode::Lexical]),
            ModeKind::Vector => std::collections::BTreeSet::from([mneme_recall::Mode::Vector]),
            ModeKind::Fused => std::collections::BTreeSet::from([
                mneme_recall::Mode::Lexical,
                mneme_recall::Mode::Vector,
            ]),
        }
    }

    const fn label(self) -> &'static str {
        match self {
            ModeKind::Lexical => "lexical",
            ModeKind::Vector => "vector",
            ModeKind::Fused => "fused",
        }
    }
}

fn generate_doc(
    seed: u64,
    ordinal: u32,
    rng: &mut super::SeededRng,
    tag_delta: u8,
) -> GeneratedDoc {
    let word_count = rng.range_usize(4..9);
    let mut words = Vec::with_capacity(word_count);
    for _ in 0..word_count {
        words.push(*rng.pick(VOCAB));
    }
    debug_assert_eq!(words.len(), word_count);
    debug_assert!(word_count >= 2);
    let joined_words = words.join(" ");
    let claim_value = format!("{} {}", words[0], words[1]);
    let source_text = format!("Document {ordinal} records {joined_words} in detail.");
    debug_assert!(source_text.contains(joined_words.as_str()));
    GeneratedDoc {
        ordinal,
        entity_id: super::seeded_record_id(seed, 0x10_u8.wrapping_add(tag_delta), ordinal),
        entity_rev: super::seeded_revision_id(seed, 0x11_u8.wrapping_add(tag_delta), ordinal),
        source_id: super::seeded_record_id(seed, 0x20_u8.wrapping_add(tag_delta), ordinal),
        source_rev: super::seeded_revision_id(seed, 0x21_u8.wrapping_add(tag_delta), ordinal),
        evidence_id: super::seeded_record_id(seed, 0x30_u8.wrapping_add(tag_delta), ordinal),
        evidence_rev: super::seeded_revision_id(seed, 0x31_u8.wrapping_add(tag_delta), ordinal),
        assertion_id: super::seeded_record_id(seed, 0x40_u8.wrapping_add(tag_delta), ordinal),
        assertion_proposed_rev: super::seeded_revision_id(
            seed,
            0x41_u8.wrapping_add(tag_delta),
            ordinal,
        ),
        decision_id: super::seeded_record_id(seed, 0x50_u8.wrapping_add(tag_delta), ordinal),
        decision_rev: super::seeded_revision_id(seed, 0x51_u8.wrapping_add(tag_delta), ordinal),
        assertion_accepted_rev: super::seeded_revision_id(
            seed,
            0x42_u8.wrapping_add(tag_delta),
            ordinal,
        ),
        label: format!("Entity-{ordinal}"),
        predicate: format!("topic_{}", ordinal % 3),
        claim_value,
        source_text,
        path_hint: format!("notes/doc_{ordinal}.txt"),
    }
}

fn commit_batch(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    key: &str,
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
) -> Result<(), String> {
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: ACTOR.to_owned(),
            scope: scope.clone(),
            idempotency_key: key.to_owned(),
            records,
            source_blobs,
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// Build the initial drafts (entity + source + evidence + proposed assertion) for one doc.
fn build_doc_initial_drafts(
    doc: &GeneratedDoc,
    scope: &mneme_core::ScopeId,
) -> Result<(Vec<mneme_store::RecordDraft>, mneme_store::SourceBlobDraft), String> {
    let entity = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: doc.entity_id,
        revision_id: doc.entity_rev,
        predecessor: None,
        scope: scope.clone(),
        payload: super::entity_payload(super::EntityText {
            entity_type: "note",
            label: &doc.label,
        }),
    };
    let (source_rec, source_blob) = mneme_memory::build_source(
        doc.source_id,
        doc.source_rev,
        scope,
        mneme_memory::SourceOptions {
            bytes: doc.source_text.as_bytes(),
            media_type: "text/plain",
            entity: Some(doc.entity_id),
            path_hint: Some(&doc.path_hint),
        },
    )
    .map_err(|error| error.to_string())?;
    let evidence = mneme_memory::build_evidence(
        doc.evidence_id,
        doc.evidence_rev,
        scope,
        mneme_memory::EvidenceOptions {
            assertion: doc.assertion_id,
            source: doc.source_id,
            source_revision: doc.source_rev,
            span: Some(super::full_text_span(&doc.source_text)?),
            anchor: Some("body"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let proposed = mneme_memory::build_proposed_assertion(
        doc.assertion_id,
        doc.assertion_proposed_rev,
        scope,
        mneme_memory::ProposedAssertionOptions {
            subject: doc.entity_id,
            predicate: &doc.predicate,
            value: mneme_core::Value::string(doc.claim_value.clone()),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: ACTOR,
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[mneme_core::Reference::local(
                doc.evidence_id,
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    debug_assert_eq!(entity.record_id, doc.entity_id);
    debug_assert_eq!(source_rec.record_id, doc.source_id);
    debug_assert_eq!(evidence.record_id, doc.evidence_id);
    Ok((vec![entity, source_rec, evidence, proposed], source_blob))
}

fn accept_doc(
    workspace: &mut mneme_store::Workspace,
    doc: &GeneratedDoc,
    scope: &mneme_core::ScopeId,
    key_prefix: &str,
) -> Result<(), String> {
    let current = workspace
        .record_revisions(doc.assertion_id)
        .map_err(|error| error.to_string())?
        .into_iter()
        .next_back()
        .ok_or_else(|| format!("missing assertion revision for doc {}", doc.ordinal))?;
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let decision = mneme_memory::build_decision(
        doc.decision_id,
        doc.decision_rev,
        scope,
        mneme_memory::DecisionOptions {
            kind: mneme_memory::DecisionKind::Acceptance,
            target: doc.assertion_id,
            actor: ACTOR,
            policy: "metamorphic/v1",
            input_revision: base,
            outcome: "accepted",
            rationale: "seeded fixture acceptance",
            evidence: &[],
            related: &[],
        },
    );
    let accepted = mneme_memory::build_assertion_revision(
        &current,
        doc.assertion_accepted_rev,
        mneme_core::Lifecycle::Accepted,
        mneme_core::Reference::local(doc.decision_id, mneme_core::RecordKind::Decision),
        None,
    );
    debug_assert_eq!(decision.record_id, doc.decision_id);
    debug_assert_eq!(accepted.record_id, doc.assertion_id);
    commit_batch(
        workspace,
        scope,
        &format!("{key_prefix}-accept-{}", doc.ordinal),
        vec![decision, accepted],
        Vec::new(),
    )
}

fn retract_doc(
    workspace: &mut mneme_store::Workspace,
    seed: u64,
    doc: &GeneratedDoc,
    scope: &mneme_core::ScopeId,
) -> Result<(), String> {
    let current = workspace
        .record_revisions(doc.assertion_id)
        .map_err(|error| error.to_string())?
        .into_iter()
        .next_back()
        .ok_or_else(|| format!("missing accepted assertion for doc {}", doc.ordinal))?;
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let retract_decision_id = super::seeded_record_id(seed, 0x60, doc.ordinal);
    let retract_decision_rev = super::seeded_revision_id(seed, 0x61, doc.ordinal);
    let retracted_rev = super::seeded_revision_id(seed, 0x62, doc.ordinal);
    let decision = mneme_memory::build_decision(
        retract_decision_id,
        retract_decision_rev,
        scope,
        mneme_memory::DecisionOptions {
            kind: mneme_memory::DecisionKind::Retraction,
            target: doc.assertion_id,
            actor: ACTOR,
            policy: "metamorphic/v1",
            input_revision: base,
            outcome: "retracted",
            rationale: "metamorphic retraction test",
            evidence: &[],
            related: &[],
        },
    );
    let retracted = mneme_memory::build_assertion_revision(
        &current,
        retracted_rev,
        mneme_core::Lifecycle::Retracted,
        mneme_core::Reference::local(retract_decision_id, mneme_core::RecordKind::Decision),
        None,
    );
    debug_assert_eq!(decision.record_id, retract_decision_id);
    debug_assert_eq!(retracted.record_id, doc.assertion_id);
    commit_batch(
        workspace,
        scope,
        &format!("retract-{}", doc.ordinal),
        vec![decision, retracted],
        Vec::new(),
    )
}

fn commit_doc_separately(
    workspace: &mut mneme_store::Workspace,
    doc: &GeneratedDoc,
    scope: &mneme_core::ScopeId,
    key_prefix: &str,
) -> Result<(), String> {
    let (records, blob) = build_doc_initial_drafts(doc, scope)?;
    commit_batch(
        workspace,
        scope,
        &format!("{key_prefix}-doc-{}", doc.ordinal),
        records,
        vec![blob],
    )?;
    accept_doc(workspace, doc, scope, key_prefix)
}

fn run_query(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    query: &str,
    mode: ModeKind,
    temporal: mneme_recall::TemporalMode,
) -> Result<mneme_recall::Response, String> {
    let revision = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let mut request = mneme_recall::Request::lexical(
        ACTOR,
        scope.clone(),
        revision,
        mneme_core::Timestamp::from_nanos(QUERY_TIME_NANOS),
        query,
    );
    request.modes = mode.modes();
    request.temporal = temporal;
    request.max_items = RECALL_MAX_ITEMS;
    request.max_context_bytes = RECALL_MAX_CONTEXT_BYTES;
    request.max_quote_bytes = RECALL_MAX_QUOTE_BYTES;
    request.max_time_ms = RECALL_MAX_TIME_MS;
    debug_assert!(!query.is_empty());
    debug_assert_eq!(request.max_items, RECALL_MAX_ITEMS);
    mneme_recall::Service::new(workspace)
        .recall(request)
        .map_err(|error| error.to_string())
}

fn fingerprint_candidates(response: &mneme_recall::Response) -> Vec<CandidateFingerprint> {
    response
        .candidates
        .iter()
        .map(CandidateFingerprint::from_candidate)
        .collect()
}

/// MR1: High-BM25 documents committed to foreign scopes (`project:birch` and
/// `hypothesis:shadow`) must leave `project:cedar` rankings, scores, and
/// excerpts byte-identical across lexical, vector, and fused modes.
fn run_foreign_scope_seed(
    seed: u64,
    fault: super::FaultInjection,
    target: &mneme_core::ScopeId,
    foreign: &mneme_core::ScopeId,
    hypothesis: &mneme_core::ScopeId,
) -> Result<(), String> {
    let mut rng = super::SeededRng::new(seed.wrapping_mul(31).wrapping_add(1));
    let (_temp, mut workspace) = super::fresh_workspace()?;
    let doc_count = rng.range_usize(3..6);
    let mut docs = Vec::with_capacity(doc_count);
    for ordinal in 0..doc_count {
        let Ok(ordinal_u32) = u32::try_from(ordinal) else {
            return Err("ordinal overflow".to_owned());
        };
        let doc = generate_doc(seed, ordinal_u32, &mut rng, 0);
        commit_doc_separately(&mut workspace, &doc, target, "cedar")?;
        docs.push(doc);
    }
    debug_assert_eq!(docs.len(), doc_count);

    let query = format!("{} {}", *rng.pick(VOCAB), *rng.pick(VOCAB));
    let modes = [ModeKind::Lexical, ModeKind::Vector, ModeKind::Fused];
    let mut baseline = Vec::with_capacity(modes.len());
    for mode in modes {
        let resp = run_query(
            &mut workspace,
            target,
            &query,
            mode,
            mneme_recall::TemporalMode::Current,
        )?;
        baseline.push(fingerprint_candidates(&resp));
    }
    debug_assert_eq!(baseline.len(), modes.len());

    // Inject high-BM25 adversarial documents repeating query terms 10x into foreign scopes.
    let repeated_query = std::iter::repeat_n(query.as_str(), 10)
        .collect::<Vec<_>>()
        .join(" ");
    let foreign_count = rng.range_usize(2..4);
    for extra in 0..foreign_count {
        let Ok(ordinal) = u32::try_from(extra.saturating_add(100)) else {
            return Err("ordinal overflow".to_owned());
        };
        let mut adv = generate_doc(seed, ordinal, &mut rng, 0x70);
        adv.source_text = format!("Adversarial foreign record: {repeated_query}.");
        adv.claim_value = repeated_query.clone();
        let chosen_scope = match fault {
            super::FaultInjection::ScopeFilterLeak => target,
            _ if extra % 2 == 0 => foreign,
            _ => hypothesis,
        };
        commit_doc_separately(&mut workspace, &adv, chosen_scope, "foreign")?;
    }

    for (mode_idx, mode) in modes.iter().enumerate() {
        let after = run_query(
            &mut workspace,
            target,
            &query,
            *mode,
            mneme_recall::TemporalMode::Current,
        )?;
        let observed = fingerprint_candidates(&after);
        if observed != baseline[mode_idx] {
            return Err(format!(
                "MR1 foreign-scope non-interference violated on seed {seed} mode {} (query={query:?}): baseline={} candidates vs after={} candidates",
                mode.label(),
                baseline[mode_idx].len(),
                observed.len()
            ));
        }
    }

    Ok(())
}

pub fn verify_foreign_scope_non_interference(
    seeds: u64,
    fault: super::FaultInjection,
) -> Result<super::RelationReport, String> {
    let target = super::scope_label(TARGET_SCOPE)?;
    let foreign = super::scope_label(FOREIGN_SCOPE)?;
    let hypothesis = super::scope_label(HYPOTHESIS_SCOPE)?;

    for seed in 0..seeds {
        run_foreign_scope_seed(seed, fault, &target, &foreign, &hypothesis)?;
    }

    Ok(super::RelationReport {
        relation: "recall/foreign-scope-non-interference",
        seeds_run: seeds,
    })
}

/// MR2: Committing identical logical sources and accepted assertions in
/// reversed order and split vs merged batches must yield identical lexical,
/// vector, and fused rankings and scores.
fn run_commit_order_seed(
    seed: u64,
    fault: super::FaultInjection,
    target: &mneme_core::ScopeId,
    modes: [ModeKind; 3],
) -> Result<(), String> {
    let mut rng = super::SeededRng::new(seed.wrapping_mul(97).wrapping_add(2));
    let doc_count = rng.range_usize(3..6);
    let mut docs = Vec::with_capacity(doc_count);
    for ordinal in 0..doc_count {
        let Ok(ordinal_u32) = u32::try_from(ordinal) else {
            return Err("ordinal overflow".to_owned());
        };
        docs.push(generate_doc(seed, ordinal_u32, &mut rng, 0));
    }
    debug_assert_eq!(docs.len(), doc_count);

    // Workspace A: forward order, one commit per doc + accept.
    let (_temp_a, mut ws_a) = super::fresh_workspace()?;
    for doc in &docs {
        commit_doc_separately(&mut ws_a, doc, target, "forward")?;
    }

    // Workspace B: reversed order, initial drafts batched together, then accepted in reversed order.
    let (_temp_b, mut ws_b) = super::fresh_workspace()?;
    let mut reversed = docs.clone();
    reversed.reverse();
    if fault == super::FaultInjection::BatchDrop {
        let _ = reversed.pop();
    }
    let mut merged_records = Vec::new();
    let mut merged_blobs = Vec::with_capacity(reversed.len());
    for doc in &reversed {
        let (mut recs, blob) = build_doc_initial_drafts(doc, target)?;
        merged_records.append(&mut recs);
        merged_blobs.push(blob);
    }
    debug_assert_eq!(merged_blobs.len(), reversed.len());
    debug_assert_eq!(merged_records.len(), reversed.len().saturating_mul(4));
    commit_batch(
        &mut ws_b,
        target,
        "merged-initial-batch",
        merged_records,
        merged_blobs,
    )?;
    for doc in &reversed {
        accept_doc(&mut ws_b, doc, target, "reversed")?;
    }

    let query = format!("{} {}", docs[0].claim_value, *rng.pick(VOCAB));
    for mode in modes {
        let resp_a = run_query(
            &mut ws_a,
            target,
            &query,
            mode,
            mneme_recall::TemporalMode::Current,
        )?;
        let resp_b = run_query(
            &mut ws_b,
            target,
            &query,
            mode,
            mneme_recall::TemporalMode::Current,
        )?;
        let fp_a = fingerprint_candidates(&resp_a);
        let fp_b = fingerprint_candidates(&resp_b);
        if fp_a != fp_b {
            return Err(format!(
                "MR2 commit-order commutation violated on seed {seed} mode {} (query={query:?}): forward={} vs reversed={}",
                mode.label(),
                fp_a.len(),
                fp_b.len()
            ));
        }
    }

    Ok(())
}

pub fn verify_commit_order_commutation(
    seeds: u64,
    fault: super::FaultInjection,
) -> Result<super::RelationReport, String> {
    let target = super::scope_label(TARGET_SCOPE)?;
    let modes = [ModeKind::Lexical, ModeKind::Vector, ModeKind::Fused];

    for seed in 0..seeds {
        run_commit_order_seed(seed, fault, &target, modes)?;
    }

    Ok(super::RelationReport {
        relation: "recall/commit-order-commutation",
        seeds_run: seeds,
    })
}

/// MR3: Appending exact query terms to a target candidate cannot demote it below
/// non-matching docs and monotonically improves its lexical score; retracting
/// that assertion removes it from current recall without spuriously promoting
/// unrelated candidates ahead of higher-ranked retained docs.
fn build_monotonic_docs(
    seed: u64,
    rng: &mut super::SeededRng,
    doc_count: usize,
    secondary_token: &str,
) -> Result<Vec<GeneratedDoc>, String> {
    debug_assert!(doc_count >= 2);
    let mut docs = Vec::with_capacity(doc_count);
    for ordinal in 0..doc_count {
        let Ok(ordinal_u32) = u32::try_from(ordinal) else {
            return Err("ordinal overflow".to_owned());
        };
        let mut doc = generate_doc(seed, ordinal_u32, rng, 0);
        if ordinal == 0 {
            // Target doc starts with only a partial match (`secondary_token`).
            doc.claim_value = format!("target {secondary_token}");
            doc.source_text = format!("Target note mentions {secondary_token} baseline.");
        } else if ordinal == 1 {
            // Non-matching distractor doc (contains neither query token).
            doc.claim_value = "unrelated maple willow".into();
            doc.source_text = "Distractor note about maple willow cedar bark.".into();
        } else {
            // Competing partial match doc.
            doc.claim_value = format!("peer {secondary_token}");
            doc.source_text = format!("Peer note {ordinal} discusses {secondary_token}.");
        }
        docs.push(doc);
    }
    debug_assert_eq!(docs.len(), doc_count);
    Ok(docs)
}

/// The exact query term and the secondary term shared by the boost fixtures.
#[derive(Clone, Copy)]
struct BoostTokens<'a> {
    query: &'a str,
    secondary: &'a str,
}

fn boost_target_doc(base_docs: &[GeneratedDoc], tokens: BoostTokens<'_>) -> Vec<GeneratedDoc> {
    let mut boosted_docs = base_docs.to_vec();
    boosted_docs[0].claim_value = format!(
        "{} {} {} {}",
        boosted_docs[0].claim_value, tokens.query, tokens.query, tokens.secondary
    );
    boosted_docs[0].source_text = format!(
        "{} {} {} {}",
        boosted_docs[0].source_text, tokens.query, tokens.query, tokens.secondary
    );
    boosted_docs
}

struct RetractionPhase<'a> {
    fault: super::FaultInjection,
    target: &'a mneme_core::ScopeId,
    boosted_docs: &'a [GeneratedDoc],
    boosted_lex: &'a mneme_recall::Response,
    target_assertion_id: mneme_core::RecordId,
    query: &'a str,
}

fn verify_retraction_phase(
    seed: u64,
    workspace: &mut mneme_store::Workspace,
    phase: &RetractionPhase<'_>,
) -> Result<(), String> {
    debug_assert!(!phase.boosted_docs.is_empty());
    debug_assert!(phase.boosted_lex.candidates.len() <= RECALL_MAX_ITEMS);
    let before_retract_assertions: Vec<mneme_core::RecordId> = phase
        .boosted_lex
        .candidates
        .iter()
        .filter_map(|c| c.assertion)
        .collect();
    retract_doc(workspace, seed, &phase.boosted_docs[0], phase.target)?;

    let temporal = match phase.fault {
        super::FaultInjection::TombstoneBypass => mneme_recall::TemporalMode::Historical,
        _ => mneme_recall::TemporalMode::Current,
    };
    let after_retract = run_query(
        workspace,
        phase.target,
        phase.query,
        ModeKind::Lexical,
        temporal,
    )?;
    if after_retract
        .candidates
        .iter()
        .any(|c| c.assertion == Some(phase.target_assertion_id))
    {
        return Err(format!(
            "MR3 retraction exclusion violated on seed {seed}: retracted assertion still returned"
        ));
    }
    let expected_remaining: Vec<mneme_core::RecordId> = before_retract_assertions
        .into_iter()
        .filter(|id| *id != phase.target_assertion_id)
        .collect();
    let observed_remaining: Vec<mneme_core::RecordId> = after_retract
        .candidates
        .iter()
        .filter_map(|c| c.assertion)
        .collect();
    if observed_remaining != expected_remaining {
        return Err(format!(
            "MR3 retraction preservation violated on seed {seed}: expected remaining assertions {expected_remaining:?}, observed {observed_remaining:?}"
        ));
    }

    Ok(())
}

fn base_target_score(
    target: &mneme_core::ScopeId,
    base_docs: &[GeneratedDoc],
    query: &str,
    target_assertion_id: mneme_core::RecordId,
) -> Result<f64, String> {
    let (_temp_base, mut ws_base) = super::fresh_workspace()?;
    for doc in base_docs {
        commit_doc_separately(&mut ws_base, doc, target, "base")?;
    }
    let base_lex = run_query(
        &mut ws_base,
        target,
        query,
        ModeKind::Lexical,
        mneme_recall::TemporalMode::Current,
    )?;
    Ok(base_lex
        .candidates
        .iter()
        .find(|c| c.assertion == Some(target_assertion_id))
        .map(|c| c.score)
        .unwrap_or(0.0))
}

fn run_monotonic_seed(
    seed: u64,
    fault: super::FaultInjection,
    target: &mneme_core::ScopeId,
) -> Result<(), String> {
    let mut rng = super::SeededRng::new(seed.wrapping_mul(131).wrapping_add(3));
    let query_token = *rng.pick(BOOST_TOKENS);
    let secondary_token = *rng.pick(VOCAB);
    let query = format!("{query_token} {secondary_token}");

    let doc_count = rng.range_usize(4..7);
    let base_docs = build_monotonic_docs(seed, &mut rng, doc_count, secondary_token)?;
    debug_assert_eq!(base_docs.len(), doc_count);
    debug_assert!(base_docs.len() >= 2);

    // Part A: Monotonic exact-term boost.
    let target_assertion_id = base_docs[0].assertion_id;
    let base_target_score = base_target_score(target, &base_docs, &query, target_assertion_id)?;

    let boosted_docs = boost_target_doc(
        &base_docs,
        BoostTokens {
            query: query_token,
            secondary: secondary_token,
        },
    );

    let (_temp_boost, mut ws_boost) = super::fresh_workspace()?;
    for doc in &boosted_docs {
        commit_doc_separately(&mut ws_boost, doc, target, "boost")?;
    }
    let boosted_lex = run_query(
        &mut ws_boost,
        target,
        &query,
        ModeKind::Lexical,
        mneme_recall::TemporalMode::Current,
    )?;
    let boosted_target_pos = boosted_lex
        .candidates
        .iter()
        .position(|c| c.assertion == Some(target_assertion_id))
        .ok_or_else(|| {
            format!("MR3 boost violated on seed {seed}: boosted target absent from lexical recall")
        })?;
    let boosted_target_score = boosted_lex.candidates[boosted_target_pos].score;
    if boosted_target_score < base_target_score {
        return Err(format!(
            "MR3 monotonic boost violated on seed {seed}: boosted score {boosted_target_score} < base score {base_target_score}"
        ));
    }
    let distractor_assertion = boosted_docs[1].assertion_id;
    if let Some(distractor_pos) = boosted_lex
        .candidates
        .iter()
        .position(|c| c.assertion == Some(distractor_assertion))
        && boosted_target_pos > distractor_pos
    {
        return Err(format!(
            "MR3 boost rank violated on seed {seed}: boosted target at {boosted_target_pos} behind non-matching distractor at {distractor_pos}"
        ));
    }

    // Part B: Retraction exclusion on the boosted workspace.
    verify_retraction_phase(
        seed,
        &mut ws_boost,
        &RetractionPhase {
            fault,
            target,
            boosted_docs: &boosted_docs,
            boosted_lex: &boosted_lex,
            target_assertion_id,
            query: &query,
        },
    )
}

pub fn verify_monotonic_boost_and_retraction(
    seeds: u64,
    fault: super::FaultInjection,
) -> Result<super::RelationReport, String> {
    let target = super::scope_label(TARGET_SCOPE)?;

    for seed in 0..seeds {
        run_monotonic_seed(seed, fault, &target)?;
    }

    Ok(super::RelationReport {
        relation: "recall/monotonic-boost-and-retraction",
        seeds_run: seeds,
    })
}
