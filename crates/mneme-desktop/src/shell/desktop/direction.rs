//! Native project-direction editor and read-only handoff inspector. Storage
//! calls run off-thread; stale responses cannot overwrite an authored form.

use super::*;

const FORM_EDITOR: &str = "mneme.direction.form";

#[derive(Default)]
pub(super) struct Panel {
    id: String,
    problem: String,
    handoff_scope: String,
    destination: String,
    draft: iced::widget::text_editor::Content,
    mode: Mode,
    dirty: bool,
    edit_generation: u64,
    submitted_generation: u64,
    serial: u64,
    busy: bool,
    active: Option<u64>,
    fence: Option<(String, u64)>,
    listing: Option<mneme_desktop::model::direction::Listing>,
    manifest: Option<mneme_desktop::model::direction::Manifest>,
    history: Option<(String, u64, Vec<mneme_desktop::model::direction::Revision>)>,
    message: String,
}

pub(super) struct Summary {
    pub(super) id: String,
    pub(super) mode: Mode,
    pub(super) is_dirty: bool,
    pub(super) is_busy: bool,
}

impl Panel {
    pub(super) fn summary(&self) -> Summary {
        Summary {
            id: self.id.clone(),
            mode: self.mode,
            is_dirty: self.dirty,
            is_busy: self.busy,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) enum Mode {
    #[default]
    Revision,
    Binding,
    Answer,
    Query,
}

#[derive(Clone, Debug)]
pub(super) enum Action {
    Id(String),
    Problem(String),
    Scope(String),
    Destination(String),
    Draft(iced::widget::text_editor::Action),
    Mode(Mode),
    List,
    New,
    Select(String),
    QueryForm,
    Inspect,
    History,
    Save,
    Export,
    Discard,
    Poll,
    Finished(u64, Delivery<Result<Output, String>>),
}

#[derive(Debug)]
pub(super) enum Output {
    Listing(mneme_desktop::model::direction::Listing),
    Draft(Box<mneme_desktop::model::direction::Edit>),
    Query(Box<mneme_desktop::model::direction::Query>),
    Fence(String, u64),
    Context(Box<mneme_desktop::model::direction::Manifest>),
    History(String, u64, Vec<mneme_desktop::model::direction::Revision>),
    Written(mneme_desktop::model::direction::Receipt),
    Exported(String),
}

pub(super) fn invalidate(state: &mut State, reason: &str) {
    let panel = &mut state.direction;
    panel.serial = panel.serial.wrapping_add(1);
    panel.listing = None;
    panel.manifest = None;
    panel.history = None;
    // An authored form is user data. Do not overwrite it on conflict or a
    // background revision change; saving still revalidates its exact base.
    panel.message = format!(
        "direction context cleared: {reason}; authored form retained, base must be revalidated"
    );
}

pub(super) fn update(state: &mut State, action: Action) -> iced::Task<Message> {
    match action {
        Action::Id(value) => {
            state.direction.id = value;
            supersede(&mut state.direction);
        }
        Action::Problem(value) => {
            state.direction.problem = value;
            supersede(&mut state.direction);
        }
        Action::Scope(value) => {
            state.direction.handoff_scope = value;
            supersede(&mut state.direction);
        }
        Action::Destination(value) => state.direction.destination = value,
        Action::Draft(action) => update_draft_2(state, action),
        Action::Mode(mode) => state.direction.mode = mode,
        Action::Discard => update_discard(state),
        Action::Finished(serial, result) => return finished(state, serial, result),
        action => return begin(state, action),
    }
    iced::Task::none()
}

/// A finished background read is applied only for the serial it was started
/// under. A superseded write still refreshes the read-only context; any other
/// superseded response is dropped rather than applied to a newer form.
fn finished(
    state: &mut State,
    serial: u64,
    result: Delivery<Result<Output, String>>,
) -> iced::Task<Message> {
    if state.direction.active != Some(serial) {
        return iced::Task::none();
    }
    state.direction.active = None;
    state.direction.busy = false;
    let Some(result) = result.take() else {
        return iced::Task::none();
    };
    if serial != state.direction.serial {
        return if matches!(result, Ok(Output::Written(_))) {
            refresh_after_mutation(state)
        } else {
            iced::Task::none()
        };
    }
    apply_output(state, result)
}

fn apply_output(state: &mut State, result: Result<Output, String>) -> iced::Task<Message> {
    match result {
        Err(error) => update_err(state, error),
        Ok(Output::Listing(listing)) => {
            state.direction.fence = Some((listing.workspace.clone(), listing.generation));
            state.direction.message = if listing.omitted {
                format!(
                    "{} current direction revision(s) listed; more omitted by the list bound",
                    listing.profiles.len()
                )
            } else {
                format!(
                    "{} current direction revision(s) listed",
                    listing.profiles.len()
                )
            };
            state.direction.listing = Some(listing);
        }
        Ok(Output::Draft(edit)) => update_draft(state, edit),
        Ok(Output::Query(query)) => update_query(state, query),
        Ok(Output::Fence(base, generation)) => update_fence(state, base, generation),
        Ok(Output::Context(manifest)) => update_context(state, manifest),
        Ok(Output::History(base, generation, history)) => {
            state.direction.message = format!(
                "{} retained direction revision(s) at {base}; bounded current history",
                history.len()
            );
            state.direction.fence = Some((base.clone(), generation));
            state.direction.history = Some((base, generation, history));
        }
        Ok(Output::Written(receipt)) => {
            state.direction.dirty =
                state.direction.edit_generation != state.direction.submitted_generation;
            // This panel's own write moved the workspace revision. Adopt it so
            // the next fence poll does not report the write as another
            // process's change; erasure is a separate generation.
            if let Some((base, _)) = state.direction.fence.as_mut() {
                base.clone_from(&receipt.workspace);
            }
            state.direction.message = format!(
                "recorded {} at {}; source form retained; reload before another edit",
                receipt.pin.record, receipt.workspace
            );
            state.direction.manifest = None;
            return refresh_after_mutation(state);
        }
        Ok(Output::Exported(path)) => {
            state.direction.message = format!("wrote current read-only context to {path}");
        }
    }
    iced::Task::none()
}

fn update_discard(state: &mut State) {
    if !state.direction.busy {
        state.direction.draft = iced::widget::text_editor::Content::new();
        state.direction.dirty = false;
        state.direction.message = "form discarded; canonical records unchanged".to_owned();
    }
}

fn update_err(state: &mut State, error: String) {
    invalidate(
        state,
        "direction operation could not establish current inputs",
    );
    state.direction.message = format!("{error}; proposed form retained");
}

fn update_draft_2(state: &mut State, action: iced::widget::text_editor::Action) {
    if action.is_edit() {
        state.direction.dirty = true;
        state.direction.edit_generation = state.direction.edit_generation.wrapping_add(1);
    }
    state.direction.draft.perform(action);
}

fn update_context(state: &mut State, manifest: Box<crate::model::direction::Manifest>) {
    state.direction.fence = Some((manifest.workspace.clone(), manifest.generation));
    state.direction.message = format!(
        "{}; {} — {} UTF-8 item bytes; {} visits; no absence claim",
        manifest.selected.execution,
        manifest.selected.coverage,
        manifest.selected.budget.final_text_bytes,
        manifest.selected.budget.retrieval_visits
    );
    state.direction.manifest = Some(*manifest);
}

fn update_query(state: &mut State, query: Box<crate::model::direction::Query>) {
    if !state.direction.dirty {
        match serde_json::to_string_pretty(&query) {
            Ok(text) => {
                state.direction.draft = iced::widget::text_editor::Content::with_text(&text);
                state.direction.message =
                    "query form prepared; inspecting or exporting it is read-only".to_owned();
            }
            Err(error) => state.direction.message = error.to_string(),
        }
        state.direction.mode = Mode::Query;
    }
}

fn update_fence(state: &mut State, base: String, generation: u64) {
    if state
        .direction
        .fence
        .as_ref()
        .is_some_and(|(observed_base, observed)| observed_base != &base || *observed != generation)
    {
        invalidate(state, "workspace revision or eligibility changed");
    }
    state.direction.fence = Some((base, generation));
}

fn update_draft(state: &mut State, edit: Box<crate::model::direction::Edit>) {
    state.direction.fence = Some((edit.base.clone(), edit.generation));
    if state.direction.dirty {
        state.direction.message =
            "newer authored input retained; discard it before loading another revision".to_owned();
    } else {
        state.direction.id.clone_from(&edit.id);
        match serde_json::to_string_pretty(&edit) {
            Ok(text) => {
                state.direction.draft = iced::widget::text_editor::Content::with_text(&text);
                state.direction.message = match &edit.expected {
                    Some(pin) => {
                        format!("loaded revision {}; nothing recorded yet", pin.revision)
                    }
                    None => {
                        format!("new direction form at {}; nothing recorded yet", edit.base)
                    }
                };
            }
            Err(error) => state.direction.message = error.to_string(),
        }
        state.direction.mode = Mode::Revision;
    }
}

fn begin(state: &mut State, action: Action) -> iced::Task<Message> {
    if state.direction.busy || state.work.command.instruction.is_some() {
        state.direction.message = "wait for the active workspace operation".to_owned();
        return iced::Task::none();
    }
    let Some(vault) = state.vault.as_ref() else {
        state.direction.message = "open a vault first".to_owned();
        return iced::Task::none();
    };
    if state.direction.dirty
        && matches!(action, Action::New | Action::Select(_) | Action::QueryForm)
    {
        state.direction.message =
            "save or explicitly discard the authored form before selecting another revision"
                .to_owned();
        return iced::Task::none();
    }
    let service = vault.direction();
    let panel = &mut state.direction;
    panel.serial = panel.serial.wrapping_add(1);
    let serial = panel.serial;
    panel.active = Some(serial);
    let inputs = Inputs {
        id: panel.id.clone(),
        problem: panel.problem.clone(),
        handoff_scope: panel.handoff_scope.clone(),
        destination: panel.destination.clone(),
        draft: panel.draft.text(),
        mode: panel.mode,
    };
    panel.submitted_generation = panel.edit_generation;
    panel.busy = true;
    if let Some(message) = progress_message(&action) {
        panel.message = message.to_owned();
    }
    iced::Task::perform(
        async move { execute(service, action, inputs) },
        move |result| Message::Direction(Action::Finished(serial, Delivery::new(result))),
    )
}

/// The progress text a dispatched action announces. A background poll is
/// housekeeping, so it must not replace the result or refusal the operator is
/// reading.
fn progress_message(action: &Action) -> Option<&'static str> {
    if matches!(action, Action::Poll) {
        None
    } else {
        Some("reading/recording exact selected inputs; no stored action is executed")
    }
}

/// The form and identity a background direction operation was started under.
struct Inputs {
    id: String,
    problem: String,
    handoff_scope: String,
    destination: String,
    draft: String,
    mode: Mode,
}

fn execute(
    service: mneme_desktop::model::direction::Service,
    action: Action,
    inputs: Inputs,
) -> Result<Output, String> {
    let now = mneme_store::Clock::now(&mneme_store::SystemClock).to_rfc3339();
    match action {
        Action::Poll => service
            .metadata()
            .map(|(base, generation)| Output::Fence(base, generation))
            .map_err(|error| error.to_string()),
        Action::QueryForm => Ok(Output::Query(Box::new(
            mneme_desktop::model::direction::Query::new(
                inputs.id,
                inputs.problem,
                now,
                inputs.handoff_scope,
            ),
        ))),
        Action::List => service
            .list(32)
            .map(Output::Listing)
            .map_err(|error| error.to_string()),
        Action::New | Action::Select(_) => execute_select(&service, action),
        Action::Inspect => service
            .context(&query(&inputs, &now)?)
            .map(|manifest| Output::Context(Box::new(manifest)))
            .map_err(|error| error.to_string()),
        Action::History => read_history(&service, &inputs.id),
        Action::Save => save_form(&service, inputs.mode, &inputs.draft),
        Action::Export => service
            .export(
                &query(&inputs, &now)?,
                std::path::Path::new(&inputs.destination),
            )
            .map(|_| Output::Exported(inputs.destination))
            .map_err(|error| error.to_string()),
        Action::Id(_)
        | Action::Problem(_)
        | Action::Scope(_)
        | Action::Destination(_)
        | Action::Draft(_)
        | Action::Mode(_)
        | Action::Discard
        | Action::Finished(..) => Err("not a dispatched direction action".to_owned()),
    }
}

/// The read-only query a context read or export uses: the authored query form
/// when the panel is in query mode, otherwise the stated problem.
fn query(inputs: &Inputs, now: &str) -> Result<mneme_desktop::model::direction::Query, String> {
    if !matches!(inputs.mode, Mode::Query) {
        return Ok(mneme_desktop::model::direction::Query::new(
            inputs.id.clone(),
            inputs.problem.clone(),
            now.to_owned(),
            inputs.handoff_scope.clone(),
        ));
    }
    if inputs.draft.len() > 65_536 {
        return Err("context query form exceeds 64 KiB".to_owned());
    }
    serde_json::from_str(&inputs.draft).map_err(|error| error.to_string())
}

/// A history read is reported only when the workspace metadata it is labelled
/// with did not change during the read.
fn read_history(
    service: &mneme_desktop::model::direction::Service,
    id: &str,
) -> Result<Output, String> {
    let before = service.metadata().map_err(|error| error.to_string())?;
    let history = service.history(id, 32).map_err(|error| error.to_string())?;
    if service.metadata().map_err(|error| error.to_string())? != before {
        return Err("workspace changed during history read".to_owned());
    }
    Ok(Output::History(before.0, before.1, history))
}

/// The authored form is committed through the operation its mode names; a
/// context query is read-only and never commits.
fn save_form(
    service: &mneme_desktop::model::direction::Service,
    mode: Mode,
    draft: &str,
) -> Result<Output, String> {
    if draft.len() > 65_536 {
        return Err("direction form exceeds 64 KiB".to_owned());
    }
    let result = match mode {
        Mode::Revision => service.save(
            &serde_json::from_str::<mneme_desktop::model::direction::Edit>(draft)
                .map_err(|error| error.to_string())?,
        ),
        Mode::Binding => service.bind(
            &serde_json::from_str::<
                mneme_desktop::model::direction::Mutation<mneme_notes::direction::Binding>,
            >(draft)
            .map_err(|error| error.to_string())?,
        ),
        Mode::Answer => service.answer(
            &serde_json::from_str::<
                mneme_desktop::model::direction::Mutation<mneme_notes::direction::Answer>,
            >(draft)
            .map_err(|error| error.to_string())?,
        ),
        Mode::Query => {
            return Err(
                "a context query is read-only; choose Inspect or Export, not Commit".to_owned(),
            );
        }
    };
    result
        .map(Output::Written)
        .map_err(|error| error.to_string())
}

fn execute_select(
    service: &crate::model::direction::Service,
    action: Action,
) -> Result<Output, String> {
    let (base, generation) = service.metadata().map_err(|error| error.to_string())?;
    let (id, expected, profile) = if let Action::Select(id) = action {
        let current = service
            .history(&id, 1)
            .map_err(|error| error.to_string())?
            .into_iter()
            .next()
            .ok_or("selected direction is unavailable")?;
        (id, Some(current.pin), current.profile)
    } else {
        let digest =
            mneme_core::ContentDigest::of_source_bytes(format!("new-direction:{base}").as_bytes())
                .to_hex();
        let id = digest
            .get(..32)
            .ok_or("direction identity unavailable")?
            .to_owned();
        (
            id,
            None,
            mneme_notes::direction::Profile {
                version: 1,
                objective: String::new(),
                interpretation: String::new(),
                change_reason: String::new(),
                references: Vec::new(),
                questions: Vec::new(),
                delegation: None,
            },
        )
    };
    Ok(Output::Draft(Box::new(
        mneme_desktop::model::direction::Edit {
            id,
            expected,
            base: base.clone(),
            generation,
            operation_key: format!("native-direction-{base}"),
            profile,
        },
    )))
}

pub(super) fn view(state: &State) -> iced::Element<'_, Message> {
    let panel = &state.direction;
    let event = |action| Message::Direction(action);
    let column = iced::widget::column![
        iced::widget::text("Project direction & bounded handoff").size(18),
        iced::widget::text("Versioned memory only. Context never executes work, accepts beliefs, grants approval or repeats an unknown action.").size(12),
        iced::widget::row![iced::widget::button("List directions").on_press(event(Action::List)),
            iced::widget::button("New direction").on_press(event(Action::New))].spacing(6),
        iced::widget::text_input("Exact direction record ID", &panel.id).on_input(|text| Message::Direction(Action::Id(text))),
        iced::widget::text_input("Selected problem", &panel.problem).on_input(|text| Message::Direction(Action::Problem(text))),
        iced::widget::text_input("Exact campaign/task handoff scope", &panel.handoff_scope).on_input(|text| Message::Direction(Action::Scope(text))),
        iced::widget::row![iced::widget::button("Inspect context").on_press(event(Action::Inspect)),
            iced::widget::button("Exact history").on_press(event(Action::History))].spacing(6),
        iced::widget::text(&panel.message).size(12),
    ].spacing(8);
    let column = listing_rows(state, column);
    let column = history_rows(state, column);
    let column = context_rows(state, column);
    form_rows(panel, column).into()
}

