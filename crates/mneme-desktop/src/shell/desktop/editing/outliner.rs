//! Block links and outliner editing of the open note's Markdown lists.
//!
//! Every change comes from `mneme_notes::editing::outline::lists` or
//! `mneme_notes::linking::blocks` and is applied to the source editor as one
//! undoable edit. Which list items are collapsed is a view setting kept in
//! the vault's settings, never in the note; Logseq's `collapsed:: true` is
//! read, and a toggle records the difference from it. Zoom lasts while the
//! note stays open.

use super::*;

/// The vault settings section that keeps collapsed list items.
const OUTLINE_SECTION: &str = "outline";
/// Item keys the vault settings keep across all notes at most.
const TOGGLED_LIMIT: usize = 10_000;
/// Random block ids tried before giving up on an unused one.
const FRESH_ID_ATTEMPTS: u64 = 16;
/// Characters of a new block id.
const FRESH_ID_LENGTH: usize = 6;
/// Characters of an item's text a breadcrumb shows at most.
const CRUMB_LENGTH: usize = 40;

/// One outliner or block-link command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::shell::desktop) enum Command {
    /// Indent, outdent or move the item holding the caret, saying why when it
    /// cannot move.
    Shift(mneme_notes::editing::outline::lists::Shift),
    /// Tab or Shift+Tab in the editor: the same, ignored off a list item.
    Key(mneme_notes::editing::outline::lists::Shift),
    /// Collapse or expand the item whose marker is on this source line.
    Toggle(usize),
    /// Collapse (`true`) or expand the item holding the caret.
    Fold(bool),
    /// Show only the item on this source line and its children; `None` shows
    /// the whole note.
    Zoom(Option<usize>),
    /// Zoom into the item holding the caret.
    ZoomIn,
    /// Show the zoomed item's parent, or the whole note.
    ZoomOut,
    /// Copy a link to the block holding the caret, naming the block first when
    /// it has no id.
    CopyLink,
}

/// Apply one outliner or block-link command.
pub(in crate::shell::desktop) fn update(
    state: &mut State,
    command: Command,
) -> iced::Task<Message> {
    match command {
        Command::Shift(change) => shift(state, change, true),
        Command::Key(change) => shift(state, change, false),
        Command::Toggle(line) => toggle(state, line),
        Command::Fold(is_collapsed) => fold(state, is_collapsed),
        Command::Zoom(line) => {
            state.editing.zoom = line;
            iced::Task::none()
        }
        Command::ZoomIn => zoom_in(state),
        Command::ZoomOut => zoom_out(state),
        Command::CopyLink => copy_link(state),
    }
}

/// The open note's identity, when a note is open.
fn open_document(state: &State) -> Option<mneme_core::RecordId> {
    state
        .controller
        .as_ref()
        .map(|controller| controller.state().document)
}

/// The list item holding the caret, in a Markdown note.
fn caret_item(state: &State) -> Option<mneme_notes::editing::outline::lists::Item> {
    if open_note_format(state) != mneme_notes::Format::Markdown {
        return None;
    }
    let line = state.editor.cursor().position.line;
    mneme_notes::editing::outline::lists::item_at(&state.editor.text(), line)
}

