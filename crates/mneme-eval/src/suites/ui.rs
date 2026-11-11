//! Behavioral acceptance suites for the native desktop application model.
//!
//! Cases create real workspaces, documents, claims, and source evidence. The
//! native render case uses the real pinned Iced/Rats headless surface.

#![allow(unknown_lints, no_unwrap)] // test/fixture code fails by panic, not a production path
#![allow(clippy::expect_used)]

use std::path::{Path, PathBuf};

use mneme_core::{
    RecordId, Reference, RevisionId, ScopeClass, ScopeId, SourceSpan, Symbol, Timestamp, ValidTime,
    Value,
};
use mneme_desktop::model::{ClaimInspector, Selection, UiError, WorkspaceController};
use mneme_doc::{Documents, ImportRequest};
use mneme_memory::{
    Memory, MemoryBatch, Origin, Stance, SupportRelation, build_evidence, build_proposed_assertion,
};
use mneme_retention::{OperationKind, Retention, RetentionRequest, Selector};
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
                policy: mneme_doc::DocumentPolicy {
                    allowed_roots: vec![String::new()],
                    max_depth: 8,
                    max_inputs: 64,
                    max_total_source_bytes: 4 * 1024 * 1024,
                    max_expanded_bytes: 8 * 1024 * 1024,
                    max_time_ms: 1_000,
                },
                render_config: mneme_doc::RenderConfig {
                    version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
                    include_entity_metadata: true,
                    max_output_bytes: 8 * 1024 * 1024,
                    max_time_ms: 1_000,
                },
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
        let mut workspace = Workspace::open(
            &self.root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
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
        let mut workspace = Workspace::open(
            &self.root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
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
            let mut workspace = Workspace::open(
                &harness.root,
                mneme_store::WorkspaceConfig::new(
                    Box::new(mneme_store::SystemClock),
                    Box::new(mneme_store::NoFaults),
                ),
            )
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
                    policy: mneme_retention::RetentionPolicy {
                        version: mneme_retention::POLICY_VERSION.to_owned(),
                        retain_assertion_after_prune: true,
                        block_content_replay: true,
                        retain_withdrawn_evidence_metadata: true,
                    },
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
            let mut workspace = Workspace::open(
                &harness.root,
                mneme_store::WorkspaceConfig::new(
                    Box::new(mneme_store::SystemClock),
                    Box::new(mneme_store::NoFaults),
                ),
            )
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
                    policy: mneme_retention::RetentionPolicy {
                        version: mneme_retention::POLICY_VERSION.to_owned(),
                        retain_assertion_after_prune: true,
                        block_content_replay: true,
                        retain_withdrawn_evidence_metadata: true,
                    },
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
    load_and_run_as(root, fixtures, suite, "workspace-interface", runner)
}

fn load_and_run_as(
    root: &Path,
    fixtures: &[ResolvedFixture],
    suite: &str,
    capability: &str,
    runner: fn(&Path, &Case) -> Result<(), String>,
) -> Result<SuiteOutcome, HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        for case in load_cases(&fixture.path, suite)? {
            outcomes.push(finish(&case, runner(root, &case)));
        }
    }
    Ok(SuiteOutcome::from_cases(suite, capability, outcomes))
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

/// The notes-vault shell model over real workspaces and committed sources.
pub fn notes(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run_as(root, fixtures, "ui/notes", "notes-vault", |_, case| {
        run_notes(case)
    })
}

