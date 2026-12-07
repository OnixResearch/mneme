//! Plugins in the window: the panel where the reader grants and revokes each
//! plugin's capabilities for this vault, the palette commands, view layouts
//! and imports of granted plugins, run off the UI thread, and the edits that
//! wait in the Inbox until the reader accepts or rejects them.

use super::*;

/// Files one plugin import reads at most.
const PICKED_LIMIT: usize = 64;
/// Bytes of one picked file at most.
const PICKED_BYTE_LIMIT: u64 = 8 * 1024 * 1024;
/// Bytes of all picked files together at most.
const PICKED_TOTAL_LIMIT: usize = 32 * 1024 * 1024;
/// Changed lines an Inbox card shows at most.
const SHOWN_CHANGES: usize = 6;

/// What the window keeps about plugins.
#[derive(Default)]
pub(super) struct Hosting {
    pub(super) shelf: mneme_desktop::notes::workers::plugins::Shelf,
    pub(super) grants: std::collections::BTreeMap<String, mneme_notes::vault::plugins::Grant>,
    pub(super) pending: Vec<mneme_desktop::notes::workers::plugins::Proposed>,
    pub(super) is_panel_open: bool,
    /// The capabilities ticked in the panel, by plugin name.
    pub(super) chosen:
        std::collections::BTreeMap<String, Vec<mneme_notes::vault::plugins::Capability>>,
    /// Plugin views by definition: the request each was laid out from, and
    /// how far it got.
    pub(super) layouts: std::collections::BTreeMap<String, (String, Laying)>,
    /// The views revision the layouts were last scheduled for.
    pub(super) views_seen: Option<u64>,
    /// The index whose sources the waiting edits were last compared with.
    pub(super) index_seen: Option<std::sync::Arc<mneme_notes::vault::NoteIndex>>,
    /// How many times the window dropped its note index because the
    /// workspace withheld it or its view was superseded, shared with every
    /// running call through its [`Lease`]: a call is handed no request or
    /// note from the index once the count moves past the one it was
    /// dispatched at, counting a drop waits for a copy in flight, and the
    /// call's answer is discarded, since it may hold note text read from the
    /// dropped index.
    ///
    /// [`Lease`]: mneme_desktop::notes::workers::plugins::Lease
    pub(super) withholdings: std::sync::Arc<std::sync::RwLock<u64>>,
    /// The status line the last command answer wrote. It may quote note
    /// text read from the index, so dropping the index clears it while it
    /// is still shown.
    pub(super) said: Option<String>,
    pub(super) import: Option<ImportForm>,
    pub(super) review: Option<ImportReview>,
    pub(super) message: String,
}

/// How far a plugin view's layout got.
#[derive(Clone, Debug)]
pub(super) enum Laying {
    Running,
    Shown(Vec<mneme_desktop::preview::Block>),
    Failed(String),
}

/// The paths the reader is picking for a plugin import.
pub(super) struct ImportForm {
    pub(super) plugin: String,
    pub(super) paths: String,
}

/// The notes a plugin import would create, waiting for the reader.
pub(super) struct ImportReview {
    pub(super) title: String,
    pub(super) created: Vec<mneme_notes::vault::plugins::Created>,
    pub(super) omitted: Vec<String>,
    pub(super) message: Option<String>,
}

/// What the reader or a finished call asks of the plugin host.
#[derive(Debug, Clone)]
pub(super) enum Action {
    OpenPanel,
    ClosePanel,
    Reload,
    Toggle {
        plugin: String,
        capability: mneme_notes::vault::plugins::Capability,
        is_chosen: bool,
    },
    Grant(String),
    Revoke(String),
    Command {
        plugin: String,
        command: String,
    },
    StartImport(String),
    ImportPaths(String),
    SubmitImport,
    CancelImport,
    ConfirmImport,
    DiscardImport,
    InsertView(String),
    Accept(usize),
    Reject(usize),
    Answered(Box<Answered>),
}

/// A finished call and what it was for.
#[derive(Debug, Clone)]
pub(super) struct Answered {
    plugin: String,
    digest: String,
    call: mneme_notes::vault::plugins::Call,
    /// The call's hold on the index it was handed, taken at dispatch.
    lease: mneme_desktop::notes::workers::plugins::Lease,
    /// The view a layout call laid out, by definition.
    definition: Option<String>,
    /// The request the call answered.
    request: String,
    /// Picked files an import did not pass to the plugin, with the reason.
    omitted: Vec<String>,
    pub(super) result:
        Result<mneme_notes::vault::plugins::Answer, mneme_desktop::notes::workers::plugins::Stop>,
}

/// Read the installed plugins and this vault's grants and waiting edits.
pub(super) fn load(state: &mut State) {
    let shelf = state
        .settings_dir
        .as_deref()
        .map(|settings| {
            mneme_desktop::notes::workers::plugins::discover(
                &mneme_desktop::notes::workers::plugins::directory(settings),
            )
        })
        .unwrap_or_default();
    let grants = state
        .prefs
        .as_ref()
        .map(mneme_desktop::notes::workers::plugins::grants)
        .unwrap_or_default();
    state.plugins.pending = state
        .prefs
        .as_ref()
        .map(mneme_desktop::notes::workers::plugins::pending)
        .unwrap_or_default();
    state.plugins.chosen = shelf
        .installed
        .iter()
        .map(|installed| {
            let kept = grants
                .get(&installed.manifest.name)
                .filter(|grant| grant.digest == installed.digest)
                .map(|grant| grant.capabilities.clone());
            (
                installed.manifest.name.clone(),
                kept.unwrap_or_else(|| installed.manifest.capabilities.clone()),
            )
        })
        .collect();
    state.plugins.shelf = shelf;
    state.plugins.grants = grants;
    state.plugins.layouts.clear();
    state.plugins.views_seen = None;
}

