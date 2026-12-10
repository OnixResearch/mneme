//! Native question/details, structured edit and exact-source citation surface.

use super::*;

mod pane;
pub(super) use pane::*;

const EDITOR: &str = "mneme.research.editor";
const RESULT: &str = "mneme.research.result";
const PASSAGE: &str = "mneme.research.passage";

#[derive(Default)]
pub(super) struct Panel {
    pub is_open: bool,
    pub busy: bool,
    ticket: u64,
    listing: Option<mneme_desktop::model::research::Listing>,
    offset: u32,
    selected: usize,
    selected_passage: usize,
    result_query: String,
    projection: Option<mneme_desktop::model::research::Projection>,
    edit: Option<mneme_desktop::model::research::Edit>,
    editor: iced::widget::text_editor::Content,
    dirty: bool,
    question: String,
    target: String,
    interpretation: String,
    relation: mneme_desktop::model::research::Relation,
    slots: std::collections::BTreeMap<String, mneme_desktop::model::research::passage::Selection>,
    focused_slot: Option<String>,
    source_generation: u64,
    copy_after_select: bool,
    opened: Option<mneme_desktop::model::research::passage::Opened>,
    evidence_opened: Option<mneme_desktop::model::research::EvidenceSource>,
    adr_executable: String,
    adr_store: String,
    adr_document: String,
    source: iced::widget::text_editor::Content,
    message: String,
}

pub(super) struct SummaryItem {
    pub(super) title: String,
    pub(super) is_selected: bool,
}

pub(super) struct Summary {
    pub(super) is_busy: bool,
    pub(super) is_editing: bool,
    pub(super) is_dirty: bool,
    pub(super) result_query: String,
    pub(super) items: Vec<SummaryItem>,
}

impl Panel {
    pub(super) fn summary(&self) -> Summary {
        let items = self
            .listing
            .as_ref()
            .map(|listing| {
                listing
                    .entries
                    .iter()
                    .enumerate()
                    .map(|(index, item)| SummaryItem {
                        title: item.question.clone(),
                        is_selected: index == self.selected,
                    })
                    .collect()
            })
            .unwrap_or_default();
        Summary {
            is_busy: self.busy,
            is_editing: self.edit.is_some(),
            is_dirty: self.dirty,
            result_query: self.result_query.clone(),
            items,
        }
    }
}

#[derive(Debug, Clone)]
pub(super) enum Event {
    Open,
    Close,
    Reload,
    Page(bool),
    Step(bool),
    OpenSelected,
    Select(String),
    New,
    Edit,
    Save,
    DiscardEdit,
    Reconcile,
    ResultQuery(String),
    EditAction(iced::widget::text_editor::Action),
    Question(String),
    Target(String),
    Interpretation(String),
    Relation(mneme_desktop::model::research::Relation),
    SelectPassage,
    Copy,
    Attach,
    Reopen(mneme_desktop::model::research::passage::Citation),
    Return,
    LiveUrl(mneme_desktop::model::research::passage::Citation),
    StepPassage(bool),
    OpenSelectedPassage,
    SourceAction(iced::widget::text_editor::Action),
    Evidence(mneme_desktop::model::research::RecordPin),
    FirstEvidence,
    AdrExecutable(String),
    AdrStore(String),
    AdrDocument(String),
    ProjectAdr,
    Finished(u64, std::sync::Arc<Result<Output, String>>),
}

#[derive(Clone, Debug)]
pub(super) enum Output {
    List(mneme_desktop::model::research::Listing),
    Projection(mneme_desktop::model::research::Projection),
    Edit(mneme_desktop::model::research::Edit),
    Reconciled(mneme_desktop::model::research::Edit),
    Selected(String, mneme_desktop::model::research::passage::Selection),
    Saved(mneme_desktop::model::research::Saved),
    Opened(mneme_desktop::model::research::passage::Opened),
    Copied(String),
    LiveUrlCopied(String),
    Evidence(mneme_desktop::model::research::EvidenceSource),
}

pub(super) fn invalidate(state: &mut State, reason: &str) {
    let panel = &mut state.research;
    panel.ticket = panel.ticket.saturating_add(1);
    panel.busy = false;
    panel.listing = None;
    panel.projection = None;
    panel.slots.clear();
    panel.focused_slot = None;
    panel.copy_after_select = false;
    panel.opened = None;
    panel.evidence_opened = None;
    panel.source = iced::widget::text_editor::Content::new();
    // Proposed text may contain a forgotten quotation. It is no exception to
    // erasure, unlike an ordinary stale-base conflict which retains it.
    panel.edit = None;
    panel.editor = iced::widget::text_editor::Content::new();
    panel.interpretation.clear();
    panel.message = format!("research content cleared: {reason}");
}

