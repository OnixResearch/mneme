//! Bounded filesystem walking and committed graph-import reports.

const FILE_LIMIT: usize = 10_000;
const DEPTH_LIMIT: usize = 16;
const TOTAL_BYTE_LIMIT: u64 = 64 * 1024 * 1024;
const FILE_BYTE_LIMIT: u64 = 8 * 1024 * 1024;
const REPORT_FAILURE_RESERVE: usize = 280;

struct Discovery {
    files: Vec<mneme_notes::vault::imports::SourceFile>,
    omitted: Vec<mneme_notes::vault::imports::Omitted>,
    entry_count: usize,
    total_bytes: u64,
}

impl Default for Discovery {
    fn default() -> Self {
        Discovery {
            files: Vec::with_capacity(FILE_LIMIT),
            omitted: Vec::with_capacity(FILE_LIMIT),
            entry_count: 0,
            total_bytes: 0,
        }
    }
}

/// The effectful result is the committed report note, which the desktop opens.
impl crate::notes::Vault {
    /// Convert one export tree, import its notes, and commit a report note.
    pub fn ingest_graph(
        &self,
        kind: mneme_notes::vault::imports::SourceKind,
        directory: &std::path::Path,
    ) -> Result<mneme_core::RecordId, crate::model::UiError> {
        let discovered = discover(kind, directory)?;
        let batch = match kind {
            mneme_notes::vault::imports::SourceKind::Logseq => {
                mneme_notes::vault::imports::logseq(discovered.files)
            }
            mneme_notes::vault::imports::SourceKind::Notion => {
                mneme_notes::vault::imports::notion(discovered.files)
            }
        }
        .map_err(crate::model::UiError::State)?;
        if !report_fits(&batch.report, batch.notes.len(), &discovered.omitted) {
            return Err(crate::model::UiError::State(
                "the import report would exceed the maximum note size; no notes were imported"
                    .to_owned(),
            ));
        }
        let report = self.commit_batch(batch, discovered.omitted)?;
        let source = report.to_markdown();
        let revision = self.index()?.key().revision.to_hex();
        let slug = match kind {
            mneme_notes::vault::imports::SourceKind::Logseq => "logseq",
            mneme_notes::vault::imports::SourceKind::Notion => "notion",
        };
        let path = format!("imports/{slug}-report-{revision}.md");
        let title = format!("{} import report", kind.label());
        self.commit_source(&title, &path, &source)
    }

    fn commit_batch(
        &self,
        batch: mneme_notes::vault::imports::Batch,
        omitted: Vec<mneme_notes::vault::imports::Omitted>,
    ) -> Result<mneme_notes::vault::imports::Report, crate::model::UiError> {
        let mut imported = Vec::with_capacity(batch.notes.len());
        let mut failures = Vec::with_capacity(batch.notes.len());
        for note in &batch.notes {
            match self.commit_source(&note.title, &note.path, &note.source) {
                Ok(_) => imported.push(note.path.clone()),
                Err(error) => failures.push(mneme_notes::vault::imports::Failure {
                    source_path: note.source_path.clone(),
                    reason: bounded_reason(&error.to_string()),
                }),
            }
        }
        let report = batch.report.with_results(&imported, failures, omitted);
        Ok(report)
    }