fn shift(
    state: &mut State,
    change: mneme_notes::editing::outline::lists::Shift,
    is_reported: bool,
) -> iced::Task<Message> {
    if !has_editable_note(state) {
        return iced::Task::none();
    }
    let Some(item) = caret_item(state) else {
        if is_reported {
            state.message = "the caret is not in a Markdown list item".to_owned();
        }
        return iced::Task::none();
    };
    let source = state.editor.text();
    let position = state.editor.cursor().position;
    let Some(shifted) = mneme_notes::editing::outline::lists::shift(
        &source,
        position.line,
        position.column,
        change,
    ) else {
        if is_reported {
            state.message = match change {
                mneme_notes::editing::outline::lists::Shift::Indent => {
                    "the item has no sibling above it to go under"
                }
                mneme_notes::editing::outline::lists::Shift::Outdent => {
                    "the item is already at the top of its list"
                }
                mneme_notes::editing::outline::lists::Shift::Up => {
                    "the item is already the first of its siblings"
                }
                mneme_notes::editing::outline::lists::Shift::Down => {
                    "the item is already the last of its siblings"
                }
            }
            .to_owned();
        }
        return iced::Task::none();
    };
    // A zoomed item that moves keeps its zoom.
    if state.editing.zoom == Some(item.line) {
        let offset = position.line.saturating_sub(item.line);
        state.editing.zoom = Some(shifted.line.saturating_sub(offset));
    }
    replace_source(
        state,
        &shifted.source,
        mneme_notes::editing::Caret {
            line: shifted.line,
            column: shifted.column,
        },
    )
}

/// Whether the item whose marker is on source line `line` shows collapsed:
/// Logseq's `collapsed:: true` turned over by this vault's toggles.
pub(in crate::shell::desktop) fn is_collapsed(state: &State, line: usize) -> bool {
    let Some(key) = item_key(state, line) else {
        return false;
    };
    let is_toggled = open_document(state)
        .and_then(|document| state.editing.toggled.get(&document))
        .is_some_and(|keys| keys.contains(&key));
    is_marked_collapsed(state, line) != is_toggled
}

/// The item text on source line `line`, which keys its collapsed state.
fn item_key(state: &State, line: usize) -> Option<String> {
    let text = state.editor.line(line)?;
    mneme_notes::editing::outline::lists::item_text(&text.text)
}

/// Whether the property lines right under line `line` hold Logseq's
/// `collapsed:: true`.
fn is_marked_collapsed(state: &State, line: usize) -> bool {
    (line.saturating_add(1)..line.saturating_add(4))
        .map_while(|next| {
            state
                .editor
                .line(next)
                .map(|text| text.text.trim().to_owned())
        })
        .take_while(|text| text.contains(":: "))
        .any(|text| text == "collapsed:: true")
}

fn toggle(state: &mut State, line: usize) -> iced::Task<Message> {
    let (Some(document), Some(key)) = (open_document(state), item_key(state, line)) else {
        return iced::Task::none();
    };
    let keys = state.editing.toggled.entry(document).or_default();
    if !keys.remove(&key) {
        keys.insert(key);
    }
    remember(state);
    iced::Task::none()
}

fn fold(state: &mut State, is_collapsed_wanted: bool) -> iced::Task<Message> {
    let Some(item) = caret_item(state) else {
        state.message = "the caret is not in a Markdown list item".to_owned();
        return iced::Task::none();
    };
    if item.lines.len() < 2 {
        state.message = "the item has no children to collapse".to_owned();
        return iced::Task::none();
    }
    if is_collapsed(state, item.line) == is_collapsed_wanted {
        return iced::Task::none();
    }
    toggle(state, item.line)
}

fn zoom_in(state: &mut State) -> iced::Task<Message> {
    match caret_item(state) {
        Some(item) => state.editing.zoom = Some(item.line),
        None => state.message = "the caret is not in a Markdown list item".to_owned(),
    }
    iced::Task::none()
}

fn zoom_out(state: &mut State) -> iced::Task<Message> {
    let Some(line) = state.editing.zoom else {
        return iced::Task::none();
    };
    let parent = mneme_notes::editing::outline::lists::ancestors(&state.editor.text(), line)
        .last()
        .copied();
    state.editing.zoom = parent;
    iced::Task::none()
}

/// Keep the toggled items in the vault's settings.
fn remember(state: &mut State) {
    let toggled: std::collections::BTreeMap<String, Vec<String>> = state
        .editing
        .toggled
        .iter()
        .filter(|(_, keys)| !keys.is_empty())
        .map(|(document, keys)| (document.to_hex(), keys.iter().cloned().collect()))
        .collect();
    let saved = mneme_desktop::notes::prefs::Outline { toggled };
    if let Some(Err(error)) = state
        .prefs
        .as_mut()
        .map(|store| store.put(OUTLINE_SECTION, &saved))
    {
        state.message = format!("collapsed items not saved: {error}");
    }
}