pub(super) fn source_changed(state: &mut State) {
    state.research.source_generation = state.research.source_generation.saturating_add(1);
    if let Some(document) = state
        .controller
        .as_ref()
        .map(|c| c.state().document.to_hex())
    {
        state
            .research
            .slots
            .retain(|key, _| !key.starts_with(&document));
    }
}

fn start(
    state: &mut State,
    run: impl FnOnce(mneme_desktop::notes::Vault) -> Result<Output, String> + Send + 'static,
) -> iced::Task<Message> {
    if state.research.busy || state.work.command.instruction.is_some() {
        state.research.message =
            "another workspace command is running; nothing was dispatched".to_owned();
        return iced::Task::none();
    }
    let Some(vault) = state.vault.clone() else {
        return iced::Task::none();
    };
    state.research.busy = true;
    state.research.ticket = state.research.ticket.saturating_add(1);
    let ticket = state.research.ticket;
    iced::Task::perform(async move { run(vault) }, move |result| {
        Message::Research(Event::Finished(ticket, std::sync::Arc::new(result)))
    })
}

fn list(state: &mut State) -> iced::Task<Message> {
    let offset = state.research.offset;
    start(state, move |vault| {
        vault
            .research_list(offset, 20)
            .map(Output::List)
            .map_err(|e| e.to_string())
    })
}

pub(super) fn update(state: &mut State, event: Event) -> iced::Task<Message> {
    match event {
        Event::Open => open_panel(state),
        Event::Close => close_panel(state),
        Event::Reload => list(state),
        Event::Page(is_next) => page(state, is_next),
        Event::Step(is_next) => step(state, is_next),
        Event::OpenSelected => open_selected(state),
        Event::Select(id) => select_record(state, id),
        Event::New => new_investigation(state),
        Event::Edit => edit_investigation(state),
        Event::Save => save_edit(state),
        Event::DiscardEdit => {
            update_discard_edit(state);
            iced::Task::none()
        }
        Event::Reconcile => reconcile_edit(state),
        Event::ResultQuery(query) => {
            update_result_query(state, query);
            iced::Task::none()
        }
        Event::EditAction(action) => {
            let is_editing = matches!(&action, iced::widget::text_editor::Action::Edit(_));
            state.research.editor.perform(action);
            state.research.dirty |= is_editing;
            iced::Task::none()
        }
        Event::Question(question) => assign_field(&mut state.research.question, question),
        Event::Target(target) => assign_field(&mut state.research.target, target),
        Event::Interpretation(text) => assign_field(&mut state.research.interpretation, text),
        Event::Relation(relation) => assign_field(&mut state.research.relation, relation),
        Event::SelectPassage => {
            state.research.copy_after_select = false;
            select(state)
        }
        Event::Copy => copy_citation(state),
        Event::Attach => attach_selection(state),
        Event::Reopen(citation) => reopen_passage(state, citation),
        Event::StepPassage(is_next) => step_passage(state, is_next),
        Event::OpenSelectedPassage => open_selected_passage(state),
        Event::LiveUrl(citation) => copy_live_url(state, citation),
        Event::Evidence(pin) => inspect_evidence(state, pin),
        Event::FirstEvidence => first_evidence(state),
        Event::AdrExecutable(path) => assign_field(&mut state.research.adr_executable, path),
        Event::AdrStore(path) => assign_field(&mut state.research.adr_store, path),
        Event::AdrDocument(id) => assign_field(&mut state.research.adr_document, id),
        Event::ProjectAdr => project_adr(state),
        Event::Return => return_to_result(state),
        Event::SourceAction(action) => {
            if !matches!(action, iced::widget::text_editor::Action::Edit(_)) {
                state.research.source.perform(action);
            }
            iced::Task::none()
        }
        Event::Finished(ticket, result) => finished(state, ticket, result.as_ref()),
    }
}

fn open_panel(state: &mut State) -> iced::Task<Message> {
    state.research.is_open = true;
    list(state)
}

/// A control replaced one panel field; nothing runs until the reader submits.
fn assign_field<T>(field: &mut T, value: T) -> iced::Task<Message> {
    *field = value;
    iced::Task::none()
}

