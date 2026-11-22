use super::*;

#[derive(Debug)]
enum Drag {
    Draw {
        input: mneme_notes::ink::Input,
        samples: Vec<mneme_notes::ink::Sample>,
    },
    Erase(Vec<mneme_notes::ink::Point>),
    Select {
        start: mneme_notes::ink::Point,
        end: mneme_notes::ink::Point,
    },
    Move {
        start: mneme_notes::ink::Point,
        end: mneme_notes::ink::Point,
    },
    Pan {
        start: mneme_notes::ink::Point,
        origin: mneme_notes::ink::Point,
    },
}

#[derive(Debug, Default)]
pub struct State {
    epoch: u64,
    drag: Option<Drag>,
    finger: Option<iced::touch::Finger>,
    started: Option<std::time::Instant>,
    overflow: bool,
}

pub struct Program<'a> {
    pub panel: &'a Panel,
}

pub(super) fn touches(
    stroke: &mneme_notes::ink::Stroke,
    point: mneme_notes::ink::Point,
    radius: f64,
) -> bool {
    let translated = |sample: &mneme_notes::ink::Sample| mneme_notes::ink::Point {
        x: sample.point.x + stroke.offset.x,
        y: sample.point.y + stroke.offset.y,
    };
    let Some(first) = stroke.samples.first() else {
        return false;
    };
    let mut last = translated(first);
    let radius = radius + stroke.width / 2.0;
    for sample in &stroke.samples {
        let next = translated(sample);
        let dx = next.x - last.x;
        let dy = next.y - last.y;
        let length = dx * dx + dy * dy;
        let t = if length == 0.0 {
            0.0
        } else {
            ((point.x - last.x) * dx + (point.y - last.y) * dy) / length
        }
        .clamp(0.0, 1.0);
        if (point.x - last.x - t * dx).hypot(point.y - last.y - t * dy) <= radius {
            return true;
        }
        last = next;
    }
    false
}

/// Whole-stroke erasure tests the swept pointer path, not just sampled
/// contacts: a fast drag still erases a stroke between two pointer events.
pub(super) fn erases(
    stroke: &mneme_notes::ink::Stroke,
    path: &[mneme_notes::ink::Point],
    radius: f64,
) -> bool {
    if path.iter().any(|point| touches(stroke, *point, radius)) {
        return true;
    }
    let radius = radius + stroke.width / 2.0;
    for pair in path.windows(2) {
        let [from, to] = [pair[0], pair[1]];
        for samples in stroke.samples.windows(2) {
            let a = mneme_notes::ink::Point {
                x: samples[0].point.x + stroke.offset.x,
                y: samples[0].point.y + stroke.offset.y,
            };
            let b = mneme_notes::ink::Point {
                x: samples[1].point.x + stroke.offset.x,
                y: samples[1].point.y + stroke.offset.y,
            };
            let dx = to.x - from.x;
            let dy = to.y - from.y;
            let ex = b.x - a.x;
            let ey = b.y - a.y;
            let cross = dx * ey - dy * ex;
            if cross != 0.0 {
                let along = ((a.x - from.x) * ey - (a.y - from.y) * ex) / cross;
                let other = ((a.x - from.x) * dy - (a.y - from.y) * dx) / cross;
                if (0.0..=1.0).contains(&along) && (0.0..=1.0).contains(&other) {
                    return true;
                }
            }
            let distance = |point: mneme_notes::ink::Point,
                            start: mneme_notes::ink::Point,
                            end: mneme_notes::ink::Point| {
                let dx = end.x - start.x;
                let dy = end.y - start.y;
                let length = dx * dx + dy * dy;
                let t = if length == 0.0 {
                    0.0
                } else {
                    ((point.x - start.x) * dx + (point.y - start.y) * dy) / length
                }
                .clamp(0.0, 1.0);
                (point.x - start.x - t * dx).hypot(point.y - start.y - t * dy)
            };
            if distance(a, from, to).min(distance(b, from, to)) <= radius {
                return true;
            }
        }
    }
    false
}