/// Load this vault's collapsed items, bounded.
pub(in crate::shell::desktop) fn recall(state: &mut State) {
    let saved = state
        .prefs
        .as_ref()
        .and_then(|store| store.section::<mneme_desktop::notes::prefs::Outline>(OUTLINE_SECTION))
        .unwrap_or_default();
    let mut remaining = TOGGLED_LIMIT;
    state.editing.toggled = saved
        .toggled
        .into_iter()
        .filter_map(|(document, keys)| {
            let document = mneme_core::RecordId::from_hex(&document).ok()?;
            let kept: std::collections::BTreeSet<String> =
                keys.into_iter().take(remaining).collect();
            remaining = remaining.saturating_sub(kept.len());
            Some((document, kept))
        })
        .collect();
}

/// The name a copied link gives the open note: its title, or its path
/// without the extension when another note shares the title.
fn link_name(state: &State) -> Option<String> {
    let document = state.controller.as_ref()?.state();
    let is_unique = state.index.as_ref().is_none_or(|index| {
        index.resolve(&document.title)
            == mneme_notes::linking::Resolution::Resolved(document.document)
    });
    Some(if is_unique {
        document.title.clone()
    } else {
        document
            .path
            .rsplit_once('.')
            .map_or_else(|| document.path.clone(), |(stem, _)| stem.to_owned())
    })
}

/// An id no block of `source` uses: random hexadecimal digits.
fn fresh_id(
    source: &str,
    markers: &mneme_notes::linking::blocks::Markers,
    line: usize,
) -> Option<String> {
    (0..FRESH_ID_ATTEMPTS)
        .map(|attempt| {
            let mut hasher = std::hash::BuildHasher::build_hasher(
                &std::collections::hash_map::RandomState::new(),
            );
            std::hash::Hash::hash(&(source.len(), line, attempt), &mut hasher);
            let value = std::hash::Hasher::finish(&hasher);
            format!("{value:016x}")
                .chars()
                .take(FRESH_ID_LENGTH)
                .collect::<String>()
        })
        .find(|id| markers.find(id).is_none())
}

fn copy_link(state: &mut State) -> iced::Task<Message> {
    if !has_editable_note(state) {
        return iced::Task::none();
    }
    let source = state.editor.text();
    let format = open_note_format(state);
    let position = state.editor.cursor().position;
    let markers = mneme_notes::linking::blocks::markers(&source, format);
    let named = fresh_id(&source, &markers, position.line).and_then(|fresh| {
        mneme_notes::linking::blocks::name(&source, format, position.line, &fresh)
    });
    let (Some(named), Some(name)) = (named, link_name(state)) else {
        state.message = "the caret is not in a block a link can name".to_owned();
        return iced::Task::none();
    };
    let link = format!("[[{name}#^{}]]", named.id);
    let edit = match named.source {
        Some(rebuilt) => {
            let is_moved = named
                .inserted_line
                .is_some_and(|inserted| inserted <= position.line);
            let caret = mneme_notes::editing::Caret {
                line: position.line.saturating_add(usize::from(is_moved)),
                column: position.column,
            };
            replace_source(state, &rebuilt, caret)
        }
        None => iced::Task::none(),
    };
    state.message = format!("copied {link}");
    iced::Task::batch([edit, iced::clipboard::write(link)])
}

