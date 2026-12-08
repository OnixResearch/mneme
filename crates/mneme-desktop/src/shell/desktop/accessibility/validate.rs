//! Automated accessibility-tree validation and WCAG contrast audit gate.

use super::schema::{AccessibilityTree, LivePoliteness, Node, NodeId, Role};

/// Minimum WCAG 2.2 AA contrast ratio for non-text UI components and focus indicators.
pub const MIN_NON_TEXT_CONTRAST: f32 = 3.0;
/// Minimum WCAG 2.2 AA contrast ratio for normal body text.
pub const MIN_TEXT_CONTRAST: f32 = 4.5;
/// Minimum heading level (ARIA `aria-level` / HTML `h1`).
const MIN_HEADING_LEVEL: u8 = 1;
/// Maximum heading level (ARIA `aria-level` / HTML `h6`).
const MAX_HEADING_LEVEL: u8 = 6;
/// sRGB linearization threshold defined by WCAG 2.x.
const SRGB_LINEAR_THRESHOLD: f32 = 0.04045;
/// sRGB linear divisor defined by WCAG 2.x.
const SRGB_LINEAR_DIVISOR: f32 = 12.92;
/// sRGB gamma offset defined by WCAG 2.x.
const SRGB_GAMMA_OFFSET: f32 = 0.055;
/// sRGB gamma scale defined by WCAG 2.x.
const SRGB_GAMMA_SCALE: f32 = 1.055;
/// sRGB gamma exponent defined by WCAG 2.x.
const SRGB_GAMMA_EXPONENT: f32 = 2.4;
/// Relative luminance red coefficient (ITU-R BT.709 / WCAG 2.x).
const LUMINANCE_RED: f32 = 0.2126;
/// Relative luminance green coefficient (ITU-R BT.709 / WCAG 2.x).
const LUMINANCE_GREEN: f32 = 0.7152;
/// Relative luminance blue coefficient (ITU-R BT.709 / WCAG 2.x).
const LUMINANCE_BLUE: f32 = 0.0722;
/// Relative luminance contrast offset defined by WCAG 2.x.
const LUMINANCE_OFFSET: f32 = 0.05;
/// Maximum alpha transparency below which a border cannot be fully opaque.
const FULL_OPAQUE_ALPHA: f32 = 1.0;

/// Classification of one semantic accessibility tree violation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum ViolationKind {
    MissingRoot,
    InvalidRootRole,
    DuplicateNodeId,
    MissingChild,
    MissingParent,
    ParentChildMismatch,
    CycleDetected,
    UnreachableNode,
    InvalidFocusTarget,
    NonFocusableTarget,
    FocusFlagMismatch,
    FocusOutsideModalDialog,
    MissingAccessibleName,
    MissingLandmarkLabel,
    MissingPrimaryLandmark,
    InvalidLiveRegion,
    InvalidHeading,
}

/// One failure detected by [`validate_tree`].
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct AccessibilityViolation {
    pub kind: ViolationKind,
    pub node_id: Option<NodeId>,
    pub detail: String,
}

impl AccessibilityViolation {
    fn new(kind: ViolationKind, node_id: Option<NodeId>, detail: impl Into<String>) -> Self {
        Self {
            kind,
            node_id,
            detail: detail.into(),
        }
    }
}

/// Validate structural integrity, semantic labels, landmarks, live regions, and
/// focus invariants of an [`AccessibilityTree`].
#[must_use]
pub fn validate_tree(tree: &AccessibilityTree) -> Vec<AccessibilityViolation> {
    let mut violations = Vec::new();
    let index = index_nodes(tree, &mut violations);
    validate_root(tree, &index, &mut violations);
    validate_links_and_cycles(tree, &index, &mut violations);
    validate_focus(tree, &index, &mut violations);
    validate_semantics(tree, &mut violations);
    validate_primary_landmarks(tree, &mut violations);
    violations
}

