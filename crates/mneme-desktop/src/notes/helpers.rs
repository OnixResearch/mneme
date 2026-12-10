//! Replacement review, import normalization, and history reading helpers.

use super::*;

pub(super) fn stale_mention() -> crate::model::UiError {
    crate::model::UiError::Conflict(
        "the mentioned note changed since this occurrence was listed; refresh Links before linking it"
            .to_owned(),
    )
}

pub(super) fn ensure_no_note_draft(
    controller: &crate::model::WorkspaceController,
    action: &str,
) -> Result<(), crate::model::UiError> {
    let title = controller.state().title.clone();
    if controller.state().draft.is_some() {
        return Err(crate::model::UiError::State(format!(
            "\"{title}\" has unsaved changes; {action}"
        )));
    }
    let inventory = controller.available_drafts()?;
    if !inventory.complete {
        return Err(crate::model::UiError::State(format!(
            "could not verify whether \"{title}\" has unsaved changes; refusing this edit"
        )));
    }
    if !inventory.candidates.is_empty() {
        return Err(crate::model::UiError::State(format!(
            "\"{title}\" has unsaved changes; {action}"
        )));
    }
    Ok(())
}

pub(super) fn validate_replacement_text(
    find: &str,
    replacement: &str,
) -> Result<(), crate::model::UiError> {
    if find.is_empty() || find.contains('\n') || find.contains('\r') {
        return Err(crate::model::UiError::State(
            "find text must be a nonempty, single-line literal".to_owned(),
        ));
    }
    if replacement.contains('\n') || replacement.contains('\r') {
        return Err(crate::model::UiError::State(
            "replacement text must be a single line".to_owned(),
        ));
    }
    Ok(())
}

impl ReplacementReviewBuilder<'_> {
    pub(super) fn append_hit(
        &mut self,
        hit: mneme_notes::search::Hit,
    ) -> Result<(), crate::model::UiError> {
        let note = hit.note;
        let source = replacement_hit_source(self.index, &note)?;
        let after = source.replace(self.find, self.replacement);
        if after == source {
            return Ok(());
        }
        ensure_replacement_note_is_clean(self.drafts, &note)?;
        self.reserve_source_bytes((source.len(), after.len()))?;
        self.collect_changes(&note, (source, &after))?;
        self.sources.push(replace::ReplacementSource {
            document: note.document,
            title: note.title,
            path: note.path,
            before: source.to_owned(),
            after,
        });
        Ok(())
    }

    fn reserve_source_bytes(&mut self, sizes: (usize, usize)) -> Result<(), crate::model::UiError> {
        let (before, after) = sizes;
        self.source_bytes = self
            .source_bytes
            .saturating_add(before)
            .saturating_add(after);
        self.ensure_replacement_capacity()
    }

    fn ensure_replacement_capacity(&self) -> Result<(), crate::model::UiError> {
        if self.source_bytes > REPLACEMENT_SOURCE_BYTE_LIMIT {
            return Err(crate::model::UiError::State(
                "replace preview exceeds its 8 MiB source bound".to_owned(),
            ));
        }
        if self.sources.len() >= mneme_doc::MAX_BATCH_DOCUMENTS {
            return Err(crate::model::UiError::State(format!(
                "replace preview exceeds the {}-note batch bound",
                mneme_doc::MAX_BATCH_DOCUMENTS
            )));
        }
        Ok(())
    }

    fn collect_changes(
        &mut self,
        note: &mneme_notes::vault::NoteSummary,
        texts: (&str, &str),
    ) -> Result<(), crate::model::UiError> {
        let (source, after) = texts;
        // A literal replacement cannot introduce or remove line separators.
        // `lines` keeps LF/CRLF handling, but omits an empty final segment:
        // put it back so deleting the last line's text still gets reviewed.
        let after_lines = after.lines().chain(std::iter::once(""));
        for (line, (before, after)) in source.lines().zip(after_lines).enumerate() {
            if before == after {
                continue;
            }
            self.push_change(note, (line, before, after))?;
        }
        Ok(())
    }

    fn push_change(
        &mut self,
        note: &mneme_notes::vault::NoteSummary,
        change: (usize, &str, &str),
    ) -> Result<(), crate::model::UiError> {
        let (line, before, after) = change;
        if self.changes.len() >= REPLACEMENT_LINE_LIMIT {
            return Err(crate::model::UiError::State(format!(
                "replace preview exceeds its {REPLACEMENT_LINE_LIMIT}-line review bound"
            )));
        }
        self.changes.push(replace::ReplacementChange {
            document: note.document,
            title: note.title.clone(),
            path: note.path.clone(),
            line: line.saturating_add(1),
            before: before.to_owned(),
            after: after.to_owned(),
        });
        Ok(())
    }
}

pub(super) fn replacement_hit_source<'a>(
    index: &'a mneme_notes::vault::NoteIndex,
    note: &mneme_notes::vault::NoteSummary,
) -> Result<&'a str, crate::model::UiError> {
    index.source(note.document).ok_or_else(|| {
        crate::model::UiError::State(format!(
            "replace preview could not read {}'s committed source",
            note.title
        ))
    })
}