    /// Commit already-converted source at an explicit logical path.
    pub fn commit_source(
        &self,
        title: &str,
        path: &str,
        source: &str,
    ) -> Result<mneme_core::RecordId, crate::model::UiError> {
        let title = crate::notes::validate_title(title)?;
        let path = crate::notes::validate_note_path(path)?;
        if source.len() as u64 > mneme_store::payload::MAX_WORKING_FILE_BYTES {
            return Err(crate::model::UiError::State(format!(
                "{path} is larger than a note may be"
            )));
        }
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        crate::notes::ensure_available(&path, &mut workspace)?;
        let base = workspace.current_revision()?;
        let digest = mneme_core::ContentDigest::of_source_bytes(source.as_bytes());
        let working = mneme_store::payload::working_directory(&self.root)?.join(&path);
        let mut needs_working_file_cleanup = false;
        match std::fs::read(&working) {
            Ok(bytes) if bytes == source.as_bytes() => {}
            Ok(_) => {
                return Err(crate::model::UiError::Conflict(format!(
                    "a working file already exists at {path}"
                )));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                mneme_store::payload::publish_working_file(&self.root, &path, source.as_bytes())
                    .map_err(|error| crate::model::UiError::Io(error.to_string()))?;
                needs_working_file_cleanup = true;
            }
            Err(error) => return Err(crate::model::UiError::Io(error.to_string())),
        }
        let request = mneme_doc::ImportRequest {
            actor: self.actor.clone(),
            scope: self.scope.clone(),
            base_revision: base,
            idempotency_key: format!("ui-import-{}-{}-{}", path, base.to_hex(), digest.to_hex()),
            document_id: None,
            path: path.clone(),
            title: Some(title),
            policy: crate::notes::import_policy(),
            render_config: crate::notes::import_render_config(),
        };
        let result = mneme_doc::Documents::new(&mut workspace).import_working_file(request.clone());
        let result = match result {
            Err(error) if crate::model::may_have_committed(&error) => {
                mneme_doc::Documents::new(&mut workspace).import_working_file(request)
            }
            other => other,
        };
        match result {
            Ok(revision) if revision.path == path => Ok(revision.document_id),
            Ok(_) => Err(crate::model::UiError::Conflict(
                "the imported note was not committed at its own path".to_owned(),
            )),
            Err(error) => {
                if needs_working_file_cleanup {
                    #[allow(unknown_lints, ignored_result)]
                    // Best-effort cleanup after the import failure is reported.
                    let _ = std::fs::remove_file(&working);
                }
                Err(error.into())
            }
        }
    }
}

fn discover(
    kind: mneme_notes::vault::imports::SourceKind,
    directory: &std::path::Path,
) -> Result<Discovery, crate::model::UiError> {
    let root = std::fs::canonicalize(directory)
        .map_err(|error| crate::model::UiError::Io(error.to_string()))?;
    if !root.is_dir() {
        return Err(crate::model::UiError::State(format!(
            "{} is not a folder",
            directory.display()
        )));
    }
    let mut discovery = Discovery::default();
    walk(&root, &root, 0, kind, &mut discovery)?;
    discovery
        .files
        .sort_by(|left, right| left.path.cmp(&right.path));
    discovery
        .omitted
        .sort_by(|left, right| left.source_path.cmp(&right.source_path));
    Ok(discovery)
}

fn walk(
    root: &std::path::Path,
    directory: &std::path::Path,
    depth: usize,
    kind: mneme_notes::vault::imports::SourceKind,
    discovery: &mut Discovery,
) -> Result<(), crate::model::UiError> {
    if depth > DEPTH_LIMIT {
        return record_omitted(
            root,
            directory,
            "directory nesting limit reached",
            discovery,
        );
    }
    let entries = std::fs::read_dir(directory)
        .map_err(|error| crate::model::UiError::Io(error.to_string()))?;
    let mut paths = Vec::with_capacity(FILE_LIMIT.saturating_mul(4));
    for entry in entries {
        discovery.entry_count = discovery.entry_count.saturating_add(1);
        if discovery.entry_count > FILE_LIMIT.saturating_mul(4) {
            return Err(crate::model::UiError::State(format!(
                "import tree exceeds the {}-entry limit",
                FILE_LIMIT.saturating_mul(4)
            )));
        }
        paths.push(
            entry
                .map_err(|error| crate::model::UiError::Io(error.to_string()))?
                .path(),
        );
    }
    paths.sort();
    for path in paths {
        inspect(root, &path, depth, kind, discovery)?;
    }
    Ok(())
}

fn inspect(
    root: &std::path::Path,
    path: &std::path::Path,
    depth: usize,
    kind: mneme_notes::vault::imports::SourceKind,
    discovery: &mut Discovery,
) -> Result<(), crate::model::UiError> {
    let relative = relative_string(root, path);
    let file_type = std::fs::symlink_metadata(path)
        .map_err(|error| crate::model::UiError::Io(error.to_string()))?
        .file_type();
    if file_type.is_symlink() {
        return record_omitted(root, path, "symbolic links are not followed", discovery);
    }
    if file_type.is_dir() {
        if is_metadata_directory(path) {
            return record_omitted(
                root,
                path,
                "repository or Mneme metadata is not imported",
                discovery,
            );
        }
        return walk(root, path, depth.saturating_add(1), kind, discovery);
    }
    if !file_type.is_file() {
        return record_omitted(root, path, "not a regular file", discovery);
    }
    if let Some(reason) = unsupported_reason(kind, &relative) {
        return record_omitted(root, path, reason, discovery);
    }
    read_source(root, path, &relative, discovery)
}

