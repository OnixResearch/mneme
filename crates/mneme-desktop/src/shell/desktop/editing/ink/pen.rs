//! The stylus on Wayland.
//!
//! iced's windowing layer delivers no tablet input there, so `mneme-tablet`
//! reads it on the window's own connection. Each contact reaches the drawing
//! surface through the native pointer path the Android shell also uses,
//! carrying the tool's own pressure and tilt.
//!
//! The reader lives inside the stream of its reports, which iced's runtime
//! owns. When the program ends, iced finishes the program, dropping its
//! runtime with that stream, before winit closes the window's connection. A
//! message still queued at that point is dropped later, so the reader never
//! travels in one.

/// The most queued contacts one update applies. A pen reports a few hundred
/// samples a second; applying everything already waiting in one update keeps
/// the ink with the tip instead of rebuilding the shell once per sample.
const MAX_BATCH: usize = 512;

/// Whether the shell reads the stylus.
#[derive(Debug, Default)]
pub(super) enum Status {
    /// Nothing has asked yet: reading starts when a drawing surface mounts.
    #[default]
    Idle,
    Starting,
    Reading,
    /// There is no pen input to read: not a Wayland window, no tablet
    /// protocol, or the reader did not start.
    Unavailable,
}

#[derive(Clone, Debug)]
pub(in crate::shell::desktop) enum Event {
    /// Whether the reader started, or why it could not.
    Started(Result<bool, String>),
    /// Contacts in the order the pen made them.
    Reports(Vec<mneme_tablet::Report>),
}

/// The reports one reader delivers, owning that reader: dropping the stream
/// stops the reader.
struct Reports {
    _listener: mneme_tablet::Listener,
    receiver: iced::futures::channel::mpsc::UnboundedReceiver<mneme_tablet::Report>,
}

impl iced::futures::Stream for Reports {
    type Item = mneme_tablet::Report;

    fn poll_next(
        self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<mneme_tablet::Report>> {
        iced::futures::StreamExt::poll_next_unpin(&mut self.get_mut().receiver, context)
    }
}

/// Start reading the stylus the first time a drawing surface mounts. The
/// window exists by then, and later surfaces share the same reader.
pub(super) fn start(ink: &mut super::State) -> iced::Task<crate::shell::desktop::Message> {
    if !matches!(ink.pen, Status::Idle) {
        return iced::Task::none();
    }
    ink.pen = Status::Starting;
    iced::window::oldest()
        .then(|window| match window {
            Some(window) => iced::window::run(window, |window| {
                let (sender, receiver) = iced::futures::channel::mpsc::unbounded();
                mneme_tablet::listen(window, move |report| sender.unbounded_send(report).is_ok())
                    .map(|listener| {
                        listener.map(|listener| Reports {
                            _listener: listener,
                            receiver,
                        })
                    })
            }),
            None => iced::Task::done(Ok(None)),
        })
        .then(started)
}

/// Announce whether reading started, and turn a reader's reports into
/// messages for as long as the runtime runs.
fn started(reader: Result<Option<Reports>, String>) -> iced::Task<crate::shell::desktop::Message> {
    let (status, reports) = match reader {
        Ok(Some(reports)) => (Ok(true), Some(reports)),
        Ok(None) => (Ok(false), None),
        Err(error) => (Err(error), None),
    };
    let announce = iced::Task::done(crate::shell::desktop::Message::Ink(super::Event::Pen(
        Event::Started(status),
    )));
    match reports {
        Some(reports) => iced::Task::batch([
            announce,
            iced::Task::run(
                iced::futures::StreamExt::ready_chunks(reports, MAX_BATCH),
                |reports| {
                    crate::shell::desktop::Message::Ink(super::Event::Pen(Event::Reports(reports)))
                },
            ),
        ]),
        None => announce,
    }
}

pub(super) fn update(
    state: &mut crate::shell::desktop::State,
    event: Event,
) -> iced::Task<crate::shell::desktop::Message> {
    match event {
        Event::Started(Ok(true)) => state.ink.pen = Status::Reading,
        Event::Started(Ok(false)) => state.ink.pen = Status::Unavailable,
        Event::Started(Err(error)) => {
            state.ink.pen = Status::Unavailable;
            state.ink.message = format!(
                "Stylus input is unavailable: {error}. Pointer and touch drawing still work."
            );
        }
        Event::Reports(reports) => {
            let mut is_note_updated = false;
            for report in reports {
                is_note_updated |= draw(state, report);
            }
            if is_note_updated {
                return crate::shell::desktop::reads::refresh_changed_media(state);
            }
        }
    }
    iced::Task::none()
}

/// Apply one contact to the mounted drawing surface, as the Android shell's
/// native packets are applied.
fn draw(state: &mut crate::shell::desktop::State, report: mneme_tablet::Report) -> bool {
    if state.ink.busy {
        return false;
    }
    let zoom = state.zoom.factor();
    let (Some(vault), Some(panel)) = (state.vault.as_ref(), state.ink.panel.as_mut()) else {
        return false;
    };
    let Some((_, canvas)) = panel.pointer_surface() else {
        return false;
    };
    contact(report, zoom, canvas).is_some_and(|(phase, sample)| {
        matches!(
            panel.pointer(vault, phase, sample),
            mneme_desktop::shell::ink::Effect::NoteUpdated
        )
    })
}

/// The pointer sample a contact becomes on the canvas, or nothing when a new
/// contact lands outside it. A contact already under way keeps reporting
/// wherever it goes; the panel keeps only the samples on its page.
///
/// Reports arrive in the window surface's logical units, and the shell lays
/// out in units its zoom scales, so positions divide by the zoom.
fn contact(
    report: mneme_tablet::Report,
    zoom: f32,
    canvas: iced::Rectangle,
) -> Option<(
    mneme_desktop::shell::ink::PointerPhase,
    mneme_desktop::shell::ink::PointerSample,
)> {
    let zoom = f64::from(zoom);
    if !(zoom.is_finite() && zoom > 0.0) {
        return None;
    }
    let point = mneme_notes::ink::Point {
        x: report.x / zoom - f64::from(canvas.x),
        y: report.y / zoom - f64::from(canvas.y),
    };
    let phase = match report.phase {
        mneme_tablet::Phase::Down => mneme_desktop::shell::ink::PointerPhase::Down,
        mneme_tablet::Phase::Move => mneme_desktop::shell::ink::PointerPhase::Move,
        mneme_tablet::Phase::Up => mneme_desktop::shell::ink::PointerPhase::Up,
        mneme_tablet::Phase::Cancel => mneme_desktop::shell::ink::PointerPhase::Cancel,
    };
    let is_inside = (0.0..=f64::from(canvas.width)).contains(&point.x)
        && (0.0..=f64::from(canvas.height)).contains(&point.y);
    if phase == mneme_desktop::shell::ink::PointerPhase::Down && !is_inside {
        return None;
    }
    Some((
        phase,
        mneme_desktop::shell::ink::PointerSample {
            pointer: report.tool,
            input: mneme_notes::ink::Input::Stylus,
            point,
            time_ms: report.elapsed_ms,
            pressure: report.pressure,
            tilt_x: report.tilt_x,
            tilt_y: report.tilt_y,
            is_eraser: report.kind == mneme_tablet::Kind::Eraser,
        },
    ))
}

#[cfg(test)]
mod tests;
