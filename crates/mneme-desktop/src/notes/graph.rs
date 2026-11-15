//! The link graph drawn on a canvas: notes as dots sized by their links,
//! links as lines, the open note and the note under the cursor labelled.
//! Dragging pans, the wheel zooms around the cursor, a click opens the note
//! under it, and moving onto or off a note can be reported.

/// Pixels kept clear around the graph.
const MARGIN: f32 = 32.0;
/// The distance within which the cursor is over a dot, in pixels.
const HIT_RADIUS: f32 = 10.0;
/// Notes labelled without being hovered: the most linked ones.
const LABELLED: usize = 12;
/// The colors of groups, chosen by each group's name.
const GROUP_COLORS: [iced::Color; 8] = [
    iced::Color::from_rgb(0.306, 0.475, 0.655),
    iced::Color::from_rgb(0.949, 0.557, 0.169),
    iced::Color::from_rgb(0.349, 0.631, 0.310),
    iced::Color::from_rgb(0.882, 0.341, 0.349),
    iced::Color::from_rgb(0.690, 0.478, 0.631),
    iced::Color::from_rgb(0.929, 0.788, 0.282),
    iced::Color::from_rgb(0.463, 0.718, 0.698),
    iced::Color::from_rgb(1.0, 0.616, 0.655),
];

/// The color of each group the graph draws.
fn group_colors(
    graph: &mneme_notes::listing::graph::Drawing,
) -> std::collections::BTreeMap<String, iced::Color> {
    legend(graph)
        .into_iter()
        .map(|(group, color, _)| (group, color))
        .collect()
}

/// Each group the graph draws, in name order, with its color and how many
/// notes are in it.
pub fn legend(graph: &mneme_notes::listing::graph::Drawing) -> Vec<(String, iced::Color, u32)> {
    let mut counts: std::collections::BTreeMap<&str, u32> = std::collections::BTreeMap::new();
    for group in graph.nodes.iter().filter_map(|node| node.group.as_deref()) {
        let count = counts.entry(group).or_insert(0);
        *count = count.saturating_add(1);
    }
    counts
        .into_iter()
        .map(|(group, count)| (group.to_owned(), group_color(group), count))
        .collect()
}

/// The color of the group `name`: the same in every graph that draws it,
/// whichever other groups are drawn, by an FNV-1a hash of its name.
fn group_color(name: &str) -> iced::Color {
    let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    // The low three bits are `hash % 8` and always fit in `usize`.
    let slot = usize::from(hash.to_le_bytes()[0] & 7);
    GROUP_COLORS
        .get(slot)
        .copied()
        .unwrap_or(iced::Color::from_rgb(0.306, 0.475, 0.655))
}

/// What a canvas reports when the pointer moves off one note and onto another.
type Hover<Message> = fn(Option<mneme_core::RecordId>, Option<mneme_core::RecordId>) -> Message;

/// A canvas program over one laid-out graph.
pub struct Canvas<'a, Message> {
    graph: &'a mneme_notes::listing::graph::Drawing,
    open: Option<mneme_core::RecordId>,
    on_open: fn(mneme_core::RecordId) -> Message,
    on_hover: Option<Hover<Message>>,
}

impl<'a, Message> Canvas<'a, Message> {
    /// Draw `graph`, marking `open`; a click on a note sends `on_open`.
    pub fn new(
        graph: &'a mneme_notes::listing::graph::Drawing,
        open: Option<mneme_core::RecordId>,
        on_open: fn(mneme_core::RecordId) -> Message,
    ) -> Self {
        Canvas {
            graph,
            open,
            on_open,
            on_hover: None,
        }
    }

    /// Report the note the pointer leaves and the note it moves onto.
    #[must_use]
    pub fn on_hover(self, on_hover: Hover<Message>) -> Self {
        Canvas {
            on_hover: Some(on_hover),
            ..self
        }
    }
}

/// Where the reader has moved the graph to.
#[derive(Debug, Clone, Copy)]
pub struct Camera {
    offset: iced::Vector,
    zoom: f32,
    hovered: Option<usize>,
    /// Where a drag started, while the button is held.
    grab: Option<iced::Point>,
    /// Whether the held button has moved the graph, so its release is no click.
    has_dragged: bool,
}

impl Default for Camera {
    fn default() -> Self {
        Camera {
            offset: iced::Vector::ZERO,
            zoom: 1.0,
            hovered: None,
            grab: None,
            has_dragged: false,
        }
    }
}

impl Camera {
    /// The screen position of a point of the unit square in `bounds`.
    fn place(&self, bounds: iced::Rectangle, x: f32, y: f32) -> iced::Point {
        let side = (bounds.width.min(bounds.height) - 2.0 * MARGIN).max(1.0) * self.zoom;
        let left = (bounds.width - side) / 2.0 + self.offset.x;
        let top = (bounds.height - side) / 2.0 + self.offset.y;
        iced::Point::new(left + x * side, top + y * side)
    }
}

