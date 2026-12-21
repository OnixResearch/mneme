//! Read-only Epistemic Time-Lapse ("Belief Weather Map") for Mneme Explore.
//!
//! Walks committed workspace revisions strictly read-only, sampling deterministically
//! when the requested range exceeds `max_steps` (always including both endpoints),
//! and emits per-step belief weather metrics and state transitions.

/// Maximum revision IDs per `Workspace::revision_commits_for` lookup batch.
const COMMIT_LOOKUP_BATCH_SIZE: usize = 200;

/// Arguments for `mneme explore timelapse` (Belief Weather Map).
#[derive(Clone, Debug, clap::Args)]
pub struct TimelapseArgs {
    /// Workspace root directory.
    pub root: std::path::PathBuf,
    /// Scope over which to compute the epistemic time-lapse (`class:local`).
    #[arg(long)]
    pub scope: String,
    /// Optional inclusive starting workspace sequence number (defaults to earliest sequence).
    #[arg(long)]
    pub from_seq: Option<u64>,
    /// Optional inclusive ending workspace sequence number (defaults to current head sequence).
    #[arg(long)]
    pub to_seq: Option<u64>,
    /// Maximum number of revision steps to emit (deterministic endpoint-preserving sampling).
    #[arg(long, default_value_t = 64)]
    pub max_steps: u64,
}

/// Compute the read-only epistemic time-lapse weather map across committed revisions.
pub fn compute_timelapse(args: &TimelapseArgs) -> Result<serde_json::Value, String> {
    if args.max_steps == 0 {
        return Err("--max-steps must be at least 1".to_owned());
    }
    let scope = parse_scope_id(&args.scope)?;
    let workspace = open_read_only_workspace(&args.root)?;
    let head_seq = workspace
        .current_sequence()
        .map_err(|err| format!("failed to read current workspace sequence: {err}"))?;

    let start_seq = args.from_seq.unwrap_or(0);
    let end_seq = args.to_seq.unwrap_or(head_seq);
    if start_seq > end_seq {
        return Err(format!(
            "--from-seq ({start_seq}) must not exceed --to-seq ({end_seq})"
        ));
    }
    if end_seq > head_seq {
        return Err(format!(
            "--to-seq ({end_seq}) exceeds current workspace sequence ({head_seq})"
        ));
    }

    let available = collect_revisions_in_range(&workspace, start_seq, end_seq)?;
    if available.is_empty() {
        return Err(format!(
            "no committed revisions found in sequence range {start_seq}..={end_seq}"
        ));
    }

    let total_in_range = available.len();
    let sampled_revisions = sample_revisions(&available, args.max_steps)?;
    let is_sampled = sampled_revisions.len() < total_in_range;

    let predecessor = find_predecessor_revision(&workspace, sampled_revisions[0].0)?;
    let mut lookup_ids: Vec<mneme_core::WorkspaceRevisionId> =
        sampled_revisions.iter().map(|(_, rev)| *rev).collect();
    if let Some((_, pred_rev)) = predecessor {
        lookup_ids.push(pred_rev);
    }
    let commit_meta = fetch_commit_metadata(&workspace, &lookup_ids)?;

    let mut prev_snapshot = match predecessor {
        Some((_, pred_rev)) => {
            let pred_at = commit_timestamp(&commit_meta, pred_rev);
            Some(inspect_revision_state(
                &workspace, &scope, pred_rev, pred_at,
            )?)
        }
        None => None,
    };

    let mut steps = Vec::with_capacity(sampled_revisions.len());
    let mut total_ignited = 0_usize;
    let mut total_promoted = 0_usize;
    let mut total_disputed = 0_usize;
    let mut total_retracted = 0_usize;
    let mut peak_conflicts = 0_usize;

    for &(seq, rev_id) in &sampled_revisions {
        let meta = commit_meta.get(&rev_id);
        let committed_at = commit_timestamp(&commit_meta, rev_id);
        let actor = meta.map_or_else(|| "unknown".to_owned(), |c| c.actor.clone());
        let curr = inspect_revision_state(&workspace, &scope, rev_id, committed_at)?;

        let diff = diff_states(prev_snapshot.as_ref(), &curr);
        total_ignited = total_ignited.saturating_add(diff.ignited.len());
        total_promoted = total_promoted.saturating_add(diff.promoted.len());
        total_disputed = total_disputed.saturating_add(diff.disputed.len());
        total_retracted = total_retracted.saturating_add(diff.retracted.len());
        if curr.conflict_count > peak_conflicts {
            peak_conflicts = curr.conflict_count;
        }

        steps.push(serde_json::json!({
            "sequence": seq,
            "revision": rev_id.to_hex(),
            "committedAt": committed_at.to_rfc3339(),
            "actor": actor,
            "activeDocuments": curr.documents.len(),
            "activeAssertions": curr.active_assertions(),
            "activeDecisions": curr.active_decisions,
            "acceptedCount": curr.accepted_count,
            "proposedCount": curr.proposed_count,
            "disputedCount": curr.disputed_count,
            "retractedCount": curr.retracted_count,
            "conflictCount": curr.conflict_count,
            "ignited": diff.ignited,
            "promoted": diff.promoted,
            "disputed": diff.disputed,
            "retracted": diff.retracted,
            "triggeringDocuments": diff.triggering_documents,
        }));

        prev_snapshot = Some(curr);
    }

    let first_seq = sampled_revisions.first().map(|(seq, _)| *seq);
    let last_seq = sampled_revisions.last().map(|(seq, _)| *seq);

    Ok(serde_json::json!({
        "scope": scope.to_string(),
        "readOnly": true,
        "fromSequence": first_seq,
        "toSequence": last_seq,
        "totalRevisionsInRange": total_in_range,
        "sampled": is_sampled,
        "steps": steps,
        "summary": {
            "totalSteps": steps.len(),
            "totalIgnited": total_ignited,
            "totalPromoted": total_promoted,
            "totalDisputed": total_disputed,
            "totalRetracted": total_retracted,
            "peakConflicts": peak_conflicts,
        },
    }))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BeliefBucket {
    Proposed,
    Accepted,
    Disputed,
    Retracted,
}

impl BeliefBucket {
    const fn name(self) -> &'static str {
        match self {
            BeliefBucket::Proposed => "proposed",
            BeliefBucket::Accepted => "accepted",
            BeliefBucket::Disputed => "disputed",
            BeliefBucket::Retracted => "retracted",
        }
    }
}

