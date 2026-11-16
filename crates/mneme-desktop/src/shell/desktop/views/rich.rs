use super::*;

pub(super) fn code_block(
    language: Option<&String>,
    lines: &[String],
    highlighted: Option<&[Vec<mneme_desktop::preview::rich::code::Span>]>,
    highlight_error: Option<&str>,
) -> iced::Element<'static, Message> {
    let mut body = iced::widget::column![].spacing(2);
    if let Some(language) = language {
        body = body.push(
            iced::widget::text(language.clone())
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        );
    }
    if let Some(error) = highlight_error {
        body = body.push(
            iced::widget::text(format!("Code highlighting unavailable: {error}"))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::danger_text),
        );
    }
    body = body.push(code_text(lines, highlighted));
    iced::widget::container(body)
        .padding(mneme_desktop::design::SPACE_SM)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

fn code_text(
    lines: &[String],
    highlighted: Option<&[Vec<mneme_desktop::preview::rich::code::Span>]>,
) -> iced::Element<'static, Message> {
    let span_capacity = lines
        .iter()
        .enumerate()
        .fold(0usize, |capacity, (index, _)| {
            let token_count = highlighted
                .and_then(|all| all.get(index))
                .map_or(1, |tokens| tokens.len().saturating_mul(2).saturating_add(1));
            capacity
                .saturating_add(token_count)
                .saturating_add(usize::from(index > 0))
        });
    let mut spans: Vec<iced::widget::text::Span<'static, String>> =
        Vec::with_capacity(span_capacity);
    for (line_number, line) in lines.iter().enumerate() {
        if line_number > 0 {
            spans.push(iced::widget::text::Span::new("\n"));
        }
        let Some(tokens) = highlighted.and_then(|all| all.get(line_number)) else {
            spans.push(iced::widget::text::Span::new(line.clone()));
            continue;
        };
        let mut cursor = 0usize;
        for token in tokens {
            let (Ok(start), Ok(end)) = (usize::try_from(token.start), usize::try_from(token.end))
            else {
                continue;
            };
            let start = start.min(line.len());
            let end = end.min(line.len());
            if start < cursor || end <= start {
                continue;
            }
            if cursor < start {
                spans.push(iced::widget::text::Span::new(
                    line[cursor..start].to_owned(),
                ));
            }
            spans.push(
                iced::widget::text::Span::new(line[start..end].to_owned())
                    .color(code_color(token.kind)),
            );
            cursor = end;
        }
        if cursor < line.len() {
            spans.push(iced::widget::text::Span::new(line[cursor..].to_owned()));
        }
    }
    iced::widget::rich_text(spans)
        .size(mneme_desktop::design::TEXT_BODY)
        .font(monospace_font())
        .width(iced::Length::Fill)
        .into()
}

fn code_color(kind: mneme_desktop::preview::rich::code::Kind) -> iced::Color {
    match kind {
        mneme_desktop::preview::rich::code::Kind::Keyword => {
            iced::Color::from_rgb(0.45, 0.60, 0.98)
        }
        mneme_desktop::preview::rich::code::Kind::String => iced::Color::from_rgb(0.34, 0.72, 0.49),
        mneme_desktop::preview::rich::code::Kind::Comment => {
            iced::Color::from_rgb(0.55, 0.59, 0.64)
        }
        mneme_desktop::preview::rich::code::Kind::Number => iced::Color::from_rgb(0.91, 0.62, 0.30),
    }
}

fn formula_canvas<'a>(
    layout: &'a mneme_desktop::preview::rich::math::Layout,
) -> iced::Element<'a, Message> {
    let width = layout.width.max(1) as f32;
    let height = layout.height.max(1) as f32;
    iced::widget::canvas(FormulaCanvas { layout })
        .width(iced::Length::Fixed(width))
        .height(iced::Length::Fixed(height))
        .into()
}