impl<Message> Canvas<'_, Message> {
    /// Mark the node under the pointer, reporting the change when asked to.
    fn hover(
        &self,
        camera: &mut Camera,
        hovered: Option<usize>,
    ) -> Option<iced::widget::Action<Message>> {
        if hovered == camera.hovered {
            return None;
        }
        let document = |node: Option<usize>| {
            node.and_then(|node| self.graph.nodes.get(node))
                .map(|node| node.document)
        };
        let left = document(camera.hovered);
        camera.hovered = hovered;
        Some(match self.on_hover {
            Some(on_hover) => iced::widget::Action::publish(on_hover(left, document(hovered))),
            None => iced::widget::Action::request_redraw(),
        })
    }

    /// The node under `point`, in canvas coordinates.
    fn node_at(
        &self,
        camera: &Camera,
        bounds: iced::Rectangle,
        point: iced::Point,
    ) -> Option<usize> {
        self.graph
            .nodes
            .iter()
            .enumerate()
            .map(|(position, node)| {
                (
                    position,
                    camera.place(bounds, node.x, node.y).distance(point),
                )
            })
            .filter(|(_, distance)| *distance <= HIT_RADIUS)
            .min_by(|left, right| left.1.total_cmp(&right.1))
            .map(|(position, _)| position)
    }
}

/// Half the width a label is kept from the canvas edges.
const LABEL_HALF_WIDTH: f32 = 60.0;
/// Characters of a title an unmarked label shows.
const LABEL_CHARS: usize = 24;

/// The label of a dot at `at` with radius `size`: below the dot, or above it
/// near the bottom edge, and pulled in from the side edges.
fn label(
    title: &str,
    is_marked: bool,
    at: iced::Point,
    size: f32,
    area: iced::Rectangle,
) -> iced::widget::canvas::Text {
    let content: String = if is_marked || title.chars().count() <= LABEL_CHARS {
        title.to_owned()
    } else {
        title.chars().take(LABEL_CHARS).chain(['…']).collect()
    };
    let below = at.y + size + 3.0;
    let y = if below + 16.0 < area.height {
        below
    } else {
        at.y - size - 17.0
    };
    let x = at.x.clamp(
        LABEL_HALF_WIDTH.min(area.width / 2.0),
        (area.width - LABEL_HALF_WIDTH).max(area.width / 2.0),
    );
    iced::widget::canvas::Text {
        content,
        position: iced::Point::new(x, y),
        max_width: f32::INFINITY,
        color: iced::Color::BLACK,
        size: iced::Pixels(if is_marked { 13.0 } else { 11.0 }),
        line_height: iced::widget::text::LineHeight::Relative(1.2),
        font: iced::Font::DEFAULT,
        align_x: iced::widget::text::Alignment::Center,
        align_y: iced::alignment::Vertical::Top,
        shaping: iced::widget::text::Shaping::Advanced,
    }
}

/// The part of the segment from `start` to `end` inside `area`, by
/// Liang–Barsky clipping; `None` when none of it is.
fn clip_segment(
    area: iced::Rectangle,
    start: iced::Point,
    end: iced::Point,
) -> Option<(iced::Point, iced::Point)> {
    let (dx, dy) = (end.x - start.x, end.y - start.y);
    let edges = [
        (-dx, start.x - area.x),
        (dx, area.x + area.width - start.x),
        (-dy, start.y - area.y),
        (dy, area.y + area.height - start.y),
    ];
    let (low, high) = edges
        .iter()
        .try_fold((0.0_f32, 1.0_f32), |(low, high), (p, q)| {
            if p.abs() <= f32::EPSILON {
                return (*q >= 0.0).then_some((low, high));
            }
            let ratio = q / p;
            let bounds = if *p < 0.0 {
                (low.max(ratio), high)
            } else {
                (low, high.min(ratio))
            };
            (bounds.0 <= bounds.1).then_some(bounds)
        })?;
    Some((
        iced::Point::new(start.x + low * dx, start.y + low * dy),
        iced::Point::new(start.x + high * dx, start.y + high * dy),
    ))
}

/// The radius of a dot for a note with `degree` links.
fn radius(degree: u32) -> f32 {
    let links = f32::from(u16::try_from(degree.min(400)).unwrap_or(400));
    3.5 + links.sqrt() * 1.5
}

