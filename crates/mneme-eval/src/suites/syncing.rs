//! Acceptance suite for a folder vault shared by a file-sync tool: copies the
//! tool keeps beside a note are recognised by name, reported with their
//! differences instead of imported, and settled three ways; a note with
//! unsaved changes is not replaced; unfinished git merges are listed; and the
//! per-device workspace is kept out of git and Syncthing.
//!
//! Every case runs the production vault over a real folder: the desktop's
//! folder walk and conflict settling, and the core's scan plan and sync rules.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NamingExpectation {
    /// Each copy path and the note path it belongs to.
    copies: Vec<(String, String)>,
    /// Paths that are notes, not copies.
    notes: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReportExpectation {
    files: Vec<super::folders::File>,
    added: usize,
    /// Each reported copy and its note, in path order.
    conflicts: Vec<(String, String)>,
    /// The first conflict's changed lines, `-` removed and `+` added.
    changed: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SettleExpectation {
    files: Vec<super::folders::File>,
    /// The note path that holds each copy's text after "use the other".
    replaced: (String, String),
    /// The note path kept as it was after "keep this version".
    kept: (String, String),
    /// The path a copy kept as its own note takes.
    renamed: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GuardExpectation {
    files: Vec<super::folders::File>,
    copy: String,
    draft: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MergeExpectation {
    files: Vec<super::folders::File>,
    unmerged: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct IgnoreExpectation {
    files: Vec<super::folders::File>,
    existing: String,
    gitignore: String,
    stignore: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MissingExpectation {
    file: super::folders::File,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "copies-are-recognised-by-name" => naming_case(case),
        "a-sync-reports-copies-instead-of-importing-them" => report_case(case),
        "a-conflict-is-settled-three-ways" => settle_case(case),
        "unsaved-changes-and-other-files-are-not-settled" => guard_case(case),
        "unfinished-merges-are-listed" => merge_case(case),
        "the-workspace-is-kept-out-of-git-and-syncthing" => ignore_case(case),
        "a-missing-file-can-be-restored-or-forgotten" => missing_case(case),
        other => Err(format!("unknown vault sync acceptance case {other}")),
    }
}

/// Folder sync conflicts over the production vault and the core's rules.
pub fn conflicts(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/sync", "vault-sync", run_case)
}

fn naming_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: NamingExpectation = super::ui::decode(case)?;
    for (copy, original) in &expectation.copies {
        let found = mneme_notes::vault::sync::copy_of(copy);
        if found.as_deref() != Some(original.as_str()) {
            return Err(format!("{copy} was read as a copy of {found:?}"));
        }
    }
    for note in &expectation.notes {
        if let Some(original) = mneme_notes::vault::sync::copy_of(note) {
            return Err(format!(
                "the note {note} was taken for a copy of {original}"
            ));
        }
    }
    Ok(())
}

/// The conflicts of a report as (copy, note) pairs.
fn pairs(report: &mneme_desktop::notes::folder::Report) -> Vec<(String, String)> {
    report
        .conflicts
        .iter()
        .map(|item| (item.conflict.copy.clone(), item.conflict.original.clone()))
        .collect()
}

fn report_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ReportExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::folders::opened(&expectation.files)?;
    let report = super::folders::synced(&vault, &mneme_desktop::notes::folder::Scan::empty())?;
    if report.added != expectation.added || pairs(&report) != expectation.conflicts {
        return Err(format!(
            "the sync added {} notes and reported {:?}",
            report.added,
            pairs(&report)
        ));
    }
    let lines = report
        .conflicts
        .first()
        .ok_or("no conflict was reported")?
        .comparison
        .as_ref()
        .map_err(|reason| format!("the first conflict was not compared: {reason}"))?;
    let changed: Vec<String> = lines
        .iter()
        .filter_map(|line| match line.change {
            mneme_notes::vault::sync::Change::Kept => None,
            mneme_notes::vault::sync::Change::Removed => Some(format!("-{}", line.text)),
            mneme_notes::vault::sync::Change::Added => Some(format!("+{}", line.text)),
        })
        .collect();
    if changed != expectation.changed {
        return Err(format!("the changed lines are {changed:?}"));
    }
    Ok(())
}

/// The review token that accompanied a comparison for `copy`.
fn review_of<'a>(
    report: &'a mneme_desktop::notes::folder::Report,
    copy: &str,
) -> Result<&'a mneme_desktop::notes::folder::ConflictReview, String> {
    report
        .conflicts
        .iter()
        .find(|item| item.conflict.copy == copy)
        .and_then(mneme_desktop::notes::folder::Conflicted::review)
        .ok_or_else(|| format!("{copy} was not compared"))
}

fn read(root: &std::path::Path, path: &str) -> Result<String, String> {
    std::fs::read_to_string(root.join(path)).map_err(|error| format!("{path}: {error}"))
}

