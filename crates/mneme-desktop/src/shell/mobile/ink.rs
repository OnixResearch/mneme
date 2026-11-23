use super::*;

impl State {
    pub(super) fn new_ink(&mut self) {
        let result = self
            .vault
            .as_ref()
            .ok_or_else(|| "Open a vault first".to_owned())
            .and_then(|vault| {
                vault
                    .create_ink("Ink note", mneme_notes::ink::Capabilities::UNOBSERVED)
                    .map_err(|error| error.to_string())
            });
        match result {
            Ok(note) => {
                self.open_note(note.document);
                self.open_ink(note.capture, None);
            }
            Err(error) => self.status = Some(format!("Ink creation refused: {error}")),
        }
    }

    pub(super) fn open_ink(
        &mut self,
        capture: mneme_core::SourcePin,
        location: Option<&mneme_core::MediaLocation>,
    ) {
        let result = self
            .vault
            .as_ref()
            .zip(self.controller.as_ref())
            .ok_or_else(|| "Open the note that embeds the ink first".to_owned())
            .and_then(|(vault, controller)| {
                super::super::ink::Panel::open(vault, controller.state().document, capture)
                    .map_err(|error| error.to_string())
            });
        match result {
            Ok(mut panel) => {
                panel.focus(location);
                self.ink = Some(panel);
                self.ink_touch = None;
                self.push_route(Route::Ink);
            }
            Err(error) => self.status = Some(format!("Ink unavailable: {error}")),
        }
    }

    pub(super) fn ink_event(&mut self, event: super::super::ink::Event) {
        if !self.revalidate_ink() {
            return;
        }
        let (Some(vault), Some(panel)) = (self.vault.as_ref(), self.ink.as_mut()) else {
            return;
        };
        match panel.update(vault, event) {
            super::super::ink::Effect::Close => self.back(),
            super::super::ink::Effect::OpenNote(note) => {
                self.open_note(note.document);
                self.open_ink(note.capture, None);
            }
            super::super::ink::Effect::Recognize(_) => {
                // Phone packaging has no Paddle executable/model configured.
                // Originals and their pending status travel by signed exchange.
                panel.message = "No local handwriting runtime is configured on this phone. Ink is saved and editable offline; recognize the exact retained pin on the configured desktop, then exchange its text and stroke mappings.".to_owned();
            }
            // The phone rereads the owning note when leaving the drawing.
            super::super::ink::Effect::NoteUpdated | super::super::ink::Effect::None => {}
        }
    }

    pub fn ink_writing(&self) -> bool {
        self.route == Route::Ink
            && self
                .ink
                .as_ref()
                .is_some_and(super::super::ink::Panel::writing)
    }

    /// Only the platform bridge may classify actual Stylus input. Emulated
    /// Iced touches are Finger with no pressure or tilt, through the canvas.
    pub fn ink_pointer(
        &mut self,
        phase: super::super::ink::PointerPhase,
        pointer: super::super::ink::PointerSample,
    ) {
        if self.route != Route::Ink {
            return;
        }
        let (Some(vault), Some(panel)) = (self.vault.as_ref(), self.ink.as_mut()) else {
            return;
        };
        panel.pointer(vault, phase, pointer);
    }

    /// Route one Iced finger through the actual ink canvas, keeping its
    /// pointer identity until release even when it leaves the canvas bounds.
    /// Finger input carries no pressure or tilt observations.
    pub fn route_touch(&mut self, event: &iced::touch::Event, time_ms: u64) -> bool {
        if self.route != Route::Ink {
            return false;
        }
        let (finger, position, phase) = match *event {
            iced::touch::Event::FingerPressed { id, position } => {
                (id, position, crate::shell::ink::PointerPhase::Down)
            }
            iced::touch::Event::FingerMoved { id, position } => {
                (id, position, crate::shell::ink::PointerPhase::Move)
            }
            iced::touch::Event::FingerLifted { id, position } => {
                (id, position, crate::shell::ink::PointerPhase::Up)
            }
            iced::touch::Event::FingerLost { id, position } => {
                (id, position, crate::shell::ink::PointerPhase::Cancel)
            }
        };
        let Some((_, bounds)) = self.ink_surface() else {
            return false;
        };
        let pointer = finger.0;
        let is_inside = bounds.contains(position);
        match self.ink_touch {
            Some(active) if active != pointer => return is_inside,
            Some(_) => {}
            None if phase != crate::shell::ink::PointerPhase::Down || !is_inside => return false,
            None => self.ink_touch = Some(pointer),
        }
        self.ink_pointer(
            phase,
            super::super::ink::PointerSample {
                pointer,
                input: mneme_notes::ink::Input::Finger,
                point: mneme_notes::ink::Point {
                    x: f64::from(position.x - bounds.x),
                    y: f64::from(position.y - bounds.y),
                },
                time_ms,
                pressure: None,
                tilt_x: None,
                tilt_y: None,
                is_eraser: false,
            },
        );
        if matches!(
            phase,
            crate::shell::ink::PointerPhase::Up | crate::shell::ink::PointerPhase::Cancel
        ) {
            self.ink_touch = None;
        }
        true
    }

    pub fn ink_surface(&self) -> Option<(String, iced::Rectangle)> {
        (self.route == Route::Ink).then_some(())?;
        self.ink.as_ref()?.pointer_surface()
    }

    pub fn ink_input_failed(&mut self, detail: &str) {
        self.ink_touch = None;
        if let Some(panel) = self.ink.as_mut() {
            panel.cancel_pointer();
            panel.message = format!(
                "{detail}. Finger/pointer drawing remains available without invented pen attributes."
            );
        }
    }

    /// JNI packets are bounded and session-fenced before any geometry changes.
    pub fn ink_packets(&mut self, json: &str) -> Result<bool, String> {
        if json.len() > 1024 * 1024 {
            return Err("native ink packet batch exceeds 1 MiB".to_owned());
        }
        let packets: Vec<super::super::ink::PointerPacket> =
            serde_json::from_str(json).map_err(|error| error.to_string())?;
        if packets.len() > 128 {
            return Err("native ink packet batch exceeds 128 samples".to_owned());
        }
        let Some((session, _)) = self.ink_surface() else {
            return Ok(false);
        };
        let mut has_changed = false;
        for packet in packets {
            if packet.session != session {
                continue;
            }
            if let Some(detail) = packet.detail
                && let Some(panel) = self.ink.as_mut()
            {
                panel.message = detail;
            }
            self.ink_pointer(packet.phase, packet.sample);
            has_changed = true;
        }
        Ok(has_changed)
    }

    pub fn revalidate_ink(&mut self) -> bool {
        let result = self
            .vault
            .as_ref()
            .zip(self.ink.as_ref())
            .map(|(vault, panel)| panel.session.revalidate(vault));
        if let Some(Err(error)) = result {
            self.ink = None;
            self.ink_touch = None;
            self.route = Route::List;
            self.routes.clear();
            self.controller = None;
            self.rendered.clear();
            self.status = Some(format!("Ink is no longer eligible: {error}"));
            return false;
        }
        true
    }

    /// Lifecycle cancellation drops only unfinished pointer samples. Every
    /// finalized gesture was already staged and committed independently.
    pub fn suspend_ink(&mut self) {
        self.ink_touch = None;
        if let Some(panel) = self.ink.as_mut() {
            panel.cancel_pointer();
        }
    }
}
