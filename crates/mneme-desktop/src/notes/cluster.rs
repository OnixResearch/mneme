//! Interactive canvas for the SQLite-backed graph & cluster explorer.
//!
//! Renders `accepted` / deterministic edges as solid lines and `proposed`
//! edges as dashed lines, colors nodes by cluster, supports pan/zoom and
//! click/hover hit-testing on both nodes and edges.
#![forbid(unsafe_code)]

const MARGIN: f32 = 34.0;
const NODE_HIT_RADIUS: f32 = 11.0;
const EDGE_HIT_RADIUS: f32 = 8.0;
const LABELLED: usize = 16;
const LABEL_HALF_WIDTH: f32 = 64.0;
const LABEL_CHARS: usize = 24;
const PROPOSED_COLOR: iced::Color = iced::Color::from_rgb(0.906, 0.541, 0.133);
const REJECTED_COLOR: iced::Color = iced::Color::from_rgb(0.761, 0.310, 0.310);

const GROUP_COLORS: [iced::Color; 8] = [
    iced::Color::from_rgb(0.306, 0.475, 0.655),
    iced::Color::from_rgb(0.949, 0.557, 0.169),
    iced::Color::from_rgb(0.349, 0.631, 0.310),
    iced::Color::from_rgb(0.882, 0.341, 0.349),
    iced::Color::from_rgb(0.690, 0.478, 0.631),
    iced::Color::from_rgb(0.929, 0.788, 0.282),
    iced::Color::from_rgb(0.463, 0.718, 0.698),
    iced::Color::from_rgb(0.545, 0.667, 0.365),
];

/// What the pointer is currently over or what is selected on the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasTarget {
    Node(mneme_core::RecordId),
    Edge(mneme_core::RecordId),
}

/// Deterministic color for one cluster name via FNV-1a hash.
pub fn cluster_color(name: &str) -> iced::Color {
    let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    let wanted = hash % 8;
    GROUP_COLORS
        .iter()
        .zip(0_u64..)
        .find_map(|(color, slot)| (slot == wanted).then_some(*color))
        .unwrap_or(GROUP_COLORS[0])
}

/// Legend entries for the clusters currently in `graph`:
/// `(cluster_name, color, node_count, proposed_edges, accepted_edges)`.
pub fn legend(
    graph: &crate::model::cluster::ClusterGraph,
) -> Vec<(String, iced::Color, u32, u32, u32)> {
    graph
        .clusters
        .iter()
        .map(|summary| {
            (
                summary.name.clone(),
                cluster_color(&summary.name),
                summary.node_count,
                summary.proposed_edges,
                summary.accepted_edges,
            )
        })
        .collect()
}

/// Interactive Iced canvas program for a laid-out `ClusterGraph`.
pub struct Canvas<'a, Message> {
    graph: &'a crate::model::cluster::ClusterGraph,
    selected: Option<CanvasTarget>,
    on_select_node: fn(mneme_core::RecordId) -> Message,
    on_select_edge: fn(mneme_core::RecordId) -> Message,
    on_hover: Option<fn(Option<CanvasTarget>) -> Message>,
}

impl<'a, Message> Canvas<'a, Message> {
    /// Create a canvas program over `graph` with node and edge click callbacks.
    pub fn new(
        graph: &'a crate::model::cluster::ClusterGraph,
        selected: Option<CanvasTarget>,
        on_select_node: fn(mneme_core::RecordId) -> Message,
        on_select_edge: fn(mneme_core::RecordId) -> Message,
    ) -> Self {
        Self {
            graph,
            selected,
            on_select_node,
            on_select_edge,
            on_hover: None,
        }
    }

    /// Report when the pointer enters or leaves a node or edge.
    #[must_use]
    pub fn on_hover(self, on_hover: fn(Option<CanvasTarget>) -> Message) -> Self {
        Self {
            on_hover: Some(on_hover),
            ..self
        }
    }
}

/// Pan/zoom camera and hit-test state for the cluster canvas.
#[derive(Debug, Clone, Copy)]
pub struct Camera {
    offset: iced::Vector,
    zoom: f32,
    hovered: Option<CanvasTarget>,
    grab: Option<iced::Point>,
    has_dragged: bool,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            offset: iced::Vector::ZERO,
            zoom: 1.0,
            hovered: None,
            grab: None,
            has_dragged: false,
        }
    }
}

impl Camera {
    fn place(&self, bounds: iced::Rectangle, x: f32, y: f32) -> iced::Point {
        let side = (bounds.width.min(bounds.height) - 2.0 * MARGIN).max(1.0) * self.zoom;
        let left = (bounds.width - side) / 2.0 + self.offset.x;
        let top = (bounds.height - side) / 2.0 + self.offset.y;
        iced::Point::new(left + x * side, top + y * side)
    }
}

