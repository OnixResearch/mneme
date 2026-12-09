//! Acceptance suite for the Android companion's one-pane phone shell over a
//! real folder vault whose workspace lives apart from the synced folder.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SyncedNote {
    path: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RoutesExpectation {
    notes: Vec<SyncedNote>,
    routes: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CaptureExpectation {
    notes: Vec<SyncedNote>,
    title: String,
    body: String,
    path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceExpectation {
    notes: Vec<SyncedNote>,
    folder_entries: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SearchExpectation {
    notes: Vec<SyncedNote>,
    query: String,
    hits: usize,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "back-returns-through-each-phone-route" => routes_case(case),
        "capture-writes-a-note-file-into-the-synced-folder" => capture_case(case),
        "workspace-stays-outside-the-synced-folder" => workspace_case(case),
        "search-and-inbox-work-in-the-phone-layout" => search_case(case),
        other => Err(format!("unknown companion acceptance case {other}")),
    }
}

/// The phone shell's routes, capture, search and Inbox over production code.
pub fn run(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/companion", "android-companion", run_case)
}

/// A synced folder holding `notes`, a separate directory for workspaces, and
/// the phone shell opened over them.
pub(super) struct Opened {
    folder: tempfile::TempDir,
    workspaces: tempfile::TempDir,
    pub(super) shell: mneme_desktop::shell::mobile::State,
}

pub(super) fn open(notes: &[SyncedNote]) -> Result<Opened, String> {
    let folder = tempfile::tempdir().map_err(|error| error.to_string())?;
    let workspaces = tempfile::tempdir().map_err(|error| error.to_string())?;
    for note in notes {
        std::fs::write(folder.path().join(&note.path), &note.text)
            .map_err(|error| error.to_string())?;
    }
    let shell = mneme_desktop::shell::mobile::State::open_folder(folder.path(), workspaces.path());
    let listed = shell.listing().map(|listing| listing.total);
    if listed != Some(notes.len()) {
        return Err(format!(
            "the phone listed {listed:?} notes of {}; status {:?}",
            notes.len(),
            shell.status()
        ));
    }
    Ok(Opened {
        folder,
        workspaces,
        shell,
    })
}

pub(super) fn route_name(route: mneme_desktop::shell::mobile::Route) -> &'static str {
    match route {
        mneme_desktop::shell::mobile::Route::Access => "Access",
        mneme_desktop::shell::mobile::Route::List => "List",
        mneme_desktop::shell::mobile::Route::Note => "Note",
        mneme_desktop::shell::mobile::Route::Details => "Details",
        mneme_desktop::shell::mobile::Route::Search => "Search",
        mneme_desktop::shell::mobile::Route::Capture => "Capture",
        mneme_desktop::shell::mobile::Route::Inbox => "Inbox",
        mneme_desktop::shell::mobile::Route::Proposal => "Proposal",
        mneme_desktop::shell::mobile::Route::Ink => "Ink",
        mneme_desktop::shell::mobile::Route::MediaCapture => "MediaCapture",
        mneme_desktop::shell::mobile::Route::Media => "Media",
        mneme_desktop::shell::mobile::Route::Exchange => "Exchange",
        mneme_desktop::shell::mobile::Route::Sync => "Sync",
    }
}

fn routes_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: RoutesExpectation = super::ui::decode(case)?;
    let mut opened = open(&expected.notes)?;
    let document = opened
        .shell
        .listing()
        .and_then(|listing| listing.notes.first())
        .map(|note| note.document)
        .ok_or_else(|| "the phone listed no note to open".to_owned())?;
    let steps = [
        mneme_desktop::shell::mobile::Message::OpenNote(document),
        mneme_desktop::shell::mobile::Message::ShowDetails,
        mneme_desktop::shell::mobile::Message::Back,
        mneme_desktop::shell::mobile::Message::Back,
    ];
    let mut routes = Vec::with_capacity(steps.len());
    for step in steps {
        opened.shell.update(step);
        routes.push(route_name(opened.shell.route()).to_owned());
    }
    if routes != expected.routes || !opened.shell.is_root_route() {
        return Err(format!("the phone went through {routes:?}"));
    }
    Ok(())
}

fn capture_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: CaptureExpectation = super::ui::decode(case)?;
    let mut opened = open(&expected.notes)?;
    opened
        .shell
        .update(mneme_desktop::shell::mobile::Message::StartCapture);
    opened
        .shell
        .update(mneme_desktop::shell::mobile::Message::CaptureTitle(
            expected.title.clone(),
        ));
    opened
        .shell
        .update(mneme_desktop::shell::mobile::Message::CaptureEdit(
            iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(
                std::sync::Arc::new(expected.body.clone()),
            )),
        ));
    opened
        .shell
        .update(mneme_desktop::shell::mobile::Message::SaveCapture);
    let written = std::fs::read_to_string(opened.folder.path().join(&expected.path))
        .map_err(|error| format!("the capture wrote no {}: {error}", expected.path))?;
    if written != expected.body {
        return Err(format!("the captured file holds {written:?}"));
    }
    let listed = opened.shell.listing().map(|listing| listing.total);
    if listed != Some(expected.notes.len().saturating_add(1)) {
        return Err(format!(
            "the phone lists {listed:?} notes after the capture"
        ));
    }
    Ok(())
}

fn workspace_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: WorkspaceExpectation = super::ui::decode(case)?;
    let opened = open(&expected.notes)?;
    let mut entries = std::fs::read_dir(opened.folder.path())
        .map_err(|error| error.to_string())?
        .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    entries.sort();
    if entries != expected.folder_entries {
        return Err(format!("the synced folder holds {entries:?}"));
    }
    let ledgers = std::fs::read_dir(opened.workspaces.path())
        .map_err(|error| error.to_string())?
        .filter_map(Result::ok)
        .filter(|entry| entry.path().join(mneme_store::LEDGER_FILE).is_file())
        .count();
    if ledgers != 1 {
        return Err(format!("{ledgers} workspaces hold a ledger in app storage"));
    }
    Ok(())
}

fn search_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: SearchExpectation = super::ui::decode(case)?;
    let mut opened = open(&expected.notes)?;
    opened
        .shell
        .update(mneme_desktop::shell::mobile::Message::OpenSearch);
    opened
        .shell
        .update(mneme_desktop::shell::mobile::Message::SearchInput(
            expected.query.clone(),
        ));
    opened
        .shell
        .update(mneme_desktop::shell::mobile::Message::RunSearch);
    let hits = opened
        .shell
        .search_results()
        .map(|search| search.hits.len());
    if hits != Some(expected.hits) {
        return Err(format!("the phone search found {hits:?} notes"));
    }
    opened
        .shell
        .update(mneme_desktop::shell::mobile::Message::Back);
    opened
        .shell
        .update(mneme_desktop::shell::mobile::Message::OpenInbox);
    if opened.shell.route() != mneme_desktop::shell::mobile::Route::Inbox
        || opened.shell.inbox().is_none()
    {
        return Err(format!(
            "the Inbox did not open on the phone; status {:?}",
            opened.shell.status()
        ));
    }
    Ok(())
}