pub(super) fn require_exhaustive_replacement_search(
    index: &mneme_notes::vault::NoteIndex,
    report: &mneme_notes::search::Report,
) -> Result<(), crate::model::UiError> {
    if report.exhaustive {
        return Ok(());
    }
    let reason = if index.is_truncated() {
        "the vault index reached its note bound"
    } else if !report.skipped.is_empty() {
        "one or more note sources could not be searched"
    } else {
        "the search result bound was reached"
    };
    Err(crate::model::UiError::State(format!(
        "replace preview requires exhaustive search; {reason}"
    )))
}

pub(super) fn ensure_replacement_note_is_clean(
    drafts: &crate::model::views::persistence::DraftStore,
    note: &mneme_notes::vault::NoteSummary,
) -> Result<(), crate::model::UiError> {
    let inventory = drafts.discover(note.document);
    if !inventory.complete {
        return Err(crate::model::UiError::State(format!(
            "replace refused for {}: its draft inventory is incomplete",
            note.title
        )));
    }
    if !inventory.candidates.is_empty() || note.pending_draft {
        return Err(crate::model::UiError::State(format!(
            "replace refused for {}: it has unsaved changes (draft)",
            note.title
        )));
    }
    Ok(())
}

/// The links panel's mention scan has not run for this index yet.
pub(super) fn pending_mentions(
    index: &mneme_notes::vault::NoteIndex,
    document: mneme_core::RecordId,
) -> mneme_notes::linking::mentions::ScanReport {
    mneme_notes::linking::mentions::ScanReport {
        target: document,
        occurrences: Vec::new(),
        scanned: 0,
        total_in_scope: index.total(),
        skipped: Vec::new(),
        truncated: false,
        exhaustive: false,
    }
}

pub(super) fn validate_replacement_preview(
    preview: &replace::ReplacementPreview,
) -> Result<(), crate::model::UiError> {
    ensure_replacement_review_present(preview)?;
    ensure_replacement_review_bounded(preview)?;
    Ok(())
}

pub(super) fn ensure_replacement_review_present(
    preview: &replace::ReplacementPreview,
) -> Result<(), crate::model::UiError> {
    if preview.sources.is_empty() || preview.changes.is_empty() {
        return Err(crate::model::UiError::State(
            "replace review has no changes".to_owned(),
        ));
    }
    Ok(())
}

pub(super) fn ensure_replacement_review_bounded(
    preview: &replace::ReplacementPreview,
) -> Result<(), crate::model::UiError> {
    if preview.sources.len() > mneme_doc::MAX_BATCH_DOCUMENTS
        || preview.changes.len() > REPLACEMENT_LINE_LIMIT
    {
        return Err(crate::model::UiError::State(
            "replace review exceeds its committed bounds".to_owned(),
        ));
    }
    if replacement_source_bytes(preview) > REPLACEMENT_SOURCE_BYTE_LIMIT {
        return Err(crate::model::UiError::State(
            "replace review exceeds its committed source bound".to_owned(),
        ));
    }
    Ok(())
}

pub(super) fn replacement_source_bytes(preview: &replace::ReplacementPreview) -> usize {
    preview.sources.iter().fold(0_usize, |total, source| {
        total
            .saturating_add(source.before.len())
            .saturating_add(source.after.len())
    })
}

pub(super) fn verify_replacement_revision(
    metadata: &crate::model::views::ViewMetadata,
    scope: &mneme_core::ScopeId,
    base_revision: mneme_core::WorkspaceRevisionId,
    preview: &replace::ReplacementPreview,
) -> Result<(), crate::model::UiError> {
    if metadata.revision != preview.metadata.revision
        || metadata.generation != preview.metadata.generation
        || metadata.scope != *scope
        || base_revision != metadata.revision
    {
        return Err(crate::model::UiError::Conflict(
            "the vault changed after the replacement review; preview it again".to_owned(),
        ));
    }
    Ok(())
}

pub(super) fn replacement_commit_inputs(
    root: &std::path::Path,
    index: &mneme_notes::vault::NoteIndex,
    drafts: &crate::model::views::persistence::DraftStore,
    preview: &replace::ReplacementPreview,
) -> Result<ReplacementCommitInputs, crate::model::UiError> {
    let mut inputs = ReplacementCommitInputs {
        documents: Vec::with_capacity(preview.sources.len()),
        originals: Vec::with_capacity(preview.sources.len()),
    };
    for source in &preview.sources {
        let (document, original) = replacement_commit_input(root, index, drafts, source)?;
        inputs.documents.push(document);
        inputs.originals.push(original);
    }
    Ok(inputs)
}

pub(super) fn replacement_commit_input(
    root: &std::path::Path,
    index: &mneme_notes::vault::NoteIndex,
    drafts: &crate::model::views::persistence::DraftStore,
    source: &replace::ReplacementSource,
) -> Result<(mneme_doc::BatchDocument, (String, Vec<u8>)), crate::model::UiError> {
    let note = index.note(source.document).ok_or_else(|| {
        crate::model::UiError::Conflict(format!(
            "{} is no longer in the reviewed vault index",
            source.title
        ))
    })?;
    if note.path != source.path
        || note.title != source.title
        || index.source(source.document) != Some(source.before.as_str())
    {
        return Err(crate::model::UiError::Conflict(format!(
            "{} changed after the replacement review; preview it again",
            source.title
        )));
    }
    ensure_replacement_note_is_clean(drafts, note)?;
    let current =
        mneme_store::payload::read_working_file(root, &source.path)?.ok_or_else(|| {
            crate::model::UiError::Conflict(format!(
                "{} has no managed working file; sync the folder and preview again",
                source.title
            ))
        })?;
    if current != source.before.as_bytes() {
        return Err(crate::model::UiError::Conflict(format!(
            "{}'s working file differs from its committed source; sync and preview again",
            source.title
        )));
    }
    Ok((
        mneme_doc::BatchDocument {
            path: source.path.clone(),
            title: Some(source.title.clone()),
            document_id: Some(source.document),
        },
        (source.path.clone(), current),
    ))
}

