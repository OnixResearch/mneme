use super::*;

pub(super) fn pane(state: &State) -> iced::Element<'_, Message> {
    let heading = iced::widget::row![
        iced::widget::column![
            iced::widget::text("Canvas")
                .size(mneme_desktop::design::TEXT_XL)
                .font(bold_font()),
            iced::widget::text(state.canvas.path.as_str())
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
        ]
        .spacing(2)
        .width(iced::Length::Fill),
        iced::widget::button("Back to notes")
            .padding([5, 10])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Canvas(CanvasAction::Close)),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .align_y(iced::Alignment::Center);
    let body = match state.canvas.mode {
        CanvasMode::Closed => iced::widget::space().into(),
        CanvasMode::New => prompt(state, true),
        CanvasMode::Open => prompt(state, false),
        CanvasMode::Drawing => drawing(state),
    };
    iced::widget::container(
        iced::widget::column![heading, body]
            .spacing(mneme_desktop::design::SPACE_MD)
            .padding(mneme_desktop::design::SPACE_LG),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .style(mneme_desktop::design::card)
    .into()
}

fn prompt(state: &State, is_new: bool) -> iced::Element<'_, Message> {
    let action = if is_new {
        CanvasAction::Create
    } else {
        CanvasAction::Load
    };
    let label = if is_new {
        "New canvas file path"
    } else {
        "Canvas file path"
    };
    let button = if is_new {
        "Create canvas"
    } else {
        "Open canvas"
    };
    let mut form = iced::widget::column![
        iced::widget::text(if state.canvas.directory.is_some() {
            if is_new {
                "Create a JSON Canvas file in this vault's canvas directory."
            } else {
                "Open a JSON Canvas file by its path relative to this vault's canvas directory."
            }
        } else {
            "Workspace canvases need a user settings directory; Mneme will not write inside the workspace."
        })
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::muted_text),
        iced::widget::row![
            iced::widget::text_input(label, &state.canvas.path)
                .on_input(|path| Message::Canvas(CanvasAction::Path(path)))
                .style(mneme_desktop::design::text_input_style)
                .width(iced::Length::Fill),
            iced::widget::button(button)
                .padding([5, 10])
                .style(mneme_desktop::design::primary_button)
                .on_press(Message::Canvas(action)),
        ]
        .spacing(mneme_desktop::design::SPACE_SM),
    ]
    .spacing(mneme_desktop::design::SPACE_MD);
    if !is_new {
        let choices = match state.canvas.directory.as_deref() {
            Some(directory) => match mneme_desktop::model::canvas::Store::files(directory) {
                Ok(files) => file_choices(files),
                Err(error) => iced::widget::text(error).into(),
            },
            None => iced::widget::space().into(),
        };
        form = form.push(choices);
    }
    if !state.canvas.message.is_empty() {
        form = form.push(
            iced::widget::text(state.canvas.message.as_str())
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text),
        );
    }
    form.into()
}

fn file_choices(files: Vec<String>) -> iced::Element<'static, Message> {
    let mut choices = iced::widget::column![iced::widget::text("Canvas files")]
        .spacing(mneme_desktop::design::SPACE_XS);
    for file in files {
        choices = choices.push(
            iced::widget::button(iced::widget::text(file.clone()))
                .width(iced::Length::Fill)
                .padding([4, 8])
                .style(mneme_desktop::design::selectable(
                    mneme_desktop::design::Selected::No,
                ))
                .on_press(Message::Canvas(CanvasAction::LoadPath(file))),
        );
    }
    iced::widget::scrollable(choices)
        .height(iced::Length::Fill)
        .into()
}

fn drawing(state: &State) -> iced::Element<'_, Message> {
    let Some(document) = state.canvas.document.as_ref() else {
        return iced::widget::text("The canvas could not be loaded.").into();
    };
    let drawing = iced::widget::container(
        iced::widget::canvas(CanvasProgram {
            document,
            index: state.index.as_deref(),
            selected: state.canvas.selected.as_deref(),
        })
        .width(iced::Length::Fill)
        .height(iced::Length::Fill),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .clip(true);
    let editor = text_editor(state);
    iced::widget::column![toolbar(state), drawing, editor]
        .spacing(mneme_desktop::design::SPACE_SM)
        .into()
}