/// Where `installed` stands in this vault.
fn standing_of(
    state: &State,
    installed: &mneme_desktop::notes::workers::plugins::Installed,
) -> mneme_notes::vault::plugins::Standing {
    mneme_notes::vault::plugins::standing(
        &installed.manifest,
        &installed.digest,
        state.plugins.grants.get(&installed.manifest.name),
    )
}

pub(super) fn update(state: &mut State, action: Action) -> iced::Task<Message> {
    match action {
        Action::OpenPanel => {
            load(state);
            state.plugins.is_panel_open = true;
            iced::Task::none()
        }
        Action::ClosePanel => {
            state.plugins.is_panel_open = false;
            iced::Task::none()
        }
        Action::Reload => {
            load(state);
            state.plugins.message = format!(
                "{} plugins installed, {} could not be loaded",
                state.plugins.shelf.installed.len(),
                state.plugins.shelf.unloaded.len()
            );
            iced::Task::none()
        }
        Action::Toggle {
            plugin,
            capability,
            is_chosen,
        } => {
            let chosen = state.plugins.chosen.entry(plugin).or_default();
            chosen.retain(|kept| *kept != capability);
            if is_chosen {
                chosen.push(capability);
            }
            iced::Task::none()
        }
        Action::Grant(plugin) => grant(state, &plugin),
        Action::Revoke(plugin) => keep_grant(state, &plugin, None),
        Action::Command { plugin, command } => run_command(state, &plugin, &command),
        Action::StartImport(plugin) => {
            state.plugins.import = Some(ImportForm {
                plugin,
                paths: String::new(),
            });
            state.plugins.review = None;
            state.plugins.is_panel_open = true;
            iced::Task::none()
        }
        Action::ImportPaths(paths) => {
            if let Some(form) = state.plugins.import.as_mut() {
                form.paths = paths;
            }
            iced::Task::none()
        }
        Action::SubmitImport => submit_import(state),
        Action::CancelImport => {
            state.plugins.import = None;
            iced::Task::none()
        }
        Action::ConfirmImport => confirm_import(state),
        Action::DiscardImport => {
            state.plugins.review = None;
            state.plugins.message = "the import was discarded; nothing was written".to_owned();
            iced::Task::none()
        }
        Action::InsertView(plugin) => {
            let template = format!(
                "```mneme-view\nlayout: plugin\nplugin: {plugin}\nfrom: all\ncolumns: status, due\n```\n"
            );
            navigation::insert_view_block(state, &template)
        }
        Action::Accept(position) => accept(state, position),
        Action::Reject(position) => reject(state, position),
        Action::Answered(answered) => apply_answer(state, *answered),
    }
}

/// Keep the ticked capabilities as the plugin's grant; granting nothing
/// revokes it.
fn grant(state: &mut State, plugin: &str) -> iced::Task<Message> {
    let Some(installed) = state.plugins.shelf.find(plugin) else {
        state.plugins.message = format!("no plugin named {plugin} is installed");
        return iced::Task::none();
    };
    let chosen = state
        .plugins
        .chosen
        .get(plugin)
        .cloned()
        .unwrap_or_default();
    if chosen.is_empty() {
        return keep_grant(state, plugin, None);
    }
    match mneme_notes::vault::plugins::grant(&installed.manifest, &installed.digest, &chosen) {
        Ok(granted) => keep_grant(state, plugin, Some(granted)),
        Err(reason) => {
            state.plugins.message = reason;
            iced::Task::none()
        }
    }
}

fn keep_grant(
    state: &mut State,
    plugin: &str,
    granted: Option<mneme_notes::vault::plugins::Grant>,
) -> iced::Task<Message> {
    let Some(store) = state.prefs.as_mut() else {
        state.plugins.message =
            "there is no configuration directory to keep plugin grants in".to_owned();
        return iced::Task::none();
    };
    if let Err(error) =
        mneme_desktop::notes::workers::plugins::keep_grant(store, plugin, granted.as_ref())
    {
        state.plugins.message = format!("the grant was not kept: {error}");
        return iced::Task::none();
    }
    state.plugins.message = match granted.as_ref() {
        Some(kept) => format!(
            "{plugin} may {}",
            kept.capabilities
                .iter()
                .map(|capability| capability.describe())
                .collect::<Vec<_>>()
                .join(", ")
        ),
        None => format!("{plugin} no longer runs in this vault"),
    };
    match granted {
        Some(kept) => {
            state.plugins.grants.insert(plugin.to_owned(), kept);
        }
        None => {
            state.plugins.grants.remove(plugin);
        }
    }
    state.plugins.layouts.clear();
    state.plugins.views_seen = None;
    iced::Task::none()
}

/// The plugin, its standing and the request for running its palette command
/// `command`, which names the open note when the plugin may read it.
fn command_call(
    state: &mut State,
    plugin: &str,
    command: &str,
) -> Option<(
    mneme_desktop::notes::workers::plugins::Installed,
    mneme_notes::vault::plugins::Standing,
    String,
)> {
    let Some(installed) = state.plugins.shelf.find(plugin).cloned() else {
        state.message = format!("no plugin named {plugin} is installed");
        return None;
    };
    let standing = standing_of(state, &installed);
    let note = state
        .controller
        .as_ref()
        .filter(|_| standing.is_allowed(mneme_notes::vault::plugins::Capability::NotesRead))
        .map(|controller| controller.state().title.clone());
    let request = mneme_desktop::notes::workers::plugins::command_input(command, note.as_deref());
    state.message = format!("{} is running …", installed.manifest.title);
    Some((installed, standing, request))
}

