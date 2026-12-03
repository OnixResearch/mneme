//! Behavioral acceptance suites for the native desktop application model.
//!
//! Every case builds a real workspace, document, claim or shell render and
//! compares the observed result with an expectation authored in its fixture. The
//! render and visual cases render the real three-pane shell headlessly and price
//! each pane's measured ink against the fixture's declared floor, so a pane that
//! silently renders nothing fails instead of producing a blank pass.

use serde::Deserialize;

fn scope_with(class: &str, local: &str) -> Result<mneme_core::ScopeId, String> {
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| format!("fixture scope class {class:?} is unknown"))?;
    mneme_core::ScopeId::new(class, local)
        .map_err(|error| format!("fixture scope {local:?} is invalid: {error}"))
}

pub(super) fn scope() -> Result<mneme_core::ScopeId, String> {
    scope_with("project", "cedar")
}

pub(super) fn other_scope() -> Result<mneme_core::ScopeId, String> {
    scope_with("project", "birch")
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

/// The exact document source the acceptance workspace imports.
const IMPORTED_SOURCE: &str =
    "= Cedar Notes\n:entity-id: 01010101010101010101010101010101\n\nExact source bytes.\n";

pub(crate) fn decode<T: serde::de::DeserializeOwned>(
    case: &crate::cases::Case,
) -> Result<T, String> {
    let value = case
        .value
        .as_ref()
        .ok_or_else(|| format!("fixture case {} is missing value", case.id))?;
    serde_json::from_value(value.clone()).map_err(|error| {
        format!(
            "fixture case {} has an invalid expectation: {error}",
            case.id
        )
    })
}

fn workspace_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    )
}

