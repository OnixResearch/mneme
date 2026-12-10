//! Workspace opening, participant registration, clock/fault adapters, and idempotency keys.

use super::*;

pub(super) fn open_state(
    request: &opening::ControllerOpen,
    loaded: LoadedDocument,
    draft_recovery: views::persistence::RecoveredDrafts,
    recovery: Option<String>,
) -> (
    views::runtime::DocumentState,
    Option<views::persistence::DraftCandidate>,
) {
    let status = draft_recovery.status().to_owned();
    let draft = draft_recovery.draft;
    let identity = draft_recovery.identity;
    let mut state = document_state(request, loaded, draft, status, recovery);
    state.refresh_diagnostics();
    for diagnostic in draft_recovery.diagnostics {
        state.diagnostics.push(diagnostic);
    }
    (state, identity)
}

/// The initial document state for one opened document and its recovered draft.
pub(super) fn document_state(
    request: &opening::ControllerOpen,
    loaded: LoadedDocument,
    draft: Option<views::persistence::Draft>,
    status: String,
    recovery: Option<String>,
) -> views::runtime::DocumentState {
    views::runtime::DocumentState {
        document: request.document,
        path: loaded.path,
        title: loaded.title,
        entity: loaded.entity,
        source: loaded.source.clone(),
        source_pin: loaded.source_pin,
        revision: loaded.revision,
        generation: loaded.generation,
        scope: request.scope.clone(),
        schema_version: mneme_core::wire::PRODUCTION_SCHEMA_VERSION,
        rule_version: views::VIEW_RULE_VERSION.to_owned(),
        index_version: views::VIEW_INDEX_VERSION.to_owned(),
        cached_rows: loaded.rows,
        cached_snippets: source_snippets(
            draft
                .as_ref()
                .map_or(loaded.source.as_str(), |draft| draft.source.as_str()),
        ),
        unavailable: None,
        draft,
        diagnostics: diagnostics(&loaded.source),
        status,
        publication: "not-applicable".to_owned(),
        recovery,
    }
}

pub(super) struct LoadedDocument {
    pub(super) revision: mneme_core::WorkspaceRevisionId,
    pub(super) generation: u64,
    pub(super) path: String,
    pub(super) title: String,
    pub(super) entity: Option<mneme_core::RecordId>,
    pub(super) source: String,
    pub(super) source_pin: mneme_doc::SourcePin,
    pub(super) rows: Vec<views::entities::ProjectedEntity>,
}

pub(super) fn load_document(
    workspace: &mut mneme_store::Workspace,
    document: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
) -> Result<LoadedDocument, UiError> {
    // Point reads serve the scope check, document, source and bound entity from
    // one pinned head revision without materializing a full workspace snapshot.
    let loaded = points::load_scoped_document(workspace, document, scope)?;
    Ok(LoadedDocument {
        revision: loaded.head.revision,
        generation: loaded.head.generation,
        path: loaded.view.path.unwrap_or_else(|| "<document>".to_owned()),
        title: loaded.view.title,
        entity: loaded.view.entity,
        source: loaded.source,
        source_pin: loaded.view.source,
        rows: loaded.rows,
    })
}

/// A workspace clock shared by every handle one caller opens.
pub(super) struct SharedClock(std::sync::Arc<dyn mneme_store::Clock>);

impl mneme_store::Clock for SharedClock {
    fn now(&self) -> mneme_core::Timestamp {
        self.0.now()
    }
}

/// A fault injector shared by every handle one caller opens.
pub(super) struct SharedFaults(std::sync::Arc<dyn mneme_store::FaultInjector>);

impl mneme_store::FaultInjector for SharedFaults {
    fn inject(&self, point: mneme_store::FaultPoint) -> bool {
        self.0.inject(point)
    }
}

/// Open one workspace with the process defaults and register the UI stores.
pub(crate) fn open_workspace(
    root: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
) -> Result<mneme_store::Workspace, UiError> {
    let clock: std::sync::Arc<dyn mneme_store::Clock> =
        std::sync::Arc::new(mneme_store::SystemClock);
    let faults: std::sync::Arc<dyn mneme_store::FaultInjector> =
        std::sync::Arc::new(mneme_store::NoFaults);
    open_workspace_with(root, &clock, &faults, cache)
}