/// A call handed the window's note index, on a lease the next drop of the
/// index revokes.
fn index_request(
    state: &State,
    call: mneme_notes::vault::plugins::Call,
    input: String,
) -> mneme_desktop::notes::workers::plugins::Request {
    mneme_desktop::notes::workers::plugins::Request {
        call,
        input,
        index: state.index.clone(),
        lease: mneme_desktop::notes::workers::plugins::Lease::of(&state.plugins.withholdings),
        limits: mneme_desktop::notes::workers::plugins::Limits::WINDOW,
    }
}

fn run_command(state: &mut State, plugin: &str, command: &str) -> iced::Task<Message> {
    let Some((installed, standing, input)) = command_call(state, plugin, command) else {
        return iced::Task::none();
    };
    let request = index_request(state, mneme_notes::vault::plugins::Call::Command, input);
    spawn(installed, standing, request, None)
}

/// Run the palette command `command` of `plugin` on this thread and apply its
/// answer through `update`, as the background task does.
#[cfg(test)]
pub(super) fn run_command_now(state: &mut State, plugin: &str, command: &str) {
    if let Some(answered) = command_answer_now(state, plugin, command) {
        let _ = super::update(state, Message::Plugin(Action::Answered(Box::new(answered))));
    }
}

/// Run the palette command `command` of `plugin` on this thread and return
/// its answer, as the background task returns it, without applying it.
#[cfg(test)]
pub(super) fn command_answer_now(
    state: &mut State,
    plugin: &str,
    command: &str,
) -> Option<Answered> {
    command_dispatched_now(state, plugin, command).map(Dispatched::run)
}

/// A palette command dispatched as the background task is, not yet run.
#[cfg(test)]
pub(super) struct Dispatched {
    installed: mneme_desktop::notes::workers::plugins::Installed,
    standing: mneme_notes::vault::plugins::Standing,
    request: mneme_desktop::notes::workers::plugins::Request,
}

#[cfg(test)]
impl Dispatched {
    /// Run the call on this thread and return its answer as the background
    /// task returns it.
    pub(super) fn run(self) -> Answered {
        let Dispatched {
            installed,
            standing,
            request,
        } = self;
        let answered = answered_to(&installed, &request);
        answered(mneme_desktop::notes::workers::plugins::run(
            &installed, &standing, request,
        ))
    }
}

/// Dispatch the palette command `command` of `plugin` as the window does,
/// handing it the installed index on a lease, without running it.
#[cfg(test)]
pub(super) fn command_dispatched_now(
    state: &mut State,
    plugin: &str,
    command: &str,
) -> Option<Dispatched> {
    let (installed, standing, input) = command_call(state, plugin, command)?;
    let request = index_request(state, mneme_notes::vault::plugins::Call::Command, input);
    Some(Dispatched {
        installed,
        standing,
        request,
    })
}

/// What turns the result of `request` on `installed` into its answer.
fn answered_to(
    installed: &mneme_desktop::notes::workers::plugins::Installed,
    request: &mneme_desktop::notes::workers::plugins::Request,
) -> impl FnOnce(
    Result<mneme_notes::vault::plugins::Answer, mneme_desktop::notes::workers::plugins::Stop>,
) -> Answered
+ use<> {
    let plugin = installed.manifest.name.clone();
    let digest = installed.digest.clone();
    let call = request.call;
    let lease = request.lease.clone();
    let answered_request = request.input.clone();
    move |result| Answered {
        plugin,
        digest,
        call,
        lease,
        definition: None,
        request: answered_request,
        omitted: Vec::new(),
        result,
    }
}

/// Run one call off the UI thread and come back with its answer.
fn spawn(
    installed: mneme_desktop::notes::workers::plugins::Installed,
    standing: mneme_notes::vault::plugins::Standing,
    request: mneme_desktop::notes::workers::plugins::Request,
    definition: Option<String>,
) -> iced::Task<Message> {
    let answered = answered_to(&installed, &request);
    iced::Task::perform(
        async move { mneme_desktop::notes::workers::plugins::run(&installed, &standing, request) },
        move |result| {
            Message::Plugin(Action::Answered(Box::new(Answered {
                definition,
                ..answered(result)
            })))
        },
    )
}

/// Revoke every plugin read of the dropped note index: forget the index
/// the waiting edits were compared with, drop the views laid out from it,
/// clear a command answer still shown, and count the drop, so a call still
/// running reads no more of it and its answer is discarded.
pub(super) fn withhold(state: &mut State) {
    mneme_desktop::notes::workers::plugins::Lease::revoke_all(&state.plugins.withholdings);
    state.plugins.index_seen = None;
    state.plugins.layouts.clear();
    state.plugins.views_seen = None;
    if state
        .plugins
        .said
        .take()
        .is_some_and(|said| said == state.message)
    {
        state.message =
            "a plugin's answer was cleared: the note index it read was withdrawn".to_owned();
    }
}