fn toolbar(state: &State) -> iced::Element<'_, Message> {
    let add_note = iced::widget::row![
        iced::widget::text_input("note title or path", &state.canvas.note_query)
            .on_input(|query| Message::Canvas(CanvasAction::NoteQuery(query)))
            .style(mneme_desktop::design::text_input_style)
            .width(240.0),
        iced::widget::button("Add note card")
            .padding([4, 8])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Canvas(CanvasAction::AddNote)),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .align_y(iced::Alignment::Center);
    iced::widget::row![
        add_note,
        iced::widget::button("Add text")
            .padding([4, 8])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Canvas(CanvasAction::AddText)),
        iced::widget::button("Add group")
            .padding([4, 8])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Canvas(CanvasAction::AddGroup)),
        iced::widget::button("Undo")
            .padding([4, 8])
            .style(mneme_desktop::design::secondary_button)
            .on_press(Message::Canvas(CanvasAction::Undo)),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .align_y(iced::Alignment::Center)
    .wrap()
    .into()
}

fn text_editor(state: &State) -> iced::Element<'_, Message> {
    if state
        .canvas
        .selected
        .as_deref()
        .and_then(|id| state.canvas.document.as_ref()?.node(id))
        .is_some_and(|node| node.kind == "text")
    {
        iced::widget::text_editor(&state.canvas.text)
            .on_action(|action| Message::Canvas(CanvasAction::TextEdit(action)))
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
            .height(iced::Length::Fixed(128.0))
            .into()
    } else {
        iced::widget::space().into()
    }
}

#[derive(Debug, Clone)]
enum Drag {
    Pan {
        last: iced::Point,
    },
    Move {
        id: String,
        start: mneme_desktop::model::canvas::Point,
        delta: mneme_desktop::model::canvas::Point,
    },
    Resize {
        id: String,
        width: f64,
        height: f64,
        start: mneme_desktop::model::canvas::Point,
        delta: mneme_desktop::model::canvas::Point,
    },
    Connect {
        id: String,
        side: mneme_desktop::model::canvas::Side,
        current: mneme_desktop::model::canvas::Point,
    },
}

#[derive(Debug, Clone)]
struct CanvasCamera {
    offset: iced::Vector,
    zoom: f32,
    drag: Option<Drag>,
    hovered: Option<String>,
}

impl Default for CanvasCamera {
    fn default() -> Self {
        CanvasCamera {
            offset: iced::Vector::new(48.0, 48.0),
            zoom: 1.0,
            drag: None,
            hovered: None,
        }
    }
}

struct CanvasProgram<'a> {
    document: &'a mneme_desktop::model::canvas::Document,
    index: Option<&'a mneme_notes::vault::NoteIndex>,
    selected: Option<&'a str>,
}

