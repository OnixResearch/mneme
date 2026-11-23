use super::*;

mod pen;

#[derive(Default)]
pub(in crate::shell::desktop) struct State {
    panel: Option<mneme_desktop::shell::ink::Panel>,
    busy: bool,
    generation: u64,
    title: String,
    config: String,
    message: String,
    running: Option<mneme_recall::inference::InvocationControl>,
    /// Whether the stylus is read; the reader outlives individual panels.
    pen: pen::Status,
}

impl State {
    pub(in crate::shell::desktop) fn is_open(&self) -> bool {
        self.panel.is_some() || self.busy
    }

    /// The mounted drawing surface. The view and its tests read the panel only
    /// through this accessor, so what is drawn and what is inspected agree.
    pub(in crate::shell::desktop) fn panel(&self) -> Option<&mneme_desktop::shell::ink::Panel> {
        self.panel.as_ref()
    }

    /// Mount an opened or updated drawing surface. A durable gesture edits the
    /// mounted panel in place, so the canvas never leaves the view mid-stroke.
    pub(in crate::shell::desktop) fn mount(&mut self, panel: mneme_desktop::shell::ink::Panel) {
        self.panel = Some(panel);
    }
}

#[derive(Clone, Debug)]
pub(in crate::shell::desktop) enum Event {
    Title(String),
    Config(String),
    New,
    Open {
        capture: mneme_core::SourcePin,
        location: Option<mneme_core::MediaLocation>,
    },
    Surface(mneme_desktop::shell::ink::Event),
    Cancel,
    Created {
        generation: u64,
        result: Result<mneme_desktop::model::media::ink::Note, String>,
    },
    Loaded {
        generation: u64,
        result: Delivery<Result<mneme_desktop::shell::ink::Panel, String>>,
    },
    Recognized {
        generation: u64,
        result: Result<String, String>,
    },
    Revalidated {
        generation: u64,
        result: Result<(), String>,
    },
    /// Stylus input read on the window's own Wayland connection.
    Pen(pen::Event),
}

pub(in crate::shell::desktop) fn update(
    state: &mut super::super::State,
    event: Event,
) -> iced::Task<Message> {
    match event {
        Event::Title(title) => {
            state.ink.title = title;
            iced::Task::none()
        }
        Event::Config(config) => {
            state.ink.config = config;
            iced::Task::none()
        }
        Event::New => create(state),
        Event::Created { generation, result } if generation == state.ink.generation => {
            created(state, &result)
        }
        Event::Open { capture, location } => open(state, capture, location),
        Event::Loaded { generation, result } if generation == state.ink.generation => {
            update_loaded(state, result)
        }
        Event::Surface(event) => surface(state, event),
        Event::Pen(event) => pen::update(state, event),
        Event::Cancel => {
            cancel(state);
            iced::Task::none()
        }
        Event::Recognized { generation, result } if generation == state.ink.generation => {
            recognized(state, result)
        }
        Event::Revalidated {
            generation,
            result: Err(error),
        } if generation == state.ink.generation => revalidated(state, error),
        _ => iced::Task::none(),
    }
}

/// A new ink note is created with the capabilities the platform has observed,
/// which for a fresh note is none: pressure and tilt arrive with drawing.
fn create(state: &mut super::super::State) -> iced::Task<Message> {
    let Some(vault) = state.vault.clone() else {
        return iced::Task::none();
    };
    let title = if state.ink.title.trim().is_empty() {
        "Ink note".to_owned()
    } else {
        state.ink.title.clone()
    };
    if state.work.command.instruction.is_some() || state.ink.busy {
        state.ink.message = "wait for the current command".to_owned();
        return iced::Task::none();
    }
    state.ink.busy = true;
    state.ink.generation = state.ink.generation.saturating_add(1);
    let generation = state.ink.generation;
    iced::Task::perform(
        async move {
            vault
                .create_ink(
                    &title,
                    mneme_notes::ink::Capabilities {
                        has_stylus: false,
                        has_pressure: false,
                        has_tilt: false,
                    },
                )
                .map_err(|error| error.to_string())
        },
        move |result| Message::Ink(Event::Created { generation, result }),
    )
}

fn created(
    state: &mut super::super::State,
    result: &Result<mneme_desktop::model::media::ink::Note, String>,
) -> iced::Task<Message> {
    state.ink.busy = false;
    match result {
        Ok(note) => {
            state.ink.message = format!(
                "Ink retained at {}. Open its new note from the list to draw.",
                mneme_desktop::model::media::ink::target(note.capture)
            );
            super::super::open_note(state, note.document)
        }
        Err(error) => {
            state.ink.message = error.clone();
            iced::Task::none()
        }
    }
}

