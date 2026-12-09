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

const ANCHOR_EDGE_DARK: iced::Color = iced::Color::from_rgb(0.180, 0.831, 0.851);
const ANCHOR_EDGE_LIGHT: iced::Color = iced::Color::from_rgb(0.031, 0.494, 0.545);
const COVERED_ASSET_DARK: iced::Color = iced::Color::from_rgb(0.247, 0.816, 0.478);
const COVERED_ASSET_LIGHT: iced::Color = iced::Color::from_rgb(0.086, 0.545, 0.278);
const UNCOVERED_ASSET_DARK: iced::Color = iced::Color::from_rgb(0.965, 0.678, 0.196);
const UNCOVERED_ASSET_LIGHT: iced::Color = iced::Color::from_rgb(0.753, 0.420, 0.020);
const STALE_FINDING_DARK: iced::Color = iced::Color::from_rgb(0.961, 0.341, 0.384);
const STALE_FINDING_LIGHT: iced::Color = iced::Color::from_rgb(0.776, 0.145, 0.192);
const EXPLORATION_GOAL_DARK: iced::Color = iced::Color::from_rgb(0.624, 0.549, 0.980);
const EXPLORATION_GOAL_LIGHT: iced::Color = iced::Color::from_rgb(0.369, 0.247, 0.788);
const EXPLORATION_NODE_DARK: iced::Color = iced::Color::from_rgb(0.545, 0.588, 0.961);
const EXPLORATION_NODE_LIGHT: iced::Color = iced::Color::from_rgb(0.310, 0.275, 0.722);

const ANCHOR_EDGE_WIDTH: f32 = 2.0;
const ANCHOR_EDGE_MARKED_WIDTH: f32 = 2.8;
const ANCHOR_MARKER_HALF: f32 = 3.6;
const COVERAGE_RING_OFFSET: f32 = 3.0;
const COVERAGE_RING_WIDTH: f32 = 2.2;
const STALE_RING_WIDTH: f32 = 2.6;
const STALE_HALO_OFFSET: f32 = 5.4;
const STALE_HALO_WIDTH: f32 = 1.2;
const EXPLORATION_RING_WIDTH: f32 = 1.7;
const SELECTION_OUTER_OFFSET: f32 = 5.8;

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
// Every canvas target must retain and resolve its own record identity.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum CanvasTarget {
    Node(mneme_core::RecordId),
    Edge(mneme_core::RecordId),
}

/// Deterministic color for one cluster name via FNV-1a hash.
pub fn group_color(name: &str) -> iced::Color {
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
    graph: &crate::model::cluster::surface::ExplorerGraph,
) -> Vec<(String, iced::Color, u32, u32, u32)> {
    graph
        .clusters
        .iter()
        .map(|summary| {
            (
                summary.name.clone(),
                group_color(&summary.name),
                summary.node_count,
                summary.proposed_edges,
                summary.accepted_edges,
            )
        })
        .collect()
}

/// Interactive Iced canvas program for a laid-out `ExplorerGraph`.
pub struct Canvas<'a, Message> {
    graph: &'a crate::model::cluster::surface::ExplorerGraph,
    selected: Option<CanvasTarget>,
    on_select_node: fn(mneme_core::RecordId) -> Message,
    on_select_edge: fn(mneme_core::RecordId) -> Message,
    on_hover: Option<fn(Option<CanvasTarget>) -> Message>,
}