impl CanvasProgram<'_> {
    fn start_drag(&self, camera: &CanvasCamera, point: iced::Point) -> Drag {
        let world = world_point(camera, point);
        let Some(id) = self.document.hit_test(world) else {
            return Drag::Pan { last: point };
        };
        let Some(node) = self.document.node(id) else {
            return Drag::Pan { last: point };
        };
        let bounds = node.bounds();
        let handle = screen_point(
            camera,
            mneme_desktop::model::canvas::Point {
                x: bounds.x + bounds.width,
                y: bounds.y + bounds.height,
            },
        );
        if handle.distance(point) <= 16.0 {
            return Drag::Resize {
                id: node.id.clone(),
                width: bounds.width,
                height: bounds.height,
                start: world,
                delta: mneme_desktop::model::canvas::Point { x: 0.0, y: 0.0 },
            };
        }
        if border_distance(bounds, world) * f64::from(camera.zoom) <= 14.0 {
            return Drag::Connect {
                id: node.id.clone(),
                side: bounds.side_near(world),
                current: world,
            };
        }
        Drag::Move {
            id: node.id.clone(),
            start: world,
            delta: mneme_desktop::model::canvas::Point { x: 0.0, y: 0.0 },
        }
    }

    fn cursor_moved(
        &self,
        camera: &mut CanvasCamera,
        point: iced::Point,
    ) -> iced::widget::Action<Message> {
        let Some(drag) = camera.drag.take() else {
            let hovered = self
                .document
                .hit_test(world_point(camera, point))
                .map(str::to_owned);
            if hovered == camera.hovered {
                return iced::widget::Action::request_redraw();
            }
            camera.hovered = hovered;
            return iced::widget::Action::request_redraw();
        };
        let world = world_point(camera, point);
        camera.drag = Some(match drag {
            Drag::Pan { last } => {
                camera.offset += point - last;
                Drag::Pan { last: point }
            }
            Drag::Move { id, start, .. } => Drag::Move {
                id,
                start,
                delta: difference(world, start),
            },
            Drag::Resize {
                id,
                width,
                height,
                start,
                ..
            } => Drag::Resize {
                id,
                width,
                height,
                start,
                delta: difference(world, start),
            },
            Drag::Connect { id, side, .. } => Drag::Connect {
                id,
                side,
                current: world,
            },
        });
        iced::widget::Action::request_redraw()
    }

    fn click_action(&self, id: &str) -> Option<iced::widget::Action<Message>> {
        let node = self.document.node(id)?;
        match node.kind.as_str() {
            "file" => node.file.as_ref().map(|path| {
                iced::widget::Action::publish(Message::Canvas(CanvasAction::OpenFile(path.clone())))
                    .and_capture()
            }),
            "text" => Some(
                iced::widget::Action::publish(Message::Canvas(CanvasAction::SelectText(
                    node.id.clone(),
                )))
                .and_capture(),
            ),
            "group" => Some(iced::widget::Action::request_redraw()),
            "link" => Some(iced::widget::Action::request_redraw()),
            _ => Some(iced::widget::Action::request_redraw()),
        }
    }

    fn released(
        &self,
        camera: &mut CanvasCamera,
        point: iced::Point,
    ) -> Option<iced::widget::Action<Message>> {
        let drag = camera.drag.take()?;
        let world = world_point(camera, point);
        match drag {
            Drag::Pan { .. } => Some(iced::widget::Action::request_redraw()),
            Drag::Move { id, delta, .. } => {
                if delta_moved(delta, camera.zoom) {
                    Some(iced::widget::Action::publish(Message::Canvas(
                        CanvasAction::Move {
                            id,
                            dx: integer(delta.x),
                            dy: integer(delta.y),
                        },
                    )))
                } else {
                    self.click_action(&id)
                }
            }
            Drag::Resize {
                id,
                width,
                height,
                delta,
                ..
            } => {
                let resized_width = (width + delta.x).clamp(48.0, 10_000.0).round() as i64;
                let resized_height = (height + delta.y).clamp(32.0, 10_000.0).round() as i64;
                if resized_width as f64 == width && resized_height as f64 == height {
                    return self.click_action(&id);
                }
                Some(iced::widget::Action::publish(Message::Canvas(
                    CanvasAction::Resize {
                        id,
                        width: resized_width,
                        height: resized_height,
                    },
                )))
            }
            Drag::Connect { id, side, .. } => {
                let target = self.document.hit_test(world)?;
                if target == id {
                    return Some(iced::widget::Action::request_redraw());
                }
                let target_node = self.document.node(target)?;
                Some(iced::widget::Action::publish(Message::Canvas(
                    CanvasAction::Connect {
                        from: id,
                        from_side: side,
                        to: target.to_owned(),
                        to_side: target_node.bounds().side_near(world),
                    },
                )))
            }
        }
    }

    fn visible_bounds(
        &self,
        camera: &CanvasCamera,
        node: &mneme_desktop::model::canvas::Node,
    ) -> mneme_desktop::model::canvas::Bounds {
        let mut bounds = node.bounds();
        match camera.drag.as_ref() {
            Some(Drag::Move { id, delta, .. }) if id == &node.id => {
                bounds.x += delta.x;
                bounds.y += delta.y;
            }
            Some(Drag::Resize {
                id,
                delta,
                width,
                height,
                ..
            }) if id == &node.id => {
                bounds.width = (width + delta.x).clamp(48.0, 10_000.0);
                bounds.height = (height + delta.y).clamp(32.0, 10_000.0);
            }
            Some(Drag::Pan { .. })
            | Some(Drag::Move { .. })
            | Some(Drag::Resize { .. })
            | Some(Drag::Connect { .. })
            | None => {}
        }
        bounds
    }

    fn draw_edge(
        &self,
        frame: &mut iced::widget::canvas::Frame,
        camera: &CanvasCamera,
        edge: &mneme_desktop::model::canvas::Edge,
        ink: iced::Color,
        area: iced::Size,
    ) {
        let (Some(from), Some(to)) = (
            self.document.node(&edge.from_node),
            self.document.node(&edge.to_node),
        ) else {
            return;
        };
        let from_bounds = self.visible_bounds(camera, from);
        let to_bounds = self.visible_bounds(camera, to);
        let to_center = center(to_bounds);
        let from_center = center(from_bounds);
        let start = screen_point(
            camera,
            from_bounds.anchor(
                edge.from_side
                    .as_deref()
                    .and_then(mneme_desktop::model::canvas::Side::parse),
                to_center,
            ),
        );
        let end = screen_point(
            camera,
            to_bounds.anchor(
                edge.to_side
                    .as_deref()
                    .and_then(mneme_desktop::model::canvas::Side::parse),
                from_center,
            ),
        );
        if !inside_view(start, area) || !inside_view(end, area) {
            return;
        }
        let color = color(edge.color.as_deref(), ink);
        let path = iced::widget::canvas::Path::line(start, end);
        frame.stroke(&path, stroke(color, 1.5));
        if edge.from_end.as_deref() == Some("arrow") {
            draw_arrow(frame, start, end, color);
        }
        if edge.to_end.as_deref() != Some("none") {
            draw_arrow(frame, end, start, color);
        }
        if let Some(label) = edge.label.as_deref() {
            draw_text(
                frame,
                label,
                iced::Point::new((start.x + end.x) / 2.0, (start.y + end.y) / 2.0),
                TextStyle {
                    width: start.distance(end).max(40.0),
                    size: 11.0,
                    color: ink,
                    font: mneme_desktop::design::typeface::support().body(),
                },
            );
        }
    }

    fn draw_node(
        &self,
        frame: &mut iced::widget::canvas::Frame,
        camera: &CanvasCamera,
        node: &mneme_desktop::model::canvas::Node,
        theme: &iced::Theme,
        area: iced::Size,
    ) {
        if !node.is_drawn() {
            return;
        }
        let bounds = self.visible_bounds(camera, node);
        let rect = rectangle(camera, bounds);
        if !visible(rect, area) {
            return;
        }
        let is_selected = self.selected == Some(node.id.as_str())
            || camera.hovered.as_deref() == Some(node.id.as_str());
        let ink = theme.palette().text;
        let fill = match node.kind.as_str() {
            "group" => iced::Color {
                a: 0.13,
                ..color(node.color.as_deref(), theme.palette().background)
            },
            "text" | "file" => color(node.color.as_deref(), theme.palette().background),
            "link" => theme.palette().background,
            _ => theme.palette().background,
        };
        frame.fill_rectangle(rect.position(), rect.size(), fill);
        let outline = if is_selected {
            theme.palette().primary
        } else {
            iced::Color { a: 0.7, ..ink }
        };
        frame.stroke(
            &iced::widget::canvas::Path::rectangle(rect.position(), rect.size()),
            stroke(outline, if is_selected { 2.0 } else { 1.0 }),
        );
        match node.kind.as_str() {
            "file" => self.draw_file(frame, rect, node, ink),
            "text" => draw_text_node(frame, rect, node, ink),
            "group" => draw_group_node(frame, rect, node, ink),
            "link" => {}
            _ => {}
        }
        if is_selected {
            draw_resize_handle(frame, rect, outline);
        }
    }

    fn draw_file(
        &self,
        frame: &mut iced::widget::canvas::Frame,
        rect: iced::Rectangle,
        node: &mneme_desktop::model::canvas::Node,
        ink: iced::Color,
    ) {
        let path = node.file.as_deref().unwrap_or_default();
        let (title, start) = note_info(self.index, path);
        let at = iced::Point::new(rect.x + 12.0, rect.y + 10.0);
        draw_text(
            frame,
            &title,
            at,
            TextStyle {
                width: (rect.width - 24.0).max(16.0),
                size: 15.0,
                color: ink,
                font: bold_font(),
            },
        );
        draw_text(
            frame,
            &start,
            iced::Point::new(at.x, at.y + 27.0),
            TextStyle {
                width: (rect.width - 24.0).max(16.0),
                size: 12.0,
                color: iced::Color { a: 0.82, ..ink },
                font: mneme_desktop::design::typeface::support().body(),
            },
        );
    }
}