fn run_notes(case: &Case) -> Result<(), String> {
    use mneme_desktop::notes::{LinkProblem, Vault};
    use mneme_desktop::preview::{self, Block, ListKind, Span};

    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    Workspace::create(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(|error| error.to_string())?;
    let vault = Vault::open(temp.path(), "ui-eval", scope());
    let other = Vault::open(temp.path(), "ui-eval", other_scope());
    match case.id.as_str() {
        "vault-lists-created-notes" => {
            vault
                .create_note("Alpha")
                .map_err(|error| error.to_string())?;
            vault
                .create_note("Beta")
                .map_err(|error| error.to_string())?;
            let listing = vault.notes().map_err(|error| error.to_string())?;
            if listing.total != 2 || listing.notes.len() != 2 {
                return Err(format!("unexpected vault listing {listing:?}"));
            }
            let titles: Vec<&str> = listing
                .notes
                .iter()
                .map(|note| note.title.as_str())
                .collect();
            if titles != ["Alpha", "Beta"] {
                return Err(format!("unexpected order {titles:?}"));
            }
            Ok(())
        }
        "note-creation-refuses-collision" => {
            vault
                .create_note("Alpha")
                .map_err(|error| error.to_string())?;
            if vault.create_note("Alpha").is_ok() {
                return Err("duplicate note creation was accepted".to_owned());
            }
            if vault.create_note("").is_ok() {
                return Err("empty title was accepted".to_owned());
            }
            let listing = vault.notes().map_err(|error| error.to_string())?;
            if listing.total != 1 {
                return Err("refused creation left a committed note".to_owned());
            }
            Ok(())
        }
        "wiki-links-resolve" => {
            let alpha = vault
                .create_note("Alpha")
                .map_err(|error| error.to_string())?;
            let beta = vault
                .create_note("Beta")
                .map_err(|error| error.to_string())?;
            let mut controller = vault.open_note(beta).map_err(|error| error.to_string())?;
            controller
                .set_draft("= Beta\n\nSee [[Alpha]] and [[Unknown note]].\n")
                .map_err(|error| error.to_string())?;
            controller.save_draft().map_err(|error| error.to_string())?;
            let links = vault.links_for(beta).map_err(|error| error.to_string())?;
            let resolved = links
                .outgoing
                .iter()
                .find(|link| link.target == "Alpha")
                .ok_or_else(|| "missing Alpha link".to_owned())?;
            if resolved.resolved != Some(alpha) {
                return Err("Alpha link did not resolve".to_owned());
            }
            let unresolved = links
                .outgoing
                .iter()
                .find(|link| link.target == "Unknown note")
                .ok_or_else(|| "missing unknown link".to_owned())?;
            if unresolved.resolved.is_some() || unresolved.problem != Some(LinkProblem::Unresolved)
            {
                return Err("unresolved link was claimed".to_owned());
            }
            Ok(())
        }
        "backlinks-are-committed-only" => {
            let alpha = vault
                .create_note("Alpha")
                .map_err(|error| error.to_string())?;
            let beta = vault
                .create_note("Beta")
                .map_err(|error| error.to_string())?;
            let gamma = vault
                .create_note("Gamma")
                .map_err(|error| error.to_string())?;
            let mut beta_controller = vault.open_note(beta).map_err(|error| error.to_string())?;
            beta_controller
                .set_draft("= Beta\n\n[[Alpha]]\n")
                .map_err(|error| error.to_string())?;
            beta_controller
                .save_draft()
                .map_err(|error| error.to_string())?;
            let mut gamma_controller = vault.open_note(gamma).map_err(|error| error.to_string())?;
            gamma_controller
                .set_draft("= Gamma\n\n[[Alpha]] unsaved\n")
                .map_err(|error| error.to_string())?;
            let links = vault.links_for(alpha).map_err(|error| error.to_string())?;
            let titles: Vec<&str> = links
                .backlinks
                .iter()
                .map(|note| note.title.as_str())
                .collect();
            if titles != ["Beta"] {
                return Err(format!("unexpected backlinks {titles:?}"));
            }
            Ok(())
        }
        "preview-parses-subset" => {
            let blocks = preview::parse(
                "= Title\n\nIntro\n\n== Section\n\n* one\n. two\n\n----\ncode\n----\n\nNOTE: read\n",
            );
            if !matches!(&blocks[0], Block::Heading { level: 1, .. }) {
                return Err("missing document heading".to_owned());
            }
            if !matches!(&blocks[1], Block::Paragraph(_)) {
                return Err("missing paragraph".to_owned());
            }
            if !matches!(&blocks[2], Block::Heading { level: 2, .. }) {
                return Err("missing section heading".to_owned());
            }
            if !matches!(
                &blocks[3],
                Block::List {
                    kind: ListKind::Bullets,
                    ..
                }
            ) {
                return Err("missing bullet list".to_owned());
            }
            if !matches!(
                &blocks[4],
                Block::List {
                    kind: ListKind::Ordered,
                    ..
                }
            ) {
                return Err("missing ordered list".to_owned());
            }
            if !matches!(&blocks[5], Block::Code { lines, .. } if lines == &["code".to_owned()]) {
                return Err("missing code block".to_owned());
            }
            if !matches!(&blocks[6], Block::Admonition { .. }) {
                return Err("missing admonition".to_owned());
            }
            Ok(())
        }
        "preview-inline-spans" => {
            let spans = preview::parse_inline("a *bold* _soft_ `code` [[Note]]");
            if !spans
                .iter()
                .any(|span| matches!(span, Span::Strong(text) if text == "bold"))
            {
                return Err("missing strong span".to_owned());
            }
            if !spans
                .iter()
                .any(|span| matches!(span, Span::Emphasis(text) if text == "soft"))
            {
                return Err("missing emphasis span".to_owned());
            }
            if !spans
                .iter()
                .any(|span| matches!(span, Span::Code(text) if text == "code"))
            {
                return Err("missing code span".to_owned());
            }
            if !spans.iter().any(
                |span| matches!(span, Span::Link { target, wiki: true, .. } if target == "Note"),
            ) {
                return Err("missing wiki link span".to_owned());
            }
            Ok(())
        }
        "out-of-scope-note-denied" => {
            vault
                .create_note("Alpha")
                .map_err(|error| error.to_string())?;
            let beta = other
                .create_note("Beta")
                .map_err(|error| error.to_string())?;
            if vault.links_for(beta).is_ok() {
                return Err("out-of-scope links were served".to_owned());
            }
            if vault.open_note(beta).is_ok() {
                return Err("out-of-scope document was opened".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown notes acceptance case {other}")),
    }
}

/// The note-management vault model over real workspaces and commits.
pub fn note_management(
    root: &Path,
    fixtures: &[ResolvedFixture],
) -> Result<SuiteOutcome, HarnessError> {
    load_and_run_as(
        root,
        fixtures,
        "ui/note-management",
        "note-management",
        |_, case| run_note_management(case),
    )
}

fn run_note_management(case: &Case) -> Result<(), String> {
    use mneme_desktop::notes::{MatchKind, SEARCH_RESULT_LIMIT, Vault, is_archived_path};

    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    Workspace::create(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(|error| error.to_string())?;
    let vault = Vault::open(temp.path(), "ui-eval", scope());
    let other = Vault::open(temp.path(), "ui-eval", other_scope());
    let save = |document, source: &str| -> Result<(), String> {
        let mut controller = vault
            .open_note(document)
            .map_err(|error| error.to_string())?;
        controller
            .set_draft(source)
            .map_err(|error| error.to_string())?;
        controller.save_draft().map_err(|error| error.to_string())?;
        Ok(())
    };
    match case.id.as_str() {
        "rename-preserves-identity-source" => {
            let alpha = vault
                .create_note("Alpha")
                .map_err(|error| error.to_string())?;
            save(alpha, "= Alpha\n\nkept bytes\n")?;
            let original = vault
                .open_note(alpha)
                .map_err(|error| error.to_string())?
                .state()
                .source
                .clone();
            let change = vault
                .rename_note(alpha, "Renamed", "notes/renamed.adoc")
                .map_err(|error| error.to_string())?;
            if change.document != alpha || change.path != "notes/renamed.adoc" {
                return Err("rename changed identity or path incorrectly".to_owned());
            }
            let controller = vault.open_note(alpha).map_err(|error| error.to_string())?;
            if controller.state().title != "Renamed"
                || controller.state().path != "notes/renamed.adoc"
                || controller.state().source != original
            {
                return Err("rename did not preserve title/path/source invariants".to_owned());
            }
            Ok(())
        }
        "rename-collision-refused" => {
            let alpha = vault
                .create_note("Alpha")
                .map_err(|error| error.to_string())?;
            let beta = vault
                .create_note("Beta")
                .map_err(|error| error.to_string())?;
            if vault.rename_note(beta, "Beta", "alpha.adoc").is_ok() {
                return Err("rename accepted an occupied path".to_owned());
            }
            let alpha_view = vault.open_note(alpha).map_err(|error| error.to_string())?;
            let beta_view = vault.open_note(beta).map_err(|error| error.to_string())?;
            if alpha_view.state().path != "alpha.adoc" || beta_view.state().path != "beta.adoc" {
                return Err("collision refusal changed a note path".to_owned());
            }
            Ok(())
        }
        "archive-restore-reversible" => {
            let alpha = vault
                .create_note("Alpha")
                .map_err(|error| error.to_string())?;
            let source = vault
                .open_note(alpha)
                .map_err(|error| error.to_string())?
                .state()
                .source
                .clone();
            let archived = vault
                .archive_note(alpha)
                .map_err(|error| error.to_string())?;
            if archived.path != "archive/alpha.adoc" || !is_archived_path(&archived.path) {
                return Err("archive path is not under the archive prefix".to_owned());
            }
            let restored = vault
                .restore_note(alpha)
                .map_err(|error| error.to_string())?;
            if restored.path != "alpha.adoc"
                || vault
                    .open_note(alpha)
                    .map_err(|error| error.to_string())?
                    .state()
                    .source
                    != source
            {
                return Err("restore did not return the note to its path/source".to_owned());
            }
            Ok(())
        }
        "archive-collision-refused" => {
            let alpha = vault
                .create_note("Alpha")
                .map_err(|error| error.to_string())?;
            let beta = vault
                .create_note("Beta")
                .map_err(|error| error.to_string())?;
            vault
                .rename_note(beta, "Beta", "archive/alpha.adoc")
                .map_err(|error| error.to_string())?;
            if vault.archive_note(alpha).is_ok() {
                return Err("archive overwrote an occupied destination".to_owned());
            }
            let beta_view = vault.open_note(beta).map_err(|error| error.to_string())?;
            if beta_view.state().path != "archive/alpha.adoc" {
                return Err("archive collision changed the existing note".to_owned());
            }
            Ok(())
        }
        "search-title-path-source" => {
            let alpha = vault
                .create_note("Alpha")
                .map_err(|error| error.to_string())?;
            save(alpha, "= Alpha\n\nthe quick brown fox\n")?;
            let title = vault
                .search_notes("alpha", SEARCH_RESULT_LIMIT)
                .map_err(|error| error.to_string())?;
            if title.hits.first().map(|hit| hit.kind) != Some(MatchKind::Title) {
                return Err("title search did not rank a title hit".to_owned());
            }
            let path = vault
                .search_notes("alpha.adoc", SEARCH_RESULT_LIMIT)
                .map_err(|error| error.to_string())?;
            if path.hits.first().map(|hit| hit.kind) != Some(MatchKind::Path) {
                return Err("path search did not report a path hit".to_owned());
            }
            let source = vault
                .search_notes("quick brown", SEARCH_RESULT_LIMIT)
                .map_err(|error| error.to_string())?;
            let hit = source
                .hits
                .first()
                .ok_or_else(|| "source search returned no hit".to_owned())?;
            if hit.kind != MatchKind::Source
                || !hit
                    .snippet
                    .as_deref()
                    .is_some_and(|snippet| snippet.contains("quick brown"))
            {
                return Err("source search did not return a matching snippet".to_owned());
            }
            Ok(())
        }
        "search-bounds-labeled" => {
            for title in ["Alpha", "Beta"] {
                let document = vault
                    .create_note(title)
                    .map_err(|error| error.to_string())?;
                save(document, &format!("= {title}\n\nquick match\n"))?;
            }
            let limited = vault
                .search_notes("quick", 1)
                .map_err(|error| error.to_string())?;
            if limited.hits.len() != 1 || !limited.truncated || limited.exhaustive {
                return Err("search result bound was not labeled".to_owned());
            }
            let mut huge = format!("= Huge\n\n{}\nquick\n", "x".repeat(600 * 1024));
            huge.truncate(600 * 1024);
            blob::publish_working_file(temp.path(), "huge.adoc", huge.as_bytes())
                .map_err(|error| error.to_string())?;
            let base = Workspace::open(
                temp.path(),
                mneme_store::WorkspaceConfig::new(
                    Box::new(mneme_store::SystemClock),
                    Box::new(mneme_store::NoFaults),
                ),
            )
            .map_err(|error| error.to_string())?
            .current_revision()
            .map_err(|error| error.to_string())?;
            let mut workspace = Workspace::open(
                temp.path(),
                mneme_store::WorkspaceConfig::new(
                    Box::new(mneme_store::SystemClock),
                    Box::new(mneme_store::NoFaults),
                ),
            )
            .map_err(|error| error.to_string())?;
            Documents::new(&mut workspace)
                .import_working_file(ImportRequest {
                    actor: "ui-eval".to_owned(),
                    scope: scope(),
                    base_revision: base,
                    idempotency_key: "huge".to_owned(),
                    document_id: None,
                    path: "huge.adoc".to_owned(),
                    title: Some("Huge".to_owned()),
                    policy: mneme_doc::DocumentPolicy {
                        allowed_roots: vec![String::new()],
                        max_depth: 8,
                        max_inputs: 64,
                        max_total_source_bytes: 4 * 1024 * 1024,
                        max_expanded_bytes: 8 * 1024 * 1024,
                        max_time_ms: 1_000,
                    },
                    render_config: mneme_doc::RenderConfig {
                        version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
                        include_entity_metadata: true,
                        max_output_bytes: 8 * 1024 * 1024,
                        max_time_ms: 1_000,
                    },
                })
                .map_err(|error| error.to_string())?;
            let bounded = vault
                .search_notes("quick", SEARCH_RESULT_LIMIT)
                .map_err(|error| error.to_string())?;
            if bounded.skipped.is_empty() || bounded.exhaustive {
                return Err("oversized source was not reported as skipped".to_owned());
            }
            Ok(())
        }
        "search-scope-isolated" => {
            let cedar = vault
                .create_note("Cedar note")
                .map_err(|error| error.to_string())?;
            save(cedar, "= Cedar note\n\nshared phrase\n")?;
            let birch = other
                .create_note("Birch note")
                .map_err(|error| error.to_string())?;
            {
                let mut controller = other.open_note(birch).map_err(|error| error.to_string())?;
                controller
                    .set_draft("= Birch note\n\nshared phrase\n")
                    .map_err(|error| error.to_string())?;
                controller.save_draft().map_err(|error| error.to_string())?;
            }
            let search = vault
                .search_notes("shared phrase", SEARCH_RESULT_LIMIT)
                .map_err(|error| error.to_string())?;
            if search.hits.len() != 1 || search.hits[0].note.document != cedar {
                return Err("search returned an out-of-scope note".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown note-management acceptance case {other}")),
    }
}

/// The desktop visual system tokens and themed rendering.
pub fn visual(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run_as(
        root,
        fixtures,
        "ui/visual",
        "desktop-visual-system",
        |_, case| run_visual(case),
    )
}

fn run_visual(case: &Case) -> Result<(), String> {
    match case.id.as_str() {
        "theme-tokens" => mneme_desktop::design::token_self_check(),
        "themed-render" => {
            let digests = mneme_desktop::themed_render_smoke()?;
            let parts: Vec<&str> = digests.split(',').collect();
            if parts.len() != 2 || parts.iter().any(|digest| digest.is_empty()) {
                return Err(format!("unexpected themed render digests {digests}"));
            }
            Ok(())
        }
        other => Err(format!("unknown visual acceptance case {other}")),
    }
}

/// Desktop launcher workspace bootstrap and path resolution.
pub fn launcher(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run_as(
        root,
        fixtures,
        "ui/launcher",
        "desktop-launcher",
        |_, case| run_launcher(case),
    )
}

fn run_launcher(case: &Case) -> Result<(), String> {
    use mneme_desktop::notes::{Vault, workspace_path_for};
    use std::path::PathBuf;
    match case.id.as_str() {
        "workspace-path-order" => {
            let explicit = workspace_path_for(
                Some(PathBuf::from("/explicit")),
                Some(PathBuf::from("/xdg")),
                Some(PathBuf::from("/home/user")),
            );
            if explicit.as_path() != std::path::Path::new("/explicit") {
                return Err("explicit workspace did not win".to_owned());
            }
            let xdg = workspace_path_for(
                None,
                Some(PathBuf::from("/xdg")),
                Some(PathBuf::from("/home/user")),
            );
            if xdg.as_path() != std::path::Path::new("/xdg/mneme") {
                return Err("XDG workspace was not used".to_owned());
            }
            let home = workspace_path_for(None, None, Some(PathBuf::from("/home/user")));
            if home.as_path() != std::path::Path::new("/home/user/.local/share/mneme") {
                return Err("home fallback workspace was not used".to_owned());
            }
            Ok(())
        }
        "ensure-creates-workspace" => {
            let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
            let root = temp.path().join("vault");
            let vault =
                Vault::ensure(&root, "ui-eval", scope()).map_err(|error| error.to_string())?;
            vault
                .create_note("First note")
                .map_err(|error| error.to_string())?;
            if !root.join(mneme_store::LEDGER_FILE).exists() {
                return Err("workspace ledger was not created".to_owned());
            }
            if vault.notes().map_err(|error| error.to_string())?.total != 1 {
                return Err("created workspace note is missing".to_owned());
            }
            Ok(())
        }
        "ensure-refuses-non-empty" => {
            let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
            let root = temp.path().join("occupied");
            std::fs::create_dir_all(&root).map_err(|error| error.to_string())?;
            std::fs::write(root.join("unrelated.txt"), b"keep")
                .map_err(|error| error.to_string())?;
            if Vault::ensure(&root, "ui-eval", scope()).is_ok() {
                return Err("non-empty directory was initialized".to_owned());
            }
            if std::fs::read(root.join("unrelated.txt")).map_err(|error| error.to_string())?
                != b"keep"
            {
                return Err("non-empty directory content changed".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown launcher acceptance case {other}")),
    }
}
