//! Native ink surface shared by desktop and phone. UI-owned navigation is
//! separate from retained page geometry and from JSON Canvas interchange.

mod canvas;
mod pointer;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Write,
    Erase,
    Select,
    Navigate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PointerPhase {
    Down,
    Move,
    Up,
    Cancel,
}

/// Canvas-relative coordinates and observed device facts, supplied by the
/// platform. Finger/mouse input must never carry invented pen attributes.
#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointerSample {
    pub pointer: u64,
    pub input: mneme_notes::ink::Input,
    pub point: mneme_notes::ink::Point,
    pub time_ms: u64,
    pub pressure: Option<f64>,
    pub tilt_x: Option<f64>,
    pub tilt_y: Option<f64>,
    /// The stylus's eraser end: it erases while the writing tool is chosen.
    #[serde(default)]
    pub is_eraser: bool,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointerPacket {
    pub session: String,
    pub phase: PointerPhase,
    pub sample: PointerSample,
    pub detail: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Event {
    Close,
    Mode(Mode),
    Pen(mneme_notes::ink::Pen),
    Color([u8; 4]),
    Width(f64),
    Page(usize),
    Layer(usize),
    Viewport(mneme_notes::ink::Viewport),
    Zoom(f64),
    Stroke {
        input: mneme_notes::ink::Input,
        samples: Vec<mneme_notes::ink::Sample>,
    },
    Erase(Vec<mneme_notes::ink::Point>),
    Select(crate::model::media::ink::raster::Rect),
    Move {
        dx: f64,
        dy: f64,
    },
    Undo,
    Redo,
    Save,
    Recover(crate::model::views::persistence::DraftCandidate),
    RecoverCopy(crate::model::views::persistence::DraftCandidate),
    Recognize,
    Reprocess,
    Review,
    History,
    LinkLatest,
    OpenRevision(mneme_core::SourcePin),
}

#[derive(Clone, Debug)]
pub enum Effect {
    None,
    Close,
    Recognize(crate::model::media::ink::raster::Selection),
    OpenNote(crate::model::media::ink::Note),
    /// The owning note now links the saved drawing.
    NoteUpdated,
}

#[derive(Debug)]
pub struct Panel {
    pub session: crate::model::media::ink::Session,
    pub viewport: mneme_notes::ink::Viewport,
    pub page: usize,
    pub layer: usize,
    pub mode: Mode,
    pub pen: mneme_notes::ink::Pen,
    pub color: [u8; 4],
    pub width: f64,
    pub selected: Vec<String>,
    pub message: String,
    pub recoveries: Vec<crate::model::media::ink::Recovery>,
    pub history: Vec<mneme_core::SourcePin>,
    pub read_only: bool,
    review: Option<crate::model::media::Medium>,
    native: Option<pointer::Gesture>,
    input_session: String,
    input_epoch: u64,
    canvas_bounds: std::cell::Cell<Option<iced::Rectangle>>,
}

impl Panel {
    pub fn open(
        vault: &crate::notes::Vault,
        note: mneme_core::RecordId,
        pin: mneme_core::SourcePin,
    ) -> Result<Self, crate::model::UiError> {
        let session = crate::model::media::ink::Session::open(vault, note, pin)?;
        let (recoveries, recovery_notice) = match session.recoveries(vault) {
            Ok(recoveries) => (recoveries, String::new()),
            Err(error) => (
                Vec::new(),
                format!(" Recovery inventory unavailable: {error}. Artifacts were left unchanged."),
            ),
        };
        let latest = vault.latest_ink(pin.source())?;
        let is_read_only = latest != pin;
        Ok(Self {
            session,
            viewport: mneme_notes::ink::Viewport {
                scale: 0.6,
                origin: mneme_notes::ink::Point { x: 16.0, y: 16.0 },
            },
            page: 0,
            layer: 0,
            mode: Mode::Write,
            pen: mneme_notes::ink::Pen::Pen,
            color: [25, 35, 55, 255],
            width: 2.5,
            selected: Vec::new(),
            recoveries,
            history: Vec::new(),
            native: None,
            read_only: is_read_only,
            review: None,
            input_session: mneme_store::payload::random_hex(16)?,
            input_epoch: 0,
            canvas_bounds: std::cell::Cell::new(None),
            message: if is_read_only {
                format!(
                    "Exact historical revision; editing disabled. Latest retained ink is {}. Old text and citations remain here.{recovery_notice}",
                    crate::model::media::ink::target(latest)
                )
            } else {
                format!(
                    "Editable original · finalized gestures save independently of recognition · pressure/tilt absent unless reported by a real stylus.{recovery_notice}"
                )
            },
        })
    }

    pub fn focus(&mut self, location: Option<&mneme_core::MediaLocation>) {
        if let Some(mneme_core::MediaLocation::InkStrokes {
            page,
            layer,
            strokes,
        }) = location
            && let Some((page_index, original)) = self
                .session
                .editor
                .document()
                .pages
                .iter()
                .enumerate()
                .find(|(index, _)| u32::try_from(*index).ok() == Some(*page))
            && let Some(layer_index) = original.layers.iter().position(|item| item.id == *layer)
        {
            self.page = page_index;
            self.layer = layer_index;
            self.selected = strokes.clone();
            self.mode = Mode::Select;
            if let Some(bounds) = self.selection_bounds() {
                self.viewport.origin = mneme_notes::ink::Point {
                    x: 24.0 - bounds.x * self.viewport.scale,
                    y: 24.0 - bounds.y * self.viewport.scale,
                };
            }
        }
    }

    pub fn writing(&self) -> bool {
        !self.read_only && self.mode != Mode::Navigate
    }

    pub fn cancel_pointer(&mut self) {
        self.native = None;
        self.input_epoch = self.input_epoch.saturating_add(1);
    }

    /// The bridge receives the actual canvas layout, never a guessed toolbar
    /// height. The session key fences queued native input after route changes.
    pub fn pointer_surface(&self) -> Option<(String, iced::Rectangle)> {
        self.canvas_bounds.get().map(|bounds| {
            (
                format!("{}:{}", self.input_session, self.input_epoch),
                bounds,
            )
        })
    }

    pub fn selection(&self) -> Option<crate::model::media::ink::raster::Selection> {
        let page = self.session.editor.document().pages.get(self.page)?;
        let layer = page.layers.get(self.layer)?;
        let region = self
            .selection_bounds()
            .unwrap_or(crate::model::media::ink::raster::Rect {
                x: 0.0,
                y: 0.0,
                width: page.frame.width,
                height: page.frame.height,
            });
        Some(crate::model::media::ink::raster::Selection {
            page: u32::try_from(self.page).ok()?,
            layer: layer.id.clone(),
            region,
        })
    }

    fn selection_bounds(&self) -> Option<crate::model::media::ink::raster::Rect> {
        let page = self.session.editor.document().pages.get(self.page)?;
        let layer = page.layers.get(self.layer)?;
        let mut bounds: Option<mneme_notes::ink::Bounds> = None;
        for stroke in &layer.strokes {
            if !self.selected.contains(&stroke.id) {
                continue;
            }
            let next = stroke.bounds()?;
            bounds = Some(bounds.map_or(next, |old| {
                let x = old.x.min(next.x);
                let y = old.y.min(next.y);
                mneme_notes::ink::Bounds {
                    x,
                    y,
                    width: (old.x + old.width).max(next.x + next.width) - x,
                    height: (old.y + old.height).max(next.y + next.height) - y,
                }
            }));
        }
        bounds.map(|bounds| {
            let x = (bounds.x - 2.0).max(0.0);
            let y = (bounds.y - 2.0).max(0.0);
            crate::model::media::ink::raster::Rect {
                x,
                y,
                width: (bounds.x + bounds.width + 2.0).min(page.frame.width) - x,
                height: (bounds.y + bounds.height + 2.0).min(page.frame.height) - y,
            }
        })
    }

    pub fn update(&mut self, vault: &crate::notes::Vault, event: Event) -> Effect {
        match self.try_update(vault, event) {
            Ok(effect) => effect,
            Err(error) => {
                self.message = format!(
                    "Ink action refused; finalized input remains in this session or its recoverable draft: {error}"
                );
                Effect::None
            }
        }
    }

    fn try_update(
        &mut self,
        vault: &crate::notes::Vault,
        event: Event,
    ) -> Result<Effect, crate::model::UiError> {
        match event {
            Event::Close => Ok(Effect::Close),
            Event::Mode(mode) => {
                self.choose_mode(mode);
                Ok(Effect::None)
            }
            Event::Pen(pen) => {
                self.choose_pen(pen);
                Ok(Effect::None)
            }
            Event::Color(color) => {
                self.choose_color(color);
                Ok(Effect::None)
            }
            Event::Width(width) => self.choose_width(width),
            Event::Page(page) => self.choose_page(page),
            Event::Layer(layer) => self.choose_layer(layer),
            Event::Viewport(viewport) => {
                self.choose_viewport(viewport);
                Ok(Effect::None)
            }
            Event::Zoom(factor) => {
                self.choose_zoom(factor);
                Ok(Effect::None)
            }
            Event::Select(region) => {
                self.choose_region(region);
                Ok(Effect::None)
            }
            Event::Recognize | Event::Reprocess => self.recognize(),
            Event::Review => self.show_review(vault),
            Event::History => self.load_history(vault),
            Event::LinkLatest => self.link_latest(vault),
            Event::OpenRevision(pin) => self.open_revision(vault, pin),
            Event::Recover(candidate) => self.recover(vault, &candidate),
            Event::RecoverCopy(candidate) => self.recover_copy(vault, &candidate),
            Event::Stroke { input, samples } => {
                self.begin_edit()?;
                self.add_stroke(vault, input, samples)
            }
            Event::Erase(points) => {
                self.begin_edit()?;
                self.erase_at(vault, &points)
            }
            Event::Move { dx, dy } => {
                self.begin_edit()?;
                self.move_selection(vault, dx, dy)
            }
            Event::Undo => {
                self.begin_edit()?;
                self.cancel_pointer();
                self.undo(vault)
            }
            Event::Redo => {
                self.begin_edit()?;
                self.cancel_pointer();
                self.redo(vault)
            }
            Event::Save => {
                self.begin_edit()?;
                self.cancel_pointer();
                self.save(vault)
            }
        }
    }

    /// Every mutating event first ends the native gesture in flight: the pen
    /// state it started under no longer describes what arrives next.
    fn choose_mode(&mut self, mode: Mode) {
        self.cancel_pointer();
        self.mode = mode;
    }

    fn choose_pen(&mut self, pen: mneme_notes::ink::Pen) {
        self.cancel_pointer();
        self.pen = pen;
        self.color[3] = if pen == mneme_notes::ink::Pen::Highlighter {
            80
        } else {
            255
        };
    }

    fn choose_color(&mut self, mut color: [u8; 4]) {
        self.cancel_pointer();
        color[3] = if self.pen == mneme_notes::ink::Pen::Highlighter {
            80
        } else {
            color[3]
        };
        self.color = color;
    }

    fn choose_width(&mut self, width: f64) -> Result<Effect, crate::model::UiError> {
        if !width.is_finite() || !(0.25..=32.0).contains(&width) {
            return Err(crate::model::UiError::State(
                "pen width must be finite and between 0.25 and 32 page units".to_owned(),
            ));
        }
        self.cancel_pointer();
        self.width = width;
        Ok(Effect::None)
    }

    fn choose_page(&mut self, page: usize) -> Result<Effect, crate::model::UiError> {
        if page >= self.session.editor.document().pages.len() {
            return Err(crate::model::UiError::State(
                "page or layer no longer exists".to_owned(),
            ));
        }
        self.cancel_pointer();
        self.page = page;
        self.layer = 0;
        self.selected.clear();
        Ok(Effect::None)
    }

    fn choose_layer(&mut self, layer: usize) -> Result<Effect, crate::model::UiError> {
        let is_present = self
            .session
            .editor
            .document()
            .pages
            .get(self.page)
            .is_some_and(|page| layer < page.layers.len());
        if !is_present {
            return Err(crate::model::UiError::State(
                "page or layer no longer exists".to_owned(),
            ));
        }
        self.cancel_pointer();
        self.layer = layer;
        self.selected.clear();
        Ok(Effect::None)
    }

    fn choose_viewport(&mut self, viewport: mneme_notes::ink::Viewport) {
        if viewport
            .to_page(mneme_notes::ink::Point { x: 0.0, y: 0.0 })
            .is_none()
        {
            return;
        }
        if self.mode != Mode::Navigate && !self.read_only {
            self.cancel_pointer();
        }
        self.viewport = viewport;
    }

    fn choose_zoom(&mut self, factor: f64) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        self.cancel_pointer();
        self.viewport.scale = (self.viewport.scale * factor).clamp(0.1, 8.0);
    }

    fn choose_region(&mut self, region: crate::model::media::ink::raster::Rect) {
        let layer = &self.session.editor.document().pages[self.page].layers[self.layer];
        self.selected = layer
            .strokes
            .iter()
            .filter(|stroke| {
                stroke
                    .bounds()
                    .is_some_and(|bounds| bounds.intersects(region.bounds()))
            })
            .map(|stroke| stroke.id.clone())
            .collect();
    }

    fn recognize(&self) -> Result<Effect, crate::model::UiError> {
        self.selection()
            .map(Effect::Recognize)
            .ok_or_else(|| crate::model::UiError::State("no ink selection".to_owned()))
    }

    fn show_review(
        &mut self,
        vault: &crate::notes::Vault,
    ) -> Result<Effect, crate::model::UiError> {
        self.review = Some(vault.capture_review(self.session.pin)?);
        Ok(Effect::None)
    }

    fn load_history(
        &mut self,
        vault: &crate::notes::Vault,
    ) -> Result<Effect, crate::model::UiError> {
        let history = vault.ink_history(self.session.pin.source())?;
        self.history = history.pins;
        if history.has_more {
            self.message = "Retained history limited to the newest 256 revisions; older exact pins remain addressable.".to_owned();
        }
        Ok(Effect::None)
    }

    fn link_latest(
        &mut self,
        vault: &crate::notes::Vault,
    ) -> Result<Effect, crate::model::UiError> {
        let saved = self.session.link_latest(vault)?;
        self.cancel_pointer();
        self.read_only = false;
        self.page = 0;
        self.layer = 0;
        self.selected.clear();
        Ok(self.record_saved(saved))
    }

    fn open_revision(
        &mut self,
        vault: &crate::notes::Vault,
        pin: mneme_core::SourcePin,
    ) -> Result<Effect, crate::model::UiError> {
        let drawing = vault.ink_document(pin)?;
        if pin.source() != self.session.pin.source() {
            return Err(crate::model::UiError::Denied);
        }
        self.session.editor =
            mneme_notes::ink::Editor::new(drawing).map_err(crate::model::UiError::State)?;
        self.cancel_pointer();
        self.session.pin = pin;
        self.read_only = true;
        self.page = 0;
        self.layer = 0;
        self.selected.clear();
        self.review = Some(vault.capture_review(pin)?);
        self.message = format!(
            "Exact retained revision {} · read-only; old recognition maps remain here",
            crate::model::media::ink::target(pin)
        );
        Ok(Effect::None)
    }

    fn recover(
        &mut self,
        vault: &crate::notes::Vault,
        candidate: &crate::model::views::persistence::DraftCandidate,
    ) -> Result<Effect, crate::model::UiError> {
        let saved = self.session.recover(vault, candidate)?;
        self.cancel_pointer();
        self.page = 0;
        self.layer = 0;
        self.selected.clear();
        self.read_only = false;
        Ok(self.record_saved(saved))
    }

    fn recover_copy(
        &self,
        vault: &crate::notes::Vault,
        candidate: &crate::model::views::persistence::DraftCandidate,
    ) -> Result<Effect, crate::model::UiError> {
        self.session
            .recover_as_copy(vault, candidate)
            .map(Effect::OpenNote)
    }

    /// Editing a historical revision is refused before any canvas state moves;
    /// only the note's current embedded revision accepts input.
    fn begin_edit(&self) -> Result<(), crate::model::UiError> {
        if self.read_only {
            return Err(crate::model::UiError::Conflict(
                "historical ink is read-only; open the current embedded revision before editing"
                    .to_owned(),
            ));
        }
        Ok(())
    }

    /// A committed edit reports the session's own outcome and drops the
    /// exact-revision review, which described the revision it replaced.
    fn record_saved(&mut self, saved: crate::model::media::ink::Saved) -> Effect {
        self.message = saved.message;
        self.review = None;
        if saved.note_updated {
            Effect::NoteUpdated
        } else {
            Effect::None
        }
    }

    /// The ids an edit addresses: this session's open page and layer.
    fn active_address(&self) -> (String, String) {
        let page = &self.session.editor.document().pages[self.page];
        (page.id.clone(), page.layers[self.layer].id.clone())
    }

    fn add_stroke(
        &mut self,
        vault: &crate::notes::Vault,
        input: mneme_notes::ink::Input,
        samples: Vec<mneme_notes::ink::Sample>,
    ) -> Result<Effect, crate::model::UiError> {
        let (page_id, layer_id) = self.active_address();
        let stroke = mneme_notes::ink::Stroke {
            id: mneme_store::payload::random_hex(16)?,
            pen: self.pen,
            input,
            color: self.color,
            width: self.width,
            offset: mneme_notes::ink::Point { x: 0.0, y: 0.0 },
            samples,
        };
        let saved = self.session.apply(
            vault,
            mneme_notes::ink::Change::Add {
                page: page_id,
                layer: layer_id,
                stroke,
            },
        )?;
        Ok(self.record_saved(saved))
    }

    fn erase_at(
        &mut self,
        vault: &crate::notes::Vault,
        points: &[mneme_notes::ink::Point],
    ) -> Result<Effect, crate::model::UiError> {
        let layer = &self.session.editor.document().pages[self.page].layers[self.layer];
        let ids: Vec<_> = layer
            .strokes
            .iter()
            .filter(|stroke| canvas::erases(stroke, points, 8.0 / self.viewport.scale))
            .map(|stroke| stroke.id.clone())
            .collect();
        if ids.is_empty() {
            return Ok(Effect::None);
        }
        let (page_id, layer_id) = self.active_address();
        let saved = self.session.apply(
            vault,
            mneme_notes::ink::Change::Remove {
                page: page_id,
                layer: layer_id,
                ids,
            },
        )?;
        Ok(self.record_saved(saved))
    }

    fn move_selection(
        &mut self,
        vault: &crate::notes::Vault,
        dx: f64,
        dy: f64,
    ) -> Result<Effect, crate::model::UiError> {
        if self.selected.is_empty() {
            return Ok(Effect::None);
        }
        let ids = self.selected.clone();
        let (page_id, layer_id) = self.active_address();
        let saved = self.session.apply(
            vault,
            mneme_notes::ink::Change::Move {
                page: page_id,
                layer: layer_id,
                ids,
                dx,
                dy,
            },
        )?;
        Ok(self.record_saved(saved))
    }

    fn undo(&mut self, vault: &crate::notes::Vault) -> Result<Effect, crate::model::UiError> {
        let Some(saved) = self.session.undo(vault)? else {
            return Ok(Effect::None);
        };
        Ok(self.record_saved(saved))
    }

    fn redo(&mut self, vault: &crate::notes::Vault) -> Result<Effect, crate::model::UiError> {
        let Some(saved) = self.session.redo(vault)? else {
            return Ok(Effect::None);
        };
        Ok(self.record_saved(saved))
    }

    fn save(&mut self, vault: &crate::notes::Vault) -> Result<Effect, crate::model::UiError> {
        let saved = self.session.save(vault)?;
        Ok(self.record_saved(saved))
    }

    pub fn view(&self) -> iced::Element<'_, Event> {
        let drawing = iced::widget::canvas(canvas::Program { panel: self })
            .width(iced::Length::Fill)
            .height(iced::Length::Fill);
        // The status and message sit below the canvas. A message that wraps to
        // more or fewer lines (the saved pin, a refusal) then changes only the
        // canvas height, never its top, so the page does not shift under the
        // pen between one stroke and the next.
        let mut column = iced::widget::column![
            self.tool_strip(),
            self.brush_strip(),
            self.page_strip(),
            iced::widget::container(drawing)
                .clip(true)
                .height(iced::Length::Fill),
            iced::widget::text(self.status()).size(12),
            iced::widget::text(&self.message).size(12),
        ]
        .spacing(6);
        if let Some(panel) = self.history_panel() {
            column = column.push(panel);
        }
        if let Some(panel) = self.review_panel() {
            column = column.push(panel);
        }
        column.into()
    }

    fn tool_strip(&self) -> iced::Element<'_, Event> {
        let button = |label: &'static str, event: Event| {
            iced::widget::button(label)
                .on_press(event)
                .style(crate::design::secondary_button)
        };
        iced::widget::row![
            button("Write", Event::Mode(Mode::Write)),
            button("Erase", Event::Mode(Mode::Erase)),
            button("Select / move", Event::Mode(Mode::Select)),
            button("Navigate", Event::Mode(Mode::Navigate)),
            button("Undo", Event::Undo),
            button("Redo", Event::Redo),
            button("Save", Event::Save),
            button("−", Event::Zoom(1.0 / 1.25)),
            button("+", Event::Zoom(1.25)),
            button("Recognize / retry selection", Event::Recognize),
            button("Reprocess selection", Event::Reprocess),
            button("Text of this revision", Event::Review),
            button("History", Event::History),
            button("Use saved latest ink", Event::LinkLatest),
            button("Back to notes", Event::Close),
        ]
        .spacing(4)
        .wrap()
        .into()
    }

    fn brush_strip(&self) -> iced::Element<'_, Event> {
        let button = |label: &'static str, event: Event| {
            iced::widget::button(label)
                .on_press(event)
                .style(crate::design::secondary_button)
        };
        iced::widget::row![
            button("Pen", Event::Pen(mneme_notes::ink::Pen::Pen)),
            button("Pencil", Event::Pen(mneme_notes::ink::Pen::Pencil)),
            button(
                "Highlighter",
                Event::Pen(mneme_notes::ink::Pen::Highlighter)
            ),
            button("Black", Event::Color([25, 35, 55, 255])),
            button("Blue", Event::Color([25, 75, 190, 255])),
            button("Red", Event::Color([185, 35, 45, 255])),
            button("Fine", Event::Width(1.5)),
            button("Medium", Event::Width(3.0)),
            button("Broad", Event::Width(8.0)),
        ]
        .spacing(4)
        .wrap()
        .into()
    }

    /// Pages and layers share one strip: a page button addresses a page, and
    /// the layer buttons that follow address layers of the open page.
    fn page_strip(&self) -> iced::Element<'_, Event> {
        let mut pages = iced::widget::row![].spacing(4);
        for (index, page) in self.session.editor.document().pages.iter().enumerate() {
            pages = pages.push(
                iced::widget::button(iced::widget::text(format!(
                    "Page {} ({})",
                    index + 1,
                    page.id
                )))
                .on_press(Event::Page(index)),
            );
        }
        for (index, layer) in self.session.editor.document().pages[self.page]
            .layers
            .iter()
            .enumerate()
        {
            pages = pages.push(
                iced::widget::button(iced::widget::text(format!("Layer {}", layer.id)))
                    .on_press(Event::Layer(index)),
            );
        }
        pages.wrap().into()
    }

    fn status(&self) -> String {
        format!(
            "{:?} · {:?} · width {} · {} selected · {}",
            self.mode,
            self.pen,
            self.width,
            self.selected.len(),
            crate::model::media::ink::target(self.session.pin)
        )
    }

    /// Recoverable finalized strokes and retained exact revisions, offered only
    /// when the session actually has one.
    fn history_panel(&self) -> Option<iced::Element<'_, Event>> {
        if self.recoveries.is_empty() && self.history.is_empty() {
            return None;
        }
        let mut history = iced::widget::column![].spacing(3);
        for recovery in &self.recoveries {
            history = history.push(
                iced::widget::button(iced::widget::text(format!(
                    "Recover {} finalized strokes from {}",
                    recovery.strokes,
                    recovery.candidate.path().display()
                )))
                .on_press(Event::Recover(recovery.candidate.clone())),
            );
            history = history.push(
                iced::widget::button("Recover as a separate ink note")
                    .on_press(Event::RecoverCopy(recovery.candidate.clone())),
            );
        }
        for pin in &self.history {
            history = history.push(
                iced::widget::button(iced::widget::text(crate::model::media::ink::target(*pin)))
                    .on_press(Event::OpenRevision(*pin)),
            );
        }
        Some(iced::widget::scrollable(history).height(120).into())
    }

    /// Machine readings of the revision on screen, with corrections marked as
    /// human. They are review evidence, never accepted text.
    fn review_panel(&self) -> Option<iced::Element<'_, Event>> {
        let review = self.review.as_ref()?;
        let mut texts = iced::widget::column![iced::widget::text("Exact-revision recognition history · corrections are made in the shared Media review · machine text is not an accepted claim")].spacing(4);
        for text in review.selected.iter().chain(&review.alternatives) {
            let status = if text.is_corrected {
                "Human correction"
            } else {
                "Machine reading"
            };
            texts = texts.push(if text.page.is_some() {
                iced::widget::text(status)
            } else {
                iced::widget::text(format!(
                    "{status} · coverage {}/{}",
                    text.coverage.0, text.coverage.1
                ))
            });
            texts = texts.push(iced::widget::text(match text.content.as_deref() {
                Ok("") if !text.is_corrected => crate::model::media::NO_READABLE_INK,
                Ok(content) => content,
                Err(reason) => reason.as_str(),
            }));
            if let Some(page) = &text.page {
                for line in crate::model::media::ink_page_report(page) {
                    texts = texts.push(iced::widget::text(line));
                }
            }
            for segment in &text.segments {
                if let Some(block) = &segment.block {
                    texts = texts.push(iced::widget::text(format!(
                        "{:?} · {} · order {:?}: {}",
                        block.reading(),
                        block.label(),
                        block.order(),
                        segment.text
                    )));
                }
            }
            texts = texts.push(iced::widget::text(&text.model));
        }
        if review.selected.is_empty() && review.alternatives.is_empty() {
            texts = texts.push(iced::widget::text("No recognized text for this exact original revision. Other revisions were not substituted."));
        }
        Some(iced::widget::scrollable(texts).height(160).into())
    }
}