impl iced::widget::canvas::Program<Message> for CanvasProgram<'_> {
    type State = CanvasCamera;

    fn update(
        &self,
        camera: &mut CanvasCamera,
        event: &iced::widget::canvas::Event,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Option<iced::widget::Action<Message>> {
        let Some(point) = cursor.position_in(bounds) else {
            if matches!(
                event,
                iced::widget::canvas::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left
                ))
            ) {
                camera.drag = None;
            }
            if camera.hovered.take().is_some() || camera.drag.is_none() {
                return Some(iced::widget::Action::request_redraw());
            }
            return None;
        };
        let iced::widget::canvas::Event::Mouse(mouse) = event else {
            return None;
        };
        match mouse {
            iced::mouse::Event::CursorMoved { .. } => Some(self.cursor_moved(camera, point)),
            iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left) => {
                let drag = self.start_drag(camera, point);
                camera.drag = Some(drag);
                Some(iced::widget::Action::capture())
            }
            iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left) => {
                self.released(camera, point)
            }
            iced::mouse::Event::WheelScrolled { delta } => {
                let lines = match delta {
                    iced::mouse::ScrollDelta::Lines { y, .. } => *y,
                    iced::mouse::ScrollDelta::Pixels { y, .. } => *y / 40.0,
                };
                let world = world_point(camera, point);
                camera.zoom = (camera.zoom * 1.15_f32.powf(lines)).clamp(0.25, 5.0);
                camera.offset = iced::Vector::new(
                    point.x - world.x as f32 * camera.zoom,
                    point.y - world.y as f32 * camera.zoom,
                );
                Some(iced::widget::Action::request_redraw().and_capture())
            }
            iced::mouse::Event::CursorEntered
            | iced::mouse::Event::CursorLeft
            | iced::mouse::Event::ButtonPressed(_)
            | iced::mouse::Event::ButtonReleased(_) => None,
        }
    }

    fn draw(
        &self,
        camera: &CanvasCamera,
        renderer: &iced::Renderer,
        theme: &iced::Theme,
        bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        let mut frame = iced::widget::canvas::Frame::with_bounds(
            renderer,
            iced::Rectangle::new(
                iced::Point::new(-bounds.x, -bounds.y),
                iced::Size::new(bounds.width + bounds.x, bounds.height + bounds.y),
            ),
        );
        frame.fill_rectangle(
            iced::Point::ORIGIN,
            bounds.size(),
            theme.palette().background,
        );
        let ink = theme.palette().text;
        for edge in &self.document.edges {
            self.draw_edge(&mut frame, camera, edge, ink, bounds.size());
        }
        for node in &self.document.nodes {
            self.draw_node(&mut frame, camera, node, theme, bounds.size());
        }
        draw_connect_preview(&mut frame, self, camera, ink, bounds.size());
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        camera: &CanvasCamera,
        _bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> iced::mouse::Interaction {
        if camera.drag.is_some() {
            iced::mouse::Interaction::Grabbing
        } else if camera.hovered.is_some() {
            iced::mouse::Interaction::Pointer
        } else {
            iced::mouse::Interaction::Grab
        }
    }
}

