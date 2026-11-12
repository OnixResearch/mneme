//! Memory inspection commands: explanations, beliefs, conflicts, and lineage.

/// Execute one memory inspection command.
#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
pub(crate) fn run(command: crate::MemoryCmd) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        crate::MemoryCmd::Explain {
            root,
            assertion,
            max_nodes,
            max_excerpt_bytes,
        } => run_explain(root, assertion, max_nodes, max_excerpt_bytes),
        crate::MemoryCmd::Beliefs {
            root,
            scope,
            at,
            include_hypothetical,
            include_disputed,
        } => run_beliefs(
            root,
            scope,
            at,
            BeliefInclude {
                hypothetical: include_hypothetical,
                disputed: include_disputed,
            },
        ),
        crate::MemoryCmd::Conflicts { root, scope, at } => run_conflicts(root, scope, at),
        crate::MemoryCmd::Corroboration { root, assertion } => run_corroboration(root, assertion),
        crate::MemoryCmd::Revisions { root, record } => run_revisions(root, record),
        crate::MemoryCmd::Retain {
            root,
            operation,
            scope,
            actor,
            idempotency_key,
            source,
            assertion,
            digest,
            effective,
            dry_run,
        } => run_retain(RetentionArgs {
            root,
            operation,
            scope,
            actor,
            idempotency_key,
            source,
            assertion,
            digest,
            effective,
            dry_run,
        }),
        crate::MemoryCmd::RetentionStatus { root, operation } => {
            run_retention_status(root, operation)
        }
        crate::MemoryCmd::RetentionResume { root, operation } => {
            run_retention_resume(root, operation)
        }
        crate::MemoryCmd::RetentionCancel { root, operation } => {
            run_retention_cancel(root, operation)
        }
        crate::MemoryCmd::RetentionAudit { root, operation } => {
            run_retention_audit(root, operation)
        }
    }
}

fn run_explain(
    root: std::path::PathBuf,
    assertion: String,
    max_nodes: usize,
    max_excerpt_bytes: usize,
) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace = open(&root)?;
    let memory = mneme_memory::Memory::new(&mut workspace);
    let assertion = parse_record(&assertion)?;
    let explanation = memory
        .explain(
            assertion,
            mneme_memory::Policy {
                max_explanation_nodes: max_nodes,
                max_excerpt_bytes,
            },
        )
        .map_err(memory_error)?;
    print(&serde_json::json!({
        "workspaceRevision": explanation.workspace_revision.to_hex(),
        "assertion": assertion_json(&explanation.assertion),
        "decisions": explanation.decisions.iter().map(|decision| serde_json::json!({
            "recordId": decision.record.record_id.to_hex(),
            "kind": decision.decision_kind.name(),
            "actor": decision.actor,
            "policy": decision.policy,
            "outcome": decision.outcome,
            "rationale": decision.rationale,
            "inputRevision": decision.input_revision.to_hex(),
        })).collect::<Vec<_>>(),
        "evidence": explanation.evidence.iter().map(evidence_json).collect::<Vec<_>>(),
        "derivations": explanation.derivations.iter().map(|alternative| serde_json::json!({
            "recordId": alternative.derivation.to_hex(),
            "ruleId": alternative.rule_id,
            "ruleVersion": alternative.rule_version,
            "eligible": alternative.eligible,
            "reasons": alternative.reasons,
        })).collect::<Vec<_>>(),
        "corroboration": corroboration_json(&explanation.corroboration),
        "truncated": explanation.truncated,
    }))
}

#[derive(Clone, Copy)]
struct BeliefInclude {
    hypothetical: bool,
    disputed: bool,
}

fn run_beliefs(
    root: std::path::PathBuf,
    scope: String,
    at: String,
    include: BeliefInclude,
) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace = open(&root)?;
    let view = belief_view(
        &scope,
        &at,
        BeliefFilter {
            include_hypothetical: include.hypothetical,
            include_disputed: include.disputed,
        },
    )?;
    let memory = mneme_memory::Memory::new(&mut workspace);
    let beliefs = memory.beliefs(&view).map_err(memory_error)?;
    print(&serde_json::json!({
        "revision": view_revision(&memory)?,
        "scope": view.scope.to_string(),
        "at": view.at.to_rfc3339(),
        "beliefs": beliefs.iter().map(assertion_json).collect::<Vec<_>>(),
    }))
}