fn close_panel(state: &mut State) -> iced::Task<Message> {
    state.research.is_open = false;
    iced::widget::operation::focus(FOCUS_EDITOR)
}

fn page(state: &mut State, is_next: bool) -> iced::Task<Message> {
    state.research.offset = if is_next {
        state.research.offset.saturating_add(20)
    } else {
        state.research.offset.saturating_sub(20)
    };
    state.research.selected = 0;
    list(state)
}

fn step(state: &mut State, is_next: bool) -> iced::Task<Message> {
    let count = state
        .research
        .listing
        .as_ref()
        .map_or(0, |l| l.entries.len());
    state.research.selected = if is_next {
        state
            .research
            .selected
            .saturating_add(1)
            .min(count.saturating_sub(1))
    } else {
        state.research.selected.saturating_sub(1)
    };
    state.research.message = format!(
        "Selected investigation {} of {count}; Alt+Enter opens",
        state.research.selected + 1
    );
    iced::widget::operation::focus(RESULT)
}

fn open_selected(state: &mut State) -> iced::Task<Message> {
    let id = state
        .research
        .listing
        .as_ref()
        .and_then(|l| l.entries.get(state.research.selected))
        .map(|s| s.pin.record.clone());
    match id {
        Some(id) => select_record(state, id),
        None => iced::Task::none(),
    }
}

fn select_record(state: &mut State, id: String) -> iced::Task<Message> {
    if state.research.dirty {
        state.research.message =
            "save or close the proposed edit first; it has not been replaced".to_owned();
        return iced::Task::none();
    }
    start(state, move |vault| {
        let id = mneme_core::RecordId::from_hex(&id).map_err(str::to_owned)?;
        vault
            .research_projection(id, None, 32)
            .map(Output::Projection)
            .map_err(|e| e.to_string())
    })
}

fn new_investigation(state: &mut State) -> iced::Task<Message> {
    if state.research.dirty {
        state.research.message =
            "proposed edits retained; commit or discard explicitly before creating another"
                .to_owned();
        return iced::Task::none();
    }
    let question = state.research.question.clone();
    start(state, move |vault| {
        vault
            .prepare_research(None, Some(&question))
            .map(Output::Edit)
            .map_err(|e| e.to_string())
    })
}

fn edit_investigation(state: &mut State) -> iced::Task<Message> {
    if state.research.dirty {
        state.research.message =
            "proposed edits retained; save or close explicitly before loading another base"
                .to_owned();
        return iced::Task::none();
    }
    let Some(id) = state
        .research
        .projection
        .as_ref()
        .map(|p| p.pin.record.clone())
    else {
        return iced::Task::none();
    };
    start(state, move |vault| {
        vault
            .prepare_research(Some(&id), None)
            .map(Output::Edit)
            .map_err(|e| e.to_string())
    })
}

fn save_edit(state: &mut State) -> iced::Task<Message> {
    let Some(mut edit) = state.research.edit.clone() else {
        return iced::Task::none();
    };
    let text = state.research.editor.text();
    if text.len() > mneme_desktop::model::research::MAX_BYTES {
        state.research.message = "proposed investigation exceeds 256 KiB".to_owned();
        return iced::Task::none();
    }
    match serde_json::from_str(&text) {
        Ok(proposal) => edit.proposal = proposal,
        Err(error) => {
            state.research.message =
                format!("invalid structured edit: {error}; your text is retained");
            return iced::Task::none();
        }
    }
    // Do not silently replace edit.base or its operation key after conflict.
    state.research.edit = Some(edit.clone());
    start(state, move |vault| {
        vault
            .save_research(&edit)
            .map(Output::Saved)
            .map_err(|e| format!("{e}; proposed edit retained; reconcile explicitly"))
    })
}

fn reconcile_edit(state: &mut State) -> iced::Task<Message> {
    let Some(edit) = state.research.edit.clone() else {
        return iced::Task::none();
    };
    let proposed = state.research.editor.text();
    let proposal =
        match serde_json::from_str::<mneme_desktop::model::research::Investigation>(&proposed) {
            Ok(proposal) => proposal,
            Err(error) => {
                state.research.message = error.to_string();
                return iced::Task::none();
            }
        };
    start(state, move |vault| {
        let mut next = vault
            .prepare_research(Some(&edit.id), None)
            .map_err(|e| e.to_string())?;
        proposal.preserves(&next.proposal)?;
        next.proposal = proposal;
        Ok(Output::Reconciled(next))
    })
}