fn index_nodes<'a>(
    tree: &'a AccessibilityTree,
    violations: &mut Vec<AccessibilityViolation>,
) -> std::collections::BTreeMap<NodeId, &'a Node> {
    let mut index = std::collections::BTreeMap::new();
    for node in &tree.nodes {
        if index.insert(node.id, node).is_some() {
            violations.push(AccessibilityViolation::new(
                ViolationKind::DuplicateNodeId,
                Some(node.id),
                format!("duplicate node id {:?} ({})", node.id, node.semantic_key),
            ));
        }
    }
    index
}

fn validate_root(
    tree: &AccessibilityTree,
    index: &std::collections::BTreeMap<NodeId, &Node>,
    violations: &mut Vec<AccessibilityViolation>,
) {
    let Some(root) = index.get(&tree.root_id) else {
        violations.push(AccessibilityViolation::new(
            ViolationKind::MissingRoot,
            Some(tree.root_id),
            "root_id does not exist in tree.nodes",
        ));
        return;
    };
    if root.role != Role::Window {
        violations.push(AccessibilityViolation::new(
            ViolationKind::InvalidRootRole,
            Some(root.id),
            format!("root node role must be Window, got {:?}", root.role),
        ));
    }
    if root.parent.is_some() {
        violations.push(AccessibilityViolation::new(
            ViolationKind::ParentChildMismatch,
            Some(root.id),
            "root node must not declare a parent",
        ));
    }
    if root.name.trim().is_empty() {
        violations.push(AccessibilityViolation::new(
            ViolationKind::MissingAccessibleName,
            Some(root.id),
            "root Window node must carry a non-empty name",
        ));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum VisitState {
    Active,
    Done,
}

fn validate_links_and_cycles(
    tree: &AccessibilityTree,
    index: &std::collections::BTreeMap<NodeId, &Node>,
    violations: &mut Vec<AccessibilityViolation>,
) {
    for node in &tree.nodes {
        if node.id != tree.root_id {
            match node.parent {
                Some(parent_id) => match index.get(&parent_id) {
                    Some(parent) if parent.children.contains(&node.id) => {}
                    Some(_) => violations.push(AccessibilityViolation::new(
                        ViolationKind::ParentChildMismatch,
                        Some(node.id),
                        format!(
                            "node {} declares parent {:?}, which does not list it as a child",
                            node.semantic_key, parent_id
                        ),
                    )),
                    None => violations.push(AccessibilityViolation::new(
                        ViolationKind::MissingParent,
                        Some(node.id),
                        format!(
                            "node {} references missing parent {:?}",
                            node.semantic_key, parent_id
                        ),
                    )),
                },
                None => violations.push(AccessibilityViolation::new(
                    ViolationKind::MissingParent,
                    Some(node.id),
                    format!("non-root node {} has no parent", node.semantic_key),
                )),
            }
        }
        for child_id in &node.children {
            match index.get(child_id) {
                Some(child) if child.parent == Some(node.id) => {}
                Some(child) => violations.push(AccessibilityViolation::new(
                    ViolationKind::ParentChildMismatch,
                    Some(*child_id),
                    format!(
                        "child {} of {} has mismatched parent {:?}",
                        child.semantic_key, node.semantic_key, child.parent
                    ),
                )),
                None => violations.push(AccessibilityViolation::new(
                    ViolationKind::MissingChild,
                    Some(node.id),
                    format!(
                        "node {} references missing child {:?}",
                        node.semantic_key, child_id
                    ),
                )),
            }
        }
    }
    let mut visited = std::collections::BTreeMap::new();
    if index.contains_key(&tree.root_id) {
        detect_cycles(tree.root_id, index, &mut visited, violations);
    }
    for node in &tree.nodes {
        if !visited.contains_key(&node.id) {
            violations.push(AccessibilityViolation::new(
                ViolationKind::UnreachableNode,
                Some(node.id),
                format!("node {} is not reachable from root", node.semantic_key),
            ));
        }
    }
}

fn detect_cycles(
    start: NodeId,
    index: &std::collections::BTreeMap<NodeId, &Node>,
    visited: &mut std::collections::BTreeMap<NodeId, VisitState>,
    violations: &mut Vec<AccessibilityViolation>,
) {
    // Iterative DFS avoids recursion and detects any back-edge cycle deterministically.
    enum Frame {
        Enter(NodeId),
        Exit(NodeId),
    }
    let mut stack = vec![Frame::Enter(start)];
    while let Some(frame) = stack.pop() {
        match frame {
            Frame::Enter(node_id) => match visited.get(&node_id).copied() {
                Some(VisitState::Done) => {}
                Some(VisitState::Active) => {
                    violations.push(AccessibilityViolation::new(
                        ViolationKind::CycleDetected,
                        Some(node_id),
                        format!("cycle detected involving node {:?}", node_id),
                    ));
                }
                None => {
                    visited.insert(node_id, VisitState::Active);
                    stack.push(Frame::Exit(node_id));
                    if let Some(node) = index.get(&node_id) {
                        for child_id in node.children.iter().rev() {
                            match visited.get(child_id).copied() {
                                Some(VisitState::Active) => {
                                    violations.push(AccessibilityViolation::new(
                                        ViolationKind::CycleDetected,
                                        Some(*child_id),
                                        format!(
                                            "cycle detected from {} to {:?}",
                                            node.semantic_key, child_id
                                        ),
                                    ));
                                }
                                Some(VisitState::Done) => {}
                                None if index.contains_key(child_id) => {
                                    stack.push(Frame::Enter(*child_id));
                                }
                                None => {}
                            }
                        }
                    }
                }
            },
            Frame::Exit(node_id) => {
                visited.insert(node_id, VisitState::Done);
            }
        }
    }
}

fn validate_focus(
    tree: &AccessibilityTree,
    index: &std::collections::BTreeMap<NodeId, &Node>,
    violations: &mut Vec<AccessibilityViolation>,
) {
    if let Some(focus_id) = tree.focused_node_id {
        match index.get(&focus_id) {
            None => violations.push(AccessibilityViolation::new(
                ViolationKind::InvalidFocusTarget,
                Some(focus_id),
                "focused_node_id does not exist in tree.nodes",
            )),
            Some(node) => {
                if !node.state.is_focusable || node.state.is_disabled {
                    violations.push(AccessibilityViolation::new(
                        ViolationKind::NonFocusableTarget,
                        Some(focus_id),
                        format!(
                            "focused_node_id points to non-focusable or disabled node {}",
                            node.semantic_key
                        ),
                    ));
                }
                if !node.state.is_focused {
                    violations.push(AccessibilityViolation::new(
                        ViolationKind::FocusFlagMismatch,
                        Some(focus_id),
                        format!(
                            "focused node {} does not set state.is_focused = true",
                            node.semantic_key
                        ),
                    ));
                }
            }
        }
    }
    for node in &tree.nodes {
        if node.state.is_focused && tree.focused_node_id != Some(node.id) {
            violations.push(AccessibilityViolation::new(
                ViolationKind::FocusFlagMismatch,
                Some(node.id),
                format!(
                    "node {} sets state.is_focused = true but tree.focused_node_id is {:?}",
                    node.semantic_key, tree.focused_node_id
                ),
            ));
        }
    }
    if let Some(modal) = tree
        .nodes
        .iter()
        .rev()
        .find(|node| node.role == Role::Dialog && node.state.is_modal)
        && let Some(focus_id) = tree.focused_node_id
        && index.contains_key(&focus_id)
        && !is_descendant_of(focus_id, modal.id, index, tree.nodes.len())
    {
        violations.push(AccessibilityViolation::new(
            ViolationKind::FocusOutsideModalDialog,
            Some(focus_id),
            format!(
                "focused_node_id {:?} escapes active modal dialog {}",
                focus_id, modal.semantic_key
            ),
        ));
    }
}

fn is_descendant_of(
    candidate: NodeId,
    ancestor: NodeId,
    index: &std::collections::BTreeMap<NodeId, &Node>,
    max_depth: usize,
) -> bool {
    let mut current = Some(candidate);
    let mut remaining = max_depth;
    while let Some(node_id) = current {
        if node_id == ancestor {
            return true;
        }
        if remaining == 0 {
            return false;
        }
        remaining = remaining.saturating_sub(1);
        current = index.get(&node_id).and_then(|node| node.parent);
    }
    false
}

fn validate_semantics(tree: &AccessibilityTree, violations: &mut Vec<AccessibilityViolation>) {
    for node in &tree.nodes {
        if node.requires_accessible_name() && node.name.trim().is_empty() {
            violations.push(AccessibilityViolation::new(
                ViolationKind::MissingAccessibleName,
                Some(node.id),
                format!(
                    "interactive {:?} node {} has an empty accessible name",
                    node.role, node.semantic_key
                ),
            ));
        }
        if node.role == Role::Dialog && node.name.trim().is_empty() {
            violations.push(AccessibilityViolation::new(
                ViolationKind::MissingAccessibleName,
                Some(node.id),
                format!(
                    "dialog node {} has an empty accessible name",
                    node.semantic_key
                ),
            ));
        }
        if node.role.is_landmark() && node.name.trim().is_empty() {
            violations.push(AccessibilityViolation::new(
                ViolationKind::MissingLandmarkLabel,
                Some(node.id),
                format!(
                    "landmark {:?} node {} has an empty label",
                    node.role, node.semantic_key
                ),
            ));
        }
        validate_live_node(node, violations);
        validate_heading_node(node, violations);
    }
}

fn validate_live_node(node: &Node, violations: &mut Vec<AccessibilityViolation>) {
    let has_text = !node.name.trim().is_empty()
        || node
            .value
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty());
    match node.role {
        Role::Status => {
            if node.live != LivePoliteness::Polite {
                violations.push(AccessibilityViolation::new(
                    ViolationKind::InvalidLiveRegion,
                    Some(node.id),
                    format!(
                        "Status node {} must use LivePoliteness::Polite, got {:?}",
                        node.semantic_key, node.live
                    ),
                ));
            }
            if !has_text {
                violations.push(AccessibilityViolation::new(
                    ViolationKind::InvalidLiveRegion,
                    Some(node.id),
                    format!(
                        "Status node {} must carry non-empty announcement text",
                        node.semantic_key
                    ),
                ));
            }
        }
        Role::Alert => {
            if node.live != LivePoliteness::Assertive {
                violations.push(AccessibilityViolation::new(
                    ViolationKind::InvalidLiveRegion,
                    Some(node.id),
                    format!(
                        "Alert node {} must use LivePoliteness::Assertive, got {:?}",
                        node.semantic_key, node.live
                    ),
                ));
            }
            if !has_text {
                violations.push(AccessibilityViolation::new(
                    ViolationKind::InvalidLiveRegion,
                    Some(node.id),
                    format!(
                        "Alert node {} must carry non-empty announcement text",
                        node.semantic_key
                    ),
                ));
            }
        }
        Role::Window
        | Role::Banner
        | Role::Navigation
        | Role::Main
        | Role::Complementary
        | Role::Region
        | Role::Heading
        | Role::Document
        | Role::TextInput
        | Role::Button
        | Role::List
        | Role::ListItem
        | Role::TabList
        | Role::Tab
        | Role::Dialog
        | Role::CheckBox
        | Role::Link
        | Role::Label => {
            if node.live != LivePoliteness::Off && !has_text {
                violations.push(AccessibilityViolation::new(
                    ViolationKind::InvalidLiveRegion,
                    Some(node.id),
                    format!("live node {} must carry non-empty text", node.semantic_key),
                ));
            }
        }
    }
}

fn validate_heading_node(node: &Node, violations: &mut Vec<AccessibilityViolation>) {
    if node.role != Role::Heading {
        return;
    }
    if node.name.trim().is_empty() {
        violations.push(AccessibilityViolation::new(
            ViolationKind::InvalidHeading,
            Some(node.id),
            format!("heading node {} has an empty label", node.semantic_key),
        ));
    }
    let valid_level = node
        .level
        .is_some_and(|level| (MIN_HEADING_LEVEL..=MAX_HEADING_LEVEL).contains(&level));
    if !valid_level {
        violations.push(AccessibilityViolation::new(
            ViolationKind::InvalidHeading,
            Some(node.id),
            format!(
                "heading node {} must have level in {MIN_HEADING_LEVEL}..={MAX_HEADING_LEVEL}, got {:?}",
                node.semantic_key, node.level
            ),
        ));
    }
}

fn validate_primary_landmarks(
    tree: &AccessibilityTree,
    violations: &mut Vec<AccessibilityViolation>,
) {
    let has_fullscreen_onboarding_dialog = tree
        .nodes
        .iter()
        .any(|node| node.role == Role::Dialog && node.semantic_key == "mneme.dialog.onboarding");
    if has_fullscreen_onboarding_dialog {
        return;
    }
    for (role, label) in [
        (Role::Banner, "Banner (header)"),
        (Role::Navigation, "Navigation (sidebar)"),
        (Role::Main, "Main (workspace pane)"),
        (Role::Complementary, "Complementary (context inspector)"),
    ] {
        let present = tree
            .nodes
            .iter()
            .any(|node| node.role == role && !node.name.trim().is_empty());
        if !present {
            violations.push(AccessibilityViolation::new(
                ViolationKind::MissingPrimaryLandmark,
                None,
                format!("primary landmark {label} is missing or unlabeled"),
            ));
        }
    }
}

/// Measured contrast ratio for one non-text focus indicator or active boundary.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct ContrastSample {
    pub theme: String,
    pub control: String,
    pub surface: String,
    pub ratio: f32,
    pub minimum: f32,
}

