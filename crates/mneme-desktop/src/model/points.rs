//! Revision-pinned point reads for single-document, entity, and history paths.
//!
//! Every operation along the first-journey loop (`open_note`, `save`, `refresh`,
//! `history_page`) reads only the records it names instead of materializing a
//! full-vault [`mneme_store::Snapshot`]. Each read pins the current head
//! revision through the store's restore gate, loads individual records via
//! [`mneme_store::Workspace::current_record`] (an indexed ledger lookup), and
//! verifies before returning that neither the head revision nor the eligibility
//! generation moved during the read.

/// Bounded retry attempts when a concurrent commit moves the head mid-read.
const POINT_READ_ATTEMPTS: usize = 4;

/// Maximum `derived-from` ancestry hops followed from a document's source.
const MAX_SOURCE_ANCESTRY: usize = 256;

/// Maximum metadata pages walked when projecting one scope's entities.
const MAX_ENTITY_PAGES: usize = 1_000;

/// Maximum retained source revisions loaded while resolving one document's ancestry.
const MAX_ANCESTRY_HISTORY: usize = 1_000_000;

/// One committed workspace head pinned for point reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HeadPin {
    pub(crate) revision: mneme_core::WorkspaceRevisionId,
    pub(crate) sequence: u64,
    pub(crate) generation: u64,
    pub(crate) manifest_digest: mneme_core::ContentDigest,
}

impl HeadPin {
    /// Pin the current head revision through the store's restore gate.
    pub(crate) fn capture(workspace: &mneme_store::Workspace) -> Result<Self, super::UiError> {
        let sequence = workspace.current_sequence()?;
        let revision = workspace.revision_at_sequence(sequence)?.ok_or_else(|| {
            super::UiError::State("the head revision is missing from the ledger".to_owned())
        })?;
        let generation = workspace.eligibility_generation()?;
        let manifest_digest = workspace.head_revision_digest()?;
        Ok(HeadPin {
            revision,
            sequence,
            generation,
            manifest_digest,
        })
    }

    /// Check that the eligibility generation did not advance and report whether
    /// the workspace is still at this pinned revision.
    pub(crate) fn is_current(
        &self,
        workspace: &mneme_store::Workspace,
    ) -> Result<bool, super::UiError> {
        workspace.recheck_generation(self.generation)?;
        Ok(workspace.current_revision()? == self.revision)
    }

    /// Build a focused snapshot carrying only `records` at this pinned head.
    pub(crate) fn focused_snapshot(
        &self,
        records: Vec<mneme_core::RecordEnvelope>,
    ) -> mneme_store::Snapshot {
        let mut index = mneme_core::SnapshotIndex::new();
        for record in &records {
            index.insert(record.record_id, record.kind, record.revision_id);
        }
        mneme_store::Snapshot {
            revision: self.revision,
            sequence: self.sequence,
            parent: None,
            manifest_digest: self.manifest_digest,
            eligibility_generation: self.generation,
            records,
            index,
        }
    }
}

/// One scoped document, its UTF-8 source, and its bound entity projection.
pub(crate) struct ScopedDocument {
    pub(crate) head: HeadPin,
    pub(crate) view: mneme_doc::DocumentView,
    pub(crate) source: String,
    pub(crate) rows: Vec<super::views::entities::ProjectedEntity>,
}

/// A revision pair and eligibility generation for comparing one document's source pin.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RevisionSpan {
    pub(crate) base: mneme_core::WorkspaceRevisionId,
    pub(crate) head: mneme_core::WorkspaceRevisionId,
    pub(crate) generation: u64,
}

