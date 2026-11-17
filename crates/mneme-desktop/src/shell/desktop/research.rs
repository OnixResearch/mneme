//! Native question/details, structured edit and exact-source citation surface.

use super::*;
use mneme_desktop::model::research as domain;

const EDITOR: &str = "mneme.research.editor";
const RESULT: &str = "mneme.research.result";
const PASSAGE: &str = "mneme.research.passage";

#[derive(Default)]
pub(super) struct Panel {
    pub is_open: bool,
    pub busy: bool,
    ticket: u64,
    listing: Option<domain::Listing>,
    offset: usize,
    selected: usize,
    selected_passage: usize,
    result_query: String,
    projection: Option<domain::Projection>,
    edit: Option<domain::Edit>,
    editor: iced::widget::text_editor::Content,
    dirty: bool,
    question: String,
    target: String,
    interpretation: String,
    relation: domain::Relation,
    slots: std::collections::BTreeMap<String, domain::passage::Selection>,
    focused_slot: Option<String>,
    source_generation: u64,
    copy_after_select: bool,
    opened: Option<domain::passage::Opened>,
    evidence_opened: Option<domain::EvidenceSource>,
    adr_executable: String,
    adr_store: String,
    adr_document: String,
    source: iced::widget::text_editor::Content,
    message: String,
}

#[derive(Debug, Clone)]
pub(super) enum Event {
    Open, Close, Reload, Page(bool), Step(bool), OpenSelected,
    Select(String), New, Edit, Save, DiscardEdit, Reconcile, ResultQuery(String), EditAction(iced::widget::text_editor::Action),
    Question(String), Target(String), Interpretation(String), Relation(domain::Relation),
    SelectPassage, Copy, Attach, Reopen(domain::passage::Citation), Return, LiveUrl(domain::passage::Citation),
    StepPassage(bool), OpenSelectedPassage,
    SourceAction(iced::widget::text_editor::Action),
    Evidence(domain::RecordPin), FirstEvidence,
    AdrExecutable(String), AdrStore(String), AdrDocument(String), ProjectAdr,
    Finished(u64, std::sync::Arc<Result<Output, String>>),
}

#[derive(Clone, Debug)]
pub(super) enum Output {
    List(domain::Listing), Projection(domain::Projection), Edit(domain::Edit), Reconciled(domain::Edit),
    Selected(String, domain::passage::Selection), Saved(domain::Saved),
    Opened(domain::passage::Opened), Copied(String), LiveUrlCopied(String),
    Evidence(domain::EvidenceSource),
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
    if let Some(document) = state.controller.as_ref().map(|c| c.state().document.to_hex()) {
        state.research.slots.retain(|key, _| !key.starts_with(&document));
    }
}

fn start(state: &mut State, run: impl FnOnce(mneme_desktop::notes::Vault) -> Result<Output, String> + Send + 'static) -> iced::Task<Message> {
    if state.research.busy || state.work.command.instruction.is_some() {
        state.research.message = "another workspace command is running; nothing was dispatched".to_owned();
        return iced::Task::none();
    }
    let Some(vault) = state.vault.clone() else { return iced::Task::none(); };
    state.research.busy = true;
    state.research.ticket = state.research.ticket.saturating_add(1);
    let ticket = state.research.ticket;
    iced::Task::perform(async move { run(vault) }, move |result| {
        Message::Research(Event::Finished(ticket, std::sync::Arc::new(result)))
    })
}

fn list(state: &mut State) -> iced::Task<Message> {
    let offset = state.research.offset;
    start(state, move |vault| vault.research_list(offset, 20).map(Output::List).map_err(|e| e.to_string()))
}

