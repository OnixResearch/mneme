//! Behavioral acceptance suites for the native desktop application model.
//!
//! Cases create real workspaces, documents, claims, and source evidence. The
//! native render case uses the real pinned Iced/Rats headless surface.

#![allow(clippy::expect_used)]

use std::path::{Path, PathBuf};

use mneme_core::{
    RecordId, Reference, RevisionId, ScopeClass, ScopeId, SourceSpan, Symbol, Timestamp, ValidTime,
    Value,
};
use mneme_desktop::model::{ClaimInspector, Selection, UiError, WorkspaceController};
use mneme_doc::{DocumentPolicy, Documents, ImportRequest, RenderConfig};
use mneme_memory::{
    Memory, MemoryBatch, Origin, Stance, SupportRelation, build_evidence, build_proposed_assertion,
};
use mneme_retention::{OperationKind, Retention, RetentionPolicy, RetentionRequest, Selector};
use mneme_store::{CommitCommand, FixedClock, NoFaults, Workspace, WorkspaceConfig, blob};
use tempfile::TempDir;

use crate::HarnessError;
use crate::fixture::{Case, ResolvedFixture};
use crate::report::SuiteOutcome;
use crate::suites::{finish, load_cases};

fn scope() -> ScopeId {
    ScopeId::new(ScopeClass::Project, "cedar").expect("scope")
}

fn other_scope() -> ScopeId {
    ScopeId::new(ScopeClass::Project, "birch").expect("scope")
}

fn rev(byte: u8) -> RevisionId {
    RevisionId::from_bytes([byte; 16])
}

struct Harness {
    _temp: TempDir,
    root: PathBuf,
    document: RecordId,
    source: RecordId,
    source_revision: RevisionId,
}