pub(super) fn open_workspace_with(
    root: &std::path::Path,
    clock: &std::sync::Arc<dyn mneme_store::Clock>,
    faults: &std::sync::Arc<dyn mneme_store::FaultInjector>,
    cache: &mneme_store::SharedRecordCache,
) -> Result<mneme_store::Workspace, UiError> {
    let mut workspace = mneme_store::Workspace::open_with_cache(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(SharedClock(clock.clone())),
            Box::new(SharedFaults(faults.clone())),
        ),
        cache.clone(),
    )?;
    register_draft_participant(&mut workspace)?;
    register_draft_session_participant(&mut workspace)?;
    register_dictation_participant(&mut workspace)?;
    Ok(workspace)
}

/// Open one strictly read-only handle: no migration, no participant
/// registration and no lock file, so a reader through it writes nothing.
pub(super) fn open_read_only_workspace_with(
    root: &std::path::Path,
    clock: &std::sync::Arc<dyn mneme_store::Clock>,
    faults: &std::sync::Arc<dyn mneme_store::FaultInjector>,
    cache: &mneme_store::SharedRecordCache,
) -> Result<mneme_store::Workspace, UiError> {
    Ok(mneme_store::Workspace::open_read_only_with_cache(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(SharedClock(clock.clone())),
            Box::new(SharedFaults(faults.clone())),
        ),
        cache.clone(),
    )?)
}

/// Register the document-keyed draft store with the workspace.
pub(super) fn register_draft_participant(
    workspace: &mut mneme_store::Workspace,
) -> Result<(), UiError> {
    workspace.register_retention_participant(mneme_store::RetentionParticipant {
        name: views::persistence::DRAFT_PARTICIPANT_NAME.to_owned(),
        storage_role: "document-keyed-files".to_owned(),
        supports_invalidation: true,
        supports_purge: true,
        checks_generation: true,
        inventory_locator: views::persistence::DraftStore::INVENTORY_LOCATOR.to_owned(),
    })?;
    Ok(())
}

/// Register the draft session/version inventory with the workspace.
pub(super) fn register_draft_session_participant(
    workspace: &mut mneme_store::Workspace,
) -> Result<(), UiError> {
    workspace.register_retention_participant(mneme_store::RetentionParticipant {
        name: views::persistence::DRAFT_SESSION_PARTICIPANT_NAME.to_owned(),
        storage_role: "document-session-files".to_owned(),
        supports_invalidation: true,
        supports_purge: true,
        checks_generation: true,
        inventory_locator: views::persistence::DraftStore::INVENTORY_LOCATOR.to_owned(),
    })?;
    Ok(())
}

pub(super) fn register_dictation_participant(
    workspace: &mut mneme_store::Workspace,
) -> Result<(), UiError> {
    workspace.register_retention_participant(mneme_store::RetentionParticipant {
        name: "mneme-live-dictation".to_owned(),
        storage_role: "document-session-files".to_owned(),
        supports_invalidation: true,
        supports_purge: true,
        checks_generation: true,
        inventory_locator: ".mneme-ui/dictation".to_owned(),
    })?;
    Ok(())
}

/// Whether a load failure is an access or erasure suppression.
pub(super) fn is_policy_unavailable(error: &UiError) -> bool {
    match error {
        UiError::Denied => true,
        UiError::Store(mneme_store::Failure::RetentionSuppressed { .. }) => true,
        UiError::Document(mneme_doc::DocumentError::Missing(_)) => true,
        UiError::Document(mneme_doc::DocumentError::Diagnostics(diagnostics)) => diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "source-unavailable"),
        UiError::Store(_)
        | UiError::Engine(_)
        | UiError::Document(_)
        | UiError::State(_)
        | UiError::Conflict(_)
        | UiError::Io(_)
        | UiError::Json(_) => false,
    }
}