pub(super) fn update(state: &mut State, event: Event) -> iced::Task<Message> {
    match event {
        Event::Open => { state.research.is_open = true; return list(state); }
        Event::Close => { state.research.is_open = false; return iced::widget::operation::focus(FOCUS_EDITOR); }
        Event::Reload => return list(state),
        Event::Page(next) => {
            state.research.offset = if next { state.research.offset.saturating_add(20) } else { state.research.offset.saturating_sub(20) };
            state.research.selected = 0;
            return list(state);
        }
        Event::Step(next) => {
            let count = state.research.listing.as_ref().map_or(0, |l| l.entries.len());
            state.research.selected = if next { state.research.selected.saturating_add(1).min(count.saturating_sub(1)) }
                else { state.research.selected.saturating_sub(1) };
            state.research.message = format!("Selected investigation {} of {count}; Alt+Enter opens", state.research.selected + 1);
            return iced::widget::operation::focus(RESULT);
        }
        Event::OpenSelected => {
            let id = state.research.listing.as_ref().and_then(|l| l.entries.get(state.research.selected)).map(|s| s.pin.record.clone());
            if let Some(id) = id { return update(state, Event::Select(id)); }
        }
        Event::Select(id) => {
            if state.research.dirty { state.research.message = "save or close the proposed edit first; it has not been replaced".to_owned(); return iced::Task::none(); }
            return start(state, move |vault| {
                let id = mneme_core::RecordId::from_hex(&id).map_err(str::to_owned)?;
                vault.research_projection(id, None, 32).map(Output::Projection).map_err(|e| e.to_string())
            });
        }
        Event::New => {
            if state.research.dirty { state.research.message = "proposed edits retained; commit or discard explicitly before creating another".to_owned(); return iced::Task::none(); }
            let question = state.research.question.clone();
            return start(state, move |vault| vault.prepare_research(None, Some(&question)).map(Output::Edit).map_err(|e| e.to_string()));
        }
        Event::Edit => {
            if state.research.dirty { state.research.message = "proposed edits retained; save or close explicitly before loading another base".to_owned(); return iced::Task::none(); }
            let Some(id) = state.research.projection.as_ref().map(|p| p.pin.record.clone()) else { return iced::Task::none(); };
            return start(state, move |vault| vault.prepare_research(Some(&id), None).map(Output::Edit).map_err(|e| e.to_string()));
        }
        Event::Save => {
            let Some(mut edit) = state.research.edit.clone() else { return iced::Task::none(); };
            let text = state.research.editor.text();
            if text.len() > domain::MAX_BYTES { state.research.message = "proposed investigation exceeds 256 KiB".to_owned(); return iced::Task::none(); }
            match serde_json::from_str(&text) {
                Ok(proposal) => edit.proposal = proposal,
                Err(error) => { state.research.message = format!("invalid structured edit: {error}; your text is retained"); return iced::Task::none(); }
            }
            // Do not silently replace edit.base or its operation key after conflict.
            state.research.edit = Some(edit.clone());
            return start(state, move |vault| vault.save_research(&edit).map(Output::Saved).map_err(|e| format!("{e}; proposed edit retained; reconcile explicitly")));
        }
        Event::DiscardEdit => {
            state.research.edit = None;
            state.research.editor = iced::widget::text_editor::Content::new();
            state.research.dirty = false;
            state.research.message = "Proposed investigation edit discarded explicitly; committed history unchanged".to_owned();
        }
        Event::Reconcile => {
            let Some(edit) = state.research.edit.clone() else { return iced::Task::none(); };
            let proposed = state.research.editor.text();
            let proposal = match serde_json::from_str::<domain::Investigation>(&proposed) {
                Ok(proposal) => proposal,
                Err(error) => { state.research.message = error.to_string(); return iced::Task::none(); }
            };
            return start(state, move |vault| {
                let mut next = vault.prepare_research(Some(&edit.id), None).map_err(|e| e.to_string())?;
                proposal.preserves(&next.proposal)?;
                next.proposal = proposal;
                Ok(Output::Reconciled(next))
            });
        }
        Event::ResultQuery(query) => {
            state.research.result_query = query.clone();
            if let Some(listing) = &state.research.listing
                && let Some(index) = listing.entries.iter().position(|e| e.question.to_lowercase().contains(&query.to_lowercase())) {
                state.research.selected = index;
            }
        }
        Event::EditAction(action) => {
            let editing = matches!(&action, iced::widget::text_editor::Action::Edit(_));
            state.research.editor.perform(action);
            state.research.dirty |= editing;
        }
        Event::Question(question) => state.research.question = question,
        Event::Target(target) => state.research.target = target,
        Event::Interpretation(text) => state.research.interpretation = text,
        Event::Relation(relation) => state.research.relation = relation,
        Event::SelectPassage => { state.research.copy_after_select = false; return select(state); }
        Event::Copy => {
            if !state.research.is_open {
                state.research.copy_after_select = true;
                return select(state);
            }
            let Some((_, selection)) = selected(state) else { return iced::Task::none(); };
            return start(state, move |vault| vault.copy_passage(&selection, &selection.view, selection.view_generation).map(Output::Copied).map_err(|e| e.to_string()));
        }
        Event::Attach => {
            if state.research.dirty {
                state.research.message = "save/reconcile or explicitly discard the proposed edit before attaching; your text is retained".to_owned();
                return iced::Task::none();
            }
            let Some((_, selection)) = selected(state) else { return iced::Task::none(); };
            let Some(projection) = state.research.projection.as_ref() else { state.research.message = "select an investigation before attaching".to_owned(); return iced::Task::none(); };
            let key_bytes = match serde_json::to_vec(&(&projection.pin, &selection, &state.research.target,
                &state.research.interpretation, state.research.relation)) {
                Ok(bytes) => bytes, Err(error) => { state.research.message = error.to_string(); return iced::Task::none(); }
            };
            let operation = mneme_core::ContentDigest::of_source_bytes(&key_bytes).to_hex();
            let edit = domain::Edit { id: projection.pin.record.clone(), expected: Some(projection.pin.revision.clone()),
                base: projection.current_revision.clone(), generation: projection.generation, operation_key: format!("passage-{operation}"), proposal: projection.data.clone() };
            let target = if state.research.target.trim().is_empty() { "investigation".to_owned() } else { state.research.target.clone() };
            let interpretation = state.research.interpretation.clone();
            let relation = state.research.relation;
            return start(state, move |vault| vault.attach_passage(&edit, &selection, &selection.view, selection.view_generation,
                &target, &interpretation, relation).map(Output::Saved).map_err(|e| e.to_string()));
        }
        Event::Reopen(citation) => {
            state.research.is_open = true;
            return start(state, move |vault| vault.open_passage(&citation).map(Output::Opened).map_err(|e| e.to_string()));
        }
        Event::StepPassage(next) => {
            let Some(projection) = &state.research.projection else { return iced::Task::none(); };
            let count = projection.data.passages.len();
            state.research.selected_passage = if next { state.research.selected_passage.saturating_add(1).min(count.saturating_sub(1)) }
                else { state.research.selected_passage.saturating_sub(1) };
            state.research.message = projection.data.passages.get(state.research.selected_passage).map_or_else(|| "No saved passage".to_owned(), |p| format!("Selected passage {}: {} · {:?} on {}", state.research.selected_passage + 1, p.id, p.relation, p.target));
        }
        Event::OpenSelectedPassage => {
            if let Some(citation) = state.research.projection.as_ref().and_then(|p| p.data.passages.get(state.research.selected_passage)).map(|p| p.citation.clone()) {
                return update(state, Event::Reopen(citation));
            }
            state.research.message = "No saved passage selected".to_owned();
        }
        Event::LiveUrl(citation) => return start(state, move |vault| {
            let opened = vault.open_passage(&citation).map_err(|e| e.to_string())?;
            opened.source_url.map(Output::LiveUrlCopied).ok_or_else(|| "No recorded live URL".to_owned())
        }),
        Event::Evidence(pin) => return start(state, move |vault| vault.open_research_evidence(&pin).map(Output::Evidence).map_err(|e| e.to_string())),
        Event::FirstEvidence => {
            if let Some(pin) = next_evidence(&state.research) {
                return update(state, Event::Evidence(pin));
            }
            state.research.message = "No readable evidence within this projection's bounds".to_owned();
        }
        Event::AdrExecutable(path) => state.research.adr_executable = path,
        Event::AdrStore(path) => state.research.adr_store = path,
        Event::AdrDocument(id) => state.research.adr_document = id,
        Event::ProjectAdr => {
            if state.research.dirty { state.research.message = "save/discard the proposed edit before capturing native state".to_owned(); return iced::Task::none(); }
            let Some(id) = state.research.projection.as_ref().map(|p| p.pin.record.clone()) else { return iced::Task::none(); };
            let executable = std::path::PathBuf::from(&state.research.adr_executable);
            let store = std::path::PathBuf::from(&state.research.adr_store);
            let document = state.research.adr_document.clone();
            return start(state, move |vault| vault.project_research_adr(&id, &executable, &store, &document).map(Output::Saved).map_err(|e| e.to_string()));
        }
        Event::Return => {
            state.research.opened = None;
            state.research.evidence_opened = None;
            state.research.source = iced::widget::text_editor::Content::new();
            state.research.is_open = true;
            state.research.message = "Returned to the originating investigation and selected revision".to_owned();
            return iced::widget::operation::focus(RESULT);
        }
        Event::SourceAction(action) => {
            if !matches!(action, iced::widget::text_editor::Action::Edit(_)) { state.research.source.perform(action); }
        }
        Event::Finished(ticket, result) => {
            if ticket != state.research.ticket || !state.research.busy { return iced::Task::none(); }
            state.research.busy = false;
            return finish(state, result.as_ref());
        }
    }
    iced::Task::none()
}