fn run_conflicts(
    root: std::path::PathBuf,
    scope: String,
    at: String,
) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace = open(&root)?;
    let view = belief_view(
        &scope,
        &at,
        BeliefFilter {
            include_hypothetical: false,
            include_disputed: true,
        },
    )?;
    let memory = mneme_memory::Memory::new(&mut workspace);
    let conflicts = memory.conflicts(&view).map_err(memory_error)?;
    print(&serde_json::json!({
        "conflicts": conflicts.iter().map(|conflict| serde_json::json!({
            "subject": conflict.subject.to_hex(),
            "predicate": conflict.predicate,
            "assertions": conflict.assertions.iter().map(assertion_json).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    }))
}

fn run_corroboration(
    root: std::path::PathBuf,
    assertion: String,
) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace = open(&root)?;
    let assertion = parse_record(&assertion)?;
    let memory = mneme_memory::Memory::new(&mut workspace);
    let corroboration = memory
        .view()
        .map_err(memory_error)?
        .corroboration(assertion)
        .map_err(memory_error)?;
    print(&corroboration_json(&corroboration))
}

fn run_revisions(
    root: std::path::PathBuf,
    record: String,
) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace = open(&root)?;
    let record = parse_record(&record)?;
    let memory = mneme_memory::Memory::new(&mut workspace);
    let revisions = memory.revisions(record).map_err(memory_error)?;
    let mut entries = Vec::with_capacity(revisions.len());
    for envelope in revisions {
        let entry = match mneme_memory::AssertionView::parse(envelope.clone()) {
            Ok(assertion) => serde_json::json!({
                "revisionId": envelope.revision_id.to_hex(),
                "kind": envelope.kind.symbol(),
                "lifecycle": assertion.lifecycle.symbol(),
                "value": mneme_core::encode_value(&assertion.value),
                "fullDigest": envelope.full_digest().to_hex(),
            }),
            Err(_) => serde_json::json!({
                "revisionId": envelope.revision_id.to_hex(),
                "kind": envelope.kind.symbol(),
                "fullDigest": envelope.full_digest().to_hex(),
            }),
        };
        entries.push(entry);
    }
    print(&serde_json::json!(entries))
}

struct RetentionArgs {
    root: std::path::PathBuf,
    operation: String,
    scope: String,
    actor: String,
    idempotency_key: String,
    source: Option<String>,
    assertion: Option<String>,
    digest: Option<String>,
    effective: Option<String>,
    dry_run: bool,
}

fn run_retain(args: RetentionArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let RetentionArgs {
        root,
        operation,
        scope,
        actor,
        idempotency_key,
        source,
        assertion,
        digest,
        effective,
        dry_run,
    } = args;
    let mut workspace = open(&root)?;
    let operation = parse_operation(&operation)?;
    let scope = parse_scope(&scope)?;
    let selector = parse_selector(operation, source, assertion, digest)?;
    let effective = effective
        .map(|text| mneme_core::Timestamp::parse(&text))
        .transpose()
        .map_err(|message| crate::CliError::Message(message.to_owned()))?;
    let request = mneme_retention::RetentionRequest {
        actor,
        scope,
        base_revision: workspace.current_revision().map_err(store_error)?,
        idempotency_key,
        operation,
        selector,
        effective,
        policy: mneme_retention::RetentionPolicy {
            version: mneme_retention::POLICY_VERSION.to_owned(),
            retain_assertion_after_prune: true,
            block_content_replay: true,
            retain_withdrawn_evidence_metadata: true,
        },
    };
    let mut retention = mneme_retention::Retention::new(&mut workspace);
    if dry_run {
        let plan = retention.plan(request).map_err(retention_error)?;
        print(&plan_json(&plan))
    } else {
        let result = retention.execute(request).map_err(retention_error)?;
        print(&result_json(&result))
    }
}

fn run_retention_status(
    root: std::path::PathBuf,
    operation: String,
) -> Result<std::process::ExitCode, crate::CliError> {
    let workspace = open(&root)?;
    let operation = workspace
        .retention_operation(&operation)
        .map_err(store_error)?
        .ok_or_else(|| crate::CliError::Message("retention operation is missing".to_owned()))?;
    let locations = workspace
        .retention_locations(&operation.operation_id)
        .map_err(store_error)?;
    print(&serde_json::json!({
        "operationId": operation.operation_id,
        "operationKind": operation.operation_kind,
        "state": operation.state.as_str(),
        "generation": operation.generation,
        "logicalWithdrawal": true,
        "locations": locations.iter().map(location_json).collect::<Vec<_>>(),
        "retainedMetadata": operation.retained_metadata,
    }))
}

