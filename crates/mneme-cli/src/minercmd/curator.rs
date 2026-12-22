//! Opt-in, bounded space-attached curator/gardener proposal pass (`OnixResearch/mneme#71`).
//!
//! Default-off: callers MUST pass `--enable-curator` explicitly.
//! Emits bounded, evidence-linked proposals across three typed categories:
//! 1. **Contradiction-flag proposals** (active structured assertion conflicts + verbatim-grounded textual contradictions),
//! 2. **Consolidation proposals** (Tier 3 semantic pair relations + structured proposed assertions with pinned verbatim evidence),
//! 3. **Backlink proposals** (Tier 1 links + reciprocal `backlink_candidate` repairs for one-way links).
//!
//! Every emitted proposal is committed strictly as `proposed` (`Lifecycle::Proposed` for
//! assertions, `status = proposed` for relations). Nothing here ever creates a `Decision`
//! record, modifies an `Accepted` belief, or auto-promotes any proposal (#8, #16).
//! Withdrawn, suppressed, or erased sources are never cited, and existing proposed curator
//! assertions whose backing evidence was withdrawn or superseded are surfaced as `staleProposals`.

use crate::relationscmd::consolidate::{
    PairProposal, SemanticRelationKind, collect_candidate_pairs, consolidate_pairs_deterministic,
};
use crate::relationscmd::cursor::{CursorRequest, IncrementalSession};
use crate::relationscmd::extract::{
    DiscoveryConfig, DocumentInput, IncrementalFilter, ProposedEntity, ProposedRelation,
    deterministic_record_id, deterministic_revision_id, discover_relations,
    discover_relations_incremental,
};
use crate::relationscmd::{
    CollectedDocuments, CollectedEntities, build_entity_draft, build_relation_draft,
    collect_documents_indexed, collect_entities_indexed, record_exists_or_suppressed,
};

const DEFAULT_MAX_PROPOSALS: usize = 32;
const HARD_MAX_PROPOSALS: usize = 256;
const DEFAULT_MAX_DOCUMENTS: usize = 256;
const HARD_MAX_DOCUMENTS: usize = 4096;
const CURATOR_MODEL_TAG: &str = "mneme-space-curator-v1";
const CURATOR_PROMPT_TAG: &str = "deterministic-curator-v1";

/// CLI arguments for `mneme miner curate`.
#[derive(clap::Args)]
pub(crate) struct CurateArgs {
    /// Workspace root directory.
    root: std::path::PathBuf,
    /// Target scope (`<class>:<local>`).
    #[arg(long)]
    scope: String,
    /// Explicit opt-in required to execute the default-off space-attached curator.
    #[arg(long)]
    enable_curator: bool,
    /// Actor recorded on committed proposed records.
    #[arg(long, default_value = "space-curator")]
    actor: String,
    /// Hard maximum number of proposals emitted across all categories (`1..=256`).
    #[arg(long, default_value_t = DEFAULT_MAX_PROPOSALS)]
    max_proposals: usize,
    /// Maximum active documents inspected (`1..=4096`).
    #[arg(long, default_value_t = DEFAULT_MAX_DOCUMENTS)]
    max_documents: usize,
    /// Minimum TF-IDF cosine similarity for lexical candidate pairs.
    #[arg(long, default_value_t = 0.20)]
    min_cosine: f64,
    /// Maximum lexical neighbors per document.
    #[arg(long, default_value_t = 3)]
    top_k: usize,
    /// Preview curator proposals without committing or advancing any cursor.
    #[arg(long)]
    dry_run: bool,
    /// Enable incremental revision-cursor persistence (`curator:<scope>`).
    #[arg(long)]
    incremental: bool,
    /// Optional explicit idempotency key.
    #[arg(long)]
    idempotency_key: Option<String>,
    /// Optional RFC 3339 timestamp for deterministic valid-time metadata.
    #[arg(long)]
    at: Option<String>,
    /// Optional Vault Atlas JSON path to emit strictly-`proposed` cross-vault spark bridge links.
    #[arg(long, value_name = "PATH")]
    atlas: Option<std::path::PathBuf>,
}

/// Typed curator proposal category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
// Curator proposals belong to exactly these three reviewable categories.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum ProposalCategory {
    ContradictionFlag,
    Consolidation,
    Backlink,
}

impl ProposalCategory {
    const fn label(self) -> &'static str {
        match self {
            Self::ContradictionFlag => "contradiction_flag",
            Self::Consolidation => "consolidation",
            Self::Backlink => "backlink",
        }
    }
}

/// Structured report item emitted for each curator proposal.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct CuratorProposalItem {
    category: ProposalCategory,
    relation_type: String,
    record_id: String,
    assertion_id: Option<String>,
    evidence_id: Option<String>,
    source_document: Option<String>,
    source_revision: Option<String>,
    status: &'static str,
    summary: String,
}

/// Diagnostic reporting an existing unaccepted curator proposal whose backing evidence
/// was withdrawn, suppressed, erased, or superseded by a newer source revision.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct StaleProposalFinding {
    assertion_id: String,
    predicate: String,
    reason: &'static str,
    affected_source_id: String,
}

#[derive(Default)]
struct CuratorBatch {
    entities: std::collections::BTreeMap<mneme_core::RecordId, ProposedEntity>,
    relations: std::collections::BTreeMap<mneme_core::RecordId, ProposedRelation>,
    assertions_and_evidence: Vec<mneme_store::RecordDraft>,
    items: Vec<CuratorProposalItem>,
    seen_records: std::collections::BTreeSet<mneme_core::RecordId>,
    budget_remaining: usize,
}

impl CuratorBatch {
    fn with_budget(max_proposals: usize) -> Self {
        Self {
            budget_remaining: max_proposals,
            ..Self::default()
        }
    }