/// Whether a response's labelled workspace revision is still the one on screen.
/// Stale context is withheld rather than shown with a warning.
fn is_current(state: &State, base: &str, generation: u64) -> bool {
    match state.controller.as_ref() {
        Some(controller) => {
            controller.state().revision.to_hex() == base
                && controller.state().generation == generation
        }
        None => state
            .direction
            .fence
            .as_ref()
            .is_some_and(|(revision, observed)| revision == base && *observed == generation),
    }
}

fn listing_rows<'a>(
    state: &'a State,
    mut column: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    let Some(listing) = &state.direction.listing else {
        return column;
    };
    if !is_current(state, &listing.workspace, listing.generation) {
        return column;
    }
    for revision in &listing.profiles {
        column = column.push(
            iced::widget::button(
                iced::widget::text(format!(
                    "{} · {}",
                    revision.profile.objective, revision.pin.revision
                ))
                .size(12),
            )
            .on_press(Message::Direction(Action::Select(
                revision.pin.record.clone(),
            ))),
        );
    }
    if listing.omitted {
        column =
            column.push(iced::widget::text("More directions omitted by the list bound.").size(12));
    }
    column
}

fn history_rows<'a>(
    state: &'a State,
    mut column: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    let Some((base, generation, history)) = &state.direction.history else {
        return column;
    };
    if !is_current(state, base, *generation) {
        return column;
    }
    for revision in history {
        column = column.push(
            iced::widget::text(format!(
                "{} by {} — {}",
                revision.pin.revision, revision.actor, revision.profile.change_reason
            ))
            .size(12),
        );
    }
    column
}