pub(super) fn math_block<'a>(
    source: &'a str,
    layout: Result<&'a mneme_desktop::preview::rich::math::Layout, &'a String>,
    display: bool,
) -> iced::Element<'a, Message> {
    let content = match layout {
        Ok(layout) => formula_canvas(layout),
        Err(reason) => math_fallback(source, reason),
    };
    let mut column = iced::widget::column![content].spacing(2);
    if display {
        column = column.push(
            iced::widget::text("Display math")
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
        );
    }
    iced::widget::container(column)
        .padding(mneme_desktop::design::SPACE_SM)
        .width(iced::Length::Fill)
        .center_x(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

pub(super) fn diagram_block<'a>(
    source: &'a str,
    drawing: Result<&'a mneme_desktop::preview::rich::diagram::Drawing, &'a String>,
) -> iced::Element<'a, Message> {
    let content = match drawing {
        Ok(drawing) => diagram_canvas(drawing),
        Err(reason) => fallback_block(source, reason),
    };
    iced::widget::container(
        iced::widget::column![
            iced::widget::text("Mermaid")
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::faint_text),
            content,
        ]
        .spacing(mneme_desktop::design::SPACE_XS),
    )
    .padding(mneme_desktop::design::SPACE_SM)
    .width(iced::Length::Fill)
    .style(mneme_desktop::design::raised_surface)
    .into()
}

fn diagram_canvas<'a>(
    drawing: &'a mneme_desktop::preview::rich::diagram::Drawing,
) -> iced::Element<'a, Message> {
    iced::widget::canvas(DiagramCanvas { drawing })
        .width(iced::Length::Fixed(drawing.width.max(1) as f32))
        .height(iced::Length::Fixed(drawing.height.max(1) as f32))
        .into()
}

pub(super) fn footnotes_block(
    entries: &[mneme_desktop::preview::FootnoteEntry],
) -> iced::Element<'static, Message> {
    let mut list = iced::widget::column![
        iced::widget::text("Footnotes")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font())
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    for entry in entries {
        let anchor = iced::widget::button(iced::widget::text(superscript(entry.number)))
            .padding([2, 4])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::FootnoteJump {
                source: Some(entry.source.clone()),
            });
        list = list.push(
            iced::widget::row![anchor, iced::widget::text(entry.text.clone())]
                .spacing(mneme_desktop::design::SPACE_XS)
                .align_y(iced::Alignment::Center),
        );
    }
    iced::widget::container(list)
        .padding(mneme_desktop::design::SPACE_SM)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::raised_surface)
        .into()
}

pub(super) fn fallback_block(source: &str, reason: &str) -> iced::Element<'static, Message> {
    iced::widget::container(
        iced::widget::column![
            iced::widget::text(format!("Not rendered: {reason}"))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::danger_text),
            iced::widget::text(source.to_owned())
                .size(mneme_desktop::design::TEXT_BODY)
                .font(monospace_font()),
        ]
        .spacing(2),
    )
    .padding(mneme_desktop::design::SPACE_SM)
    .width(iced::Length::Fill)
    .style(mneme_desktop::design::raised_surface)
    .into()
}

pub(super) fn quote_block<'a>(
    lines: &'a [Vec<mneme_desktop::preview::Span>],
) -> iced::Element<'a, Message> {
    let mut body = iced::widget::column![].spacing(4);
    for line in lines {
        body = body.push(render_spans(line));
    }
    iced::widget::container(body)
        .padding([
            mneme_desktop::design::SPACE_XS,
            mneme_desktop::design::SPACE_MD,
        ])
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::quote)
        .into()
}

struct FormulaCanvas<'a> {
    layout: &'a mneme_desktop::preview::rich::math::Layout,
}

impl iced::widget::canvas::Program<Message> for FormulaCanvas<'_> {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &iced::Renderer,
        theme: &iced::Theme,
        bounds: iced::Rectangle,
        _: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        let mut frame = canvas_frame(renderer, bounds);
        let ink = theme.palette().text;
        for glyph in &self.layout.glyphs {
            draw_canvas_text(
                &mut frame,
                canvas_text(
                    glyph.text.clone(),
                    iced::Point::new(glyph.x as f32, glyph.y as f32),
                    glyph.size as f32,
                    iced::widget::text::Alignment::Left,
                ),
                ink,
            );
        }
        for rule in &self.layout.rules {
            canvas_stroke(
                &mut frame,
                &iced::widget::canvas::Path::line(
                    iced::Point::new(rule.x as f32, rule.y as f32),
                    iced::Point::new(rule.x.saturating_add(rule.width) as f32, rule.y as f32),
                ),
                ink,
                1.3,
                false,
            );
        }
        vec![frame.into_geometry()]
    }
}