/// Load one scoped document, its retained UTF-8 source, and its bound entity
/// without materializing a full workspace snapshot.
pub(crate) fn load_scoped_document(
    workspace: &mneme_store::Workspace,
    document: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
) -> Result<ScopedDocument, super::UiError> {
    for _ in 0..POINT_READ_ATTEMPTS {
        let head = HeadPin::capture(workspace)?;
        let view = load_document_view_inner(workspace, document, scope)?;
        let bytes = read_document_source_bytes(workspace, &head, &view, scope)?;
        let source = String::from_utf8(bytes)
            .map_err(|_| super::UiError::State("document source is not UTF-8".to_owned()))?;
        let rows = load_bound_entity_rows(workspace, view.entity, scope)?;
        if head.is_current(workspace)? {
            return Ok(ScopedDocument {
                head,
                view,
                source,
                rows,
            });
        }
    }
    Err(super::UiError::Conflict(
        "workspace changed while document was read; reload".to_owned(),
    ))
}

/// Load one scoped document's metadata without reading its source bytes.
pub(crate) fn load_scoped_document_view(
    workspace: &mneme_store::Workspace,
    document: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
) -> Result<(HeadPin, mneme_doc::DocumentView), super::UiError> {
    for _ in 0..POINT_READ_ATTEMPTS {
        let head = HeadPin::capture(workspace)?;
        let view = load_document_view_inner(workspace, document, scope)?;
        if head.is_current(workspace)? {
            return Ok((head, view));
        }
    }
    Err(super::UiError::Conflict(
        "workspace changed while document was read; reload".to_owned(),
    ))
}

/// Load one scoped document's view and raw retained source bytes.
pub(crate) fn load_scoped_document_bytes(
    workspace: &mneme_store::Workspace,
    document: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
) -> Result<(HeadPin, mneme_doc::DocumentView, Vec<u8>), super::UiError> {
    for _ in 0..POINT_READ_ATTEMPTS {
        let head = HeadPin::capture(workspace)?;
        let view = load_document_view_inner(workspace, document, scope)?;
        let bytes = read_document_source_bytes(workspace, &head, &view, scope)?;
        if head.is_current(workspace)? {
            return Ok((head, view, bytes));
        }
    }
    Err(super::UiError::Conflict(
        "workspace changed while document was read; reload".to_owned(),
    ))
}