fn context_rows<'a>(
    state: &'a State,
    mut column: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    let Some(manifest) = &state.direction.manifest else {
        return column;
    };
    if !is_current(state, &manifest.workspace, manifest.generation) {
        return column.push(iced::widget::text("Context is behind the open workspace view; refresh and inspect again. Old text is withheld.").size(12));
    }
    if let Some(profile) = &manifest.profile {
        column = column
            .push(iced::widget::text(&profile.objective).size(16))
            .push(iced::widget::text(&profile.interpretation).size(12));
    }
    for question in &manifest.questions {
        column = column.push(
            iced::widget::text(format!(
                "Preference: {}\nOptions: {}\nRecommend: {}\nMeanwhile: {}",
                question.choice,
                question.options.join(" / "),
                question.recommendation,
                question.meanwhile
            ))
            .size(12),
        );
    }
    for item in &manifest.selected.items {
        column = column.push(
            iced::widget::text(format!(
                "{:?} · {} · applicability {:?} · independent {:?}\n{}\n{}@{}",
                item.role,
                item.support.status,
                item.support.applicable,
                item.support.independent,
                item.text,
                item.pin.record,
                item.pin.revision
            ))
            .size(12),
        );
    }
    for impact in &manifest.impacts {
        column = column.push(iced::widget::text(format!("{:?}: {}\nplanning {:?}; decisions {:?}; work {:?}; candidate {:?}; policy {:?}; verifier {:?}",
            impact.recommendation, impact.reason, impact.planning, impact.decisions, impact.work,
            impact.candidate, impact.policy, impact.verifier)).size(12));
    }
    for omission in &manifest.selected.omissions {
        column = column.push(iced::widget::text(format!("Omitted: {}", omission.reason)).size(12));
    }
    column
}