fn world_point(camera: &CanvasCamera, point: iced::Point) -> mneme_desktop::model::canvas::Point {
    mneme_desktop::model::canvas::Point {
        x: f64::from((point.x - camera.offset.x) / camera.zoom),
        y: f64::from((point.y - camera.offset.y) / camera.zoom),
    }
}

fn screen_point(camera: &CanvasCamera, point: mneme_desktop::model::canvas::Point) -> iced::Point {
    iced::Point::new(
        point.x as f32 * camera.zoom + camera.offset.x,
        point.y as f32 * camera.zoom + camera.offset.y,
    )
}

fn difference(
    point: mneme_desktop::model::canvas::Point,
    start: mneme_desktop::model::canvas::Point,
) -> mneme_desktop::model::canvas::Point {
    mneme_desktop::model::canvas::Point {
        x: point.x - start.x,
        y: point.y - start.y,
    }
}

fn border_distance(
    bounds: mneme_desktop::model::canvas::Bounds,
    point: mneme_desktop::model::canvas::Point,
) -> f64 {
    [
        (point.x - bounds.x).abs(),
        (bounds.x + bounds.width - point.x).abs(),
        (point.y - bounds.y).abs(),
        (bounds.y + bounds.height - point.y).abs(),
    ]
    .into_iter()
    .min_by(f64::total_cmp)
    .unwrap_or(f64::INFINITY)
}