impl Program<'_> {
    #[allow(unknown_lints, ambient_clock)] // a live stroke stamps its first sample from the gesture clock
    fn down(
        &self,
        state: &mut State,
        screen: mneme_notes::ink::Point,
        input: mneme_notes::ink::Input,
    ) -> Option<iced::widget::Action<Event>> {
        if state.drag.is_some() {
            return Some(iced::widget::Action::capture());
        }
        let point = self.panel.viewport.to_page(screen)?;
        let page = &self.panel.session.editor.document().pages[self.panel.page];
        state.started = Some(std::time::Instant::now());
        state.overflow = false;
        state.drag = Some(
            if self.panel.mode == Mode::Navigate || self.panel.read_only {
                Drag::Pan {
                    start: screen,
                    origin: self.panel.viewport.origin,
                }
            } else {
                if !page.frame.contains(point) {
                    return None;
                }
                match self.panel.mode {
                    Mode::Write => Drag::Draw {
                        input,
                        samples: vec![mneme_notes::ink::Sample {
                            point,
                            time_ms: 0,
                            pressure: None,
                            tilt_x: None,
                            tilt_y: None,
                        }],
                    },
                    Mode::Erase => Drag::Erase(vec![point]),
                    Mode::Select => {
                        let layer = &page.layers[self.panel.layer];
                        if layer.strokes.iter().any(|stroke| {
                            self.panel.selected.contains(&stroke.id)
                                && touches(stroke, point, 6.0 / self.panel.viewport.scale)
                        }) {
                            Drag::Move {
                                start: point,
                                end: point,
                            }
                        } else {
                            Drag::Select {
                                start: point,
                                end: point,
                            }
                        }
                    }
                    Mode::Navigate => return None,
                }
            },
        );
        Some(iced::widget::Action::request_redraw().and_capture())
    }

    #[allow(unknown_lints, ambient_clock)] // stroke samples carry their own elapsed-gesture timing
    fn moved(
        &self,
        state: &mut State,
        screen: mneme_notes::ink::Point,
    ) -> Option<iced::widget::Action<Event>> {
        let point = self.panel.viewport.to_page(screen)?;
        // Sample timing is gesture metadata: a gesture whose elapsed duration
        // does not fit in `u64` milliseconds outlived any representable stroke,
        // so the stroke is refused (like the sample-count bound below) instead
        // of being stamped with a sentinel time.
        let elapsed = state.started.map_or(Some(0), |start| {
            u64::try_from(start.elapsed().as_millis()).ok()
        });
        match state.drag.as_mut()? {
            Drag::Draw { samples, .. } => {
                let Some(elapsed) = elapsed else {
                    state.overflow = true;
                    return Some(iced::widget::Action::request_redraw().and_capture());
                };
                if self.panel.session.editor.document().pages[self.panel.page]
                    .frame
                    .contains(point)
                {
                    if samples.len() < mneme_notes::ink::MAX_SAMPLES {
                        samples.push(mneme_notes::ink::Sample {
                            point,
                            time_ms: elapsed,
                            pressure: None,
                            tilt_x: None,
                            tilt_y: None,
                        });
                    } else {
                        state.overflow = true;
                    }
                }
            }
            Drag::Erase(points) => {
                if points.len() < mneme_notes::ink::MAX_SAMPLES {
                    points.push(point);
                }
            }
            Drag::Select { end, .. } | Drag::Move { end, .. } => *end = point,
            Drag::Pan { start, origin } => {
                return Some(
                    iced::widget::Action::publish(Event::Viewport(mneme_notes::ink::Viewport {
                        scale: self.panel.viewport.scale,
                        origin: mneme_notes::ink::Point {
                            x: origin.x + screen.x - start.x,
                            y: origin.y + screen.y - start.y,
                        },
                    }))
                    .and_capture(),
                );
            }
        }
        Some(iced::widget::Action::request_redraw().and_capture())
    }

    fn up(&self, state: &mut State) -> Option<iced::widget::Action<Event>> {
        state.finger = None;
        let event = match state.drag.take()? {
            Drag::Draw { input, samples } => {
                // A bound is a visible refusal, not silently truncated geometry.
                if state.overflow {
                    return Some(
                        iced::widget::Action::publish(Event::Stroke {
                            input,
                            samples: Vec::new(),
                        })
                        .and_capture(),
                    );
                }
                Event::Stroke { input, samples }
            }
            Drag::Erase(points) => Event::Erase(points),
            Drag::Select { start, end } => Event::Select(crate::model::media::ink::raster::Rect {
                x: start.x.min(end.x),
                y: start.y.min(end.y),
                width: (start.x - end.x).abs(),
                height: (start.y - end.y).abs(),
            }),
            Drag::Move { start, end } => Event::Move {
                dx: end.x - start.x,
                dy: end.y - start.y,
            },
            Drag::Pan { .. } => return Some(iced::widget::Action::request_redraw().and_capture()),
        };
        Some(iced::widget::Action::publish(event).and_capture())
    }
}

