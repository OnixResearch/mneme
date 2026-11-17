//! Native project-direction editor and read-only handoff inspector. Storage
//! calls run off-thread; stale responses cannot overwrite an authored form.

use super::*;
use mneme_desktop::model::direction::{Edit, Listing, Manifest, Mutation, Query, Receipt, Revision, Service};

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
    listing: Option<Listing>,
    manifest: Option<Manifest>,
    history: Option<(String, u64, Vec<Revision>)>,
    message: String,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) enum Mode { #[default] Revision, Binding, Answer, Query }

#[derive(Clone, Debug)]
pub(super) enum Action {
    Id(String), Problem(String), Scope(String), Destination(String),
    Draft(iced::widget::text_editor::Action), Mode(Mode),
    List, New, Select(String), QueryForm, Inspect, History, Save, Export, Discard, Poll,
    Finished(u64, Delivery<Result<Output, String>>),
}

#[derive(Debug)]
pub(super) enum Output {
    Listing(Listing),
    Draft(Edit),
    Query(Query),
    Fence(String, u64),
    Context(Manifest),
    History(String, u64, Vec<Revision>),
    Written(Receipt),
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
    panel.message = format!("direction context cleared: {reason}; authored form retained, base must be revalidated");
}

pub(super) fn update(state: &mut State, action: Action) -> iced::Task<Message> {
    match action {
        Action::Id(value) => { state.direction.id = value; supersede(&mut state.direction); }
        Action::Problem(value) => { state.direction.problem = value; supersede(&mut state.direction); }
        Action::Scope(value) => { state.direction.handoff_scope = value; supersede(&mut state.direction); }
        Action::Destination(value) => state.direction.destination = value,
        Action::Draft(action) => {
            if action.is_edit() {
                state.direction.dirty = true;
                state.direction.edit_generation = state.direction.edit_generation.wrapping_add(1);
            }
            state.direction.draft.perform(action);
        }
        Action::Mode(mode) => state.direction.mode = mode,
        Action::Discard => {
            if !state.direction.busy {
                state.direction.draft = iced::widget::text_editor::Content::new();
                state.direction.dirty = false;
                state.direction.message = "form discarded; canonical records unchanged".to_owned();
            }
        }
        Action::Finished(serial, result) => {
            if state.direction.active != Some(serial) { return iced::Task::none(); }
            state.direction.active = None;
            state.direction.busy = false;
            let Some(result) = result.take() else { return iced::Task::none(); };
            if serial != state.direction.serial {
                return if matches!(result, Ok(Output::Written(_))) { refresh_after_mutation(state) }
                    else { iced::Task::none() };
            }
            match result {
                Err(error) => {
                    invalidate(state, "direction operation could not establish current inputs");
                    state.direction.message = format!("{error}; proposed form retained");
                }
                Ok(Output::Listing(listing)) => {
                    state.direction.fence = Some((listing.workspace.clone(), listing.generation));
                    state.direction.listing = Some(listing);
                }
                Ok(Output::Draft(edit)) => {
                    state.direction.fence = Some((edit.base.clone(), edit.generation));
                    if state.direction.dirty {
                        state.direction.message = "newer authored input retained; discard it before loading another revision".to_owned();
                    } else {
                        state.direction.id.clone_from(&edit.id);
                        match serde_json::to_string_pretty(&edit) {
                            Ok(text) => state.direction.draft = iced::widget::text_editor::Content::with_text(&text),
                            Err(error) => state.direction.message = error.to_string(),
                        }
                        state.direction.mode = Mode::Revision;
                    }
                }
                Ok(Output::Query(query)) => {
                    if !state.direction.dirty {
                        match serde_json::to_string_pretty(&query) {
                            Ok(text) => state.direction.draft = iced::widget::text_editor::Content::with_text(&text),
                            Err(error) => state.direction.message = error.to_string(),
                        }
                        state.direction.mode = Mode::Query;
                    }
                }
                Ok(Output::Fence(base, generation)) => {
                    if state.direction.fence.as_ref().is_some_and(|(observed_base, observed)| observed_base != &base || *observed != generation) {
                        invalidate(state, "workspace/eligibility changed while no note was open");
                    }
                    state.direction.fence = Some((base, generation));
                }
                Ok(Output::Context(manifest)) => {
                    state.direction.fence = Some((manifest.workspace.clone(), manifest.generation));
                    state.direction.message = format!("{}; {} — {} UTF-8 item bytes; {} visits; no absence claim",
                        manifest.selected.execution, manifest.selected.coverage,
                        manifest.selected.budget.final_text_bytes, manifest.selected.budget.retrieval_visits);
                    state.direction.manifest = Some(manifest);
                }
                Ok(Output::History(base, generation, history)) => {
                    state.direction.fence = Some((base.clone(), generation));
                    state.direction.history = Some((base, generation, history));
                }
                Ok(Output::Written(receipt)) => {
                    state.direction.dirty = state.direction.edit_generation != state.direction.submitted_generation;
                    state.direction.message = format!("recorded {} at {}; source form retained; reload before another edit",
                        receipt.pin.record, receipt.workspace);
                    state.direction.manifest = None;
                    return refresh_after_mutation(state);
                }
                Ok(Output::Exported(path)) => state.direction.message = format!("wrote current read-only context to {path}"),
            }
        }
        action => return begin(state, action),
    }
    iced::Task::none()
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
    if state.direction.dirty && matches!(action, Action::New | Action::Select(_) | Action::QueryForm) {
        state.direction.message = "save or explicitly discard the authored form before selecting another revision".to_owned();
        return iced::Task::none();
    }
    let service = vault.direction();
    let panel = &mut state.direction;
    panel.serial = panel.serial.wrapping_add(1);
    let serial = panel.serial;
    panel.active = Some(serial);
    let id = panel.id.clone();
    let problem = panel.problem.clone();
    let handoff_scope = panel.handoff_scope.clone();
    let destination = panel.destination.clone();
    let draft = panel.draft.text();
    let mode = panel.mode;
    panel.submitted_generation = panel.edit_generation;
    panel.busy = true;
    panel.message = "reading/recording exact selected inputs; no stored action is executed".to_owned();
    iced::Task::perform(async move {
        execute(service, action, id, problem, handoff_scope, destination, draft, mode)
    }, move |result| Message::Direction(Action::Finished(serial, Delivery::new(result))))
}

#[allow(clippy::too_many_arguments)] // owned inputs crossing one background task boundary
fn execute(service: Service, action: Action, id: String, problem: String, handoff_scope: String,
    destination: String, draft: String, mode: Mode) -> Result<Output, String> {
    let now = mneme_store::Clock::now(&mneme_store::SystemClock).to_rfc3339();
    let query = || -> Result<Query, String> {
        if matches!(mode, Mode::Query) {
            if draft.len() > 65_536 { return Err("context query form exceeds 64 KiB".to_owned()); }
            serde_json::from_str(&draft).map_err(|error| error.to_string())
        } else { Ok(Query::new(id.clone(), problem.clone(), now.clone(), handoff_scope.clone())) }
    };
    match action {
        Action::Poll => service.metadata().map(|(base, generation)| Output::Fence(base, generation)).map_err(|error| error.to_string()),
        Action::QueryForm => Ok(Output::Query(Query::new(id, problem, now, handoff_scope))),
        Action::List => service.list(32).map(Output::Listing).map_err(|error| error.to_string()),
        Action::New | Action::Select(_) => {
            let (base, generation) = service.metadata().map_err(|error| error.to_string())?;
            let (id, expected, profile) = if let Action::Select(id) = action {
                let current = service.history(&id, 1).map_err(|error| error.to_string())?
                    .into_iter().next().ok_or("selected direction is unavailable")?;
                (id, Some(current.pin), current.profile)
            } else {
                let digest = mneme_core::ContentDigest::of_source_bytes(format!("new-direction:{base}").as_bytes()).to_hex();
                let id = digest.get(..32).ok_or("direction identity unavailable")?.to_owned();
                (id, None, mneme_notes::direction::Profile { version: 1,
                    objective: String::new(), interpretation: String::new(), change_reason: String::new(),
                    references: Vec::new(), questions: Vec::new(), delegation: None })
            };
            Ok(Output::Draft(Edit { id, expected, base: base.clone(), generation,
                operation_key: format!("native-direction-{base}"), profile }))
        }
        Action::Inspect => service.context(&query()?).map(Output::Context).map_err(|error| error.to_string()),
        Action::History => {
            let before = service.metadata().map_err(|error| error.to_string())?;
            let history = service.history(&id, 32).map_err(|error| error.to_string())?;
            if service.metadata().map_err(|error| error.to_string())? != before {
                return Err("workspace changed during history read".to_owned());
            }
            Ok(Output::History(before.0, before.1, history))
        }
        Action::Save => {
            if draft.len() > 65_536 { return Err("direction form exceeds 64 KiB".to_owned()); }
            let result = match mode {
                Mode::Revision => service.save(&serde_json::from_str::<Edit>(&draft).map_err(|error| error.to_string())?),
                Mode::Binding => service.bind(&serde_json::from_str::<Mutation<mneme_notes::direction::Binding>>(&draft)
                    .map_err(|error| error.to_string())?),
                Mode::Answer => service.answer(&serde_json::from_str::<Mutation<mneme_notes::direction::Answer>>(&draft)
                    .map_err(|error| error.to_string())?),
                Mode::Query => return Err("a context query is read-only; choose Inspect or Export, not Commit".to_owned()),
            };
            result.map(Output::Written).map_err(|error| error.to_string())
        }
        Action::Export => service.export(&query()?, std::path::Path::new(&destination))
            .map(|_| Output::Exported(destination)).map_err(|error| error.to_string()),
        _ => Err("not a dispatched direction action".to_owned()),
    }
}

pub(super) fn view(state: &State) -> iced::Element<'_, Message> {
    let panel = &state.direction;
    let event = |action| Message::Direction(action);
    let mut column = iced::widget::column![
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
    let current = |base: &str, generation: u64| match state.controller.as_ref() {
        Some(controller) => controller.state().revision.to_hex() == base && controller.state().generation == generation,
        None => panel.fence.as_ref().is_some_and(|(revision, observed)| revision == base && *observed == generation),
    };
    if let Some(listing) = &panel.listing && current(&listing.workspace, listing.generation) {
        for revision in &listing.profiles {
            column = column.push(iced::widget::button(iced::widget::text(format!("{} · {}", revision.profile.objective, revision.pin.revision)).size(12))
                .on_press(event(Action::Select(revision.pin.record.clone()))));
        }
        if listing.omitted { column = column.push(iced::widget::text("More directions omitted by the list bound.").size(12)); }
    }
    if let Some((base, generation, history)) = &panel.history && current(base, *generation) {
        for revision in history {
            column = column.push(iced::widget::text(format!("{} by {} — {}", revision.pin.revision, revision.actor, revision.profile.change_reason)).size(12));
        }
    }
    if let Some(manifest) = &panel.manifest {
        if current(&manifest.workspace, manifest.generation) {
            if let Some(profile) = &manifest.profile {
                column = column.push(iced::widget::text(&profile.objective).size(16))
                    .push(iced::widget::text(&profile.interpretation).size(12));
            }
            for question in &manifest.questions {
                column = column.push(iced::widget::text(format!("Preference: {}\nOptions: {}\nRecommend: {}\nMeanwhile: {}",
                    question.choice, question.options.join(" / "), question.recommendation, question.meanwhile)).size(12));
            }
            for item in &manifest.selected.items {
                column = column.push(iced::widget::text(format!("{:?} · {} · applicability {:?} · independent {:?}\n{}\n{}@{}",
                    item.role, item.support.status, item.support.applicable, item.support.independent,
                    item.text, item.pin.record, item.pin.revision)).size(12));
            }
            for impact in &manifest.impacts {
                column = column.push(iced::widget::text(format!("{:?}: {}\nplanning {:?}; decisions {:?}; work {:?}; candidate {:?}; policy {:?}; verifier {:?}",
                    impact.recommendation, impact.reason, impact.planning, impact.decisions, impact.work,
                    impact.candidate, impact.policy, impact.verifier)).size(12));
            }
            for omission in &manifest.selected.omissions { column = column.push(iced::widget::text(format!("Omitted: {}", omission.reason)).size(12)); }
        } else { column = column.push(iced::widget::text("Context is behind the open workspace view; refresh and inspect again. Old text is withheld.").size(12)); }
    }
    column = column.push(iced::widget::text("Advanced form: complete Edit / Mutation<Binding> / Mutation<Answer> / Query JSON. Query form exposes exact time, revision, limits, exposure and subject comparisons for CLI/MCP parity. A stale refusal retains every proposed byte.").size(12))
        .push(iced::widget::row![
            iced::widget::button("Revision form").on_press(event(Action::Mode(Mode::Revision))),
            iced::widget::button("Attempt binding").on_press(event(Action::Mode(Mode::Binding))),
            iced::widget::button("Human answer").on_press(event(Action::Mode(Mode::Answer))),
            iced::widget::button("Context query").on_press(event(Action::QueryForm))].spacing(4))
        .push(iced::widget::text_editor(&panel.draft).height(220).on_action(|action| Message::Direction(Action::Draft(action))))
        .push(iced::widget::row![iced::widget::button("Commit authored form").on_press(event(Action::Save)),
            iced::widget::button("Discard form").on_press(event(Action::Discard))].spacing(6))
        .push(iced::widget::text_input("New local manifest file (never overwrites)", &panel.destination)
            .on_input(|text| Message::Direction(Action::Destination(text))))
        .push(iced::widget::button("Export current context").on_press(event(Action::Export)));
    column.into()
}

fn supersede(panel: &mut Panel) {
    panel.serial = panel.serial.wrapping_add(1);
    panel.manifest = None;
}

pub(super) fn is_busy(state: &State) -> bool { state.direction.busy }

pub(super) fn poll(state: &mut State) -> iced::Task<Message> {
    if state.direction.fence.is_none() || state.direction.busy || state.work.command.instruction.is_some() {
        iced::Task::none()
    } else { begin(state, Action::Poll) }
}
