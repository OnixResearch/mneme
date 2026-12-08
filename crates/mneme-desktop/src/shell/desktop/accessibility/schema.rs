//! AccessKit-aligned semantic accessibility tree schema.
//!
//! The data model mirrors `accesskit::{NodeId, Role, Live, Action, Node, Tree, TreeUpdate}`
//! 1:1 so a future native AT-SPI / NSAccessibility / UIA adapter in
//! `brittonr/rats` or `iced` can bridge [`TreeUpdate`] directly without
//! redesigning Mneme's desktop semantic projection.

/// Deterministic 64-bit FNV-1a offset basis.
const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
/// Deterministic 64-bit FNV-1a prime.
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
/// Non-zero fallback identifier when a hash collides with zero.
const NON_ZERO_FALLBACK_ID: u64 = 1;

/// Stable node identifier aligned with `accesskit::NodeId(NonZeroU128 / u64)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub struct NodeId(pub u64);

impl NodeId {
    /// Derive a deterministic non-zero identifier from a stable semantic key.
    #[must_use]
    pub fn from_key(key: &str) -> Self {
        let mut hash = FNV_OFFSET_BASIS;
        for byte in key.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(FNV_PRIME);
        }
        Self(if hash == 0 {
            NON_ZERO_FALLBACK_ID
        } else {
            hash
        })
    }
}

/// AccessKit-aligned semantic role.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum Role {
    Window,
    Banner,
    Navigation,
    Main,
    Complementary,
    Region,
    Heading,
    Document,
    TextInput,
    Button,
    List,
    ListItem,
    TabList,
    Tab,
    Status,
    Alert,
    Dialog,
    CheckBox,
    Link,
    Label,
}

impl Role {
    /// Exact AccessKit role variant name for 1:1 backend conversion.
    #[must_use]
    pub const fn accesskit_name(self) -> &'static str {
        match self {
            Role::Window => "Window",
            Role::Banner => "Banner",
            Role::Navigation => "Navigation",
            Role::Main => "Main",
            Role::Complementary => "Complementary",
            Role::Region => "Region",
            Role::Heading => "Heading",
            Role::Document => "Document",
            Role::TextInput => "TextInput",
            Role::Button => "Button",
            Role::List => "List",
            Role::ListItem => "ListItem",
            Role::TabList => "TabList",
            Role::Tab => "Tab",
            Role::Status => "Status",
            Role::Alert => "Alert",
            Role::Dialog => "Dialog",
            Role::CheckBox => "CheckBox",
            Role::Link => "Link",
            Role::Label => "Label",
        }
    }

    /// Whether this role establishes a structural landmark region.
    #[must_use]
    pub const fn is_landmark(self) -> bool {
        matches!(
            self,
            Role::Banner | Role::Navigation | Role::Main | Role::Complementary | Role::Region
        )
    }

    /// Whether this role represents an interactive control that always requires
    /// a non-empty accessible name.
    #[must_use]
    pub const fn is_interactive(self) -> bool {
        matches!(
            self,
            Role::Button | Role::TextInput | Role::Tab | Role::CheckBox | Role::Link
        )
    }

    /// Whether this role carries live-region announcements.
    #[must_use]
    pub const fn is_live_role(self) -> bool {
        matches!(self, Role::Status | Role::Alert)
    }
}

/// AccessKit-aligned live-region announcement politeness (`accesskit::Live`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum LivePoliteness {
    #[default]
    Off,
    Polite,
    Assertive,
}

/// AccessKit-aligned supported user action (`accesskit::Action`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum NodeAction {
    Focus,
    Click,
    SetValue,
    Expand,
    Collapse,
    ScrollIntoView,
}

/// Semantic state flags for a single accessibility node.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct NodeState {
    pub is_focusable: bool,
    pub is_focused: bool,
    pub is_selected: Option<bool>,
    pub is_disabled: bool,
    pub is_read_only: bool,
    pub is_dirty: bool,
    pub is_expanded: Option<bool>,
    pub is_checked: Option<bool>,
    pub is_modal: bool,
    pub is_busy: bool,
}

/// One node in the AccessKit-aligned semantic accessibility tree.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Node {
    pub id: NodeId,
    pub semantic_key: String,
    pub role: Role,
    pub name: String,
    pub description: Option<String>,
    pub value: Option<String>,
    pub level: Option<u8>,
    pub state: NodeState,
    pub live: LivePoliteness,
    pub actions: Vec<NodeAction>,
    pub children: Vec<NodeId>,
    pub parent: Option<NodeId>,
}

impl Node {
    /// Whether this node is an interactive control requiring a non-empty accessible name.
    #[must_use]
    pub fn requires_accessible_name(&self) -> bool {
        self.role.is_interactive() || (self.role == Role::ListItem && !self.actions.is_empty())
    }
}