fn form_rows<'a>(
    panel: &'a Panel,
    mut column: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    column = column.push(iced::widget::text("Advanced form: complete Edit / Mutation<Binding> / Mutation<Answer> / Query JSON. Query form exposes exact time, revision, limits, exposure and subject comparisons for CLI/MCP parity. A stale refusal retains every proposed byte.").size(12))
        .push(iced::widget::row![
            iced::widget::button("Revision form").on_press(Message::Direction(Action::Mode(Mode::Revision))),
            iced::widget::button("Attempt binding").on_press(Message::Direction(Action::Mode(Mode::Binding))),
            iced::widget::button("Human answer").on_press(Message::Direction(Action::Mode(Mode::Answer))),
            iced::widget::button("Context query").on_press(Message::Direction(Action::QueryForm))].spacing(4).wrap())
        .push(iced::widget::text_editor(&panel.draft)
            .id(FORM_EDITOR)
            .style(mneme_desktop::design::editor_style)
            .height(220)
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
            .on_action(|action| Message::Direction(Action::Draft(action))))
        .push(iced::widget::row![iced::widget::button("Commit authored form").on_press(Message::Direction(Action::Save)),
            iced::widget::button("Discard form").on_press(Message::Direction(Action::Discard))].spacing(6))
        .push(iced::widget::text_input("New local manifest file (never overwrites)", &panel.destination)
            .on_input(|text| Message::Direction(Action::Destination(text))))
        .push(iced::widget::button("Export current context").on_press(Message::Direction(Action::Export)));
    column
}