impl iced::widget::canvas::Program<Event> for Program<'_> {
    type State = State;

    fn update(
        &self,
        state: &mut State,
        event: &iced::widget::canvas::Event,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Option<iced::widget::Action<Event>> {
        if state.epoch != self.panel.input_epoch {
            *state = State {
                epoch: self.panel.input_epoch,
                ..State::default()
            };
        }
        match event {
            iced::widget::canvas::Event::Touch(touch) => self.touch_event(state, touch, bounds),
            iced::widget::canvas::Event::Mouse(mouse) => {
                self.mouse_event(state, mouse, bounds, cursor)
            }
            iced::widget::canvas::Event::Keyboard(_keyboard) => None,
            iced::widget::canvas::Event::Window(_window) => None,
            iced::widget::canvas::Event::InputMethod(_input_method) => None,
        }
    }

    fn draw(
        &self,
        state: &State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        let empty = State::default();
        let state = if state.epoch == self.panel.input_epoch {
            state
        } else {
            &empty
        };
        let mut frame = self.bounded_frame(renderer, bounds);
        self.paint_sheet(&mut frame);
        self.paint_strokes(&mut frame, state);
        self.paint_drafts(&mut frame, state);
        vec![frame.into_geometry()]
    }
}

impl Program<'_> {
    /// Touch claims one finger at a time; events about any other finger leave
    /// the widget untouched.
    fn touch_event(
        &self,
        state: &mut State,
        touch: &iced::touch::Event,
        bounds: iced::Rectangle,
    ) -> Option<iced::widget::Action<Event>> {
        match *touch {
            iced::touch::Event::FingerPressed { id, position }
                if bounds.contains(position) && state.finger.is_none() =>
            {
                state.finger = Some(id);
                self.down(
                    state,
                    local(position, bounds),
                    mneme_notes::ink::Input::Finger,
                )
            }
            iced::touch::Event::FingerMoved { id, position } if state.finger == Some(id) => {
                self.moved(state, local(position, bounds))
            }
            iced::touch::Event::FingerLifted { id, .. } if state.finger == Some(id) => {
                self.up(state)
            }
            iced::touch::Event::FingerLost { id, .. } if state.finger == Some(id) => {
                state.drag = None;
                state.finger = None;
                Some(iced::widget::Action::request_redraw().and_capture())
            }
            iced::touch::Event::FingerPressed { .. } => None,
            iced::touch::Event::FingerMoved { .. } => None,
            iced::touch::Event::FingerLifted { .. } => None,
            iced::touch::Event::FingerLost { .. } => None,
        }
    }

    /// Only the left button draws; motion still reaches an open drag, and the
    /// wheel zooms whenever the pointer is over the canvas.
    fn mouse_event(
        &self,
        state: &mut State,
        mouse: &iced::mouse::Event,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Option<iced::widget::Action<Event>> {
        match *mouse {
            iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left) => {
                let position = cursor.position_in(bounds)?;
                self.down(
                    state,
                    widget_point(position),
                    mneme_notes::ink::Input::Mouse,
                )
            }
            iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left) => self.up(state),
            iced::mouse::Event::CursorMoved { position } if state.drag.is_some() => {
                self.moved(state, local(position, bounds))
            }
            iced::mouse::Event::WheelScrolled { delta } if cursor.position_in(bounds).is_some() => {
                self.wheel(delta, cursor, bounds)
            }
            iced::mouse::Event::CursorEntered => None,
            iced::mouse::Event::CursorLeft => None,
            iced::mouse::Event::CursorMoved { .. } => None,
            iced::mouse::Event::ButtonPressed(_) => None,
            iced::mouse::Event::ButtonReleased(_) => None,
            iced::mouse::Event::WheelScrolled { .. } => None,
        }
    }

    /// Zoom keeps the page point under the pointer fixed.
    fn wheel(
        &self,
        delta: iced::mouse::ScrollDelta,
        cursor: iced::mouse::Cursor,
        bounds: iced::Rectangle,
    ) -> Option<iced::widget::Action<Event>> {
        let lines = match delta {
            iced::mouse::ScrollDelta::Lines { y, .. } => y,
            iced::mouse::ScrollDelta::Pixels { y, .. } => y / 40.0,
        };
        let screen = cursor.position_in(bounds)?;
        let point = self.panel.viewport.to_page(widget_point(screen))?;
        let scale = (self.panel.viewport.scale * 1.15_f64.powf(f64::from(lines))).clamp(0.1, 8.0);
        Some(
            iced::widget::Action::publish(Event::Viewport(mneme_notes::ink::Viewport {
                scale,
                origin: mneme_notes::ink::Point {
                    x: f64::from(screen.x) - point.x * scale,
                    y: f64::from(screen.y) - point.y * scale,
                },
            }))
            .and_capture(),
        )
    }

    /// The frame starts with the canvas backdrop and records the canvas
    /// layout, which native pointer input is measured from.
    fn bounded_frame(
        &self,
        renderer: &iced::Renderer,
        bounds: iced::Rectangle,
    ) -> iced::widget::canvas::Frame {
        self.panel.canvas_bounds.set(Some(bounds));
        let mut frame = iced::widget::canvas::Frame::new(renderer, bounds.size());
        frame.fill_rectangle(
            iced::Point::ORIGIN,
            bounds.size(),
            iced::Color::from_rgb8(222, 226, 232),
        );
        frame
    }

    fn paint_sheet(&self, frame: &mut iced::widget::canvas::Frame) {
        let page = &self.panel.session.editor.document().pages[self.panel.page];
        let at = screen(
            self.panel.viewport,
            mneme_notes::ink::Point { x: 0.0, y: 0.0 },
        );
        frame.fill_rectangle(
            at,
            iced::Size::new(
                (page.frame.width * self.panel.viewport.scale) as f32,
                (page.frame.height * self.panel.viewport.scale) as f32,
            ),
            iced::Color::WHITE,
        );
    }

    fn paint_strokes(&self, frame: &mut iced::widget::canvas::Frame, state: &State) {
        let page = &self.panel.session.editor.document().pages[self.panel.page];
        let active_layer = &page.layers[self.panel.layer].id;
        for layer in &page.layers {
            for stroke in &layer.strokes {
                let mut offset = stroke.offset;
                let is_selected =
                    layer.id == *active_layer && self.panel.selected.contains(&stroke.id);
                if is_selected && let Some(Drag::Move { start, end }) = state.drag.as_ref() {
                    offset.x += end.x - start.x;
                    offset.y += end.y - start.y;
                }
                draw_stroke(
                    frame,
                    self.panel.viewport,
                    &StrokeSpec {
                        samples: &stroke.samples,
                        offset,
                        width: stroke.width,
                        color: stroke.color,
                    },
                );
                if is_selected {
                    self.paint_selection(frame, stroke);
                }
            }
        }
    }

    fn paint_selection(
        &self,
        frame: &mut iced::widget::canvas::Frame,
        stroke: &mneme_notes::ink::Stroke,
    ) {
        let Some(bounds) = stroke.bounds() else {
            return;
        };
        let path = iced::widget::canvas::Path::rectangle(
            screen(
                self.panel.viewport,
                mneme_notes::ink::Point {
                    x: bounds.x,
                    y: bounds.y,
                },
            ),
            iced::Size::new(
                (bounds.width * self.panel.viewport.scale).max(2.0) as f32,
                (bounds.height * self.panel.viewport.scale).max(2.0) as f32,
            ),
        );
        frame.stroke(&path, outline_stroke(1.5));
    }

    fn paint_drafts(&self, frame: &mut iced::widget::canvas::Frame, state: &State) {
        if let Some(Drag::Draw { samples, .. }) = state.drag.as_ref() {
            draw_stroke(
                frame,
                self.panel.viewport,
                &StrokeSpec {
                    samples,
                    offset: mneme_notes::ink::Point { x: 0.0, y: 0.0 },
                    width: self.panel.width,
                    color: self.panel.color,
                },
            );
        }
        if let Some(gesture) = self.panel.native.as_ref()
            && gesture.is_writing()
        {
            draw_stroke(
                frame,
                self.panel.viewport,
                &StrokeSpec {
                    samples: &gesture.samples,
                    offset: mneme_notes::ink::Point { x: 0.0, y: 0.0 },
                    width: self.panel.width,
                    color: self.panel.color,
                },
            );
        }
        if let Some(Drag::Select { start, end }) = state.drag.as_ref() {
            let path = iced::widget::canvas::Path::rectangle(
                screen(
                    self.panel.viewport,
                    mneme_notes::ink::Point {
                        x: start.x.min(end.x),
                        y: start.y.min(end.y),
                    },
                ),
                iced::Size::new(
                    ((start.x - end.x).abs() * self.panel.viewport.scale) as f32,
                    ((start.y - end.y).abs() * self.panel.viewport.scale) as f32,
                ),
            );
            frame.stroke(&path, outline_stroke(1.0));
        }
    }
}