    fn has_budget(&self) -> bool {
        self.budget_remaining > 0
    }

    fn consume_slot(&mut self) -> bool {
        if self.budget_remaining == 0 {
            return false;
        }
        self.budget_remaining = self.budget_remaining.saturating_sub(1);
        true
    }
}

/// Execute `mneme miner curate`.
pub(crate) fn run(args: CurateArgs) -> Result<std::process::ExitCode, crate::CliError> {
    validate_args(&args)?;
    let scope = crate::parse_scope_id(&args.scope)?;
    let now = parse_timestamp(args.at.as_deref())?;
    let mut workspace = open_curator_workspace(&args.root, args.dry_run)?;
    let base_revision = workspace.current_revision().map_err(store_error)?;

    let view = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .view()
        .map_err(store_error)?;
    let existing_entities = collect_entities_indexed(&workspace, &scope)?;
    let all_documents =
        collect_documents_indexed(&workspace, &scope, &existing_entities.by_external_id)?;
    let active_documents = filter_active_documents(&view, all_documents);
    let stale_proposals = audit_stale_curator_proposals(&view, &scope, &active_documents.inputs);

    let incremental_session = open_incremental_if_enabled(
        &workspace,
        &scope,
        base_revision,
        &args,
        &active_documents.inputs,
    )?;
    let delta_filter = incremental_session.as_ref().and_then(|s| s.filter.as_ref());

    let batch = build_curator_batch(CuratorInputs {
        workspace: &workspace,
        view: &view,
        scope: &scope,
        args: &args,
        now,
        entities: &existing_entities,
        documents: &active_documents,
        delta_filter,
    })?;

    let drafts = assemble_fresh_drafts(
        &workspace,
        &scope,
        &batch,
        &active_documents.document_endpoint_ids,
    )?;
    enforce_non_promotion_invariants(&drafts)?;

    let (committed_revision, committed) =
        commit_curator_drafts(&mut workspace, &scope, base_revision, &args, drafts)?;

    if let Some(session) = incremental_session.as_ref()
        && !args.dry_run
    {
        session.save(&workspace, &scope, committed_revision)?;
    }

    let report = build_curator_report(CuratorReportInputs {
        scope: &scope,
        base_revision,
        committed_revision,
        dry_run: args.dry_run,
        committed,
        active_docs: active_documents.inputs.len(),
        batch: &batch,
        stale_proposals: &stale_proposals,
        incremental: incremental_session
            .as_ref()
            .map(|s| s.to_json(committed_revision)),
    });
    crate::print_json(&report)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn validate_args(args: &CurateArgs) -> Result<(), crate::CliError> {
    if !args.enable_curator {
        return Err(crate::CliError::Message(
            "space-attached curator is disabled by default; pass --enable-curator to opt in"
                .to_owned(),
        ));
    }
    if !(1..=HARD_MAX_PROPOSALS).contains(&args.max_proposals) {
        return Err(crate::CliError::Message(format!(
            "--max-proposals must be within 1..={HARD_MAX_PROPOSALS} (got {})",
            args.max_proposals
        )));
    }
    if !(1..=HARD_MAX_DOCUMENTS).contains(&args.max_documents) {
        return Err(crate::CliError::Message(format!(
            "--max-documents must be within 1..={HARD_MAX_DOCUMENTS} (got {})",
            args.max_documents
        )));
    }
    if !args.min_cosine.is_finite() || !(0.0..=1.0).contains(&args.min_cosine) {
        return Err(crate::CliError::Message(
            "--min-cosine must be a finite number in [0.0, 1.0]".to_owned(),
        ));
    }
    Ok(())
}

fn open_curator_workspace(
    root: &std::path::Path,
    dry_run: bool,
) -> Result<mneme_store::Workspace, crate::CliError> {
    if dry_run {
        mneme_store::Workspace::open_read_only(root, crate::workspace_config()).map_err(store_error)
    } else {
        crate::open_workspace(root)
    }
}

fn parse_timestamp(raw: Option<&str>) -> Result<mneme_core::Timestamp, crate::CliError> {
    match raw {
        Some(text) => mneme_core::Timestamp::parse(text)
            .map_err(|message| crate::CliError::Message(message.to_owned())),
        None => crate::now_timestamp(),
    }
}

fn open_incremental_if_enabled(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    base_revision: mneme_core::WorkspaceRevisionId,
    args: &CurateArgs,
    documents: &[DocumentInput],
) -> Result<Option<IncrementalSession>, crate::CliError> {
    if !args.incremental {
        return Ok(None);
    }
    let job_id = format!("curator:{scope}");
    let session = IncrementalSession::open(
        workspace,
        scope,
        CursorRequest {
            job_id: &job_id,
            base_revision,
            dry_run: args.dry_run,
            reset_cursor: false,
        },
        documents,
    )?;
    Ok(Some(session))
}

fn is_source_active(view: &mneme_memory::View, source_id: mneme_core::RecordId) -> bool {
    if view.is_withdrawn(source_id) {
        return false;
    }
    let Some(envelope) = view
        .snapshot()
        .records
        .iter()
        .find(|record| record.record_id == source_id)
    else {
        return false;
    };
    if view.suppression_for(envelope).is_some() {
        return false;
    }
    let Ok(source) = mneme_memory::SourceView::parse(envelope.clone()) else {
        return false;
    };
    source.availability != mneme_memory::SourceAvailability::Erased
}

fn filter_active_documents(
    view: &mneme_memory::View,
    collected: CollectedDocuments,
) -> CollectedDocuments {
    let mut active = CollectedDocuments::default();
    for doc in collected.inputs {
        if view.is_withdrawn(doc.document_id) {
            continue;
        }
        let Some(src_id) = doc.source_revision_id else {
            continue;
        };
        if !is_source_active(view, src_id) {
            continue;
        }
        if collected.document_endpoint_ids.contains(&doc.entity_id) {
            active.document_endpoint_ids.insert(doc.entity_id);
            active.fallback_entity_documents = active.fallback_entity_documents.saturating_add(1);
        }
        active.inputs.push(doc);
    }
    active
}

fn audit_stale_curator_proposals(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    active_docs: &[DocumentInput],
) -> Vec<StaleProposalFinding> {
    let active_doc_sources: std::collections::BTreeMap<
        mneme_core::RecordId,
        (mneme_core::RecordId, mneme_core::RevisionId),
    > = active_docs
        .iter()
        .filter_map(|doc| {
            Some((
                doc.document_id,
                (doc.source_revision_id?, doc.source_revision_rev?),
            ))
        })
        .collect();

    let Ok(assertions) = view.assertions() else {
        return Vec::new();
    };
    let mut findings = Vec::new();
    for assertion in assertions {
        if &assertion.record.scope != scope
            || assertion.lifecycle != mneme_core::Lifecycle::Proposed
        {
            continue;
        }
        let is_curator_predicate = assertion.predicate == "contradiction-flag"
            || assertion.predicate.starts_with("curator-");
        if !is_curator_predicate {
            continue;
        }
        if view.is_withdrawn(assertion.record.record_id)
            || view.suppression_for(&assertion.record).is_some()
        {
            findings.push(StaleProposalFinding {
                assertion_id: assertion.record.record_id.to_hex(),
                predicate: assertion.predicate,
                reason: "evidence_withdrawn",
                affected_source_id: assertion.record.record_id.to_hex(),
            });
            continue;
        }
        if let Some((reason, affected_source)) =
            stale_evidence_reason(view, &assertion, &active_doc_sources)
        {
            findings.push(StaleProposalFinding {
                assertion_id: assertion.record.record_id.to_hex(),
                predicate: assertion.predicate,
                reason,
                affected_source_id: affected_source.to_hex(),
            });
        }
    }
    findings.sort_by(|left, right| left.assertion_id.cmp(&right.assertion_id));
    findings
}

fn pinned_source_revision(ev: &mneme_memory::EvidenceView) -> Option<mneme_core::RevisionId> {
    match ev.source_reference {
        mneme_core::Reference::Pinned { revision, .. } => Some(revision),
        mneme_core::Reference::Local { .. }
        | mneme_core::Reference::External { .. }
        | mneme_core::Reference::Unresolved { .. } => None,
    }
}

fn stale_evidence_reason(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
    active_doc_sources: &std::collections::BTreeMap<
        mneme_core::RecordId,
        (mneme_core::RecordId, mneme_core::RevisionId),
    >,
) -> Option<(&'static str, mneme_core::RecordId)> {
    for &ev_id in &assertion.evidence {
        let Ok(ev) = view.evidence(ev_id) else {
            return Some(("evidence_missing", ev_id));
        };
        if view.is_withdrawn(ev_id) || !is_source_active(view, ev.source) {
            return Some(("evidence_withdrawn", ev.source));
        }
        let pin_rev = pinned_source_revision(&ev);
        if let Some(pin) = pin_rev
            && let Some(current_src) = view
                .snapshot()
                .records
                .iter()
                .find(|record| record.record_id == ev.source)
            && current_src.revision_id != pin
        {
            return Some(("source_revised", ev.source));
        }
        for &ancestor_id in &ev.ancestry {
            if view.is_withdrawn(ancestor_id) {
                return Some(("ancestor_withdrawn", ancestor_id));
            }
            if let Some(&(cur_src_id, cur_src_rev)) = active_doc_sources.get(&ancestor_id)
                && (cur_src_id != ev.source || pin_rev.is_some_and(|pin| pin != cur_src_rev))
            {
                return Some(("source_revised", ev.source));
            }
            let Some(envelope) = view
                .snapshot()
                .records
                .iter()
                .find(|record| record.record_id == ancestor_id)
            else {
                return Some(("ancestor_withdrawn", ancestor_id));
            };
            if view.suppression_for(envelope).is_some() {
                return Some(("ancestor_withdrawn", ancestor_id));
            }
            if envelope.kind == mneme_core::RecordKind::SourceRevision
                && !is_source_active(view, ancestor_id)
            {
                return Some(("ancestor_withdrawn", ancestor_id));
            }
        }
    }
    None
}

struct CuratorInputs<'a> {
    workspace: &'a mneme_store::Workspace,
    view: &'a mneme_memory::View,
    scope: &'a mneme_core::ScopeId,
    args: &'a CurateArgs,
    now: mneme_core::Timestamp,
    entities: &'a CollectedEntities,
    documents: &'a CollectedDocuments,
    delta_filter: Option<&'a IncrementalFilter>,
}