struct DiagramCanvas<'a> {
    drawing: &'a mneme_desktop::preview::rich::diagram::Drawing,
}

impl iced::widget::canvas::Program<Message> for DiagramCanvas<'_> {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &iced::Renderer,
        theme: &iced::Theme,
        bounds: iced::Rectangle,
        _: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        let mut frame = canvas_frame(renderer, bounds);
        let ink = theme.palette().text;
        let accent = theme.palette().primary;
        let background = theme.palette().background;
        frame.fill_rectangle(iced::Point::ORIGIN, bounds.size(), iced::Color::TRANSPARENT);
        if !self.drawing.nodes.is_empty() || !self.drawing.edges.is_empty() {
            draw_flowchart(&mut frame, self.drawing, ink, accent, background);
        } else {
            draw_sequence(&mut frame, self.drawing, ink, accent, background);
        }
        vec![frame.into_geometry()]
    }
}

fn canvas_frame(renderer: &iced::Renderer, bounds: iced::Rectangle) -> iced::widget::canvas::Frame {
    iced::widget::canvas::Frame::with_bounds(
        renderer,
        iced::Rectangle::new(
            iced::Point::new(-bounds.x, -bounds.y),
            iced::Size::new(bounds.width + bounds.x, bounds.height + bounds.y),
        ),
    )
}

fn canvas_text(
    content: String,
    position: iced::Point,
    size: f32,
    align_x: iced::widget::text::Alignment,
) -> iced::widget::canvas::Text {
    canvas_text_with_width(content, position, size, align_x, f32::INFINITY)
}

fn canvas_text_with_width(
    content: String,
    position: iced::Point,
    size: f32,
    align_x: iced::widget::text::Alignment,
    max_width: f32,
) -> iced::widget::canvas::Text {
    iced::widget::canvas::Text {
        content,
        position,
        max_width,
        color: iced::Color::BLACK,
        size: iced::Pixels(size),
        line_height: iced::widget::text::LineHeight::Relative(1.2),
        font: iced::Font::DEFAULT,
        align_x,
        align_y: iced::alignment::Vertical::Top,
        shaping: iced::widget::text::Shaping::Advanced,
    }
}

fn draw_canvas_text(
    frame: &mut iced::widget::canvas::Frame,
    text: iced::widget::canvas::Text,
    ink: iced::Color,
) {
    text.draw_with(|path, color| {
        frame.fill(&path, iced::Color { a: color.a, ..ink });
    });
}

fn canvas_stroke(
    frame: &mut iced::widget::canvas::Frame,
    path: &iced::widget::canvas::Path,
    color: iced::Color,
    width: f32,
    dashed: bool,
) {
    const DASH: [f32; 2] = [6.0, 4.0];
    frame.stroke(
        path,
        iced::widget::canvas::Stroke {
            style: iced::widget::canvas::Style::Solid(color),
            width,
            line_cap: iced::widget::canvas::LineCap::Butt,
            line_join: iced::widget::canvas::LineJoin::Miter,
            line_dash: iced::widget::canvas::LineDash {
                segments: if dashed { &DASH } else { &[] },
                offset: 0,
            },
        },
    );
}

fn draw_flowchart(
    frame: &mut iced::widget::canvas::Frame,
    drawing: &mneme_desktop::preview::rich::diagram::Drawing,
    ink: iced::Color,
    accent: iced::Color,
    background: iced::Color,
) {
    draw_flowchart_edges(frame, drawing, ink, accent);
    for node in &drawing.nodes {
        draw_flowchart_node(frame, node, ink, accent, background);
    }
}

