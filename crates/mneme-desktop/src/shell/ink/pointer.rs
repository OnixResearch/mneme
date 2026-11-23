use super::*;

#[derive(Debug)]
pub(super) struct Gesture {
    pointer: u64,
    input: mneme_notes::ink::Input,
    mode: Mode,
    start: mneme_notes::ink::Point,
    screen_start: mneme_notes::ink::Point,
    end: mneme_notes::ink::Point,
    origin: mneme_notes::ink::Point,
    moving: bool,
    overflow: bool,
    pub(super) samples: Vec<mneme_notes::ink::Sample>,
}

/// One native pointer sample resolved into the page's own coordinates.
struct Contact {
    point: mneme_notes::ink::Point,
    is_inside: bool,
    sample: mneme_notes::ink::Sample,
}

impl Gesture {
    /// Only a writing gesture previews ink; erasing, selecting and panning
    /// leave the page as it is until they finish.
    pub(super) fn is_writing(&self) -> bool {
        self.mode == Mode::Write
    }
}

impl Panel {
    /// Native bridges preserve tool identity and optional reported axes. One
    /// pointer owns a gesture; a second pointer cannot finish or corrupt it.
    pub fn pointer(
        &mut self,
        vault: &crate::notes::Vault,
        phase: PointerPhase,
        pointer: PointerSample,
    ) -> Effect {
        if phase == PointerPhase::Cancel {
            self.cancel_native(&pointer);
            return Effect::None;
        }
        let Some(point) = self.viewport.to_page(pointer.point) else {
            return Effect::None;
        };
        let page = &self.session.editor.document().pages[self.page];
        let contact = Contact {
            point,
            is_inside: page.frame.contains(point),
            sample: mneme_notes::ink::Sample {
                point,
                time_ms: pointer.time_ms,
                pressure: pointer.pressure,
                tilt_x: pointer.tilt_x,
                tilt_y: pointer.tilt_y,
            },
        };
        if phase == PointerPhase::Down {
            self.begin_gesture(&pointer, contact);
            return Effect::None;
        }
        self.extend_gesture(vault, phase, pointer, contact)
    }

    /// A cancel ends only the gesture the same pointer owns.
    fn cancel_native(&mut self, pointer: &PointerSample) {
        if self
            .native
            .as_ref()
            .is_some_and(|gesture| gesture.pointer == pointer.pointer)
        {
            self.native = None;
        }
    }

    /// A second pointer never adopts or finishes a gesture another pointer owns,
    /// and writing outside the page frame opens nothing.
    fn begin_gesture(&mut self, pointer: &PointerSample, contact: Contact) {
        if self.native.is_some() || (!contact.is_inside && self.writing()) {
            return;
        }
        let page = &self.session.editor.document().pages[self.page];
        let is_moving = self.mode == Mode::Select
            && page.layers[self.layer].strokes.iter().any(|stroke| {
                self.selected.contains(&stroke.id)
                    && canvas::touches(stroke, contact.point, 6.0 / self.viewport.scale)
            });
        self.native = Some(Gesture {
            pointer: pointer.pointer,
            input: pointer.input,
            mode: if self.read_only {
                Mode::Navigate
            } else if pointer.is_eraser && self.mode == Mode::Write {
                // The stylus's eraser end erases without changing the tool.
                Mode::Erase
            } else {
                self.mode
            },
            start: contact.point,
            screen_start: pointer.point,
            end: contact.point,
            origin: self.viewport.origin,
            moving: is_moving,
            overflow: false,
            samples: vec![contact.sample],
        });
    }

    /// Extend the gesture this pointer owns; another pointer's event is ignored.
    fn extend_gesture(
        &mut self,
        vault: &crate::notes::Vault,
        phase: PointerPhase,
        pointer: PointerSample,
        contact: Contact,
    ) -> Effect {
        let Some(gesture) = self
            .native
            .as_mut()
            .filter(|gesture| gesture.pointer == pointer.pointer && gesture.input == pointer.input)
        else {
            return Effect::None;
        };
        if gesture.mode == Mode::Navigate {
            self.viewport.origin = mneme_notes::ink::Point {
                x: gesture.origin.x + pointer.point.x - gesture.screen_start.x,
                y: gesture.origin.y + pointer.point.y - gesture.screen_start.y,
            };
        } else {
            gesture.end = contact.point;
            if contact.is_inside {
                if gesture.samples.len() == mneme_notes::ink::MAX_SAMPLES {
                    gesture.overflow = true;
                } else {
                    gesture.samples.push(contact.sample);
                }
            }
        }
        if phase != PointerPhase::Up {
            return Effect::None;
        }
        let Some(gesture) = self.native.take() else {
            return Effect::None;
        };
        if gesture.overflow {
            self.message = "Gesture exceeds 4096 samples; it was refused, not silently truncated. Earlier finalized strokes are retained.".to_owned();
            return Effect::None;
        }
        Self::finished_gesture(gesture).map_or(Effect::None, |event| self.update(vault, event))
    }

    /// The event a finished gesture publishes. Navigation has already moved the
    /// viewport while the pointer was down, so it publishes nothing.
    fn finished_gesture(gesture: Gesture) -> Option<Event> {
        match gesture.mode {
            Mode::Write => Some(Event::Stroke {
                input: gesture.input,
                samples: gesture.samples,
            }),
            Mode::Erase => Some(Event::Erase(
                gesture
                    .samples
                    .into_iter()
                    .map(|sample| sample.point)
                    .collect(),
            )),
            Mode::Select if gesture.moving => Some(Event::Move {
                dx: gesture.end.x - gesture.start.x,
                dy: gesture.end.y - gesture.start.y,
            }),
            Mode::Select => Some(Event::Select(crate::model::media::ink::raster::Rect {
                x: gesture.start.x.min(gesture.end.x),
                y: gesture.start.y.min(gesture.end.y),
                width: (gesture.start.x - gesture.end.x).abs(),
                height: (gesture.start.y - gesture.end.y).abs(),
            })),
            Mode::Navigate => None,
        }
    }
}