impl Harness {
    fn new() -> Result<Self, String> {
        let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
        let root = temp.path().to_path_buf();
        let mut workspace = Workspace::create(
            &root,
            WorkspaceConfig {
                clock: Box::new(FixedClock::new(Timestamp::from_nanos(1_000))),
                faults: Box::new(NoFaults),
            },
        )
        .map_err(|error| error.to_string())?;
        let base = workspace
            .current_revision()
            .map_err(|error| error.to_string())?;
        workspace
            .commit(CommitCommand {
                base,
                actor: "ui-eval".to_owned(),
                scope: scope(),
                idempotency_key: "entity".to_owned(),
                records: vec![mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: mneme_core::fixtures::entity_id(),
                    revision_id: rev(0x0b),
                    predecessor: None,
                    scope: scope(),
                    payload: {
                        let mut payload = mneme_core::fixtures::entity().payload;
                        payload.insert(
                            Symbol::from("properties"),
                            Value::symbol_dictionary([(
                                Symbol::from("owner"),
                                Value::string("alice"),
                            )]),
                        );
                        payload
                    },
                }],
                source_blobs: Vec::new(),
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .map_err(|error| error.to_string())?;
        let source_text = format!(
            "= Cedar Notes\n:entity-id: {}\n\nExact source bytes.\n",
            mneme_core::fixtures::entity_id().to_hex()
        );
        blob::publish_working_file(&root, "docs/notes.adoc", source_text.as_bytes())
            .map_err(|error| error.to_string())?;
        let base = workspace
            .current_revision()
            .map_err(|error| error.to_string())?;
        let imported = Documents::new(&mut workspace)
            .import_working_file(ImportRequest {
                actor: "ui-eval".to_owned(),
                scope: scope(),
                base_revision: base,
                idempotency_key: "document".to_owned(),
                document_id: None,
                path: "docs/notes.adoc".to_owned(),
                title: Some("Cedar Notes".to_owned()),
                policy: DocumentPolicy::default(),
                render_config: RenderConfig::default(),
            })
            .map_err(|error| error.to_string())?;
        let source = Documents::new(&mut workspace)
            .document(imported.document_id)
            .map_err(|error| error.to_string())?
            .source
            .source;
        let source_revision = Documents::new(&mut workspace)
            .document(imported.document_id)
            .map_err(|error| error.to_string())?
            .source
            .revision;
        Ok(Harness {
            _temp: temp,
            root,
            document: imported.document_id,
            source,
            source_revision,
        })
    }

    fn controller(&self) -> Result<WorkspaceController, String> {
        WorkspaceController::open(&self.root, "ui-eval", scope(), self.document)
            .map_err(|error| error.to_string())
    }

    fn add_claim(&self) -> Result<RecordId, String> {
        let mut workspace = Workspace::open(&self.root, WorkspaceConfig::default())
            .map_err(|error| error.to_string())?;
        let source = Documents::new(&mut workspace)
            .document(self.document)
            .map_err(|error| error.to_string())?
            .source;
        let assertion = RecordId::from_bytes([0x41; 16]);
        let evidence = RecordId::from_bytes([0x42; 16]);
        let span = SourceSpan::new(0, 6).map_err(|error| error.to_string())?;
        let assertion_draft = build_proposed_assertion(
            assertion,
            rev(0x41),
            &scope(),
            mneme_core::fixtures::entity_id(),
            "storage-engine",
            Value::string("SQLite"),
            Stance::Affirm,
            Origin::AuthoredStatement,
            "ui-eval",
            ValidTime::since(Timestamp::from_nanos(10)),
            &[Reference::local(evidence, mneme_core::RecordKind::Evidence)],
            None,
            None,
        );
        let evidence_draft = build_evidence(
            evidence,
            rev(0x42),
            &scope(),
            assertion,
            source.source,
            source.revision,
            Some(span),
            None,
            SupportRelation::Supports,
            Origin::AuthoredStatement,
            &[],
        );
        Memory::new(&mut workspace)
            .commit(MemoryBatch {
                actor: "ui-eval".to_owned(),
                scope: scope(),
                idempotency_key: "claim".to_owned(),
                records: vec![assertion_draft, evidence_draft],
                source_blobs: Vec::new(),
                publications: Vec::new(),
            })
            .map_err(|error| error.to_string())?;
        Ok(assertion)
    }

    fn add_entity(&self) -> Result<(), String> {
        let mut workspace = Workspace::open(&self.root, WorkspaceConfig::default())
            .map_err(|error| error.to_string())?;
        let base = workspace
            .current_revision()
            .map_err(|error| error.to_string())?;
        workspace
            .commit(CommitCommand {
                base,
                actor: "ui-eval".to_owned(),
                scope: scope(),
                idempotency_key: "external-entity".to_owned(),
                records: vec![mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: RecordId::from_bytes([0x51; 16]),
                    revision_id: rev(0x51),
                    predecessor: None,
                    scope: scope(),
                    payload: mneme_core::fixtures::entity().payload,
                }],
                source_blobs: Vec::new(),
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .map_err(|error| error.to_string())?;
        Ok(())
    }
}

fn run(root: &Path, case: &Case) -> Result<(), String> {
    let _ = root;
    match case.expect.as_str() {
        "snapshot-metadata-and-projection" => {
            let harness = Harness::new()?;
            let controller = harness.controller()?;
            let state = controller.state();
            if state.scope != scope() {
                return Err("controller scope differs from the requested scope".to_owned());
            }
            if state.schema_version != mneme_core::envelope::PRODUCTION_SCHEMA_VERSION {
                return Err("schema version is not the production version".to_owned());
            }
            let metadata = controller
                .view_metadata()
                .map_err(|error| error.to_string())?;
            if metadata.revision != state.revision || metadata.generation != state.generation {
                return Err("shared view metadata differs from document state".to_owned());
            }
            let projection = controller.projection().map_err(|error| error.to_string())?;
            if projection.entities.is_empty() {
                return Err("snapshot projection has no entity rows".to_owned());
            }
            Ok(())
        }
        "cross-scope-read-denied" => {
            let harness = Harness::new()?;
            let Err(error) = WorkspaceController::open(
                &harness.root,
                "ui-eval",
                other_scope(),
                harness.document,
            ) else {
                return Err("cross-scope controller open unexpectedly succeeded".to_owned());
            };
            if !matches!(error, UiError::Denied) {
                return Err("cross-scope read returned a non-denial error".to_owned());
            }
            Ok(())
        }
        "draft-save-and-reopen" => {
            let harness = Harness::new()?;
            let mut controller = harness.controller()?;
            controller
                .set_draft(
                    "= Cedar Notes\n:entity-id: 01010101010101010101010101010101\n\nChanged.\n",
                )
                .map_err(|error| error.to_string())?;
            controller.save_draft().map_err(|error| error.to_string())?;
            let reopened = harness.controller()?;
            if !reopened.state().source.contains("Changed.") {
                return Err("saved draft was not visible after reopen".to_owned());
            }
            if reopened.state().draft.is_some() {
                return Err("saved draft remained marked unsaved".to_owned());
            }
            Ok(())
        }
        "stale-draft-conflict" => {
            let harness = Harness::new()?;
            let mut controller = harness.controller()?;
            controller
                .set_draft(
                    "= Cedar Notes\n:entity-id: 01010101010101010101010101010101\n\nStale.\n",
                )
                .map_err(|error| error.to_string())?;
            harness.add_entity()?;
            if controller.save_draft().is_ok() {
                return Err("stale draft unexpectedly committed".to_owned());
            }
            if controller.state().draft.is_none() {
                return Err("stale-conflict draft was discarded".to_owned());
            }
            Ok(())
        }
        "property-edit-preserves-source" => {
            let harness = Harness::new()?;
            let mut controller = harness.controller()?;
            let projection = controller.projection().map_err(|error| error.to_string())?;
            let entity = projection
                .entities
                .first()
                .ok_or_else(|| "no entity row".to_owned())?;
            let selection = Selection {
                projection: entity.projection.clone(),
                canonical: entity.canonical,
                revision: projection.revision,
                generation: projection.generation,
            };
            let before = controller.state().source.clone();
            controller
                .edit_property(&selection, "owner", Value::string("bob"))
                .map_err(|error| error.to_string())?;
            if controller.state().source != before {
                return Err("property edit changed document source".to_owned());
            }
            Ok(())
        }
        "claim-inspector-evidence-spans" => {
            let harness = Harness::new()?;
            let assertion = harness.add_claim()?;
            let controller = harness.controller()?;
            let inspector = controller
                .claim_inspector(assertion)
                .map_err(|error| error.to_string())?;
            let ClaimInspector::Available {
                explanation,
                evidence,
                ancestry_roots,
                ..
            } = inspector
            else {
                return Err("claim inspector was unavailable".to_owned());
            };
            if explanation.assertion.lifecycle != mneme_core::Lifecycle::Proposed {
                return Err("claim lifecycle was not proposed".to_owned());
            }
            if evidence.is_empty() || evidence[0].explanation.span_start != Some(0) {
                return Err("exact evidence span was not exposed".to_owned());
            }
            if evidence[0].explanation.source_revision != harness.source_revision {
                return Err("evidence source revision was substituted".to_owned());
            }
            if ancestry_roots.is_empty() {
                return Err("evidence ancestry was not exposed".to_owned());
            }
            Ok(())
        }
        "pruned-source-keeps-claim" => {
            let harness = Harness::new()?;
            let assertion = harness.add_claim()?;
            let controller = harness.controller()?;
            let mut workspace = Workspace::open(&harness.root, WorkspaceConfig::default())
                .map_err(|error| error.to_string())?;
            let base = workspace
                .current_revision()
                .map_err(|error| error.to_string())?;
            Retention::new(&mut workspace)
                .execute(RetentionRequest {
                    actor: "ui-eval".to_owned(),
                    scope: scope(),
                    base_revision: base,
                    idempotency_key: "prune".to_owned(),
                    operation: OperationKind::SourcePruning,
                    selector: Selector::Source(harness.source),
                    effective: None,
                    policy: RetentionPolicy::default(),
                })
                .map_err(|error| error.to_string())?;
            let ClaimInspector::Available { evidence, .. } = controller
                .claim_inspector(assertion)
                .map_err(|error| error.to_string())?
            else {
                return Err("pruned source unexpectedly removed the claim".to_owned());
            };
            if evidence[0].explanation.availability.name() != "pruned" {
                return Err("pruned source state was not reported".to_owned());
            }
            if evidence[0].explanation.excerpt.is_some() {
                return Err("pruned source exposed an excerpt".to_owned());
            }
            Ok(())
        }
        "forget-is-explicit" => {
            let harness = Harness::new()?;
            let assertion = harness.add_claim()?;
            let controller = harness.controller()?;
            let mut workspace = Workspace::open(&harness.root, WorkspaceConfig::default())
                .map_err(|error| error.to_string())?;
            let base = workspace
                .current_revision()
                .map_err(|error| error.to_string())?;
            Retention::new(&mut workspace)
                .execute(RetentionRequest {
                    actor: "ui-eval".to_owned(),
                    scope: scope(),
                    base_revision: base,
                    idempotency_key: "forget".to_owned(),
                    operation: OperationKind::Forget,
                    selector: Selector::Source(harness.source),
                    effective: None,
                    policy: RetentionPolicy::default(),
                })
                .map_err(|error| error.to_string())?;
            let inspector = controller
                .claim_inspector(assertion)
                .map_err(|error| error.to_string())?;
            if !matches!(inspector, ClaimInspector::Unavailable { .. }) {
                return Err("forgotten claim was displayed as available".to_owned());
            }
            Ok(())
        }
        "headless-render-smoke" => {
            let digest = mneme_desktop::headless_render_smoke()?;
            if digest.is_empty() {
                return Err("headless render produced an empty digest".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown UI acceptance case {other}")),
    }
}

fn load_and_run(
    root: &Path,
    fixtures: &[ResolvedFixture],
    suite: &str,
    runner: fn(&Path, &Case) -> Result<(), String>,
) -> Result<SuiteOutcome, HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        for case in load_cases(&fixture.path, suite)? {
            outcomes.push(finish(&case, runner(root, &case)));
        }
    }
    Ok(SuiteOutcome::from_cases(
        suite,
        "workspace-interface",
        outcomes,
    ))
}

pub fn snapshot(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(root, fixtures, "ui/snapshot", run)
}

pub fn edit(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(root, fixtures, "ui/edit", run)
}

pub fn evidence(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(root, fixtures, "ui/evidence", run)
}

pub fn render(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(root, fixtures, "ui/render", run)
}