pub(super) fn replacement_batch_request(
    actor: &str,
    scope: &mneme_core::ScopeId,
    base_revision: mneme_core::WorkspaceRevisionId,
    preview: &replace::ReplacementPreview,
    documents: Vec<mneme_doc::BatchDocument>,
) -> mneme_doc::BatchImportRequest {
    let capacity = preview.sources.iter().fold(0_usize, |total, source| {
        total
            .saturating_add(3 * std::mem::size_of::<u64>())
            .saturating_add(mneme_core::RecordId::LENGTH.saturating_mul(2))
            .saturating_add(source.path.len())
            .saturating_add(source.after.len())
    });
    let mut fingerprint = Vec::with_capacity(capacity);
    for source in &preview.sources {
        append_fingerprint_field(&mut fingerprint, source.document.to_hex().as_bytes());
        append_fingerprint_field(&mut fingerprint, source.path.as_bytes());
        append_fingerprint_field(&mut fingerprint, source.after.as_bytes());
    }
    let digest = mneme_core::ContentDigest::of_source_bytes(&fingerprint);
    mneme_doc::BatchImportRequest {
        actor: actor.to_owned(),
        scope: scope.clone(),
        base_revision,
        idempotency_key: format!(
            "ui-search-replace-{}-{}",
            base_revision.to_hex(),
            digest.to_hex()
        ),
        documents,
        policy: import_policy(),
        render_config: import_render_config(),
    }
}

pub(super) fn append_fingerprint_field(fingerprint: &mut Vec<u8>, value: &[u8]) {
    // Source and path bounds keep every field well below u64::MAX.
    let length = (value.len() as u64).to_be_bytes();
    fingerprint.extend_from_slice(&length);
    fingerprint.extend_from_slice(value);
}

pub(super) fn stage_replacement_files(
    root: &std::path::Path,
    originals: &[(String, Vec<u8>)],
    sources: &[replace::ReplacementSource],
) -> Result<(), crate::model::UiError> {
    for (position, source) in sources.iter().enumerate() {
        if let Err(error) =
            mneme_store::payload::publish_working_file(root, &source.path, source.after.as_bytes())
        {
            let rollback = restore_replacement_files(root, originals, sources, position + 1);
            return Err(crate::model::UiError::State(match rollback {
                Some(rollback) => format!(
                    "could not stage {} for replacement: {error}; rollback also failed: {rollback}",
                    source.path
                ),
                None => format!("could not stage {} for replacement: {error}", source.path),
            }));
        }
    }
    Ok(())
}

pub(super) fn commit_replacement_batch(
    workspace: &mut mneme_store::Workspace,
    request: mneme_doc::BatchImportRequest,
    root: &std::path::Path,
    originals: &[(String, Vec<u8>)],
    sources: &[replace::ReplacementSource],
) -> Result<mneme_core::WorkspaceRevisionId, crate::model::UiError> {
    let outcome = mneme_doc::Documents::new(workspace).import_working_files(request.clone());
    let revisions = match outcome {
        Ok(revisions) => revisions,
        Err(error) if crate::model::may_have_committed(&error) => {
            match mneme_doc::Documents::new(workspace).import_working_files(request) {
                Ok(revisions) => revisions,
                Err(retry) => {
                    return Err(crate::model::UiError::State(format!(
                        "replace commit result is uncertain; staged files were kept for recovery: {retry}"
                    )));
                }
            }
        }
        Err(error) => {
            let rollback = restore_replacement_files(root, originals, sources, originals.len());
            return Err(crate::model::UiError::State(match rollback {
                Some(rollback) => format!(
                    "replace was not committed: {error}; restoring staged files also failed: {rollback}"
                ),
                None => format!("replace was not committed: {error}"),
            }));
        }
    };
    revisions
        .first()
        .map(|revision| revision.workspace_revision)
        .ok_or_else(|| {
            crate::model::UiError::State(
                "replace batch committed without a revision receipt".to_owned(),
            )
        })
}

/// Restore only files that still contain this operation's staged bytes.
pub(super) fn restore_replacement_files(
    root: &std::path::Path,
    originals: &[(String, Vec<u8>)],
    sources: &[replace::ReplacementSource],
    count: usize,
) -> Option<String> {
    let bounded_count = count.min(originals.len()).min(sources.len());
    let mut failures = Vec::with_capacity(bounded_count);
    for position in (0..bounded_count).rev() {
        let (path, before) = &originals[position];
        let after = &sources[position].after;
        match mneme_store::payload::read_working_file(root, path) {
            Ok(Some(current)) if current == after.as_bytes() => {
                if let Err(error) = mneme_store::payload::publish_working_file(root, path, before) {
                    failures.push(format!("{path}: {error}"));
                }
            }
            Ok(Some(current)) if current == *before => {}
            Ok(_) => failures.push(format!(
                "{path}: working file changed during rollback and was kept"
            )),
            Err(error) => failures.push(format!("{path}: {error}")),
        }
    }
    (!failures.is_empty()).then(|| failures.join("; "))
}