/// A closed panel first selects the pending passage and copies once that
/// selection arrives.
fn copy_citation(state: &mut State) -> iced::Task<Message> {
    if !state.research.is_open {
        state.research.copy_after_select = true;
        return select(state);
    }
    let Some((_, selection)) = selected(state) else {
        return iced::Task::none();
    };
    start(state, move |vault| {
        vault
            .copy_passage(&selection, &selection.view, selection.view_generation)
            .map(Output::Copied)
            .map_err(|e| e.to_string())
    })
}

fn attach_selection(state: &mut State) -> iced::Task<Message> {
    if state.research.dirty {
        state.research.message = "save/reconcile or explicitly discard the proposed edit before attaching; your text is retained".to_owned();
        return iced::Task::none();
    }
    let Some((_, selection)) = selected(state) else {
        return iced::Task::none();
    };
    let Some(projection) = state.research.projection.as_ref() else {
        state.research.message = "select an investigation before attaching".to_owned();
        return iced::Task::none();
    };
    let key_bytes = match serde_json::to_vec(&(
        &projection.pin,
        &selection,
        &state.research.target,
        &state.research.interpretation,
        state.research.relation,
    )) {
        Ok(bytes) => bytes,
        Err(error) => {
            state.research.message = error.to_string();
            return iced::Task::none();
        }
    };
    let operation = mneme_core::ContentDigest::of_source_bytes(&key_bytes).to_hex();
    let edit = mneme_desktop::model::research::Edit {
        id: projection.pin.record.clone(),
        expected: Some(projection.pin.revision.clone()),
        base: projection.current_revision.clone(),
        generation: projection.generation,
        operation_key: format!("passage-{operation}"),
        proposal: projection.data.clone(),
    };
    let target = if state.research.target.trim().is_empty() {
        "investigation".to_owned()
    } else {
        state.research.target.clone()
    };
    let interpretation = state.research.interpretation.clone();
    let relation = state.research.relation;
    start(state, move |vault| {
        let passage_use = crate::model::research::PassageUse {
            target: &target,
            interpretation: &interpretation,
            relation,
        };
        vault
            .attach_passage(
                &edit,
                &selection,
                (&selection.view, selection.view_generation),
                passage_use,
            )
            .map(Output::Saved)
            .map_err(|e| e.to_string())
    })
}

fn reopen_passage(
    state: &mut State,
    citation: mneme_desktop::model::research::passage::Citation,
) -> iced::Task<Message> {
    state.research.is_open = true;
    start(state, move |vault| {
        vault
            .open_passage(&citation)
            .map(Output::Opened)
            .map_err(|e| e.to_string())
    })
}

fn step_passage(state: &mut State, is_next: bool) -> iced::Task<Message> {
    let Some(projection) = &state.research.projection else {
        return iced::Task::none();
    };
    let count = projection.data.passages.len();
    state.research.selected_passage = if is_next {
        state
            .research
            .selected_passage
            .saturating_add(1)
            .min(count.saturating_sub(1))
    } else {
        state.research.selected_passage.saturating_sub(1)
    };
    state.research.message = projection
        .data
        .passages
        .get(state.research.selected_passage)
        .map_or_else(
            || "No saved passage".to_owned(),
            |p| {
                format!(
                    "Selected passage {}: {} · {:?} on {}",
                    state.research.selected_passage + 1,
                    p.id,
                    p.relation,
                    p.target
                )
            },
        );
    iced::Task::none()
}

fn open_selected_passage(state: &mut State) -> iced::Task<Message> {
    let citation = state
        .research
        .projection
        .as_ref()
        .and_then(|p| p.data.passages.get(state.research.selected_passage))
        .map(|p| p.citation.clone());
    match citation {
        Some(citation) => reopen_passage(state, citation),
        None => {
            state.research.message = "No saved passage selected".to_owned();
            iced::Task::none()
        }
    }
}

fn copy_live_url(
    state: &mut State,
    citation: mneme_desktop::model::research::passage::Citation,
) -> iced::Task<Message> {
    start(state, move |vault| {
        let opened = vault.open_passage(&citation).map_err(|e| e.to_string())?;
        opened
            .source_url
            .map(Output::LiveUrlCopied)
            .ok_or_else(|| "No recorded live URL".to_owned())
    })
}