impl<Message> iced::widget::canvas::Program<Message> for Canvas<'_, Message> {
    type State = Camera;

    fn update(
        &self,
        camera: &mut Camera,
        event: &iced::widget::canvas::Event,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Option<iced::widget::Action<Message>> {
        let Some(point) = cursor.position_in(bounds) else {
            return self.hover(camera, None);
        };
        let iced::widget::canvas::Event::Mouse(mouse) = event else {
            return None;
        };
        match mouse {
            iced::mouse::Event::CursorMoved { .. } => {
                if let Some(grab) = camera.grab {
                    camera.offset += point - grab;
                    camera.grab = Some(point);
                    camera.has_dragged = true;
                }
                let hovered = self.node_at(camera, bounds, point);
                self.hover(camera, hovered)
                    .or_else(|| Some(iced::widget::Action::request_redraw()))
            }
            iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left) => {
                camera.grab = Some(point);
                camera.has_dragged = false;
                Some(iced::widget::Action::capture())
            }
            iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left) => {
                camera.grab = None;
                if camera.has_dragged {
                    return Some(iced::widget::Action::request_redraw());
                }
                let node = self.node_at(camera, bounds, point)?;
                let document = self.graph.nodes.get(node)?.document;
                Some(iced::widget::Action::publish((self.on_open)(document)).and_capture())
            }
            iced::mouse::Event::WheelScrolled { delta } => {
                let lines = match delta {
                    iced::mouse::ScrollDelta::Lines { y, .. } => *y,
                    iced::mouse::ScrollDelta::Pixels { y, .. } => *y / 40.0,
                };
                let zoom = (camera.zoom * 1.15_f32.powf(lines)).clamp(0.3, 8.0);
                // Zoom around the cursor: the point under it stays put.
                let middle = iced::Point::new(bounds.width / 2.0, bounds.height / 2.0);
                let from_middle = point - middle - camera.offset;
                camera.offset += from_middle * (1.0 - zoom / camera.zoom);
                camera.zoom = zoom;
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
        camera: &Camera,
        renderer: &iced::Renderer,
        theme: &iced::Theme,
        bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        // The pinned tiny-skia backend records a canvas's clip translated by
        // the canvas origin and translates it again when drawing. A clip
        // reaching back to the window origin keeps both the repainted region
        // and the drawn region over the whole canvas; what lies outside the
        // canvas is culled below instead.
        let mut frame = iced::widget::canvas::Frame::with_bounds(
            renderer,
            iced::Rectangle::new(
                iced::Point::new(-bounds.x, -bounds.y),
                iced::Size::new(bounds.width + bounds.x, bounds.height + bounds.y),
            ),
        );
        let area = iced::Rectangle::with_size(bounds.size());
        // A clear rectangle over the canvas makes the backend repaint all of
        // it, so no edge of a moved dot or label is left behind.
        frame.fill_rectangle(iced::Point::ORIGIN, area.size(), iced::Color::TRANSPARENT);
        let ink = theme.palette().text;
        let accent = theme.palette().primary;
        let tint = |alpha: f32| iced::Color { a: alpha, ..ink };
        let colors = group_colors(self.graph);
        let place = |node: &mneme_notes::listing::graph::Node| camera.place(bounds, node.x, node.y);
        for (from, to) in &self.graph.edges {
            let (Some(from), Some(to)) = (self.graph.nodes.get(*from), self.graph.nodes.get(*to))
            else {
                continue;
            };
            if let Some((start, end)) = clip_segment(area, place(from), place(to)) {
                frame.stroke(
                    &iced::widget::canvas::Path::line(start, end),
                    iced::widget::canvas::Stroke {
                        style: iced::widget::canvas::Style::Solid(tint(0.22)),
                        width: 1.0,
                        line_cap: iced::widget::canvas::LineCap::Butt,
                        line_join: iced::widget::canvas::LineJoin::Miter,
                        line_dash: iced::widget::canvas::LineDash {
                            segments: &[],
                            offset: 0,
                        },
                    },
                );
            }
        }
        for (position, node) in self.graph.nodes.iter().enumerate() {
            let at = place(node);
            let size = radius(node.degree);
            if !area.shrink(size).contains(at) {
                continue;
            }
            let is_marked = self.open == Some(node.document) || camera.hovered == Some(position);
            let fill = node
                .group
                .as_ref()
                .and_then(|group| colors.get(group).copied())
                .unwrap_or_else(|| tint(0.6));
            frame.fill(
                &iced::widget::canvas::Path::circle(at, size),
                if is_marked { accent } else { fill },
            );
            if is_marked || position < LABELLED {
                // Labels are drawn as glyph outlines: the pinned backend
                // repaints canvas text at the wrong place, but paths right.
                label(&node.title, is_marked, at, size, area).draw_with(|path, color| {
                    frame.fill(
                        &path,
                        if is_marked {
                            ink
                        } else {
                            iced::Color {
                                a: color.a * 0.7,
                                ..ink
                            }
                        },
                    );
                });
            }
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        camera: &Camera,
        _bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> iced::mouse::Interaction {
        if camera.grab.is_some() && camera.has_dragged {
            iced::mouse::Interaction::Grabbing
        } else if camera.hovered.is_some() {
            iced::mouse::Interaction::Pointer
        } else {
            iced::mouse::Interaction::Grab
        }
    }
}