/// Opening a panel loads the drawing off-thread; a note draft must be settled
/// first because the panel renders inside the note's document.
fn open(
    state: &mut super::super::State,
    capture: mneme_core::SourcePin,
    location: Option<mneme_core::MediaLocation>,
) -> iced::Task<Message> {
    let (Some(vault), Some(controller)) = (state.vault.clone(), state.controller.as_ref()) else {
        return iced::Task::none();
    };
    if controller.state().draft.is_some() {
        state.ink.message = "save or discard the note draft before opening ink".to_owned();
        return iced::Task::none();
    }
    let note = controller.state().document;
    state.ink.generation = state.ink.generation.saturating_add(1);
    let generation = state.ink.generation;
    state.ink.busy = true;
    state.ink.panel = None;
    iced::Task::perform(
        async move {
            let mut panel = mneme_desktop::shell::ink::Panel::open(&vault, note, capture)
                .map_err(|error| error.to_string())?;
            panel.focus(location.as_ref());
            Ok(panel)
        },
        move |result| {
            Message::Ink(Event::Loaded {
                generation,
                result: Delivery::new(result),
            })
        },
    )
}

/// Close and recognition remove or replace the surface; every other event
/// applies to it where it is mounted.
fn surface(
    state: &mut super::super::State,
    event: mneme_desktop::shell::ink::Event,
) -> iced::Task<Message> {
    if matches!(&event, mneme_desktop::shell::ink::Event::Close) {
        return close(state);
    }
    if matches!(
        &event,
        mneme_desktop::shell::ink::Event::Recognize | mneme_desktop::shell::ink::Event::Reprocess
    ) {
        return recognize(state, event);
    }
    edit(state, event)
}

fn close(state: &mut super::super::State) -> iced::Task<Message> {
    if let Some(control) = state.ink.running.take() {
        control.cancel();
    }
    state.ink.generation = state.ink.generation.saturating_add(1);
    state.ink.panel = None;
    state.ink.busy = false;
    super::super::handle_refresh(state)
}

/// Recognition runs off-thread against the exact selected strokes; a missing
/// absolute configuration path refuses the request before it is queued.
fn recognize(
    state: &mut super::super::State,
    action: mneme_desktop::shell::ink::Event,
) -> iced::Task<Message> {
    let (Some(vault), Some(panel)) = (state.vault.clone(), state.ink.panel.as_ref()) else {
        return iced::Task::none();
    };
    if state.ink.running.is_some() {
        state.ink.message = "recognition already running; Stop cancels its current unit".to_owned();
        return iced::Task::none();
    }
    let Some(selection) = panel.selection() else {
        return iced::Task::none();
    };
    let capture = panel.session.pin;
    let should_reprocess = matches!(action, mneme_desktop::shell::ink::Event::Reprocess);
    let config = std::path::PathBuf::from(state.ink.config.trim());
    if !config.is_absolute() {
        state.ink.message =
            "set an absolute handwriting configuration path; drawing works without recognition"
                .to_owned();
        return iced::Task::none();
    }
    let control = mneme_recall::inference::InvocationControl::new();
    state.ink.running = Some(control.clone());
    let generation = state.ink.generation;
    state.ink.message =
        "Recognizing selected retained strokes; originals and corrections are unchanged."
            .to_owned();
    iced::Task::perform(
        async move {
            let job = mneme_desktop::model::media::ink::recognition::job(
                &vault, capture, &selection, &config,
            )?;
            let job = mneme_desktop::model::media::requested_job(
                &vault,
                job,
                if should_reprocess {
                    mneme_desktop::model::media::Request::Reprocess
                } else {
                    mneme_desktop::model::media::Request::Newest
                },
            )?;
            let report = vault
                .run_job(&job, &control)
                .map_err(|error| error.to_string())?;
            Ok(format!(
                "Recognition {:?}: {} published of {} units. Empty output means no text, not lost ink. Prior corrections remain selected on their exact revision.",
                report.state, report.published, report.total
            ))
        },
        move |result| Message::Ink(Event::Recognized { generation, result }),
    )
}

/// Every surface event applies to the one mounted panel. A finalized gesture
/// commits a bounded original in place: unmounting the canvas for its save
/// would drop an in-flight gesture and move the input bounds under the pointer,
/// so the surface stays mounted and a gesture's coordinates stay exact.
fn edit(
    state: &mut super::super::State,
    event: mneme_desktop::shell::ink::Event,
) -> iced::Task<Message> {
    let Some(vault) = state.vault.clone() else {
        return iced::Task::none();
    };
    if state.ink.busy {
        state.ink.message = "Saving finalized gesture; wait before editing again.".to_owned();
        return iced::Task::none();
    }
    let Some(mut panel) = state.ink.panel.take() else {
        return iced::Task::none();
    };
    let effect = panel.update(&vault, event);
    state.ink.mount(panel);
    match effect {
        mneme_desktop::shell::ink::Effect::OpenNote(note) => {
            super::super::open_note(state, note.document)
        }
        mneme_desktop::shell::ink::Effect::NoteUpdated => {
            super::super::reads::refresh_changed_media(state)
        }
        mneme_desktop::shell::ink::Effect::Close
        | mneme_desktop::shell::ink::Effect::Recognize(_)
        | mneme_desktop::shell::ink::Effect::None => iced::Task::none(),
    }
}