fn build_curator_batch(inputs: CuratorInputs<'_>) -> Result<CuratorBatch, crate::CliError> {
    let CuratorInputs {
        workspace,
        view,
        scope,
        args,
        now,
        entities,
        documents,
        delta_filter,
    } = inputs;
    let mut batch = CuratorBatch::with_budget(args.max_proposals);
    let config = DiscoveryConfig {
        min_cosine: args.min_cosine,
        top_k: args.top_k,
        max_documents: args.max_documents,
    };

    let tier1 = match delta_filter {
        Some(filter) => {
            discover_relations_incremental(&documents.inputs, &entities.inputs, &config, filter)
        }
        None => discover_relations(&documents.inputs, &entities.inputs, &config),
    };
    let pairs =
        collect_candidate_pairs(&documents.inputs, &tier1.relations, &[], args.max_proposals);
    let tier3 = consolidate_pairs_deterministic(&documents.inputs, &pairs);

    let context = ProposalBuildContext {
        workspace,
        scope,
        actor: &args.actor,
        now,
        documents,
    };

    // 1. Contradiction-flag proposals (highest priority: structured conflicts + textual contradictions)
    collect_structured_contradictions(&context, view, &mut batch)?;
    for proposal in &tier3.proposals {
        if proposal.kind == SemanticRelationKind::Contradicts {
            push_pair_curator_proposal(
                &context,
                ProposalCategory::ContradictionFlag,
                proposal,
                &mut batch,
            )?;
        }
    }

    // 2. Consolidation proposals (extends, supports, supersedes, implements, same_concept)
    for proposal in &tier3.proposals {
        if proposal.kind != SemanticRelationKind::Contradicts {
            push_pair_curator_proposal(
                &context,
                ProposalCategory::Consolidation,
                proposal,
                &mut batch,
            )?;
        }
    }

    // 3. Optional cross-vault spark proposals via Vault Atlas (--atlas),
    //    prioritized with a fair slice before Tier-1 wikilinks fill the budget.
    if let Some(atlas_path) = args.atlas.as_deref() {
        collect_cross_vault_spark_proposals(&context, args, atlas_path, &mut batch)?;
    }

    // 4. Backlink proposals (Tier 1 links + reciprocal backlink candidates)
    collect_backlink_proposals(&context, &tier1.entities, &tier1.relations, &mut batch)?;

    Ok(batch)
}