fn draw_flowchart_edges(
    frame: &mut iced::widget::canvas::Frame,
    drawing: &mneme_desktop::preview::rich::diagram::Drawing,
    ink: iced::Color,
    accent: iced::Color,
) {
    for edge in &drawing.edges {
        let (start, end) = clipped_edge(drawing, edge);
        let style = match edge.kind {
            mneme_desktop::preview::rich::diagram::EdgeKind::Arrow => ArrowStyle {
                width: 1.8,
                is_dashed: false,
                has_head: true,
            },
            mneme_desktop::preview::rich::diagram::EdgeKind::Plain => ArrowStyle {
                width: 1.4,
                is_dashed: false,
                has_head: false,
            },
            mneme_desktop::preview::rich::diagram::EdgeKind::DashedArrow => ArrowStyle {
                width: 1.7,
                is_dashed: true,
                has_head: true,
            },
            mneme_desktop::preview::rich::diagram::EdgeKind::ThickArrow => ArrowStyle {
                width: 3.0,
                is_dashed: false,
                has_head: true,
            },
        };
        draw_arrow(frame, start, end, accent, style);
        if !edge.label.is_empty() {
            draw_canvas_text(
                frame,
                canvas_text(
                    edge.label.clone(),
                    iced::Point::new((start.x + end.x) / 2.0, (start.y + end.y) / 2.0 - 18.0),
                    12.0,
                    iced::widget::text::Alignment::Center,
                ),
                ink,
            );
        }
    }
}

fn draw_flowchart_node(
    frame: &mut iced::widget::canvas::Frame,
    node: &mneme_desktop::preview::rich::diagram::PlacedNode,
    ink: iced::Color,
    accent: iced::Color,
    background: iced::Color,
) {
    let x = node.x as f32;
    let y = node.y as f32;
    let width = node.width as f32;
    let height = node.height as f32;
    if node.shape == mneme_desktop::preview::rich::diagram::Shape::Box {
        frame.fill_rectangle(
            iced::Point::new(x, y),
            iced::Size::new(width, height),
            background,
        );
    }
    let left = x;
    let top = y;
    let right = x + width;
    let bottom = y + height;
    match node.shape {
        mneme_desktop::preview::rich::diagram::Shape::Box => draw_polygon(
            frame,
            &[
                iced::Point::new(left, top),
                iced::Point::new(right, top),
                iced::Point::new(right, bottom),
                iced::Point::new(left, bottom),
            ],
            accent,
            1.8,
        ),
        mneme_desktop::preview::rich::diagram::Shape::Rounded => {
            let radius = 12.0_f32.min(width / 4.0).min(height / 3.0);
            draw_polygon(
                frame,
                &[
                    iced::Point::new(left + radius, top),
                    iced::Point::new(right - radius, top),
                    iced::Point::new(right, top + radius),
                    iced::Point::new(right, bottom - radius),
                    iced::Point::new(right - radius, bottom),
                    iced::Point::new(left + radius, bottom),
                    iced::Point::new(left, bottom - radius),
                    iced::Point::new(left, top + radius),
                ],
                accent,
                1.8,
            );
        }
        mneme_desktop::preview::rich::diagram::Shape::Diamond => draw_polygon(
            frame,
            &[
                iced::Point::new(x + width / 2.0, top),
                iced::Point::new(right, y + height / 2.0),
                iced::Point::new(x + width / 2.0, bottom),
                iced::Point::new(left, y + height / 2.0),
            ],
            accent,
            1.8,
        ),
    }
    draw_canvas_text(
        frame,
        canvas_text_with_width(
            node.label.clone(),
            iced::Point::new(x + width / 2.0, y + height / 2.0 - 8.0),
            13.0,
            iced::widget::text::Alignment::Center,
            (width - 12.0).max(1.0),
        ),
        ink,
    );
}

fn clipped_edge(
    drawing: &mneme_desktop::preview::rich::diagram::Drawing,
    edge: &mneme_desktop::preview::rich::diagram::PlacedEdge,
) -> (iced::Point, iced::Point) {
    let start = iced::Point::new(edge.from.0 as f32, edge.from.1 as f32);
    let end = iced::Point::new(edge.to.0 as f32, edge.to.1 as f32);
    let center = |node: &mneme_desktop::preview::rich::diagram::PlacedNode| {
        (node.x + node.width / 2, node.y + node.height / 2)
    };
    let from = drawing.nodes.iter().find(|node| center(node) == edge.from);
    let to = drawing.nodes.iter().find(|node| center(node) == edge.to);
    let clipped_start = from.map_or(start, |node| node_edge(start, end, node));
    let clipped_end = to.map_or(end, |node| node_edge(end, start, node));
    (clipped_start, clipped_end)
}