fn settle_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: SettleExpectation = super::ui::decode(case)?;
    let (_temp, root, vault) = super::folders::opened(&expectation.files)?;
    let report = super::folders::synced(&vault, &mneme_desktop::notes::folder::Scan::empty())?;
    let settled = pairs(&report);
    let [(other, replaced), (current, kept), (both, _)] = settled.as_slice() else {
        return Err(format!("three conflicts were expected, not {settled:?}"));
    };
    let other_text = read(&root, other)?;
    let kept_text = read(&root, kept)?;
    for (copy, resolution) in [
        (other, mneme_desktop::notes::folder::Resolution::UseOther),
        (
            current,
            mneme_desktop::notes::folder::Resolution::KeepCurrent,
        ),
        (both, mneme_desktop::notes::folder::Resolution::KeepBoth),
    ] {
        vault
            .settle_conflict(review_of(&report, copy)?, resolution)
            .map_err(|error| format!("settling {copy}: {error}"))?;
        if root.join(copy).exists() {
            return Err(format!("{copy} is still in the folder"));
        }
    }
    if (replaced, kept) != (&expectation.replaced.0, &expectation.kept.0)
        || read(&root, replaced)? != other_text
        || read(&root, &expectation.replaced.0)? != expectation.replaced.1
        || read(&root, kept)? != kept_text
        || kept_text != expectation.kept.1
    {
        return Err("a settled note does not hold the version kept".to_owned());
    }
    let index = vault.index().map_err(|error| error.to_string())?;
    let committed = index
        .at_path(replaced)
        .and_then(|note| index.source(note.document));
    if committed != Some(other_text.as_str()) {
        return Err(format!("{replaced} committed {committed:?}"));
    }
    let next = super::folders::synced(&vault, &report.scan)?;
    if !next.conflicts.is_empty() || next.added != 1 || !root.join(&expectation.renamed).exists() {
        return Err(format!(
            "after settling, the next sync added {} and reported {:?}",
            next.added,
            pairs(&next)
        ));
    }
    Ok(())
}

fn guard_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: GuardExpectation = super::ui::decode(case)?;
    let (_temp, root, vault) = super::folders::opened(&expectation.files)?;
    let report = super::folders::synced(&vault, &mneme_desktop::notes::folder::Scan::empty())?;
    let review = review_of(&report, &expectation.copy)?;
    let original = mneme_notes::vault::sync::copy_of(review.copy())
        .ok_or("the review did not name a conflict copy")?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let note = index
        .at_path(&original)
        .ok_or("the note was not imported")?
        .document;
    vault
        .open_note(note)
        .and_then(|mut controller| controller.set_draft(expectation.draft.clone()))
        .map_err(|error| error.to_string())?;
    if vault
        .settle_conflict(review, mneme_desktop::notes::folder::Resolution::UseOther)
        .is_ok()
        || !root.join(review.copy()).exists()
    {
        return Err("a note with unsaved changes was replaced".to_owned());
    }
    Ok(())
}

fn merge_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: MergeExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::folders::opened(&expectation.files)?;
    super::folders::synced(&vault, &mneme_desktop::notes::folder::Scan::empty())?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let unmerged: Vec<String> = index
        .unmerged()
        .into_iter()
        .map(|note| note.path.clone())
        .collect();
    if unmerged != expectation.unmerged {
        return Err(format!("the unfinished merges are {unmerged:?}"));
    }
    Ok(())
}

fn ignore_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: IgnoreExpectation = super::ui::decode(case)?;
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let root = temp.path();
    super::folders::write_files(root, &expectation.files)?;
    std::fs::write(root.join(".gitignore"), &expectation.existing)
        .map_err(|error| error.to_string())?;
    let vault =
        mneme_desktop::notes::Vault::ensure_folder(root, "folder-test", super::ui::scope()?)
            .map_err(|error| error.to_string())?;
    if read(root, ".gitignore")? != expectation.gitignore
        || read(root, ".stignore")? != expectation.stignore
    {
        return Err("opening the folder did not preserve and append the ignore rules".to_owned());
    }
    let again = vault
        .ignore_workspace()
        .map_err(|error| error.to_string())?;
    if !again.is_empty() {
        return Err(format!("a second run rewrote {again:?}"));
    }
    Ok(())
}

fn missing_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: MissingExpectation = super::ui::decode(case)?;
    let file = expectation.file;
    let (_temp, root, vault) = super::folders::opened(std::slice::from_ref(&file))?;
    let first = super::folders::synced(&vault, &mneme_desktop::notes::folder::Scan::empty())?;
    let at = root.join(&file.path);
    std::fs::remove_file(&at).map_err(|error| error.to_string())?;
    let report = super::folders::synced(&vault, &first.scan)?;
    let review = report
        .missing
        .first()
        .ok_or("the deleted file was not reported")?;
    let before = vault
        .open_note(review.document())
        .map_err(|error| error.to_string())?
        .state()
        .revision;
    vault
        .restore_missing_file(review)
        .map_err(|error| error.to_string())?;
    let after = vault
        .open_note(review.document())
        .map_err(|error| error.to_string())?
        .state()
        .revision;
    if before != after || read(&root, &file.path)? != file.source {
        return Err("restoration did not preserve the committed bytes and revision".to_owned());
    }
    std::fs::remove_file(&at).map_err(|error| error.to_string())?;
    vault
        .forget_missing_file(review)
        .map_err(|error| error.to_string())?;
    if vault.open_note(review.document()).is_ok() {
        return Err("the forgotten note can still be opened".to_owned());
    }
    Ok(())
}