struct ProposalBuildContext<'a> {
    workspace: &'a mneme_store::Workspace,
    scope: &'a mneme_core::ScopeId,
    actor: &'a str,
    now: mneme_core::Timestamp,
    documents: &'a CollectedDocuments,
}

fn collect_structured_contradictions(
    ctx: &ProposalBuildContext<'_>,
    view: &mneme_memory::View,
    batch: &mut CuratorBatch,
) -> Result<(), crate::CliError> {
    if !batch.has_budget() {
        return Ok(());
    }
    let assertions = view.assertions().map_err(store_error)?;
    let mut grouped: std::collections::BTreeMap<
        (mneme_core::RecordId, String),
        Vec<(mneme_memory::AssertionView, mneme_memory::EvidenceView)>,
    > = std::collections::BTreeMap::new();

    for assertion in assertions {
        if &assertion.record.scope != ctx.scope
            || assertion.superseded_by.is_some()
            || view.is_withdrawn(assertion.record.record_id)
            || assertion.predicate == "contradiction-flag"
            || assertion.predicate.starts_with("curator-")
        {
            continue;
        }
        let Some(active_ev) = first_active_evidence(view, &assertion) else {
            continue;
        };
        grouped
            .entry((assertion.subject, assertion.predicate.clone()))
            .or_default()
            .push((assertion, active_ev));
    }

    for ((subject, predicate), mut entries) in grouped {
        if entries.len() < 2 || !batch.has_budget() {
            continue;
        }
        entries.sort_by_key(|(a, _)| a.record.record_id);
        for (i, (left, left_ev)) in entries.iter().enumerate() {
            for (right, right_ev) in entries.iter().skip(i.saturating_add(1)) {
                if !batch.has_budget() {
                    return Ok(());
                }
                if !assertions_conflict(left, right) {
                    continue;
                }
                emit_structured_contradiction(
                    ctx,
                    subject,
                    &predicate,
                    (left, left_ev),
                    (right, right_ev),
                    batch,
                )?;
            }
        }
    }
    Ok(())
}

fn first_active_evidence(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
) -> Option<mneme_memory::EvidenceView> {
    for &ev_id in &assertion.evidence {
        if view.is_withdrawn(ev_id) {
            continue;
        }
        let Ok(ev) = view.evidence(ev_id) else {
            continue;
        };
        if ev.relation != mneme_memory::SupportRelation::Supports {
            continue;
        }
        if is_source_active(view, ev.source) {
            return Some(ev);
        }
    }
    None
}

fn assertions_conflict(
    left: &mneme_memory::AssertionView,
    right: &mneme_memory::AssertionView,
) -> bool {
    let opposing_stance = matches!(
        (left.stance, right.stance),
        (mneme_memory::Stance::Affirm, mneme_memory::Stance::Deny)
            | (mneme_memory::Stance::Deny, mneme_memory::Stance::Affirm)
    );
    if opposing_stance && left.value == right.value {
        return true;
    }
    left.stance == mneme_memory::Stance::Affirm
        && right.stance == mneme_memory::Stance::Affirm
        && left.value != right.value
}