/// Complete WCAG 2.2 AA contrast audit result (4.5:1 text + 3:1 focus/active non-text).
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct ContrastAudit {
    pub text_tokens_passed: bool,
    pub samples: Vec<ContrastSample>,
}

/// Focus-ring color used for keyboard-focused interactive controls.
#[must_use]
pub fn focus_ring_color(theme: &iced::Theme) -> iced::Color {
    theme.palette().primary
}

/// Verify both the existing 4.5:1 text contrast checks (`design::token_self_check`)
/// and the WCAG 2.2 AA 3:1 non-text contrast threshold for focus rings, active
/// selection borders, popovers, and primary/danger control boundaries in both themes.
pub fn audit_contrast() -> Result<ContrastAudit, Vec<String>> {
    let mut errors = Vec::new();
    let text_tokens_passed = match mneme_desktop::design::token_self_check() {
        Ok(()) => true,
        Err(error) => {
            errors.push(format!("text token check failed: {error}"));
            false
        }
    };
    let mut samples = Vec::new();
    for (mode, theme_name) in [
        (mneme_desktop::design::ThemeMode::Dark, "dark"),
        (mneme_desktop::design::ThemeMode::Light, "light"),
    ] {
        let theme = mneme_desktop::design::theme(mode);
        audit_theme_non_text(&theme, theme_name, &mut samples, &mut errors);
    }
    if errors.is_empty() {
        Ok(ContrastAudit {
            text_tokens_passed,
            samples,
        })
    } else {
        Err(errors)
    }
}

