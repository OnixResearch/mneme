//! Portable archives exercised without reusing the source workspace.

const ID: &str = "workspace/portable";

/// Execute backed-up scope and failure scenarios.
pub fn run(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::super::ui::load_and_run(fixtures, ID, "portable-backup", |case| {
        match case.id.as_str() {
            "committed-records-and-bytes-restore-without-the-origin" => roundtrip(case),
            "a-damaged-archive-never-publishes-a-destination" => damage(),
            other => Err(format!("unknown portable archive case {other}")),
        }
    })
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Expected {
    note_path: String,
    records: u64,
    blobs: u64,
}

fn config() -> mneme_store::WorkspaceConfig {
    super::config(Box::new(mneme_store::NoFaults))
}

fn export(
    path: &std::path::Path,
) -> Result<mneme_store::portability::PortableExportReport, String> {
    let (origin, mut workspace) = super::fresh(Box::new(mneme_store::NoFaults))?;
    let scope = super::scope()?;
    commit_portable_seed(&mut workspace, &scope)?;
    let report = workspace
        .export_portable(path, &scope)
        .map_err(super::store_text)?;
    drop(workspace);
    origin.close().map_err(|error| error.to_string())?;
    Ok(report)
}

fn commit_portable_seed(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<(), String> {
    let payload = super::bodies(
        mneme_core::fixtures::fixture_batch()
            .iter()
            .map(super::draft)
            .collect(),
        vec![mneme_store::SourceBlobDraft::inline(
            mneme_core::fixtures::SOURCE_TEXT.as_bytes().to_vec(),
            mneme_core::Symbol::from("text/asciidoc"),
        )],
        Vec::new(),
    );
    let base = workspace.current_revision().map_err(super::store_text)?;
    workspace
        .commit(super::command(scope, base, "portable-seed", payload))
        .map_err(super::store_text)?;
    Ok(())
}

fn roundtrip(case: &crate::cases::Case) -> Result<(), String> {
    let expected: Expected = super::super::ui::decode(case)?;
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let archive = temp.path().join("cedar.mneme-backup");
    let report = export(&archive)?;
    if report.record_count != expected.records || report.blob_count != expected.blobs {
        return Err(format!(
            "export reported {} records and {} blobs",
            report.record_count, report.blob_count
        ));
    }
    let target = temp.path().join("new");
    let restored = mneme_store::portability::restore(&archive, &target, config())
        .map_err(super::store_text)?;
    if restored.scope != report.scope || restored.blob_count != expected.blobs {
        return Err("restore did not preserve the scope and blob inventory".to_owned());
    }
    let workspace = mneme_store::Workspace::open(&target, config()).map_err(super::store_text)?;
    let snapshot = workspace.snapshot().map_err(super::store_text)?;
    let original = mneme_core::fixtures::fixture_batch();
    if snapshot.records.len() != original.len()
        || !original.iter().all(|prior| {
            snapshot.records.iter().any(|current| {
                current.record_id == prior.record_id
                    && current.revision_id == prior.revision_id
                    && current.kind == prior.kind
                    && current.payload_digest() == prior.payload_digest()
            })
        })
    {
        return Err("restored current records differ from the original revisions".to_owned());
    }
    let bytes = std::fs::read(target.join("working").join(expected.note_path))
        .map_err(|error| error.to_string())?;
    if bytes != mneme_core::fixtures::SOURCE_TEXT.as_bytes() {
        return Err("working file does not hold the original committed bytes".to_owned());
    }
    Ok(())
}

fn damage() -> Result<(), String> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let archive = temp.path().join("bad.mneme-backup");
    export(&archive)?;
    let mut bytes = std::fs::read(&archive).map_err(|error| error.to_string())?;
    let tail = bytes
        .last_mut()
        .ok_or_else(|| "archive is empty".to_owned())?;
    *tail ^= 1;
    std::fs::write(&archive, bytes).map_err(|error| error.to_string())?;
    let target = temp.path().join("new");
    match mneme_store::portability::restore(&archive, &target, config()) {
        Err(mneme_store::Failure::PortableArchive(message))
            if message.contains("checksum") && !target.exists() =>
        {
            Ok(())
        }
        other => Err(format!(
            "damaged archive should report the checksum and publish nothing, got {other:?}"
        )),
    }
}