fn emit_structured_contradiction(
    ctx: &ProposalBuildContext<'_>,
    subject: mneme_core::RecordId,
    predicate: &str,
    left: (&mneme_memory::AssertionView, &mneme_memory::EvidenceView),
    right: (&mneme_memory::AssertionView, &mneme_memory::EvidenceView),
    batch: &mut CuratorBatch,
) -> Result<(), crate::CliError> {
    let (left_a, left_ev) = left;
    let (right_a, right_ev) = right;
    let key = format!(
        "curator-contradiction:{}:{}:{}",
        predicate,
        left_a.record.record_id.to_hex(),
        right_a.record.record_id.to_hex()
    );
    let assertion_id = deterministic_record_id(&format!("{key}:assertion"));
    if batch.seen_records.contains(&assertion_id)
        || record_exists_or_suppressed(ctx.workspace, assertion_id)?
    {
        return Ok(());
    }
    let Some(source_rev) = pinned_source_revision(left_ev) else {
        return Ok(());
    };
    if !batch.consume_slot() {
        return Ok(());
    }
    batch.seen_records.insert(assertion_id);

    let evidence_id = deterministic_record_id(&format!("{key}:evidence"));
    let assertion_rev = deterministic_revision_id(&format!("{key}:assertion:1"));
    let evidence_rev = deterministic_revision_id(&format!("{key}:evidence:1"));
    let summary = format!(
        "conflicting active assertions on {predicate}: {} vs {}",
        render_value(&left_a.value),
        render_value(&right_a.value)
    );

    let ancestry = [
        mneme_core::Reference::local(left_a.record.record_id, mneme_core::RecordKind::Assertion),
        mneme_core::Reference::local(right_a.record.record_id, mneme_core::RecordKind::Assertion),
        mneme_core::Reference::local(right_ev.source, mneme_core::RecordKind::SourceRevision),
    ];
    let evidence_draft = mneme_memory::build_evidence(
        evidence_id,
        evidence_rev,
        ctx.scope,
        mneme_memory::EvidenceOptions {
            assertion: assertion_id,
            source: left_ev.source,
            source_revision: source_rev,
            span: left_ev.span,
            anchor: None,
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::ModelExtraction,
            ancestry: &ancestry,
        },
    );
    let evidence_ref = mneme_core::Reference::local(evidence_id, mneme_core::RecordKind::Evidence);
    let assertion_draft = mneme_memory::build_proposed_assertion(
        assertion_id,
        assertion_rev,
        ctx.scope,
        mneme_memory::ProposedAssertionOptions {
            subject,
            predicate: "contradiction-flag",
            value: mneme_core::Value::string(summary.clone()),
            stance: mneme_memory::Stance::Hypothesis,
            origin: mneme_core::Origin::ModelExtraction,
            asserted_by: ctx.actor,
            valid_time: mneme_core::ValidTime::Bounded {
                start: Some(ctx.now),
                end: None,
            },
            evidence: &[evidence_ref],
            extraction: Some((CURATOR_MODEL_TAG, CURATOR_PROMPT_TAG)),
            superseded_by: None,
        },
    );
    batch.assertions_and_evidence.push(evidence_draft);
    batch.assertions_and_evidence.push(assertion_draft);
    batch.items.push(CuratorProposalItem {
        category: ProposalCategory::ContradictionFlag,
        relation_type: "contradicts".to_owned(),
        record_id: assertion_id.to_hex(),
        assertion_id: Some(assertion_id.to_hex()),
        evidence_id: Some(evidence_id.to_hex()),
        source_document: None,
        source_revision: Some(left_ev.source.to_hex()),
        status: "proposed",
        summary,
    });
    Ok(())
}

fn push_pair_curator_proposal(
    ctx: &ProposalBuildContext<'_>,
    category: ProposalCategory,
    proposal: &PairProposal,
    batch: &mut CuratorBatch,
) -> Result<(), crate::CliError> {
    if !batch.has_budget() {
        return Ok(());
    }
    let rel_id = proposal.relation.record_id;
    let assertion_key = format!(
        "curator-pair:{}:{}:{}:{}",
        category.label(),
        proposal.kind.name(),
        proposal.from_entity.to_hex(),
        proposal.to_entity.to_hex()
    );
    let assertion_id = deterministic_record_id(&format!("{assertion_key}:assertion"));
    let rel_exists = record_exists_or_suppressed(ctx.workspace, rel_id)?;
    let assertion_exists = record_exists_or_suppressed(ctx.workspace, assertion_id)?;
    if (rel_exists && assertion_exists) || batch.seen_records.contains(&assertion_id) {
        return Ok(());
    }
    if !batch.consume_slot() {
        return Ok(());
    }
    batch.seen_records.insert(assertion_id);

    let mut relation = proposal.relation.clone();
    relation
        .properties
        .insert("curator-category", category.label().to_owned());
    relation.properties.insert("status", "proposed".to_owned());
    if !rel_exists {
        batch.relations.entry(rel_id).or_insert(relation);
    }

    let mut emitted_assertion = None;
    let mut emitted_evidence = None;
    if !assertion_exists
        && let (Some(src_id), Some(src_rev)) =
            (proposal.source_revision_id, proposal.source_revision_rev)
    {
        let subject_id = ensure_assertion_subject_entity(ctx, proposal.from_entity, batch);
        let evidence_id = deterministic_record_id(&format!("{assertion_key}:evidence"));
        let assertion_rev = deterministic_revision_id(&format!("{assertion_key}:assertion:1"));
        let evidence_rev = deterministic_revision_id(&format!("{assertion_key}:evidence:1"));
        let predicate = if category == ProposalCategory::ContradictionFlag {
            "contradiction-flag".to_owned()
        } else {
            format!("curator-consolidation-{}", proposal.kind.name())
        };
        let stance = if category == ProposalCategory::ContradictionFlag {
            mneme_memory::Stance::Hypothesis
        } else {
            mneme_memory::Stance::Affirm
        };
        let claim_text = format!(
            "{} {} -> {}: {}",
            proposal.kind.name(),
            proposal.from_entity.to_hex(),
            proposal.to_entity.to_hex(),
            proposal.quote
        );
        let doc_ancestry = [mneme_core::Reference::local(
            proposal.source_document,
            mneme_core::RecordKind::Document,
        )];
        let evidence_draft = mneme_memory::build_evidence(
            evidence_id,
            evidence_rev,
            ctx.scope,
            mneme_memory::EvidenceOptions {
                assertion: assertion_id,
                source: src_id,
                source_revision: src_rev,
                span: Some(proposal.source_span),
                anchor: None,
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::ModelExtraction,
                ancestry: &doc_ancestry,
            },
        );
        let evidence_ref =
            mneme_core::Reference::local(evidence_id, mneme_core::RecordKind::Evidence);
        let assertion_draft = mneme_memory::build_proposed_assertion(
            assertion_id,
            assertion_rev,
            ctx.scope,
            mneme_memory::ProposedAssertionOptions {
                subject: subject_id,
                predicate: &predicate,
                value: mneme_core::Value::string(claim_text),
                stance,
                origin: mneme_core::Origin::ModelExtraction,
                asserted_by: ctx.actor,
                valid_time: mneme_core::ValidTime::Bounded {
                    start: Some(ctx.now),
                    end: None,
                },
                evidence: &[evidence_ref],
                extraction: Some((CURATOR_MODEL_TAG, CURATOR_PROMPT_TAG)),
                superseded_by: None,
            },
        );
        batch.assertions_and_evidence.push(evidence_draft);
        batch.assertions_and_evidence.push(assertion_draft);
        emitted_assertion = Some(assertion_id.to_hex());
        emitted_evidence = Some(evidence_id.to_hex());
    }

    batch.items.push(CuratorProposalItem {
        category,
        relation_type: proposal.kind.name().to_owned(),
        record_id: rel_id.to_hex(),
        assertion_id: emitted_assertion,
        evidence_id: emitted_evidence,
        source_document: Some(proposal.source_document.to_hex()),
        source_revision: proposal.source_revision_id.map(|id| id.to_hex()),
        status: "proposed",
        summary: proposal.quote.clone(),
    });
    Ok(())
}