fn cancel(state: &mut super::super::State) {
    if let Some(control) = state.ink.running.as_ref() {
        control.cancel();
        state.ink.message = "Stopping recognition; finalized ink remains saved. Recognize again resumes retryable units.".to_owned();
    }
}

fn recognized(
    state: &mut super::super::State,
    result: Result<String, String>,
) -> iced::Task<Message> {
    state.ink.running = None;
    state.ink.message = result.unwrap_or_else(|error| {
        format!("Recognition unavailable: {error}. Editable ink is retained.")
    });
    iced::Task::none()
}

/// The panel's exact source is no longer eligible: stop recognition and return
/// to the widened note rather than leaving a stale drawing on screen.
fn revalidated(state: &mut super::super::State, error: String) -> iced::Task<Message> {
    if let Some(control) = state.ink.running.take() {
        control.cancel();
    }
    state.ink.panel = None;
    state.ink.busy = false;
    state.ink.message = format!("Ink no longer eligible: {error}");
    super::super::handle_refresh(state)
}

fn update_loaded(
    state: &mut crate::shell::desktop::State,
    result: Delivery<Result<crate::shell::ink::Panel, String>>,
) -> iced::Task<Message> {
    state.ink.busy = false;
    let Some(result) = result.take() else {
        return iced::Task::none();
    };
    match result {
        Ok(panel) => {
            state.ink.mount(panel);
            pen::start(&mut state.ink)
        }
        Err(error) => {
            state.ink.message = error;
            iced::Task::none()
        }
    }
}

pub(in crate::shell::desktop) fn revalidate(state: &super::super::State) -> iced::Task<Message> {
    let (Some(vault), Some(panel)) = (state.vault.clone(), state.ink.panel.as_ref()) else {
        return iced::Task::none();
    };
    let capture = panel.session.pin;
    let note = panel.session.note;
    let generation = state.ink.generation;
    iced::Task::perform(
        async move {
            vault
                .ink_document(capture)
                .map_err(|error| error.to_string())?;
            let note = vault.open_note(note).map_err(|error| error.to_string())?;
            if note.state().unavailable.is_some() {
                return Err("the owning note is unavailable".to_owned());
            }
            Ok(())
        },
        move |result| Message::Ink(Event::Revalidated { generation, result }),
    )
}

pub(in crate::shell::desktop) fn reset(state: &mut super::super::State) {
    if let Some(control) = state.ink.running.take() {
        control.cancel();
    }
    state.ink.generation = state.ink.generation.saturating_add(1);
    state.ink.panel = None;
    state.ink.busy = false;
}

pub(in crate::shell::desktop) fn intake(state: &super::super::State) -> iced::Element<'_, Message> {
    iced::widget::column![
        iced::widget::text("New ink note · editable strokes, no recognition required"),
        iced::widget::text_input("Ink note title", &state.ink.title)
            .on_input(|title| Message::Ink(Event::Title(title))),
        iced::widget::button("New ink note")
            .on_press_maybe((!state.ink.busy).then_some(Message::Ink(Event::New))),
        iced::widget::text(&state.ink.message).size(12),
    ]
    .spacing(5)
    .into()
}

pub(in crate::shell::desktop) fn pane(state: &super::super::State) -> iced::Element<'_, Message> {
    let mut column = iced::widget::column![
        iced::widget::text_input(
            "Absolute handwriting configuration JSON path (optional)",
            &state.ink.config
        )
        .on_input(|config| Message::Ink(Event::Config(config))),
        iced::widget::text(&state.ink.message).size(12),
    ]
    .spacing(6);
    if state.ink.running.is_some() {
        column = column
            .push(iced::widget::button("Stop recognition").on_press(Message::Ink(Event::Cancel)));
    }
    if let Some(panel) = state.ink.panel() {
        column = column.push(
            panel
                .view()
                .map(|event| Message::Ink(Event::Surface(event))),
        );
    } else {
        column = column.push(iced::widget::text("Saving/opening retained ink…"));
    }
    iced::widget::container(column)
        .padding(12)
        .height(iced::Length::Fill)
        .into()
}