fn selected(state: &mut State) -> Option<(String, domain::passage::Selection)> {
    let key = state.research.focused_slot.clone()?;
    let selection = state.research.slots.get(&key)?.clone();
    Some((key, selection))
}

fn next_evidence(panel: &Panel) -> Option<domain::RecordPin> {
    let mut evidence = panel.projection.as_ref()?.supports.iter().flat_map(|s| &s.evidence);
    let first = &evidence.next()?.pin;
    let Some(opened) = &panel.evidence_opened else { return Some(first.clone()); };
    let mut found = *first == opened.evidence;
    for candidate in evidence {
        if found { return Some(candidate.pin.clone()); }
        found = candidate.pin == opened.evidence;
    }
    Some(first.clone())
}

fn select(state: &mut State) -> iced::Task<Message> {
    let Some(controller) = state.controller.as_ref() else { return iced::Task::none(); };
    let document = controller.state();
    let source = state.editor.text();
    if document.unavailable.is_some() || document.draft.is_some() || source != document.source {
        state.research.copy_after_select = false;
        state.research.message = "selection is draft or unavailable; commit it before citing".to_owned();
        return iced::Task::none();
    }
    let selected = selection_range(state, &source);
    let (key, range) = match selected {
        Ok(value) => value,
        Err(error) => { state.research.copy_after_select = false; state.research.message = error; return iced::Task::none(); }
    };
    let generation = state.research.source_generation;
    let request = domain::Select { document: document.document.to_hex(), view: key.clone(),
        view_generation: generation, workspace_revision: document.revision.to_hex(), generation: document.generation,
        start: range.start as u64, end: range.end as u64 };
    state.research.is_open = true;
    start(state, move |vault| vault.select_passage(&request).map(|s| Output::Selected(key, s)).map_err(|e| e.to_string()))
}