fn unsupported_reason(
    kind: mneme_notes::vault::imports::SourceKind,
    relative: &str,
) -> Option<&'static str> {
    match kind {
        mneme_notes::vault::imports::SourceKind::Logseq => {
            let is_graph_note = relative.starts_with("pages/") || relative.starts_with("journals/");
            let is_markdown = has_extension(relative, "md");
            if is_graph_note && is_markdown {
                None
            } else {
                Some("only Markdown pages/ and journals/ files are converted")
            }
        }
        mneme_notes::vault::imports::SourceKind::Notion => {
            if has_extension(relative, "md")
                || has_extension(relative, "markdown")
                || has_extension(relative, "csv")
            {
                None
            } else {
                Some("only Markdown pages and CSV databases are converted")
            }
        }
    }
}

fn has_extension(path: &str, extension: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, candidate)| candidate.eq_ignore_ascii_case(extension))
}

fn read_source(
    root: &std::path::Path,
    path: &std::path::Path,
    relative: &str,
    discovery: &mut Discovery,
) -> Result<(), crate::model::UiError> {
    let size = std::fs::metadata(path)
        .map_err(|error| crate::model::UiError::Io(error.to_string()))?
        .len();
    if size > FILE_BYTE_LIMIT {
        return record_omitted(root, path, "file exceeds the 8 MiB input limit", discovery);
    }
    if discovery.files.len() >= FILE_LIMIT {
        return Err(crate::model::UiError::State(format!(
            "import tree exceeds the {FILE_LIMIT}-file limit"
        )));
    }
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            return record_omitted(
                root,
                path,
                &format!("not readable as UTF-8 text: {error}"),
                discovery,
            );
        }
    };
    let text_len = u64::try_from(text.len()).map_err(|_| {
        crate::model::UiError::State("import file size cannot be represented".to_owned())
    })?;
    if text_len > FILE_BYTE_LIMIT {
        return record_omitted(root, path, "file exceeds the 8 MiB input limit", discovery);
    }
    discovery.total_bytes = discovery.total_bytes.saturating_add(text_len);
    if discovery.total_bytes > TOTAL_BYTE_LIMIT {
        return Err(crate::model::UiError::State(
            "import tree exceeds the 64 MiB total input limit".to_owned(),
        ));
    }
    discovery
        .files
        .push(mneme_notes::vault::imports::SourceFile {
            path: relative.to_owned(),
            text,
        });
    Ok(())
}

fn record_omitted(
    root: &std::path::Path,
    path: &std::path::Path,
    reason: &str,
    discovery: &mut Discovery,
) -> Result<(), crate::model::UiError> {
    if discovery.omitted.len() >= FILE_LIMIT {
        return Err(crate::model::UiError::State(format!(
            "import tree has more than {FILE_LIMIT} unimported entries"
        )));
    }
    discovery
        .omitted
        .push(mneme_notes::vault::imports::Omitted {
            source_path: relative_string(root, path),
            reason: reason.to_owned(),
        });
    Ok(())
}

fn relative_string(root: &std::path::Path, path: &std::path::Path) -> String {
    path.strip_prefix(root)
        .ok()
        .and_then(std::path::Path::to_str)
        .map(|relative| relative.replace('\\', "/"))
        .unwrap_or_else(|| "[non-UTF-8 path]".to_owned())
}

fn is_metadata_directory(path: &std::path::Path) -> bool {
    path.file_name()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|name| matches!(name, ".git" | ".mneme"))
}

fn report_fits(
    report: &mneme_notes::vault::imports::Report,
    notes: usize,
    omitted: &[mneme_notes::vault::imports::Omitted],
) -> bool {
    let omitted_bytes = omitted.iter().fold(0usize, |total, entry| {
        total
            .saturating_add(entry.source_path.len())
            .saturating_add(entry.reason.len())
            .saturating_add(8)
    });
    let failure_bytes = report.converted.iter().fold(0usize, |total, entry| {
        total
            .saturating_add(entry.source_path.len())
            .saturating_add(REPORT_FAILURE_RESERVE)
    });
    let report_bytes = report
        .to_markdown()
        .len()
        .saturating_add(failure_bytes)
        .saturating_add(notes.saturating_mul(32))
        .saturating_add(omitted_bytes);
    usize::try_from(mneme_store::payload::MAX_WORKING_FILE_BYTES)
        .is_ok_and(|report_limit| report_bytes <= report_limit)
}

fn bounded_reason(reason: &str) -> String {
    let mut end = reason.len().min(240);
    while !reason.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    reason.get(..end).unwrap_or_default().to_owned()
}