fn apply_answer(state: &mut State, answered: Answered) -> iced::Task<Message> {
    let current = state.plugins.shelf.find(&answered.plugin).cloned();
    let title = current.as_ref().map_or_else(
        || answered.plugin.clone(),
        |installed| installed.manifest.title.clone(),
    );
    let call = answered.call;
    // An import reads only the picked files; a command or layout was handed
    // the note index, which may have been dropped while it ran.
    let is_index_read = !matches!(call, mneme_notes::vault::plugins::Call::Import);
    if is_index_read && !answered.lease.is_held() {
        // A layout's view was dropped with the index; only a command the
        // reader started is told why its answer is gone.
        if matches!(call, mneme_notes::vault::plugins::Call::Command) {
            state.message = format!(
                "{title}'s answer was dropped: the note index it read was withdrawn while it ran"
            );
        }
        return iced::Task::none();
    }
    let is_current = current.as_ref().is_some_and(|installed| {
        installed.digest == answered.digest
            && standing_of(state, installed).is_allowed(call.capability())
    });
    let dropped = format!("{title} changed or was revoked while it ran; its answer was dropped");
    let task = match (call, answered.result) {
        (mneme_notes::vault::plugins::Call::Layout, result) => {
            let laying = match result {
                Ok(answer) if is_current => Laying::Shown(mneme_desktop::preview::parse_in(
                    mneme_notes::Format::Markdown,
                    answer.markdown.as_deref().unwrap_or_default(),
                )),
                Ok(_) => Laying::Failed(dropped),
                Err(stop) => Laying::Failed(format!("{title}: {stop}")),
            };
            if let Some(definition) = answered.definition {
                laid_out(state, definition, answered.request, laying);
            }
            iced::Task::none()
        }
        (_, Err(stop)) => {
            state.message = format!("{title}: {stop}");
            iced::Task::none()
        }
        (_, Ok(_)) if !is_current => {
            state.message = dropped;
            iced::Task::none()
        }
        (mneme_notes::vault::plugins::Call::Command, Ok(answer)) => {
            command_answered(state, current, &title, answer)
        }
        (mneme_notes::vault::plugins::Call::Import, Ok(answer)) => {
            import_answered(state, title, answer, answered.omitted)
        }
    };
    if matches!(call, mneme_notes::vault::plugins::Call::Command) {
        state.plugins.said = Some(state.message.clone());
    }
    task
}

/// Show the layout `laying` of the view `definition`, unless the view was
/// since laid out from another request.
fn laid_out(state: &mut State, definition: String, request: String, laying: Laying) {
    if state
        .plugins
        .layouts
        .get(&definition)
        .is_some_and(|(seen, _)| *seen == request)
    {
        state.plugins.layouts.insert(definition, (request, laying));
    }
}

/// Put the notes an import would create before the reader.
fn import_answered(
    state: &mut State,
    title: String,
    answer: mneme_notes::vault::plugins::Answer,
    omitted: Vec<String>,
) -> iced::Task<Message> {
    state.message = format!(
        "{title} would create {}; review {} before anything is written",
        counted(answer.created.len(), "note", "notes"),
        if answer.created.len() == 1 {
            "it"
        } else {
            "them"
        }
    );
    state.plugins.review = Some(ImportReview {
        title,
        created: answer.created,
        omitted,
        message: answer.message,
    });
    state.plugins.is_panel_open = true;
    iced::Task::none()
}

fn command_answered(
    state: &mut State,
    installed: Option<mneme_desktop::notes::workers::plugins::Installed>,
    title: &str,
    answer: mneme_notes::vault::plugins::Answer,
) -> iced::Task<Message> {
    let said = answer.message.clone().unwrap_or_default();
    if answer.edits.is_empty() {
        state.message = if said.is_empty() {
            format!("{title} finished")
        } else {
            format!("{title}: {said}")
        };
        return iced::Task::none();
    }
    let (Some(installed), Some(index)) = (installed, state.index.clone()) else {
        state.message = format!("{title} proposed edits, but the notes are not indexed yet");
        return iced::Task::none();
    };
    let proposed = match mneme_desktop::notes::workers::plugins::proposals(
        &installed,
        &answer.edits,
        &index,
    ) {
        Ok(proposed) => proposed,
        Err(reason) => {
            state.message = format!("{title}'s edits were refused: {reason}");
            return iced::Task::none();
        }
    };
    let count = proposed.len();
    let mut pending = state.plugins.pending.clone();
    pending.extend(proposed);
    if keep_pending(state, pending) {
        state.message = format!(
            "{title} proposed {}; review {} in the Inbox",
            counted(count, "edit", "edits"),
            if count == 1 { "it" } else { "them" }
        );
    }
    iced::Task::none()
}

/// `count` and the noun that agrees with it, such as "1 note" or "3 notes".
pub(super) fn counted(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("1 {singular}")
    } else {
        format!("{count} {plural}")
    }
}

/// Keep `pending` as the waiting edits, or say why not.
fn keep_pending(
    state: &mut State,
    pending: Vec<mneme_desktop::notes::workers::plugins::Proposed>,
) -> bool {
    let kept = match state.prefs.as_mut() {
        Some(store) => mneme_desktop::notes::workers::plugins::keep_pending(store, &pending),
        None => Err("there is no configuration directory to keep plugin edits in".to_owned()),
    };
    match kept {
        Ok(()) => {
            state.plugins.pending = pending;
            true
        }
        Err(error) => {
            state.message = format!("the plugin edits were not kept: {error}");
            false
        }
    }
}

fn accept(state: &mut State, position: usize) -> iced::Task<Message> {
    let Some(proposed) = state.plugins.pending.get(position).cloned() else {
        return iced::Task::none();
    };
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::Review(
            commands::ReviewInstruction::AcceptPluginEdit(Box::new(proposed)),
        )),
    )
}

fn reject(state: &mut State, position: usize) -> iced::Task<Message> {
    let Some(proposed) = state.plugins.pending.get(position).cloned() else {
        return iced::Task::none();
    };
    let mut pending = state.plugins.pending.clone();
    pending.remove(position);
    if keep_pending(state, pending) {
        state.message = format!(
            "rejected the edit {} proposed to \"{}\"",
            proposed.plugin_title, proposed.title
        );
    }
    iced::Task::none()
}