fn selection_range(state: &State, source: &str) -> Result<(String, std::ops::Range<usize>), String> {
    let document = state.controller.as_ref().ok_or("no note is open")?.state().document;
    let (content, map, key) = match state.editing.writing {
        editing::Writing::Rendered => {
            let lines = state.editing.active_part.as_ref().ok_or("click a rendered part to select its exact captured source; generated positions cannot be cited")?;
            let start = source.split_inclusive('\n').take(lines.start).map(str::len).sum::<usize>();
            let shown = state.editing.part_editor.text();
            let map = domain::passage::SourceMap::part(source, start..start + shown.len(), &shown)?;
            (&state.editing.part_editor, map, format!("{}:part:{}-{}", document.to_hex(), lines.start, lines.end))
        }
        editing::Writing::Source => (&state.editor, domain::passage::SourceMap::identity(source)?, format!("{}:source", document.to_hex())),
    };
    let displayed = content.text();
    let cursor = content.cursor();
    let anchor = cursor.selection.ok_or("select a nonempty passage first")?;
    let first = position_offset(&displayed, anchor)?;
    let last = position_offset(&displayed, cursor.position)?;
    let range = first.min(last)..first.max(last);
    // Check the widget's own selection too: a coordinate conversion with a
    // different column convention must never silently quote another phrase.
    if content.selection().as_deref() != displayed.get(range.clone()) { return Err("text widget selection has no checked UTF-8 mapping".to_owned()); }
    Ok((key, map.source_range(source, range)?))
}

fn position_offset(source: &str, position: iced::widget::text_editor::Position) -> Result<usize, String> {
    if position.line > source.bytes().filter(|b| *b == b'\n').count() { return Err("line lies outside source".to_owned()); }
    let prefix = source.split_inclusive('\n').take(position.line).map(str::len).sum::<usize>();
    let line = source.get(prefix..).ok_or("line lies outside source")?.split('\n').next().ok_or("line unavailable")?;
    // The pinned Iced renderer passes cosmic-text Cursor.index directly; it
    // is a UTF-8 byte offset, not a character or a display-cell column.
    if position.column > line.len() || !line.is_char_boundary(position.column) {
        return Err("column is outside retained UTF-8 boundaries".to_owned());
    }
    Ok(prefix + position.column)
}

fn byte_position(source: &str, offset: usize) -> iced::widget::text_editor::Position {
    let before = &source[..offset];
    iced::widget::text_editor::Position { line: before.bytes().filter(|b| *b == b'\n').count(), column: before.rsplit('\n').next().map_or(0, str::len) }
}