/// The document policy notes are imported under.
pub(super) fn import_policy() -> mneme_doc::DocumentPolicy {
    mneme_doc::DocumentPolicy {
        allowed_roots: vec![String::new()],
        max_depth: 8,
        max_inputs: 64,
        max_total_source_bytes: DOCUMENT_SOURCE_BYTE_LIMIT,
        max_expanded_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

/// The preview configuration notes are imported under.
pub(super) fn import_render_config() -> mneme_doc::RenderConfig {
    mneme_doc::RenderConfig {
        version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
        include_entity_metadata: true,
        max_output_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

/// The idempotency key for creating one note from exact source bytes.
pub(super) fn created_source_key(
    source: &creation::SourceAtPath<'_>,
    base: mneme_core::WorkspaceRevisionId,
    bytes: &[u8],
) -> String {
    let digest = mneme_core::ContentDigest::of_source_bytes(bytes);
    let path_digest = mneme_core::ContentDigest::of_source_bytes(source.path.as_bytes());
    format!(
        "ui-create-{}-{}-{}",
        path_digest.to_hex(),
        base.to_hex(),
        digest.to_hex()
    )
}

/// Paths whose newest publication is still pending or failed: their files may
/// hold bytes older than the committed source, so a sync does not read them as
/// edits.
pub(super) fn unpublished_paths(
    workspace: &mneme_store::Workspace,
) -> Result<std::collections::BTreeSet<String>, crate::model::UiError> {
    // Later intents replace earlier ones for the same path.
    let newest: std::collections::BTreeMap<String, mneme_store::PublicationState> = workspace
        .publication_intents()?
        .into_iter()
        .map(|intent| (intent.path, intent.state))
        .collect();
    Ok(newest
        .into_iter()
        .filter(|(_, state)| {
            matches!(
                state,
                mneme_store::PublicationState::Pending | mneme_store::PublicationState::Failed
            )
        })
        .map(|(path, _)| path)
        .collect())
}

/// The labels of the revision one note catalog was read from.
pub(super) fn catalog_metadata(
    key: &mneme_notes::ports::CatalogKey,
) -> crate::model::views::ViewMetadata {
    crate::model::views::ViewMetadata {
        revision: key.revision,
        generation: key.generation,
        scope: key.scope.clone(),
        schema_version: mneme_core::wire::PRODUCTION_SCHEMA_VERSION,
        rule_version: crate::model::views::VIEW_RULE_VERSION.to_owned(),
        index_version: crate::model::views::VIEW_INDEX_VERSION.to_owned(),
    }
}

pub(super) fn finish_replacement_review(
    review: ReplacementReviewBuilder<'_>,
    query: String,
) -> Result<replace::ReplacementPreview, crate::model::UiError> {
    if review.sources.is_empty() {
        return Err(crate::model::UiError::State(
            "no matching text was found in the searched notes".to_owned(),
        ));
    }
    Ok(replace::ReplacementPreview {
        metadata: catalog_metadata(review.index.key()),
        query,
        find: review.find.to_owned(),
        replacement: review.replacement.to_owned(),
        changes: review.changes,
        sources: review.sources,
    })
}

/// Whether retention has forgotten one document identity.
pub(super) fn is_forgotten(
    suppressions: &[mneme_store::RetentionSuppression],
    document: mneme_core::RecordId,
) -> bool {
    suppressions.iter().any(|suppression| {
        suppression.target == document
            && suppression.revision.is_none()
            && suppression.mode == mneme_store::SuppressionMode::Forgotten
    })
}

pub(super) fn is_history_revision_forgotten(
    suppressions: &[mneme_store::RetentionSuppression],
    record: &mneme_core::RecordEnvelope,
) -> bool {
    suppressions.iter().any(|suppression| {
        suppression.target == record.record_id
            && suppression
                .revision
                .is_none_or(|revision| revision == record.revision_id)
            && suppression.mode == mneme_store::SuppressionMode::Forgotten
    })
}

pub(super) fn read_history_page(
    vault: &Vault,
    document: mneme_core::RecordId,
    before_sequence: Option<u64>,
) -> Result<revisions::NoteHistoryPage, crate::model::UiError> {
    let workspace = vault.open_workspace_handle()?;
    let head = crate::model::points::HeadPin::capture(&workspace)?;
    let suppressions = workspace.active_suppressions()?;
    let Some(current) = history_current_document(vault, &workspace, &suppressions, document)?
    else {
        check_history_head(&workspace, &head)?;
        return Ok(empty_history_page(&head));
    };
    read_history_page_entries(
        vault,
        HistorySnapshot {
            workspace,
            head,
            suppressions,
            current,
        },
        before_sequence,
    )
}

/// The current document view history reads from, unless it is forgotten.
pub(super) fn history_current_document(
    vault: &Vault,
    workspace: &mneme_store::Workspace,
    suppressions: &[mneme_store::RetentionSuppression],
    document: mneme_core::RecordId,
) -> Result<Option<mneme_doc::DocumentView>, crate::model::UiError> {
    if is_forgotten(suppressions, document) {
        return Ok(None);
    }
    let Some(record) = history_record(workspace, document)? else {
        return Ok(None);
    };
    if record.scope != vault.scope {
        return Err(crate::model::UiError::Denied);
    }
    let current = mneme_doc::DocumentView::parse(record)?;
    if is_history_revision_forgotten(suppressions, &current.record) {
        return Ok(None);
    }
    Ok(Some(current))
}

/// The current record naming one document, if it is present and not forgotten.
pub(super) fn history_record(
    workspace: &mneme_store::Workspace,
    document: mneme_core::RecordId,
) -> Result<Option<mneme_core::RecordEnvelope>, crate::model::UiError> {
    match workspace.current_record(document) {
        Ok(record) => Ok(record),
        Err(mneme_store::Failure::RetentionSuppressed { .. }) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn read_history_page_entries(
    vault: &Vault,
    history: HistorySnapshot,
    before_sequence: Option<u64>,
) -> Result<revisions::NoteHistoryPage, crate::model::UiError> {
    let page = history_commit_page(&history, before_sequence)?;
    history_page_result(vault, history, page)
}

/// One history page result for a revision page read at this pinned head.
pub(super) fn history_page_result(
    vault: &Vault,
    mut history: HistorySnapshot,
    page: mneme_store::RecordRevisionCommitPage,
) -> Result<revisions::NoteHistoryPage, crate::model::UiError> {
    let Some(entries) = history_page_entries(vault, &mut history, page.entries)? else {
        check_history_head(&history.workspace, &history.head)?;
        return Ok(empty_history_page(&history.head));
    };
    let page_fields = (page.has_more, page.next_before_sequence);
    check_history_head(&history.workspace, &history.head)?;
    Ok(history_page(page_fields, entries, &history.head))
}

/// The committed revisions of one note at this read's pinned head.
pub(super) fn history_commit_page(
    history: &HistorySnapshot,
    before_sequence: Option<u64>,
) -> Result<mneme_store::RecordRevisionCommitPage, crate::model::UiError> {
    let cursor = history_page_cursor(&history.head, before_sequence);
    history
        .workspace
        .record_revision_commits(history.current.record.record_id, cursor)
        .map_err(crate::model::UiError::from)
}

pub(super) fn history_page_cursor(
    head: &crate::model::points::HeadPin,
    before_sequence: Option<u64>,
) -> Option<u64> {
    before_sequence.or_else(|| head.sequence.checked_add(1))
}

/// Retained revisions, their sources, and the current source's size.
pub(super) fn history_page_entries(
    vault: &Vault,
    history: &mut HistorySnapshot,
    records: Vec<mneme_store::RecordRevisionCommit>,
) -> Result<Option<Vec<revisions::NoteHistoryEntry>>, crate::model::UiError> {
    let retained = retained_history(history, &vault.scope, records)?;
    let reader = HistorySourceReader::open_for_page(history, &vault.scope, &retained.pins)?;
    let Some(current_bytes) = reader.source_bytes(history.current.source)? else {
        return Ok(None);
    };
    Ok(Some(history_entries(
        retained.documents,
        &reader,
        history_byte_size(current_bytes.len())?,
    )?))
}

pub(super) fn retained_history(
    history: &HistorySnapshot,
    scope: &mneme_core::ScopeId,
    records: Vec<mneme_store::RecordRevisionCommit>,
) -> Result<RetainedHistoryDocuments, crate::model::UiError> {
    let mut retained =
        history_documents(records, history.head.sequence, scope, &history.suppressions)?;
    retained
        .pins
        .push((history.current.source, history.head.sequence));
    Ok(retained)
}

/// One history page DTO for a revision page and its retained entries.
pub(super) fn history_page(
    fields: (bool, Option<u64>),
    entries: Vec<revisions::NoteHistoryEntry>,
    head: &crate::model::points::HeadPin,
) -> revisions::NoteHistoryPage {
    let (has_more, next_before_sequence) = fields;
    revisions::NoteHistoryPage {
        entries,
        has_more,
        next_before_sequence,
        revision: head.revision,
        generation: head.generation,
    }
}

pub(super) fn history_documents(
    records: Vec<mneme_store::RecordRevisionCommit>,
    snapshot_sequence: u64,
    scope: &mneme_core::ScopeId,
    suppressions: &[mneme_store::RetentionSuppression],
) -> Result<RetainedHistoryDocuments, crate::model::UiError> {
    let mut documents = Vec::with_capacity(records.len());
    let mut pins = Vec::with_capacity(records.len());
    for entry in records {
        if entry.commit.sequence > snapshot_sequence
            || is_history_revision_forgotten(suppressions, &entry.record)
        {
            continue;
        }
        if &entry.record.scope != scope {
            return Err(crate::model::UiError::Denied);
        }
        let document = mneme_doc::DocumentView::parse(entry.record.clone())?;
        pins.push((document.source, entry.commit.sequence));
        documents.push((entry, document));
    }
    Ok(RetainedHistoryDocuments { documents, pins })
}

pub(super) fn history_entries(
    documents: Vec<(mneme_store::RecordRevisionCommit, mneme_doc::DocumentView)>,
    reader: &HistorySourceReader,
    current_size: i64,
) -> Result<Vec<revisions::NoteHistoryEntry>, crate::model::UiError> {
    let mut entries = Vec::with_capacity(documents.len());
    for (entry, document) in documents {
        if let Some(retained) = history_entry(entry, document, reader, current_size)? {
            entries.push(retained);
        }
    }
    Ok(entries)
}

/// One retained history entry, unless its revision is forgotten or unreadable.
pub(super) fn history_entry(
    entry: mneme_store::RecordRevisionCommit,
    document: mneme_doc::DocumentView,
    reader: &HistorySourceReader,
    current_size: i64,
) -> Result<Option<revisions::NoteHistoryEntry>, crate::model::UiError> {
    if reader.is_forgotten(&entry.record) {
        return Ok(None);
    }
    let Some(source) = reader.source_bytes(document.source)? else {
        return Ok(None);
    };
    let size = history_byte_size(source.len())?;
    let current_minus_revision_bytes = current_size.checked_sub(size).ok_or_else(|| {
        crate::model::UiError::State("history source size change overflows".to_owned())
    })?;
    Ok(Some(revisions::NoteHistoryEntry {
        revision: entry.commit.revision,
        sequence: entry.commit.sequence,
        actor: entry.commit.actor,
        committed_at_ns: entry.commit.committed_at_ns,
        current_minus_revision_bytes,
    }))
}

pub(super) fn read_history_source(
    vault: &Vault,
    document: mneme_core::RecordId,
    sequence: u64,
) -> Result<HistorySourceRead, crate::model::UiError> {
    let workspace = vault.open_workspace_handle()?;
    let head = crate::model::points::HeadPin::capture(&workspace)?;
    let suppressions = workspace.active_suppressions()?;
    let current = history_current_document(vault, &workspace, &suppressions, document)?
        .ok_or_else(history_source_unavailable)?;
    read_history_source_entry(
        vault,
        HistorySnapshot {
            workspace,
            head,
            suppressions,
            current,
        },
        sequence,
    )
}

pub(super) fn read_history_source_entry(
    vault: &Vault,
    history: HistorySnapshot,
    sequence: u64,
) -> Result<HistorySourceRead, crate::model::UiError> {
    let HistorySnapshot {
        workspace,
        head,
        suppressions,
        current,
    } = history;
    let page =
        workspace.record_revision_commits(current.record.record_id, sequence.checked_add(1))?;
    let entry = page
        .entries
        .into_iter()
        .find(|entry| entry.commit.sequence == sequence)
        .ok_or_else(history_source_unavailable)?;
    if entry.record.scope != vault.scope
        || is_history_revision_forgotten(&suppressions, &entry.record)
    {
        return Err(history_source_unavailable());
    }
    let previous = mneme_doc::DocumentView::parse(entry.record)?;
    let pins = [(current.source, head.sequence), (previous.source, sequence)];
    let reader = HistorySourceReader::open(&workspace, &head, &vault.scope, &pins, suppressions)?;
    if reader.source_bytes(current.source)?.is_none() {
        return Err(history_source_unavailable());
    }
    let source = reader
        .source_bytes(previous.source)?
        .ok_or_else(history_source_unavailable)?;
    let text = String::from_utf8(source).map_err(|_| {
        crate::model::UiError::State("history source is not valid UTF-8".to_owned())
    })?;
    check_history_head(&workspace, &head)?;
    Ok(HistorySourceRead {
        text,
        revision: head.revision,
        generation: head.generation,
    })
}

pub(super) fn history_source_unavailable() -> crate::model::UiError {
    crate::model::UiError::State("history source is no longer retained".to_owned())
}

pub(super) fn empty_history_page(
    head: &crate::model::points::HeadPin,
) -> revisions::NoteHistoryPage {
    revisions::NoteHistoryPage {
        entries: Vec::new(),
        has_more: false,
        next_before_sequence: None,
        revision: head.revision,
        generation: head.generation,
    }
}

pub(super) fn history_byte_size(size: usize) -> Result<i64, crate::model::UiError> {
    i64::try_from(size).map_err(|_| {
        crate::model::UiError::State(
            "history source size is outside the supported range".to_owned(),
        )
    })
}

pub(super) fn check_history_head(
    workspace: &mneme_store::Workspace,
    head: &crate::model::points::HeadPin,
) -> Result<(), crate::model::UiError> {
    if !head.is_current(workspace)? {
        return Err(crate::model::UiError::Conflict(
            "workspace changed while note history was read; reload history".to_owned(),
        ));
    }
    Ok(())
}

pub(super) struct HistorySourceRead {
    pub(super) text: String,
    pub(super) revision: mneme_core::WorkspaceRevisionId,
    pub(super) generation: u64,
}

pub(super) struct HistorySnapshot {
    pub(super) workspace: mneme_store::Workspace,
    pub(super) head: crate::model::points::HeadPin,
    pub(super) suppressions: Vec<mneme_store::RetentionSuppression>,
    pub(super) current: mneme_doc::DocumentView,
}

pub(super) struct RetainedHistoryDocuments {
    pub(super) documents: Vec<(mneme_store::RecordRevisionCommit, mneme_doc::DocumentView)>,
    pub(super) pins: Vec<(mneme_doc::SourcePin, u64)>,
}

pub(super) struct HistorySourceReader {
    pub(super) view: mneme_memory::View,
    pub(super) scope: mneme_core::ScopeId,
}

impl HistorySourceReader {
    pub(super) fn open_for_page(
        history: &mut HistorySnapshot,
        scope: &mneme_core::ScopeId,
        pins: &[(mneme_doc::SourcePin, u64)],
    ) -> Result<Self, crate::model::UiError> {
        Self::open(
            &history.workspace,
            &history.head,
            scope,
            pins,
            std::mem::take(&mut history.suppressions),
        )
    }

    pub(super) fn open(
        workspace: &mneme_store::Workspace,
        head: &crate::model::points::HeadPin,
        scope: &mneme_core::ScopeId,
        pins: &[(mneme_doc::SourcePin, u64)],
        suppressions: Vec<mneme_store::RetentionSuppression>,
    ) -> Result<Self, crate::model::UiError> {
        let mut current_sources = std::collections::BTreeMap::new();
        let mut history = std::collections::BTreeMap::new();
        let mut sequences = std::collections::BTreeMap::from([(head.revision, head.sequence)]);
        let mut seeds = Vec::with_capacity(pins.len());
        for (pin, sequence) in pins {
            if is_forgotten(&suppressions, pin.source) {
                continue;
            }
            seeds.push((pin.source, pin.revision));
            load_history_pin_sources(
                workspace,
                *pin,
                *sequence,
                &mut current_sources,
                &mut history,
                &mut sequences,
            )?;
        }
        crate::model::points::collect_source_ancestry(
            workspace,
            head,
            &seeds,
            &mut current_sources,
            &mut history,
        )?;
        workspace.recheck_generation(head.generation)?;
        let focused = head.focused_snapshot(current_sources.into_values().collect());
        let view = mneme_memory::View::with_retention(
            focused,
            workspace.root(),
            history,
            sequences,
            suppressions,
        )
        .with_access(mneme_memory::Access::Operator);
        Ok(HistorySourceReader {
            view,
            scope: scope.clone(),
        })
    }

    pub(super) fn is_forgotten(&self, record: &mneme_core::RecordEnvelope) -> bool {
        self.view
            .suppression_for(record)
            .is_some_and(|suppression| suppression.mode == mneme_store::SuppressionMode::Forgotten)
    }

    pub(super) fn source_bytes(
        &self,
        pin: mneme_doc::SourcePin,
    ) -> Result<Option<Vec<u8>>, crate::model::UiError> {
        let source = match self.view.source_at(pin.source, pin.revision) {
            Ok(source) => source,
            Err(mneme_memory::EvidenceError::Missing { .. }) => return Ok(None),
            Err(error) => return Err(crate::model::UiError::Engine(error)),
        };
        if source.record.scope != self.scope || self.is_forgotten(&source.record) {
            return Ok(None);
        }
        match self.view.source_status_for(&source)? {
            mneme_memory::SourceStatus::Retained(bytes) => Ok(Some(bytes)),
            mneme_memory::SourceStatus::Pruned
            | mneme_memory::SourceStatus::Erased
            | mneme_memory::SourceStatus::Inaccessible(_) => Ok(None),
            mneme_memory::SourceStatus::Corrupt(_) => Err(crate::model::UiError::State(
                "history source failed its integrity check".to_owned(),
            )),
        }
    }
}

/// Load the current source record and pinned revision commit page for one pin.
pub(super) fn load_history_pin_sources(
    workspace: &mneme_store::Workspace,
    pin: mneme_doc::SourcePin,
    sequence: u64,
    current_sources: &mut std::collections::BTreeMap<
        mneme_core::RecordId,
        mneme_core::RecordEnvelope,
    >,
    history: &mut std::collections::BTreeMap<
        (mneme_core::RecordId, mneme_core::RevisionId),
        mneme_core::RecordEnvelope,
    >,
    sequences: &mut std::collections::BTreeMap<mneme_core::WorkspaceRevisionId, u64>,
) -> Result<(), crate::model::UiError> {
    if !current_sources.contains_key(&pin.source)
        && let Some(record) = history_record(workspace, pin.source)?
        && record.kind == mneme_core::RecordKind::SourceRevision
    {
        current_sources.insert(record.record_id, record);
    }
    if history.contains_key(&(pin.source, pin.revision)) {
        return Ok(());
    }
    let source_page = workspace.record_revision_commits(pin.source, sequence.checked_add(1))?;
    for entry in source_page.entries {
        if entry.commit.sequence <= sequence {
            sequences.insert(entry.commit.revision, entry.commit.sequence);
            history.insert(
                (entry.record.record_id, entry.record.revision_id),
                entry.record,
            );
        }
    }
    Ok(())
}

/// Report a document-layer failure against the note path the reader chose.
pub(super) fn document_error(error: mneme_doc::DocumentError, path: &str) -> crate::model::UiError {
    match error {
        mneme_doc::DocumentError::Conflict(reason) => {
            crate::model::UiError::Conflict(format!("{reason} at {path}"))
        }
        error => error.into(),
    }
}

/// The single publication receipt that must match a newly committed note.
pub(super) fn published_receipt<'a>(
    path: &str,
    revision: &'a mneme_doc::DocumentRevision,
) -> Result<&'a mneme_store::PublicationOutcome, crate::model::UiError> {
    let [publication] = revision.publications.as_slice() else {
        return Err(crate::model::UiError::State(format!(
            "note committed, but there is no single publication receipt for {path}"
        )));
    };
    if publication.path != path || revision.path != path {
        return Err(crate::model::UiError::State(format!(
            "note committed, but the publication receipt does not match {path}"
        )));
    }
    Ok(publication)
}

pub(super) fn created_document(
    path: &str,
    revision: &mneme_doc::DocumentRevision,
) -> Result<mneme_core::RecordId, crate::model::UiError> {
    let publication = published_receipt(path, revision)?;
    match publication.state {
        mneme_store::PublicationState::Published => Ok(revision.document_id),
        mneme_store::PublicationState::Diverged => Err(crate::model::UiError::Conflict(format!(
            "note committed but not published: an external edit was kept at {path}"
        ))),
        state => Err(crate::model::UiError::State(format!(
            "note committed, but publication is {} at {path}",
            state.as_str()
        ))),
    }
}

/// The current committed path, title, and source of a note being moved.
pub(super) struct NoteState {
    pub(super) path: String,
    pub(super) title: String,
    pub(super) source: Vec<u8>,
}

impl From<(String, String, Vec<u8>)> for NoteState {
    fn from((path, title, source): (String, String, Vec<u8>)) -> Self {
        Self {
            path,
            title,
            source,
        }
    }
}

/// One planned note move and the work that must commit with it.
pub(super) struct MovePlan {
    pub(super) current_path: String,
    pub(super) current_title: String,
    pub(super) title: Option<String>,
    pub(super) source: Vec<u8>,
    pub(super) working_root: std::path::PathBuf,
    pub(super) canvas_rewrite: Option<crate::model::canvas::RewritePlan>,
}

/// The committed revision and relink count of one note move.
pub(super) struct CommittedMove {
    pub(super) revision: mneme_doc::DocumentRevision,
    pub(super) relinked: usize,
}

/// Refuse a move that would leave both the title and path unchanged.
pub(super) fn ensure_move_is_changed(
    path: &str,
    state: &NoteState,
    title: Option<&str>,
) -> Result<(), crate::model::UiError> {
    let is_title_changed = title.is_some_and(|title| title != state.title);
    if path == state.path && !is_title_changed {
        return Err(crate::model::UiError::State(
            "title and path are unchanged".to_owned(),
        ));
    }
    Ok(())
}

/// Refuse to overwrite a working file whose bytes differ from the source.
pub(super) fn ensure_move_destination(
    working_root: &std::path::Path,
    path: &str,
    source: &[u8],
) -> Result<(), crate::model::UiError> {
    let destination = working_root.join(path);
    if !destination.exists() {
        return Ok(());
    }
    let existing = std::fs::read(&destination)
        .map_err(|error| crate::model::UiError::Io(error.to_string()))?;
    if existing == source {
        return Ok(());
    }
    Err(crate::model::UiError::Conflict(format!(
        "a working file already exists at {path}"
    )))
}

/// The command identity digest for one intended move.
pub(super) fn move_digest(plan: &MovePlan, path: &str) -> mneme_core::ContentDigest {
    mneme_core::ContentDigest::of_source_bytes(
        format!(
            "{}\u{0}{}\u{0}{path}",
            plan.current_path,
            plan.title.as_deref().unwrap_or_default()
        )
        .as_bytes(),
    )
}

/// Refuse a committed move that did not reach the requested path.
pub(super) fn ensure_move_reached(
    revision: &mneme_doc::DocumentRevision,
    path: &str,
) -> Result<(), crate::model::UiError> {
    if revision.path == path {
        return Ok(());
    }
    Err(crate::model::UiError::Conflict(
        "the committed move did not reach the requested path".to_owned(),
    ))
}

/// Apply a planned canvas rewrite, reporting a committed-but-unpublished move.
pub(super) fn apply_canvas_rewrite(
    rewrite: Option<crate::model::canvas::RewritePlan>,
    path: &str,
) -> Result<(), crate::model::UiError> {
    let Some(rewrite) = rewrite else {
        return Ok(());
    };
    crate::model::canvas::Store::apply_rewrite(rewrite).map_err(|error| {
        crate::model::UiError::State(format!(
            "the move to {path} was committed but canvas references were not fully updated: {error}"
        ))
    })
}

pub(super) fn note_change(
    document: mneme_core::RecordId,
    path: &str,
    title: Option<String>,
    current_title: String,
    revision: mneme_doc::DocumentRevision,
) -> Result<creation::NoteChange, crate::model::UiError> {
    Ok(creation::NoteChange {
        document,
        title: title.unwrap_or(current_title),
        path: path.to_owned(),
        revision: revision.workspace_revision,
        relinked: 0,
    })
}

/// Validate a logical note path for rename, archive, or restore.
pub(super) fn validate_note_path(path: &str) -> Result<String, crate::model::UiError> {
    let path = path.trim().trim_start_matches('/');
    if path.is_empty() {
        return Err(crate::model::UiError::State(
            "note path is required".to_owned(),
        ));
    }
    if path.chars().count() > 300 {
        return Err(crate::model::UiError::State(
            "note path exceeds 300 characters".to_owned(),
        ));
    }
    mneme_store::payload::validate_relative_path(path)
        .map_err(|error| crate::model::UiError::State(error.to_string()))?;
    Ok(path.to_owned())
}

pub(crate) fn validate_title(title: &str) -> Result<String, crate::model::UiError> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    ensure_title_present(&title)?;
    ensure_title_well_formed(&title)?;
    Ok(title)
}

pub(super) fn ensure_title_present(title: &str) -> Result<(), crate::model::UiError> {
    if title.is_empty() {
        return Err(crate::model::UiError::State(
            "note title is required".to_owned(),
        ));
    }
    Ok(())
}

pub(super) fn ensure_title_well_formed(title: &str) -> Result<(), crate::model::UiError> {
    if title.chars().count() > creation::NOTE_TITLE_LIMIT {
        return Err(crate::model::UiError::State(format!(
            "note title exceeds {} characters",
            creation::NOTE_TITLE_LIMIT
        )));
    }
    if title.chars().any(char::is_control) {
        return Err(crate::model::UiError::State(
            "note title cannot contain control characters".to_owned(),
        ));
    }
    Ok(())
}