fn inspect_evidence(
    state: &mut State,
    pin: mneme_desktop::model::research::RecordPin,
) -> iced::Task<Message> {
    start(state, move |vault| {
        vault
            .open_research_evidence(&pin)
            .map(Output::Evidence)
            .map_err(|e| e.to_string())
    })
}

fn first_evidence(state: &mut State) -> iced::Task<Message> {
    match next_evidence(&state.research) {
        Some(pin) => inspect_evidence(state, pin),
        None => {
            state.research.message =
                "No readable evidence within this projection's bounds".to_owned();
            iced::Task::none()
        }
    }
}

fn project_adr(state: &mut State) -> iced::Task<Message> {
    if state.research.dirty {
        state.research.message =
            "save/discard the proposed edit before capturing native state".to_owned();
        return iced::Task::none();
    }
    let Some(id) = state
        .research
        .projection
        .as_ref()
        .map(|p| p.pin.record.clone())
    else {
        return iced::Task::none();
    };
    let executable = std::path::PathBuf::from(&state.research.adr_executable);
    let store = std::path::PathBuf::from(&state.research.adr_store);
    let document = state.research.adr_document.clone();
    start(state, move |vault| {
        vault
            .project_research_adr(&id, &executable, &store, &document)
            .map(Output::Saved)
            .map_err(|e| e.to_string())
    })
}

fn return_to_result(state: &mut State) -> iced::Task<Message> {
    state.research.opened = None;
    state.research.evidence_opened = None;
    state.research.source = iced::widget::text_editor::Content::new();
    state.research.is_open = true;
    state.research.message =
        "Returned to the originating investigation and selected revision".to_owned();
    iced::widget::operation::focus(RESULT)
}

/// A finished background command is applied only for the ticket it was started
/// under; anything else was superseded.
fn finished(
    state: &mut State,
    ticket: u64,
    result: &Result<Output, String>,
) -> iced::Task<Message> {
    if ticket != state.research.ticket || !state.research.busy {
        return iced::Task::none();
    }
    state.research.busy = false;
    finish(state, result)
}

fn update_discard_edit(state: &mut State) {
    state.research.edit = None;
    state.research.editor = iced::widget::text_editor::Content::new();
    state.research.dirty = false;
    state.research.message =
        "Proposed investigation edit discarded explicitly; committed history unchanged".to_owned();
}

fn update_result_query(state: &mut State, query: String) {
    state.research.result_query = query.clone();
    if let Some(listing) = &state.research.listing
        && let Some(index) = listing
            .entries
            .iter()
            .position(|e| e.question.to_lowercase().contains(&query.to_lowercase()))
    {
        state.research.selected = index;
    }
}

fn selected(
    state: &mut State,
) -> Option<(String, mneme_desktop::model::research::passage::Selection)> {
    let key = state.research.focused_slot.clone()?;
    let selection = state.research.slots.get(&key)?.clone();
    Some((key, selection))
}

fn next_evidence(panel: &Panel) -> Option<mneme_desktop::model::research::RecordPin> {
    let mut evidence = panel
        .projection
        .as_ref()?
        .supports
        .iter()
        .flat_map(|s| &s.evidence);
    let first = &evidence.next()?.pin;
    let Some(opened) = &panel.evidence_opened else {
        return Some(first.clone());
    };
    let mut is_found = *first == opened.evidence;
    for candidate in evidence {
        if is_found {
            return Some(candidate.pin.clone());
        }
        is_found = candidate.pin == opened.evidence;
    }
    Some(first.clone())
}

fn select(state: &mut State) -> iced::Task<Message> {
    let Some(controller) = state.controller.as_ref() else {
        return iced::Task::none();
    };
    let document = controller.state();
    let source = state.editor.text();
    if document.unavailable.is_some() || document.draft.is_some() || source != document.source {
        state.research.copy_after_select = false;
        state.research.message =
            "selection is draft or unavailable; commit it before citing".to_owned();
        return iced::Task::none();
    }
    let selected = selection_range(state, &source);
    let (key, range) = match selected {
        Ok(value) => value,
        Err(error) => {
            state.research.copy_after_select = false;
            state.research.message = error;
            return iced::Task::none();
        }
    };
    let generation = state.research.source_generation;
    let request = mneme_desktop::model::research::Select {
        document: document.document.to_hex(),
        view: key.clone(),
        view_generation: generation,
        workspace_revision: document.revision.to_hex(),
        generation: document.generation,
        start: range.start as u64,
        end: range.end as u64,
    };
    state.research.is_open = true;
    start(state, move |vault| {
        vault
            .select_passage(&request)
            .map(|s| Output::Selected(key, s))
            .map_err(|e| e.to_string())
    })
}

