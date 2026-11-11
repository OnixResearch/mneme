//! Mneme native workspace shell.
//!
//! The application owns drafts and presentation. Canonical source and entity
//! state remain in the Mneme workspace coordinator.

use std::path::PathBuf;
use std::time::Duration;

use iced::widget::{button, column, row, scrollable, text, text_editor, text_input};
use iced::{Element, Task};
use mneme_core::{RecordId, ScopeClass, ScopeId, Value, text as value_text};
use mneme_desktop::model::{
    PropertyControl, Selection, UiIntent, WorkspaceController, preview_label, property_text,
    selection_label,
};

fn main() -> iced::Result {
    let config = Config::from_args();
    iced::application(move || State::new(config.clone()), update, view)
        .title("Mneme")
        .window_size((1100.0, 760.0))
        .subscription(subscription)
        .run()
}

fn subscription(_state: &State) -> iced::Subscription<Message> {
    iced::time::every(Duration::from_secs(2)).map(|_| Message::Revalidate)
}

#[derive(Clone, Debug)]
struct Config {
    workspace: Option<PathBuf>,
    scope: String,
    document: Option<String>,
}

impl Config {
    fn from_args() -> Self {
        let mut config = Config {
            workspace: None,
            scope: "project:cedar".to_owned(),
            document: None,
        };
        let mut arguments = std::env::args().skip(1);
        while let Some(argument) = arguments.next() {
            match argument.as_str() {
                "--workspace" => config.workspace = arguments.next().map(PathBuf::from),
                "--scope" => {
                    if let Some(scope) = arguments.next() {
                        config.scope = scope;
                    }
                }
                "--document" => config.document = arguments.next(),
                _ => {}
            }
        }
        config
    }
}

struct State {
    controller: Option<WorkspaceController>,
    editor: text_editor::Content,
    property_name: String,
    property_value: String,
    message: String,
    themes: usize,
}

impl State {
    fn new(config: Config) -> Self {
        let themes = iced_widgets::theme::built_in_iced_themes()
            .map(|themes| themes.len())
            .unwrap_or(0);
        let controller = match (config.workspace, config.document) {
            (Some(root), Some(document)) => parse_document(&document)
                .and_then(|document| {
                    let scope = parse_scope(&config.scope)?;
                    WorkspaceController::open(&root, "desktop-user", scope, document)
                        .map_err(|error| error.to_string())
                })
                .ok(),
            _ => None,
        };
        let (editor, property_name, property_value, message) = match &controller {
            Some(controller) => {
                let source = controller.draft_source();
                let property = controller
                    .state()
                    .cached_rows
                    .iter()
                    .find(|entity| {
                        entity.canonical == controller.state().entity.unwrap_or(entity.canonical)
                    })
                    .and_then(|entity| {
                        entity.editable_properties.first().map(|property| {
                            (property.name.clone(), value_text::render(&property.value))
                        })
                    })
                    .unwrap_or_else(|| (String::new(), String::new()));
                (
                    text_editor::Content::with_text(source),
                    property.0,
                    property.1,
                    "ready".to_owned(),
                )
            }
            None => (
                text_editor::Content::new(),
                String::new(),
                String::new(),
                "Open with --workspace DIR --document RECORD_ID --scope project:cedar".to_owned(),
            ),
        };
        State {
            controller,
            editor,
            property_name,
            property_value,
            message,
            themes,
        }
    }

    fn selection(&self) -> Option<Selection> {
        let controller = self.controller.as_ref()?;
        let state = controller.state();
        let projection = controller.projection().ok()?;
        let entity = projection
            .entities
            .iter()
            .find(|entity| Some(entity.canonical) == state.entity)?;
        Some(Selection {
            projection: entity.projection.clone(),
            canonical: entity.canonical,
            revision: projection.revision,
            generation: projection.generation,
        })
    }
}

#[derive(Debug, Clone)]
enum Message {
    Edit(text_editor::Action),
    Save,
    Refresh,
    Revalidate,
    PropertyName(String),
    PropertyValue(String),
    CommitProperty,
    ClearBinding,
}