impl<'a, Message> Canvas<'a, Message> {
    /// Create a canvas program over `graph` with node and edge click callbacks.
    pub fn new(
        graph: &'a crate::model::cluster::surface::ExplorerGraph,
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

/// Declares each emphasis together with its text-alpha multiplier, so a new
/// emphasis cannot be added without a color treatment.
macro_rules! define_label_emphasis {
    (
        $(
            $(#[$variant_meta:meta])*
            $variant:ident => $alpha:expr
        ),+ $(,)?
    ) => {
        /// Visual emphasis for a canvas text label.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum LabelEmphasis {
            $(
                $(#[$variant_meta])*
                $variant,
            )+
        }

        impl LabelEmphasis {
            const fn text_alpha(self) -> f32 {
                const ALPHA_COUNT: usize = [$(stringify!($variant)),+].len();
                const ALPHAS: [f32; ALPHA_COUNT] = [$($alpha),+];
                ALPHAS[self as usize]
            }
        }
    };
}

define_label_emphasis! {
    Primary => 1.0,
    Secondary => 0.72,
}

/// Theme-aware high-contrast color for accepted exploration-to-asset anchor edges.
#[must_use]
pub fn anchor_edge_color(theme: &iced::Theme) -> iced::Color {
    if theme.extended_palette().is_dark {
        ANCHOR_EDGE_DARK
    } else {
        ANCHOR_EDGE_LIGHT
    }
}

/// Theme-aware high-contrast ring color for one Dual-Graph coverage node role.
#[must_use]
pub fn coverage_role_color(
    theme: &iced::Theme,
    role: crate::model::cluster::surface::CoverageNodeRole,
) -> Option<iced::Color> {
    let is_dark = theme.extended_palette().is_dark;
    match role {
        crate::model::cluster::surface::CoverageNodeRole::CoveredAsset => Some(if is_dark {
            COVERED_ASSET_DARK
        } else {
            COVERED_ASSET_LIGHT
        }),
        crate::model::cluster::surface::CoverageNodeRole::UncoveredAsset => Some(if is_dark {
            UNCOVERED_ASSET_DARK
        } else {
            UNCOVERED_ASSET_LIGHT
        }),
        crate::model::cluster::surface::CoverageNodeRole::StaleFinding => Some(if is_dark {
            STALE_FINDING_DARK
        } else {
            STALE_FINDING_LIGHT
        }),
        crate::model::cluster::surface::CoverageNodeRole::ExplorationGoal => Some(if is_dark {
            EXPLORATION_GOAL_DARK
        } else {
            EXPLORATION_GOAL_LIGHT
        }),
        crate::model::cluster::surface::CoverageNodeRole::ExplorationNode => Some(if is_dark {
            EXPLORATION_NODE_DARK
        } else {
            EXPLORATION_NODE_LIGHT
        }),
        crate::model::cluster::surface::CoverageNodeRole::Other => None,
    }
}

/// Theme-aware primary and muted label colors derived from `theme.palette().text`.
pub fn label_color(theme: &iced::Theme, emphasis: LabelEmphasis) -> iced::Color {
    let ink = theme.palette().text;
    iced::Color {
        a: ink.a * emphasis.text_alpha(),
        ..ink
    }
}

/// Placement and styling inputs for one canvas text label.
#[derive(Clone, Copy)]
struct LabelAnchor {
    at: iced::Point,
    size: f32,
    area: iced::Rectangle,
    color: iced::Color,
}

fn label_text(text: &str, is_marked: bool, anchor: LabelAnchor) -> iced::widget::canvas::Text {
    let LabelAnchor {
        at,
        size,
        area,
        color,
    } = anchor;
    let content: String = if is_marked || text.chars().count() <= LABEL_CHARS {
        text.to_owned()
    } else {
        text.chars().take(LABEL_CHARS).chain(['…']).collect()
    };
    // A marked label keeps the full text; an unmarked one stays within the
    // character cap plus the single ellipsis glyph.
    debug_assert!(is_marked || content.chars().count() <= LABEL_CHARS.saturating_add(1));
    let below = at.y + size + 3.0;
    let y = if below + 16.0 < area.height {
        below
    } else {
        at.y - size - 17.0
    };
    let min_x = LABEL_HALF_WIDTH.min(area.width / 2.0);
    let max_x = (area.width - LABEL_HALF_WIDTH).max(area.width / 2.0);
    // The clamp interval stays ordered for every non-negative canvas width.
    debug_assert!(min_x <= max_x);
    let x = at.x.clamp(min_x, max_x);
    iced::widget::canvas::Text {
        content,
        position: iced::Point::new(x, y),
        max_width: f32::INFINITY,
        color,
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

/// One draw pass over a laid-out graph sharing canvas geometry and theme.
struct GraphPainter<'a, 'c, Message> {
    canvas: &'c Canvas<'a, Message>,
    frame: iced::widget::canvas::Frame,
    camera: &'c Camera,
    theme: &'c iced::Theme,
    bounds: iced::Rectangle,
    area: iced::Rectangle,
}

impl<Message> GraphPainter<'_, '_, Message> {
    fn place(&self, node: &crate::model::cluster::surface::ExplorerNode) -> iced::Point {
        self.camera.place(self.bounds, node.x, node.y)
    }

    fn tint(&self, alpha: f32) -> iced::Color {
        iced::Color {
            a: alpha,
            ..self.theme.palette().text
        }
    }

    fn draw_edges(&mut self) {
        // Draw edges: solid for accepted/deterministic, dashed for proposed,
        // dotted for rejected.
        for edge in &self.canvas.graph.edges {
            self.draw_edge(edge);
        }
    }

    fn draw_edge(&mut self, edge: &crate::model::cluster::surface::ExplorerEdge) {
        let (Ok(from_idx), Ok(to_idx)) = (
            usize::try_from(edge.from_index),
            usize::try_from(edge.to_index),
        ) else {
            return;
        };
        let (Some(from), Some(to)) = (
            self.canvas.graph.nodes.get(from_idx),
            self.canvas.graph.nodes.get(to_idx),
        ) else {
            return;
        };
        let p1 = self.place(from);
        let p2 = self.place(to);
        let Some((start, end)) = clip_segment(self.area, p1, p2) else {
            return;
        };
        let is_edge_marked = self.canvas.selected == Some(CanvasTarget::Edge(edge.canonical))
            || self.camera.hovered == Some(CanvasTarget::Edge(edge.canonical));
        let is_incident_marked = matches!(
            self.canvas.selected,
            Some(CanvasTarget::Node(nid)) if nid == edge.from || nid == edge.to
        ) || matches!(
            self.camera.hovered,
            Some(CanvasTarget::Node(nid)) if nid == edge.from || nid == edge.to
        );
        let (color, width, dash) = self.edge_style(edge, (is_edge_marked, is_incident_marked));

        // A stroked edge needs a positive width and positive dash lengths.
        debug_assert!(width > 0.0);
        debug_assert!(dash.iter().all(|segment| *segment > 0.0));
        self.frame.stroke(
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

        if self.canvas.graph.coverage_overlay.is_some() && edge.is_anchor_edge {
            self.draw_anchor_marker(start, end, anchor_edge_color(self.theme));
        }

        if is_edge_marked {
            let mid = iced::Point::new((start.x + end.x) / 2.0, (start.y + end.y) / 2.0);
            let tag = if self.canvas.graph.coverage_overlay.is_some() && edge.is_anchor_edge {
                format!("{} [{} · anchor]", edge.relation_type, edge.status.label())
            } else {
                format!("{} [{}]", edge.relation_type, edge.status.label())
            };
            label_text(
                &tag,
                true,
                LabelAnchor {
                    at: mid,
                    size: 2.0,
                    area: self.area,
                    color: label_color(self.theme, LabelEmphasis::Primary),
                },
            )
            .draw_with(|path, color| {
                self.frame.fill(&path, color);
            });
        }
    }

    fn draw_anchor_marker(&mut self, start: iced::Point, end: iced::Point, color: iced::Color) {
        let mid = iced::Point::new((start.x + end.x) / 2.0, (start.y + end.y) / 2.0);
        let diamond = iced::widget::canvas::Path::new(|builder| {
            builder.move_to(iced::Point::new(mid.x, mid.y - ANCHOR_MARKER_HALF));
            builder.line_to(iced::Point::new(mid.x + ANCHOR_MARKER_HALF, mid.y));
            builder.line_to(iced::Point::new(mid.x, mid.y + ANCHOR_MARKER_HALF));
            builder.line_to(iced::Point::new(mid.x - ANCHOR_MARKER_HALF, mid.y));
            builder.close();
        });
        self.frame.fill(&diamond, color);
    }

    fn edge_style(
        &self,
        edge: &crate::model::cluster::surface::ExplorerEdge,
        emphasis: (bool, bool),
    ) -> (iced::Color, f32, &'static [f32]) {
        let (is_edge_marked, is_incident_marked) = emphasis;
        if self.canvas.graph.coverage_overlay.is_some() && edge.is_anchor_edge {
            let color = anchor_edge_color(self.theme);
            let width = if is_edge_marked {
                ANCHOR_EDGE_MARKED_WIDTH
            } else {
                ANCHOR_EDGE_WIDTH
            };
            debug_assert!(width > 0.0);
            return (color, width, &[]);
        }
        let accent = self.theme.palette().primary;
        let style: (iced::Color, f32, &'static [f32]) = match edge.status {
            crate::model::cluster::EdgeEpistemicStatus::Accepted => (
                if is_edge_marked {
                    accent
                } else if is_incident_marked {
                    self.tint(0.65)
                } else {
                    self.tint(0.28)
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
        // Every edge style renders with a visible stroke and positive dashes.
        debug_assert!(style.1 > 0.0);
        debug_assert!(style.2.iter().all(|segment| *segment > 0.0));
        style
    }

    fn draw_nodes(&mut self) {
        // Draw nodes colored by cluster, with proposal/center rings.
        for (position, node) in self.canvas.graph.nodes.iter().enumerate() {
            self.draw_node(position, node);
        }
    }

    fn draw_node(&mut self, position: usize, node: &crate::model::cluster::surface::ExplorerNode) {
        // The painter walks every node exactly once, and a proposed ring can
        // never exceed the node's full degree tally.
        debug_assert!(position < self.canvas.graph.nodes.len());
        debug_assert!(node.degree >= node.proposed_degree);
        let accent = self.theme.palette().primary;
        let at = self.place(node);
        let size = radius(node.degree);
        if !self.area.shrink(size).contains(at) {
            return;
        }
        let is_selected = self.canvas.selected == Some(CanvasTarget::Node(node.canonical));
        let is_hovered = self.camera.hovered == Some(CanvasTarget::Node(node.canonical));
        let is_center = self.canvas.graph.center == Some(node.canonical);
        let is_marked = is_selected || is_hovered || is_center;
        let fill = if is_marked {
            accent
        } else {
            group_color(&node.cluster)
        };

        let coverage_ring = if self.canvas.graph.coverage_overlay.is_some() {
            node.coverage_role
                .and_then(|role| self.coverage_ring_style(role))
        } else {
            None
        };

        if let Some((ring_color, ring_width)) = coverage_ring {
            self.ring(at, size + COVERAGE_RING_OFFSET, (ring_color, ring_width));
            if node.coverage_role
                == Some(crate::model::cluster::surface::CoverageNodeRole::StaleFinding)
            {
                self.ring(at, size + STALE_HALO_OFFSET, (ring_color, STALE_HALO_WIDTH));
            }
            if is_center || is_selected {
                self.ring(at, size + SELECTION_OUTER_OFFSET, (accent, 1.6));
            }
        } else if is_center || is_selected {
            self.ring(at, size + 3.2, (accent, 1.6));
        } else if node.proposed_degree > 0 {
            self.ring(at, size + 2.4, (PROPOSED_COLOR, 1.2));
        }

        self.frame
            .fill(&iced::widget::canvas::Path::circle(at, size), fill);

        if is_marked || position < LABELLED {
            let emphasis = if is_marked {
                LabelEmphasis::Primary
            } else {
                LabelEmphasis::Secondary
            };
            let color = label_color(self.theme, emphasis);
            label_text(
                &node.label,
                is_marked,
                LabelAnchor {
                    at,
                    size,
                    area: self.area,
                    color,
                },
            )
            .draw_with(|path, color| {
                self.frame.fill(&path, color);
            });
        }
    }

    fn coverage_ring_style(
        &self,
        role: crate::model::cluster::surface::CoverageNodeRole,
    ) -> Option<(iced::Color, f32)> {
        let color = coverage_role_color(self.theme, role)?;
        let width = match role {
            crate::model::cluster::surface::CoverageNodeRole::StaleFinding => STALE_RING_WIDTH,
            crate::model::cluster::surface::CoverageNodeRole::CoveredAsset
            | crate::model::cluster::surface::CoverageNodeRole::UncoveredAsset
            | crate::model::cluster::surface::CoverageNodeRole::ExplorationGoal => {
                COVERAGE_RING_WIDTH
            }
            crate::model::cluster::surface::CoverageNodeRole::ExplorationNode => {
                EXPLORATION_RING_WIDTH
            }
            crate::model::cluster::surface::CoverageNodeRole::Other => return None,
        };
        Some((color, width))
    }

    fn ring(&mut self, at: iced::Point, radius: f32, stroke: (iced::Color, f32)) {
        let (color, width) = stroke;
        self.frame.stroke(
            &iced::widget::canvas::Path::circle(at, radius),
            iced::widget::canvas::Stroke {
                style: iced::widget::canvas::Style::Solid(color),
                width,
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

impl<Message> iced::widget::canvas::Program<Message> for Canvas<'_, Message> {
    type State = Camera;

    fn update(
        &self,
        camera: &mut Camera,
        event: &iced::widget::canvas::Event,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Option<iced::widget::Action<Message>> {
        // Zoom stays inside the wheel clamp; the wheel handler divides by it.
        debug_assert!(camera.zoom >= 0.3);
        debug_assert!(camera.zoom <= 8.0);
        let Some(point) = cursor.position_in(bounds) else {
            return self.hover(camera, None);
        };
        let iced::widget::canvas::Event::Mouse(mouse) = event else {
            return None;
        };
        match mouse {
            iced::mouse::Event::CursorMoved { .. } => {
                let is_dragging = if let Some(grab) = camera.grab {
                    camera.offset += point - grab;
                    camera.grab = Some(point);
                    camera.has_dragged = true;
                    true
                } else {
                    false
                };
                let hovered = self.target_at(camera, bounds, point);
                let hover_action = self.hover(camera, hovered);
                if is_dragging {
                    hover_action.or_else(|| Some(iced::widget::Action::request_redraw()))
                } else {
                    hover_action
                }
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
        let area = iced::Rectangle::with_size(bounds.size());
        let mut frame = iced::widget::canvas::Frame::new(renderer, bounds.size());
        frame.fill_rectangle(iced::Point::ORIGIN, area.size(), iced::Color::TRANSPARENT);
        let mut painter = GraphPainter {
            canvas: self,
            frame,
            camera,
            theme,
            bounds,
            area,
        };
        painter.draw_edges();
        painter.draw_nodes();
        vec![painter.frame.into_geometry()]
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

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::canvas::Program as _;

    fn sample_metadata() -> crate::model::views::ViewMetadata {
        crate::model::views::ViewMetadata {
            revision: mneme_core::WorkspaceRevisionId::from_bytes([0x01; 16]),
            generation: 1,
            scope: mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar")
                .expect("scope"),
            schema_version: 1,
            rule_version: "none".to_owned(),
            index_version: "sqlite-projection".to_owned(),
        }
    }

    fn sample_nodes(
        endpoints: (mneme_core::RecordId, mneme_core::RecordId),
    ) -> Vec<crate::model::cluster::surface::ExplorerNode> {
        let (node_a, node_b) = endpoints;
        // The fixture edge connects two distinct nodes.
        assert_ne!(node_a, node_b);
        let node = |projection: &str,
                    canonical: mneme_core::RecordId,
                    revision: [u8; 16],
                    label: &str,
                    depth: u32,
                    x: f32,
                    y: f32| crate::model::cluster::surface::ExplorerNode {
            projection: crate::model::views::entities::ProjectionId(projection.to_owned()),
            canonical,
            revision: mneme_core::RevisionId::from_bytes(revision),
            label: label.to_owned(),
            entity_type: "paper".to_owned(),
            external_id: None,
            cluster: "c0".to_owned(),
            depth,
            x,
            y,
            degree: 1,
            proposed_degree: 1,
            coverage_role: None,
        };
        let nodes = vec![
            node("n0", node_a, [0x12; 16], "Alpha", 0, 0.25, 0.5),
            node("n1", node_b, [0x23; 16], "Beta", 1, 0.75, 0.5),
        ];
        assert_eq!(nodes.len(), 2);
        nodes
    }

    fn sample_edge(
        endpoints: (
            mneme_core::RecordId,
            mneme_core::RecordId,
            mneme_core::RecordId,
        ),
    ) -> crate::model::cluster::surface::ExplorerEdge {
        let (node_a, node_b, edge_ab) = endpoints;
        crate::model::cluster::surface::ExplorerEdge {
            projection: crate::model::views::entities::ProjectionId("e0".to_owned()),
            canonical: edge_ab,
            revision: mneme_core::RevisionId::from_bytes([0x44; 16]),
            from: node_a,
            to: node_b,
            from_index: 0,
            to_index: 1,
            relation_type: "lexically_similar".to_owned(),
            status: crate::model::cluster::EdgeEpistemicStatus::Proposed,
            summary: "proposed".to_owned(),
            is_anchor_edge: false,
        }
    }

    fn sample_graph() -> (
        crate::model::cluster::surface::ExplorerGraph,
        mneme_core::RecordId,
        mneme_core::RecordId,
        mneme_core::RecordId,
    ) {
        let node_a = mneme_core::RecordId::from_bytes([0x11; 16]);
        let node_b = mneme_core::RecordId::from_bytes([0x22; 16]);
        let edge_ab = mneme_core::RecordId::from_bytes([0x33; 16]);
        let graph = crate::model::cluster::surface::ExplorerGraph {
            metadata: sample_metadata(),
            mode: crate::model::cluster::surface::ExplorerMode::Clusters,
            center: None,
            nodes: sample_nodes((node_a, node_b)),
            edges: vec![sample_edge((node_a, node_b, edge_ab))],
            clusters: vec![crate::model::cluster::surface::GroupSummary {
                name: "c0".to_owned(),
                node_count: 2,
                accepted_edges: 0,
                proposed_edges: 1,
                proposed_bridge_edges: 0,
                internal_density: 0.0,
            }],
            available_relation_types: vec!["lexically_similar".to_owned()],
            max_nodes: 256,
            max_edges: 512,
            max_depth: 2,
            coverage: crate::model::cluster::surface::ExplorerCoverage {
                node_limit_reached: false,
                edge_limit_reached: false,
                depth_limit_reached: false,
                candidate_entities_seen: 2,
                candidate_relations_seen: 1,
                omitted_non_entity_relations: 0,
                rejected_relations_hidden: 0,
            },
            coverage_overlay: None,
        };
        assert_eq!(graph.nodes.len(), 2);
        assert_eq!(graph.edges.len(), 1);
        (graph, node_a, node_b, edge_ab)
    }

    #[test]
    fn dark_mode_label_color_uses_theme_text_never_black() {
        let dark = iced::Theme::Dark;
        let primary = label_color(&dark, LabelEmphasis::Primary);
        let secondary = label_color(&dark, LabelEmphasis::Secondary);
        let expected_text = dark.palette().text;
        assert_eq!(primary, expected_text);
        assert_ne!(primary, iced::Color::BLACK);
        assert_ne!(secondary, iced::Color::BLACK);
        assert!(secondary.a < primary.a);
        assert_eq!(
            (secondary.r, secondary.g, secondary.b),
            (expected_text.r, expected_text.g, expected_text.b)
        );
        let text = label_text(
            "Sparse Attention Routing",
            true,
            LabelAnchor {
                at: iced::Point::new(100.0, 100.0),
                size: 6.0,
                area: iced::Rectangle::with_size(iced::Size::new(400.0, 400.0)),
                color: primary,
            },
        );
        assert_eq!(text.color, expected_text);
        assert_ne!(text.color, iced::Color::BLACK);
    }

    #[test]
    fn cursor_moved_stops_idle_redraw_storm_and_redraws_on_hover_change_or_pan() {
        let (graph, node_a, _node_b, _edge_ab) = sample_graph();
        let canvas = Canvas::new(&graph, None, |id| id, |id| id);
        let mut camera = Camera::default();
        let bounds = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(400.0, 400.0));

        // Moving inside empty space must NOT request redraws.
        let empty_1 = iced::Point::new(20.0, 20.0);
        let empty_2 = iced::Point::new(25.0, 22.0);
        assert!(
            canvas
                .update(
                    &mut camera,
                    &iced::widget::canvas::Event::Mouse(iced::mouse::Event::CursorMoved {
                        position: empty_1,
                    }),
                    bounds,
                    iced::mouse::Cursor::Available(empty_1),
                )
                .is_none(),
            "first idle CursorMoved in empty region must not trigger redraw"
        );
        assert!(
            canvas
                .update(
                    &mut camera,
                    &iced::widget::canvas::Event::Mouse(iced::mouse::Event::CursorMoved {
                        position: empty_2,
                    }),
                    bounds,
                    iced::mouse::Cursor::Available(empty_2),
                )
                .is_none(),
            "repeated idle CursorMoved in empty region must not trigger redraw"
        );

        // Moving onto node_a changes hovered target -> must produce an action.
        let node_pos = camera.place(bounds, graph.nodes[0].x, graph.nodes[0].y);
        assert!(
            canvas
                .update(
                    &mut camera,
                    &iced::widget::canvas::Event::Mouse(iced::mouse::Event::CursorMoved {
                        position: node_pos,
                    }),
                    bounds,
                    iced::mouse::Cursor::Available(node_pos),
                )
                .is_some(),
            "entering a node must request redraw / emit hover"
        );
        assert_eq!(camera.hovered, Some(CanvasTarget::Node(node_a)));

        // Moving 1 px while remaining over the same node must NOT redraw.
        let same_node_pos = iced::Point::new(node_pos.x + 1.0, node_pos.y);
        assert!(
            canvas
                .update(
                    &mut camera,
                    &iced::widget::canvas::Event::Mouse(iced::mouse::Event::CursorMoved {
                        position: same_node_pos,
                    }),
                    bounds,
                    iced::mouse::Cursor::Available(same_node_pos),
                )
                .is_none(),
            "moving within the same hovered node must not trigger redraw"
        );

        // Grabbing and panning MUST request a redraw even in empty space.
        let _ = canvas.update(
            &mut camera,
            &iced::widget::canvas::Event::Mouse(iced::mouse::Event::ButtonPressed(
                iced::mouse::Button::Left,
            )),
            bounds,
            iced::mouse::Cursor::Available(empty_1),
        );
        assert!(
            canvas
                .update(
                    &mut camera,
                    &iced::widget::canvas::Event::Mouse(iced::mouse::Event::CursorMoved {
                        position: empty_2,
                    }),
                    bounds,
                    iced::mouse::Cursor::Available(empty_2),
                )
                .is_some(),
            "panning while grabbed must request a redraw"
        );
    }

    #[test]
    fn coverage_overlay_colors_are_distinct_across_roles_and_themes() {
        use crate::model::cluster::surface::CoverageNodeRole;

        for mode in [
            crate::design::ThemeMode::Dark,
            crate::design::ThemeMode::Light,
        ] {
            let theme = crate::design::theme(mode);
            let covered =
                coverage_role_color(&theme, CoverageNodeRole::CoveredAsset).expect("covered");
            let uncovered =
                coverage_role_color(&theme, CoverageNodeRole::UncoveredAsset).expect("uncovered");
            let stale = coverage_role_color(&theme, CoverageNodeRole::StaleFinding).expect("stale");
            let goal =
                coverage_role_color(&theme, CoverageNodeRole::ExplorationGoal).expect("goal");
            let node =
                coverage_role_color(&theme, CoverageNodeRole::ExplorationNode).expect("node");
            let anchor = anchor_edge_color(&theme);

            assert_eq!(coverage_role_color(&theme, CoverageNodeRole::Other), None);
            assert_ne!(covered, uncovered);
            assert_ne!(covered, stale);
            assert_ne!(uncovered, stale);
            assert_ne!(stale, goal);
            assert_ne!(goal, anchor);
            assert!(node.a > 0.0);
        }
    }
}
