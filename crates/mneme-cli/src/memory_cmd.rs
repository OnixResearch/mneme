//! Memory inspection commands: explanations, beliefs, conflicts, and lineage.

use std::process::ExitCode;

use mneme_core::{RecordId, ScopeClass, ScopeId, Timestamp, ValidTime, base64, encode_value};
use mneme_memory::{AssertionView, BeliefView, Corroboration, EvidenceExplanation, Memory, Policy};
use mneme_store::{StoreError, Workspace, WorkspaceConfig};
use serde_json::{Value as Json, json};

use crate::{CliError, MemoryCmd};

/// Execute one memory inspection command.
pub(crate) fn run(command: MemoryCmd) -> Result<ExitCode, CliError> {
    match command {
        MemoryCmd::Explain {
            root,
            assertion,
            max_nodes,
            max_excerpt_bytes,
        } => {
            let mut workspace = open(&root)?;
            let memory = Memory::new(&mut workspace);
            let assertion = parse_record(&assertion)?;
            let explanation = memory
                .explain(
                    assertion,
                    Policy {
                        max_explanation_nodes: max_nodes,
                        max_excerpt_bytes,
                    },
                )
                .map_err(memory_error)?;
            print(&json!({
                "workspaceRevision": explanation.workspace_revision.to_hex(),
                "assertion": assertion_json(&explanation.assertion),
                "decisions": explanation.decisions.iter().map(|decision| json!({
                    "recordId": decision.record.record_id.to_hex(),
                    "kind": decision.decision_kind.name(),
                    "actor": decision.actor,
                    "policy": decision.policy,
                    "outcome": decision.outcome,
                    "rationale": decision.rationale,
                    "inputRevision": decision.input_revision.to_hex(),
                })).collect::<Vec<_>>(),
                "evidence": explanation.evidence.iter().map(evidence_json).collect::<Vec<_>>(),
                "derivations": explanation.derivations.iter().map(|alternative| json!({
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
        MemoryCmd::Beliefs {
            root,
            scope,
            at,
            include_hypothetical,
            include_disputed,
        } => {
            let mut workspace = open(&root)?;
            let view = belief_view(&scope, &at, include_hypothetical, include_disputed)?;
            let memory = Memory::new(&mut workspace);
            let beliefs = memory.beliefs(&view).map_err(memory_error)?;
            print(&json!({
                "revision": view_revision(&memory)?,
                "scope": view.scope.to_string(),
                "at": view.at.to_rfc3339(),
                "beliefs": beliefs.iter().map(assertion_json).collect::<Vec<_>>(),
            }))
        }
        MemoryCmd::Conflicts { root, scope, at } => {
            let mut workspace = open(&root)?;
            let view = belief_view(&scope, &at, false, true)?;
            let memory = Memory::new(&mut workspace);
            let conflicts = memory.conflicts(&view).map_err(memory_error)?;
            print(&json!({
                "conflicts": conflicts.iter().map(|conflict| json!({
                    "subject": conflict.subject.to_hex(),
                    "predicate": conflict.predicate,
                    "assertions": conflict.assertions.iter().map(assertion_json).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            }))
        }
        MemoryCmd::Corroboration { root, assertion } => {
            let mut workspace = open(&root)?;
            let assertion = parse_record(&assertion)?;
            let memory = Memory::new(&mut workspace);
            let corroboration = memory
                .view()
                .map_err(memory_error)?
                .corroboration(assertion)
                .map_err(memory_error)?;
            print(&corroboration_json(&corroboration))
        }
        MemoryCmd::Revisions { root, record } => {
            let mut workspace = open(&root)?;
            let record = parse_record(&record)?;
            let memory = Memory::new(&mut workspace);
            let revisions = memory.revisions(record).map_err(memory_error)?;
            let mut entries = Vec::new();
            for envelope in revisions {
                let entry = match AssertionView::parse(envelope.clone()) {
                    Ok(assertion) => json!({
                        "revisionId": envelope.revision_id.to_hex(),
                        "kind": envelope.kind.symbol(),
                        "lifecycle": assertion.lifecycle.symbol(),
                        "value": encode_value(&assertion.value),
                        "fullDigest": envelope.full_digest().to_hex(),
                    }),
                    Err(_) => json!({
                        "revisionId": envelope.revision_id.to_hex(),
                        "kind": envelope.kind.symbol(),
                        "fullDigest": envelope.full_digest().to_hex(),
                    }),
                };
                entries.push(entry);
            }
            print(&json!(entries))
        }
    }
}

fn open(root: &std::path::Path) -> Result<Workspace, CliError> {
    Workspace::open(root, WorkspaceConfig::default()).map_err(store_error)
}

fn parse_record(text: &str) -> Result<RecordId, CliError> {
    RecordId::from_hex(text).map_err(|message| CliError::Message(message.to_owned()))
}

fn belief_view(
    scope: &str,
    at: &str,
    include_hypothetical: bool,
    include_disputed: bool,
) -> Result<BeliefView, CliError> {
    let (class, local) = scope
        .split_once(':')
        .ok_or_else(|| CliError::Message("scope must be class:local".to_owned()))?;
    let class = ScopeClass::parse(class)
        .ok_or_else(|| CliError::Message(format!("unknown scope class {class}")))?;
    let scope =
        ScopeId::new(class, local).map_err(|message| CliError::Message(message.to_owned()))?;
    let at = Timestamp::parse(at).map_err(|message| CliError::Message(message.to_owned()))?;
    Ok(BeliefView {
        scope,
        at,
        include_hypothetical,
        include_disputed,
    })
}

fn view_revision(memory: &Memory<'_>) -> Result<String, CliError> {
    Ok(memory.view().map_err(memory_error)?.revision().to_hex())
}

fn assertion_json(assertion: &AssertionView) -> Json {
    json!({
        "recordId": assertion.record.record_id.to_hex(),
        "revisionId": assertion.record.revision_id.to_hex(),
        "subject": assertion.subject.to_hex(),
        "predicate": assertion.predicate,
        "value": encode_value(&assertion.value),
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

fn valid_time_json(valid_time: ValidTime) -> Json {
    match valid_time {
        ValidTime::Unknown => json!({"kind": "unknown"}),
        ValidTime::Bounded { start, end } => json!({
            "kind": "bounded",
            "start": start.map(|start| start.to_rfc3339()),
            "end": end.map(|end| end.to_rfc3339()),
        }),
    }
}

fn evidence_json(evidence: &EvidenceExplanation) -> Json {
    json!({
        "recordId": evidence.evidence.to_hex(),
        "source": evidence.source.to_hex(),
        "sourceRevision": evidence.source_revision.to_hex(),
        "availability": evidence.availability.name(),
        "spanStart": evidence.span_start,
        "spanEnd": evidence.span_end,
        "excerptBase64": evidence.excerpt.as_ref().map(|excerpt| base64::encode(&excerpt.bytes)),
        "excerptTruncated": evidence.excerpt.as_ref().map(|excerpt| excerpt.truncated),
        "roots": evidence.ancestry_roots.iter().map(|(source, revision)| json!({
            "source": source.to_hex(),
            "revision": revision.to_hex(),
        })).collect::<Vec<_>>(),
    })
}

fn corroboration_json(corroboration: &Corroboration) -> Json {
    json!({
        "independentSupports": corroboration.independent_supports,
        "sharedAncestry": corroboration.shared_ancestry,
        "roots": corroboration.roots.iter().map(|(source, revision)| json!({
            "source": source.to_hex(),
            "revision": revision.to_hex(),
        })).collect::<Vec<_>>(),
    })
}

fn store_error(error: StoreError) -> CliError {
    CliError::Message(error.to_string())
}

fn memory_error(error: mneme_memory::MemoryError) -> CliError {
    CliError::Message(error.to_string())
}

fn print(value: &Json) -> Result<ExitCode, CliError> {
    let rendered = serde_json::to_string_pretty(value)
        .map_err(|error| CliError::Message(error.to_string()))?;
    println!("{rendered}");
    Ok(ExitCode::SUCCESS)
}