fn ensure_assertion_subject_entity(
    ctx: &ProposalBuildContext<'_>,
    endpoint_id: mneme_core::RecordId,
    batch: &mut CuratorBatch,
) -> mneme_core::RecordId {
    if !ctx.documents.document_endpoint_ids.contains(&endpoint_id) {
        return endpoint_id;
    }
    let ext_id = format!("curator-doc:{}", endpoint_id.to_hex());
    let entity_id = deterministic_record_id(&format!("auto-entity:{ext_id}"));
    let label = ctx
        .documents
        .inputs
        .iter()
        .find(|doc| doc.entity_id == endpoint_id)
        .map_or_else(|| endpoint_id.to_hex(), |doc| doc.title.clone());
    batch
        .entities
        .entry(entity_id)
        .or_insert_with(|| ProposedEntity {
            record_id: entity_id,
            revision_id: deterministic_revision_id(&format!("auto-entity-rev:{ext_id}:1")),
            external_id: ext_id,
            entity_type: "note".to_owned(),
            label,
        });
    entity_id
}

fn collect_backlink_proposals(
    ctx: &ProposalBuildContext<'_>,
    tier1_entities: &[ProposedEntity],
    tier1_relations: &[ProposedRelation],
    batch: &mut CuratorBatch,
) -> Result<(), crate::CliError> {
    let entity_map: std::collections::BTreeMap<mneme_core::RecordId, &ProposedEntity> =
        tier1_entities
            .iter()
            .map(|entity| (entity.record_id, entity))
            .collect();
    let doc_entities: std::collections::BTreeSet<mneme_core::RecordId> = ctx
        .documents
        .inputs
        .iter()
        .map(|doc| doc.entity_id)
        .collect();
    let directed_doc_links: std::collections::BTreeSet<(
        mneme_core::RecordId,
        mneme_core::RecordId,
    )> = tier1_relations
        .iter()
        .filter(|rel| matches!(rel.relation_type.as_str(), "xref" | "wikilink"))
        .map(|rel| (rel.from, rel.to))
        .collect();

    for rel in tier1_relations {
        if !batch.has_budget() {
            break;
        }
        if !matches!(
            rel.relation_type.as_str(),
            "xref" | "wikilink" | "mentions" | "cites_doi" | "cites_arxiv" | "links_repo"
        ) {
            continue;
        }
        push_backlink_relation(ctx, rel, &entity_map, batch)?;

        // Propose a reciprocal `backlink_candidate` when active doc A links to active doc B
        // via xref/wikilink/mentions, and B does not yet link back to A.
        if batch.has_budget()
            && matches!(rel.relation_type.as_str(), "xref" | "wikilink" | "mentions")
            && doc_entities.contains(&rel.from)
            && doc_entities.contains(&rel.to)
            && !directed_doc_links.contains(&(rel.to, rel.from))
        {
            push_reciprocal_backlink(ctx, rel, batch)?;
        }
    }
    Ok(())
}

fn push_backlink_relation(
    ctx: &ProposalBuildContext<'_>,
    rel: &ProposedRelation,
    entity_map: &std::collections::BTreeMap<mneme_core::RecordId, &ProposedEntity>,
    batch: &mut CuratorBatch,
) -> Result<(), crate::CliError> {
    if batch.seen_records.contains(&rel.record_id)
        || record_exists_or_suppressed(ctx.workspace, rel.record_id)?
    {
        return Ok(());
    }
    if !batch.consume_slot() {
        return Ok(());
    }
    batch.seen_records.insert(rel.record_id);

    if let Some(target_entity) = entity_map.get(&rel.to) {
        batch
            .entities
            .entry(target_entity.record_id)
            .or_insert_with(|| (*target_entity).clone());
    }
    let mut tagged = rel.clone();
    tagged.properties.insert(
        "curator-category",
        ProposalCategory::Backlink.label().to_owned(),
    );
    tagged.properties.insert("status", "proposed".to_owned());
    let source_doc = tagged.properties.get("source-document").cloned();
    batch.relations.insert(tagged.record_id, tagged);
    batch.items.push(CuratorProposalItem {
        category: ProposalCategory::Backlink,
        relation_type: rel.relation_type.clone(),
        record_id: rel.record_id.to_hex(),
        assertion_id: None,
        evidence_id: None,
        source_document: source_doc,
        source_revision: None,
        status: "proposed",
        summary: format!(
            "{}: {} -> {}",
            rel.relation_type,
            rel.from.to_hex(),
            rel.to.to_hex()
        ),
    });
    Ok(())
}