impl<Message> Canvas<'_, Message> {
    fn hover(
        &self,
        camera: &mut Camera,
        hovered: Option<CanvasTarget>,
    ) -> Option<iced::widget::Action<Message>> {
        if hovered == camera.hovered {
            return None;
        }
        camera.hovered = hovered;
        Some(match self.on_hover {
            Some(on_hover) => iced::widget::Action::publish(on_hover(hovered)),
            None => iced::widget::Action::request_redraw(),
        })
    }

    fn target_at(
        &self,
        camera: &Camera,
        bounds: iced::Rectangle,
        point: iced::Point,
    ) -> Option<CanvasTarget> {
        if let Some(node) = self.node_at(camera, bounds, point) {
            return Some(CanvasTarget::Node(node));
        }
        self.edge_at(camera, bounds, point).map(CanvasTarget::Edge)
    }

    fn node_at(
        &self,
        camera: &Camera,
        bounds: iced::Rectangle,
        point: iced::Point,
    ) -> Option<mneme_core::RecordId> {
        self.graph
            .nodes
            .iter()
            .map(|node| {
                let pos = camera.place(bounds, node.x, node.y);
                (node.canonical, pos.distance(point), radius(node.degree))
            })
            .filter(|(_, dist, r)| *dist <= NODE_HIT_RADIUS.max(*r + 3.0))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _, _)| id)
    }

    fn edge_at(
        &self,
        camera: &Camera,
        bounds: iced::Rectangle,
        point: iced::Point,
    ) -> Option<mneme_core::RecordId> {
        self.graph
            .edges
            .iter()
            .filter_map(|edge| {
                let from_idx = usize::try_from(edge.from_index).ok()?;
                let to_idx = usize::try_from(edge.to_index).ok()?;
                let from = self.graph.nodes.get(from_idx)?;
                let to = self.graph.nodes.get(to_idx)?;
                let a = camera.place(bounds, from.x, from.y);
                let b = camera.place(bounds, to.x, to.y);
                let dist = point_to_segment_distance(point, a, b);
                (dist <= EDGE_HIT_RADIUS).then_some((edge.canonical, dist))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }
}

fn point_to_segment_distance(p: iced::Point, a: iced::Point, b: iced::Point) -> f32 {
    let vx = b.x - a.x;
    let vy = b.y - a.y;
    let len_sq = vx * vx + vy * vy;
    if len_sq <= f32::EPSILON {
        return p.distance(a);
    }
    let t = (((p.x - a.x) * vx + (p.y - a.y) * vy) / len_sq).clamp(0.0, 1.0);
    let proj = iced::Point::new(a.x + t * vx, a.y + t * vy);
    p.distance(proj)
}

fn radius(degree: u32) -> f32 {
    let links = f32::from(u16::try_from(degree.min(400)).unwrap_or(400));
    3.5 + links.sqrt() * 1.4
}

fn label_text(
    text: &str,
    is_marked: bool,
    at: iced::Point,
    size: f32,
    area: iced::Rectangle,
) -> iced::widget::canvas::Text {
    let content: String = if is_marked || text.chars().count() <= LABEL_CHARS {
        text.to_owned()
    } else {
        text.chars().take(LABEL_CHARS).chain(['…']).collect()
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
        size: iced::Pixels(if is_marked { 12.5 } else { 10.5 }),
        line_height: iced::widget::text::LineHeight::Relative(1.2),
        font: iced::Font::DEFAULT,
        align_x: iced::widget::text::Alignment::Center,
        align_y: iced::alignment::Vertical::Top,
        shaping: iced::widget::text::Shaping::Advanced,
    }
}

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
                let hovered = self.target_at(camera, bounds, point);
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
                match self.target_at(camera, bounds, point)? {
                    CanvasTarget::Node(id) => {
                        Some(iced::widget::Action::publish((self.on_select_node)(id)).and_capture())
                    }
                    CanvasTarget::Edge(id) => {
                        Some(iced::widget::Action::publish((self.on_select_edge)(id)).and_capture())
                    }
                }
            }
            iced::mouse::Event::WheelScrolled { delta } => {
                let lines = match delta {
                    iced::mouse::ScrollDelta::Lines { y, .. } => *y,
                    iced::mouse::ScrollDelta::Pixels { y, .. } => *y / 40.0,
                };
                let zoom = (camera.zoom * 1.15_f32.powf(lines)).clamp(0.3, 8.0);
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
        let mut frame = iced::widget::canvas::Frame::new(renderer, bounds.size());
        let area = iced::Rectangle::with_size(bounds.size());
        frame.fill_rectangle(iced::Point::ORIGIN, area.size(), iced::Color::TRANSPARENT);
        let ink = theme.palette().text;
        let accent = theme.palette().primary;
        let tint = |alpha: f32| iced::Color { a: alpha, ..ink };
        let place =
            |node: &crate::model::cluster::ClusterNode| camera.place(bounds, node.x, node.y);

        // Draw edges: solid for accepted/deterministic, dashed for proposed,
        // dotted for rejected.
        for edge in &self.graph.edges {
            let (Ok(from_idx), Ok(to_idx)) = (
                usize::try_from(edge.from_index),
                usize::try_from(edge.to_index),
            ) else {
                continue;
            };
            let (Some(from), Some(to)) =
                (self.graph.nodes.get(from_idx), self.graph.nodes.get(to_idx))
            else {
                continue;
            };
            let p1 = place(from);
            let p2 = place(to);
            let Some((start, end)) = clip_segment(area, p1, p2) else {
                continue;
            };
            let is_edge_marked = self.selected == Some(CanvasTarget::Edge(edge.canonical))
                || camera.hovered == Some(CanvasTarget::Edge(edge.canonical));
            let is_incident_marked = matches!(
                self.selected,
                Some(CanvasTarget::Node(nid)) if nid == edge.from || nid == edge.to
            ) || matches!(
                camera.hovered,
                Some(CanvasTarget::Node(nid)) if nid == edge.from || nid == edge.to
            );

            let (color, width, dash): (iced::Color, f32, &[f32]) = match edge.status {
                crate::model::cluster::EdgeEpistemicStatus::Accepted => (
                    if is_edge_marked {
                        accent
                    } else if is_incident_marked {
                        tint(0.65)
                    } else {
                        tint(0.28)
                    },
                    if is_edge_marked { 2.4 } else { 1.15 },
                    &[],
                ),
                crate::model::cluster::EdgeEpistemicStatus::Proposed => (
                    if is_edge_marked {
                        accent
                    } else if is_incident_marked {
                        PROPOSED_COLOR
                    } else {
                        iced::Color {
                            a: 0.78,
                            ..PROPOSED_COLOR
                        }
                    },
                    if is_edge_marked { 2.6 } else { 1.6 },
                    &[6.0, 5.0],
                ),
                crate::model::cluster::EdgeEpistemicStatus::Rejected => (
                    iced::Color {
                        a: if is_edge_marked { 0.85 } else { 0.35 },
                        ..REJECTED_COLOR
                    },
                    if is_edge_marked { 2.0 } else { 1.0 },
                    &[2.0, 4.0],
                ),
            };

            frame.stroke(
                &iced::widget::canvas::Path::line(start, end),
                iced::widget::canvas::Stroke {
                    style: iced::widget::canvas::Style::Solid(color),
                    width,
                    line_cap: iced::widget::canvas::LineCap::Butt,
                    line_join: iced::widget::canvas::LineJoin::Miter,
                    line_dash: iced::widget::canvas::LineDash {
                        segments: dash,
                        offset: 0,
                    },
                },
            );

            if is_edge_marked {
                let mid = iced::Point::new((start.x + end.x) / 2.0, (start.y + end.y) / 2.0);
                let tag = format!("{} [{}]", edge.relation_type, edge.status.label());
                label_text(&tag, true, mid, 2.0, area).draw_with(|path, _| {
                    frame.fill(&path, ink);
                });
            }
        }

        // Draw nodes colored by cluster, with proposal/center rings.
        for (position, node) in self.graph.nodes.iter().enumerate() {
            let at = place(node);
            let size = radius(node.degree);
            if !area.shrink(size).contains(at) {
                continue;
            }
            let is_selected = self.selected == Some(CanvasTarget::Node(node.canonical));
            let is_hovered = camera.hovered == Some(CanvasTarget::Node(node.canonical));
            let is_center = self.graph.center == Some(node.canonical);
            let is_marked = is_selected || is_hovered || is_center;
            let fill = if is_marked {
                accent
            } else {
                cluster_color(&node.cluster)
            };

            if is_center || is_selected {
                frame.stroke(
                    &iced::widget::canvas::Path::circle(at, size + 3.2),
                    iced::widget::canvas::Stroke {
                        style: iced::widget::canvas::Style::Solid(accent),
                        width: 1.6,
                        ..Default::default()
                    },
                );
            } else if node.proposed_degree > 0 {
                frame.stroke(
                    &iced::widget::canvas::Path::circle(at, size + 2.4),
                    iced::widget::canvas::Stroke {
                        style: iced::widget::canvas::Style::Solid(PROPOSED_COLOR),
                        width: 1.2,
                        ..Default::default()
                    },
                );
            }

            frame.fill(&iced::widget::canvas::Path::circle(at, size), fill);

            if is_marked || position < LABELLED {
                label_text(&node.label, is_marked, at, size, area).draw_with(|path, color| {
                    frame.fill(
                        &path,
                        if is_marked {
                            ink
                        } else {
                            iced::Color {
                                a: color.a * 0.72,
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
        if camera.grab.is_some() {
            iced::mouse::Interaction::Grabbing
        } else if camera.hovered.is_some() {
            iced::mouse::Interaction::Pointer
        } else {
            iced::mouse::Interaction::Idle
        }
    }
}