fn run_retention_resume(
    root: std::path::PathBuf,
    operation: String,
) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace = open(&root)?;
    let mut retention = mneme_retention::Retention::new(&mut workspace);
    let result = retention.resume(&operation).map_err(retention_error)?;
    print(&result_json(&result))
}

fn run_retention_cancel(
    root: std::path::PathBuf,
    operation: String,
) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace = open(&root)?;
    let mut retention = mneme_retention::Retention::new(&mut workspace);
    let result = retention.cancel(&operation).map_err(retention_error)?;
    print(&result_json(&result))
}

fn run_retention_audit(
    root: std::path::PathBuf,
    operation: String,
) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace = open(&root)?;
    let retention = mneme_retention::Retention::new(&mut workspace);
    let audit = retention.audit(&operation).map_err(retention_error)?;
    print(&audit_json(&audit))
}

fn parse_operation(text: &str) -> Result<mneme_retention::OperationKind, crate::CliError> {
    match text {
        "expire" | "valid-time-expiry" => Ok(mneme_retention::OperationKind::ValidTimeExpiry),
        "retract" | "retraction" => Ok(mneme_retention::OperationKind::AssertionRetraction),
        "prune" | "source-pruning" => Ok(mneme_retention::OperationKind::SourcePruning),
        "forget" | "erasure" => Ok(mneme_retention::OperationKind::Forget),
        other => Err(crate::CliError::Message(format!(
            "unknown retention operation {other:?}"
        ))),
    }
}

fn parse_scope(text: &str) -> Result<mneme_core::ScopeId, crate::CliError> {
    let (class, local) = text
        .split_once(':')
        .ok_or_else(|| crate::CliError::Message("scope must be class:local".to_owned()))?;
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| crate::CliError::Message(format!("unknown scope class {class}")))?;
    mneme_core::ScopeId::new(class, local)
        .map_err(|message| crate::CliError::Message(message.to_owned()))
}

fn parse_selector(
    operation: mneme_retention::OperationKind,
    source: Option<String>,
    assertion: Option<String>,
    digest: Option<String>,
) -> Result<mneme_retention::Selector, crate::CliError> {
    match operation {
        mneme_retention::OperationKind::ValidTimeExpiry => Ok(
            mneme_retention::Selector::Assertion(parse_record(assertion.as_deref().ok_or_else(
                || crate::CliError::Message("expiry requires --assertion".to_owned()),
            )?)?),
        ),
        mneme_retention::OperationKind::AssertionRetraction => {
            if let Some(assertion) = assertion {
                Ok(mneme_retention::Selector::Assertion(parse_record(
                    &assertion,
                )?))
            } else if let Some(source) = source {
                Ok(mneme_retention::Selector::SourceSupport(parse_record(
                    &source,
                )?))
            } else {
                Err(crate::CliError::Message(
                    "retraction requires --assertion or --source".to_owned(),
                ))
            }
        }
        mneme_retention::OperationKind::SourcePruning | mneme_retention::OperationKind::Forget => {
            if let Some(source) = source {
                Ok(mneme_retention::Selector::Source(parse_record(&source)?))
            } else if let Some(digest) = digest {
                Ok(mneme_retention::Selector::Content(parse_content_digest(
                    &digest,
                )?))
            } else {
                Err(crate::CliError::Message(
                    "source operation requires --source or --digest".to_owned(),
                ))
            }
        }
    }
}

fn parse_content_digest(text: &str) -> Result<mneme_core::ContentDigest, crate::CliError> {
    let bytes = decode_hex(text)?;
    let bytes: [u8; 32] = bytes
        .try_into()
        .map_err(|_| crate::CliError::Message("content digest must be 32 bytes".to_owned()))?;
    mneme_core::ContentDigest::from_parts(
        mneme_core::HashAlgorithm::Sha256,
        mneme_core::EncodingProfile::RawBytesV1,
        mneme_core::ValueBoundary::SourceBytes,
        bytes,
    )
    .map_err(|message| crate::CliError::Message(message.to_owned()))
}