fn delta_moved(delta: mneme_desktop::model::canvas::Point, zoom: f32) -> bool {
    (delta.x.hypot(delta.y) * f64::from(zoom)) >= 2.0
}

fn integer(value: f64) -> i64 {
    value.round().clamp(-1_000_000.0, 1_000_000.0) as i64
}

fn center(bounds: mneme_desktop::model::canvas::Bounds) -> mneme_desktop::model::canvas::Point {
    mneme_desktop::model::canvas::Point {
        x: bounds.x + bounds.width / 2.0,
        y: bounds.y + bounds.height / 2.0,
    }
}

fn rectangle(
    camera: &CanvasCamera,
    bounds: mneme_desktop::model::canvas::Bounds,
) -> iced::Rectangle {
    iced::Rectangle::new(
        screen_point(
            camera,
            mneme_desktop::model::canvas::Point {
                x: bounds.x,
                y: bounds.y,
            },
        ),
        iced::Size::new(
            (bounds.width as f32 * camera.zoom).max(1.0),
            (bounds.height as f32 * camera.zoom).max(1.0),
        ),
    )
}

fn visible(rect: iced::Rectangle, size: iced::Size) -> bool {
    let margin = 2.0;
    rect.x.is_finite()
        && rect.y.is_finite()
        && rect.width.is_finite()
        && rect.height.is_finite()
        && rect.x >= margin
        && rect.y >= margin
        && rect.x + rect.width <= size.width - margin
        && rect.y + rect.height <= size.height - margin
}

fn inside_view(point: iced::Point, size: iced::Size) -> bool {
    let margin = 8.0;
    point.x >= margin
        && point.y >= margin
        && point.x <= size.width - margin
        && point.y <= size.height - margin
}

fn stroke(color: iced::Color, width: f32) -> iced::widget::canvas::Stroke<'static> {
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

fn color(value: Option<&str>, fallback: iced::Color) -> iced::Color {
    match value {
        Some("1") => iced::Color::from_rgb(0.86, 0.24, 0.26),
        Some("2") => iced::Color::from_rgb(0.91, 0.49, 0.18),
        Some("3") => iced::Color::from_rgb(0.86, 0.73, 0.21),
        Some("4") => iced::Color::from_rgb(0.29, 0.62, 0.37),
        Some("5") => iced::Color::from_rgb(0.22, 0.61, 0.67),
        Some("6") => iced::Color::from_rgb(0.63, 0.38, 0.73),
        Some(hex) if hex.len() == 7 && hex.starts_with('#') => {
            match (color_byte(hex, 1), color_byte(hex, 3), color_byte(hex, 5)) {
                (Some(red), Some(green), Some(blue)) => iced::Color::from_rgb8(red, green, blue),
                (None, _, _) | (_, None, _) | (_, _, None) => fallback,
            }
        }
        Some(_) | None => fallback,
    }
}

fn color_byte(hex: &str, start: usize) -> Option<u8> {
    u8::from_str_radix(hex.get(start..start + 2)?, 16).ok()
}

struct TextStyle {
    width: f32,
    size: f32,
    color: iced::Color,
    font: iced::Font,
}

fn draw_text(
    frame: &mut iced::widget::canvas::Frame,
    content: &str,
    position: iced::Point,
    style: TextStyle,
) {
    iced::widget::canvas::Text {
        content: content.to_owned(),
        position,
        max_width: style.width,
        color: style.color,
        size: iced::Pixels(style.size),
        line_height: iced::widget::text::LineHeight::Relative(1.2),
        font: style.font,
        align_x: iced::widget::text::Alignment::Left,
        align_y: iced::alignment::Vertical::Top,
        shaping: iced::widget::text::Shaping::Advanced,
    }
    .draw_with(|path, _| frame.fill(&path, style.color));
}