fn submit_import(state: &mut State) -> iced::Task<Message> {
    let Some(form) = state.plugins.import.take() else {
        return iced::Task::none();
    };
    let Some(installed) = state.plugins.shelf.find(&form.plugin).cloned() else {
        state.plugins.message = format!("no plugin named {} is installed", form.plugin);
        return iced::Task::none();
    };
    let standing = standing_of(state, &installed);
    let paths: Vec<std::path::PathBuf> = form
        .paths
        .split([';', '\n'])
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(std::path::PathBuf::from)
        .collect();
    if paths.is_empty() {
        state.plugins.import = Some(form);
        state.plugins.message = "enter at least one file path".to_owned();
        return iced::Task::none();
    }
    state.message = format!(
        "{} is converting {} files …",
        installed.manifest.title,
        paths.len()
    );
    let plugin = installed.manifest.name.clone();
    let digest = installed.digest.clone();
    // An import is handed no index: its lease guards nothing.
    let lease = mneme_desktop::notes::workers::plugins::Lease::default();
    iced::Task::perform(
        async move {
            let (files, omitted) = picked(&paths);
            let request = mneme_desktop::notes::workers::plugins::import_input(&files);
            let result = mneme_desktop::notes::workers::plugins::run(
                &installed,
                &standing,
                mneme_desktop::notes::workers::plugins::Request {
                    call: mneme_notes::vault::plugins::Call::Import,
                    input: request.clone(),
                    index: None,
                    lease: mneme_desktop::notes::workers::plugins::Lease::default(),
                    limits: mneme_desktop::notes::workers::plugins::Limits::WINDOW,
                },
            );
            (request, omitted, result)
        },
        move |(request, omitted, result)| {
            Message::Plugin(Action::Answered(Box::new(Answered {
                plugin,
                digest,
                call: mneme_notes::vault::plugins::Call::Import,
                lease,
                definition: None,
                request,
                omitted,
                result,
            })))
        },
    )
}

/// The picked files a plugin receives, by file name and text, and the ones it
/// does not, with the reason.
pub(super) fn picked(paths: &[std::path::PathBuf]) -> (Vec<(String, String)>, Vec<String>) {
    let mut files = Vec::with_capacity(paths.len().min(PICKED_LIMIT));
    let mut omitted = Vec::with_capacity(paths.len());
    let mut total: usize = 0;
    for (position, path) in paths.iter().enumerate() {
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        if position >= PICKED_LIMIT {
            omitted.push(format!(
                "{name}: an import reads at most {PICKED_LIMIT} files"
            ));
            continue;
        }
        let read = mneme_desktop::notes::workers::plugins::read_bounded(path, PICKED_BYTE_LIMIT);
        match read {
            Ok(bytes) if total.saturating_add(bytes.len()) > PICKED_TOTAL_LIMIT => {
                omitted.push(format!(
                    "{name}: the picked files exceed {PICKED_TOTAL_LIMIT} bytes"
                ));
            }
            Ok(bytes) => {
                let size = bytes.len();
                match String::from_utf8(bytes) {
                    Ok(text) => {
                        total = total.saturating_add(size);
                        files.push((name, text));
                    }
                    Err(_) => omitted.push(format!("{name}: not UTF-8 text")),
                }
            }
            Err(reason) => omitted.push(reason),
        }
    }
    (files, omitted)
}

fn confirm_import(state: &mut State) -> iced::Task<Message> {
    let Some(review) = state.plugins.review.take() else {
        return iced::Task::none();
    };
    state.plugins.message = format!(
        "creating {} from {}",
        counted(review.created.len(), "note", "notes"),
        review.title
    );
    commands::begin_command(
        state,
        commands::CommandInstruction::Note(commands::NoteInstruction::Review(
            commands::ReviewInstruction::ImportCreated {
                title: review.title,
                created: review.created,
            },
        )),
    )
}

/// Start the layouts of plugin views that changed, and drop waiting edits
/// that the committed notes already hold. Runs after every update; it reads
/// the views only when their revision moved.
pub(super) fn due(state: &mut State) -> Option<iced::Task<Message>> {
    settle_accepted(state);
    if state.plugins.views_seen == Some(state.views_revision) {
        return None;
    }
    state.plugins.views_seen = Some(state.views_revision);
    let tasks: Vec<iced::Task<Message>> = plugin_views(state)
        .into_iter()
        .filter_map(|(definition, plugin, request)| lay_out(state, definition, &plugin, request))
        .collect();
    (!tasks.is_empty()).then(|| iced::Task::batch(tasks))
}

/// The plugin views of the open note: each definition, the plugin it names
/// and the request its rows make.
fn plugin_views(state: &State) -> Vec<(String, String, String)> {
    state
        .views
        .iter()
        .filter_map(|(definition, shown)| {
            let shown = shown.as_ref().ok()?;
            let view = mneme_notes::listing::query::parse(definition).ok()?;
            match view.layout {
                mneme_notes::listing::query::Layout::Plugin => Some((
                    definition.clone(),
                    view.plugin?,
                    mneme_desktop::notes::workers::plugins::layout_input(shown),
                )),
                mneme_notes::listing::query::Layout::Table
                | mneme_notes::listing::query::Layout::Board
                | mneme_notes::listing::query::Layout::Tasks
                | mneme_notes::listing::query::Layout::List
                | mneme_notes::listing::query::Layout::Gallery
                | mneme_notes::listing::query::Layout::Calendar => None,
            }
        })
        .collect()
}