fn selection_range(
    state: &State,
    source: &str,
) -> Result<(String, std::ops::Range<usize>), String> {
    let document = state
        .controller
        .as_ref()
        .ok_or("no note is open")?
        .state()
        .document;
    let (content, map, key) = match state.editing.writing {
        editing::Writing::Rendered => {
            let lines = state.editing.active_part.as_ref().ok_or("click a rendered part to select its exact captured source; generated positions cannot be cited")?;
            let start = source
                .split_inclusive('\n')
                .take(lines.start)
                .map(str::len)
                .sum::<usize>();
            let shown = state.editing.part_editor.text();
            let map = mneme_desktop::model::research::passage::SourceMap::part(
                source,
                start..start + shown.len(),
                &shown,
            )?;
            (
                &state.editing.part_editor,
                map,
                format!("{}:part:{}-{}", document.to_hex(), lines.start, lines.end),
            )
        }
        editing::Writing::Source => (
            &state.editor,
            mneme_desktop::model::research::passage::SourceMap::identity(source)?,
            format!("{}:source", document.to_hex()),
        ),
    };
    let displayed = content.text();
    let cursor = content.cursor();
    let anchor = cursor.selection.ok_or("select a nonempty passage first")?;
    let first = position_offset(&displayed, anchor)?;
    let last = position_offset(&displayed, cursor.position)?;
    let range = first.min(last)..first.max(last);
    // Check the widget's own selection too: a coordinate conversion with a
    // different column convention must never silently quote another phrase.
    if content.selection().as_deref() != displayed.get(range.clone()) {
        return Err("text widget selection has no checked UTF-8 mapping".to_owned());
    }
    Ok((key, map.source_range(source, range)?))
}

fn position_offset(
    source: &str,
    position: iced::widget::text_editor::Position,
) -> Result<usize, String> {
    if position.line > source.bytes().filter(|b| *b == b'\n').count() {
        return Err("line lies outside source".to_owned());
    }
    let prefix = source
        .split_inclusive('\n')
        .take(position.line)
        .map(str::len)
        .sum::<usize>();
    let line = source
        .get(prefix..)
        .ok_or("line lies outside source")?
        .split('\n')
        .next()
        .ok_or("line unavailable")?;
    // The pinned Iced renderer passes cosmic-text Cursor.index directly; it
    // is a UTF-8 byte offset, not a character or a display-cell column.
    if position.column > line.len() || !line.is_char_boundary(position.column) {
        return Err("column is outside retained UTF-8 boundaries".to_owned());
    }
    Ok(prefix + position.column)
}

fn byte_position(source: &str, offset: usize) -> iced::widget::text_editor::Position {
    let before = &source[..offset];
    iced::widget::text_editor::Position {
        line: before.bytes().filter(|b| *b == b'\n').count(),
        column: before.rsplit('\n').next().map_or(0, str::len),
    }
}

/// The evidence range as an editor cursor. Both retained byte offsets must be
/// addressable on this platform; a range that is not is reported, not guessed.
fn evidence_cursor(
    source: &str,
    start: u64,
    end: u64,
) -> Option<iced::widget::text_editor::Cursor> {
    let start = usize::try_from(start).ok()?;
    let end = usize::try_from(end).ok()?;
    Some(iced::widget::text_editor::Cursor {
        position: byte_position(source, end),
        selection: Some(byte_position(source, start)),
    })
}

fn finish(state: &mut State, result: &Result<Output, String>) -> iced::Task<Message> {
    match result {
        Err(error) => failure(state, error),
        Ok(Output::List(listing)) => finish_list(state, listing),
        Ok(Output::Projection(projection)) => finish_projection(state, projection),
        Ok(Output::Edit(edit) | Output::Reconciled(edit)) => {
            finish_edit(state, edit, matches!(result, Ok(Output::Reconciled(_))))
        }
        Ok(Output::Selected(key, selection)) => finish_selected(state, key, selection),
        Ok(Output::Saved(saved)) => finish_saved(state, saved),
        Ok(Output::Opened(opened)) => finish_opened(state, opened),
        Ok(Output::Evidence(evidence)) => finish_evidence(state, evidence),
        Ok(Output::Copied(text)) => finish_copied(state, text),
        Ok(Output::LiveUrlCopied(url)) => finish_live_url(state, url),
    }
}

