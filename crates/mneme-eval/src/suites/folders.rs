//! Acceptance suite for folder vaults: a folder of Markdown or AsciiDoc files
//! opened in place, external edits imported on sync, Mneme's own writes not
//! read back as edits, Obsidian-style links by file name, and refused files
//! reported until they change.
//!
//! Every case runs the production vault over a real folder: the engine's
//! folder workspace, the desktop's folder walk and the core's scan plan.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct File {
    pub(super) path: String,
    pub(super) source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OpenExpectation {
    files: Vec<File>,
    /// Files present in the folder that are not notes.
    ignored: Vec<File>,
    titles: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EditExpectation {
    initial: Vec<File>,
    edits: Vec<File>,
    removed: Vec<String>,
    added: usize,
    changed: usize,
    missing: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SaveExpectation {
    file: File,
    edited: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LinkExpectation {
    files: Vec<File>,
    /// The note whose links are checked.
    from: String,
    /// Each outgoing link: its target and the path it resolves to, if any.
    links: Vec<(String, Option<String>)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RefusalExpectation {
    path: String,
    refused: String,
    fixed: String,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "a-folder-opens-in-place" => open_case(case),
        "external-edits-are-imported" => edit_case(case),
        "own-writes-are-not-imported-again" => save_case(case),
        "obsidian-links-resolve-by-file-name" => link_case(case),
        "a-refused-file-is-reported-until-it-changes" => refusal_case(case),
        other => Err(format!("unknown folder vault acceptance case {other}")),
    }
}

/// Folder vaults over the production vault, walk and scan plan.
pub fn vaults(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/folder-vault", "folder-vaults", run_case)
}

/// A temporary folder holding `files`, opened as a vault.
pub(super) fn opened(
    files: &[File],
) -> Result<
    (
        tempfile::TempDir,
        std::path::PathBuf,
        mneme_desktop::notes::Vault,
    ),
    String,
> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let root = temp.path().join("vault");
    write_files(&root, files)?;
    let vault = mneme_desktop::notes::Vault::ensure_folder(&root, "ui-eval", super::ui::scope()?)
        .map_err(|error| error.to_string())?;
    Ok((temp, root, vault))
}

/// Write each file under `root`, creating its directories.
pub(super) fn write_files(root: &std::path::Path, files: &[File]) -> Result<(), String> {
    for file in files {
        let path = root.join(&file.path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::write(&path, &file.source).map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// One sync from `scan`, failing on any refused file.
pub(super) fn synced(
    vault: &mneme_desktop::notes::Vault,
    scan: &mneme_desktop::notes::folder::Scan,
) -> Result<mneme_desktop::notes::folder::Report, String> {
    vault.sync_folder(scan).map_err(|error| error.to_string())
}

fn open_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: OpenExpectation = super::ui::decode(case)?;
    let (_temp, root, vault) = opened(&expectation.files)?;
    write_files(&root, &expectation.ignored)?;
    if !root.join(mneme_store::FOLDER_WORKSPACE_DIRECTORY).is_dir() {
        return Err("the workspace is not in the folder's .mneme directory".to_owned());
    }
    let report = synced(&vault, &mneme_desktop::notes::folder::Scan::empty())?;
    if report.added != expectation.files.len() || !report.failed.is_empty() {
        return Err(format!("the first sync gave {report:?}"));
    }
    let titles: Vec<String> = vault
        .notes()
        .map_err(|error| error.to_string())?
        .notes
        .into_iter()
        .map(|note| note.title)
        .collect();
    if titles != expectation.titles {
        return Err(format!("the vault lists {titles:?}"));
    }
    for file in &expectation.files {
        let kept =
            std::fs::read_to_string(root.join(&file.path)).map_err(|error| error.to_string())?;
        if kept != file.source {
            return Err(format!("{} changed on open", file.path));
        }
    }
    Ok(())
}

fn edit_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: EditExpectation = super::ui::decode(case)?;
    let (_temp, root, vault) = opened(&expectation.initial)?;
    let first = synced(&vault, &mneme_desktop::notes::folder::Scan::empty())?;
    write_files(&root, &expectation.edits)?;
    for path in &expectation.removed {
        std::fs::remove_file(root.join(path)).map_err(|error| error.to_string())?;
    }
    let report = synced(&vault, &first.scan)?;
    if (report.added, report.changed) != (expectation.added, expectation.changed)
        || !report
            .missing
            .iter()
            .map(|file| file.path())
            .eq(expectation.missing.iter().map(String::as_str))
    {
        return Err(format!("the sync after the edits gave {report:?}"));
    }
    let index = vault.index().map_err(|error| error.to_string())?;
    for edit in &expectation.edits {
        let note = index
            .notes()
            .find(|note| note.path == edit.path)
            .ok_or_else(|| format!("{} is not a note", edit.path))?
            .document;
        let source = vault
            .open_note(note)
            .map_err(|error| error.to_string())?
            .state()
            .source
            .clone();
        if source != edit.source {
            return Err(format!("{} committed {source:?}", edit.path));
        }
    }
    Ok(())
}

fn save_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: SaveExpectation = super::ui::decode(case)?;
    let (_temp, root, vault) = opened(std::slice::from_ref(&expectation.file))?;
    let first = synced(&vault, &mneme_desktop::notes::folder::Scan::empty())?;
    let note = vault
        .notes()
        .map_err(|error| error.to_string())?
        .notes
        .first()
        .map(|note| note.document)
        .ok_or_else(|| "the file was not imported".to_owned())?;
    super::ui::save_note(&vault, note, &expectation.edited)?;
    let written = std::fs::read_to_string(root.join(&expectation.file.path))
        .map_err(|error| error.to_string())?;
    if written != expectation.edited {
        return Err(format!("the save wrote {written:?}"));
    }
    let report = synced(&vault, &first.scan)?;
    if report.added != 0 || report.changed != 0 {
        return Err(format!("the sync after a save gave {report:?}"));
    }
    Ok(())
}

fn link_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: LinkExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = opened(&expectation.files)?;
    synced(&vault, &mneme_desktop::notes::folder::Scan::empty())?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let path_of = |document: mneme_core::RecordId| {
        index
            .note(document)
            .map(|note| note.path.clone())
            .unwrap_or_default()
    };
    let from = index
        .notes()
        .find(|note| note.path == expectation.from)
        .ok_or_else(|| format!("{} is not a note", expectation.from))?
        .document;
    let links: Vec<(String, Option<String>)> = vault
        .links_for(from)
        .map_err(|error| error.to_string())?
        .outgoing
        .into_iter()
        .map(|link| (link.target, link.resolved.map(path_of)))
        .collect();
    if links != expectation.links {
        return Err(format!("the note links {links:?}"));
    }
    Ok(())
}

fn refusal_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: RefusalExpectation = super::ui::decode(case)?;
    let refused = File {
        path: expectation.path.clone(),
        source: expectation.refused.clone(),
    };
    let (_temp, root, vault) = opened(std::slice::from_ref(&refused))?;
    let first = synced(&vault, &mneme_desktop::notes::folder::Scan::empty())?;
    if first.added != 0 || first.failed.len() != 1 || first.failed[0].0 != expectation.path {
        return Err(format!("the refused file gave {first:?}"));
    }
    let again = synced(&vault, &first.scan)?;
    if !again.failed.is_empty() || again.added != 0 {
        return Err(format!(
            "unchanged refused bytes were imported again: {again:?}"
        ));
    }
    // Not retried, but still reported with the first sync's reason until the
    // bytes change.
    if again.refused != first.failed || again.summary().is_none() {
        return Err(format!(
            "the second sync no longer reports the refused file: {again:?}"
        ));
    }
    write_files(
        &root,
        &[File {
            path: expectation.path,
            source: expectation.fixed,
        }],
    )?;
    let fixed = synced(&vault, &again.scan)?;
    if fixed.added != 1 || !fixed.failed.is_empty() || !fixed.refused.is_empty() {
        return Err(format!("the fixed file gave {fixed:?}"));
    }
    Ok(())
}