/// Lay out the view `definition` with `plugin` from `request`, unless it was
/// already laid out from the same request; a missing or ungranted plugin
/// leaves the reason in the view's place.
fn lay_out(
    state: &mut State,
    definition: String,
    plugin: &str,
    request: String,
) -> Option<iced::Task<Message>> {
    if state
        .plugins
        .layouts
        .get(&definition)
        .is_some_and(|(seen, _)| *seen == request)
    {
        return None;
    }
    let Some(installed) = state.plugins.shelf.find(plugin).cloned() else {
        let reason = format!("no plugin named {plugin} is installed");
        state
            .plugins
            .layouts
            .insert(definition, (request, Laying::Failed(reason)));
        return None;
    };
    let standing = standing_of(state, &installed);
    if !standing.is_allowed(mneme_notes::vault::plugins::Capability::ViewLayout) {
        let reason = format!(
            "{} is not granted view.layout in this vault; grant it in the Plugins panel",
            installed.manifest.title
        );
        state
            .plugins
            .layouts
            .insert(definition, (request, Laying::Failed(reason)));
        return None;
    }
    state
        .plugins
        .layouts
        .insert(definition.clone(), (request.clone(), Laying::Running));
    let call = index_request(state, mneme_notes::vault::plugins::Call::Layout, request);
    Some(spawn(installed, standing, call, Some(definition)))
}

/// Drop the waiting edits whose text a newly read index already holds: the
/// reader accepted them.
fn settle_accepted(state: &mut State) {
    let Some(index) = state.index.clone() else {
        return;
    };
    if state
        .plugins
        .index_seen
        .as_ref()
        .is_some_and(|seen| std::sync::Arc::ptr_eq(seen, &index))
    {
        return;
    }
    state.plugins.index_seen = Some(std::sync::Arc::clone(&index));
    let is_applied = |proposed: &mneme_desktop::notes::workers::plugins::Proposed| {
        mneme_core::RecordId::from_hex(&proposed.document)
            .ok()
            .and_then(|document| index.source(document))
            .is_some_and(|source| source == proposed.text)
    };
    if !state.plugins.pending.iter().any(is_applied) {
        return;
    }
    let remaining: Vec<mneme_desktop::notes::workers::plugins::Proposed> = state
        .plugins
        .pending
        .iter()
        .filter(|proposed| !is_applied(proposed))
        .cloned()
        .collect();
    keep_pending(state, remaining);
}

/// The palette's plugin commands: the panel, and the commands, importers and
/// view layouts of granted plugins.
pub(super) fn palette(state: &State) -> Vec<(String, Message)> {
    let mut entries = Vec::with_capacity(state.plugins.shelf.installed.len().saturating_add(1));
    entries.push(("Plugins…".to_owned(), Message::Plugin(Action::OpenPanel)));
    for installed in &state.plugins.shelf.installed {
        let standing = standing_of(state, installed);
        let title = &installed.manifest.title;
        if standing.is_allowed(mneme_notes::vault::plugins::Capability::PaletteCommand) {
            entries.extend(installed.manifest.commands.iter().map(|command| {
                (
                    format!("{title}: {}", command.title),
                    Message::Plugin(Action::Command {
                        plugin: installed.manifest.name.clone(),
                        command: command.id.clone(),
                    }),
                )
            }));
        }
        if let Some(importer) =
            installed.manifest.importer.as_ref().filter(|_| {
                standing.is_allowed(mneme_notes::vault::plugins::Capability::ImportFiles)
            })
        {
            entries.push((
                format!("{title}: {importer}…"),
                Message::Plugin(Action::StartImport(installed.manifest.name.clone())),
            ));
        }
        if let Some(layout) = installed.manifest.layout.as_ref().filter(|_| {
            state.controller.is_some()
                && standing.is_allowed(mneme_notes::vault::plugins::Capability::ViewLayout)
        }) {
            entries.push((
                format!("Insert {layout} view ({title})"),
                Message::Plugin(Action::InsertView(installed.manifest.name.clone())),
            ));
        }
    }
    entries
}

/// A plugin view in a note: the Markdown its plugin returned, rendered
/// read-only, or why there is none.
pub(super) fn laid_view<'a>(state: &'a State, definition: &str) -> iced::Element<'a, Message> {
    match state
        .plugins
        .layouts
        .get(definition)
        .map(|(_, laying)| laying)
    {
        Some(Laying::Shown(blocks)) => iced::widget::column(
            blocks
                .iter()
                .map(|block| views::block_element(state, block)),
        )
        .spacing(mneme_desktop::design::SPACE_SM)
        .into(),
        Some(Laying::Failed(reason)) => iced::widget::text(reason.as_str())
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::danger_text)
            .into(),
        Some(Laying::Running) | None => iced::widget::text("The plugin is laying this view out …")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text)
            .into(),
    }
}

