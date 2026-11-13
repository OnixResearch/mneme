//! Behavioral document-authoring suites over real workspaces and blobs.
//!
//! Every case declares the documents it writes, the scenario it implements and
//! the expectations it must satisfy; the runner compares those fixture-authored
//! expectations with what `mneme-doc` and the store actually do.

/// One declared scenario: the fixture case id it implements, the expectation
/// name the fixture must declare for it, and the runner comparing the two.
struct Scenario {
    id: &'static str,
    expect: &'static str,
    run: fn(&std::path::Path, &crate::cases::Case) -> Result<(), String>,
}

/// Fixture-authored documents and expectations for a document case.
///
/// Authored inputs (`source`, `secondSource`, `includeSource`) and expected
/// values share one object so a fixture reads as a complete scenario. Unknown
/// members are refused and a scenario requires exactly the members it compares.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Outcome {
    source: Option<String>,
    second_source: Option<String>,
    include_source: Option<String>,
    invalid_source: Option<String>,
    conflict_source: Option<String>,
    unset_source: Option<String>,
    clash_source: Option<String>,
    entity: Option<String>,
    title: Option<String>,
    path: Option<String>,
    moved_path: Option<String>,
    source_unchanged: Option<bool>,
    retired_working_copy: Option<String>,
    anchor: Option<String>,
    anchor_label: Option<String>,
    anchor_span_bytes: Option<String>,
    occurrences: Option<usize>,
    included_identity: Option<bool>,
    preview_contains: Option<Vec<String>>,
    preview_excludes: Option<Vec<String>>,
    preview_diagnostics: Option<Vec<String>>,
    truncated: Option<bool>,
    diagnostic_code: Option<String>,
    stale_error_code: Option<String>,
    binding: Option<String>,
    conflict_entity: Option<String>,
}

fn outcome(case: &crate::cases::Case) -> Result<Outcome, String> {
    let value = case
        .value
        .as_ref()
        .ok_or_else(|| format!("fixture case {} is missing its scenario", case.id))?;
    serde_json::from_value(value.clone())
        .map_err(|error| format!("fixture case {} has an invalid scenario: {error}", case.id))
}

fn need<T>(value: Option<T>, name: &str, case: &crate::cases::Case) -> Result<T, String> {
    value.ok_or_else(|| format!("fixture case {} is missing {name}", case.id))
}

fn record_id(text: &str, case: &crate::cases::Case) -> Result<mneme_core::RecordId, String> {
    mneme_core::RecordId::from_hex(text)
        .map_err(|error| format!("fixture case {} names an invalid id: {error}", case.id))
}

fn scope() -> Result<mneme_core::ScopeId, String> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar")
        .map_err(|error| error.to_owned())
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn store_text(error: mneme_store::Failure) -> String {
    error.to_string()
}

fn document_text(error: mneme_doc::DocumentError) -> String {
    error.to_string()
}