fn finish(state: &mut State, result: &Result<Output, String>) -> iced::Task<Message> {
    match result {
        Err(error) => { state.research.copy_after_select = false; state.research.message = error.clone(); }
        Ok(Output::List(listing)) => { state.research.listing = Some(listing.clone()); state.research.message = "Investigation list loaded; Alt+Shift+Right/Left selects, Alt+Enter opens".to_owned(); }
        Ok(Output::Projection(projection)) => { state.research.projection = Some(projection.clone()); state.research.message = "Selected committed investigation; support is evaluated at the labelled current revision".to_owned(); }
        Ok(Output::Edit(edit) | Output::Reconciled(edit)) => {
            match serde_json::to_string_pretty(&edit.proposal) {
                Ok(text) => { state.research.editor = iced::widget::text_editor::Content::with_text(&text); state.research.edit = Some(edit.clone()); state.research.dirty = matches!(result, Ok(Output::Reconciled(_))); return iced::widget::operation::focus(EDITOR); }
                Err(error) => state.research.message = error.to_string(),
            }
        }
        Ok(Output::Selected(key, selection)) => {
            if selection.view_generation != state.research.source_generation { state.research.message = "selection response is stale; select again".to_owned(); return iced::Task::none(); }
            state.research.slots.insert(key.clone(), selection.clone());
            state.research.focused_slot = Some(key.clone());
            state.research.message = format!("Selected UTF-8 bytes {}..{} in {} · {}", selection.citation.start, selection.citation.end, selection.citation.source_revision, selection.citation.representation);
            if std::mem::take(&mut state.research.copy_after_select) { return update(state, Event::Copy); }
            if state.research.listing.is_none() { return list(state); }
        }
        Ok(Output::Saved(saved)) => {
            state.research.edit = None;
            state.research.dirty = false;
            state.research.message = format!("Committed investigation {} at {}; prior decisions retained", saved.id, saved.workspace_revision);
            return update(state, Event::Select(saved.id.clone()));
        }
        Ok(Output::Opened(opened)) => {
            state.research.evidence_opened = None;
            state.research.source = iced::widget::text_editor::Content::with_text(&opened.source);
            if let Ok(range) = opened.citation.range() {
                state.research.source.move_to(iced::widget::text_editor::Cursor { position: byte_position(&opened.source, range.end), selection: Some(byte_position(&opened.source, range.start)) });
            }
            state.research.opened = Some(opened.clone());
            state.research.message = "Exact retained source; highlighted passage. Alt+Left returns to investigation".to_owned();
            return iced::widget::operation::focus(PASSAGE);
        }
        Ok(Output::Evidence(evidence)) => {
            state.research.opened = None;
            state.research.source = iced::widget::text_editor::Content::with_text(&evidence.source);
            state.research.source.move_to(iced::widget::text_editor::Cursor { position: byte_position(&evidence.source, evidence.end as usize), selection: Some(byte_position(&evidence.source, evidence.start as usize)) });
            state.research.evidence_opened = Some(evidence.clone());
            return iced::widget::operation::focus(PASSAGE);
        }
        Ok(Output::Copied(text)) => {
            state.research.message = "Validated exact citation copied; source was reread under current access".to_owned();
            return iced::clipboard::write(text.clone());
        }
        Ok(Output::LiveUrlCopied(url)) => {
            state.research.message = "Live URL copied for explicit external opening; it is not the retained source".to_owned();
            return iced::clipboard::write(url.clone());
        }
    }
    iced::Task::none()
}

fn button(label: &str, event: Event) -> iced::Element<'static, Message> {
    iced::widget::button(iced::widget::text(label.to_owned()))
        .style(mneme_desktop::design::secondary_button).on_press(Message::Research(event)).into()
}