/// Project one entity record in `scope`, or `None` when absent, suppressed, or
/// outside `scope`.
pub(crate) fn load_projected_entity(
    workspace: &mneme_store::Workspace,
    entity_id: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
) -> Result<Option<super::views::entities::ProjectedEntity>, super::UiError> {
    let record = match workspace.current_record(entity_id) {
        Ok(Some(record)) => record,
        Ok(None) | Err(mneme_store::Failure::RetentionSuppressed { .. }) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if record.kind != mneme_core::RecordKind::Entity || record.scope != *scope {
        return Ok(None);
    }
    Ok(Some(super::views::entities::project_record(&record)))
}

/// Project every active entity in `scope` via the indexed entity table and
/// point reads, without materializing unrelated document or source records.
pub(crate) fn load_scope_entities(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<(HeadPin, Vec<super::views::entities::ProjectedEntity>), super::UiError> {
    for _ in 0..POINT_READ_ATTEMPTS {
        let head = HeadPin::capture(workspace)?;
        let entities = collect_scope_entities(workspace, scope)?;
        if head.is_current(workspace)? {
            return Ok((head, entities));
        }
    }
    Err(super::UiError::Conflict(
        "workspace changed while entities were read; reload".to_owned(),
    ))
}

/// Whether `document` pins the same source revision at both ends of `span`.
pub(crate) fn document_source_pin_unchanged(
    workspace: &mneme_store::Workspace,
    document: mneme_core::RecordId,
    span: RevisionSpan,
) -> Result<bool, super::UiError> {
    if span.base == span.head {
        return Ok(true);
    }
    if span.head == workspace.current_revision()?
        && let Some(unchanged) = delta_pin_unchanged(workspace, document, span)?
    {
        return Ok(unchanged);
    }
    let before = document_source_pin_at(workspace, document, span.base)?;
    let after = document_source_pin_at(workspace, document, span.head)?;
    Ok(matches!((before, after), (Some(before), Some(after)) if before == after))
}

/// Read one document's pinned source at `revision` using point reads when
/// `revision` is current or an on-demand handle for historical revisions.
pub(crate) fn document_source_pin_at(
    workspace: &mneme_store::Workspace,
    document: mneme_core::RecordId,
    revision: mneme_core::WorkspaceRevisionId,
) -> Result<Option<mneme_doc::SourcePin>, super::UiError> {
    if revision == workspace.current_revision()?
        && let Some(pin) = current_document_source_pin(workspace, document, revision)?
    {
        return Ok(pin);
    }
    let handle = workspace.snapshot_handle(revision, None)?;
    let Some(record) = handle.get(document)? else {
        return Ok(None);
    };
    if record.kind != mneme_core::RecordKind::Document {
        return Ok(None);
    }
    let Ok(view) = mneme_doc::DocumentView::parse(record) else {
        return Ok(None);
    };
    let mut pin = view.source;
    if !view.source_is_pinned
        && let Some(source) = handle.get(pin.source)?
        && source.kind == mneme_core::RecordKind::SourceRevision
    {
        pin.revision = source.revision_id;
    }
    Ok(Some(pin))
}

fn current_document_source_pin(
    workspace: &mneme_store::Workspace,
    document: mneme_core::RecordId,
    expected_revision: mneme_core::WorkspaceRevisionId,
) -> Result<Option<Option<mneme_doc::SourcePin>>, super::UiError> {
    let record = match workspace.current_record(document) {
        Ok(Some(record)) if record.kind == mneme_core::RecordKind::Document => Some(record),
        Ok(_) | Err(mneme_store::Failure::RetentionSuppressed { .. }) => None,
        Err(error) => return Err(error.into()),
    };
    let Some(record) = record else {
        return Ok((workspace.current_revision()? == expected_revision).then_some(None));
    };
    let Ok(view) = mneme_doc::DocumentView::parse(record) else {
        return Ok((workspace.current_revision()? == expected_revision).then_some(None));
    };
    let mut pin = view.source;
    if !view.source_is_pinned
        && let Ok(Some(source)) = workspace.current_record(pin.source)
        && source.kind == mneme_core::RecordKind::SourceRevision
    {
        pin.revision = source.revision_id;
    }
    Ok((workspace.current_revision()? == expected_revision).then_some(Some(pin)))
}

/// Populate `current_sources` and `history` with every `derived-from` ancestor
/// reachable from `seeds` so [`mneme_memory::View::source_roots`] sees the exact
/// ancestry a full snapshot would provide.
pub(crate) fn collect_source_ancestry(
    workspace: &mneme_store::Workspace,
    head: &HeadPin,
    seeds: &[(mneme_core::RecordId, mneme_core::RevisionId)],
    current_sources: &mut std::collections::BTreeMap<
        mneme_core::RecordId,
        mneme_core::RecordEnvelope,
    >,
    history: &mut std::collections::BTreeMap<
        (mneme_core::RecordId, mneme_core::RevisionId),
        mneme_core::RecordEnvelope,
    >,
) -> Result<(), super::UiError> {
    let mut visited = std::collections::BTreeSet::new();
    let mut loaded_history = std::collections::BTreeSet::new();
    let mut pending: Vec<(mneme_core::RecordId, mneme_core::RevisionId)> = seeds.to_vec();
    while let Some((source_id, revision_id)) = pending.pop() {
        if !visited.insert((source_id, revision_id)) {
            continue;
        }
        if visited.len() > MAX_SOURCE_ANCESTRY {
            return Err(mneme_doc::DocumentError::Invalid(
                "document source ancestry exceeds its bound",
            )
            .into());
        }
        let Some(current) = ensure_current_source(workspace, source_id, current_sources)? else {
            continue;
        };
        if current.revision_id != revision_id
            && !history.contains_key(&(source_id, revision_id))
            && loaded_history.insert(source_id)
        {
            load_single_source_history(workspace, head, &current, history)?;
        }
        let pinned = if current.revision_id == revision_id {
            Some(&current)
        } else {
            history.get(&(source_id, revision_id))
        };
        if let Some(parent) = pinned
            .and_then(|record| mneme_memory::SourceView::parse(record.clone()).ok())
            .and_then(|parsed| parsed.derived_from)
        {
            pending.push((parent.source(), parent.revision()));
        }
    }
    Ok(())
}

/// Fast path for `document_source_pin_unchanged`: inspect the Merkle revision
/// delta between `base` and `head` before touching any historical handle.
fn delta_pin_unchanged(
    workspace: &mneme_store::Workspace,
    document: mneme_core::RecordId,
    span: RevisionSpan,
) -> Result<Option<bool>, super::UiError> {
    let delta = workspace.revision_delta(span.base, span.head, Some(span.generation))?;
    if delta_touches(&delta, document) {
        return Ok(None);
    }
    let record = match workspace.current_record(document) {
        Ok(Some(record)) if record.kind == mneme_core::RecordKind::Document => record,
        Ok(_) | Err(mneme_store::Failure::RetentionSuppressed { .. }) => return Ok(Some(false)),
        Err(error) => return Err(error.into()),
    };
    let Ok(view) = mneme_doc::DocumentView::parse(record) else {
        return Ok(Some(false));
    };
    if view.source_is_pinned {
        return Ok(Some(true));
    }
    if delta_touches(&delta, view.source.source) {
        return Ok(None);
    }
    Ok(Some(true))
}

fn delta_touches(delta: &mneme_store::RevisionDelta, record_id: mneme_core::RecordId) -> bool {
    delta
        .removed
        .iter()
        .any(|record| record.record_id == record_id)
        || delta
            .added
            .iter()
            .any(|record| record.record_id == record_id)
}

fn load_document_view_inner(
    workspace: &mneme_store::Workspace,
    document: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
) -> Result<mneme_doc::DocumentView, super::UiError> {
    let record = workspace
        .current_record(document)?
        .filter(|record| record.kind == mneme_core::RecordKind::Document)
        .ok_or(mneme_doc::DocumentError::Missing(document))?;
    if record.scope != *scope {
        return Err(super::UiError::Denied);
    }
    let mut view = mneme_doc::DocumentView::parse(record)?;
    if !view.source_is_pinned {
        resolve_unpinned_source(workspace, &mut view, scope)?;
    }
    Ok(view)
}

fn resolve_unpinned_source(
    workspace: &mneme_store::Workspace,
    view: &mut mneme_doc::DocumentView,
    scope: &mneme_core::ScopeId,
) -> Result<(), super::UiError> {
    let source = workspace
        .current_record(view.source.source)?
        .filter(|record| record.kind == mneme_core::RecordKind::SourceRevision)
        .ok_or(mneme_doc::DocumentError::Missing(view.source.source))?;
    if source.scope != *scope {
        return Err(super::UiError::Denied);
    }
    view.source.revision = source.revision_id;
    view.source_is_pinned = true;
    Ok(())
}

fn read_document_source_bytes(
    workspace: &mneme_store::Workspace,
    head: &HeadPin,
    view: &mneme_doc::DocumentView,
    scope: &mneme_core::ScopeId,
) -> Result<Vec<u8>, super::UiError> {
    let mut current_sources = std::collections::BTreeMap::new();
    if let Some(source_record) = workspace.current_record(view.source.source)? {
        if source_record.scope != *scope {
            return Err(super::UiError::Denied);
        }
        if source_record.kind == mneme_core::RecordKind::SourceRevision {
            current_sources.insert(source_record.record_id, source_record);
        }
    }
    let mut history = std::collections::BTreeMap::new();
    collect_source_ancestry(
        workspace,
        head,
        &[(view.source.source, view.source.revision)],
        &mut current_sources,
        &mut history,
    )?;
    let suppressions = workspace.active_suppressions()?;
    let memory_view = mneme_memory::View::with_retention(
        head.focused_snapshot(current_sources.into_values().collect()),
        workspace.root(),
        history,
        std::collections::BTreeMap::from([(head.revision, head.sequence)]),
        suppressions,
    )
    .with_access(mneme_memory::Access::Operator);
    let source = memory_view
        .source_at(view.source.source, view.source.revision)
        .map_err(mneme_doc::DocumentError::from)?;
    match memory_view
        .source_status_for(&source)
        .map_err(mneme_doc::DocumentError::from)?
    {
        mneme_memory::SourceStatus::Retained(bytes) => Ok(bytes),
        status => Err(source_unavailable_error(&status)),
    }
}

fn source_unavailable_error(status: &mneme_memory::SourceStatus) -> super::UiError {
    mneme_doc::DocumentError::Diagnostics(vec![mneme_doc::Diagnostic {
        code: "source-unavailable",
        message: format!("document source is {}", status.availability().name()),
        line: 1,
        column: 1,
        span: None,
        fatal: true,
    }])
    .into()
}

fn load_bound_entity_rows(
    workspace: &mneme_store::Workspace,
    entity: Option<mneme_core::RecordId>,
    scope: &mneme_core::ScopeId,
) -> Result<Vec<super::views::entities::ProjectedEntity>, super::UiError> {
    let Some(entity_id) = entity else {
        return Ok(Vec::new());
    };
    Ok(load_projected_entity(workspace, entity_id, scope)?
        .into_iter()
        .collect())
}

fn collect_scope_entities(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<Vec<super::views::entities::ProjectedEntity>, super::UiError> {
    let mut entities = Vec::with_capacity(64);
    let mut after = None;
    for _ in 0..MAX_ENTITY_PAGES {
        let page = workspace.query_entities(&mneme_store::EntityQuery {
            scope: Some(scope.clone()),
            entity_type: None,
            external_id: None,
            after,
            limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
        })?;
        entities.reserve(page.items.len());
        for item in page.items {
            if let Some(projected) = load_projected_entity(workspace, item.record_id, scope)? {
                entities.push(projected);
            }
        }
        if !page.has_more {
            return Ok(entities);
        }
        after = page.next_after;
    }
    Err(super::UiError::State(
        "entity projection exceeds its page bound".to_owned(),
    ))
}

fn ensure_current_source(
    workspace: &mneme_store::Workspace,
    source_id: mneme_core::RecordId,
    current_sources: &mut std::collections::BTreeMap<
        mneme_core::RecordId,
        mneme_core::RecordEnvelope,
    >,
) -> Result<Option<mneme_core::RecordEnvelope>, super::UiError> {
    if let Some(known) = current_sources.get(&source_id) {
        return Ok(Some(known.clone()));
    }
    let found = match workspace.current_record(source_id) {
        Ok(Some(record)) if record.kind == mneme_core::RecordKind::SourceRevision => record,
        Ok(_) | Err(mneme_store::Failure::RetentionSuppressed { .. }) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    current_sources.insert(source_id, found.clone());
    Ok(Some(found))
}

fn load_single_source_history(
    workspace: &mneme_store::Workspace,
    head: &HeadPin,
    current: &mneme_core::RecordEnvelope,
    history: &mut std::collections::BTreeMap<
        (mneme_core::RecordId, mneme_core::RevisionId),
        mneme_core::RecordEnvelope,
    >,
) -> Result<(), super::UiError> {
    if history.len() >= MAX_ANCESTRY_HISTORY {
        return Err(mneme_doc::DocumentError::Invalid(
            "document source ancestry exceeds the 1M revision bound",
        )
        .into());
    }
    let focused = head.focused_snapshot(vec![current.clone()]);
    let loaded = workspace.record_histories_of(
        &focused,
        &std::collections::BTreeSet::from([current.record_id]),
    )?;
    for record in loaded.into_values().flatten() {
        history.insert((record.record_id, record.revision_id), record);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(unknown_lints, no_unwrap)]
    #![allow(clippy::expect_used)]

    use super::*;

    fn test_scope(name: &str) -> mneme_core::ScopeId {
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, name).expect("scope")
    }

    fn open_fresh(root: &std::path::Path) -> mneme_store::Workspace {
        mneme_store::Workspace::open(
            root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .expect("workspace")
    }

    #[test]
    fn point_reads_match_full_snapshot_without_materializing_vault() {
        let temp = tempfile::tempdir().expect("temp");
        let scope = test_scope("cedar");
        let other_scope = test_scope("birch");
        let vault =
            crate::notes::Vault::ensure(temp.path(), "ui-test", scope.clone()).expect("vault");

        let mut workspace = open_fresh(temp.path());
        let entity_id = mneme_core::fixtures::entity_id();
        let base = workspace.current_revision().expect("base");
        workspace
            .commit(mneme_store::CommitCommand {
                base,
                actor: "ui-test".to_owned(),
                scope: scope.clone(),
                idempotency_key: "seed-entity".to_owned(),
                records: vec![mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: entity_id,
                    revision_id: mneme_core::RevisionId::from_bytes([0x11; 16]),
                    predecessor: None,
                    scope: scope.clone(),
                    payload: mneme_core::fixtures::entity().payload,
                }],
                source_blobs: Vec::new(),
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .expect("commit entity");
        drop(workspace);

        let target = vault
            .create_note_from_source(crate::notes::creation::AuthoredNote {
                title: "Target Note",
                format: mneme_notes::Format::AsciiDoc,
                source: &format!(
                    "= Target Note\n:entity-id: {}\n\nRevision one.\n",
                    entity_id.to_hex()
                ),
            })
            .expect("target note");
        let mut controller = vault.open_note(target).expect("open target");
        let rev_one_workspace = controller.state().revision;
        for step in 2..=4 {
            let body = format!(
                "= Target Note\n:entity-id: {}\n\nRevision {step}.\n",
                entity_id.to_hex()
            );
            controller.set_draft(body).expect("draft");
            controller.save_draft().expect("save target");
        }
        let target_saved_revision = controller.state().revision;

        // Add 40 unrelated notes in one batch so the vault holds 80+ records.
        let mut batch = Vec::with_capacity(40);
        for index in 0..40 {
            let path = format!("filler/note-{index:03}.md");
            let text = format!("# Filler {index}\n\nUnrelated body {index}.\n");
            mneme_store::payload::publish_working_file(temp.path(), &path, text.as_bytes())
                .expect("write filler");
            batch.push(mneme_doc::BatchDocument {
                path,
                title: None,
                document_id: None,
            });
        }
        let mut workspace = open_fresh(temp.path());
        let batch_base = workspace.current_revision().expect("batch base");
        mneme_doc::Documents::new(&mut workspace)
            .import_working_files(mneme_doc::BatchImportRequest {
                actor: "ui-test".to_owned(),
                scope: scope.clone(),
                base_revision: batch_base,
                idempotency_key: "seed-filler-batch".to_owned(),
                documents: batch,
                policy: mneme_doc::DocumentPolicy::default(),
                render_config: mneme_doc::RenderConfig::default(),
            })
            .expect("import fillers");
        let foreign = crate::notes::Vault::open(temp.path(), "ui-test", other_scope)
            .create_note("Foreign", mneme_notes::Format::Markdown)
            .expect("foreign note");
        drop(workspace);

        // Fresh cold-cache handle proves zero full-snapshot or membership builds.
        let cold = open_fresh(temp.path());
        let loaded = load_scoped_document(&cold, target, &scope).expect("point read");
        let trace = cold.read_trace();
        assert_eq!(trace.snapshot_builds, 0, "no full snapshot build");
        assert_eq!(trace.snapshot_reuses, 0, "no full snapshot reuse");
        assert_eq!(trace.membership_builds, 0, "no O(N) membership build");
        assert!(
            trace.records_loaded <= 4,
            "point read loaded {} records instead of O(1)",
            trace.records_loaded
        );

        // Verify byte-for-byte parity against a full DocumentContext read.
        let mut reference_ws = open_fresh(temp.path());
        let reads = mneme_doc::Documents::new(&mut reference_ws)
            .current_reads()
            .expect("reference reads");
        let ref_view = reads.document(target).expect("reference view");
        let ref_source =
            String::from_utf8(reads.source_bytes(target).expect("reference bytes")).expect("utf8");
        assert_eq!(loaded.head.revision, reads.revision());
        assert_eq!(loaded.head.generation, reads.eligibility_generation());
        assert_eq!(loaded.view.title, ref_view.title);
        assert_eq!(loaded.view.path, ref_view.path);
        assert_eq!(loaded.view.entity, ref_view.entity);
        assert_eq!(loaded.view.source, ref_view.source);
        assert_eq!(loaded.source, ref_source);
        assert_eq!(loaded.rows.len(), 1);
        assert_eq!(loaded.rows[0].canonical, entity_id);

        // Foreign scope is denied with zero full-snapshot builds.
        let cold_denied = open_fresh(temp.path());
        assert!(matches!(
            load_scoped_document(&cold_denied, foreign, &scope),
            Err(crate::model::UiError::Denied)
        ));
        assert_eq!(cold_denied.read_trace().snapshot_builds, 0);
        assert_eq!(cold_denied.read_trace().membership_builds, 0);

        // Revision-delta pin check across unrelated commits builds no snapshot.
        let cold_delta = open_fresh(temp.path());
        let head = cold_delta.current_revision().expect("head");
        let generation = cold_delta.eligibility_generation().expect("generation");
        assert!(
            document_source_pin_unchanged(
                &cold_delta,
                target,
                RevisionSpan {
                    base: target_saved_revision,
                    head,
                    generation,
                },
            )
            .expect("delta unchanged")
        );
        assert_eq!(cold_delta.read_trace().snapshot_builds, 0);
        assert_eq!(cold_delta.read_trace().membership_builds, 0);
        assert!(
            !document_source_pin_unchanged(
                &cold_delta,
                target,
                RevisionSpan {
                    base: rev_one_workspace,
                    head,
                    generation,
                },
            )
            .expect("changed pin")
        );
        assert_eq!(cold_delta.read_trace().snapshot_builds, 0);

        // Scope entity projection loads only entities in scope, zero full snapshots.
        let cold_proj = open_fresh(temp.path());
        let (proj_head, entities) = load_scope_entities(&cold_proj, &scope).expect("entities");
        assert_eq!(proj_head.revision, reads.revision());
        assert_eq!(entities.len(), 1);
        assert_eq!(entities[0].canonical, entity_id);
        assert_eq!(cold_proj.read_trace().snapshot_builds, 0);
        assert_eq!(cold_proj.read_trace().membership_builds, 0);

        // History page and history revision source match all 4 saved revisions.
        let page = vault.history_page(target, None).expect("history page");
        assert_eq!(page.revision, reads.revision());
        assert_eq!(page.generation, reads.eligibility_generation());
        assert_eq!(page.entries.len(), 4);
        assert_eq!(page.entries[0].current_minus_revision_bytes, 0);
        let earliest = page.entries.last().expect("earliest");
        let restored = vault
            .read_history_revision(target, earliest.sequence)
            .expect("earliest source");
        assert!(restored.source.contains("Revision one."));
    }
}