fn update(state: &mut State, message: Message) -> Task<Message> {
    match message {
        Message::Edit(action) => {
            state.editor.perform(action);
            if let Some(controller) = state.controller.as_mut()
                && let Err(error) = controller.set_draft(state.editor.text())
            {
                state.message = error.to_string();
            }
        }
        Message::Save => {
            if let Some(controller) = state.controller.as_mut() {
                match controller.apply(UiIntent::SaveDraft) {
                    Ok(Some(outcome)) => {
                        state.message = format!(
                            "committed revision {} generation {}; publication {}",
                            outcome.revision, outcome.generation, outcome.publication
                        );
                        state.editor = text_editor::Content::with_text(&controller.state().source);
                    }
                    Ok(None) => state.message = "save returned no outcome".to_owned(),
                    Err(error) => {
                        state.message = error.to_string();
                        if controller.state().unavailable.is_some() {
                            state.editor = text_editor::Content::new();
                        }
                    }
                }
            }
        }
        Message::Refresh => {
            if let Some(controller) = state.controller.as_mut() {
                match controller.apply(UiIntent::Refresh) {
                    Ok(_) => {
                        state.message = "refreshed canonical state".to_owned();
                        state.editor = text_editor::Content::with_text(controller.draft_source());
                    }
                    Err(error) => {
                        state.message = error.to_string();
                        if controller.state().unavailable.is_some() {
                            state.editor = text_editor::Content::new();
                        }
                    }
                }
            }
        }
        Message::Revalidate => {
            if let Some(controller) = state.controller.as_mut() {
                let state_generation = controller.state().generation;
                let state_revision = controller.state().revision;
                match controller.view_metadata() {
                    Ok(metadata)
                        if metadata.generation != state_generation
                            || metadata.revision != state_revision =>
                    {
                        match controller.refresh() {
                            Ok(()) => {
                                state.message =
                                    "refreshed after revision/erasure policy change".to_owned();
                                state.editor =
                                    text_editor::Content::with_text(controller.draft_source());
                            }
                            Err(error) => {
                                state.message = error.to_string();
                                if controller.state().unavailable.is_some() {
                                    state.editor = text_editor::Content::new();
                                }
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(error) => state.message = error.to_string(),
                }
            }
        }
        Message::PropertyName(name) => state.property_name = name,
        Message::PropertyValue(value) => state.property_value = value,
        Message::CommitProperty => {
            let Some(selection) = state.selection() else {
                state.message = "document has no bound entity".to_owned();
                return Task::none();
            };
            let Some(controller) = state.controller.as_mut() else {
                state.message = "no workspace is open".to_owned();
                return Task::none();
            };
            if state.property_name.trim().is_empty() {
                state.message = "property name is required".to_owned();
                return Task::none();
            }
            // String controls are explicit; a future typed editor can pass other Values.
            match controller.apply(UiIntent::EditProperty {
                selection,
                name: state.property_name.trim().to_owned(),
                value: Value::string(state.property_value.clone()),
            }) {
                Ok(Some(outcome)) => {
                    state.message = format!(
                        "{} at revision {} generation {}",
                        outcome.status, outcome.revision, outcome.generation
                    );
                    let entity_id = controller.state().entity;
                    if let Some(entity) = controller
                        .state()
                        .cached_rows
                        .iter()
                        .find(|entity| Some(entity.canonical) == entity_id)
                        && let Some(property) = entity.editable_properties.first()
                    {
                        state.property_name = property.name.clone();
                        state.property_value = value_text::render(&property.value);
                    }
                }
                Ok(None) => state.message = "property edit returned no outcome".to_owned(),
                Err(error) => state.message = error.to_string(),
            }
        }
        Message::ClearBinding => {
            let Some(selection) = state.selection() else {
                state.message = "document has no bound entity".to_owned();
                return Task::none();
            };
            let Some(controller) = state.controller.as_mut() else {
                state.message = "no workspace is open".to_owned();
                return Task::none();
            };
            match controller.apply(UiIntent::ChangeBinding {
                selection,
                entity: None,
            }) {
                Ok(Some(outcome)) => {
                    state.message = format!("binding cleared at revision {}", outcome.revision);
                }
                Ok(None) => state.message = "binding returned no outcome".to_owned(),
                Err(error) => state.message = error.to_string(),
            }
        }
    }
    Task::none()
}

fn view(state: &State) -> Element<'_, Message> {
    let themes = state.themes;
    let mut content = column![
        text("Mneme workspace").size(28),
        text(format!(
            "Rats theme projections: {themes} · {}",
            state.message
        )),
    ]
    .spacing(10)
    .padding(16);
    if let Some(controller) = state.controller.as_ref() {
        let document = controller.state();
        content = content.push(text(format!(
            "{} · document {} · source bytes {} · workspace {} · generation {} · scope {} · schema {} · rules {} · index {}",
            document.title,
            document.document,
            document.source.len(),
            document.revision,
            document.generation,
            document.scope,
            document.schema_version,
            document.rule_version,
            document.index_version
        )));
        if let Some(reason) = &document.unavailable {
            content = content.push(text(
                "Unavailable · current access and erasure policy suppress this view",
            ));
            content = content.push(text(reason));
            content = content.push(button("Refresh canonical").on_press(Message::Refresh));
        } else {
            if let Some(entity) = document.entity {
                content = content.push(text(format!("Bound entity: {entity}")));
            }
            if !document.diagnostics.is_empty() {
                content = content.push(text(format!(
                    "Diagnostics: {}",
                    document.diagnostics.join("; ")
                )));
            }
            content = content.push(
                row![
                    button("Save draft").on_press(Message::Save),
                    button("Refresh canonical").on_press(Message::Refresh),
                    button("Clear binding").on_press(Message::ClearBinding),
                    text(if document.draft.is_some() {
                        "DRAFT"
                    } else {
                        "COMMITTED"
                    }),
                ]
                .spacing(8),
            );
            content = content.push(
                row![
                    column![
                        text("Source editor").size(18),
                        text_editor(&state.editor)
                            .placeholder("AsciiDoc source")
                            .on_action(Message::Edit)
                            .height(260.0),
                    ]
                    .spacing(6)
                    .width(iced::Length::FillPortion(1)),
                    column![
                        text("Sanitized preview (plain text)").size(18),
                        scrollable(text(preview_label(document))).height(260.0),
                    ]
                    .spacing(6)
                    .width(iced::Length::FillPortion(1)),
                ]
                .spacing(12),
            );
            content = content.push(text("Typed properties").size(18));
            if let Some(entity) = document
                .cached_rows
                .iter()
                .find(|entity| Some(entity.canonical) == document.entity)
            {
                for property in &entity.editable_properties {
                    content = content.push(property_row(property));
                }
            }
            content = content.push(
                row![
                    text_input("property name", &state.property_name)
                        .on_input(Message::PropertyName)
                        .width(180.0),
                    text_input("typed string value", &state.property_value)
                        .on_input(Message::PropertyValue)
                        .width(280.0),
                    button("Commit string property").on_press(Message::CommitProperty),
                ]
                .spacing(8),
            );
            if let Some(selection) = state.selection() {
                content = content.push(text(selection_label(&selection)));
            }
        }
        let _ = UiIntent::SaveDraft;
    } else {
        content = content.push(text(
            "Run with --workspace DIR --document RECORD_ID --scope project:cedar",
        ));
    }
    scrollable(content).into()
}

fn property_row(property: &PropertyControl) -> Element<'static, Message> {
    let status = if property.editable {
        "editable"
    } else {
        "read-only"
    };
    text(format!(
        "{}: {} · {}{}",
        property.name,
        property_text(&property.value),
        status,
        property
            .reason
            .as_ref()
            .map(|reason| format!(" · {reason}"))
            .unwrap_or_default()
    ))
    .into()
}

fn parse_document(text: &str) -> Result<RecordId, String> {
    RecordId::from_hex(text).map_err(|message| message.to_owned())
}

fn parse_scope(text: &str) -> Result<ScopeId, String> {
    let (class, local) = text
        .split_once(':')
        .ok_or_else(|| "scope must be class:local".to_owned())?;
    let class = ScopeClass::parse(class).ok_or_else(|| "unknown scope class".to_owned())?;
    ScopeId::new(class, local).map_err(|message| message.to_owned())
}