/// The document policy this suite imports under, stated field by field rather
/// than inherited from another crate's default.
pub(super) fn document_policy() -> mneme_doc::DocumentPolicy {
    mneme_doc::DocumentPolicy {
        allowed_roots: vec![String::new()],
        max_depth: 8,
        max_inputs: 64,
        max_total_source_bytes: 4 * 1024 * 1024,
        max_expanded_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

/// The preview render configuration this suite imports under.
pub(super) fn render_config() -> mneme_doc::RenderConfig {
    mneme_doc::RenderConfig {
        version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
        include_entity_metadata: true,
        max_output_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

/// The retention policy this suite forgets under.
fn retention_policy() -> mneme_retention::Policy {
    mneme_retention::Policy {
        version: mneme_retention::POLICY_VERSION.to_owned(),
        retain_assertion_after_prune: true,
        block_content_replay: true,
        retain_withdrawn_evidence_metadata: true,
    }
}

pub(super) fn open_workspace(root: &std::path::Path) -> Result<mneme_store::Workspace, String> {
    mneme_store::Workspace::open(root, workspace_config()).map_err(|error| error.to_string())
}

/// A private workspace with one bound entity and one imported document.
struct Harness {
    _temp: tempfile::TempDir,
    root: std::path::PathBuf,
    document: mneme_core::RecordId,
    source: mneme_core::RecordId,
    source_revision: mneme_core::RevisionId,
}

impl Harness {
    fn new() -> Result<Self, String> {
        let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
        let root = temp.path().to_path_buf();
        let mut workspace = create_workspace(&root)?;
        let document = import_document(&root, &mut workspace)?;
        let view = mneme_doc::Documents::new(&mut workspace)
            .document(document)
            .map_err(|error| error.to_string())?;
        Ok(Harness {
            _temp: temp,
            root,
            document,
            source: view.source.source,
            source_revision: view.source.revision,
        })
    }

    fn controller(&self) -> Result<mneme_desktop::model::WorkspaceController, String> {
        mneme_desktop::model::WorkspaceController::open(
            &self.root,
            "ui-eval",
            scope()?,
            self.document,
        )
        .map_err(|error| error.to_string())
    }

    fn snapshot(&self) -> Result<mneme_store::Snapshot, String> {
        open_workspace(&self.root)?
            .snapshot()
            .map_err(|error| error.to_string())
    }

    /// The committed source bytes of the document, read from the store.
    fn committed_source(&self) -> Result<Vec<u8>, String> {
        let mut workspace = open_workspace(&self.root)?;
        mneme_doc::Documents::new(&mut workspace)
            .source_bytes(self.document)
            .map_err(|error| error.to_string())
    }

    /// Commit one proposed claim with its exact evidence span.
    fn add_claim(&self) -> Result<mneme_core::RecordId, String> {
        let mut workspace = open_workspace(&self.root)?;
        let assertion = mneme_core::RecordId::from_bytes([0x41; 16]);
        let evidence = mneme_core::RecordId::from_bytes([0x42; 16]);
        let span = mneme_core::SourceSpan::new(0, 6).map_err(|error| error.to_string())?;
        let assertion_draft = mneme_memory::build_proposed_assertion(
            assertion,
            rev(0x41),
            &scope()?,
            mneme_memory::ProposedAssertionOptions {
                subject: mneme_core::fixtures::entity_id(),
                predicate: "storage-engine",
                value: mneme_core::Value::string("SQLite"),
                stance: mneme_memory::Stance::Affirm,
                origin: mneme_memory::Origin::AuthoredStatement,
                asserted_by: "ui-eval",
                valid_time: mneme_core::ValidTime::since(mneme_core::Timestamp::from_nanos(10)),
                evidence: &[mneme_core::Reference::local(
                    evidence,
                    mneme_core::RecordKind::Evidence,
                )],
                extraction: None,
                superseded_by: None,
            },
        );
        let evidence_draft = mneme_memory::build_evidence(
            evidence,
            rev(0x42),
            &scope()?,
            mneme_memory::EvidenceOptions {
                assertion,
                source: self.source,
                source_revision: self.source_revision,
                span: Some(span),
                anchor: None,
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_memory::Origin::AuthoredStatement,
                ancestry: &[],
            },
        );
        mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
            .commit(mneme_memory::Batch {
                actor: "ui-eval".to_owned(),
                scope: scope()?,
                idempotency_key: "claim".to_owned(),
                records: vec![assertion_draft, evidence_draft],
                source_blobs: Vec::new(),
                publications: Vec::new(),
            })
            .map_err(|error| error.to_string())?;
        Ok(assertion)
    }
}

fn create_workspace(root: &std::path::Path) -> Result<mneme_store::Workspace, String> {
    let mut workspace = mneme_store::Workspace::create(
        root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_000),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .map_err(|error| error.to_string())?;
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let mut payload = mneme_core::fixtures::entity().payload;
    payload.insert(
        mneme_core::Symbol::from("properties"),
        mneme_core::Value::symbol_dictionary([(
            mneme_core::Symbol::from("owner"),
            mneme_core::Value::string("alice"),
        )]),
    );
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "ui-eval".to_owned(),
            scope: scope()?,
            idempotency_key: "entity".to_owned(),
            records: vec![mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Entity,
                record_id: mneme_core::fixtures::entity_id(),
                revision_id: rev(0x0b),
                predecessor: None,
                scope: scope()?,
                payload,
            }],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(|error| error.to_string())?;
    Ok(workspace)
}

fn import_document(
    root: &std::path::Path,
    workspace: &mut mneme_store::Workspace,
) -> Result<mneme_core::RecordId, String> {
    mneme_store::payload::publish_working_file(root, "docs/notes.adoc", IMPORTED_SOURCE.as_bytes())
        .map_err(|error| error.to_string())?;
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    mneme_doc::Documents::new(workspace)
        .import_working_file(mneme_doc::ImportRequest {
            actor: "ui-eval".to_owned(),
            scope: scope()?,
            base_revision: base,
            idempotency_key: "document".to_owned(),
            document_id: None,
            path: "docs/notes.adoc".to_owned(),
            title: Some("Cedar Notes".to_owned()),
            policy: document_policy(),
            render_config: render_config(),
        })
        .map(|revision| revision.document_id)
        .map_err(|error| error.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SnapshotExpectation {
    scope_class: String,
    scope_local: String,
    schema_version: u32,
    entity_count: usize,
    entity_label: String,
    properties: std::collections::BTreeMap<String, String>,
    expect_draft_absent: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CrossScopeExpectation {
    scope_class: String,
    scope_local: String,
    error: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DraftSaveExpectation {
    draft_source: String,
    expected_source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StaleDraftExpectation {
    draft_source: String,
    competing_source: String,
    expected_source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PropertyEditExpectation {
    property: String,
    new_value: String,
    expected_original: String,
    expected_source_digest: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ClaimInspectorExpectation {
    evidence_count: usize,
    span_start: u64,
    span_end: u64,
    lifecycle: String,
    availability: String,
    expect_ancestry: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PrunedExpectation {
    evidence_count: usize,
    availability: String,
    expect_excerpt: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ForgetExpectation {
    expect_inspectable: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ShellExpectation {
    regions: Vec<String>,
    min_region_ink: usize,
    expect_distinct_themes: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TokenExpectation {
    themes: Vec<String>,
    min_text_contrast: f32,
    min_muted_contrast: f32,
    expect_disabled_styles: bool,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "snapshot-metadata-and-projection" => snapshot_case(case),
        "cross-scope-read-denied" => cross_scope_case(case),
        "draft-save-and-reopen" => draft_save_case(case),
        "stale-draft-conflict" => stale_draft_case(case),
        "property-edit-preserves-source" => property_edit_case(case),
        "claim-inspector-evidence-spans" => claim_inspector_case(case),
        "pruned-source-keeps-claim" => pruned_claim_case(case),
        "forget-is-explicit" => forget_claim_case(case),
        "shell-render-three-panes" => shell_render_case(case),
        other => Err(format!("unknown UI acceptance case {other}")),
    }
}

fn snapshot_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: SnapshotExpectation = decode(case)?;
    let expected_scope = scope_with(&expectation.scope_class, &expectation.scope_local)?;
    let harness = Harness::new()?;
    let controller = harness.controller()?;
    let state = controller.state();
    if state.scope != expected_scope {
        return Err(format!(
            "the controller opened scope {} instead of {expected_scope}",
            state.scope
        ));
    }
    if state.schema_version != expectation.schema_version {
        return Err(format!(
            "the snapshot schema version is {} instead of {}",
            state.schema_version, expectation.schema_version
        ));
    }
    if expectation.expect_draft_absent && state.draft.is_some() {
        return Err("a freshly opened document reported an unsaved draft".to_owned());
    }
    let snapshot = harness.snapshot()?;
    if state.revision != snapshot.revision || state.generation != snapshot.eligibility_generation {
        return Err("the document state is not the committed workspace revision".to_owned());
    }
    let metadata = controller
        .view_metadata()
        .map_err(|error| error.to_string())?;
    if metadata.revision != snapshot.revision
        || metadata.generation != snapshot.eligibility_generation
    {
        return Err("the shared view metadata is not the committed workspace revision".to_owned());
    }
    let committed: Vec<mneme_core::RecordId> = snapshot
        .records
        .iter()
        .filter(|record| {
            record.scope == expected_scope && record.kind == mneme_core::RecordKind::Entity
        })
        .map(|record| record.record_id)
        .collect();
    check_projection(&controller, &snapshot, &committed, &expectation)
}

/// The projection must be labelled with the committed revision and carry the
/// committed entity, its label and every property value the fixture declares.
fn check_projection(
    controller: &mneme_desktop::model::WorkspaceController,
    snapshot: &mneme_store::Snapshot,
    committed: &[mneme_core::RecordId],
    expectation: &SnapshotExpectation,
) -> Result<(), String> {
    let projection = controller.projection().map_err(|error| error.to_string())?;
    if projection.revision != snapshot.revision
        || projection.generation != snapshot.eligibility_generation
    {
        return Err("the projection is not labelled with the committed revision".to_owned());
    }
    if committed.len() != expectation.entity_count
        || projection.entities.len() != expectation.entity_count
    {
        return Err(format!(
            "the workspace holds {} entities and the projection {} rows, but the fixture declares {}",
            committed.len(),
            projection.entities.len(),
            expectation.entity_count
        ));
    }
    let entity = projection
        .entities
        .first()
        .ok_or_else(|| "the projection has no entity row".to_owned())?;
    if !committed.contains(&entity.canonical) {
        return Err("the projected row is not a committed entity".to_owned());
    }
    if entity.label != expectation.entity_label {
        return Err(format!(
            "the entity label is {:?} instead of {:?}",
            entity.label, expectation.entity_label
        ));
    }
    for (name, value) in &expectation.properties {
        let control = entity
            .editable_properties
            .iter()
            .find(|control| &control.name == name)
            .ok_or_else(|| format!("the projection does not expose property {name}"))?;
        if control.value != mneme_core::Value::string(value.clone()) {
            return Err(format!(
                "property {name} is {:?} instead of {:?}",
                control.value, value
            ));
        }
    }
    Ok(())
}

fn cross_scope_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: CrossScopeExpectation = decode(case)?;
    let expected_scope = scope_with(&expectation.scope_class, &expectation.scope_local)?;
    let harness = Harness::new()?;
    let Err(error) = mneme_desktop::model::WorkspaceController::open(
        &harness.root,
        "ui-eval",
        expected_scope,
        harness.document,
    ) else {
        return Err("a controller opened a document outside its scope".to_owned());
    };
    if expectation.error == "denied" && matches!(error, mneme_desktop::model::UiError::Denied) {
        return Ok(());
    }
    Err(format!(
        "the cross-scope read failed with {error} instead of {:?}",
        expectation.error
    ))
}

fn draft_save_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: DraftSaveExpectation = decode(case)?;
    let harness = Harness::new()?;
    let mut controller = harness.controller()?;
    let before = controller.state().revision;
    controller
        .set_draft(expectation.draft_source.clone())
        .map_err(|error| error.to_string())?;
    let outcome = controller.save_draft().map_err(|error| error.to_string())?;
    if outcome.revision == before {
        return Err("the draft save produced no committed revision".to_owned());
    }
    let reopened = harness.controller()?;
    if reopened.state().source != expectation.expected_source {
        return Err(format!(
            "the reopened document shows {:?} instead of {:?}",
            reopened.state().source,
            expectation.expected_source
        ));
    }
    if reopened.state().draft.is_some() {
        return Err("the saved draft remained marked unsaved".to_owned());
    }
    if harness.committed_source()? != expectation.expected_source.as_bytes() {
        return Err("the committed source is not the saved draft".to_owned());
    }
    Ok(())
}

fn stale_draft_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: StaleDraftExpectation = decode(case)?;
    let harness = Harness::new()?;
    let mut stale = harness.controller()?;
    stale
        .set_draft(expectation.draft_source.clone())
        .map_err(|error| error.to_string())?;
    // A competing save of the same document moves the source this draft pinned.
    let mut competing = harness.controller()?;
    competing
        .set_draft(expectation.competing_source.clone())
        .map_err(|error| error.to_string())?;
    competing
        .save_draft()
        .map_err(|error| format!("the competing save failed: {error}"))?;
    match stale.save_draft() {
        Ok(_) => return Err("a draft behind a changed source was committed".to_owned()),
        Err(mneme_desktop::model::UiError::Conflict(_)) => {}
        Err(error) => {
            return Err(format!(
                "the stale draft failed with {error} instead of a conflict"
            ));
        }
    }
    if stale.state().draft.is_none() {
        return Err("the conflicting draft was discarded".to_owned());
    }
    if harness.committed_source()? != expectation.expected_source.as_bytes() {
        return Err("the rejected save changed the committed source".to_owned());
    }
    Ok(())
}

fn property_edit_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: PropertyEditExpectation = decode(case)?;
    let harness = Harness::new()?;
    let before = harness.committed_source()?;
    let mut controller = harness.controller()?;
    let projection = controller.projection().map_err(|error| error.to_string())?;
    let entity = first_entity(&projection)?;
    let control = property_control(entity, &expectation.property)?;
    check_original_property(control, &expectation)?;
    let selection = edit_selection(&projection, entity);
    let outcome = commit_property_edit(&mut controller, &selection, &expectation)?;
    if outcome.revision == projection.revision {
        return Err("the property edit produced no committed revision".to_owned());
    }
    check_committed_edit(&harness, entity.canonical, &expectation)?;
    let after = harness.committed_source()?;
    check_source_unchanged(&before, &after, &expectation.expected_source_digest)
}

fn first_entity(
    projection: &mneme_desktop::model::views::entities::WorkspaceProjection,
) -> Result<&mneme_desktop::model::views::entities::ProjectedEntity, String> {
    projection
        .entities
        .first()
        .ok_or_else(|| "the projection has no entity row".to_owned())
}

fn property_control<'a>(
    entity: &'a mneme_desktop::model::views::entities::ProjectedEntity,
    name: &str,
) -> Result<&'a mneme_desktop::model::views::entities::PropertyControl, String> {
    entity
        .editable_properties
        .iter()
        .find(|control| control.name == name)
        .ok_or_else(|| format!("the projection does not expose {name}"))
}

fn check_original_property(
    control: &mneme_desktop::model::views::entities::PropertyControl,
    expectation: &PropertyEditExpectation,
) -> Result<(), String> {
    if control.value != mneme_core::Value::string(expectation.expected_original.clone()) {
        return Err(format!(
            "the property starts as {:?} instead of {:?}",
            control.value, expectation.expected_original
        ));
    }
    Ok(())
}

fn edit_selection(
    projection: &mneme_desktop::model::views::entities::WorkspaceProjection,
    entity: &mneme_desktop::model::views::entities::ProjectedEntity,
) -> mneme_desktop::model::views::entities::Selection {
    mneme_desktop::model::views::entities::Selection {
        projection: entity.projection.clone(),
        canonical: entity.canonical,
        revision: projection.revision,
        generation: projection.generation,
    }
}

fn commit_property_edit(
    controller: &mut mneme_desktop::model::WorkspaceController,
    selection: &mneme_desktop::model::views::entities::Selection,
    expectation: &PropertyEditExpectation,
) -> Result<mneme_desktop::model::views::runtime::UiOutcome, String> {
    controller
        .edit_property(
            selection,
            &expectation.property,
            mneme_core::Value::string(expectation.new_value.clone()),
        )
        .map_err(|error| error.to_string())
}

fn check_committed_edit(
    harness: &Harness,
    entity: mneme_core::RecordId,
    expectation: &PropertyEditExpectation,
) -> Result<(), String> {
    let read_back = read_property(harness, entity, &expectation.property)?;
    if read_back != mneme_core::Value::string(expectation.new_value.clone()) {
        return Err(format!(
            "the committed property is {read_back:?} instead of {:?}",
            expectation.new_value
        ));
    }
    Ok(())
}

fn check_source_unchanged(
    before: &[u8],
    after: &[u8],
    expected_digest: &str,
) -> Result<(), String> {
    if after != before {
        return Err("the property edit changed the document source bytes".to_owned());
    }
    let digest = format!(
        "sha256:{}",
        mneme_core::ContentDigest::of_source_bytes_with(after, mneme_core::HashAlgorithm::Sha256)
            .to_hex()
    );
    if digest != expected_digest {
        return Err(format!(
            "the committed source digest is {digest} instead of {expected_digest}"
        ));
    }
    Ok(())
}

/// Read one committed property from the entity record, not from a cached row.
fn read_property(
    harness: &Harness,
    entity: mneme_core::RecordId,
    property: &str,
) -> Result<mneme_core::Value, String> {
    let snapshot = harness.snapshot()?;
    let record = snapshot
        .records
        .iter()
        .find(|record| record.record_id == entity && record.kind == mneme_core::RecordKind::Entity)
        .ok_or_else(|| "the committed entity record is missing".to_owned())?;
    record
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
        .and_then(|properties| properties.get(&mneme_core::Value::symbol(property)))
        .cloned()
        .ok_or_else(|| format!("the committed entity has no property {property}"))
}

struct AvailableClaim {
    explanation: Box<mneme_memory::Explanation>,
    evidence: Vec<mneme_desktop::model::views::audit::ClaimEvidence>,
    ancestry_roots: Vec<(mneme_core::RecordId, mneme_core::RevisionId)>,
}

fn claim_inspector_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ClaimInspectorExpectation = decode(case)?;
    let harness = Harness::new()?;
    let assertion = harness.add_claim()?;
    let controller = harness.controller()?;
    let claim = available_claim_inspector(&controller, assertion)?;
    verify_claim_explanation(&claim.explanation, &expectation, assertion)?;
    verify_inspected_evidence(&claim.evidence, &harness, &expectation)?;
    if expectation.expect_ancestry && claim.ancestry_roots.is_empty() {
        return Err("the evidence ancestry was not exposed".to_owned());
    }
    Ok(())
}

fn available_claim_inspector(
    controller: &mneme_desktop::model::WorkspaceController,
    assertion: mneme_core::RecordId,
) -> Result<AvailableClaim, String> {
    let inspector = controller
        .claim_inspector(assertion)
        .map_err(|error| error.to_string())?;
    let mneme_desktop::model::views::audit::ClaimInspector::Available {
        explanation,
        evidence,
        ancestry_roots,
        ..
    } = inspector
    else {
        return Err("the claim inspector did not expose the claim".to_owned());
    };
    Ok(AvailableClaim {
        explanation,
        evidence,
        ancestry_roots,
    })
}

fn verify_claim_explanation(
    explanation: &mneme_memory::Explanation,
    expectation: &ClaimInspectorExpectation,
    assertion: mneme_core::RecordId,
) -> Result<(), String> {
    if explanation.assertion.record.record_id != assertion {
        return Err("the claim inspector reported a different claim".to_owned());
    }
    let lifecycle = mneme_core::Lifecycle::parse(&expectation.lifecycle)
        .ok_or_else(|| format!("fixture lifecycle {:?} is unknown", expectation.lifecycle))?;
    if explanation.assertion.lifecycle != lifecycle {
        return Err(format!(
            "the claim lifecycle is {} instead of {}",
            explanation.assertion.lifecycle.symbol(),
            lifecycle.symbol()
        ));
    }
    Ok(())
}

fn verify_inspected_evidence(
    evidence: &[mneme_desktop::model::views::audit::ClaimEvidence],
    harness: &Harness,
    expectation: &ClaimInspectorExpectation,
) -> Result<(), String> {
    if evidence.len() != expectation.evidence_count {
        return Err(format!(
            "the claim inspector reported {} evidence items instead of {}",
            evidence.len(),
            expectation.evidence_count
        ));
    }
    let first = evidence
        .first()
        .ok_or_else(|| "the claim inspector reported no evidence".to_owned())?;
    verify_evidence_span(first, expectation)?;
    verify_evidence_provenance(first, harness, expectation)
}

fn verify_evidence_span(
    first: &mneme_desktop::model::views::audit::ClaimEvidence,
    expectation: &ClaimInspectorExpectation,
) -> Result<(), String> {
    if first.explanation.span_start != Some(expectation.span_start)
        || first.explanation.span_end != Some(expectation.span_end)
    {
        return Err(format!(
            "the evidence span is {:?}..{:?} instead of {}..={}",
            first.explanation.span_start,
            first.explanation.span_end,
            expectation.span_start,
            expectation.span_end
        ));
    }
    Ok(())
}

fn verify_evidence_provenance(
    first: &mneme_desktop::model::views::audit::ClaimEvidence,
    harness: &Harness,
    expectation: &ClaimInspectorExpectation,
) -> Result<(), String> {
    if first.explanation.source_revision != harness.source_revision {
        return Err("the evidence pins a different source revision".to_owned());
    }
    if first.explanation.availability.name() != expectation.availability {
        return Err(format!(
            "the evidence source is {} instead of {}",
            first.explanation.availability.name(),
            expectation.availability
        ));
    }
    Ok(())
}

fn pruned_claim_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: PrunedExpectation = decode(case)?;
    let harness = Harness::new()?;
    let assertion = harness.add_claim()?;
    let controller = harness.controller()?;
    retain_source(
        &harness,
        mneme_retention::OperationKind::SourcePruning,
        "prune",
    )?;
    let evidence = pruned_claim_evidence(&controller, assertion)?;
    verify_pruned_evidence(&evidence, &expectation)
}

fn pruned_claim_evidence(
    controller: &mneme_desktop::model::WorkspaceController,
    assertion: mneme_core::RecordId,
) -> Result<Vec<mneme_desktop::model::views::audit::ClaimEvidence>, String> {
    let mneme_desktop::model::views::audit::ClaimInspector::Available { evidence, .. } = controller
        .claim_inspector(assertion)
        .map_err(|error| error.to_string())?
    else {
        return Err("pruning the source removed the claim".to_owned());
    };
    Ok(evidence)
}

fn verify_pruned_evidence(
    evidence: &[mneme_desktop::model::views::audit::ClaimEvidence],
    expectation: &PrunedExpectation,
) -> Result<(), String> {
    if evidence.len() != expectation.evidence_count {
        return Err(format!(
            "the pruned claim reports {} evidence items instead of {}",
            evidence.len(),
            expectation.evidence_count
        ));
    }
    let first = evidence
        .first()
        .ok_or_else(|| "the pruned claim reports no evidence".to_owned())?;
    verify_pruned_availability(first, expectation)?;
    if expectation.expect_excerpt != first.explanation.excerpt.is_some() {
        return Err("the pruned source excerpt state differs from the fixture".to_owned());
    }
    Ok(())
}

fn verify_pruned_availability(
    first: &mneme_desktop::model::views::audit::ClaimEvidence,
    expectation: &PrunedExpectation,
) -> Result<(), String> {
    if first.explanation.availability.name() != expectation.availability {
        return Err(format!(
            "the pruned source reports {} instead of {}",
            first.explanation.availability.name(),
            expectation.availability
        ));
    }
    Ok(())
}

fn forget_claim_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ForgetExpectation = decode(case)?;
    let harness = Harness::new()?;
    let assertion = harness.add_claim()?;
    let controller = harness.controller()?;
    retain_source(&harness, mneme_retention::OperationKind::Forget, "forget")?;
    let inspector = controller
        .claim_inspector(assertion)
        .map_err(|error| error.to_string())?;
    verify_forget_inspectability(&inspector, &expectation)
}

fn verify_forget_inspectability(
    inspector: &mneme_desktop::model::views::audit::ClaimInspector,
    expectation: &ForgetExpectation,
) -> Result<(), String> {
    let is_inspectable = matches!(
        inspector,
        mneme_desktop::model::views::audit::ClaimInspector::Available { .. }
    );
    if is_inspectable != expectation.expect_inspectable {
        return Err(format!(
            "the forgotten claim is inspectable={is_inspectable} but the fixture declares {}",
            expectation.expect_inspectable
        ));
    }
    Ok(())
}

fn retain_source(
    harness: &Harness,
    operation: mneme_retention::OperationKind,
    idempotency_key: &str,
) -> Result<(), String> {
    retain_source_outcome(harness, operation, idempotency_key).map(|_| ())
}

fn retain_source_outcome(
    harness: &Harness,
    operation: mneme_retention::OperationKind,
    idempotency_key: &str,
) -> Result<mneme_retention::Outcome, String> {
    let mut workspace = open_workspace(&harness.root)?;
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    mneme_retention::Engine::new(&mut workspace)
        .execute(mneme_retention::Request {
            actor: "ui-eval".to_owned(),
            scope: scope()?,
            base_revision: base,
            idempotency_key: idempotency_key.to_owned(),
            operation,
            selector: mneme_retention::Selector::Source(harness.source),
            effective: None,
            policy: retention_policy(),
        })
        .map_err(|error| error.to_string())
}

/// The four panes the shell frame places, in render order.
const SHELL_REGION_COUNT: usize = 4;

fn shell_region(name: &str) -> Result<mneme_desktop::design::ShellRegion, String> {
    match name {
        "header" => Ok(mneme_desktop::design::ShellRegion::Header),
        "sidebar" => Ok(mneme_desktop::design::ShellRegion::Sidebar),
        "main" => Ok(mneme_desktop::design::ShellRegion::Main),
        "context" => Ok(mneme_desktop::design::ShellRegion::Context),
        other => Err(format!("fixture names the unknown shell region {other:?}")),
    }
}

fn check_shell(
    shell: &mneme_desktop::design::ShellRender,
    expectation: &ShellExpectation,
) -> Result<(), String> {
    let mut declared = Vec::with_capacity(expectation.regions.len());
    for name in &expectation.regions {
        let region = shell_region(name)?;
        if declared.contains(&region) {
            return Err(format!("the fixture declares the {name} pane twice"));
        }
        for (mode, ink) in [("dark", shell.dark_ink), ("light", shell.light_ink)] {
            let count = ink.get(region);
            if count < expectation.min_region_ink {
                return Err(format!(
                    "the {mode} {} pane holds {count} ink pixels, below the declared floor of {}",
                    region.label(),
                    expectation.min_region_ink
                ));
            }
        }
        declared.push(region);
    }
    if declared.len() != SHELL_REGION_COUNT {
        return Err(format!(
            "the fixture verifies {} panes but the shell places {SHELL_REGION_COUNT}",
            declared.len()
        ));
    }
    if shell.dark_digest.is_empty() || shell.light_digest.is_empty() {
        return Err("the shell rendered an empty content digest".to_owned());
    }
    if expectation.expect_distinct_themes && shell.dark_digest == shell.light_digest {
        return Err("the dark and light shell captures are identical".to_owned());
    }
    Ok(())
}

fn shell_render_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ShellExpectation = decode(case)?;
    let shell = mneme_desktop::shell_render_smoke()?;
    check_shell(&shell, &expectation)
}

fn theme_mode(name: &str) -> Result<mneme_desktop::design::ThemeMode, String> {
    match name {
        "dark" => Ok(mneme_desktop::design::ThemeMode::Dark),
        "light" => Ok(mneme_desktop::design::ThemeMode::Light),
        other => Err(format!("fixture names the unknown theme {other:?}")),
    }
}

fn token_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: TokenExpectation = decode(case)?;
    if expectation.themes.len() != 2 {
        return Err(format!(
            "the fixture declares {} themes but the desktop has dark and light",
            expectation.themes.len()
        ));
    }
    for name in &expectation.themes {
        let mode = theme_mode(name)?;
        let theme = mneme_desktop::design::theme(mode);
        let palette = theme.palette();
        let text = palette.text.relative_contrast(palette.background);
        if text < expectation.min_text_contrast {
            return Err(format!(
                "the {name} primary text contrast is {text}, below the declared floor of {}",
                expectation.min_text_contrast
            ));
        }
        let muted = mneme_desktop::design::muted(&theme).relative_contrast(palette.background);
        if muted < expectation.min_muted_contrast {
            return Err(format!(
                "the {name} muted text contrast is {muted}, below the declared floor of {}",
                expectation.min_muted_contrast
            ));
        }
    }
    if expectation.expect_disabled_styles {
        mneme_desktop::design::token_self_check()?;
    }
    Ok(())
}

fn themed_shell_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ShellExpectation = decode(case)?;
    let shell = mneme_desktop::shell_render_smoke()?;
    check_shell(&shell, &expectation)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LauncherPath {
    explicit: Option<String>,
    xdg_data_home: Option<String>,
    home: Option<String>,
    expected: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LauncherPathExpectation {
    cases: Vec<LauncherPath>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EnsureExpectation {
    root: String,
    title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EnsureRefusalExpectation {
    root: String,
    existing_file: String,
    existing_bytes: String,
}

fn launcher_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "workspace-path-order" | "empty-and-relative-environment-are-unset" => {
            launcher_path_case(case)
        }
        "ensure-creates-workspace" => launcher_ensure_case(case),
        "ensure-refuses-non-empty" => launcher_refusal_case(case),
        other => Err(format!("unknown launcher acceptance case {other}")),
    }
}

fn launcher_path_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: LauncherPathExpectation = decode(case)?;
    if expectation.cases.is_empty() {
        return Err("the fixture declares no workspace path cases".to_owned());
    }
    expectation.cases.iter().try_for_each(check_launcher_path)
}

fn check_launcher_path(declared: &LauncherPath) -> Result<(), String> {
    let resolved = mneme_desktop::notes::creation::workspace_path_for(
        declared.explicit.clone().map(std::path::PathBuf::from),
        declared.xdg_data_home.clone().map(std::path::PathBuf::from),
        declared.home.clone().map(std::path::PathBuf::from),
    );
    if resolved.as_path() != std::path::Path::new(&declared.expected) {
        return Err(format!(
            "the workspace resolved to {} instead of {:?}",
            resolved.display(),
            declared.expected
        ));
    }
    Ok(())
}

fn launcher_ensure_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: EnsureExpectation = decode(case)?;
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let root = temp.path().join(&expectation.root);
    let vault = mneme_desktop::notes::Vault::ensure(&root, "ui-eval", scope()?)
        .map_err(|error| error.to_string())?;
    vault
        .create_note(&expectation.title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    if !root.join(mneme_store::LEDGER_FILE).exists() {
        return Err("the ensured workspace has no ledger".to_owned());
    }
    let listing = vault.notes().map_err(|error| error.to_string())?;
    let listed = listing.notes.first().map(|note| note.title.as_str());
    if listing.total != 1 || listed != Some(expectation.title.as_str()) {
        return Err(format!(
            "the ensured workspace lists {listing:?} instead of one note"
        ));
    }
    Ok(())
}

fn launcher_refusal_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: EnsureRefusalExpectation = decode(case)?;
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let root = temp.path().join(&expectation.root);
    std::fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    let existing = root.join(&expectation.existing_file);
    std::fs::write(&existing, expectation.existing_bytes.as_bytes())
        .map_err(|error| error.to_string())?;
    if mneme_desktop::notes::Vault::ensure(&root, "ui-eval", scope()?).is_ok() {
        return Err("a non-empty directory without a ledger was initialized".to_owned());
    }
    let kept = std::fs::read(&existing).map_err(|error| error.to_string())?;
    if kept != expectation.existing_bytes.as_bytes() {
        return Err("the refused directory lost its existing content".to_owned());
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct VaultListingExpectation {
    titles: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreationExpectation {
    title: String,
    rejected_titles: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LinksExpectation {
    alpha_title: String,
    beta_title: String,
    beta_source: String,
    resolved_target: String,
    unresolved_target: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BacklinksExpectation {
    alpha_title: String,
    beta_title: String,
    gamma_title: String,
    beta_source: String,
    gamma_draft: String,
    expected_backlinks: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PreviewBlocksExpectation {
    source: String,
    blocks: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PreviewInlineExpectation {
    source: String,
    strong: String,
    emphasis: String,
    code: String,
    link_target: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NoteScopeExpectation {
    in_scope_title: String,
    out_of_scope_title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SearchOperatorExpectation {
    query: String,
    expected_titles: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SearchPageExpectation {
    notes: usize,
    matching_lines: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SearchReplaceExpectation {
    first_title: String,
    second_title: String,
    find: String,
    replacement: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SearchDraftRefusalExpectation {
    title: String,
    find: String,
    replacement: String,
}

pub(super) fn fresh_vault() -> Result<
    (
        tempfile::TempDir,
        std::path::PathBuf,
        mneme_desktop::notes::Vault,
    ),
    String,
> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let root = temp.path().to_path_buf();
    mneme_store::Workspace::create(&root, workspace_config()).map_err(|error| error.to_string())?;
    let vault = mneme_desktop::notes::Vault::open(&root, "ui-eval", scope()?);
    Ok((temp, root, vault))
}

fn notes_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "vault-lists-created-notes" => vault_listing(case),
        "note-creation-refuses-collision" => note_creation(case),
        "wiki-links-resolve" => wiki_links(case),
        "backlinks-are-committed-only" => committed_backlinks(case),
        "preview-parses-subset" => preview_blocks(case),
        "preview-inline-spans" => preview_inline(case),
        "out-of-scope-note-denied" => out_of_scope_note(case),
        other => Err(format!("unknown notes acceptance case {other}")),
    }
}

fn vault_listing(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: VaultListingExpectation = decode(case)?;
    let (_temp, _root, vault) = fresh_vault()?;
    for title in &expectation.titles {
        vault
            .create_note(title, mneme_notes::Format::AsciiDoc)
            .map_err(|error| format!("cannot create {title}: {error}"))?;
    }
    let listing = vault.notes().map_err(|error| error.to_string())?;
    if listing.total != expectation.titles.len() {
        return Err(format!(
            "the vault reports {} notes instead of {}",
            listing.total,
            expectation.titles.len()
        ));
    }
    let titles: Vec<&str> = listing
        .notes
        .iter()
        .map(|note| note.title.as_str())
        .collect();
    if titles
        != expectation
            .titles
            .iter()
            .map(String::as_str)
            .collect::<Vec<&str>>()
    {
        return Err(format!(
            "the vault lists {titles:?} instead of {:?}",
            expectation.titles
        ));
    }
    Ok(())
}

fn note_creation(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: CreationExpectation = decode(case)?;
    let (_temp, _root, vault) = fresh_vault()?;
    vault
        .create_note(&expectation.title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| format!("cannot create {}: {error}", expectation.title))?;
    for title in &expectation.rejected_titles {
        if vault
            .create_note(title, mneme_notes::Format::AsciiDoc)
            .is_ok()
        {
            return Err(format!("creating {title:?} a second time was accepted"));
        }
    }
    let listing = vault.notes().map_err(|error| error.to_string())?;
    if listing.total != 1 {
        return Err("a refused creation left a committed note".to_owned());
    }
    Ok(())
}

pub(super) fn save_note(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    source: &str,
) -> Result<(), String> {
    let mut controller = vault
        .open_note(document)
        .map_err(|error| error.to_string())?;
    controller
        .set_draft(source)
        .map_err(|error| error.to_string())?;
    controller.save_draft().map_err(|error| error.to_string())?;
    Ok(())
}

fn wiki_links(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: LinksExpectation = decode(case)?;
    let (_temp, _root, vault) = fresh_vault()?;
    let alpha = vault
        .create_note(&expectation.alpha_title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    let beta = vault
        .create_note(&expectation.beta_title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    save_note(&vault, beta, &expectation.beta_source)?;
    let links = vault.links_for(beta).map_err(|error| error.to_string())?;
    let resolved = links
        .outgoing
        .iter()
        .find(|link| link.target == expectation.resolved_target)
        .ok_or_else(|| format!("the note has no {} link", expectation.resolved_target))?;
    if resolved.resolved != Some(alpha) {
        return Err("the resolvable link did not resolve to the note".to_owned());
    }
    let unresolved = links
        .outgoing
        .iter()
        .find(|link| link.target == expectation.unresolved_target)
        .ok_or_else(|| format!("the note has no {} link", expectation.unresolved_target))?;
    if unresolved.resolved.is_some()
        || unresolved.problem != Some(mneme_notes::linking::LinkProblem::Unresolved)
    {
        return Err("an unknown link target was reported as resolved".to_owned());
    }
    Ok(())
}

fn committed_backlinks(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: BacklinksExpectation = decode(case)?;
    let (_temp, _root, vault) = fresh_vault()?;
    let alpha = vault
        .create_note(&expectation.alpha_title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    let beta = vault
        .create_note(&expectation.beta_title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    let gamma = vault
        .create_note(&expectation.gamma_title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    save_note(&vault, beta, &expectation.beta_source)?;
    let mut gamma_controller = vault.open_note(gamma).map_err(|error| error.to_string())?;
    gamma_controller
        .set_draft(expectation.gamma_draft.clone())
        .map_err(|error| error.to_string())?;
    let links = vault.links_for(alpha).map_err(|error| error.to_string())?;
    let titles: Vec<&str> = links
        .backlinks
        .iter()
        .map(|note| note.title.as_str())
        .collect();
    if titles
        != expectation
            .expected_backlinks
            .iter()
            .map(String::as_str)
            .collect::<Vec<&str>>()
    {
        return Err(format!(
            "the backlinks are {titles:?} instead of {:?}",
            expectation.expected_backlinks
        ));
    }
    if !links.exhaustive && links.skipped.is_empty() {
        return Err("the backlink scan claimed neither a complete cover nor a skip".to_owned());
    }
    Ok(())
}

fn preview_blocks(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: PreviewBlocksExpectation = decode(case)?;
    let blocks = mneme_desktop::preview::parse(&expectation.source);
    if blocks.len() != expectation.blocks.len() {
        return Err(format!(
            "the preview produced {} blocks instead of {}",
            blocks.len(),
            expectation.blocks.len()
        ));
    }
    for (index, declared) in expectation.blocks.iter().enumerate() {
        let block = blocks
            .get(index)
            .ok_or_else(|| format!("the preview has no block {index}"))?;
        if !block_matches(declared, block) {
            return Err(format!(
                "block {index} is {block:?} instead of the declared {declared:?}"
            ));
        }
    }
    Ok(())
}

fn block_matches(declared: &str, block: &mneme_desktop::preview::Block) -> bool {
    match (declared, block) {
        ("paragraph", mneme_desktop::preview::Block::Paragraph(_)) => true,
        (
            "bullets",
            mneme_desktop::preview::Block::List {
                kind: mneme_desktop::preview::ListKind::Bullets,
                ..
            },
        ) => true,
        (
            "ordered",
            mneme_desktop::preview::Block::List {
                kind: mneme_desktop::preview::ListKind::Ordered,
                ..
            },
        ) => true,
        ("quote", mneme_desktop::preview::Block::Quote(_)) => true,
        ("rule", mneme_desktop::preview::Block::Rule) => true,
        ("admonition", mneme_desktop::preview::Block::Admonition { .. }) => true,
        (declared, mneme_desktop::preview::Block::Heading { level, .. }) => {
            declared == format!("heading:{level}")
        }
        (declared, mneme_desktop::preview::Block::Code { lines, .. }) => {
            declared == format!("code:{}", lines.join("\n"))
        }
        _ => false,
    }
}

fn preview_inline(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: PreviewInlineExpectation = decode(case)?;
    let spans = mneme_desktop::preview::parse_inline(&expectation.source);
    if !spans.iter().any(|span| {
        matches!(span, mneme_desktop::preview::Span::Strong(text) if text == &expectation.strong)
    }) {
        return Err(format!("the preview has no strong span {:?}", expectation.strong));
    }
    if !spans.iter().any(|span| {
        matches!(
            span,
            mneme_desktop::preview::Span::Emphasis(text) if text == &expectation.emphasis
        )
    }) {
        return Err(format!(
            "the preview has no emphasis span {:?}",
            expectation.emphasis
        ));
    }
    if !spans.iter().any(|span| {
        matches!(span, mneme_desktop::preview::Span::Code(text) if text == &expectation.code)
    }) {
        return Err(format!("the preview has no code span {:?}", expectation.code));
    }
    if !spans.iter().any(|span| {
        matches!(
            span,
            mneme_desktop::preview::Span::Link { target, wiki: true, .. }
                if target == &expectation.link_target
        )
    }) {
        return Err(format!(
            "the preview has no wiki link to {:?}",
            expectation.link_target
        ));
    }
    Ok(())
}

fn out_of_scope_note(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: NoteScopeExpectation = decode(case)?;
    let (_temp, root, vault) = fresh_vault()?;
    vault
        .create_note(&expectation.in_scope_title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    let other = mneme_desktop::notes::Vault::open(&root, "ui-eval", other_scope()?);
    let beta = other
        .create_note(
            &expectation.out_of_scope_title,
            mneme_notes::Format::AsciiDoc,
        )
        .map_err(|error| error.to_string())?;
    if vault.links_for(beta).is_ok() {
        return Err("links for an out-of-scope note were served".to_owned());
    }
    if vault.open_note(beta).is_ok() {
        return Err("an out-of-scope document was opened".to_owned());
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RenameExpectation {
    title: String,
    source: String,
    new_title: String,
    new_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RenameCollisionExpectation {
    alpha_title: String,
    beta_title: String,
    occupied_path: String,
    alpha_path: String,
    beta_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ArchiveExpectation {
    title: String,
    archived_path: String,
    restored_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ArchiveCollisionExpectation {
    alpha_title: String,
    beta_title: String,
    occupied_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SearchFieldsExpectation {
    title: String,
    source: String,
    title_query: String,
    path_query: String,
    source_query: String,
    snippet: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SearchBoundsExpectation {
    titles: Vec<String>,
    query: String,
    limit: usize,
    huge_title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SearchScopeExpectation {
    in_scope_title: String,
    out_of_scope_title: String,
    phrase: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RepeatedSaveExpectation {
    title: String,
    first_source: String,
    second_source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SecondArchiveExpectation {
    title: String,
    archived_path: String,
    restored_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StaleRebaseExpectation {
    title: String,
    rebase_source: String,
    discard_source: String,
    unrelated_titles: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ErasedNoteExpectation {
    title: String,
    unrelated_title: String,
}

fn note_management_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "rename-preserves-identity-source" => rename_preserves(case),
        "rename-collision-refused" => rename_collision(case),
        "archive-restore-reversible" => archive_restore(case),
        "archive-collision-refused" => archive_collision(case),
        "search-title-path-source" => search_fields(case),
        "search-bounds-labeled" => search_bounds(case),
        "search-scope-isolated" => search_scope_isolated(case),
        "save-x-y-x-commits-x" => repeated_save(case),
        "second-archive-moves-the-path" => second_archive(case),
        "stale-draft-rebases-or-discards" => stale_rebase(case),
        "erased-note-stays-erased" => erased_note(case),
        other => Err(format!("unknown note-management acceptance case {other}")),
    }
}

fn rename_preserves(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: RenameExpectation = decode(case)?;
    let (_temp, _root, vault) = fresh_vault()?;
    let alpha = create_ascii_fixture(&vault, &expectation.title)?;
    save_note(&vault, alpha, &expectation.source)?;
    let original = original_note_source(&vault, alpha)?;
    let change = vault
        .rename_note(
            alpha,
            mneme_desktop::notes::creation::RenameRequest {
                title: &expectation.new_title,
                path: &expectation.new_path,
            },
        )
        .map_err(|error| error.to_string())?;
    verify_rename_receipt(&change, alpha, &expectation)?;
    verify_renamed_note(&vault, alpha, &expectation, &original)
}

fn create_ascii_fixture(
    vault: &mneme_desktop::notes::Vault,
    title: &str,
) -> Result<mneme_core::RecordId, String> {
    vault
        .create_note(title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())
}

fn original_note_source(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
) -> Result<String, String> {
    Ok(vault
        .open_note(document)
        .map_err(|error| error.to_string())?
        .state()
        .source
        .clone())
}

fn verify_rename_receipt(
    change: &mneme_desktop::notes::creation::NoteChange,
    alpha: mneme_core::RecordId,
    expectation: &RenameExpectation,
) -> Result<(), String> {
    let is_expected = change.document == alpha
        && change.title == expectation.new_title
        && change.path == expectation.new_path;
    if !is_expected {
        return Err("the rename changed identity, title or path incorrectly".to_owned());
    }
    Ok(())
}

fn verify_renamed_note(
    vault: &mneme_desktop::notes::Vault,
    alpha: mneme_core::RecordId,
    expectation: &RenameExpectation,
    original: &str,
) -> Result<(), String> {
    let controller = vault.open_note(alpha).map_err(|error| error.to_string())?;
    let state = controller.state();
    let is_preserved = state.title == expectation.new_title
        && state.path == expectation.new_path
        && state.source == original;
    if !is_preserved {
        return Err("the rename did not preserve title, path and source".to_owned());
    }
    Ok(())
}

fn rename_collision(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: RenameCollisionExpectation = decode(case)?;
    let (_temp, _root, vault) = fresh_vault()?;
    let alpha = create_ascii_fixture(&vault, &expectation.alpha_title)?;
    let beta = create_ascii_fixture(&vault, &expectation.beta_title)?;
    if vault
        .rename_note(
            beta,
            mneme_desktop::notes::creation::RenameRequest {
                title: &expectation.beta_title,
                path: &expectation.occupied_path,
            },
        )
        .is_ok()
    {
        return Err("the rename accepted an occupied path".to_owned());
    }
    verify_collision_paths(&vault, alpha, beta, &expectation)
}

fn verify_collision_paths(
    vault: &mneme_desktop::notes::Vault,
    alpha: mneme_core::RecordId,
    beta: mneme_core::RecordId,
    expectation: &RenameCollisionExpectation,
) -> Result<(), String> {
    let alpha_view = vault.open_note(alpha).map_err(|error| error.to_string())?;
    let beta_view = vault.open_note(beta).map_err(|error| error.to_string())?;
    if alpha_view.state().path != expectation.alpha_path {
        return Err(format!(
            "the refused rename moved the occupied note to {:?} instead of {:?}",
            alpha_view.state().path,
            expectation.alpha_path
        ));
    }
    if beta_view.state().path != expectation.beta_path {
        return Err(format!(
            "the refused rename moved the renamed note to {:?} instead of {:?}",
            beta_view.state().path,
            expectation.beta_path
        ));
    }
    Ok(())
}

fn archive_restore(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ArchiveExpectation = decode(case)?;
    let (_temp, _root, vault) = fresh_vault()?;
    let alpha = vault
        .create_note(&expectation.title, mneme_notes::Format::AsciiDoc)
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
    if archived.path != expectation.archived_path
        || !mneme_notes::linking::is_archived_path(&archived.path)
    {
        return Err(format!(
            "the archive path is {:?} instead of {:?}",
            archived.path, expectation.archived_path
        ));
    }
    let restored = vault
        .restore_note(alpha)
        .map_err(|error| error.to_string())?;
    if restored.path != expectation.restored_path {
        return Err(format!(
            "the restore path is {:?} instead of {:?}",
            restored.path, expectation.restored_path
        ));
    }
    let reopened = vault.open_note(alpha).map_err(|error| error.to_string())?;
    if reopened.state().source != source {
        return Err("the restore changed the note source".to_owned());
    }
    Ok(())
}

fn archive_collision(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ArchiveCollisionExpectation = decode(case)?;
    let (_temp, _root, vault) = fresh_vault()?;
    let alpha = create_ascii_fixture(&vault, &expectation.alpha_title)?;
    let beta = create_ascii_fixture(&vault, &expectation.beta_title)?;
    vault
        .rename_note(
            beta,
            mneme_desktop::notes::creation::RenameRequest {
                title: &expectation.beta_title,
                path: &expectation.occupied_path,
            },
        )
        .map_err(|error| error.to_string())?;
    verify_archive_refusal(&vault, alpha, beta, &expectation.occupied_path)
}

fn verify_archive_refusal(
    vault: &mneme_desktop::notes::Vault,
    alpha: mneme_core::RecordId,
    beta: mneme_core::RecordId,
    occupied_path: &str,
) -> Result<(), String> {
    if vault.archive_note(alpha).is_ok() {
        return Err("the archive overwrote an occupied destination".to_owned());
    }
    let beta_view = vault.open_note(beta).map_err(|error| error.to_string())?;
    if beta_view.state().path != occupied_path {
        return Err("the refused archive changed the existing note".to_owned());
    }
    Ok(())
}

fn search_fields(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: SearchFieldsExpectation = decode(case)?;
    let (_temp, _root, vault) = fresh_vault()?;
    let alpha = vault
        .create_note(&expectation.title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    save_note(&vault, alpha, &expectation.source)?;
    let title = vault
        .search_notes(
            &expectation.title_query,
            mneme_notes::search::SEARCH_RESULT_LIMIT,
        )
        .map_err(|error| error.to_string())?;
    if title.hits.first().map(|hit| hit.kind) != Some(mneme_notes::search::MatchKind::Title) {
        return Err("the title search did not rank a title hit".to_owned());
    }
    let path = vault
        .search_notes(
            &expectation.path_query,
            mneme_notes::search::SEARCH_RESULT_LIMIT,
        )
        .map_err(|error| error.to_string())?;
    if path.hits.first().map(|hit| hit.kind) != Some(mneme_notes::search::MatchKind::Path) {
        return Err("the path search did not report a path hit".to_owned());
    }
    let source = vault
        .search_notes(
            &expectation.source_query,
            mneme_notes::search::SEARCH_RESULT_LIMIT,
        )
        .map_err(|error| error.to_string())?;
    let hit = source
        .hits
        .first()
        .ok_or_else(|| "the source search returned no hit".to_owned())?;
    if hit.kind != mneme_notes::search::MatchKind::Source
        || !hit
            .lines
            .first()
            .is_some_and(|line| line.text.contains(&expectation.snippet))
    {
        return Err("the source search did not return a matching line".to_owned());
    }
    Ok(())
}

fn search_bounds(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: SearchBoundsExpectation = decode(case)?;
    let (_temp, root, vault) = fresh_vault()?;
    for title in &expectation.titles {
        let document = vault
            .create_note(title, mneme_notes::Format::AsciiDoc)
            .map_err(|error| format!("cannot create {title}: {error}"))?;
        save_note(&vault, document, &format!("= {title}\n\nquick match\n"))?;
    }
    let limited = vault
        .search_notes(&expectation.query, expectation.limit)
        .map_err(|error| error.to_string())?;
    if limited.hits.len() != expectation.limit || !limited.truncated || limited.exhaustive {
        return Err("the search result bound was not labelled".to_owned());
    }
    import_oversized_note(&root, &expectation.huge_title, "quick")?;
    let bounded = vault
        .search_notes(&expectation.query, mneme_notes::search::SEARCH_RESULT_LIMIT)
        .map_err(|error| error.to_string())?;
    if bounded.skipped.is_empty() || bounded.exhaustive {
        return Err("an oversized source was not reported as skipped".to_owned());
    }
    Ok(())
}

/// Import a 600 KiB note, above the index source bound, whose text starts with
/// `head` so the index would find it if the note were parsed.
fn import_oversized_note(root: &std::path::Path, title: &str, head: &str) -> Result<(), String> {
    let mut huge = format!("= {title}\n\n{head}\n{}\n", "x".repeat(600 * 1024));
    huge.truncate(600 * 1024);
    let path = format!("{title}.adoc");
    mneme_store::payload::publish_working_file(root, &path, huge.as_bytes())
        .map_err(|error| error.to_string())?;
    let mut workspace = open_workspace(root)?;
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    mneme_doc::Documents::new(&mut workspace)
        .import_working_file(mneme_doc::ImportRequest {
            actor: "ui-eval".to_owned(),
            scope: scope()?,
            base_revision: base,
            idempotency_key: "huge".to_owned(),
            document_id: None,
            path,
            title: Some(title.to_owned()),
            policy: document_policy(),
            render_config: render_config(),
        })
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn search_scope_isolated(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: SearchScopeExpectation = decode(case)?;
    let (_temp, root, vault) = fresh_vault()?;
    let cedar = vault
        .create_note(&expectation.in_scope_title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    save_note(
        &vault,
        cedar,
        &format!(
            "= {}\n\n{}\n",
            expectation.in_scope_title, expectation.phrase
        ),
    )?;
    let other = mneme_desktop::notes::Vault::open(&root, "ui-eval", other_scope()?);
    let birch = other
        .create_note(
            &expectation.out_of_scope_title,
            mneme_notes::Format::AsciiDoc,
        )
        .map_err(|error| error.to_string())?;
    save_note(
        &other,
        birch,
        &format!(
            "= {}\n\n{}\n",
            expectation.out_of_scope_title, expectation.phrase
        ),
    )?;
    let search = vault
        .search_notes(
            &expectation.phrase,
            mneme_notes::search::SEARCH_RESULT_LIMIT,
        )
        .map_err(|error| error.to_string())?;
    if search.hits.len() != 1 || search.hits[0].note.document != cedar {
        return Err("the search returned an out-of-scope note".to_owned());
    }
    Ok(())
}

fn repeated_save(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: RepeatedSaveExpectation = decode(case)?;
    let (_temp, _root, vault) = fresh_vault()?;
    let alpha = vault
        .create_note(&expectation.title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    let mut controller = vault.open_note(alpha).map_err(|error| error.to_string())?;
    let sources = [
        expectation.first_source.as_str(),
        expectation.second_source.as_str(),
        expectation.first_source.as_str(),
    ];
    let mut revisions = Vec::with_capacity(sources.len());
    for source in sources {
        controller
            .set_draft(source)
            .map_err(|error| error.to_string())?;
        let outcome = controller.save_draft().map_err(|error| error.to_string())?;
        if revisions.contains(&outcome.revision) {
            return Err(format!(
                "saving {source:?} replayed an earlier command instead of committing"
            ));
        }
        revisions.push(outcome.revision);
    }
    let reopened = vault.open_note(alpha).map_err(|error| error.to_string())?;
    if reopened.state().source != expectation.first_source {
        return Err(format!(
            "the committed source is {:?} instead of the last saved {:?}",
            reopened.state().source,
            expectation.first_source
        ));
    }
    Ok(())
}

fn second_archive(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: SecondArchiveExpectation = decode(case)?;
    let (_temp, _root, vault) = fresh_vault()?;
    let alpha = vault
        .create_note(&expectation.title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    let first = vault
        .archive_note(alpha)
        .map_err(|error| error.to_string())?;
    if first.path != expectation.archived_path {
        return Err("the first archive did not move the note".to_owned());
    }
    let restored = vault
        .restore_note(alpha)
        .map_err(|error| error.to_string())?;
    if restored.path != expectation.restored_path {
        return Err("the restore did not return the note".to_owned());
    }
    let second = vault
        .archive_note(alpha)
        .map_err(|error| error.to_string())?;
    if second.path != expectation.archived_path {
        return Err(format!(
            "the second archive left the note at {:?} instead of {:?}",
            second.path, expectation.archived_path
        ));
    }
    if second.revision == first.revision {
        return Err("the second archive replayed the first archive command".to_owned());
    }
    let reopened = vault.open_note(alpha).map_err(|error| error.to_string())?;
    if reopened.state().path != expectation.archived_path {
        return Err("the committed path is not the second archive destination".to_owned());
    }
    Ok(())
}

fn stale_rebase(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: StaleRebaseExpectation = decode(case)?;
    let (_temp, _root, vault) = fresh_vault()?;
    let alpha = vault
        .create_note(&expectation.title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    let mut controller = vault.open_note(alpha).map_err(|error| error.to_string())?;
    controller
        .set_draft(expectation.rebase_source.clone())
        .map_err(|error| error.to_string())?;
    for title in &expectation.unrelated_titles {
        vault
            .create_note(title, mneme_notes::Format::AsciiDoc)
            .map_err(|error| format!("cannot create {title}: {error}"))?;
    }
    if controller
        .draft_behind()
        .map_err(|error| error.to_string())?
        .is_none()
    {
        return Err("the draft did not notice the unrelated commit".to_owned());
    }
    controller
        .rebase_draft()
        .map_err(|error| error.to_string())?;
    if controller
        .draft_behind()
        .map_err(|error| error.to_string())?
        .is_some()
    {
        return Err("the rebase did not move the draft onto the current revision".to_owned());
    }
    controller.save_draft().map_err(|error| error.to_string())?;
    let reopened = vault.open_note(alpha).map_err(|error| error.to_string())?;
    if reopened.state().source != expectation.rebase_source {
        return Err("the rebased draft was not committed".to_owned());
    }
    let mut discard = vault.open_note(alpha).map_err(|error| error.to_string())?;
    discard
        .set_draft(expectation.discard_source.clone())
        .map_err(|error| error.to_string())?;
    for title in &expectation.unrelated_titles {
        vault
            .create_note(&format!("{title} two"), mneme_notes::Format::AsciiDoc)
            .map_err(|error| format!("cannot create {title} two: {error}"))?;
    }
    if discard
        .draft_behind()
        .map_err(|error| error.to_string())?
        .is_none()
    {
        return Err("the second draft did not notice the unrelated commit".to_owned());
    }
    discard.discard_draft().map_err(|error| error.to_string())?;
    if discard.state().draft.is_some() {
        return Err("the discarded draft remained".to_owned());
    }
    if discard.state().source != expectation.rebase_source {
        return Err("discarding the draft changed the committed source".to_owned());
    }
    Ok(())
}

fn erased_note(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ErasedNoteExpectation = decode(case)?;
    let (_temp, root, vault) = fresh_vault()?;
    let alpha = vault
        .create_note(&expectation.title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    let source = {
        let mut workspace = open_workspace(&root)?;
        mneme_doc::Documents::new(&mut workspace)
            .document(alpha)
            .map_err(|error| error.to_string())?
            .source
            .source
    };
    forget_source(&root, source, "ui-forget-note")?;
    if vault.notes().map_err(|error| error.to_string())?.total != 0 {
        return Err("an erased note remained in the vault listing".to_owned());
    }
    if vault.open_note(alpha).is_ok() {
        return Err("an erased note was opened".to_owned());
    }
    vault
        .create_note(&expectation.unrelated_title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    let listing = vault.notes().map_err(|error| error.to_string())?;
    if listing.total != 1
        || listing.notes.first().map(|note| note.title.as_str())
            != Some(expectation.unrelated_title.as_str())
    {
        return Err("the unrelated commit revived the erased note".to_owned());
    }
    if vault.open_note(alpha).is_ok() {
        return Err("an unrelated commit made the erased note readable".to_owned());
    }
    Ok(())
}

fn forget_source(
    root: &std::path::Path,
    source: mneme_core::RecordId,
    idempotency_key: &str,
) -> Result<(), String> {
    let mut workspace = open_workspace(root)?;
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    mneme_retention::Engine::new(&mut workspace)
        .execute(mneme_retention::Request {
            actor: "ui-eval".to_owned(),
            scope: scope()?,
            base_revision: base,
            idempotency_key: idempotency_key.to_owned(),
            operation: mneme_retention::OperationKind::Forget,
            selector: mneme_retention::Selector::Source(source),
            effective: None,
            policy: retention_policy(),
        })
        .map_err(|error| error.to_string())?;
    Ok(())
}

pub(crate) fn load_and_run(
    fixtures: &[crate::cases::ResolvedFixture],
    suite: &str,
    capability: &str,
    runner: impl Fn(&crate::cases::Case) -> Result<(), String>,
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        let cases = crate::suites::load_cases(&fixture.path, suite)?;
        outcomes.reserve(cases.len());
        for case in cases {
            let result =
                crate::suites::declared_expectation(&case, &case.id).and_then(|()| runner(&case));
            outcomes.push(crate::suites::finish(&case, result));
        }
    }
    Ok(crate::summary::SuiteOutcome::from_cases(
        suite, capability, outcomes,
    ))
}

/// The workspace snapshot and projection over a real workspace.
pub fn snapshot(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(fixtures, "ui/snapshot", "workspace-interface", run_case)
}

/// Draft recovery, stale-draft conflicts, and property editing authority.
pub fn edit(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(fixtures, "ui/edit", "workspace-interface", run_case)
}

/// Claim evidence spans, pruned sources, and explicit erasure.
pub fn evidence(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(fixtures, "ui/evidence", "workspace-interface", run_case)
}

/// The real three-pane shell rendered headlessly, priced per pane.
pub fn render(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(fixtures, "ui/render", "workspace-interface", run_case)
}

/// The notes-vault shell model over real workspaces and committed sources.
pub fn notes(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(fixtures, "ui/notes", "notes-vault", notes_case)
}

/// The note-management vault model over real workspaces and commits.
pub fn note_management(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        fixtures,
        "ui/note-management",
        "note-management",
        note_management_case,
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LargeVaultExpectation {
    hub_title: String,
    linker_prefix: String,
    linkers: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FullSearchExpectation {
    title_prefix: String,
    notes: usize,
    phrase: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct IndexScopeExpectation {
    hub_title: String,
    linker_title: String,
    forgotten_title: String,
    other_scope_title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SkippedBacklinkExpectation {
    hub_title: String,
    linker_title: String,
    oversized_title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CommitRefreshExpectation {
    target_title: String,
    editor_title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ListWindowExpectation {
    rows: usize,
    row_height: f32,
    viewport_height: f32,
    offsets: Vec<f32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NoteOpenRecoveryExpectation {
    title: String,
    orphan_name: String,
}

fn vault_index_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "backlinks-cover-a-large-vault" => large_vault_backlinks(case),
        "search-examines-every-note" => full_search(case),
        "index-applies-scope-and-erasure" => index_scope(case),
        "skipped-source-labels-backlinks" => skipped_backlink_source(case),
        "commit-refreshes-backlinks" => commit_refresh(case),
        "list-window-covers-viewport" => list_window_coverage(case),
        "note-open-skips-repeated-startup-recovery" => note_open_recovery(case),
        other => Err(format!("unknown vault-index acceptance case {other}")),
    }
}

/// The per-revision vault index over real workspaces larger than the old
/// 500-note bounds.
pub fn vault_index(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(fixtures, "ui/vault-index", "vault-index", vault_index_case)
}

fn search_operator_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: SearchOperatorExpectation = decode(case)?;
    let (_temp, _root, vault) = fresh_vault()?;
    search_operator_notes(&vault)?;
    let search = vault
        .search_notes(&expectation.query, mneme_notes::search::SEARCH_RESULT_LIMIT)
        .map_err(|error| format!("query {:?} was refused: {error}", expectation.query))?;
    if !search.exhaustive || !search.skipped.is_empty() {
        return Err(format!(
            "query {:?} was not exhaustive: {:?}",
            expectation.query, search.skipped
        ));
    }
    let mut actual: Vec<String> = search
        .hits
        .iter()
        .map(|hit| hit.note.title.clone())
        .collect();
    actual.sort();
    let mut expected = expectation.expected_titles;
    expected.sort();
    if actual != expected {
        return Err(format!(
            "query {:?} returned {actual:?} instead of {expected:?}",
            expectation.query
        ));
    }
    if case.id == "line-terms-share-one-source-line" {
        let hit = search
            .hits
            .first()
            .ok_or("line: returned no matching note")?;
        if hit
            .lines
            .first()
            .is_none_or(|line| line.line != 3 || !line.text.contains("cedar sprout"))
        {
            return Err(format!(
                "line: did not return the matching source line: {:?}",
                hit.lines
            ));
        }
    }
    if case.id == "regex-matches-with-bounded-engine"
        && search.hits.iter().any(|hit| hit.lines_total == 0)
    {
        return Err("regex matched a note but returned no matching source line".to_owned());
    }
    Ok(())
}

fn search_operator_notes(
    vault: &mneme_desktop::notes::Vault,
) -> Result<Vec<mneme_core::RecordId>, String> {
    search_examples()
        .into_iter()
        .map(|example| seed_search_example(vault, example))
        .collect()
}

struct SearchExample {
    title: &'static str,
    path: Option<&'static str>,
    source: &'static str,
}

const fn search_examples() -> [SearchExample; 3] {
    [
        SearchExample {
            title: "Alpha Garden",
            path: Some("projects/alpha-garden.md"),
            source: "# Alpha Garden\n\nTopic #garden\n\ncedar\nsprout\nred fox\nquick brown fox\n\n- [ ] open item\n- [x] done item\n",
        },
        SearchExample {
            title: "Beta Tasks",
            path: Some("misc/beta-tasks.md"),
            source: "# Beta Tasks\n\nTopic #kitchen\nbirch sprout\nred quick fox\nquick\nfox\n- [x] done item\n",
        },
        SearchExample {
            title: "Private Sprout",
            path: None,
            source: "# Private Sprout\n\ncedar sprout private\n",
        },
    ]
}

fn seed_search_example(
    vault: &mneme_desktop::notes::Vault,
    example: SearchExample,
) -> Result<mneme_core::RecordId, String> {
    let document = create_markdown_fixture(vault, example.title)?;
    save_note(vault, document, example.source)?;
    if let Some(path) = example.path {
        vault
            .rename_note(
                document,
                mneme_desktop::notes::creation::RenameRequest {
                    title: example.title,
                    path,
                },
            )
            .map_err(|error| error.to_string())?;
    }
    Ok(document)
}

fn create_markdown_fixture(
    vault: &mneme_desktop::notes::Vault,
    title: &str,
) -> Result<mneme_core::RecordId, String> {
    vault
        .create_note(title, mneme_notes::Format::Markdown)
        .map_err(|error| error.to_string())
}

fn search_results_page_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: SearchPageExpectation = decode(case)?;
    let (_temp, root, vault) = fresh_vault()?;
    let notes: Vec<(String, String)> = (0..expectation.notes)
        .map(|position| {
            (
                format!("Page Note {position:02}"),
                format!(
                    "= Page Note {position:02}\n\n{}",
                    "needle\n".repeat(expectation.matching_lines)
                ),
            )
        })
        .collect();
    import_batch(&root, &notes)?;
    let search = vault
        .search_notes("needle", mneme_notes::search::SEARCH_RESULT_LIMIT)
        .map_err(|error| error.to_string())?;
    if search.hits.len() != expectation.notes || !search.exhaustive {
        return Err(format!(
            "search returned {} of {} notes and reported exhaustive={}",
            search.hits.len(),
            expectation.notes,
            search.exhaustive
        ));
    }
    let index = vault.index().map_err(|error| error.to_string())?;
    let mut matching_lines = 0_usize;
    for hit in &search.hits {
        if hit.lines_total != expectation.matching_lines {
            return Err(format!(
                "{} has {} matching lines, expected {}",
                hit.note.title, hit.lines_total, expectation.matching_lines
            ));
        }
        let mut lines = hit.lines.clone();
        while lines.len() < hit.lines_total {
            let next = mneme_notes::search::lines_for(
                &index,
                hit.note.document,
                "needle",
                lines.len(),
                mneme_notes::search::SEARCH_LINE_PAGE_SIZE,
            )
            .map_err(|refusal| refusal.reason())?;
            if next.is_empty() {
                return Err(format!("line paging stopped early for {}", hit.note.title));
            }
            lines.extend(next);
        }
        if lines.len() != hit.lines_total || lines.iter().any(|line| !line.text.contains("needle"))
        {
            return Err(format!(
                "matching lines were omitted or misreported for {}",
                hit.note.title
            ));
        }
        matching_lines = matching_lines.saturating_add(lines.len());
    }
    let expected_lines = expectation.notes.saturating_mul(expectation.matching_lines);
    if matching_lines != expected_lines {
        return Err(format!(
            "paged {matching_lines} lines instead of {expected_lines}"
        ));
    }
    Ok(())
}

fn search_reports_incomplete_sources(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: SearchOperatorExpectation = decode(case)?;
    let (_temp, root, vault) = fresh_vault()?;
    let large = format!(
        "# Large Note\n\n{}",
        "x".repeat(mneme_notes::vault::INDEX_SOURCE_LIMIT.saturating_add(1))
    );
    import_batch(&root, &[("Large Note".to_owned(), large)])?;
    let search = vault
        .search_notes(&expectation.query, mneme_notes::search::SEARCH_RESULT_LIMIT)
        .map_err(|error| error.to_string())?;
    if search.exhaustive
        || !search.hits.is_empty()
        || search.skipped.is_empty()
        || !search
            .skipped
            .iter()
            .any(|reason| reason.contains("Large Note"))
    {
        return Err(format!(
            "search did not explain why it was incomplete: {:?}",
            search.skipped
        ));
    }
    Ok(())
}

fn search_replace_commits_one_folder_revision(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: SearchReplaceExpectation = decode(case)?;
    let folder = tempfile::tempdir().map_err(|error| error.to_string())?;
    let vault = mneme_desktop::notes::Vault::ensure_folder(folder.path(), "ui-eval", scope()?)
        .map_err(|error| error.to_string())?;
    let documents = seed_replace_notes(&vault, &expectation)?;
    let revision = commit_replacement_review(&vault, &expectation)?;
    verify_replaced_folder_notes(&vault, folder.path(), &documents, revision, &expectation)
}

fn seed_replace_notes(
    vault: &mneme_desktop::notes::Vault,
    expectation: &SearchReplaceExpectation,
) -> Result<[mneme_core::RecordId; 2], String> {
    let first = create_markdown_fixture(vault, &expectation.first_title)?;
    let second = create_markdown_fixture(vault, &expectation.second_title)?;
    save_note(
        vault,
        first,
        &format!("# {}\n\nneedle in first note\n", expectation.first_title),
    )?;
    save_note(
        vault,
        second,
        &format!("# {}\n\nneedle in second note\n", expectation.second_title),
    )?;
    Ok([first, second])
}

fn commit_replacement_review(
    vault: &mneme_desktop::notes::Vault,
    expectation: &SearchReplaceExpectation,
) -> Result<mneme_core::WorkspaceRevisionId, String> {
    let base = open_workspace(vault.root())?
        .current_revision()
        .map_err(|error| error.to_string())?;
    let revision = reviewed_replacement(vault, expectation)?;
    if revision == base {
        return Err("replace did not advance the workspace revision".to_owned());
    }
    Ok(revision)
}

fn reviewed_replacement(
    vault: &mneme_desktop::notes::Vault,
    expectation: &SearchReplaceExpectation,
) -> Result<mneme_core::WorkspaceRevisionId, String> {
    let preview = vault
        .preview_replace(mneme_desktop::notes::replace::PreviewRequest {
            query: &expectation.find,
            find: &expectation.find,
            replacement: &expectation.replacement,
        })
        .map_err(|error| error.to_string())?;
    verify_replace_review(&preview, expectation)?;
    vault
        .commit_replace(&preview)
        .map_err(|error| error.to_string())
}

fn verify_replace_review(
    preview: &mneme_desktop::notes::replace::ReplacementPreview,
    expectation: &SearchReplaceExpectation,
) -> Result<(), String> {
    if preview.sources.len() != 2 || preview.changes.len() != 2 {
        return Err(format!(
            "replace review covers {} notes and {} lines",
            preview.sources.len(),
            preview.changes.len()
        ));
    }
    for change in &preview.changes {
        if !change.before.contains(expectation.find.as_str())
            || !change.after.contains(expectation.replacement.as_str())
            || change.line != 3
        {
            return Err(format!("review omitted a before/after change: {change:?}"));
        }
    }
    let mut changed_titles: Vec<String> = preview
        .changes
        .iter()
        .map(|change| change.title.clone())
        .collect();
    changed_titles.sort();
    let mut expected_titles = vec![
        expectation.first_title.clone(),
        expectation.second_title.clone(),
    ];
    expected_titles.sort();
    if changed_titles != expected_titles {
        return Err(format!(
            "replace review names {changed_titles:?} instead of {expected_titles:?}"
        ));
    }
    Ok(())
}

fn verify_replaced_folder_notes(
    vault: &mneme_desktop::notes::Vault,
    folder: &std::path::Path,
    documents: &[mneme_core::RecordId],
    revision: mneme_core::WorkspaceRevisionId,
    expectation: &SearchReplaceExpectation,
) -> Result<(), String> {
    let index = vault.index().map_err(|error| error.to_string())?;
    if index.key().revision != revision {
        return Err("the indexed vault is not at the replacement revision".to_owned());
    }
    for document in documents {
        let controller = vault
            .open_note(*document)
            .map_err(|error| error.to_string())?;
        if controller.state().revision != revision
            || controller
                .state()
                .source
                .contains(expectation.find.as_str())
            || !controller
                .state()
                .source
                .contains(expectation.replacement.as_str())
        {
            return Err(format!(
                "{} was not updated in the same committed revision",
                controller.state().title
            ));
        }
        let note = index
            .note(*document)
            .ok_or("replaced note missing from index")?;
        let working =
            std::fs::read_to_string(folder.join(&note.path)).map_err(|error| error.to_string())?;
        if working != controller.state().source {
            return Err(format!("folder file {} was not rewritten", note.path));
        }
    }
    Ok(())
}

fn search_replace_refuses_draft(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: SearchDraftRefusalExpectation = decode(case)?;
    let (_temp, _root, vault) = fresh_vault()?;
    let document = create_markdown_fixture(&vault, &expectation.title)?;
    save_note(
        &vault,
        document,
        &format!("# {}\n\nneedle in source\n", expectation.title),
    )?;
    let _controller = open_unsaved_fixture(&vault, document, &expectation.title)?;
    verify_draft_refusal(&vault, &expectation)
}

fn open_unsaved_fixture(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    title: &str,
) -> Result<mneme_desktop::model::WorkspaceController, String> {
    let mut controller = vault
        .open_note(document)
        .map_err(|error| error.to_string())?;
    controller
        .set_draft(format!("# {title}\n\nneedle in unsaved draft\n"))
        .map_err(|error| error.to_string())?;
    Ok(controller)
}

fn verify_draft_refusal(
    vault: &mneme_desktop::notes::Vault,
    expectation: &SearchDraftRefusalExpectation,
) -> Result<(), String> {
    let error = match vault.preview_replace(mneme_desktop::notes::replace::PreviewRequest {
        query: &expectation.find,
        find: &expectation.find,
        replacement: &expectation.replacement,
    }) {
        Ok(_) => return Err("replace preview accepted a note with an unsaved draft".to_owned()),
        Err(error) => error.to_string(),
    };
    if !error.contains(&expectation.title) || !error.contains("draft") {
        return Err(format!("draft refusal did not name the note: {error}"));
    }
    Ok(())
}

fn search_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "and-terms-match-together"
        | "quoted-phrase-is-contiguous"
        | "or-joins-clauses"
        | "negative-term-excludes-note"
        | "tag-filters-notes"
        | "path-filters-notes"
        | "file-filters-by-file-name"
        | "line-terms-share-one-source-line"
        | "task-open-items"
        | "task-done-items"
        | "regex-matches-with-bounded-engine" => search_operator_case(case),
        "search-pages-notes-and-lines-exhaustively" => search_results_page_case(case),
        "search-names-incomplete-sources" => search_reports_incomplete_sources(case),
        "replace-review-commits-one-folder-revision" => {
            search_replace_commits_one_folder_revision(case)
        }
        "replace-refuses-unsaved-draft" => search_replace_refuses_draft(case),
        other => Err(format!("unknown search acceptance case {other}")),
    }
}

/// Search operators, line paging, explicit incompleteness and one-revision replace.
pub fn search(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(fixtures, "ui/search", "search-operators", search_case)
}

/// Commit one working file per `(title, source)` pair as one revision of the
/// acceptance scope, returning the document identities in input order.
fn import_batch(
    root: &std::path::Path,
    notes: &[(String, String)],
) -> Result<Vec<mneme_core::RecordId>, String> {
    let mut documents = Vec::with_capacity(notes.len());
    for (title, source) in notes {
        let path = format!("{}.adoc", mneme_notes::linking::slug(title));
        mneme_store::payload::publish_working_file(root, &path, source.as_bytes())
            .map_err(|error| error.to_string())?;
        documents.push(mneme_doc::BatchDocument {
            path,
            title: Some(title.clone()),
            document_id: None,
        });
    }
    let mut workspace = open_workspace(root)?;
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let revisions = mneme_doc::Documents::new(&mut workspace)
        .import_working_files(mneme_doc::BatchImportRequest {
            actor: "ui-eval".to_owned(),
            scope: scope()?,
            base_revision: base,
            idempotency_key: "vault-index-batch".to_owned(),
            documents,
            policy: document_policy(),
            render_config: render_config(),
        })
        .map_err(|error| error.to_string())?;
    Ok(revisions
        .iter()
        .map(|revision| revision.document_id)
        .collect())
}

fn large_vault_backlinks(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: LargeVaultExpectation = decode(case)?;
    let (_temp, root, vault) = fresh_vault()?;
    let hub_title = &expectation.hub_title;
    let mut notes = Vec::with_capacity(expectation.linkers.saturating_add(1));
    notes.push((hub_title.clone(), format!("= {hub_title}\n\nThe hub.\n")));
    for number in 1..=expectation.linkers {
        let title = format!("{} {number:04}", expectation.linker_prefix);
        let source = format!("= {title}\n\nSee [[{hub_title}]].\n");
        notes.push((title, source));
    }
    let documents = import_batch(&root, &notes)?;
    let hub = *documents
        .first()
        .ok_or_else(|| "the batch committed no document".to_owned())?;
    let listing = vault.notes().map_err(|error| error.to_string())?;
    if listing.total != notes.len() || listing.notes.len() != notes.len() || listing.truncated {
        return Err(format!(
            "the vault lists {} of {} notes instead of all {}",
            listing.notes.len(),
            listing.total,
            notes.len()
        ));
    }
    let links = vault.links_for(hub).map_err(|error| error.to_string())?;
    if links.backlinks.len() != expectation.linkers {
        return Err(format!(
            "the hub lists {} backlinks instead of {}",
            links.backlinks.len(),
            expectation.linkers
        ));
    }
    if !links.exhaustive || links.truncated || !links.skipped.is_empty() {
        return Err("complete backlinks were not labelled exhaustive".to_owned());
    }
    Ok(())
}

fn full_search(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: FullSearchExpectation = decode(case)?;
    let (_temp, root, vault) = fresh_vault()?;
    let mut notes = Vec::with_capacity(expectation.notes);
    for number in 1..=expectation.notes {
        let title = format!("{} {number:04}", expectation.title_prefix);
        // Only the note that sorts last carries the phrase.
        let body = if number == expectation.notes {
            expectation.phrase.as_str()
        } else {
            "ordinary text"
        };
        let source = format!("= {title}\n\n{body}\n");
        notes.push((title, source));
    }
    let documents = import_batch(&root, &notes)?;
    let last = *documents
        .last()
        .ok_or_else(|| "the batch committed no document".to_owned())?;
    let search = vault
        .search_notes(
            &expectation.phrase,
            mneme_notes::search::SEARCH_RESULT_LIMIT,
        )
        .map_err(|error| error.to_string())?;
    let found: Vec<mneme_core::RecordId> =
        search.hits.iter().map(|hit| hit.note.document).collect();
    if found != vec![last] {
        return Err(format!(
            "the search found {} notes instead of the last one",
            found.len()
        ));
    }
    if search.scanned != expectation.notes || !search.exhaustive || search.truncated {
        return Err(format!(
            "the search scanned {} of {} notes (exhaustive {})",
            search.scanned, expectation.notes, search.exhaustive
        ));
    }
    Ok(())
}

fn index_scope(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: IndexScopeExpectation = decode(case)?;
    let (_temp, root, vault) = fresh_vault()?;
    let hub_title = &expectation.hub_title;
    let link = format!("See [[{hub_title}]].");
    let hub = vault
        .create_note(hub_title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    let mut linkers = Vec::with_capacity(2);
    for title in [&expectation.linker_title, &expectation.forgotten_title] {
        let document = vault
            .create_note(title, mneme_notes::Format::AsciiDoc)
            .map_err(|error| error.to_string())?;
        save_note(&vault, document, &format!("= {title}\n\n{link}\n"))?;
        linkers.push(document);
    }
    let other = mneme_desktop::notes::Vault::open(&root, "ui-eval", other_scope()?);
    let foreign_title = &expectation.other_scope_title;
    let foreign = other
        .create_note(foreign_title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    save_note(&other, foreign, &format!("= {foreign_title}\n\n{link}\n"))?;
    let forgotten = linkers[1];
    let source = {
        let mut workspace = open_workspace(&root)?;
        mneme_doc::Documents::new(&mut workspace)
            .document(forgotten)
            .map_err(|error| error.to_string())?
            .source
            .source
    };
    forget_source(&root, source, "vault-index-forget")?;
    let catalog = vault.catalog().map_err(|error| error.to_string())?;
    let mut catalogued: Vec<mneme_core::RecordId> =
        catalog.notes.iter().map(|note| note.document).collect();
    catalogued.sort();
    let mut expected = vec![hub, linkers[0]];
    expected.sort();
    if catalogued != expected || catalog.key.scope != scope()? {
        return Err("the catalog held another scope's or a forgotten note".to_owned());
    }
    let links = vault.links_for(hub).map_err(|error| error.to_string())?;
    let backlinks: Vec<mneme_core::RecordId> =
        links.backlinks.iter().map(|note| note.document).collect();
    if backlinks != vec![linkers[0]] || !links.exhaustive {
        return Err(format!(
            "the hub lists {} backlinks instead of the one in-scope linker",
            backlinks.len()
        ));
    }
    Ok(())
}

fn skipped_backlink_source(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: SkippedBacklinkExpectation = decode(case)?;
    let (_temp, root, vault) = fresh_vault()?;
    let hub_title = &expectation.hub_title;
    let link = format!("See [[{hub_title}]].");
    let hub = vault
        .create_note(hub_title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    let linker_title = &expectation.linker_title;
    let linker = vault
        .create_note(linker_title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    save_note(&vault, linker, &format!("= {linker_title}\n\n{link}\n"))?;
    import_oversized_note(&root, &expectation.oversized_title, &link)?;
    let links = vault.links_for(hub).map_err(|error| error.to_string())?;
    let backlinks: Vec<mneme_core::RecordId> =
        links.backlinks.iter().map(|note| note.document).collect();
    if backlinks != vec![linker] {
        return Err("the oversized note was parsed for backlinks".to_owned());
    }
    let is_named = links
        .skipped
        .iter()
        .any(|skipped| skipped.starts_with(&expectation.oversized_title));
    if links.exhaustive || !is_named {
        return Err("the skipped source was not labelled on the backlinks".to_owned());
    }
    Ok(())
}

fn commit_refresh(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: CommitRefreshExpectation = decode(case)?;
    let (_temp, _root, vault) = fresh_vault()?;
    let target_title = &expectation.target_title;
    let target = vault
        .create_note(target_title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    let editor_title = &expectation.editor_title;
    let editor = vault
        .create_note(editor_title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    let before = vault.links_for(target).map_err(|error| error.to_string())?;
    if !before.backlinks.is_empty() {
        return Err("the target had a backlink before any link was saved".to_owned());
    }
    let mut controller = vault.open_note(editor).map_err(|error| error.to_string())?;
    controller
        .set_draft(format!("= {editor_title}\n\nSee [[{target_title}]].\n"))
        .map_err(|error| error.to_string())?;
    controller.save_draft().map_err(|error| error.to_string())?;
    let after = vault.links_for(target).map_err(|error| error.to_string())?;
    let backlinks: Vec<mneme_core::RecordId> =
        after.backlinks.iter().map(|note| note.document).collect();
    if backlinks != vec![editor] {
        return Err("the saved link is not a backlink of its target".to_owned());
    }
    if after.metadata.revision != controller.state().revision {
        return Err("the backlinks do not describe the saved revision".to_owned());
    }
    Ok(())
}

fn list_window_coverage(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ListWindowExpectation = decode(case)?;
    let row_height = expectation.row_height;
    let rows = expectation.rows;
    #[allow(unknown_lints, unchecked_narrowing, platform_dependent_cast)] // small row counts
    let extent = |count: usize| count as f32 * row_height;
    let total = extent(rows);
    let visible_rows = (expectation.viewport_height / row_height).ceil();
    for offset in &expectation.offsets {
        let viewport = mneme_notes::listing::Viewport {
            offset: *offset,
            height: expectation.viewport_height,
        };
        let window = mneme_notes::listing::window(viewport, row_height, rows);
        if window.first > window.end || window.end > rows {
            return Err(format!("offset {offset}: the window is out of range"));
        }
        let top = offset.clamp(0.0, total);
        let bottom = (offset + expectation.viewport_height).clamp(0.0, total);
        if extent(window.first) > top || extent(window.end) < bottom {
            return Err(format!(
                "offset {offset}: the rendered rows miss the viewport"
            ));
        }
        let rendered = extent(window.end.saturating_sub(window.first));
        let span = window.space_before + rendered + window.space_after;
        if (span - total).abs() > row_height / 2.0 {
            return Err(format!("offset {offset}: the spacers lose the list height"));
        }
        let overscan = mneme_notes::listing::OVERSCAN_ROWS
            .saturating_mul(2)
            .saturating_add(1);
        let bound = extent(overscan) + visible_rows * row_height;
        if rendered > bound {
            return Err(format!(
                "offset {offset}: {rendered} px of rows rendered for one viewport"
            ));
        }
    }
    Ok(())
}

/// A note opened through a vault whose startup recovery succeeded resumes
/// pending publications only; a vault that has not recovered recovers on open.
fn note_open_recovery(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: NoteOpenRecoveryExpectation = decode(case)?;
    let (_temp, root, _) = fresh_vault()?;
    let ensured = mneme_desktop::notes::Vault::ensure(&root, "ui-eval", scope()?)
        .map_err(|error| error.to_string())?;
    let note = ensured
        .create_note(&expectation.title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    let staging = root.join(mneme_store::payload::STAGING_DIRECTORY);
    std::fs::create_dir_all(&staging).map_err(|error| error.to_string())?;
    let orphan = staging.join(&expectation.orphan_name);
    std::fs::write(&orphan, b"partial").map_err(|error| error.to_string())?;
    let opened = ensured.open_note(note).map_err(|error| error.to_string())?;
    if opened.state().recovery.is_some() || !orphan.exists() {
        return Err("a note open repeated startup recovery".to_owned());
    }
    mneme_desktop::notes::Vault::open(&root, "ui-eval", scope()?)
        .open_note(note)
        .map_err(|error| error.to_string())?;
    if orphan.exists() {
        return Err("a vault without startup recovery skipped it on open".to_owned());
    }
    Ok(())
}

fn visual_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "theme-tokens" => token_case(case),
        "shell-render-both-themes" => themed_shell_case(case),
        other => Err(format!("unknown visual acceptance case {other}")),
    }
}

/// The desktop visual system tokens and the themed shell rendering.
pub fn visual(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(fixtures, "ui/visual", "desktop-visual-system", visual_case)
}

/// Desktop launcher workspace bootstrap and path resolution.
pub fn launcher(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(fixtures, "ui/launcher", "desktop-launcher", launcher_case)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CustodyExpectation {
    first_source: String,
    second_source: String,
}

fn independent_drafts(case: &crate::cases::Case) -> Result<(), String> {
    let expected: CustodyExpectation = decode(case)?;
    let harness = Harness::new()?;
    let mut first = harness.controller()?;
    let mut second = harness.controller()?;
    first
        .set_draft(&expected.first_source)
        .map_err(|error| error.to_string())?;
    second
        .set_draft(&expected.second_source)
        .map_err(|error| error.to_string())?;
    drop(first);
    drop(second);
    let mut reopened = harness.controller()?;
    if reopened.state().draft.is_some() {
        return Err("multiple sessions were silently selected".to_owned());
    }
    let inventory = reopened
        .available_drafts()
        .map_err(|error| error.to_string())?;
    if !inventory.complete || inventory.candidates.len() != 2 {
        return Err(
            "independent persisted sessions were lost or inventory is incomplete".to_owned(),
        );
    }
    let chosen = inventory
        .candidates
        .iter()
        .find(|candidate| candidate.draft.source == expected.first_source)
        .ok_or_else(|| "the first session text was overwritten".to_owned())?;
    reopened
        .recover_draft(chosen)
        .map_err(|error| error.to_string())?;
    if reopened.draft_source() != expected.first_source {
        return Err("explicit recovery returned different source bytes".to_owned());
    }
    reopened
        .discard_draft()
        .map_err(|error| error.to_string())?;
    let remaining = reopened
        .available_drafts()
        .map_err(|error| error.to_string())?;
    if !remaining.complete
        || remaining.candidates.len() != 1
        || remaining.candidates[0].draft.source != expected.second_source
    {
        return Err("discard removed or changed another session".to_owned());
    }
    if harness.committed_source()? != IMPORTED_SOURCE.as_bytes() {
        return Err("draft recovery changed canonical source without save".to_owned());
    }
    Ok(())
}

const DRAFT_ENTRY_LIMIT: usize = 256;

fn count_draft_entry(visited: &mut usize) -> Result<(), String> {
    *visited = visited.saturating_add(1);
    if *visited > DRAFT_ENTRY_LIMIT {
        return Err("draft participant inventory exceeded its entry limit".to_owned());
    }
    Ok(())
}

fn is_real_draft_directory(directory: &std::path::Path) -> Result<bool, String> {
    match std::fs::symlink_metadata(directory) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => Err(format!(
            "draft participant path is not a real directory: {}",
            directory.display()
        )),
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("cannot inspect {}: {error}", directory.display())),
    }
}

fn audit_session_directories(
    document_directory: &std::path::Path,
    visited: &mut usize,
) -> Result<(), String> {
    for session in std::fs::read_dir(document_directory)
        .map_err(|error| format!("cannot inventory target document draft directory: {error}"))?
    {
        count_draft_entry(visited)?;
        let session = session.map_err(|error| format!("cannot read draft session: {error}"))?;
        let session_id = session
            .file_name()
            .into_string()
            .map_err(|_| "draft document contains a non-UTF-8 session".to_owned())?;
        if session_id.len() != 32
            || !session_id
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(format!(
                "unexpected target document session entry remains: {}",
                session.path().display()
            ));
        }
        let file_type = session
            .file_type()
            .map_err(|error| format!("cannot inspect {}: {error}", session.path().display()))?;
        if file_type.is_symlink() || !file_type.is_dir() {
            return Err(format!(
                "target session entry is not a real directory: {}",
                session.path().display()
            ));
        }
        if let Some(artifact) = std::fs::read_dir(session.path())
            .map_err(|error| format!("cannot inventory {}: {error}", session.path().display()))?
            .next()
        {
            count_draft_entry(visited)?;
            let artifact =
                artifact.map_err(|error| format!("cannot read draft artifact: {error}"))?;
            return Err(format!(
                "draft artifact remains after forget: {}",
                artifact.path().display()
            ));
        }
    }
    Ok(())
}

fn audit_document_directories(
    draft_root: &std::path::Path,
    document: mneme_core::RecordId,
    visited: &mut usize,
) -> Result<(), String> {
    for entry in std::fs::read_dir(draft_root)
        .map_err(|error| format!("cannot inventory {}: {error}", draft_root.display()))?
    {
        count_draft_entry(visited)?;
        let entry = entry.map_err(|error| format!("cannot read draft entry: {error}"))?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "draft participant contains a non-UTF-8 entry".to_owned())?;
        if name != document.to_hex() {
            return Err(format!(
                "unexpected draft participant entry remains: {}",
                entry.path().display()
            ));
        }
        let file_type = entry
            .file_type()
            .map_err(|error| format!("cannot inspect {}: {error}", entry.path().display()))?;
        if file_type.is_symlink() || !file_type.is_dir() {
            return Err(format!(
                "target document draft entry is not a real directory: {}",
                entry.path().display()
            ));
        }
        audit_session_directories(&entry.path(), visited)?;
    }
    Ok(())
}

fn audit_no_draft_artifacts(
    workspace: &std::path::Path,
    document: mneme_core::RecordId,
) -> Result<(), String> {
    let ui_root = workspace.join(".mneme-ui");
    let draft_root = ui_root.join("drafts");
    for directory in [&ui_root, &draft_root] {
        if !is_real_draft_directory(directory)? {
            return Ok(());
        }
    }

    let mut visited = 0_usize;
    audit_document_directories(&draft_root, document, &mut visited)?;
    // The registered artifact inventory is defined over leaves: final, temp,
    // quarantine, and owner-lock files. Empty document/session directories hold
    // only opaque record/session IDs and are not recoverable draft artifacts.
    Ok(())
}

fn stale_draft_fence(case: &crate::cases::Case) -> Result<(), String> {
    let expected: CustodyExpectation = decode(case)?;
    let harness = Harness::new()?;
    let mut controller = harness.controller()?;
    controller
        .set_draft(&expected.first_source)
        .map_err(|error| error.to_string())?;
    let receipt = retain_source_outcome(
        &harness,
        mneme_retention::OperationKind::Forget,
        "draft-custody-forget",
    )?;
    if !receipt.physical_cleanup_complete {
        return Err(format!(
            "forget receipt reports incomplete physical cleanup: {:?}",
            receipt.cleanup
        ));
    }
    if !matches!(
        controller.set_draft(&expected.second_source),
        Err(mneme_desktop::model::UiError::Store(
            mneme_store::Failure::BarrierAdvanced { .. }
        ))
    ) {
        return Err("stale generation did not refuse the post-forget draft write".to_owned());
    }
    audit_no_draft_artifacts(&harness.root, harness.document)
}

fn custody_case(case: &crate::cases::Case) -> Result<(), String> {
    // `load_and_run` has already required `expect` to name the case id.
    match case.id.as_str() {
        "independent-session-recovery-and-discard" => independent_drafts(case),
        "forget-fences-stale-draft-writes" => stale_draft_fence(case),
        _ => Err("unknown draft custody scenario".to_owned()),
    }
}

/// Independent sessions and post-forget writes use the production controller.
pub fn draft_custody(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(fixtures, "ui/draft-custody", "draft-custody", custody_case)
}