/// The open note's list with a fold toggle on every item that has children
/// and a bullet that zooms into the item. Items deeper than a collapsed one
/// are hidden; `base` is the depth drawn at the left edge.
pub(in crate::shell::desktop) fn list<'a>(
    state: &'a State,
    kind: mneme_desktop::preview::ListKind,
    items: &'a [mneme_desktop::preview::ListItem],
    base: usize,
) -> iced::Element<'a, Message> {
    let mut column = iced::widget::column![].spacing(mneme_desktop::design::SPACE_XS);
    let mut hidden_below: Option<usize> = None;
    for (index, item) in items.iter().enumerate() {
        if hidden_below.is_some_and(|depth| item.depth > depth) {
            continue;
        }
        hidden_below = None;
        let has_children = items
            .get(index.saturating_add(1))
            .is_some_and(|next| next.depth > item.depth);
        let is_folded = has_children && is_collapsed(state, item.line);
        if is_folded {
            hidden_below = Some(item.depth);
        }
        let toggle: iced::Element<'a, Message> = if has_children {
            iced::widget::button(
                iced::widget::text(if is_folded { "▸" } else { "▾" })
                    .size(mneme_desktop::design::TEXT_SM),
            )
            .padding([0, 2])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::Editor(EditorMessage::Outline(Command::Toggle(
                item.line,
            ))))
            .into()
        } else {
            iced::widget::space()
                .width(iced::Length::Fixed(14.0))
                .into()
        };
        let indent = item.depth.saturating_sub(base) as f32 * 18.0;
        // A click on the item's text puts the caret at the end of its line.
        column = column.push(
            iced::widget::mouse_area(
                iced::widget::row![
                    iced::widget::space().width(iced::Length::Fixed(indent)),
                    toggle,
                    zooming_marker(kind, index, item),
                    mneme_desktop::preview::view::render_spans(&item.spans),
                ]
                .spacing(mneme_desktop::design::SPACE_XS + 2.0)
                .align_y(iced::Alignment::Center),
            )
            .on_press(Message::Editor(EditorMessage::EditLine(item.line)))
            .interaction(iced::mouse::Interaction::Text),
        );
    }
    column.into()
}

/// An item's marker: its checklist box, or a bullet or number that zooms
/// into the item.
fn zooming_marker<'a>(
    kind: mneme_desktop::preview::ListKind,
    index: usize,
    item: &mneme_desktop::preview::ListItem,
) -> iced::Element<'a, Message> {
    if item.task.is_some() {
        return mneme_desktop::preview::view::list_marker(kind, index, item);
    }
    iced::widget::button(mneme_desktop::preview::view::list_marker(kind, index, item))
        .padding(0)
        .style(mneme_desktop::design::ghost_button)
        .on_press(Message::Editor(EditorMessage::Outline(Command::Zoom(
            Some(item.line),
        ))))
        .into()
}

/// The zoomed view: a trail of the item's ancestors and the item with its
/// children, or `None` when the zoom no longer names an item of the note.
pub(in crate::shell::desktop) fn zoomed(
    state: &State,
    line: usize,
) -> Option<iced::Element<'_, Message>> {
    let source = state.preview_source.as_str();
    let item = mneme_notes::editing::outline::lists::item_at(source, line)
        .filter(|item| item.line == line)?;
    let (kind, items) = state
        .preview_parts
        .iter()
        .filter(|part| part.lines.contains(&line))
        .filter_map(|part| state.preview.get(part.blocks.clone()))
        .flatten()
        .find_map(|block| {
            if let mneme_desktop::preview::Block::List { kind, items } = block
                && items.iter().any(|candidate| candidate.line == line)
            {
                Some((*kind, items.as_slice()))
            } else {
                None
            }
        })?;
    let start = items.iter().position(|candidate| candidate.line == line)?;
    let end = items
        .iter()
        .enumerate()
        .skip(start.saturating_add(1))
        .find(|(_, candidate)| !item.lines.contains(&candidate.line))
        .map_or(items.len(), |(position, _)| position);
    let shown = items.get(start..end)?;
    let base = shown.first().map_or(0, |first| first.depth);
    Some(
        iced::widget::column![
            breadcrumb(state, source, line),
            list(state, kind, shown, base)
        ]
        .spacing(mneme_desktop::design::SPACE_SM)
        .into(),
    )
}