fn node_edge(
    center: iced::Point,
    toward: iced::Point,
    node: &mneme_desktop::preview::rich::diagram::PlacedNode,
) -> iced::Point {
    let dx = toward.x - center.x;
    let dy = toward.y - center.y;
    if dx == 0.0 && dy == 0.0 {
        return center;
    }
    let x_scale = boundary_scale(node.width as f32, dx);
    let y_scale = boundary_scale(node.height as f32, dy);
    let scale = x_scale.min(y_scale);
    iced::Point::new(center.x + dx * scale, center.y + dy * scale)
}

fn boundary_scale(extent: f32, displacement: f32) -> f32 {
    let denominator = displacement.abs();
    if denominator == 0.0 {
        f32::INFINITY
    } else if extent <= 0.0 {
        0.0
    } else {
        let target = extent * 0.5;
        let mut lower = 0.0;
        let mut upper = 1.0;
        // Diagram coordinates and node extents are bounded at 8,192; a
        // nonzero coordinate delta is at least one, so 13 doublings bracket it.
        for _ in 0..13 {
            if denominator * upper >= target {
                break;
            }
            lower = upper;
            upper *= 2.0;
        }
        for _ in 0..24 {
            let midpoint = (lower + upper) * 0.5;
            if denominator * midpoint < target {
                lower = midpoint;
            } else {
                upper = midpoint;
            }
        }
        upper
    }
}

fn draw_polygon(
    frame: &mut iced::widget::canvas::Frame,
    points: &[iced::Point],
    color: iced::Color,
    width: f32,
) {
    for pair in points.windows(2) {
        if let [start, end] = pair {
            stroke_polygon_edge(frame, *start, *end, color, width);
        }
    }
    if let (Some(start), Some(end)) = (points.last(), points.first()) {
        stroke_polygon_edge(frame, *start, *end, color, width);
    }
}

fn stroke_polygon_edge(
    frame: &mut iced::widget::canvas::Frame,
    start: iced::Point,
    end: iced::Point,
    color: iced::Color,
    width: f32,
) {
    canvas_stroke(
        frame,
        &iced::widget::canvas::Path::line(start, end),
        color,
        width,
        false,
    );
}

fn draw_sequence(
    frame: &mut iced::widget::canvas::Frame,
    drawing: &mneme_desktop::preview::rich::diagram::Drawing,
    ink: iced::Color,
    accent: iced::Color,
    background: iced::Color,
) {
    draw_sequence_lifelines(frame, drawing, accent);
    for event in &drawing.events {
        match event {
            mneme_desktop::preview::rich::diagram::PlacedEvent::Message {
                from,
                to,
                y,
                text,
                is_dashed,
            } => draw_sequence_message(
                frame,
                SequenceMessage {
                    from: *from,
                    to: *to,
                    y: *y,
                    text,
                    is_dashed: *is_dashed,
                },
                SequenceColors { ink, accent },
            ),
            mneme_desktop::preview::rich::diagram::PlacedEvent::Note { from, to, y, text } => {
                draw_sequence_note(
                    frame,
                    drawing,
                    SequenceNote {
                        from: *from,
                        to: *to,
                        event_y: *y,
                        text,
                    },
                    SequenceColors { ink, accent },
                )
            }
        }
    }
    draw_sequence_participants(frame, drawing, ink, accent, background);
}

fn draw_sequence_lifelines(
    frame: &mut iced::widget::canvas::Frame,
    drawing: &mneme_desktop::preview::rich::diagram::Drawing,
    accent: iced::Color,
) {
    for participant in &drawing.participants {
        let center_x = participant.x as f32 + 35.0;
        canvas_stroke(
            frame,
            &iced::widget::canvas::Path::line(
                iced::Point::new(center_x, 50.0),
                iced::Point::new(center_x, drawing.height.saturating_sub(10) as f32),
            ),
            accent,
            1.0,
            true,
        );
    }
}

struct SequenceColors {
    ink: iced::Color,
    accent: iced::Color,
}

struct SequenceMessage<'a> {
    from: u32,
    to: u32,
    y: u32,
    text: &'a str,
    is_dashed: bool,
}