/// Honest status of the native OS accessibility bridge in the pinned toolkit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct NativeBridgeStatus {
    pub is_native_supported: bool,
    pub limitation: &'static str,
    pub revisit_trigger: &'static str,
}

impl NativeBridgeStatus {
    /// Current status from the pinned `iced-widgets` / `rats` toolkit.
    #[must_use]
    pub const fn current() -> Self {
        let is_native_supported = match iced_widgets::semantics::NATIVE_ACCESSIBILITY {
            iced_widgets::semantics::NativeAccessibility::Unsupported => false,
        };
        Self {
            is_native_supported,
            limitation: iced_widgets::semantics::LIMITATION,
            revisit_trigger: iced_widgets::semantics::REVISIT_TRIGGER,
        }
    }
}

/// AccessKit-aligned tree header (`accesskit::Tree`).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct TreeHeader {
    pub root_id: NodeId,
    pub toolkit_name: String,
    pub toolkit_version: String,
    pub native_bridge: NativeBridgeStatus,
}

/// AccessKit-aligned full or incremental tree update (`accesskit::TreeUpdate`).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct TreeUpdate {
    pub nodes: Vec<(NodeId, Node)>,
    pub tree: Option<TreeHeader>,
    pub focus: NodeId,
}

/// Complete semantic accessibility tree projected from live desktop shell state.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct AccessibilityTree {
    pub root_id: NodeId,
    pub focused_node_id: Option<NodeId>,
    pub nodes: Vec<Node>,
    pub native_bridge: NativeBridgeStatus,
}

impl AccessibilityTree {
    /// Look up one node by its stable [`NodeId`].
    #[must_use]
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.iter().find(|node| node.id == id)
    }

    /// Look up one node by its stable semantic key.
    #[must_use]
    pub fn find_by_key(&self, key: &str) -> Option<&Node> {
        self.nodes.iter().find(|node| node.semantic_key == key)
    }

    /// Return all nodes matching `role` in preorder traversal.
    #[must_use]
    pub fn nodes_with_role(&self, role: Role) -> Vec<&Node> {
        self.nodes.iter().filter(|node| node.role == role).collect()
    }

    /// Return all focusable nodes in preorder traversal.
    #[must_use]
    pub fn focusable_nodes(&self) -> Vec<&Node> {
        self.nodes
            .iter()
            .filter(|node| node.state.is_focusable && !node.state.is_disabled)
            .collect()
    }

    /// Return all active live-region nodes (`Polite` or `Assertive`).
    #[must_use]
    pub fn live_nodes(&self) -> Vec<&Node> {
        self.nodes
            .iter()
            .filter(|node| node.live != LivePoliteness::Off)
            .collect()
    }

    /// Convert the full tree into an AccessKit-aligned [`TreeUpdate`].
    #[must_use]
    pub fn to_tree_update(&self) -> TreeUpdate {
        TreeUpdate {
            nodes: self
                .nodes
                .iter()
                .cloned()
                .map(|node| (node.id, node))
                .collect(),
            tree: Some(TreeHeader {
                root_id: self.root_id,
                toolkit_name: "mneme-desktop/rats-iced".to_owned(),
                toolkit_version: env!("CARGO_PKG_VERSION").to_owned(),
                native_bridge: self.native_bridge,
            }),
            focus: self.focused_node_id.unwrap_or(self.root_id),
        }
    }

    /// Compute an incremental AccessKit-aligned [`TreeUpdate`] against `previous`.
    #[must_use]
    pub fn diff_update(&self, previous: &AccessibilityTree) -> TreeUpdate {
        let mut changed = Vec::new();
        for node in &self.nodes {
            let is_unchanged = previous.node(node.id).is_some_and(|prior| prior == node);
            if !is_unchanged {
                changed.push((node.id, node.clone()));
            }
        }
        TreeUpdate {
            nodes: changed,
            tree: None,
            focus: self.focused_node_id.unwrap_or(self.root_id),
        }
    }
}

/// Backend adapter seam for bridging [`TreeUpdate`] to a future native AccessKit
/// integration in `brittonr/rats` / `iced`.
pub trait AccessKitBridge {
    fn apply_update(&mut self, update: TreeUpdate);
}

/// In-memory bridge sink that captures every [`TreeUpdate`] for verification.
#[derive(Clone, Debug, Default)]
pub struct RecordingBridge {
    pub updates: Vec<TreeUpdate>,
}

impl AccessKitBridge for RecordingBridge {
    fn apply_update(&mut self, update: TreeUpdate) {
        self.updates.push(update);
    }
}