#[derive(Clone)]
struct AssertionSnapshot {
    assertion: mneme_memory::AssertionView,
    bucket: BeliefBucket,
}

#[derive(Clone, PartialEq, Eq)]
struct DocSnapshot {
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    source_record_id: mneme_core::RecordId,
    source_revision_id: mneme_core::RevisionId,
    title: String,
    path: Option<String>,
}

struct RevisionState {
    assertions: std::collections::BTreeMap<mneme_core::RecordId, AssertionSnapshot>,
    documents: std::collections::BTreeMap<mneme_core::RecordId, DocSnapshot>,
    active_decisions: usize,
    accepted_count: usize,
    proposed_count: usize,
    disputed_count: usize,
    retracted_count: usize,
    conflict_count: usize,
}

impl RevisionState {
    fn active_assertions(&self) -> usize {
        self.accepted_count
            .saturating_add(self.proposed_count)
            .saturating_add(self.disputed_count)
    }
}

struct StepDiff {
    ignited: Vec<serde_json::Value>,
    promoted: Vec<serde_json::Value>,
    disputed: Vec<serde_json::Value>,
    retracted: Vec<serde_json::Value>,
    triggering_documents: Vec<serde_json::Value>,
}

fn collect_revisions_in_range(
    workspace: &mneme_store::Workspace,
    start_seq: u64,
    end_seq: u64,
) -> Result<Vec<(u64, mneme_core::WorkspaceRevisionId)>, String> {
    let mut entries = Vec::new();
    for seq in start_seq..=end_seq {
        if let Some(rev) = workspace
            .revision_at_sequence(seq)
            .map_err(|err| format!("failed to read revision at sequence {seq}: {err}"))?
        {
            entries.push((seq, rev));
        }
    }
    Ok(entries)
}