/// Pointer position relative to the canvas widget's own origin.
fn local(position: iced::Point, bounds: iced::Rectangle) -> mneme_notes::ink::Point {
    mneme_notes::ink::Point {
        x: f64::from(position.x - bounds.x),
        y: f64::from(position.y - bounds.y),
    }
}

/// Pointer position already measured from the canvas widget's origin.
fn widget_point(position: iced::Point) -> mneme_notes::ink::Point {
    mneme_notes::ink::Point {
        x: f64::from(position.x),
        y: f64::from(position.y),
    }
}

fn screen(viewport: mneme_notes::ink::Viewport, point: mneme_notes::ink::Point) -> iced::Point {
    let transformed = viewport
        .to_screen(point)
        .unwrap_or(mneme_notes::ink::Point { x: 0.0, y: 0.0 });
    iced::Point::new(transformed.x as f32, transformed.y as f32)
}

/// One stroke to paint: samples in page space plus the offset and brush the
/// frame renders them with.
struct StrokeSpec<'a> {
    samples: &'a [mneme_notes::ink::Sample],
    offset: mneme_notes::ink::Point,
    width: f64,
    color: [u8; 4],
}

/// A committed or in-progress stroke is a plain solid line with butt caps and
/// mitered joins, so it is constructed explicitly rather than inheriting
/// whatever the canvas defaults happen to be.
fn sample_stroke(width: f32, color: iced::Color) -> iced::widget::canvas::Stroke<'static> {
    iced::widget::canvas::Stroke {
        style: iced::widget::canvas::Style::Solid(color),
        width,
        line_cap: iced::widget::canvas::LineCap::Butt,
        line_join: iced::widget::canvas::LineJoin::Miter,
        line_dash: iced::widget::canvas::LineDash {
            segments: &[],
            offset: 0,
        },
    }
}