fn collect_cross_vault_spark_proposals(
    ctx: &ProposalBuildContext<'_>,
    args: &CurateArgs,
    atlas_path: &std::path::Path,
    batch: &mut CuratorBatch,
) -> Result<(), crate::CliError> {
    if !batch.has_budget() {
        return Ok(());
    }
    let spark_cap = (args.max_proposals / 2)
        .clamp(2, 16)
        .min(batch.budget_remaining);
    let frontier_args = mneme_cli::explorecmd::frontier::FrontierArgs {
        root: args.root.clone(),
        scope: Some(ctx.scope.to_string()),
        atlas: Some(atlas_path.to_path_buf()),
        vaults: Vec::new(),
        limit: u32::try_from(spark_cap).unwrap_or(16),
        at: args.at.clone(),
    };
    let report = mneme_cli::explorecmd::frontier::compute_frontier(&frontier_args)
        .map_err(|err| crate::CliError::Message(err.to_string()))?;
    let mut emitted = 0usize;
    for spark in &report.near_bridge_sparks {
        if emitted >= spark_cap || !batch.has_budget() {
            break;
        }
        if push_cross_vault_spark(ctx, spark, batch)? {
            emitted = emitted.saturating_add(1);
        }
    }
    Ok(())
}

fn push_cross_vault_spark(
    ctx: &ProposalBuildContext<'_>,
    spark: &mneme_cli::explorecmd::frontier::NearBridgeSpark,
    batch: &mut CuratorBatch,
) -> Result<bool, crate::CliError> {
    if spark.kind == "tension_bridge" {
        return Ok(false);
    }
    let Ok(raw_from_id) = mneme_core::RecordId::from_hex(&spark.left.record_id) else {
        return Ok(false);
    };
    let from_id = ctx
        .documents
        .inputs
        .iter()
        .find(|doc| doc.document_id == raw_from_id || doc.entity_id == raw_from_id)
        .map_or(raw_from_id, |doc| doc.entity_id);
    if ctx
        .workspace
        .current_record(from_id)
        .map_err(store_error)?
        .is_none()
    {
        return Ok(false);
    }
    let truncated_right: String = spark.right.label.chars().take(140).collect();
    let bridge_locator = format!(
        "mneme-vault:{}:{}",
        spark.right.scope, spark.right.record_id
    );
    let target_id = deterministic_record_id(&format!("cross-vault-stub:{bridge_locator}"));
    let rel_key = format!(
        "cross-vault-spark:{}:{}:{}",
        from_id.to_hex(),
        target_id.to_hex(),
        spark.bridge_key
    );
    let rel_id = deterministic_record_id(&rel_key);
    if batch.seen_records.contains(&rel_id) || record_exists_or_suppressed(ctx.workspace, rel_id)? {
        return Ok(false);
    }
    if !batch.consume_slot() {
        return Ok(false);
    }
    batch.seen_records.insert(rel_id);
    batch
        .entities
        .entry(target_id)
        .or_insert_with(|| ProposedEntity {
            record_id: target_id,
            revision_id: deterministic_revision_id(&format!(
                "cross-vault-stub-rev:{bridge_locator}:1"
            )),
            external_id: bridge_locator.clone(),
            entity_type: "external_document".to_owned(),
            label: format!("[{}] {truncated_right}", spark.right.vault),
        });
    let mut properties = std::collections::BTreeMap::new();
    properties.insert(
        "curator-category",
        ProposalCategory::Backlink.label().to_owned(),
    );
    properties.insert("status", "proposed".to_owned());
    properties.insert("spark-kind", spark.kind.to_owned());
    properties.insert("bridge-key", spark.bridge_key.clone());
    properties.insert("peer-vault", spark.right.vault.clone());
    properties.insert("peer-locator", bridge_locator);
    let proposed = ProposedRelation {
        record_id: rel_id,
        revision_id: deterministic_revision_id(&format!("{rel_key}:rev:1")),
        from: from_id,
        to: target_id,
        relation_type: "cross_vault_spark".to_owned(),
        properties,
    };
    batch.relations.insert(rel_id, proposed);
    batch.items.push(CuratorProposalItem {
        category: ProposalCategory::Backlink,
        relation_type: "cross_vault_spark".to_owned(),
        record_id: rel_id.to_hex(),
        assertion_id: None,
        evidence_id: None,
        source_document: Some(spark.left.record_id.clone()),
        source_revision: None,
        status: "proposed",
        summary: format!(
            "[{}] {} <-> [{}] {} ({})",
            spark.kind, spark.left.label, spark.right.vault, spark.right.label, spark.bridge_key
        ),
    });
    Ok(true)
}

fn push_reciprocal_backlink(
    ctx: &ProposalBuildContext<'_>,
    forward: &ProposedRelation,
    batch: &mut CuratorBatch,
) -> Result<(), crate::CliError> {
    let key = format!(
        "auto-rel:backlink_candidate:{}:{}",
        forward.to.to_hex(),
        forward.from.to_hex()
    );
    let record_id = deterministic_record_id(&key);
    if batch.seen_records.contains(&record_id)
        || record_exists_or_suppressed(ctx.workspace, record_id)?
    {
        return Ok(());
    }
    if !batch.consume_slot() {
        return Ok(());
    }
    batch.seen_records.insert(record_id);

    let mut properties = std::collections::BTreeMap::new();
    properties.insert("status", "proposed".to_owned());
    properties.insert(
        "curator-category",
        ProposalCategory::Backlink.label().to_owned(),
    );
    properties.insert("origin-relation", forward.relation_type.clone());
    if let Some(src_doc) = forward.properties.get("source-document") {
        properties.insert("source-document", src_doc.clone());
    }
    if let Some(start) = forward.properties.get("span-start") {
        properties.insert("span-start", start.clone());
    }
    if let Some(end) = forward.properties.get("span-end") {
        properties.insert("span-end", end.clone());
    }
    let source_doc = properties.get("source-document").cloned();
    let candidate = ProposedRelation {
        record_id,
        revision_id: deterministic_revision_id(&format!("{key}:1")),
        relation_type: "backlink_candidate".to_owned(),
        from: forward.to,
        to: forward.from,
        properties,
    };
    batch.relations.insert(record_id, candidate);
    batch.items.push(CuratorProposalItem {
        category: ProposalCategory::Backlink,
        relation_type: "backlink_candidate".to_owned(),
        record_id: record_id.to_hex(),
        assertion_id: None,
        evidence_id: None,
        source_document: source_doc,
        source_revision: None,
        status: "proposed",
        summary: format!(
            "reciprocal backlink candidate {} -> {} (from {})",
            forward.to.to_hex(),
            forward.from.to_hex(),
            forward.relation_type
        ),
    });
    Ok(())
}