/// Deterministic endpoint-preserving sampler: when `entries.len() > max_steps`,
/// selects `max_steps` strictly increasing indices covering both `0` and `len - 1`.
fn sample_revisions(
    entries: &[(u64, mneme_core::WorkspaceRevisionId)],
    max_steps: u64,
) -> Result<Vec<(u64, mneme_core::WorkspaceRevisionId)>, String> {
    let max_steps_usize =
        usize::try_from(max_steps).map_err(|_| "--max-steps exceeds platform limit".to_owned())?;
    let total = entries.len();
    if total <= max_steps_usize {
        return Ok(entries.to_vec());
    }
    if max_steps_usize == 1 {
        return Ok(vec![entries[total.saturating_sub(1)]]);
    }
    let last_idx = u128::try_from(total.saturating_sub(1))
        .map_err(|_| "revision count overflow".to_owned())?;
    let denom = u128::try_from(max_steps_usize.saturating_sub(1))
        .map_err(|_| "step count overflow".to_owned())?;
    if denom == 0 {
        return Ok(vec![entries[total.saturating_sub(1)]]);
    }
    let mut selected = Vec::with_capacity(max_steps_usize);
    for step in 0..max_steps_usize {
        let step_u128 = u128::try_from(step).map_err(|_| "step index overflow".to_owned())?;
        let idx_u128 = step_u128.saturating_mul(last_idx) / denom;
        let idx = usize::try_from(idx_u128).map_err(|_| "sampled index overflow".to_owned())?;
        selected.push(entries[idx]);
    }
    Ok(selected)
}

fn find_predecessor_revision(
    workspace: &mneme_store::Workspace,
    first_seq: u64,
) -> Result<Option<(u64, mneme_core::WorkspaceRevisionId)>, String> {
    if first_seq == 0 {
        return Ok(None);
    }
    let mut seq = first_seq.saturating_sub(1);
    loop {
        if let Some(rev) = workspace
            .revision_at_sequence(seq)
            .map_err(|err| format!("failed to read predecessor revision at seq {seq}: {err}"))?
        {
            return Ok(Some((seq, rev)));
        }
        if seq == 0 {
            return Ok(None);
        }
        seq = seq.saturating_sub(1);
    }
}

fn fetch_commit_metadata(
    workspace: &mneme_store::Workspace,
    revisions: &[mneme_core::WorkspaceRevisionId],
) -> Result<
    std::collections::BTreeMap<mneme_core::WorkspaceRevisionId, mneme_store::RevisionCommit>,
    String,
> {
    let mut all = std::collections::BTreeMap::new();
    for chunk in revisions.chunks(COMMIT_LOOKUP_BATCH_SIZE) {
        let set: std::collections::BTreeSet<mneme_core::WorkspaceRevisionId> =
            chunk.iter().copied().collect();
        let batch = workspace
            .revision_commits_for(&set)
            .map_err(|err| format!("failed to read commit metadata: {err}"))?;
        all.extend(batch);
    }
    Ok(all)
}

fn commit_timestamp(
    commits: &std::collections::BTreeMap<
        mneme_core::WorkspaceRevisionId,
        mneme_store::RevisionCommit,
    >,
    rev_id: mneme_core::WorkspaceRevisionId,
) -> mneme_core::Timestamp {
    let nanos = commits
        .get(&rev_id)
        .map_or(0_i64, |commit| commit.committed_at_ns);
    mneme_core::Timestamp::from_nanos(nanos)
}

fn inspect_revision_state(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    at: mneme_core::Timestamp,
) -> Result<RevisionState, String> {
    let view = load_view_at(workspace, revision)?;
    let belief_view = mneme_memory::BeliefView {
        scope: scope.clone(),
        at,
        include_hypothetical: true,
        include_disputed: true,
    };
    let conflicts = view.conflicts(&belief_view).map_err(|err| {
        format!(
            "failed to compute conflicts at {}: {err}",
            revision.to_hex()
        )
    })?;
    let conflict_count = conflicts.len();

    let mut disputed_ids = std::collections::BTreeSet::new();
    for group in &conflicts {
        for assertion in &group.assertions {
            disputed_ids.insert(assertion.record_id());
        }
    }

    let all_assertions = view
        .assertions()
        .map_err(|err| format!("failed to read assertions at {}: {err}", revision.to_hex()))?;
    let mut assertions = std::collections::BTreeMap::new();
    let mut accepted_count = 0_usize;
    let mut proposed_count = 0_usize;
    let mut disputed_count = 0_usize;
    let mut retracted_count = 0_usize;

    for assertion in all_assertions {
        if assertion.record.scope != *scope {
            continue;
        }
        let id = assertion.record_id();
        let bucket = classify_assertion_bucket(&view, &assertion, &disputed_ids);
        match bucket {
            BeliefBucket::Accepted => accepted_count = accepted_count.saturating_add(1),
            BeliefBucket::Proposed => proposed_count = proposed_count.saturating_add(1),
            BeliefBucket::Disputed => disputed_count = disputed_count.saturating_add(1),
            BeliefBucket::Retracted => retracted_count = retracted_count.saturating_add(1),
        }
        assertions.insert(id, AssertionSnapshot { assertion, bucket });
    }

    let documents = collect_scope_documents(&view, scope)?;
    let active_decisions = count_scope_decisions(&view, scope)?;

    Ok(RevisionState {
        assertions,
        documents,
        active_decisions,
        accepted_count,
        proposed_count,
        disputed_count,
        retracted_count,
        conflict_count,
    })
}