/// Selection outlines share the accent colour and differ only in width.
fn outline_stroke(width: f32) -> iced::widget::canvas::Stroke<'static> {
    sample_stroke(width, iced::Color::from_rgb8(25, 100, 220))
}

fn draw_stroke(
    frame: &mut iced::widget::canvas::Frame,
    viewport: mneme_notes::ink::Viewport,
    spec: &StrokeSpec<'_>,
) {
    let Some(first) = spec.samples.first() else {
        return;
    };
    let at = |sample: &mneme_notes::ink::Sample| {
        screen(
            viewport,
            mneme_notes::ink::Point {
                x: sample.point.x + spec.offset.x,
                y: sample.point.y + spec.offset.y,
            },
        )
    };
    let color = iced::Color::from_rgba8(
        spec.color[0],
        spec.color[1],
        spec.color[2],
        f32::from(spec.color[3]) / 255.0,
    );
    let path = iced::widget::canvas::Path::new(|builder| {
        builder.move_to(at(first));
        for sample in spec.samples.iter().skip(1) {
            builder.line_to(at(sample));
        }
    });
    frame.stroke(
        &path,
        sample_stroke((spec.width * viewport.scale) as f32, color),
    );
    let radius = (spec.width * viewport.scale / 2.0) as f32;
    frame.fill(
        &iced::widget::canvas::Path::circle(at(first), radius),
        color,
    );
    if let Some(last) = spec.samples.last() {
        frame.fill(&iced::widget::canvas::Path::circle(at(last), radius), color);
    }
}