/// Whether a failed save could have committed before its response was lost.
pub(crate) fn may_have_committed(error: &mneme_doc::DocumentError) -> bool {
    matches!(
        error,
        mneme_doc::DocumentError::Io(_)
            | mneme_doc::DocumentError::Store(
                mneme_store::Failure::InjectedFault(_)
                    | mneme_store::Failure::Io { .. }
                    | mneme_store::Failure::Sqlite(_)
                    | mneme_store::Failure::Integrity { .. }
                    | mneme_store::Failure::MissingBlob { .. }
                    | mneme_store::Failure::CorruptBlob { .. }
            )
    )
}

/// Whether a document operation was refused because its base moved.
pub(super) fn is_stale_base(error: &mneme_doc::DocumentError) -> bool {
    matches!(
        error,
        mneme_doc::DocumentError::Store(mneme_store::Failure::StaleBase { .. })
    )
}

/// The command identity of one save of `document` from `base`.
///
/// The key covers the operation, the document, the revision the user's view was
/// based on, and the exact bytes, so re-saving earlier content after an
/// intermediate save is a new command and a lost-response retry is not.
pub(super) fn save_idempotency_key(
    document: mneme_core::RecordId,
    base: mneme_core::WorkspaceRevisionId,
    source: &str,
) -> String {
    let digest = mneme_core::ContentDigest::of_source_bytes(source.as_bytes());
    format!(
        "ui-save-{}-{}-{}",
        document.to_hex(),
        base.to_hex(),
        digest.to_hex()
    )
}

/// The command identity of one property edit at a selection.
pub(super) fn property_edit_key(
    entity: mneme_core::RecordId,
    name: &str,
    revision: mneme_core::WorkspaceRevisionId,
    value: &mneme_core::Value,
) -> String {
    format!(
        "ui-property-{}-{}-{}-{}",
        entity.to_hex(),
        name,
        revision.to_hex(),
        mneme_core::request_fingerprint(value).to_hex()
    )
}

/// The command identity of one binding change at a selection.
pub(super) fn binding_edit_key(
    document: mneme_core::RecordId,
    revision: mneme_core::WorkspaceRevisionId,
    entity: Option<mneme_core::RecordId>,
) -> String {
    format!(
        "ui-binding-{}-{}-{}",
        document.to_hex(),
        revision.to_hex(),
        match entity {
            Some(entity) => entity.to_hex(),
            None => "none".to_owned(),
        }
    )
}

/// The command identity of one table-cell edit at a page revision.
pub(super) fn table_cell_edit_key(
    mapping: &views::tables::TableCellMapping,
    base: mneme_core::WorkspaceRevisionId,
    value: &mneme_core::Value,
) -> String {
    format!(
        "ui-table-{}-{}-{}-{}",
        mapping.entity.to_hex(),
        mapping.property,
        base.to_hex(),
        mneme_core::request_fingerprint(value).to_hex()
    )
}

/// The path a conflict copy of `path` takes, keeping its directory and suffix.
pub(super) fn conflict_copy_path(path: &str, suffix: &str) -> String {
    let (directory, name) = match path.rsplit_once('/') {
        Some((directory, name)) => (format!("{directory}/"), name.to_owned()),
        None => (String::new(), path.to_owned()),
    };
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) => (stem.to_owned(), format!(".{extension}")),
        None => (name, String::new()),
    };
    format!("{directory}{stem}.conflict-{suffix}{extension}")
}

/// Refuse an edit that would turn a typed or read-only property into a string.
pub(super) fn require_editable_property(
    entity: &views::entities::ProjectedEntity,
    name: &str,
    value: &mneme_core::Value,
) -> Result<(), UiError> {
    let Some(control) = entity
        .editable_properties
        .iter()
        .find(|control| control.name == name)
    else {
        return Ok(());
    };
    if !control.editable {
        return Err(UiError::State(format!(
            "property {name} is read-only typed data and cannot be edited as a value"
        )));
    }
    require_same_scalar_kind(&control.value, value)
}

/// Refuse a typed value the property editor cannot represent.
pub(super) fn require_editable_value(value: &mneme_core::Value) -> Result<(), UiError> {
    if matches!(
        value,
        mneme_core::Value::String(_)
            | mneme_core::Value::Boolean(_)
            | mneme_core::Value::SignedInteger(_)
            | mneme_core::Value::Double(_)
    ) {
        return Ok(());
    }
    Err(UiError::State(
        "unsupported typed value is not editable".to_owned(),
    ))
}