/// The Plugins panel: what is installed, what each asks for and is granted
/// in this vault, an import in progress, and why a directory did not load.
pub(super) fn panel(state: &State) -> iced::Element<'_, Message> {
    let heading = iced::widget::row![
        iced::widget::text("Plugins")
            .size(mneme_desktop::design::TEXT_XL)
            .font(mneme_desktop::design::typeface::support().bold()),
        iced::widget::space().width(iced::Length::Fill),
        iced::widget::button(iced::widget::text("Reload").size(mneme_desktop::design::TEXT_SM))
            .padding([5, 10])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::Plugin(Action::Reload)),
        iced::widget::button(iced::widget::text("Close").size(mneme_desktop::design::TEXT_SM))
            .padding([5, 10])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::Plugin(Action::ClosePanel)),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .align_y(iced::Alignment::Center);
    let mut content = iced::widget::column![
        heading,
        iced::widget::text(
            "A plugin runs sandboxed, with limited fuel and memory and no file, network or clock access. \
             It reaches only what you grant it here, for this vault and for its current code; \
             its edits wait in the Inbox and its imports wait for you to confirm them."
        )
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::muted_text),
    ]
    .spacing(mneme_desktop::design::SPACE_MD);
    if let Some(review) = state.plugins.review.as_ref() {
        content = content.push(review_card(review));
    }
    if let Some(form) = state.plugins.import.as_ref() {
        content = content.push(import_card(state, form));
    }
    if state.plugins.shelf.installed.is_empty() && state.plugins.shelf.unloaded.is_empty() {
        let place = state.settings_dir.as_deref().map_or_else(
            || "the plugins folder of Mneme's configuration directory".to_owned(),
            |settings| {
                mneme_desktop::notes::workers::plugins::directory(settings)
                    .display()
                    .to_string()
            },
        );
        content = content.push(
            iced::widget::text(format!(
                "No plugins installed. Put each plugin's folder, holding manifest.json and plugin.wasm, in {place}, then press Reload."
            ))
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
        );
    }
    for installed in &state.plugins.shelf.installed {
        content = content.push(plugin_card(state, installed));
    }
    content = content.extend(unloaded_lines(state));
    iced::widget::container(
        iced::widget::scrollable(content.padding(mneme_desktop::design::SPACE_LG))
            .style(mneme_desktop::design::scrollable_style)
            .height(iced::Length::Fill),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .style(mneme_desktop::design::card)
    .into()
}

/// Why each plugin folder that failed to load did, then the panel's message.
fn unloaded_lines(state: &State) -> Vec<iced::Element<'_, Message>> {
    let mut lines: Vec<iced::Element<'_, Message>> = state
        .plugins
        .shelf
        .unloaded
        .iter()
        .map(|unloaded| {
            iced::widget::text(format!(
                "{} was not loaded: {}",
                unloaded.directory, unloaded.reason
            ))
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::danger_text)
            .into()
        })
        .collect();
    if !state.plugins.message.is_empty() {
        lines.push(
            iced::widget::text(state.plugins.message.as_str())
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text)
                .into(),
        );
    }
    lines
}

/// Where a plugin stands in this vault, in the reader's words.
fn standing_text(standing: &mneme_notes::vault::plugins::Standing) -> String {
    match standing {
        mneme_notes::vault::plugins::Standing::Ungranted => "Not granted in this vault".to_owned(),
        mneme_notes::vault::plugins::Standing::Changed => {
            "Its code changed since it was granted; it does not run until you grant it again"
                .to_owned()
        }
        mneme_notes::vault::plugins::Standing::Granted(capabilities) if capabilities.is_empty() => {
            "Granted nothing".to_owned()
        }
        mneme_notes::vault::plugins::Standing::Granted(capabilities) => format!(
            "Granted: {}",
            capabilities
                .iter()
                .map(|capability| capability.name())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// Grant, and Revoke once the plugin has a grant to remove.
fn card_actions<'a>(
    name: &str,
    standing: &mneme_notes::vault::plugins::Standing,
) -> iced::Element<'a, Message> {
    let mut actions = iced::widget::row![
        iced::widget::button(iced::widget::text("Grant").size(mneme_desktop::design::TEXT_SM))
            .padding([5, 10])
            .style(mneme_desktop::design::primary_button)
            .on_press(Message::Plugin(Action::Grant(name.to_owned()))),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if *standing != mneme_notes::vault::plugins::Standing::Ungranted {
        actions = actions.push(
            iced::widget::button(iced::widget::text("Revoke").size(mneme_desktop::design::TEXT_SM))
                .padding([5, 10])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::Plugin(Action::Revoke(name.to_owned()))),
        );
    }
    actions.into()
}

fn plugin_card<'a>(
    state: &'a State,
    installed: &'a mneme_desktop::notes::workers::plugins::Installed,
) -> iced::Element<'a, Message> {
    let name = installed.manifest.name.clone();
    let standing = standing_of(state, installed);
    let chosen = state.plugins.chosen.get(&name);
    let mut card = iced::widget::column![
        iced::widget::text(format!(
            "{} {}",
            installed.manifest.title, installed.manifest.version
        ))
        .size(mneme_desktop::design::TEXT_MD),
        iced::widget::text(format!(
            "{name} · {}",
            installed.digest.get(..12).unwrap_or(&installed.digest)
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text),
        iced::widget::text(standing_text(&standing))
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    for capability in &installed.manifest.capabilities {
        let capability = *capability;
        let is_chosen = chosen.is_some_and(|chosen| chosen.contains(&capability));
        let plugin = name.clone();
        card = card.push(
            iced::widget::checkbox(is_chosen)
                .label(format!("{} — {}", capability.name(), capability.describe()))
                .on_toggle(move |is_chosen| {
                    Message::Plugin(Action::Toggle {
                        plugin: plugin.clone(),
                        capability,
                        is_chosen,
                    })
                })
                .size(14)
                .text_size(mneme_desktop::design::TEXT_SM),
        );
    }
    iced::widget::container(card.push(card_actions(&name, &standing)))
        .padding(mneme_desktop::design::SPACE_MD)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

fn import_card<'a>(state: &'a State, form: &'a ImportForm) -> iced::Element<'a, Message> {
    let title = state
        .plugins
        .shelf
        .find(&form.plugin)
        .map_or(form.plugin.as_str(), |installed| {
            installed.manifest.title.as_str()
        });
    iced::widget::container(
        iced::widget::column![
            iced::widget::text(format!("Import with {title}")).size(mneme_desktop::design::TEXT_MD),
            iced::widget::text("The plugin gets each file's name and text, never its path.")
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
            iced::widget::text_input("File paths, separated by semicolons", &form.paths)
                .on_input(|paths| Message::Plugin(Action::ImportPaths(paths)))
                .on_submit(Message::Plugin(Action::SubmitImport))
                .style(mneme_desktop::design::text_input_style),
            iced::widget::row![
                iced::widget::button(
                    iced::widget::text("Convert").size(mneme_desktop::design::TEXT_SM)
                )
                .padding([5, 10])
                .style(mneme_desktop::design::primary_button)
                .on_press(Message::Plugin(Action::SubmitImport)),
                iced::widget::button(
                    iced::widget::text("Cancel").size(mneme_desktop::design::TEXT_SM)
                )
                .padding([5, 10])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::Plugin(Action::CancelImport)),
            ]
            .spacing(mneme_desktop::design::SPACE_XS),
        ]
        .spacing(mneme_desktop::design::SPACE_XS),
    )
    .padding(mneme_desktop::design::SPACE_MD)
    .width(iced::Length::Fill)
    .style(mneme_desktop::design::raised_surface)
    .into()
}

fn review_card(review: &ImportReview) -> iced::Element<'_, Message> {
    let mut card = iced::widget::column![
        iced::widget::text(format!(
            "{} would create {}",
            review.title,
            counted(review.created.len(), "note", "notes")
        ))
        .size(mneme_desktop::design::TEXT_MD),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    if let Some(message) = review.message.as_deref() {
        card = card.push(
            iced::widget::text(message)
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
        );
    }
    for created in &review.created {
        card = card.push(
            iced::widget::text(format!(
                "{} — {} ({} bytes)",
                created.path,
                created.title,
                created.text.len()
            ))
            .size(mneme_desktop::design::TEXT_SM),
        );
    }
    for omitted in &review.omitted {
        card = card.push(
            iced::widget::text(format!("Not passed: {omitted}"))
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::faint_text),
        );
    }
    card = card.push(
        iced::widget::row![
            iced::widget::button(
                iced::widget::text("Create these notes").size(mneme_desktop::design::TEXT_SM)
            )
            .padding([5, 10])
            .style(mneme_desktop::design::primary_button)
            .on_press(Message::Plugin(Action::ConfirmImport)),
            iced::widget::button(
                iced::widget::text("Discard").size(mneme_desktop::design::TEXT_SM)
            )
            .padding([5, 10])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::Plugin(Action::DiscardImport)),
        ]
        .spacing(mneme_desktop::design::SPACE_XS),
    );
    iced::widget::container(card)
        .padding(mneme_desktop::design::SPACE_MD)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