fn audit_theme_non_text(
    theme: &iced::Theme,
    theme_name: &str,
    samples: &mut Vec<ContrastSample>,
    errors: &mut Vec<String>,
) {
    let canvas = theme.palette().background;
    let card = mneme_desktop::design::card(theme)
        .background
        .and_then(solid_color)
        .unwrap_or(canvas);
    let raised = mneme_desktop::design::raised_surface(theme)
        .background
        .and_then(solid_color)
        .unwrap_or(card);
    let input_bg = solid_color(
        mneme_desktop::design::text_input_style(
            theme,
            iced::widget::text_input::Status::Focused { is_hovered: false },
        )
        .background,
    )
    .unwrap_or(card);
    let surfaces = [
        ("canvas", canvas),
        ("card", card),
        ("raised", raised),
        ("input", input_bg),
    ];

    let focused_input_border = mneme_desktop::design::text_input_style(
        theme,
        iced::widget::text_input::Status::Focused { is_hovered: false },
    )
    .border
    .color;
    let focused_editor_border = mneme_desktop::design::editor_style(
        theme,
        iced::widget::text_editor::Status::Focused { is_hovered: false },
    )
    .border
    .color;
    let selected_style = mneme_desktop::design::selectable(mneme_desktop::design::Selected::Yes)(
        theme,
        iced::widget::button::Status::Active,
    );
    let selected_border = selected_style.border.color;
    let popover_border = mneme_desktop::design::popover(theme).border.color;
    let quote_border = mneme_desktop::design::quote(theme).border.color;
    let keyboard_focus_ring = focus_ring_color(theme);
    let primary_fill =
        mneme_desktop::design::primary_button(theme, iced::widget::button::Status::Active)
            .background
            .and_then(solid_color)
            .unwrap_or(theme.palette().primary);
    let danger_fill =
        mneme_desktop::design::danger_button(theme, iced::widget::button::Status::Active)
            .background
            .and_then(solid_color)
            .unwrap_or(theme.palette().danger);

    let controls = [
        ("text_input.focused_border", focused_input_border),
        ("editor.focused_border", focused_editor_border),
        ("selectable.active_border", selected_border),
        ("popover.border", popover_border),
        ("quote.border", quote_border),
        ("keyboard.focus_ring", keyboard_focus_ring),
        ("primary_button.fill", primary_fill),
        ("danger_button.fill", danger_fill),
    ];

    for (control_name, foreground) in controls {
        for (surface_name, background) in surfaces {
            let ratio = contrast_ratio(composite_over(foreground, background), background);
            samples.push(ContrastSample {
                theme: theme_name.to_owned(),
                control: control_name.to_owned(),
                surface: surface_name.to_owned(),
                ratio,
                minimum: MIN_NON_TEXT_CONTRAST,
            });
            if ratio < MIN_NON_TEXT_CONTRAST {
                errors.push(format!(
                    "{theme_name}: {control_name} on {surface_name} contrast is {ratio:.2}:1 (< {MIN_NON_TEXT_CONTRAST:.1}:1)"
                ));
            }
        }
    }

    if let Some(selected_fill) = selected_style.background.and_then(solid_color) {
        let ratio = contrast_ratio(
            composite_over(selected_border, selected_fill),
            selected_fill,
        );
        samples.push(ContrastSample {
            theme: theme_name.to_owned(),
            control: "selectable.active_border".to_owned(),
            surface: "selectable.fill".to_owned(),
            ratio,
            minimum: MIN_NON_TEXT_CONTRAST,
        });
        if ratio < MIN_NON_TEXT_CONTRAST {
            errors.push(format!(
                "{theme_name}: selectable.active_border on selectable.fill contrast is {ratio:.2}:1 (< {MIN_NON_TEXT_CONTRAST:.1}:1)"
            ));
        }
    }
}