struct SequenceNote<'a> {
    from: u32,
    to: u32,
    event_y: u32,
    text: &'a str,
}

fn draw_sequence_message(
    frame: &mut iced::widget::canvas::Frame,
    message: SequenceMessage<'_>,
    colors: SequenceColors,
) {
    let SequenceMessage {
        from,
        to,
        y,
        text,
        is_dashed,
    } = message;
    let SequenceColors { ink, accent } = colors;
    let start = iced::Point::new(from as f32, y as f32);
    let end = iced::Point::new(to as f32, y as f32);
    draw_arrow(
        frame,
        start,
        end,
        accent,
        ArrowStyle {
            width: 1.7,
            is_dashed,
            has_head: true,
        },
    );
    draw_canvas_text(
        frame,
        canvas_text(
            text.to_owned(),
            iced::Point::new((start.x + end.x) / 2.0, y as f32 - 22.0),
            12.0,
            iced::widget::text::Alignment::Center,
        ),
        ink,
    );
}

fn draw_sequence_note(
    frame: &mut iced::widget::canvas::Frame,
    drawing: &mneme_desktop::preview::rich::diagram::Drawing,
    note: SequenceNote<'_>,
    colors: SequenceColors,
) {
    let SequenceNote {
        from,
        to,
        event_y,
        text,
    } = note;
    let SequenceColors { ink, accent } = colors;
    let width = from.abs_diff(to).saturating_add(82).max(118) as f32;
    let max_x = (drawing.width as f32 - width - 4.0).max(4.0);
    let x = (from.min(to) as f32 - 41.0).clamp(4.0, max_x);
    let y = (event_y as f32 - 15.0).max(4.0);
    frame.fill_rectangle(
        iced::Point::new(x, y),
        iced::Size::new(width, 30.0),
        iced::Color { a: 0.14, ..accent },
    );
    canvas_stroke(
        frame,
        &iced::widget::canvas::Path::rectangle(
            iced::Point::new(x, y),
            iced::Size::new(width, 30.0),
        ),
        accent,
        1.0,
        false,
    );
    draw_canvas_text(
        frame,
        canvas_text(
            text.to_owned(),
            iced::Point::new(x + width / 2.0, y + 7.0),
            12.0,
            iced::widget::text::Alignment::Center,
        ),
        ink,
    );
}

fn draw_sequence_participants(
    frame: &mut iced::widget::canvas::Frame,
    drawing: &mneme_desktop::preview::rich::diagram::Drawing,
    ink: iced::Color,
    accent: iced::Color,
    background: iced::Color,
) {
    for participant in &drawing.participants {
        let x = participant.x as f32 - 10.0;
        frame.fill_rectangle(
            iced::Point::new(x, 16.0),
            iced::Size::new(90.0, 34.0),
            background,
        );
        canvas_stroke(
            frame,
            &iced::widget::canvas::Path::rectangle(
                iced::Point::new(x, 16.0),
                iced::Size::new(90.0, 34.0),
            ),
            accent,
            1.5,
            false,
        );
        draw_canvas_text(
            frame,
            canvas_text(
                participant.label.clone(),
                iced::Point::new(participant.x as f32 + 35.0, 26.0),
                13.0,
                iced::widget::text::Alignment::Center,
            ),
            ink,
        );
    }
}

struct ArrowStyle {
    width: f32,
    is_dashed: bool,
    has_head: bool,
}

fn draw_arrow(
    frame: &mut iced::widget::canvas::Frame,
    start: iced::Point,
    end: iced::Point,
    color: iced::Color,
    style: ArrowStyle,
) {
    canvas_stroke(
        frame,
        &iced::widget::canvas::Path::line(start, end),
        color,
        style.width,
        style.is_dashed,
    );
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let length = (dx * dx + dy * dy).sqrt();
    if !style.has_head || length == 0.0 {
        return;
    }
    let denominator = length.max(f32::MIN_POSITIVE);
    let ux = dx / denominator;
    let uy = dy / denominator;
    let base = iced::Point::new(end.x - ux * 9.0, end.y - uy * 9.0);
    for side in [-1.0, 1.0] {
        let tip = iced::Point::new(base.x + -uy * 5.0 * side, base.y + ux * 5.0 * side);
        canvas_stroke(
            frame,
            &iced::widget::canvas::Path::line(end, tip),
            color,
            style.width,
            false,
        );
    }
}