fn classify_assertion_bucket(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
    conflict_ids: &std::collections::BTreeSet<mneme_core::RecordId>,
) -> BeliefBucket {
    let id = assertion.record_id();
    if view.is_withdrawn(id)
        || matches!(
            assertion.lifecycle,
            mneme_core::Lifecycle::Retracted | mneme_core::Lifecycle::Superseded
        )
    {
        return BeliefBucket::Retracted;
    }
    if assertion.lifecycle == mneme_core::Lifecycle::Disputed || conflict_ids.contains(&id) {
        return BeliefBucket::Disputed;
    }
    match assertion.lifecycle {
        mneme_core::Lifecycle::Accepted => BeliefBucket::Accepted,
        mneme_core::Lifecycle::Proposed => BeliefBucket::Proposed,
        mneme_core::Lifecycle::Disputed => BeliefBucket::Disputed,
        mneme_core::Lifecycle::Superseded | mneme_core::Lifecycle::Retracted => {
            BeliefBucket::Retracted
        }
    }
}

fn collect_scope_documents(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
) -> Result<std::collections::BTreeMap<mneme_core::RecordId, DocSnapshot>, String> {
    let mut docs = std::collections::BTreeMap::new();
    for envelope in &view.snapshot().records {
        if envelope.kind != mneme_core::RecordKind::Document
            || envelope.scope != *scope
            || view.is_withdrawn(envelope.record_id)
        {
            continue;
        }
        let Ok(doc) = mneme_doc::DocumentView::parse(envelope.clone()) else {
            continue;
        };
        let source_rev = view
            .record(doc.source.source)
            .map_or(doc.source.revision, |env| env.revision_id);
        docs.insert(
            doc.record.record_id,
            DocSnapshot {
                record_id: doc.record.record_id,
                revision_id: doc.record.revision_id,
                source_record_id: doc.source.source,
                source_revision_id: source_rev,
                title: doc.title,
                path: doc.path,
            },
        );
    }
    Ok(docs)
}

fn count_scope_decisions(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
) -> Result<usize, String> {
    let mut count = 0_usize;
    for envelope in &view.snapshot().records {
        if envelope.kind == mneme_core::RecordKind::Decision
            && envelope.scope == *scope
            && !view.is_withdrawn(envelope.record_id)
        {
            count = count.saturating_add(1);
        }
    }
    Ok(count)
}

fn diff_states(prev: Option<&RevisionState>, curr: &RevisionState) -> StepDiff {
    let mut ignited = Vec::new();
    let mut promoted = Vec::new();
    let mut disputed = Vec::new();
    let mut retracted = Vec::new();

    for (id, curr_snap) in &curr.assertions {
        let prev_bucket = prev.and_then(|state| state.assertions.get(id).map(|s| s.bucket));
        if prev_bucket.is_none() {
            ignited.push(transition_json(
                &curr_snap.assertion,
                prev_bucket,
                curr_snap.bucket,
            ));
        }
        match curr_snap.bucket {
            BeliefBucket::Accepted if prev_bucket != Some(BeliefBucket::Accepted) => {
                promoted.push(transition_json(
                    &curr_snap.assertion,
                    prev_bucket,
                    curr_snap.bucket,
                ));
            }
            BeliefBucket::Disputed if prev_bucket != Some(BeliefBucket::Disputed) => {
                disputed.push(transition_json(
                    &curr_snap.assertion,
                    prev_bucket,
                    curr_snap.bucket,
                ));
            }
            BeliefBucket::Retracted if prev_bucket != Some(BeliefBucket::Retracted) => {
                retracted.push(transition_json(
                    &curr_snap.assertion,
                    prev_bucket,
                    curr_snap.bucket,
                ));
            }
            BeliefBucket::Proposed
            | BeliefBucket::Accepted
            | BeliefBucket::Disputed
            | BeliefBucket::Retracted => {}
        }
    }

    // Handle assertions that existed in `prev` as non-retracted and vanished from `curr`.
    if let Some(prev_state) = prev {
        for (id, prev_snap) in &prev_state.assertions {
            if !curr.assertions.contains_key(id) && prev_snap.bucket != BeliefBucket::Retracted {
                retracted.push(transition_json(
                    &prev_snap.assertion,
                    Some(prev_snap.bucket),
                    BeliefBucket::Retracted,
                ));
            }
        }
    }

    let mut triggering_documents = Vec::new();
    for (doc_id, curr_doc) in &curr.documents {
        let prev_doc = prev.and_then(|state| state.documents.get(doc_id));
        let change_kind = match prev_doc {
            None => Some("created"),
            Some(old)
                if old.revision_id != curr_doc.revision_id
                    || old.source_revision_id != curr_doc.source_revision_id =>
            {
                Some("updated")
            }
            Some(_) => None,
        };
        if let Some(kind) = change_kind {
            triggering_documents.push(serde_json::json!({
                "recordId": curr_doc.record_id.to_hex(),
                "revisionId": curr_doc.revision_id.to_hex(),
                "sourceRecordId": curr_doc.source_record_id.to_hex(),
                "sourceRevisionId": curr_doc.source_revision_id.to_hex(),
                "title": curr_doc.title,
                "path": curr_doc.path,
                "changeKind": kind,
            }));
        }
    }

    StepDiff {
        ignited,
        promoted,
        disputed,
        retracted,
        triggering_documents,
    }
}