fn solid_color(background: iced::Background) -> Option<iced::Color> {
    match background {
        iced::Background::Color(color) => Some(color),
        iced::Background::Gradient(_) => None,
    }
}

fn composite_over(foreground: iced::Color, background: iced::Color) -> iced::Color {
    let alpha = foreground.a.clamp(0.0, FULL_OPAQUE_ALPHA);
    let inverse = FULL_OPAQUE_ALPHA - alpha;
    iced::Color {
        r: foreground.r * alpha + background.r * inverse,
        g: foreground.g * alpha + background.g * inverse,
        b: foreground.b * alpha + background.b * inverse,
        a: FULL_OPAQUE_ALPHA,
    }
}

fn linearize_channel(channel: f32) -> f32 {
    let clamped = channel.clamp(0.0, FULL_OPAQUE_ALPHA);
    if clamped <= SRGB_LINEAR_THRESHOLD {
        clamped / SRGB_LINEAR_DIVISOR
    } else {
        ((clamped + SRGB_GAMMA_OFFSET) / SRGB_GAMMA_SCALE).powf(SRGB_GAMMA_EXPONENT)
    }
}

fn relative_luminance(color: iced::Color) -> f32 {
    LUMINANCE_RED * linearize_channel(color.r)
        + LUMINANCE_GREEN * linearize_channel(color.g)
        + LUMINANCE_BLUE * linearize_channel(color.b)
}

fn contrast_ratio(first: iced::Color, second: iced::Color) -> f32 {
    let lum_first = relative_luminance(first);
    let lum_second = relative_luminance(second);
    let lighter = lum_first.max(lum_second);
    let darker = lum_first.min(lum_second);
    (lighter + LUMINANCE_OFFSET) / (darker + LUMINANCE_OFFSET)
}