pub(super) fn pane(state: &State) -> iced::Element<'_, Message> {
    let p = &state.research;
    let mut body = iced::widget::column![
        iced::widget::row![iced::widget::text("Research · engineering decisions").size(24), button("Back to notes", Event::Close)].spacing(12),
        iced::widget::text(&p.message),
    ].spacing(10);
    if p.busy { body = body.push(iced::widget::text("Reading/committing bounded workspace state …")); }
    if let Some(evidence) = &p.evidence_opened {
        body = body.push(button("Return to decision · Alt+Left", Event::Return));
        body = body.push(iced::widget::text(format!("Exact evidence {} · source {}/{} · UTF-8 {}..{} · withdrawn {} · {}",
            evidence.evidence.record, evidence.source_pin.record, evidence.source_pin.revision, evidence.start, evidence.end, evidence.withdrawn, evidence.availability)));
        body = body.push(iced::widget::text_editor(&p.source).id(PASSAGE).style(mneme_desktop::design::editor_style).height(iced::Length::Fill).on_action(|a| Message::Research(Event::SourceAction(a))));
        return iced::widget::container(body).padding(16).into();
    }
    if let Some(opened) = &p.opened {
        body = body.push(button("Return to investigation · Alt+Left", Event::Return));
        body = body.push(iced::widget::text(format!("{} · source revision {} · bytes {}..{}\nURL: {} · captured: {}\nRetained representation only; live URL is not opened automatically.",
            opened.citation.representation, opened.citation.source_revision, opened.citation.start, opened.citation.end,
            opened.source_url.as_deref().unwrap_or("not recorded"), opened.captured.as_deref().unwrap_or("not recorded"))));
        if opened.source_url.is_some() { body = body.push(button("Copy live URL for separate external opening", Event::LiveUrl(opened.citation.clone()))); }
        body = body.push(iced::widget::text_editor(&p.source).id(PASSAGE).style(mneme_desktop::design::editor_style).height(iced::Length::Fill)
            .on_action(|a| Message::Research(Event::SourceAction(a))));
        return iced::widget::container(body).padding(16).into();
    }
    body = body.push(iced::widget::row![
        iced::widget::text_input("Investigation question", &p.question).style(mneme_desktop::design::text_input_style).on_input(|t| Message::Research(Event::Question(t))).on_submit(Message::Research(Event::New)),
        button("New investigation", Event::New), button("Reload list", Event::Reload),
    ].spacing(6));
    if let Some(listing) = &p.listing {
        body = body.push(iced::widget::text_input("Find/select in the loaded question page; Enter opens", &p.result_query).id(RESULT)
            .style(mneme_desktop::design::text_input_style)
            .on_input(|q| Message::Research(Event::ResultQuery(q))).on_submit(Message::Research(Event::OpenSelected)));
        body = body.push(iced::widget::text(format!("Revision {} · {} · generation {} · {} shown of {} · {} omitted · {} unavailable",
            listing.revision, listing.scope, listing.generation, listing.entries.len(), listing.total, listing.omitted, listing.unavailable)));
        for (index, entry) in listing.entries.iter().enumerate() {
            let label = format!("{} {}", if index == p.selected { "Selected:" } else { "Question:" }, entry.question);
            let row = iced::widget::button(iced::widget::text(label)).on_press(Message::Research(Event::Select(entry.pin.record.clone())));
            body = body.push(row);
        }
        body = body.push(iced::widget::row![button("Previous page", Event::Page(false)), button("Next page", Event::Page(true))].spacing(6));
    }
    if let Some(projection) = &p.projection { body = body.push(details(projection)); }
    if p.projection.is_some() {
        body = body.push(iced::widget::text("Read-only native Cairn authority (operator executable/store; only adr status runs)"));
        body = body.push(iced::widget::text_input("Absolute Cairn executable", &p.adr_executable).on_input(|p| Message::Research(Event::AdrExecutable(p))));
        body = body.push(iced::widget::text_input("Absolute native ADR store", &p.adr_store).on_input(|p| Message::Research(Event::AdrStore(p))));
        body = body.push(iced::widget::text_input("Native ADR document id (Enter captures status only)", &p.adr_document).on_input(|p| Message::Research(Event::AdrDocument(p))).on_submit(Message::Research(Event::ProjectAdr)));
        body = body.push(button("Capture native ADR status (never accept)", Event::ProjectAdr));
    }
    if let Some(key) = &p.focused_slot && let Some(selection) = p.slots.get(key) {
        body = body.push(iced::widget::text(format!("Passage ready: {} · source {} · bytes {}..{}", selection.view,
            selection.citation.source_revision, selection.citation.start, selection.citation.end)));
        body = body.push(iced::widget::text_input("Target item id, native work id or investigation", &p.target).on_input(|t| Message::Research(Event::Target(t))));
        body = body.push(iced::widget::text_input("Your interpretation (not a quotation or accepted claim)", &p.interpretation).on_input(|t| Message::Research(Event::Interpretation(t))));
        body = body.push(iced::widget::row![button("Context", Event::Relation(domain::Relation::Organization)), button("Supports", Event::Relation(domain::Relation::Support)), button("Challenges", Event::Relation(domain::Relation::Challenge))].spacing(6));
        body = body.push(iced::widget::text(format!("Attachment meaning: {:?}; does not promote a claim", p.relation)));
        body = body.push(iced::widget::row![button("Attach passage to research/work…", Event::Attach), button("Copy citation", Event::Copy), button("Reopen exact passage", Event::Reopen(selection.citation.clone()))].spacing(6));
    }
    if p.edit.is_some() {
        body = body.push(iced::widget::text("Structured investigation edit · local/proposed choices only. Add attempts/decisions; never rewrite prior ones. CAS conflicts preserve this proposal."));
        body = body.push(iced::widget::text_editor(&p.editor).id(EDITOR).style(mneme_desktop::design::editor_style).height(300)
            .on_action(|a| Message::Research(Event::EditAction(a))));
        body = body.push(button("Commit structured investigation", Event::Save));
        body = body.push(iced::widget::row![button("Review/rebase proposal onto current revision", Event::Reconcile), button("Discard proposed edit", Event::DiscardEdit)].spacing(6));
    }
    iced::widget::scrollable(iced::widget::container(body).padding(16)).into()
}