fn failure(state: &mut State, error: &str) -> iced::Task<Message> {
    state.research.copy_after_select = false;
    state.research.message = error.to_owned();
    iced::Task::none()
}

fn finish_list(
    state: &mut State,
    listing: &mneme_desktop::model::research::Listing,
) -> iced::Task<Message> {
    state.research.listing = Some(listing.clone());
    state.research.message =
        "Investigation list loaded; Alt+Shift+Right/Left selects, Alt+Enter opens".to_owned();
    iced::Task::none()
}

fn finish_projection(
    state: &mut State,
    projection: &mneme_desktop::model::research::Projection,
) -> iced::Task<Message> {
    state.research.projection = Some(projection.clone());
    state.research.message =
        "Selected committed investigation; support is evaluated at the labelled current revision"
            .to_owned();
    iced::Task::none()
}

/// The proposed edit is shown as pretty JSON; a reconciled proposal stays dirty
/// until it is committed or discarded explicitly.
fn finish_edit(
    state: &mut State,
    edit: &mneme_desktop::model::research::Edit,
    is_reconciled: bool,
) -> iced::Task<Message> {
    match serde_json::to_string_pretty(&edit.proposal) {
        Ok(text) => {
            state.research.editor = iced::widget::text_editor::Content::with_text(&text);
            state.research.edit = Some(edit.clone());
            state.research.dirty = is_reconciled;
            iced::widget::operation::focus(EDITOR)
        }
        Err(error) => {
            state.research.message = error.to_string();
            iced::Task::none()
        }
    }
}

fn finish_selected(
    state: &mut State,
    key: &str,
    selection: &mneme_desktop::model::research::passage::Selection,
) -> iced::Task<Message> {
    if selection.view_generation != state.research.source_generation {
        state.research.message = "selection response is stale; select again".to_owned();
        return iced::Task::none();
    }
    state
        .research
        .slots
        .insert(key.to_owned(), selection.clone());
    state.research.focused_slot = Some(key.to_owned());
    state.research.message = format!(
        "Selected UTF-8 bytes {}..{} in {} · {}",
        selection.citation.start,
        selection.citation.end,
        selection.citation.source_revision,
        selection.citation.representation
    );
    if std::mem::take(&mut state.research.copy_after_select) {
        return copy_citation(state);
    }
    if state.research.listing.is_none() {
        return list(state);
    }
    iced::Task::none()
}

fn finish_saved(
    state: &mut State,
    saved: &mneme_desktop::model::research::Saved,
) -> iced::Task<Message> {
    state.research.edit = None;
    state.research.dirty = false;
    state.research.message = format!(
        "Committed investigation {} at {}; prior decisions retained",
        saved.id, saved.workspace_revision
    );
    select_record(state, saved.id.clone())
}

fn finish_opened(
    state: &mut State,
    opened: &mneme_desktop::model::research::passage::Opened,
) -> iced::Task<Message> {
    state.research.evidence_opened = None;
    state.research.source = iced::widget::text_editor::Content::with_text(&opened.source);
    if let Ok(range) = opened.citation.range() {
        state
            .research
            .source
            .move_to(iced::widget::text_editor::Cursor {
                position: byte_position(&opened.source, range.end),
                selection: Some(byte_position(&opened.source, range.start)),
            });
    }
    state.research.opened = Some(opened.clone());
    state.research.message =
        "Exact retained source; highlighted passage. Alt+Left returns to investigation".to_owned();
    iced::widget::operation::focus(PASSAGE)
}

fn finish_evidence(
    state: &mut State,
    evidence: &mneme_desktop::model::research::EvidenceSource,
) -> iced::Task<Message> {
    state.research.opened = None;
    state.research.source = iced::widget::text_editor::Content::with_text(&evidence.source);
    match evidence_cursor(&evidence.source, evidence.start, evidence.end) {
        Some(cursor) => state.research.source.move_to(cursor),
        None => {
            state.research.message =
                "Evidence offsets are not addressable on this platform; the source is shown from its start"
                    .to_owned();
        }
    }
    state.research.evidence_opened = Some(evidence.clone());
    iced::widget::operation::focus(PASSAGE)
}

fn finish_copied(state: &mut State, text: &str) -> iced::Task<Message> {
    state.research.message =
        "Validated exact citation copied; source was reread under current access".to_owned();
    iced::clipboard::write(text.to_owned())
}