fn admonition_label(kind: mneme_desktop::preview::AdmonitionKind) -> &'static str {
    kind.label()
}

pub(super) fn admonition_block(
    kind: mneme_desktop::preview::AdmonitionKind,
    spans: &[mneme_desktop::preview::Span],
) -> iced::Element<'_, Message> {
    iced::widget::container(
        iced::widget::column![
            iced::widget::text(admonition_label(kind))
                .size(mneme_desktop::design::TEXT_SM)
                .font(bold_font())
                .style(mneme_desktop::design::accent_text),
            render_spans(spans),
        ]
        .spacing(2),
    )
    .padding(mneme_desktop::design::SPACE_SM)
    .width(iced::Length::Fill)
    .style(mneme_desktop::design::admonition)
    .into()
}

/// Inline spans, interleaving widgets for formulas and numbered footnotes.
pub(in crate::shell::desktop) fn render_spans<'a>(
    spans: &'a [mneme_desktop::preview::Span],
) -> iced::Element<'a, Message> {
    if !spans.iter().any(|span| {
        matches!(
            span,
            mneme_desktop::preview::Span::Math { .. }
                | mneme_desktop::preview::Span::FootnoteReference { .. }
        )
    }) {
        return render_text(spans);
    }
    let mut row = iced::widget::row![]
        .spacing(0)
        .align_y(iced::Alignment::Center);
    let mut plain = Vec::with_capacity(spans.len());
    for span in spans {
        match span {
            mneme_desktop::preview::Span::Math { source, layout } => {
                push_text(&mut row, &mut plain);
                row = row.push(match layout {
                    Ok(layout) => formula_canvas(layout),
                    Err(reason) => math_fallback(source, reason),
                });
            }
            mneme_desktop::preview::Span::FootnoteReference {
                number: Some(number),
                ..
            } => {
                push_text(&mut row, &mut plain);
                row = row.push(
                    iced::widget::button(iced::widget::text(superscript(*number)))
                        .padding(0)
                        .style(mneme_desktop::design::ghost_button)
                        .on_press(Message::FootnoteJump { source: None }),
                );
            }
            mneme_desktop::preview::Span::FootnoteReference { source, reason, .. } => {
                push_text(&mut row, &mut plain);
                let reason = reason.as_deref().unwrap_or("footnote is unavailable");
                row = row.push(math_fallback(source, reason));
            }
            _ => plain.push(span.clone()),
        }
    }
    push_text(&mut row, &mut plain);
    row.width(iced::Length::Fill).wrap().into()
}

fn push_text<'a>(
    row: &mut iced::widget::Row<'a, Message>,
    spans: &mut Vec<mneme_desktop::preview::Span>,
) {
    for span in spans.iter() {
        let text = match span {
            mneme_desktop::preview::Span::Text(text)
            | mneme_desktop::preview::Span::Strong(text)
            | mneme_desktop::preview::Span::Emphasis(text)
            | mneme_desktop::preview::Span::Code(text) => text.as_str(),
            mneme_desktop::preview::Span::Link { label, .. } => label.as_str(),
            mneme_desktop::preview::Span::LineBreak => "\n",
            mneme_desktop::preview::Span::Math { source, .. }
            | mneme_desktop::preview::Span::FootnoteReference { source, .. } => source.as_str(),
        };
        for piece in text.split_inclusive(char::is_whitespace) {
            let part = match span {
                mneme_desktop::preview::Span::Text(_) => {
                    mneme_desktop::preview::Span::Text(piece.to_owned())
                }
                mneme_desktop::preview::Span::Strong(_) => {
                    mneme_desktop::preview::Span::Strong(piece.to_owned())
                }
                mneme_desktop::preview::Span::Emphasis(_) => {
                    mneme_desktop::preview::Span::Emphasis(piece.to_owned())
                }
                mneme_desktop::preview::Span::Code(_) => {
                    mneme_desktop::preview::Span::Code(piece.to_owned())
                }
                mneme_desktop::preview::Span::Link { target, wiki, .. } => {
                    mneme_desktop::preview::Span::Link {
                        label: piece.to_owned(),
                        target: target.clone(),
                        wiki: *wiki,
                    }
                }
                mneme_desktop::preview::Span::LineBreak => mneme_desktop::preview::Span::LineBreak,
                mneme_desktop::preview::Span::Math { source, .. }
                | mneme_desktop::preview::Span::FootnoteReference { source, .. } => {
                    mneme_desktop::preview::Span::Text(source.clone())
                }
            };
            *row = std::mem::replace(row, iced::widget::row![])
                .push(sized_text(&[part], iced::Length::Shrink));
        }
    }
    spans.clear();
}