fn decode_hex(text: &str) -> Result<Vec<u8>, crate::CliError> {
    if !text.len().is_multiple_of(2) {
        return Err(crate::CliError::Message(
            "hexadecimal input must contain an even number of digits".to_owned(),
        ));
    }
    text.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let high = hex_nibble(pair[0])?;
            let low = hex_nibble(pair[1])?;
            Ok(high << 4 | low)
        })
        .collect()
}

fn hex_nibble(byte: u8) -> Result<u8, crate::CliError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(crate::CliError::Message(
            "hexadecimal input contains a non-hexadecimal character".to_owned(),
        )),
    }
}

fn plan_json(plan: &mneme_retention::RetentionPlan) -> serde_json::Value {
    serde_json::json!({
        "operationId": plan.operation_id,
        "operationKind": plan.commit.operation_kind,
        "policyVersion": plan.request.policy.version,
        "baseRevision": plan.request.base_revision.to_hex(),
        "generation": plan.generation,
        "sourceTargets": plan.source_targets.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "retractedAssertions": plan.retracted_assertions.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "expiredAssertions": plan.expired_assertions.iter().map(|(id, at)| serde_json::json!({
            "assertion": id.to_hex(),
            "effective": at.to_rfc3339(),
        })).collect::<Vec<_>>(),
        "revisedAssertions": plan.revised_assertions.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "survivingAssertions": plan.surviving_assertions.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "withdrawnEvidence": plan.withdrawn_evidence.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "suppressed": plan.suppressed.iter().map(|suppression| serde_json::json!({
            "record": suppression.target.to_hex(),
            "revision": suppression.revision.map(|revision| revision.to_hex()),
            "kind": suppression.kind.symbol(),
            "mode": suppression.mode.as_str(),
            "contentMatch": suppression.content_digest.is_some(),
        })).collect::<Vec<_>>(),
        "invalidatedDerivations": plan.invalidated_derivations.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "locations": plan.locations.iter().map(|location| serde_json::json!({
            "id": location.location_id,
            "kind": location.location_kind,
            "locator": location.locator,
        })).collect::<Vec<_>>(),
        "retainedMetadata": plan.retained_metadata,
        "limitations": plan.limitations,
        "warnings": plan.warnings,
    })
}

fn result_json(result: &mneme_retention::RetentionResult) -> serde_json::Value {
    serde_json::json!({
        "operationId": result.operation_id,
        "operationKind": result.operation_kind,
        "state": result.state.as_str(),
        "generation": result.generation,
        "logicalWithdrawal": result.logical_withdrawal,
        "physicalCleanupComplete": result.physical_cleanup_complete,
        "cleanup": {
            "purged": result.cleanup.purged,
            "absent": result.cleanup.absent,
            "retainedShared": result.cleanup.retained_shared,
            "unavailable": result.cleanup.unavailable,
            "failed": result.cleanup.failed,
            "pending": result.cleanup.pending,
        },
        "locations": result.locations.iter().map(location_json).collect::<Vec<_>>(),
        "limitations": result.limitations,
        "retainedMetadata": result.retained_metadata,
    })
}

fn location_json(location: &mneme_store::RetentionLocationStateRecord) -> serde_json::Value {
    serde_json::json!({
        "id": location.location_id,
        "kind": location.location_kind,
        "locator": location.locator,
        "state": location.state.as_str(),
        "attempts": location.attempts,
        "verified": location.verified,
        "detail": location.detail_code,
    })
}

fn audit_json(audit: &mneme_retention::RetentionAudit) -> serde_json::Value {
    serde_json::json!({
        "operationId": audit.operation_id,
        "operationKind": audit.operation_kind,
        "policyVersion": audit.policy_version,
        "generation": audit.generation,
        "state": audit.state.as_str(),
        "selectorKinds": audit.selector_kinds,
        "suppressedRecords": audit.suppressed_records,
        "retainedMetadata": audit.retained_metadata,
    })
}

fn open(root: &std::path::Path) -> Result<mneme_store::Workspace, crate::CliError> {
    mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(store_error)
}

fn parse_record(text: &str) -> Result<mneme_core::RecordId, crate::CliError> {
    mneme_core::RecordId::from_hex(text)
        .map_err(|message| crate::CliError::Message(message.to_owned()))
}

#[derive(Clone, Copy)]
struct BeliefFilter {
    include_hypothetical: bool,
    include_disputed: bool,
}