fn details(p: &domain::Projection) -> iced::Element<'_, Message> {
    let mut body = iced::widget::column![iced::widget::text(&p.data.question).size(22),
        iced::widget::text(format!("Investigation {} / {} · selected workspace {} · current support {} · scope {} · generation {}\n{} · limit {} · {} omitted",
            p.pin.record, p.pin.revision, p.revision, p.current_revision, p.scope, p.generation, p.coverage, p.limit, p.omitted)),
        iced::widget::text(format!("Current interpretation (not evidence): {}", p.data.interpretation)),
        button("Edit investigation…", Event::Edit),
    ].spacing(8);
    for a in &p.data.alternatives { body = body.push(iced::widget::text(format!("Alternative {} · {:?}: {}\n{}\nReason: {}", a.id, a.status, a.title, a.approach, a.reason))); }
    for a in &p.data.assumptions { body = body.push(iced::widget::text(format!("Assumption {}: {} · claim {}/{}", a.id, a.statement, a.claim.record, a.claim.revision))); }
    for a in &p.data.attempts { body = body.push(iced::widget::text(format!("Attempt {} on {} · {:?}\nSetup: {}\nObserved: {}\nExact sources: {:?}\nArtifacts: {:?}\nUnavailable: {:?}", a.id, a.alternative, a.outcome, a.setup, a.observation, a.sources, a.artifacts, a.unavailable))); }
    for d in &p.data.decisions { body = body.push(iced::widget::text(format!("Decision {} · {:?} by {} · option {}\nRationale: {}\nScope: {} · authority/policy: {}\nSupersedes: {:?} · subsequent work: {:?}", d.id, d.kind, d.maker, d.option, d.rationale, d.effective_scope, d.authority_policy, d.supersedes, d.subsequent_work))); }
    for impact in &p.impacts { body = body.push(iced::widget::text(format!("Impact {}: {} · unresolved {}\n{}\nSurviving eligible claims: {:?}", impact.decision,
        if impact.reconsider { "NEEDS RECONSIDERATION (not false)" } else { "no change observed within coverage" }, impact.unresolved, impact.reasons.join("\n"), impact.surviving_claims))); }
    for support in &p.supports {
        body = body.push(iced::widget::text(format!("Claim {}: {} · eligible {} · {} independent ancestry roots · shared ancestry {} · truncated {}\nDerivations: {:?}", support.expected.record,
            support.lifecycle, support.eligible, support.independent_supports, support.shared_ancestry, support.truncated, support.alternatives)));
        for e in &support.evidence {
            body = body.push(iced::widget::text(format!("{} evidence {} · source {}/{} · bytes {:?}..={:?} · {} · withdrawn {} · eligible {}\n{}", e.relation, e.pin.record, e.source.record, e.source.revision, e.start, e.end_inclusive, e.availability, e.withdrawn, e.eligible, e.excerpt.as_deref().unwrap_or("excerpt unavailable"))));
            body = body.push(button("Inspect exact evidence · Alt+Shift+Enter opens first", Event::Evidence(e.pin.clone())));
        }
    }
    for attachment in &p.data.passages { body = body.push(button(&format!("Open {} · {:?} on {}", attachment.id, attachment.relation, attachment.target), Event::Reopen(attachment.citation.clone()))); }
    for adr in &p.data.adrs { body = body.push(iced::widget::text(format!("Read-only Cairn ADR {} · owner-reported {} · conflict {}\nState {} · content {}\nOwner lifecycle/lineage: {}\nCaptured receipt, not a new Mneme acceptance; refresh in Cairn for current authority", adr.document_id, adr.lifecycle, adr.conflicted, adr.state_identity, adr.content_identity, adr.owner_state))); body = body.push(button("Inspect exact native receipt", Event::Reopen(adr.receipt.clone()))); }
    for work in &p.data.work { body = body.push(iced::widget::text(format!("Native {:?} {} @ {} · cue only: {} · exact source {:?}", work.owner, work.identity, work.version, work.cue, work.source))); }
    for work in &p.work {
        body = body.push(iced::widget::text(format!("Owner report for {} @ {} (captured; not a current authority attestation):\n{}",
            work.identity, work.version, work.text.as_deref().unwrap_or_else(|| work.unavailable.as_deref().unwrap_or("unavailable")))));
    }
    for link in &p.data.links { body = body.push(iced::widget::text(format!("{:?}: {} -> {} · evidence {:?}", link.relation, link.from, link.to, link.evidence))); }
    for question in &p.data.unresolved { body = body.push(iced::widget::text(format!("Unresolved: {question}"))); }
    body.into()
}

pub(super) fn toolbar() -> iced::Element<'static, Message> {
    iced::widget::row![button("Research · Alt+8", Event::Open), button("Cite selected passage…", Event::SelectPassage), button("Copy citation", Event::Copy)].spacing(6).into()
}

