//! One consolidation job over a committed workspace.
//!
//! The adapter commits every generated proposal as a *proposed* assertion with
//! pinned evidence. Nothing here accepts an assertion: acceptance stays with
//! the separate acceptance path, and this command only reports the receipt.

/// Build an operator-owned [`mneme_consolidation::model_extractor::ModelExtractor`]
/// together with its interruptible [`mneme_recall::inference::InvocationControl`].
///
/// Shared between `memory consolidate --model-config` and Tier 3 neighborhood-pair
/// relation consolidation so both paths enforce the exact same extraction contract.
pub(crate) fn load_model_extractor(
    config: &std::path::Path,
) -> Result<
    (
        mneme_consolidation::model_extractor::ModelExtractor,
        mneme_recall::inference::InvocationControl,
    ),
    crate::CliError,
> {
    let control = crate::modelconfig::interruptible_control()?;
    let (invocation, invocation_limits) =
        crate::modelconfig::generative(config, crate::modelconfig::GenerativeRole::Extractor)?;
    let extractor =
        mneme_consolidation::model_extractor::ModelExtractor::new(invocation, invocation_limits)
            .map_err(crate::CliError::Message)?;
    Ok((extractor, control))
}

/// Execute one `memory consolidate` command.
pub(crate) fn run(
    root: std::path::PathBuf,
    options: crate::JobOptions,
    limits: &crate::ConsolidationLimits,
) -> Result<std::process::ExitCode, crate::CliError> {
    let crate::JobOptions {
        scope,
        job_key,
        query,
        actor,
        model_config,
        model_progress,
    } = options;
    let scope = crate::parse_scope_id(&scope)?;
    let now = crate::now_timestamp()?;
    let mut workspace = crate::open_workspace(&root)?;
    let mut request = mneme_consolidation::adapter::WorkspaceJob::new(
        scope.clone(),
        mneme_memory::Access::Operator,
        mneme_consolidation::adapter::JobRequest {
            actor: &actor,
            job_id: &job_key,
            idempotency_key: &job_key,
            query: &query,
            at: now,
            recorded_at: now,
        },
    );
    request.limits = limits.limits();
    let receipt = match (model_config, model_progress) {
        (Some(config), Some(progress)) => {
            let (extractor, control) = load_model_extractor(&config)?;
            request.extractor = Some(extractor.extractor_descriptor().clone());
            mneme_consolidation::adapter::consolidate_workspace_with_model(
                &mut workspace,
                &request,
                &extractor,
                &mneme_consolidation::runner::ProgressStore::new(progress),
                &control,
            )
        }
        (None, None) => {
            mneme_consolidation::adapter::consolidate_workspace(&mut workspace, &request)
        }
        _ => {
            return Err(crate::CliError::Message(
                "model configuration and progress ledger must be supplied together".to_owned(),
            ));
        }
    }
    .map_err(|error| crate::CliError::Message(error.detail().to_owned()))?;
    crate::print_json(&receipt_json(&receipt))?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// The reported receipt: identity, revision movement, committed proposals and
/// every reviewed input that produced none.
fn receipt_json(receipt: &mneme_consolidation::adapter::WorkspaceReceipt) -> serde_json::Value {
    serde_json::json!({
        "jobId": receipt.job_id,
        "status": status_name(receipt.status),
        "baseRevision": receipt.base_revision.to_hex(),
        "revision": receipt.revision.to_hex(),
        "replayed": receipt.replayed,
        "accepted": false,
        "generation": generation_json(&receipt.generation),
        "declaredWorkMs": receipt.declared_work_ms,
        "observedElapsedNs": receipt.observed_elapsed_ns,
        "committed": receipt.committed.iter().map(|proposal| serde_json::json!({
            "proposalId": proposal.proposal_id,
            "assertion": proposal.assertion.to_hex(),
            "assertionRevision": proposal.assertion_revision.to_hex(),
            "evidence": proposal.evidence.to_hex(),
            "evidenceRevision": proposal.evidence_revision.to_hex(),
            "lifecycle": "proposed",
        })).collect::<Vec<_>>(),
        "skipped": receipt.skipped.iter().map(|unit| serde_json::json!({
            "record": unit.key.record_id.to_hex(),
            "revision": unit.key.revision_id.to_hex(),
            "reason": unit.reason,
        })).collect::<Vec<_>>(),
    })
}

fn generation_json(generation: &mneme_consolidation::adapter::GenerationMode) -> serde_json::Value {
    match generation {
        mneme_consolidation::adapter::GenerationMode::Deterministic => {
            serde_json::json!({"mode": "deterministic"})
        }
        mneme_consolidation::adapter::GenerationMode::ModelUnavailable { reason } => {
            serde_json::json!({"mode": "model-unavailable", "reason": reason})
        }
        mneme_consolidation::adapter::GenerationMode::Model { attempts } => serde_json::json!({
            "mode": "model",
            "attempts": attempts.iter().map(|attempt| serde_json::json!({
                "input": {"record": attempt.input.record_id.to_hex(), "revision": attempt.input.revision_id.to_hex()},
                "inputDigest": attempt.input_digest,
                "configurationDigest": attempt.configuration_digest,
                "model": {
                    "adapterId": attempt.model.adapter_id, "adapterVersion": attempt.model.adapter_version,
                    "modelId": attempt.model.model_id, "modelRevision": attempt.model.model_revision,
                    "artifactDigest": attempt.model.artifact_digest,
                    "tokenizerId": attempt.model.tokenizer_id, "tokenizerDigest": attempt.model.tokenizer_digest,
                    "promptTemplateDigest": attempt.model.prompt_template_digest,
                    "outputSchemaDigest": attempt.model.output_schema_digest,
                    "settingsDigest": attempt.model.settings_digest,
                },
                "status": attempt.status.map(invocation_status),
                "reportedModel": attempt.reported_model,
                "inputBytes": attempt.input_bytes,
                "elapsedNs": attempt.elapsed_ns,
                "usage": usage_json(&attempt.usage),
                "outputBytes": attempt.output_bytes,
                "observedOutputDigest": attempt.observed_output_digest,
                "reservedOutputBytes": attempt.reserved_output_bytes,
                "reservedWallMs": attempt.reserved_wall_ms,
            })).collect::<Vec<_>>(),
        }),
    }
}

fn invocation_status(status: mneme_recall::inference::InvocationStatus) -> &'static str {
    match status {
        mneme_recall::inference::InvocationStatus::Complete => "complete",
        mneme_recall::inference::InvocationStatus::Timeout => "timeout",
        mneme_recall::inference::InvocationStatus::Cancelled => "cancelled",
        mneme_recall::inference::InvocationStatus::Unavailable => "unavailable",
        mneme_recall::inference::InvocationStatus::Failed => "failed",
        mneme_recall::inference::InvocationStatus::Oversized => "oversized",
        mneme_recall::inference::InvocationStatus::Malformed => "malformed",
    }
}

fn usage_json(usage: &mneme_recall::inference::UsageTelemetry) -> serde_json::Value {
    match usage {
        mneme_recall::inference::UsageTelemetry::Unavailable => {
            serde_json::json!({"status": "unavailable"})
        }
        mneme_recall::inference::UsageTelemetry::Measured(tokens) => serde_json::json!({
            "status": "measured", "promptTokens": tokens.prompt_tokens,
            "completionTokens": tokens.completion_tokens, "totalTokens": tokens.total_tokens,
        }),
    }
}

/// Stable lower-case job status name.
fn status_name(status: mneme_consolidation::JobStatus) -> &'static str {
    match status {
        mneme_consolidation::JobStatus::Running => "running",
        mneme_consolidation::JobStatus::Complete => "complete",
        mneme_consolidation::JobStatus::Partial => "partial",
        mneme_consolidation::JobStatus::Timeout => "timeout",
        mneme_consolidation::JobStatus::Cancelled => "cancelled",
        mneme_consolidation::JobStatus::Failed => "failed",
    }
}