fn transition_json(
    assertion: &mneme_memory::AssertionView,
    previous: Option<BeliefBucket>,
    current: BeliefBucket,
) -> serde_json::Value {
    serde_json::json!({
        "recordId": assertion.record_id().to_hex(),
        "subject": assertion.subject.to_hex(),
        "predicate": assertion.predicate,
        "value": mneme_core::encode_value(&assertion.value),
        "claimSummary": format_claim_summary(assertion),
        "stance": assertion.stance.name(),
        "lifecycle": assertion.lifecycle.symbol(),
        "previousStatus": previous.map(BeliefBucket::name),
        "status": current.name(),
    })
}

fn format_claim_summary(assertion: &mneme_memory::AssertionView) -> String {
    let val = if let Some(text) = assertion.value.as_string() {
        text.to_owned()
    } else if let Some(sym) = assertion.value.as_symbol() {
        sym.as_str().to_owned()
    } else {
        mneme_core::encode_value(&assertion.value).to_string()
    };
    format!(
        "{} {} {} = {}",
        assertion.stance.name(),
        assertion.subject.to_hex(),
        assertion.predicate,
        val
    )
}

fn open_read_only_workspace(root: &std::path::Path) -> Result<mneme_store::Workspace, String> {
    mneme_store::Workspace::open_read_only(
        root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(0),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .map_err(|err| {
        format!(
            "failed to open workspace read-only at {}: {err}",
            root.display()
        )
    })
}

fn load_view_at(
    workspace: &mneme_store::Workspace,
    revision: mneme_core::WorkspaceRevisionId,
) -> Result<mneme_memory::View, String> {
    let snapshot = workspace
        .snapshot_at(revision, None)
        .map_err(|err| format!("failed to load snapshot at {}: {err}", revision.to_hex()))?;
    let context = mneme_memory::view_context(workspace, &snapshot)
        .map_err(|err| format!("failed to load view context: {err}"))?;
    let suppressions = workspace
        .active_suppressions()
        .map_err(|err| format!("failed to load active suppressions: {err}"))?;
    Ok(mneme_memory::View::with_retention(
        snapshot,
        workspace.root(),
        context.history,
        context.revision_sequences,
        suppressions,
    )
    .with_access(mneme_memory::Access::Operator))
}

fn parse_scope_id(text: &str) -> Result<mneme_core::ScopeId, String> {
    let Some((class_name, local)) = text.split_once(':') else {
        return Err(format!(
            "invalid scope {text:?}: expected `<class>:<local>`"
        ));
    };
    let class = mneme_core::ScopeClass::parse(class_name)
        .ok_or_else(|| format!("unknown scope class {class_name:?}"))?;
    mneme_core::ScopeId::new(class, local).map_err(|msg| msg.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_record_id(seed: u8) -> mneme_core::RecordId {
        mneme_core::RecordId::from_bytes([seed; 16])
    }

    fn test_revision_id(seed: u8) -> mneme_core::RevisionId {
        mneme_core::RevisionId::from_bytes([seed; 16])
    }

    fn test_workspace(dir: &std::path::Path, nanos: i64) -> Result<mneme_store::Workspace, String> {
        mneme_store::Workspace::create(
            dir,
            mneme_store::WorkspaceConfig {
                clock: Box::new(mneme_store::FixedClock::new(
                    mneme_core::Timestamp::from_nanos(nanos),
                )),
                faults: Box::new(mneme_store::NoFaults),
            },
        )
        .map_err(|err| err.to_string())
    }

    fn entity_draft(
        id: mneme_core::RecordId,
        rev: mneme_core::RevisionId,
        scope: &mneme_core::ScopeId,
        label: &str,
    ) -> mneme_store::RecordDraft {
        let mut payload = std::collections::BTreeMap::new();
        payload.insert(
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol("concept"),
        );
        payload.insert(
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(label),
        );
        payload.insert(
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::dictionary(std::collections::BTreeMap::new()),
        );
        mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: id,
            revision_id: rev,
            predecessor: None,
            scope: scope.clone(),
            payload: mneme_core::Payload::new(payload),
        }
    }

    struct LifecycleTransition<'a> {
        assertion_id: mneme_core::RecordId,
        decision_seed: u8,
        assertion_rev_seed: u8,
        kind: mneme_memory::DecisionKind,
        lifecycle: mneme_core::Lifecycle,
        outcome_label: &'a str,
        key: &'a str,
    }

    fn commit_lifecycle_change(
        workspace: &mut mneme_store::Workspace,
        scope: &mneme_core::ScopeId,
        transition: LifecycleTransition<'_>,
    ) -> Result<(), String> {
        let base = workspace
            .current_revision()
            .map_err(|err| err.to_string())?;
        let snapshot = workspace
            .snapshot_at(base, None)
            .map_err(|err| err.to_string())?;
        let envelope = snapshot
            .records
            .iter()
            .find(|rec| rec.record_id == transition.assertion_id)
            .cloned()
            .ok_or_else(|| "missing assertion for lifecycle transition".to_owned())?;
        let decision_id = test_record_id(transition.decision_seed);
        let decision = mneme_memory::build_decision(
            decision_id,
            test_revision_id(transition.decision_seed),
            scope,
            mneme_memory::DecisionOptions {
                kind: transition.kind,
                target: transition.assertion_id,
                actor: "curator",
                policy: "review/v1",
                input_revision: base,
                outcome: transition.outcome_label,
                rationale: "epistemic timelapse test transition",
                evidence: &[],
                related: &[],
            },
        );
        let revised = mneme_memory::build_assertion_revision(
            &envelope,
            test_revision_id(transition.assertion_rev_seed),
            transition.lifecycle,
            mneme_core::Reference::local(decision_id, mneme_core::RecordKind::Decision),
            None,
        );
        workspace
            .commit(mneme_store::CommitCommand {
                base,
                actor: "curator".to_owned(),
                scope: scope.clone(),
                idempotency_key: transition.key.to_owned(),
                records: vec![decision, revised],
                source_blobs: Vec::new(),
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .map_err(|err| err.to_string())?;
        Ok(())
    }

    #[test]
    fn timelapse_tracks_proposal_acceptance_conflict_retraction_and_sampling() -> Result<(), String>
    {
        let temp = tempfile::tempdir().map_err(|err| err.to_string())?;
        let root = temp.path().join("vault");
        let mut ws = test_workspace(&root, 1_700_000_000_000_000_000)?;
        let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "weather-map")
            .map_err(|msg| msg.to_owned())?;

        // Seq 1: Import a document (triggeringDocument!) + seed entity + source.
        let note_rel = "notes/lab-note.adoc";
        let note_path = root.join("working").join(note_rel);
        if let Some(parent) = note_path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        std::fs::write(
            &note_path,
            "= Thermal Limit\n\nObserved threshold is 80C.\n",
        )
        .map_err(|err| err.to_string())?;
        let doc_base = ws.current_revision().map_err(|err| err.to_string())?;
        let doc_id = {
            let mut docs = mneme_doc::Documents::new(&mut ws);
            docs.import_working_file(mneme_doc::ImportRequest {
                actor: "researcher".to_owned(),
                scope: scope.clone(),
                base_revision: doc_base,
                idempotency_key: "import-lab-note-1".to_owned(),
                document_id: None,
                path: note_rel.to_owned(),
                title: None,
                policy: mneme_doc::DocumentPolicy {
                    allowed_roots: vec![String::new()],
                    max_depth: 4,
                    max_inputs: 16,
                    max_total_source_bytes: 1_048_576,
                    max_expanded_bytes: 2_097_152,
                    max_time_ms: 1_000,
                },
                render_config: mneme_doc::RenderConfig {
                    version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
                    include_entity_metadata: true,
                    max_output_bytes: 2_097_152,
                    max_time_ms: 1_000,
                },
            })
            .map_err(|err| format!("doc import failed: {err}"))?
            .document_id
        };

        let entity_id = test_record_id(0x01);
        let src_1 = test_record_id(0x11);
        let src_1_rev = test_revision_id(0x11);
        let src_2 = test_record_id(0x12);
        let src_2_rev = test_revision_id(0x12);
        let ev_1 = test_record_id(0x21);
        let ev_2 = test_record_id(0x22);
        let a_1 = test_record_id(0x31);
        let a_2 = test_record_id(0x32);

        let (src_1_draft, src_1_blob) = mneme_memory::build_source(
            src_1,
            src_1_rev,
            &scope,
            mneme_memory::SourceOptions {
                bytes: b"Observed threshold is 80C.",
                media_type: "text/plain",
                entity: Some(entity_id),
                path_hint: Some("notes/run1.txt"),
            },
        )
        .map_err(|err| err.to_string())?;
        let (src_2_draft, src_2_blob) = mneme_memory::build_source(
            src_2,
            src_2_rev,
            &scope,
            mneme_memory::SourceOptions {
                bytes: b"Second measurement shows 95C.",
                media_type: "text/plain",
                entity: Some(entity_id),
                path_hint: Some("notes/run2.txt"),
            },
        )
        .map_err(|err| err.to_string())?;

        // Seq 2: Propose assertion A1 ("80C").
        let base = ws.current_revision().map_err(|err| err.to_string())?;
        let ev_1_draft = mneme_memory::build_evidence(
            ev_1,
            test_revision_id(0x21),
            &scope,
            mneme_memory::EvidenceOptions {
                assertion: a_1,
                source: src_1,
                source_revision: src_1_rev,
                span: None,
                anchor: Some("run1-threshold"),
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::AuthoredStatement,
                ancestry: &[],
            },
        );
        let a_1_draft = mneme_memory::build_proposed_assertion(
            a_1,
            test_revision_id(0x31),
            &scope,
            mneme_memory::ProposedAssertionOptions {
                subject: entity_id,
                predicate: "thermal-limit",
                value: mneme_core::Value::string("80C"),
                stance: mneme_memory::Stance::Affirm,
                origin: mneme_core::Origin::AuthoredStatement,
                asserted_by: "researcher",
                valid_time: mneme_core::ValidTime::always(),
                evidence: &[mneme_core::Reference::local(
                    ev_1,
                    mneme_core::RecordKind::Evidence,
                )],
                extraction: None,
                superseded_by: None,
            },
        );
        ws.commit(mneme_store::CommitCommand {
            base,
            actor: "researcher".to_owned(),
            scope: scope.clone(),
            idempotency_key: "propose-a1".to_owned(),
            records: vec![
                entity_draft(entity_id, test_revision_id(0x01), &scope, "ReactorCore"),
                src_1_draft,
                src_2_draft,
                ev_1_draft,
                a_1_draft,
            ],
            source_blobs: vec![src_1_blob, src_2_blob],
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(|err| err.to_string())?;

        // Seq 3: Accept A1 -> promoted!
        commit_lifecycle_change(
            &mut ws,
            &scope,
            LifecycleTransition {
                assertion_id: a_1,
                decision_seed: 0x41,
                assertion_rev_seed: 0x51,
                kind: mneme_memory::DecisionKind::Acceptance,
                lifecycle: mneme_core::Lifecycle::Accepted,
                outcome_label: "accepted",
                key: "accept-a1",
            },
        )?;

        // Seq 4: Propose conflicting assertion A2 ("95C").
        let base = ws.current_revision().map_err(|err| err.to_string())?;
        let ev_2_draft = mneme_memory::build_evidence(
            ev_2,
            test_revision_id(0x22),
            &scope,
            mneme_memory::EvidenceOptions {
                assertion: a_2,
                source: src_2,
                source_revision: src_2_rev,
                span: None,
                anchor: Some("run2-threshold"),
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::AuthoredStatement,
                ancestry: &[],
            },
        );
        let a_2_draft = mneme_memory::build_proposed_assertion(
            a_2,
            test_revision_id(0x32),
            &scope,
            mneme_memory::ProposedAssertionOptions {
                subject: entity_id,
                predicate: "thermal-limit",
                value: mneme_core::Value::string("95C"),
                stance: mneme_memory::Stance::Affirm,
                origin: mneme_core::Origin::AuthoredStatement,
                asserted_by: "researcher",
                valid_time: mneme_core::ValidTime::always(),
                evidence: &[mneme_core::Reference::local(
                    ev_2,
                    mneme_core::RecordKind::Evidence,
                )],
                extraction: None,
                superseded_by: None,
            },
        );
        ws.commit(mneme_store::CommitCommand {
            base,
            actor: "researcher".to_owned(),
            scope: scope.clone(),
            idempotency_key: "propose-a2".to_owned(),
            records: vec![ev_2_draft, a_2_draft],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(|err| err.to_string())?;

        // Seq 5: Accept A2 -> incompatible with A1 ("80C" vs "95C") -> conflict & disputed!
        commit_lifecycle_change(
            &mut ws,
            &scope,
            LifecycleTransition {
                assertion_id: a_2,
                decision_seed: 0x42,
                assertion_rev_seed: 0x52,
                kind: mneme_memory::DecisionKind::Acceptance,
                lifecycle: mneme_core::Lifecycle::Accepted,
                outcome_label: "accepted",
                key: "accept-a2",
            },
        )?;

        // Seq 6: Retract A1 -> retracted, conflict clears, A2 becomes accepted!
        commit_lifecycle_change(
            &mut ws,
            &scope,
            LifecycleTransition {
                assertion_id: a_1,
                decision_seed: 0x43,
                assertion_rev_seed: 0x53,
                kind: mneme_memory::DecisionKind::Retraction,
                lifecycle: mneme_core::Lifecycle::Retracted,
                outcome_label: "retracted",
                key: "retract-a1",
            },
        )?;

        let head_seq = ws.current_sequence().map_err(|err| err.to_string())?;
        assert!(head_seq >= 6);
        drop(ws);

        let full = compute_timelapse(&TimelapseArgs {
            root: root.clone(),
            scope: scope.to_string(),
            from_seq: None,
            to_seq: None,
            max_steps: 64,
        })?;

        assert_eq!(full["readOnly"], true);
        assert_eq!(full["sampled"], false);
        let steps = full["steps"]
            .as_array()
            .ok_or_else(|| "steps should be array".to_owned())?;
        assert_eq!(
            steps.len(),
            usize::try_from(head_seq + 1).map_err(|err| err.to_string())?
        );

        // Verify document creation appeared as triggeringDocument.
        let saw_doc = steps.iter().any(|step| {
            step["triggeringDocuments"]
                .as_array()
                .is_some_and(|docs| docs.iter().any(|d| d["recordId"] == doc_id.to_hex()))
        });
        assert!(saw_doc);

        // Verify proposal (ignited), acceptance (promoted), conflict (disputed + conflictCount >= 1), and retraction.
        let summary = &full["summary"];
        assert!(summary["totalIgnited"].as_u64().unwrap_or(0) >= 2);
        assert!(summary["totalPromoted"].as_u64().unwrap_or(0) >= 2);
        assert!(summary["totalDisputed"].as_u64().unwrap_or(0) >= 2);
        assert!(summary["totalRetracted"].as_u64().unwrap_or(0) >= 1);
        assert!(summary["peakConflicts"].as_u64().unwrap_or(0) >= 1);

        // Final step should have conflictCount == 0, acceptedCount == 1, retractedCount == 1.
        let last_step = steps
            .last()
            .ok_or_else(|| "expected at least one step".to_owned())?;
        assert_eq!(last_step["conflictCount"], 0);
        assert_eq!(last_step["acceptedCount"], 1);
        assert_eq!(last_step["retractedCount"], 1);

        // Verify deterministic endpoint-preserving sampling when max_steps < total revisions.
        let sampled = compute_timelapse(&TimelapseArgs {
            root,
            scope: scope.to_string(),
            from_seq: Some(0),
            to_seq: Some(head_seq),
            max_steps: 3,
        })?;
        assert_eq!(sampled["sampled"], true);
        let sampled_steps = sampled["steps"]
            .as_array()
            .ok_or_else(|| "sampled steps should be array".to_owned())?;
        assert_eq!(sampled_steps.len(), 3);
        assert_eq!(sampled_steps[0]["sequence"], 0);
        assert_eq!(sampled_steps[2]["sequence"], head_seq);
        Ok(())
    }
}