/// Buttons in the pinned Iced release are not focusable. Every action is also
/// offered by the keyboard-operated palette and uses the identical Event path.
pub(super) fn palette(state: &State) -> Vec<navigation::Command> {
    if !state.research.is_open { return Vec::new(); }
    let mut commands = vec![
        navigation::Command { label: "Research: new investigation", message: Message::Research(Event::New) },
        navigation::Command { label: "Research: edit investigation", message: Message::Research(Event::Edit) },
        navigation::Command { label: "Research: commit proposed edit", message: Message::Research(Event::Save) },
        navigation::Command { label: "Research: explicitly reconcile proposed edit", message: Message::Research(Event::Reconcile) },
        navigation::Command { label: "Research: discard proposed edit", message: Message::Research(Event::DiscardEdit) },
        navigation::Command { label: "Research: attach selected passage now", message: Message::Research(Event::Attach) },
        navigation::Command { label: "Research: passage is context (not evidence)", message: Message::Research(Event::Relation(domain::Relation::Organization)) },
        navigation::Command { label: "Research: passage supports interpretation", message: Message::Research(Event::Relation(domain::Relation::Support)) },
        navigation::Command { label: "Research: passage challenges interpretation", message: Message::Research(Event::Relation(domain::Relation::Challenge)) },
        navigation::Command { label: "Research: next question page", message: Message::Research(Event::Page(true)) },
        navigation::Command { label: "Research: previous question page", message: Message::Research(Event::Page(false)) },
        navigation::Command { label: "Research: next saved passage", message: Message::Research(Event::StepPassage(true)) },
        navigation::Command { label: "Research: previous saved passage", message: Message::Research(Event::StepPassage(false)) },
        navigation::Command { label: "Research: reopen selected saved passage", message: Message::Research(Event::OpenSelectedPassage) },
        navigation::Command { label: "Research: inspect next exact evidence", message: Message::Research(Event::FirstEvidence) },
        navigation::Command { label: "Research: capture native Cairn status (never accept)", message: Message::Research(Event::ProjectAdr) },
        navigation::Command { label: "Research: return from evidence", message: Message::Research(Event::Return) },
        navigation::Command { label: "Research: back to notes", message: Message::Research(Event::Close) },
    ];
    if let Some(opened) = &state.research.opened && opened.source_url.is_some() {
        commands.push(navigation::Command { label: "Research: copy live URL for external opening", message: Message::Research(Event::LiveUrl(opened.citation.clone())) });
    }
    commands
}

pub(super) fn intercept(state: &mut State, message: &Message) -> Option<iced::Task<Message>> {
    if !state.research.is_open { return None; }
    match message {
        Message::FocusNext(true) => Some(iced::widget::operation::focus_next()),
        Message::FocusNext(false) => Some(iced::widget::operation::focus_previous()),
        Message::Refresh => Some(update(state, Event::Reload)),
        Message::ReturnToResult | Message::Escape if state.research.opened.is_some() || state.research.evidence_opened.is_some() => Some(update(state, Event::Return)),
        Message::InspectSelectedResult => Some(update(state, Event::OpenSelected)),
        Message::Save if state.research.edit.is_some() => Some(update(state, Event::Save)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reconciled_proposal_cannot_be_discarded_by_an_attachment() -> Result<(), String> {
        let mut state = super::State::default();
        let edit = mneme_desktop::model::research::Edit {
            id: "01010101010101010101010101010101".to_owned(), base: "synthetic-base-not-submitted".to_owned(), generation: 0,
            expected: None, operation_key: "retained-user-intent".to_owned(),
            proposal: mneme_desktop::model::research::Investigation::new("Preserve my reconciled proposal".to_owned()),
        };
        let _focus = super::finish(&mut state, &Ok(super::Output::Reconciled(edit)));
        let proposed = state.research.editor.text();
        let _not_dispatched = super::update(&mut state, super::Event::Attach);
        if !state.research.dirty || state.research.editor.text() != proposed
            || !state.research.message.contains("your text is retained")
            || state.research.edit.as_ref().map(|e| e.operation_key.as_str()) != Some("retained-user-intent") {
            return Err("attachment discarded or submitted an unsaved reconciled proposal".to_owned());
        }
        Ok(())
    }

    #[test]
    fn unicode_byte_cursors_select_the_exact_repeated_passage() -> Result<(), String> {
        let source = "# Capture\n\né é repeated · é é repeated\n```rust\nlet s = \"é\";\n```\n";
        let quote = "é é repeated";
        let start = source.match_indices(quote).nth(1).ok_or("fixture quotation absent")?.0;
        let mut content = iced::widget::text_editor::Content::with_text(source);
        let anchor = super::byte_position(source, start);
        let position = super::byte_position(source, start + quote.len());
        content.move_to(iced::widget::text_editor::Cursor { position, selection: Some(anchor) });
        if content.selection().as_deref() != Some(quote)
            || super::position_offset(source, anchor)? != start
            || super::position_offset(source, position)? != start + quote.len() {
            return Err("native cursor conversion selected another Unicode passage".to_owned());
        }
        if super::position_offset(source, iced::widget::text_editor::Position { line: anchor.line, column: anchor.column + 1 }).is_ok()
            || super::position_offset(source, iced::widget::text_editor::Position { line: 100, column: 0 }).is_ok() {
            return Err("invalid UTF-8 or line position was guessed".to_owned());
        }
        Ok(())
    }
}