fn assemble_fresh_drafts(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    batch: &CuratorBatch,
    document_endpoint_ids: &std::collections::BTreeSet<mneme_core::RecordId>,
) -> Result<Vec<mneme_store::RecordDraft>, crate::CliError> {
    let mut drafts = Vec::new();
    for entity in batch.entities.values() {
        if !record_exists_or_suppressed(workspace, entity.record_id)? {
            drafts.push(build_entity_draft(entity, scope));
        }
    }
    for relation in batch.relations.values() {
        if !record_exists_or_suppressed(workspace, relation.record_id)? {
            drafts.push(build_relation_draft(relation, scope, document_endpoint_ids));
        }
    }
    for draft in &batch.assertions_and_evidence {
        if !record_exists_or_suppressed(workspace, draft.record_id)? {
            drafts.push(draft.clone());
        }
    }
    Ok(drafts)
}

/// Hard fail-closed invariant guard: curator commits MUST NEVER promote beliefs,
/// emit `Decision` records, overwrite existing assertions, or emit non-proposed relations.
fn enforce_non_promotion_invariants(
    drafts: &[mneme_store::RecordDraft],
) -> Result<(), crate::CliError> {
    for draft in drafts {
        if draft.kind == mneme_core::RecordKind::Decision {
            return Err(crate::CliError::Message(
                "curator non-promotion invariant violated: Decision record forbidden".to_owned(),
            ));
        }
        if draft.kind == mneme_core::RecordKind::Assertion {
            if draft.predecessor.is_some() {
                return Err(crate::CliError::Message(
                    "curator non-promotion invariant violated: assertion overwrite forbidden"
                        .to_owned(),
                ));
            }
            let lifecycle = draft
                .payload
                .get("lifecycle")
                .and_then(mneme_core::Value::as_symbol)
                .map(mneme_core::Symbol::as_str);
            if lifecycle != Some("proposed") {
                return Err(crate::CliError::Message(
                    "curator non-promotion invariant violated: assertion lifecycle must be proposed"
                        .to_owned(),
                ));
            }
        }
        if draft.kind == mneme_core::RecordKind::Relation {
            let status = draft
                .payload
                .get("properties")
                .and_then(mneme_core::Value::as_dictionary)
                .and_then(|dict| dict.get(&mneme_core::Value::symbol("status")))
                .and_then(mneme_core::Value::as_symbol)
                .map(mneme_core::Symbol::as_str);
            if status != Some("proposed") {
                return Err(crate::CliError::Message(
                    "curator non-promotion invariant violated: relation status must be proposed"
                        .to_owned(),
                ));
            }
        }
    }
    Ok(())
}

fn commit_curator_drafts(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    base_revision: mneme_core::WorkspaceRevisionId,
    args: &CurateArgs,
    drafts: Vec<mneme_store::RecordDraft>,
) -> Result<(mneme_core::WorkspaceRevisionId, bool), crate::CliError> {
    if args.dry_run || drafts.is_empty() {
        return Ok((base_revision, false));
    }
    let key = args
        .idempotency_key
        .clone()
        .unwrap_or_else(|| format!("curator-{}-{}", scope, base_revision.to_hex()));
    let outcome = workspace
        .commit(mneme_store::CommitCommand {
            base: base_revision,
            actor: args.actor.clone(),
            scope: scope.clone(),
            idempotency_key: key,
            records: drafts,
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(store_error)?;
    Ok((outcome.revision, true))
}

struct CuratorReportInputs<'a> {
    scope: &'a mneme_core::ScopeId,
    base_revision: mneme_core::WorkspaceRevisionId,
    committed_revision: mneme_core::WorkspaceRevisionId,
    dry_run: bool,
    committed: bool,
    active_docs: usize,
    batch: &'a CuratorBatch,
    stale_proposals: &'a [StaleProposalFinding],
    incremental: Option<serde_json::Value>,
}

fn build_curator_report(inputs: CuratorReportInputs<'_>) -> serde_json::Value {
    let mut by_category: std::collections::BTreeMap<&'static str, usize> =
        std::collections::BTreeMap::new();
    for item in &inputs.batch.items {
        let count = by_category.entry(item.category.label()).or_insert(0);
        *count = count.saturating_add(1);
    }
    serde_json::json!({
        "scope": inputs.scope.to_string(),
        "baseRevision": inputs.base_revision.to_hex(),
        "revision": inputs.committed_revision.to_hex(),
        "dryRun": inputs.dry_run,
        "committed": inputs.committed,
        "accepted": false,
        "promotedCount": 0,
        "activeDocumentsScanned": inputs.active_docs,
        "proposalCount": inputs.batch.items.len(),
        "proposalsByCategory": by_category,
        "proposals": inputs.batch.items,
        "staleProposals": inputs.stale_proposals,
        "incremental": inputs.incremental,
    })
}

fn render_value(value: &mneme_core::Value) -> String {
    if let Some(text) = value.as_string() {
        return text.to_owned();
    }
    if let Some(symbol) = value.as_symbol() {
        return symbol.as_str().to_owned();
    }
    serde_json::to_string(&mneme_core::encode_value(value)).unwrap_or_default()
}

fn store_error(error: impl std::fmt::Display) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}