fn finish_live_url(state: &mut State, url: &str) -> iced::Task<Message> {
    state.research.message =
        "Live URL copied for explicit external opening; it is not the retained source".to_owned();
    iced::clipboard::write(url.to_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn reconciled_proposal_cannot_be_discarded_by_an_attachment() -> Result<(), String> {
        let mut state = super::State::default();
        let edit = mneme_desktop::model::research::Edit {
            id: "01010101010101010101010101010101".to_owned(),
            base: "synthetic-base-not-submitted".to_owned(),
            generation: 0,
            expected: None,
            operation_key: "retained-user-intent".to_owned(),
            proposal: mneme_desktop::model::research::Investigation::new(
                "Preserve my reconciled proposal".to_owned(),
            ),
        };
        let _focus = super::finish(&mut state, &Ok(super::Output::Reconciled(edit)));
        let proposed = state.research.editor.text();
        let _not_dispatched = super::update(&mut state, super::Event::Attach);
        if !state.research.dirty
            || state.research.editor.text() != proposed
            || !state.research.message.contains("your text is retained")
            || state
                .research
                .edit
                .as_ref()
                .map(|e| e.operation_key.as_str())
                != Some("retained-user-intent")
        {
            return Err(
                "attachment discarded or submitted an unsaved reconciled proposal".to_owned(),
            );
        }
        Ok(())
    }

    #[test]
    fn unicode_byte_cursors_select_the_exact_repeated_passage() -> Result<(), String> {
        let source = "# Capture\n\né é repeated · é é repeated\n```rust\nlet s = \"é\";\n```\n";
        let quote = "é é repeated";
        let start = source
            .match_indices(quote)
            .nth(1)
            .ok_or("fixture quotation absent")?
            .0;
        let mut content = iced::widget::text_editor::Content::<iced::Renderer>::with_text(source);
        let anchor = super::byte_position(source, start);
        let position = super::byte_position(source, start + quote.len());
        content.move_to(iced::widget::text_editor::Cursor {
            position,
            selection: Some(anchor),
        });
        if content.selection().as_deref() != Some(quote)
            || super::position_offset(source, anchor)? != start
            || super::position_offset(source, position)? != start + quote.len()
        {
            return Err("native cursor conversion selected another Unicode passage".to_owned());
        }
        if super::position_offset(
            source,
            iced::widget::text_editor::Position {
                line: anchor.line,
                column: anchor.column + 1,
            },
        )
        .is_ok()
            || super::position_offset(
                source,
                iced::widget::text_editor::Position {
                    line: 100,
                    column: 0,
                },
            )
            .is_ok()
        {
            return Err("invalid UTF-8 or line position was guessed".to_owned());
        }
        Ok(())
    }

    /// Select the whole open note in the source editor.
    fn select_all(state: &mut super::State) {
        for action in [
            iced::widget::text_editor::Action::Move(
                iced::widget::text_editor::Motion::DocumentStart,
            ),
            iced::widget::text_editor::Action::Select(
                iced::widget::text_editor::Motion::DocumentEnd,
            ),
        ] {
            let _moved = super::super::update(state, super::Message::Edit(action));
        }
    }

    /// A passage selected in unsaved text is refused before any citation
    /// request; the same selection in committed text starts one.
    #[test]
    fn a_draft_selection_never_becomes_a_citation_request() {
        let (_committed_vault, mut committed) = super::super::tests::demo_state();
        committed.editing.writing = super::editing::Writing::Source;
        select_all(&mut committed);
        let _selecting = super::update(&mut committed, super::Event::SelectPassage);
        assert!(committed.research.busy, "{}", committed.research.message);

        let (_drafted_vault, mut drafted) = super::super::tests::demo_state();
        drafted.editing.writing = super::editing::Writing::Source;
        let _edited = super::super::update(
            &mut drafted,
            super::Message::Edit(iced::widget::text_editor::Action::Edit(
                iced::widget::text_editor::Edit::Insert('x'),
            )),
        );
        select_all(&mut drafted);
        let _refused = super::update(&mut drafted, super::Event::SelectPassage);
        assert!(!drafted.research.busy, "a draft selection was dispatched");
        assert_eq!(
            drafted.research.message,
            "selection is draft or unavailable; commit it before citing"
        );
        assert!(drafted.research.slots.is_empty());
    }
}