/// Require a replacement value to keep the existing scalar type.
pub(super) fn require_same_scalar_kind(
    existing: &mneme_core::Value,
    value: &mneme_core::Value,
) -> Result<(), UiError> {
    if std::mem::discriminant(existing) == std::mem::discriminant(value) {
        return Ok(());
    }
    Err(UiError::State(format!(
        "property holds a {} value; an edit must supply that type",
        mneme_core::text::render(existing)
    )))
}

/// Resolve one authored cell and its property mapping for an edit.
pub(super) fn table_cell_mapping(
    page: &views::tables::TablePage,
    row: mneme_core::RecordId,
    column: &str,
    value: &mneme_core::Value,
) -> Result<views::tables::TableCellMapping, UiError> {
    let cell = page
        .cell(row, column)
        .ok_or_else(|| UiError::State("table cell is not present in this page".to_owned()))?;
    let mapping = cell.mapping.clone().ok_or_else(|| {
        UiError::State(
            cell.explanation
                .clone()
                .unwrap_or_else(|| "cell is read-only".to_owned()),
        )
    })?;
    if mapping.entity != row {
        return Err(UiError::Denied);
    }
    require_table_value(cell.typed.as_ref(), value)?;
    Ok(mapping)
}

/// Require an editable scalar that keeps the cell's existing kind.
pub(super) fn require_table_value(
    existing: Option<&mneme_core::Value>,
    value: &mneme_core::Value,
) -> Result<(), UiError> {
    if !views::entities::editable_scalar(value) {
        return Err(UiError::State(
            "unsupported typed value is not editable".to_owned(),
        ));
    }
    match existing {
        Some(existing) => require_same_scalar_kind(existing, value),
        None => Ok(()),
    }
}

pub(super) fn verify_working_draft(
    root: &std::path::Path,
    source: &str,
    draft: &views::persistence::Draft,
) -> Result<(), UiError> {
    let working =
        mneme_store::payload::working_directory(root)?.join(draft.path.trim_start_matches('/'));
    if let Ok(existing) = std::fs::read(&working)
        && existing != source.as_bytes()
        && existing != draft.source.as_bytes()
    {
        return Err(UiError::Conflict(
            "working file changed externally; draft retained".to_owned(),
        ));
    }
    Ok(())
}

/// The document policy every desktop import request uses.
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