fn draw_arrow(
    frame: &mut iced::widget::canvas::Frame,
    tip: iced::Point,
    from: iced::Point,
    color: iced::Color,
) {
    let direction = tip - from;
    let distance = direction.x.hypot(direction.y);
    if distance <= f32::EPSILON {
        return;
    }
    let unit = direction / distance;
    let back = tip - unit * 10.0;
    let perpendicular = iced::Vector::new(-unit.y * 4.0, unit.x * 4.0);
    frame.stroke(
        &iced::widget::canvas::Path::line(tip, back + perpendicular),
        stroke(color, 1.5),
    );
    frame.stroke(
        &iced::widget::canvas::Path::line(tip, back - perpendicular),
        stroke(color, 1.5),
    );
}

fn draw_text_node(
    frame: &mut iced::widget::canvas::Frame,
    rect: iced::Rectangle,
    node: &mneme_desktop::model::canvas::Node,
    ink: iced::Color,
) {
    let text = node.text.as_deref().unwrap_or_default();
    draw_text(
        frame,
        &excerpt(text, 500),
        iced::Point::new(rect.x + 10.0, rect.y + 9.0),
        TextStyle {
            width: (rect.width - 20.0).max(16.0),
            size: 13.0,
            color: ink,
            font: mneme_desktop::design::typeface::support().body(),
        },
    );
}

fn draw_group_node(
    frame: &mut iced::widget::canvas::Frame,
    rect: iced::Rectangle,
    node: &mneme_desktop::model::canvas::Node,
    ink: iced::Color,
) {
    draw_text(
        frame,
        node.label.as_deref().unwrap_or("Group"),
        iced::Point::new(rect.x + 10.0, rect.y + 7.0),
        TextStyle {
            width: (rect.width - 20.0).max(16.0),
            size: 13.0,
            color: ink,
            font: bold_font(),
        },
    );
}

fn draw_resize_handle(
    frame: &mut iced::widget::canvas::Frame,
    rect: iced::Rectangle,
    color: iced::Color,
) {
    let point = iced::Point::new(rect.x + rect.width - 6.0, rect.y + rect.height - 6.0);
    frame.stroke(
        &iced::widget::canvas::Path::line(point, point - iced::Vector::new(10.0, 0.0)),
        stroke(color, 1.5),
    );
    frame.stroke(
        &iced::widget::canvas::Path::line(point, point - iced::Vector::new(0.0, 10.0)),
        stroke(color, 1.5),
    );
}

fn note_info(index: Option<&mneme_notes::vault::NoteIndex>, path: &str) -> (String, String) {
    let Some(index) = index else {
        return (path.to_owned(), String::new());
    };
    let document = match index.resolve(path) {
        mneme_notes::linking::Resolution::Resolved(document) => document,
        mneme_notes::linking::Resolution::Unresolved
        | mneme_notes::linking::Resolution::Ambiguous => return (path.to_owned(), String::new()),
    };
    let Some(note) = index.notes().find(|note| note.document == document) else {
        return (path.to_owned(), String::new());
    };
    let start = index
        .source(document)
        .map(canvas_first_line)
        .unwrap_or_default();
    (note.title.clone(), start)
}

fn canvas_first_line(source: &str) -> String {
    source
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| excerpt(line, 100))
        .unwrap_or_default()
}

fn excerpt(source: &str, limit: usize) -> String {
    source.chars().take(limit).collect()
}

fn draw_connect_preview(
    frame: &mut iced::widget::canvas::Frame,
    program: &CanvasProgram<'_>,
    camera: &CanvasCamera,
    ink: iced::Color,
    area: iced::Size,
) {
    let Some(Drag::Connect { id, side, current }) = camera.drag.as_ref() else {
        return;
    };
    let Some(node) = program.document.node(id) else {
        return;
    };
    let from = screen_point(camera, node.bounds().anchor(Some(*side), *current));
    let to = screen_point(camera, *current);
    if !inside_view(from, area) || !inside_view(to, area) {
        return;
    }
    frame.stroke(
        &iced::widget::canvas::Path::line(from, to),
        stroke(iced::Color { a: 0.7, ..ink }, 1.5),
    );
}