fn supersede(panel: &mut Panel) {
    panel.serial = panel.serial.wrapping_add(1);
    panel.manifest = None;
}

pub(super) fn is_busy(state: &State) -> bool {
    state.direction.busy
}

pub(super) fn poll(state: &mut State) -> iced::Task<Message> {
    if state.direction.fence.is_none()
        || state.direction.busy
        || state.work.command.instruction.is_some()
    {
        iced::Task::none()
    } else {
        begin(state, Action::Poll)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_with_vault() -> Result<(tempfile::TempDir, State), String> {
        let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
        mneme_store::Workspace::create(
            temp.path(),
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .map_err(|error| error.to_string())?;
        let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar")
            .map_err(|error| error.to_string())?;
        let state = State {
            vault: Some(mneme_desktop::notes::Vault::open(
                temp.path(),
                "ui-test",
                scope,
            )),
            ..State::default()
        };
        Ok((temp, state))
    }

    #[test]
    fn background_poll_keeps_the_last_operator_message() -> Result<(), String> {
        let (_temp, mut state) = state_with_vault()?;
        let retained = "wrote current read-only context to /tmp/context.json";
        state.direction.message = retained.to_owned();
        let _pending = update(&mut state, Action::Poll);
        if state.direction.message != retained {
            return Err("a background poll replaced the operator's last message".to_owned());
        }
        Ok(())
    }

    #[test]
    fn listing_reports_its_exact_bound() -> Result<(), String> {
        let (_temp, mut state) = state_with_vault()?;
        let listing = mneme_desktop::model::direction::Listing {
            workspace: "0".repeat(32),
            generation: 1,
            scope: "project:cedar".to_owned(),
            profiles: Vec::new(),
            omitted: true,
        };
        let _pending = apply_output(&mut state, Ok(Output::Listing(listing)));
        if !state.direction.message.contains("more omitted") || state.direction.listing.is_none() {
            return Err("the list bound was not reported".to_owned());
        }
        Ok(())
    }

    #[test]
    fn authored_bytes_survive_a_save_that_finishes_after_an_edit() -> Result<(), String> {
        let (_temp, mut state) = state_with_vault()?;
        let proposed = "{\"objective\":\"typed while the save was in flight\"}";
        state.direction.draft = iced::widget::text_editor::Content::with_text(proposed);
        state.direction.submitted_generation = 3;
        // The operator typed once more after the save was dispatched.
        state.direction.edit_generation = 4;
        let receipt = mneme_desktop::model::direction::Receipt {
            pin: mneme_notes::direction::Pin {
                record: "1".repeat(32),
                revision: "2".repeat(32),
                digest: "3".repeat(64),
            },
            workspace: "4".repeat(32),
            actor: "desktop-user".to_owned(),
        };
        let _pending = apply_output(&mut state, Ok(Output::Written(receipt)));
        if !state.direction.dirty || state.direction.draft.text() != proposed {
            return Err("a completed save discarded bytes typed while it was in flight".to_owned());
        }
        Ok(())
    }

    /// The direction listing is vault-scoped: its fence is checked on every
    /// revalidation, with a note open too, and a changed fence clears it.
    #[test]
    fn an_open_note_does_not_keep_a_stale_listing() -> Result<(), String> {
        let (_temp, mut state) = super::super::tests::demo_state();
        if state.controller.is_none() {
            return Err("the fixture opened no note".to_owned());
        }
        state.direction.fence = Some(("0".repeat(32), 0));
        state.direction.listing = Some(mneme_desktop::model::direction::Listing {
            workspace: "0".repeat(32),
            generation: 0,
            scope: "project:cedar".to_owned(),
            profiles: Vec::new(),
            omitted: false,
        });
        let _polling = super::super::update(&mut state, Message::Revalidate);
        let Some(serial) = state.direction.active else {
            return Err("revalidation with a note open skipped the direction fence".to_owned());
        };
        let current = Output::Fence("1".repeat(32), 0);
        let _applied = finished(&mut state, serial, Delivery::new(Ok(current)));
        if state.direction.listing.is_some()
            || !state
                .direction
                .message
                .contains("workspace revision or eligibility changed")
        {
            return Err("a changed fence left the stale listing displayed".to_owned());
        }
        // The panel's own write is not another process's change.
        let receipt = mneme_desktop::model::direction::Receipt {
            pin: mneme_notes::direction::Pin {
                record: "5".repeat(32),
                revision: "6".repeat(32),
                digest: "7".repeat(64),
            },
            workspace: "2".repeat(32),
            actor: "desktop-user".to_owned(),
        };
        let _refreshing = apply_output(&mut state, Ok(Output::Written(receipt)));
        let recorded = state.direction.message.clone();
        let _polling = super::super::update(&mut state, Message::Revalidate);
        let Some(serial) = state.direction.active else {
            return Err("revalidation after a save skipped the direction fence".to_owned());
        };
        let after_write = Output::Fence("2".repeat(32), 0);
        let _applied = finished(&mut state, serial, Delivery::new(Ok(after_write)));
        if state.direction.message != recorded {
            return Err("the panel's own save was reported as another change".to_owned());
        }
        Ok(())
    }
}