fn render_config() -> mneme_doc::RenderConfig {
    mneme_doc::RenderConfig {
        version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
        include_entity_metadata: true,
        max_output_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

fn policy() -> mneme_doc::DocumentPolicy {
    mneme_doc::DocumentPolicy {
        allowed_roots: vec![String::new()],
        max_depth: 8,
        max_inputs: 64,
        max_total_source_bytes: 4 * 1024 * 1024,
        max_expanded_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

/// The exact name production gives one retirement outcome.
fn retirement_name(retirement: mneme_doc::WorkingCopyRetirement) -> &'static str {
    match retirement {
        mneme_doc::WorkingCopyRetirement::Removed => "removed",
        mneme_doc::WorkingCopyRetirement::Absent => "absent",
        mneme_doc::WorkingCopyRetirement::Diverged => "diverged",
        mneme_doc::WorkingCopyRetirement::Unsupported => "unsupported",
        mneme_doc::WorkingCopyRetirement::Failed => "failed",
    }
}

struct Harness {
    temp: tempfile::TempDir,
    workspace: mneme_store::Workspace,
}

impl Harness {
    /// A workspace holding the fixture entity.
    fn new() -> Result<Self, String> {
        Self::with_entities(&[])
    }

    /// A workspace holding the fixture entity plus the given extra entities.
    fn with_entities(extra: &[mneme_core::RecordId]) -> Result<Self, String> {
        let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
        let mut workspace = mneme_store::Workspace::create(
            temp.path(),
            mneme_store::WorkspaceConfig {
                clock: Box::new(mneme_store::FixedClock::new(
                    mneme_core::Timestamp::from_nanos(1_000),
                )),
                faults: Box::new(mneme_store::NoFaults),
            },
        )
        .map_err(store_text)?;
        let mut records = Vec::with_capacity(extra.len().saturating_add(1));
        records.push(mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: mneme_core::fixtures::entity_id(),
            revision_id: rev(0x0b),
            predecessor: None,
            scope: scope()?,
            payload: mneme_core::fixtures::entity().payload,
        });
        for (index, entity) in extra.iter().enumerate() {
            let byte = u8::try_from(index)
                .map_err(|_| "the suite supports at most 255 extra entities".to_owned())?;
            records.push(mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Entity,
                record_id: *entity,
                revision_id: rev(0x0c_u8.wrapping_add(byte)),
                predecessor: None,
                scope: scope()?,
                payload: mneme_core::fixtures::entity().payload.clone(),
            });
        }
        let base = workspace.current_revision().map_err(store_text)?;
        workspace
            .commit(mneme_store::CommitCommand {
                base,
                actor: "evaluation-runner".to_owned(),
                scope: scope()?,
                idempotency_key: "entity".to_owned(),
                records,
                source_blobs: Vec::new(),
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .map_err(store_text)?;
        Ok(Harness { temp, workspace })
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        mneme_store::payload::publish_working_file(self.temp.path(), path, bytes)
            .map_err(store_text)
    }

    fn request(
        &self,
        key: &str,
        document: Option<mneme_core::RecordId>,
        path: &str,
    ) -> Result<mneme_doc::ImportRequest, String> {
        Ok(mneme_doc::ImportRequest {
            actor: "evaluation-runner".to_owned(),
            scope: scope()?,
            base_revision: self.workspace.current_revision().map_err(store_text)?,
            idempotency_key: key.to_owned(),
            document_id: document,
            path: path.to_owned(),
            title: None,
            policy: policy(),
            render_config: render_config(),
        })
    }

    fn import(
        &mut self,
        request: mneme_doc::ImportRequest,
    ) -> Result<mneme_doc::DocumentRevision, String> {
        mneme_doc::Documents::new(&mut self.workspace)
            .import_working_file(request)
            .map_err(document_text)
    }

    fn source_bytes(&mut self, document: mneme_core::RecordId) -> Result<Vec<u8>, String> {
        mneme_doc::Documents::new(&mut self.workspace)
            .source_bytes(document)
            .map_err(document_text)
    }
}

/// Compare the diagnostic codes a refused candidate reports.
fn refuses_with(
    case: &crate::cases::Case,
    expected: &str,
    diagnostics: &[mneme_doc::Diagnostic],
) -> Result<(), String> {
    if diagnostics
        .iter()
        .any(|diagnostic| diagnostic.code == expected)
    {
        return Ok(());
    }
    Err(format!(
        "fixture case {} expects diagnostic {expected}, production reports {}",
        case.id,
        render_diagnostics(diagnostics)
    ))
}

/// Render document diagnostics for a failure detail.
fn render_diagnostics(diagnostics: &[mneme_doc::Diagnostic]) -> String {
    diagnostics
        .iter()
        .map(|diagnostic| {
            format!(
                "{} at {}:{}: {}",
                diagnostic.code, diagnostic.line, diagnostic.column, diagnostic.message
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// The declared import scenarios.
const IMPORT: &[Scenario] = &[
    Scenario {
        id: "exact-source-and-stable-identity",
        expect: "exact-source-and-stable-identity",
        run: exact_source,
    },
    Scenario {
        id: "invalid-external-edit-keeps-prior-source",
        expect: "invalid-external-edit-keeps-prior-source",
        run: invalid_external_edit,
    },
];

/// The declared anchor scenarios.
const ANCHORS: &[Scenario] = &[
    Scenario {
        id: "explicit-anchor-exact-span",
        expect: "explicit-anchor-exact-span",
        run: explicit_anchor,
    },
    Scenario {
        id: "repeated-include-single-provenance",
        expect: "repeated-include-single-provenance",
        run: repeated_include,
    },
];

/// The declared preview scenarios.
const PREVIEW: &[Scenario] = &[
    Scenario {
        id: "sanitized-active-content",
        expect: "sanitized-active-content",
        run: sanitized_active_content,
    },
    Scenario {
        id: "historical-include-uses-pinned-source",
        expect: "historical-include-uses-pinned-source",
        run: historical_include,
    },
];

/// The declared conflict scenarios.
const CONFLICTS: &[Scenario] = &[
    Scenario {
        id: "binding-conflict-and-stale-base-refused",
        expect: "binding-conflict-and-stale-base-refused",
        run: binding_conflict,
    },
    Scenario {
        id: "binding-unset-is-refused",
        expect: "binding-unset-refused",
        run: binding_unset,
    },
    Scenario {
        id: "anchor-conflict-is-refused",
        expect: "anchor-conflict-refused",
        run: anchor_conflict,
    },
];

fn exact_source(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let source = need(expected.source, "source", case)?;
    let path = need(expected.path, "path", case)?;
    let moved_path = need(expected.moved_path, "movedPath", case)?;
    let entity = record_id(&need(expected.entity, "entity", case)?, case)?;
    let mut harness = Harness::new()?;
    harness.write(&path, source.as_bytes())?;
    let first = harness.import(harness.request("import", None, &path)?)?;
    if first.entity != Some(entity) {
        return Err(format!(
            "fixture expects entity {entity}, production bound {:?}",
            first.entity
        ));
    }
    if first.path != path {
        return Err(format!(
            "fixture expects path {path:?}, production reports {:?}",
            first.path
        ));
    }
    if need(expected.source_unchanged, "sourceUnchanged", case)?
        && harness.source_bytes(first.document_id)? != source.as_bytes()
    {
        return Err("import normalized the exact source bytes".to_owned());
    }
    let moved = move_to_path(&mut harness, first.document_id, moved_path.clone())?;
    if moved.document_id != first.document_id || moved.source != first.source {
        return Err("move changed document identity or source".to_owned());
    }
    if moved.path != moved_path {
        return Err(format!(
            "fixture expects the moved path {moved_path:?}, production reports {:?}",
            moved.path
        ));
    }
    if moved.entity != first.entity {
        return Err("move dropped the entity binding".to_owned());
    }
    let committed = mneme_doc::Documents::new(&mut harness.workspace)
        .document(moved.document_id)
        .map_err(document_text)?;
    if let Some(title) = &expected.title
        && &committed.title != title
    {
        return Err(format!(
            "fixture expects title {title:?}, production reports {:?}",
            committed.title
        ));
    }
    if harness.source_bytes(moved.document_id)? != source.as_bytes() {
        return Err("move changed the committed source bytes".to_owned());
    }
    let retired = need(expected.retired_working_copy, "retiredWorkingCopy", case)?;
    let observed = match moved.retired_working_copy {
        Some(retirement) => retirement_name(retirement).to_owned(),
        None => "none".to_owned(),
    };
    if observed != retired {
        return Err(format!(
            "fixture expects retiredWorkingCopy {retired:?}, production reports {observed:?}"
        ));
    }
    moved_path_names_only_moved(&mut harness, first.document_id, &moved_path, &path)
}

/// Move a document to `path` and return the revision the move committed.
fn move_to_path(
    harness: &mut Harness,
    document_id: mneme_core::RecordId,
    path: String,
) -> Result<mneme_doc::DocumentRevision, String> {
    let base = harness.workspace.current_revision().map_err(store_text)?;
    mneme_doc::Documents::new(&mut harness.workspace)
        .move_document(mneme_doc::MoveRequest {
            actor: "evaluation-runner".to_owned(),
            scope: scope()?,
            base_revision: base,
            idempotency_key: "move".to_owned(),
            document_id,
            title: None,
            path,
        })
        .map_err(document_text)
}

/// Check that the moved path names the document and the old path names nothing.
fn moved_path_names_only_moved(
    harness: &mut Harness,
    document_id: mneme_core::RecordId,
    moved_path: &str,
    previous_path: &str,
) -> Result<(), String> {
    let current = mneme_doc::Documents::new(&mut harness.workspace)
        .document_by_path(moved_path)
        .map_err(document_text)?;
    match current {
        Some(view) if view.record.record_id == document_id => {}
        Some(view) => {
            return Err(format!(
                "the moved path resolves to document {:?}",
                view.record.record_id
            ));
        }
        None => return Err("the moved path resolves to no document".to_owned()),
    }
    let previous = mneme_doc::Documents::new(&mut harness.workspace)
        .document_by_path(previous_path)
        .map_err(document_text)?;
    if previous.is_some() {
        return Err("the pre-move path still names a document".to_owned());
    }
    Ok(())
}

fn invalid_external_edit(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let source = need(expected.source, "source", case)?;
    let invalid = need(expected.invalid_source, "invalidSource", case)?;
    let path = need(expected.path, "path", case)?;
    let code = need(expected.diagnostic_code, "diagnosticCode", case)?;
    let mut harness = Harness::new()?;
    harness.write(&path, source.as_bytes())?;
    let first = harness.import(harness.request("first", None, &path)?)?;
    harness.write(&path, invalid.as_bytes())?;
    let request = harness.request("bad", Some(first.document_id), &path)?;
    match mneme_doc::Documents::new(&mut harness.workspace).import_working_file(request) {
        Ok(_) => return Err("fixture requires the invalid external edit to be refused".to_owned()),
        Err(mneme_doc::DocumentError::Diagnostics(diagnostics)) => {
            refuses_with(case, &code, &diagnostics)?;
        }
        Err(error) => {
            return Err(format!(
                "fixture expects a source diagnostic, production reports {}",
                document_text(error)
            ));
        }
    }
    if let Some(unchanged) = expected.source_unchanged {
        if !unchanged {
            return Err(format!(
                "fixture case {} declares sourceUnchanged false, which no scenario implements",
                case.id
            ));
        }
        if harness.source_bytes(first.document_id)? != source.as_bytes() {
            return Err("prior committed source changed".to_owned());
        }
    }
    Ok(())
}

fn explicit_anchor(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let source = need(expected.source, "source", case)?;
    let path = need(expected.path, "path", case)?;
    let name = need(expected.anchor, "anchor", case)?;
    let span_bytes = need(expected.anchor_span_bytes, "anchorSpanBytes", case)?;
    let mut harness = Harness::new()?;
    harness.write(&path, source.as_bytes())?;
    let imported = harness.import(harness.request("anchors", None, &path)?)?;
    let anchors = mneme_doc::Documents::new(&mut harness.workspace)
        .anchors(imported.document_id)
        .map_err(document_text)?;
    if anchors.len() != 1 {
        return Err(format!(
            "fixture expects one explicit anchor, production recorded {}",
            anchors.len()
        ));
    }
    let anchor = anchors
        .first()
        .ok_or_else(|| "the anchors query returned an empty list".to_owned())?;
    if anchor.anchor != name {
        return Err(format!(
            "fixture expects anchor {name:?}, production reports {:?}",
            anchor.anchor
        ));
    }
    if let Some(label) = &expected.anchor_label
        && anchor.label.as_deref() != Some(label.as_str())
    {
        return Err(format!(
            "fixture expects anchor label {label:?}, production reports {:?}",
            anchor.label
        ));
    }
    let span = anchor
        .span
        .ok_or_else(|| "the anchor carries no span".to_owned())?;
    let start = usize::try_from(span.start())
        .map_err(|_| "the anchor span start does not fit this host".to_owned())?;
    let end = usize::try_from(span.end())
        .map_err(|_| "the anchor span end does not fit this host".to_owned())?;
    let excerpt = source
        .as_bytes()
        .get(start..=end)
        .ok_or_else(|| "the anchor span lies outside the source".to_owned())?;
    if excerpt != span_bytes.as_bytes() {
        return Err(format!(
            "fixture expects the anchor span to cover {span_bytes:?}, production reports {:?}",
            String::from_utf8_lossy(excerpt)
        ));
    }
    Ok(())
}

fn repeated_include(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let part_source = need(expected.include_source, "includeSource", case)?;
    let root_source = need(expected.source, "source", case)?;
    let path = need(expected.path, "path", case)?;
    let occurrences = need(expected.occurrences, "occurrences", case)?;
    let mut harness = Harness::new()?;
    harness.write(&path, part_source.as_bytes())?;
    let part = harness.import(harness.request("part", None, &path)?)?;
    harness.write("docs/root.adoc", root_source.as_bytes())?;
    let root_document = harness.import(harness.request("root", None, "docs/root.adoc")?)?;
    let candidates = mneme_doc::Documents::new(&mut harness.workspace)
        .extract_proposals(root_document.document_id)
        .map_err(document_text)?;
    let shared = candidates
        .iter()
        .filter(|candidate| candidate.text.contains("Shared sentence"))
        .collect::<Vec<_>>();
    if shared.len() != 1 {
        return Err(format!(
            "fixture expects one shared extraction candidate, production reports {}",
            shared.len()
        ));
    }
    let candidate = shared
        .first()
        .ok_or_else(|| "the extraction query returned an empty list".to_owned())?;
    if candidate.occurrences.len() != occurrences {
        return Err(format!(
            "fixture expects {occurrences} include occurrences, production reports {}",
            candidate.occurrences.len()
        ));
    }
    if need(expected.included_identity, "includedIdentity", case)?
        && candidate.source != part.source
    {
        return Err("included extraction lost its origin provenance".to_owned());
    }
    Ok(())
}

fn sanitized_active_content(
    _root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let expected = outcome(case)?;
    let source = need(expected.source, "source", case)?;
    let path = need(expected.path, "path", case)?;
    let mut harness = Harness::new()?;
    harness.write(&path, source.as_bytes())?;
    let imported = harness.import(harness.request("safe", None, &path)?)?;
    let preview = mneme_doc::Documents::new(&mut harness.workspace)
        .preview(imported.document_id, None, render_config())
        .map_err(document_text)?;
    for needle in need(expected.preview_excludes, "previewExcludes", case)? {
        if preview.html.contains(needle.as_str()) {
            return Err(format!(
                "the restricted preview contains {needle:?}, which the fixture forbids"
            ));
        }
    }
    for needle in need(expected.preview_contains, "previewContains", case)? {
        if !preview.html.contains(needle.as_str()) {
            return Err(format!(
                "the restricted preview is missing {needle:?}, which the fixture requires"
            ));
        }
    }
    for code in need(expected.preview_diagnostics, "previewDiagnostics", case)? {
        if !preview
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == code)
        {
            return Err(format!(
                "the preview does not report the required diagnostic {code:?}"
            ));
        }
    }
    if let Some(truncated) = expected.truncated
        && truncated != preview.truncated
    {
        return Err(format!(
            "fixture expects truncated {truncated}, production reports {}",
            preview.truncated
        ));
    }
    Ok(())
}

fn historical_include(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let first_source = need(expected.include_source, "includeSource", case)?;
    let second_source = need(expected.second_source, "secondSource", case)?;
    let root_source = need(expected.source, "source", case)?;
    let path = need(expected.path, "path", case)?;
    let mut harness = Harness::new()?;
    harness.write(&path, first_source.as_bytes())?;
    let part = harness.import(harness.request("part", None, &path)?)?;
    harness.write("docs/root.adoc", root_source.as_bytes())?;
    let root_document = harness.import(harness.request("root", None, "docs/root.adoc")?)?;
    let old_revision = root_document.workspace_revision;
    harness.write(&path, second_source.as_bytes())?;
    harness.import(harness.request("part-2", Some(part.document_id), &path)?)?;
    let historical = mneme_doc::Documents::new(&mut harness.workspace)
        .preview(
            root_document.document_id,
            Some(old_revision),
            render_config(),
        )
        .map_err(document_text)?;
    for needle in need(expected.preview_contains, "previewContains", case)? {
        if !historical.html.contains(needle.as_str()) {
            return Err(format!(
                "the historical preview is missing {needle:?}, which the fixture requires"
            ));
        }
    }
    for needle in need(expected.preview_excludes, "previewExcludes", case)? {
        if historical.html.contains(needle.as_str()) {
            return Err(format!(
                "the historical preview contains {needle:?}, which the fixture forbids"
            ));
        }
    }
    if let Some(truncated) = expected.truncated
        && truncated != historical.truncated
    {
        return Err(format!(
            "fixture expects truncated {truncated}, production reports {}",
            historical.truncated
        ));
    }
    Ok(())
}

fn binding_conflict(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let valid = need(expected.source, "source", case)?;
    let conflict = need(expected.conflict_source, "conflictSource", case)?;
    let path = need(expected.path, "path", case)?;
    let code = need(expected.diagnostic_code, "diagnosticCode", case)?;
    let stale_code = need(expected.stale_error_code, "staleErrorCode", case)?;
    let binding = record_id(&need(expected.binding, "binding", case)?, case)?;
    let second = record_id(
        &need(expected.conflict_entity, "conflictEntity", case)?,
        case,
    )?;
    let mut harness = Harness::with_entities(&[second])?;
    harness.write(&path, valid.as_bytes())?;
    let first = harness.import(harness.request("first", None, &path)?)?;
    if first.entity != Some(binding) {
        return Err(format!(
            "fixture expects binding {binding}, production reports {:?}",
            first.entity
        ));
    }
    harness.write("docs/conflict.adoc", conflict.as_bytes())?;
    refuse_conflicting_candidate(&mut harness, "docs/conflict.adoc", &code, case)?;
    let committed = mneme_doc::Documents::new(&mut harness.workspace)
        .document(first.document_id)
        .map_err(document_text)?;
    if committed.entity != Some(binding) || committed.path.as_deref() != Some(path.as_str()) {
        return Err("the refused candidate changed the committed binding or path".to_owned());
    }
    if harness.source_bytes(first.document_id)? != valid.as_bytes() {
        return Err("the refused candidate changed the committed source bytes".to_owned());
    }
    harness.write(
        &path,
        need(expected.second_source, "secondSource", case)?.as_bytes(),
    )?;
    let second_revision =
        harness.import(harness.request("second", Some(first.document_id), &path)?)?;
    if second_revision.document_id != first.document_id {
        return Err("an update changed the document identity".to_owned());
    }
    let mut stale = harness.request("stale", Some(first.document_id), &path)?;
    stale.base_revision = first.workspace_revision;
    refuse_stale_base(&mut harness, stale, &stale_code)
}

/// Validate the conflicting candidate and require the declared diagnostic code.
fn refuse_conflicting_candidate(
    harness: &mut Harness,
    path: &str,
    code: &str,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let candidate = harness.request("conflict", None, path)?;
    let validated = match mneme_doc::Documents::new(&mut harness.workspace)
        .validate_working_file(candidate)
    {
        Ok(validated) => validated,
        Err(mneme_doc::DocumentError::Diagnostics(diagnostics)) => {
            return Err(format!(
                "fixture requires a validated candidate carrying {code}, production refused with {}",
                render_diagnostics(&diagnostics)
            ));
        }
        Err(error) => {
            return Err(format!(
                "fixture requires a validated candidate, production reports {}",
                document_text(error)
            ));
        }
    };
    if validated.valid {
        return Err("fixture requires the conflicting binding to be invalid".to_owned());
    }
    refuses_with(case, code, &validated.diagnostics)
}

/// Import an update based on a stale revision and require the declared refusal.
fn refuse_stale_base(
    harness: &mut Harness,
    request: mneme_doc::ImportRequest,
    stale_code: &str,
) -> Result<(), String> {
    match mneme_doc::Documents::new(&mut harness.workspace).import_working_file(request) {
        Ok(_) => Err("fixture requires the stale base to be refused".to_owned()),
        Err(mneme_doc::DocumentError::Store(error)) => {
            let observed = match &error {
                mneme_store::Failure::StaleBase { .. } => "stale-base",
                mneme_store::Failure::IdempotencyConflict { .. } => "idempotency-conflict",
                _ => "other",
            };
            if observed != stale_code {
                return Err(format!(
                    "fixture expects {stale_code:?}, production refused with {observed:?}"
                ));
            }
            Ok(())
        }
        Err(error) => Err(format!(
            "fixture expects a store refusal, production reports {}",
            document_text(error)
        )),
    }
}

fn binding_unset(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let source = need(expected.unset_source, "unsetSource", case)?;
    let path = need(expected.path, "path", case)?;
    let code = need(expected.diagnostic_code, "diagnosticCode", case)?;
    refuse_candidate(case, &source, &path, &code)
}

fn anchor_conflict(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expected = outcome(case)?;
    let source = need(expected.clash_source, "clashSource", case)?;
    let path = need(expected.path, "path", case)?;
    let code = need(expected.diagnostic_code, "diagnosticCode", case)?;
    refuse_candidate(case, &source, &path, &code)
}

/// Validate one candidate and require the declared diagnostic code.
fn refuse_candidate(
    case: &crate::cases::Case,
    source: &str,
    path: &str,
    code: &str,
) -> Result<(), String> {
    let mut harness = Harness::new()?;
    harness.write(path, source.as_bytes())?;
    let candidate = harness.request("candidate", None, path)?;
    let validated = mneme_doc::Documents::new(&mut harness.workspace)
        .validate_working_file(candidate)
        .map_err(document_text)?;
    if validated.valid {
        return Err(format!(
            "fixture case {} requires the candidate to be invalid",
            case.id
        ));
    }
    refuses_with(case, code, &validated.diagnostics)
}

fn load_and_run(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
    suite: &str,
    capability: &str,
    scenarios: &[Scenario],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for fixture in fixtures {
        crate::suites::typedrecords::reject_unknown_case_keys(&fixture.path).map_err(
            |message| crate::HarnessError::Fixture {
                path: fixture.path.clone(),
                message,
            },
        )?;
        let cases = crate::suites::load_cases(&fixture.path, &fixture.entry.suite)?;
        outcomes.reserve(cases.len() + scenarios.len());
        for case in cases {
            let Some(scenario) = scenarios.iter().find(|scenario| scenario.id == case.id) else {
                outcomes.push(crate::summary::CaseOutcome::failed(
                    &case.id,
                    format!("no scenario is declared for case id {:?}", case.id),
                ));
                continue;
            };
            if case.expect != scenario.expect {
                outcomes.push(crate::summary::CaseOutcome::failed(
                    &case.id,
                    format!(
                        "fixture declares expectation {:?} but this case implements {:?}",
                        case.expect, scenario.expect
                    ),
                ));
                continue;
            }
            seen.insert(scenario.id);
            outcomes.push(crate::suites::finish(&case, (scenario.run)(root, &case)));
        }
    }
    // One failure row per declared scenario at most: reserve before the loop so
    // the collection cannot grow past the declared scenario count.
    outcomes.reserve(scenarios.len());
    for scenario in scenarios {
        if !seen.contains(scenario.id) {
            outcomes.push(crate::summary::CaseOutcome::failed(
                scenario.id,
                "no fixture case implements this declared scenario".to_owned(),
            ));
        }
    }
    Ok(crate::summary::SuiteOutcome::from_cases(
        suite, capability, outcomes,
    ))
}

/// Import and exact-source suite.
pub fn import(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "documents/import",
        "document-authoring",
        IMPORT,
    )
}

/// Anchors and extraction provenance suite.
pub fn anchors(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "documents/anchors",
        "document-authoring",
        ANCHORS,
    )
}

/// Restricted preview and include pinning suite.
pub fn preview(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "documents/preview",
        "document-authoring",
        PREVIEW,
    )
}

/// Conflict and stale-base suite.
pub fn conflicts(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "documents/conflicts",
        "document-authoring",
        CONFLICTS,
    )
}