/// "Whole note › ancestor › … › item", each ancestor zooming to itself.
pub(in crate::shell::desktop) fn breadcrumb<'a>(
    state: &'a State,
    source: &str,
    line: usize,
) -> iced::Element<'a, Message> {
    let crumb = |line: usize| -> String {
        let text = item_key(state, line).unwrap_or_default();
        let mut shown: String = text.chars().take(CRUMB_LENGTH).collect();
        if text.chars().count() > CRUMB_LENGTH {
            shown.push('…');
        }
        shown
    };
    let link = |label: String, target: Option<usize>| -> iced::Element<'a, Message> {
        iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_SM))
            .padding([2, 6])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::Editor(EditorMessage::Outline(Command::Zoom(
                target,
            ))))
            .into()
    };
    let separator = || -> iced::Element<'a, Message> {
        iced::widget::text("›")
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::faint_text)
            .into()
    };
    let mut trail = iced::widget::row![link("Whole note".to_owned(), None)]
        .spacing(mneme_desktop::design::SPACE_XS)
        .align_y(iced::Alignment::Center);
    for ancestor in mneme_notes::editing::outline::lists::ancestors(source, line) {
        trail = trail
            .push(separator())
            .push(link(crumb(ancestor), Some(ancestor)));
    }
    trail
        .push(separator())
        .push(
            iced::widget::text(crumb(line))
                .size(mneme_desktop::design::TEXT_SM)
                .font(views::bold_font()),
        )
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A workspace with one Markdown note per `(title, source)`, the first
    /// open, and settings kept under `settings` when given.
    fn noted(
        notes: &[(&str, &str)],
        settings: Option<&std::path::Path>,
    ) -> (tempfile::TempDir, State, Vec<mneme_core::RecordId>) {
        let (temp, vault, scope) = noted_vault();
        let documents = noted_documents(&vault, notes);
        let state = noted_state(temp.path(), scope, documents.first().copied(), settings);
        (temp, state, documents)
    }

    /// The empty workspace and vault every outline test opens.
    fn noted_vault() -> (
        tempfile::TempDir,
        mneme_desktop::notes::Vault,
        mneme_core::ScopeId,
    ) {
        let temp = tempfile::tempdir().expect("temp");
        mneme_store::Workspace::create(
            temp.path(),
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .expect("workspace");
        let scope = parse_scope("project:cedar").expect("scope");
        let vault = mneme_desktop::notes::Vault::open(temp.path(), "ui-test", scope.clone());
        (temp, vault, scope)
    }

    /// One note per `(title, source)`, at the slug of its title.
    fn noted_documents(
        vault: &mneme_desktop::notes::Vault,
        notes: &[(&str, &str)],
    ) -> Vec<mneme_core::RecordId> {
        notes
            .iter()
            .map(|(title, source)| {
                let path = format!("{}.md", mneme_notes::linking::slug(title));
                vault
                    .create_note_at_path(
                        &path,
                        mneme_desktop::notes::creation::AuthoredNote {
                            title,
                            format: mneme_notes::Format::Markdown,
                            source,
                        },
                    )
                    .expect("note")
            })
            .collect()
    }

    /// The state a test starts from, with `document` open.
    fn noted_state(
        temp: &std::path::Path,
        scope: mneme_core::ScopeId,
        document: Option<mneme_core::RecordId>,
        settings: Option<&std::path::Path>,
    ) -> State {
        State::new(Config {
            workspace: temp.to_path_buf(),
            scope,
            document,
            is_folder: false,
            settings: settings.map(std::path::Path::to_path_buf),
        })
    }

    fn caret_to(state: &mut State, line: usize, column: usize) {
        state.editor.move_to(iced::widget::text_editor::Cursor {
            position: iced::widget::text_editor::Position { line, column },
            selection: None,
        });
    }

    fn send(state: &mut State, message: Message) {
        let _ = crate::shell::desktop::update(state, message);
    }

    fn outline(state: &mut State, command: Command) {
        send(state, Message::Editor(EditorMessage::Outline(command)));
    }

    fn caret_line(state: &State) -> usize {
        state.editor.cursor().position.line
    }

    #[test]
    fn copying_a_block_link_names_the_block_once_as_one_undo_step() {
        let source = "# Plan\n\nBeans need sun.\nWater daily.\n\n- Beds\n  - Tomatoes ^tom\n";
        let (_temp, mut state, _) = noted(&[("Plan", source)], None);
        caret_to(&mut state, 2, 3);
        outline(&mut state, Command::CopyLink);
        let named = state.editor.text();
        let id = named
            .lines()
            .nth(3)
            .and_then(|line| line.strip_prefix("Water daily. ^"))
            .expect("a marker at the paragraph's end")
            .to_owned();
        assert_eq!(id.len(), FRESH_ID_LENGTH);
        assert!(mneme_notes::linking::blocks::is_id(&id));
        assert_eq!(state.message, format!("copied [[Plan#^{id}]]"));
        outline(&mut state, Command::CopyLink);
        assert_eq!(state.editor.text(), named, "an id is written only once");
        assert_eq!(state.message, format!("copied [[Plan#^{id}]]"));
        send(&mut state, Message::Editor(EditorMessage::Undo));
        assert_eq!(state.editor.text(), source, "naming was one undo step");
        caret_to(&mut state, 6, 4);
        outline(&mut state, Command::CopyLink);
        assert_eq!(state.message, "copied [[Plan#^tom]]");
        assert_eq!(state.editor.text(), source);
        caret_to(&mut state, 1, 0);
        outline(&mut state, Command::CopyLink);
        assert_eq!(state.message, "the caret is not in a block a link can name");
    }

    #[test]
    fn tab_indents_and_moves_carry_children_as_one_undo_step_each() {
        let source = "- Beds\n  - Tomatoes\n    - Stake\n  - Beans\n- Paths\n";
        let (_temp, mut state, _) = noted(&[("Plan", source)], None);
        caret_to(&mut state, 3, 4);
        outline(
            &mut state,
            Command::Key(mneme_notes::editing::outline::lists::Shift::Indent),
        );
        assert_eq!(
            state.editor.text(),
            "- Beds\n  - Tomatoes\n    - Stake\n    - Beans\n- Paths\n"
        );
        assert_eq!(state.editor.cursor().position.column, 6);
        send(&mut state, Message::Editor(EditorMessage::Undo));
        assert_eq!(state.editor.text(), source);
        caret_to(&mut state, 1, 4);
        outline(
            &mut state,
            Command::Shift(mneme_notes::editing::outline::lists::Shift::Down),
        );
        assert_eq!(
            state.editor.text(),
            "- Beds\n  - Beans\n  - Tomatoes\n    - Stake\n- Paths\n"
        );
        assert_eq!(caret_line(&state), 2, "the caret moves with the item");
        state.message.clear();
        caret_to(&mut state, 0, 0);
        outline(
            &mut state,
            Command::Key(mneme_notes::editing::outline::lists::Shift::Outdent),
        );
        assert!(
            state.message.is_empty(),
            "Tab off a movable item stays quiet"
        );
        outline(
            &mut state,
            Command::Shift(mneme_notes::editing::outline::lists::Shift::Outdent),
        );
        assert_eq!(state.message, "the item is already at the top of its list");
    }

    #[test]
    fn collapsed_items_are_kept_per_vault_and_never_written_to_the_note() {
        let settings = tempfile::tempdir().expect("settings");
        let source = "- Beds\n  - Tomatoes\n- Paths\n  collapsed:: true\n  - Gravel\n";
        let (temp, mut state, documents) = noted(&[("Plan", source)], Some(settings.path()));
        assert!(!is_collapsed(&state, 0));
        assert!(is_collapsed(&state, 2), "Logseq's collapsed:: true is read");
        outline(&mut state, Command::Toggle(0));
        caret_to(&mut state, 2, 0);
        outline(&mut state, Command::Fold(false));
        assert!(is_collapsed(&state, 0));
        assert!(!is_collapsed(&state, 2));
        assert_eq!(state.editor.text(), source);
        let reopened = State::new(Config {
            workspace: temp.path().to_path_buf(),
            scope: parse_scope("project:cedar").expect("scope"),
            document: documents.first().copied(),
            is_folder: false,
            settings: Some(settings.path().to_path_buf()),
        });
        assert!(is_collapsed(&reopened, 0), "kept in the vault's settings");
        assert!(!is_collapsed(&reopened, 2));
    }

    #[test]
    fn zoom_follows_the_caret_item_and_steps_out_through_its_parents() {
        let source = "- Beds\n  - Tomatoes\n    - Stake\n- Paths\n";
        let (_temp, mut state, _) = noted(&[("Plan", source)], None);
        caret_to(&mut state, 2, 4);
        outline(&mut state, Command::ZoomIn);
        assert_eq!(state.editing.zoom, Some(2));
        outline(&mut state, Command::ZoomOut);
        assert_eq!(state.editing.zoom, Some(1));
        outline(&mut state, Command::ZoomOut);
        assert_eq!(state.editing.zoom, Some(0));
        outline(&mut state, Command::ZoomOut);
        assert_eq!(state.editing.zoom, None);
        outline(&mut state, Command::Zoom(Some(1)));
        caret_to(&mut state, 1, 4);
        outline(
            &mut state,
            Command::Shift(mneme_notes::editing::outline::lists::Shift::Outdent),
        );
        assert_eq!(
            state.editing.zoom,
            Some(1),
            "the zoomed item keeps its zoom"
        );
    }

    #[test]
    fn block_links_open_their_note_at_the_block_and_uuids_show_its_text() {
        let garden = "# Garden\n\nIntro.\n\nBeans need sun. ^beans\n\n- Beds\n  id:: 64f1c2aa\n";
        let journal = "See [[Garden#^beans]] and ((64f1c2aa)).\n\n[[Garden#^gone]] ((nobody))\n";
        let (_temp, mut state, documents) =
            noted(&[("Journal", journal), ("Garden", garden)], None);
        let (journal_id, garden_id) = (documents[0], documents[1]);
        let labels: Vec<String> = state
            .preview
            .iter()
            .filter_map(|block| {
                if let mneme_desktop::preview::Block::Paragraph(spans) = block {
                    Some(spans)
                } else {
                    None
                }
            })
            .flatten()
            .filter_map(|span| {
                if let mneme_desktop::preview::Span::Link { label, .. } = span {
                    Some(label.clone())
                } else {
                    None
                }
            })
            .collect();
        assert!(labels.contains(&"Beds".to_owned()), "{labels:?}");
        let broken: Vec<String> = state
            .links
            .as_ref()
            .expect("links")
            .blocks
            .iter()
            .filter_map(|checked| checked.found.problem(&checked.reference))
            .collect();
        assert_eq!(
            broken,
            vec!["no block ^gone in that note", "no note holds ^nobody"]
        );
        send(&mut state, Message::OpenLink("Garden#^beans".to_owned()));
        assert_eq!(open_document(&state), Some(garden_id));
        assert_eq!(caret_line(&state), 4);
        send(&mut state, Message::OpenNote(journal_id));
        send(&mut state, Message::OpenLink("((64f1c2aa))".to_owned()));
        assert_eq!(open_document(&state), Some(garden_id));
        assert_eq!(caret_line(&state), 6);
        send(&mut state, Message::OpenLink("((nobody))".to_owned()));
        assert_eq!(state.message, "no note holds ^nobody");
    }
}