fn belief_view(
    scope: &str,
    at: &str,
    filter: BeliefFilter,
) -> Result<mneme_memory::BeliefView, crate::CliError> {
    let (class, local) = scope
        .split_once(':')
        .ok_or_else(|| crate::CliError::Message("scope must be class:local".to_owned()))?;
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| crate::CliError::Message(format!("unknown scope class {class}")))?;
    let scope = mneme_core::ScopeId::new(class, local)
        .map_err(|message| crate::CliError::Message(message.to_owned()))?;
    let at = mneme_core::Timestamp::parse(at)
        .map_err(|message| crate::CliError::Message(message.to_owned()))?;
    Ok(mneme_memory::BeliefView {
        scope,
        at,
        include_hypothetical: filter.include_hypothetical,
        include_disputed: filter.include_disputed,
    })
}

fn view_revision(memory: &mneme_memory::Memory<'_>) -> Result<String, crate::CliError> {
    Ok(memory.view().map_err(memory_error)?.revision().to_hex())
}

fn assertion_json(assertion: &mneme_memory::AssertionView) -> serde_json::Value {
    serde_json::json!({
        "recordId": assertion.record.record_id.to_hex(),
        "revisionId": assertion.record.revision_id.to_hex(),
        "subject": assertion.subject.to_hex(),
        "predicate": assertion.predicate,
        "value": mneme_core::encode_value(&assertion.value),
        "stance": match assertion.stance {
            mneme_memory::Stance::Affirm => "affirm",
            mneme_memory::Stance::Deny => "deny",
            mneme_memory::Stance::Hypothesis => "hypothesis",
        },
        "lifecycle": assertion.lifecycle.symbol(),
        "origin": assertion.origin.symbol(),
        "assertedBy": assertion.asserted_by,
        "scope": assertion.record.scope.to_string(),
        "validTime": valid_time_json(assertion.valid_time),
        "decision": assertion.decision.map(|decision| decision.to_hex()),
        "evidence": assertion.evidence.iter().map(|evidence| evidence.to_hex()).collect::<Vec<_>>(),
        "supersededBy": assertion.superseded_by.map(|record| record.to_hex()),
    })
}

fn valid_time_json(valid_time: mneme_core::ValidTime) -> serde_json::Value {
    match valid_time {
        mneme_core::ValidTime::Unknown => serde_json::json!({"kind": "unknown"}),
        mneme_core::ValidTime::Bounded { start, end } => serde_json::json!({
            "kind": "bounded",
            "start": start.map(|start| start.to_rfc3339()),
            "end": end.map(|end| end.to_rfc3339()),
        }),
    }
}

fn evidence_json(evidence: &mneme_memory::EvidenceExplanation) -> serde_json::Value {
    serde_json::json!({
        "recordId": evidence.evidence.to_hex(),
        "source": evidence.source.to_hex(),
        "sourceRevision": evidence.source_revision.to_hex(),
        "availability": evidence.availability.name(),
        "spanStart": evidence.span_start,
        "spanEnd": evidence.span_end,
        "excerptBase64": evidence.excerpt.as_ref().map(|excerpt| mneme_core::base64::encode(&excerpt.bytes)),
        "excerptTruncated": evidence.excerpt.as_ref().map(|excerpt| excerpt.truncated),
        "roots": evidence.ancestry_roots.iter().map(|(source, revision)| serde_json::json!({
            "source": source.to_hex(),
            "revision": revision.to_hex(),
        })).collect::<Vec<_>>(),
    })
}

fn corroboration_json(corroboration: &mneme_memory::Corroboration) -> serde_json::Value {
    serde_json::json!({
        "independentSupports": corroboration.independent_supports,
        "sharedAncestry": corroboration.shared_ancestry,
        "roots": corroboration.roots.iter().map(|(source, revision)| serde_json::json!({
            "source": source.to_hex(),
            "revision": revision.to_hex(),
        })).collect::<Vec<_>>(),
    })
}

fn store_error(error: mneme_store::StoreError) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

fn memory_error(error: mneme_memory::MemoryError) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

fn retention_error(error: mneme_retention::RetentionError) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

fn print(value: &serde_json::Value) -> Result<std::process::ExitCode, crate::CliError> {
    let rendered = serde_json::to_string_pretty(value)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    println!("{rendered}");
    Ok(std::process::ExitCode::SUCCESS)
}