/// The Inbox's plugin edits: who proposed what for which note, the first
/// changed lines, and the decision.
pub(super) fn inbox_edits(state: &State) -> Option<iced::Element<'_, Message>> {
    if state.plugins.pending.is_empty() {
        return None;
    }
    let mut section = iced::widget::column![
        iced::widget::text(format!("Plugin edits ({})", state.plugins.pending.len()))
            .size(mneme_desktop::design::TEXT_MD),
    ]
    .spacing(mneme_desktop::design::SPACE_SM);
    for (position, proposed) in state.plugins.pending.iter().enumerate() {
        section = section.push(edit_card(state, position, proposed));
    }
    Some(section.into())
}

fn edit_card<'a>(
    state: &'a State,
    position: usize,
    proposed: &'a mneme_desktop::notes::workers::plugins::Proposed,
) -> iced::Element<'a, Message> {
    let before = mneme_core::RecordId::from_hex(&proposed.document)
        .ok()
        .and_then(|document| state.index.as_ref()?.source(document).map(str::to_owned));
    let changes = before
        .as_deref()
        .and_then(|before| mneme_notes::listing::revisions::compare(before, &proposed.text).ok())
        .unwrap_or_default();
    let changed: Vec<&mneme_notes::listing::revisions::LineChange> = changes
        .iter()
        .filter(|change| change.kind != mneme_notes::listing::revisions::Kind::Unchanged)
        .collect();
    let added = changed
        .iter()
        .filter(|change| change.kind == mneme_notes::listing::revisions::Kind::Added)
        .count();
    let mut card = iced::widget::column![
        iced::widget::text(format!(
            "{} proposes an edit to {}",
            proposed.plugin_title, proposed.title
        ))
        .size(mneme_desktop::design::TEXT_SM),
        iced::widget::text(format!(
            "{} · +{added} −{} lines",
            proposed.path,
            changed.len().saturating_sub(added)
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text),
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    for change in changed.iter().take(SHOWN_CHANGES) {
        let sign = if change.kind == mneme_notes::listing::revisions::Kind::Added {
            "+"
        } else {
            "−"
        };
        card = card.push(
            iced::widget::text(format!("{sign} {}", change.text))
                .size(mneme_desktop::design::TEXT_XS)
                .font(mneme_desktop::design::typeface::support().monospace()),
        );
    }
    card = card.push(
        iced::widget::row![
            iced::widget::button(iced::widget::text("Accept").size(mneme_desktop::design::TEXT_SM))
                .padding([5, 10])
                .style(mneme_desktop::design::primary_button)
                .on_press(Message::Plugin(Action::Accept(position))),
            iced::widget::button(iced::widget::text("Reject").size(mneme_desktop::design::TEXT_SM))
                .padding([5, 10])
                .style(mneme_desktop::design::secondary_button)
                .on_press(Message::Plugin(Action::Reject(position))),
        ]
        .spacing(mneme_desktop::design::SPACE_XS),
    );
    iced::widget::container(card)
        .padding(mneme_desktop::design::SPACE_MD)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}