fn math_fallback(source: &str, reason: &str) -> iced::Element<'static, Message> {
    iced::widget::text(format!("{source} [not rendered: {reason}]"))
        .size(mneme_desktop::design::TEXT_BODY)
        .style(mneme_desktop::design::danger_text)
        .into()
}

fn superscript(number: u32) -> String {
    const DIGITS: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    number
        .to_string()
        .bytes()
        .map(|digit| DIGITS[usize::from(digit.saturating_sub(b'0'))])
        .collect()
}

/// Inline rich text whose links open on click; a text with wiki links also
/// reports the one under the pointer for its hover card.
pub(super) fn render_text(
    spans: &[mneme_desktop::preview::Span],
) -> iced::Element<'static, Message> {
    sized_text(spans, iced::Length::Fill)
}

fn sized_text(
    spans: &[mneme_desktop::preview::Span],
    width: iced::Length,
) -> iced::Element<'static, Message> {
    let mut shown: Vec<iced::widget::text::Span<'static, String>> = Vec::with_capacity(spans.len());
    let mut watched: Vec<iced::widget::text::Span<'static, String>> =
        Vec::with_capacity(spans.len());
    let mut has_wiki_link = false;
    for span in spans {
        let plain = match span {
            mneme_desktop::preview::Span::Text(value) => {
                iced::widget::text::Span::new(value.clone())
            }
            mneme_desktop::preview::Span::Strong(value) => {
                iced::widget::text::Span::new(value.clone()).font(bold_font())
            }
            mneme_desktop::preview::Span::Emphasis(value) => {
                iced::widget::text::Span::new(value.clone()).font(italic_font())
            }
            mneme_desktop::preview::Span::Code(value) => {
                iced::widget::text::Span::new(value.clone()).font(monospace_font())
            }
            mneme_desktop::preview::Span::Link { label, .. } => {
                iced::widget::text::Span::new(label.clone()).underline(true)
            }
            mneme_desktop::preview::Span::LineBreak => iced::widget::text::Span::new("\n"),
            mneme_desktop::preview::Span::Math { source, .. }
            | mneme_desktop::preview::Span::FootnoteReference { source, .. } => {
                iced::widget::text::Span::new(source.clone())
            }
        };
        let (linked, reported) = match span {
            mneme_desktop::preview::Span::Link { target, wiki, .. } => {
                has_wiki_link |= *wiki;
                let reported = if *wiki {
                    plain.clone().link(target.clone())
                } else {
                    plain.clone()
                };
                (plain.link(target.clone()), reported)
            }
            mneme_desktop::preview::Span::Text(_)
            | mneme_desktop::preview::Span::Strong(_)
            | mneme_desktop::preview::Span::Emphasis(_)
            | mneme_desktop::preview::Span::Code(_)
            | mneme_desktop::preview::Span::LineBreak
            | mneme_desktop::preview::Span::Math { .. }
            | mneme_desktop::preview::Span::FootnoteReference { .. } => (plain.clone(), plain),
        };
        shown.push(linked);
        watched.push(reported);
    }
    let text = iced::widget::rich_text(shown)
        .size(mneme_desktop::design::TEXT_BODY)
        .width(width)
        .on_link_click(Message::OpenLink);
    if !has_wiki_link {
        return text.into();
    }
    mneme_desktop::preview::pointer::Watch::new(
        text,
        watched,
        mneme_desktop::design::TEXT_BODY,
        width,
        |left, entered| Message::Glance {
            left: left.map(navigation::Glance::Link),
            entered: entered.map(navigation::Glance::Link),
        },
    )
    .into()
}