/// The render configuration every desktop import request uses.
pub(super) fn render_config() -> mneme_doc::RenderConfig {
    mneme_doc::RenderConfig {
        version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
        include_entity_metadata: true,
        max_output_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

pub(super) fn draft_import_request(
    actor: &str,
    scope: &mneme_core::ScopeId,
    document: mneme_core::RecordId,
    draft: &views::persistence::Draft,
) -> mneme_doc::ImportRequest {
    mneme_doc::ImportRequest {
        actor: actor.to_owned(),
        scope: scope.clone(),
        base_revision: draft.base_revision,
        idempotency_key: draft.idempotency_key.clone(),
        document_id: Some(document),
        path: draft.path.clone(),
        title: draft.title.clone(),
        policy: document_policy(),
        render_config: render_config(),
    }
}

/// Derive a stable record identity from a seed.
///
/// The encoding is total for a SHA-256 hex digest, but the parse is still
/// propagated instead of asserted: an unreachable panic is still a panic path in
/// a long-lived UI process.
pub(super) fn derived_record_id(seed: &str) -> Result<mneme_core::RecordId, UiError> {
    let digest = mneme_core::ContentDigest::of_source_bytes(seed.as_bytes()).to_hex();
    let prefix = digest.get(..32).ok_or_else(|| {
        UiError::State("derived identity digest is shorter than a record id".to_owned())
    })?;
    mneme_core::RecordId::from_hex(prefix).map_err(|message| UiError::State(message.to_owned()))
}

/// Derive a stable revision identity from a seed.
pub(super) fn derived_revision_id(seed: &str) -> Result<mneme_core::RevisionId, UiError> {
    let digest = mneme_core::ContentDigest::of_source_bytes(seed.as_bytes()).to_hex();
    let suffix = digest.get(32..64).ok_or_else(|| {
        UiError::State("derived identity digest is shorter than a revision id".to_owned())
    })?;
    mneme_core::RevisionId::from_hex(suffix).map_err(|message| UiError::State(message.to_owned()))
}

pub(super) fn proposal_error(error: mneme_memory::EvidenceError) -> UiError {
    match error {
        mneme_memory::EvidenceError::Store(mneme_store::Failure::StaleBase { .. }) => {
            UiError::Conflict(
                "proposal base revision is stale; reopen the proposal before deciding".to_owned(),
            )
        }
        other => other.into(),
    }
}

/// Destructure one inspected proposal, refusing an unavailable one.
pub(super) fn proposal_parts(
    inspector: &views::audit::ClaimInspector,
) -> Result<(&views::ViewMetadata, &mneme_memory::Explanation), UiError> {
    let views::audit::ClaimInspector::Available {
        metadata,
        explanation,
        ..
    } = inspector
    else {
        return Err(UiError::Conflict(
            "proposal is unavailable under the current access policy".to_owned(),
        ));
    };
    Ok((metadata, &**explanation))
}

pub(super) fn reference_target(value: &mneme_core::Value) -> Option<mneme_core::RecordId> {
    match mneme_core::Reference::from_value(value, &mneme_core::Path::root()).ok()? {
        mneme_core::Reference::Local { target, .. }
        | mneme_core::Reference::Pinned { target, .. } => Some(target),
        mneme_core::Reference::External { .. } | mneme_core::Reference::Unresolved { .. } => None,
    }
}

pub(super) fn entity_property_controls(
    record: &mneme_core::RecordEnvelope,
) -> Vec<views::entities::PropertyControl> {
    record
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|(key, value)| {
                    key.as_symbol().map(|name| {
                        views::entities::PropertyControl::from_value(
                            name.as_str().to_owned(),
                            value.clone(),
                        )
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn source_snippets(source: &str) -> Vec<String> {
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .take(8)
        .map(|(index, line)| {
            let bounded = line.chars().take(160).collect::<String>();
            let suffix = if line.chars().count() > 160 {
                "…"
            } else {
                ""
            };
            format!("line {}: {bounded}{suffix}", index + 1)
        })
        .collect()
}

pub(super) fn diagnostics(source: &str) -> Vec<String> {
    let mut output = Vec::with_capacity(source.lines().count());
    if let Err(diagnostics) = mneme_doc::asciidoc::parse_header(source) {
        output.extend(diagnostics.into_iter().map(|diagnostic| {
            format!(
                "{}:{} {}: {}",
                diagnostic.line, diagnostic.column, diagnostic.code, diagnostic.message
            )
        }));
    }
    for include in mneme_doc::asciidoc::scan_includes(source) {
        if include.target.starts_with("http://") || include.target.starts_with("https://") {
            output.push(format!(
                "remote include is not permitted: {}",
                include.target
            ));
        }
    }
    output
}

pub(super) fn publication_label(publications: &[mneme_store::PublicationOutcome]) -> String {
    if publications.is_empty() {
        return "no external publication".to_owned();
    }
    publications
        .iter()
        .map(|publication| publication.state.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The commit status label for one set of publication outcomes.
pub(super) fn publication_status(publications: &[mneme_store::PublicationOutcome]) -> String {
    let is_published = publications
        .iter()
        .all(|publication| publication.state == mneme_store::PublicationState::Published);
    if is_published {
        "committed".to_owned()
    } else {
        "committed; publication pending".to_owned()
    }
}

/// The outcome one completed draft save reports to the UI.
pub(super) fn committed_outcome(
    revision: &mneme_doc::DocumentRevision,
    generation: u64,
    cleanup_error: Option<UiError>,
) -> views::runtime::UiOutcome {
    let mut outcome = views::runtime::UiOutcome {
        revision: revision.workspace_revision,
        generation,
        status: publication_status(&revision.publications),
        publication: publication_label(&revision.publications),
    };
    if let Some(error) = cleanup_error {
        outcome
            .status
            .push_str(&format!("; draft cleanup pending: {error}"));
    }
    outcome
}
