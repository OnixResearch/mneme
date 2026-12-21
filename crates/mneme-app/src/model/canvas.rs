//! JSON Canvas 1.0 data, geometry and bounded file storage.
//!
//! The reader and writer retain fields and node kinds they do not interpret.
//! Mneme draws text, file and group nodes; links and future node kinds remain
//! in the document and are written back unchanged.

/// Maximum encoded canvas size accepted on read or write.
pub const FILE_LIMIT: usize = 2 * 1024 * 1024;

/// Maximum number of nodes or edges in one canvas.
const ITEM_LIMIT: usize = 10_000;
/// Maximum number of canvas files one folder operation visits.
const FILE_COUNT_LIMIT: usize = 1_000;
/// Maximum directory depth visited below a vault's canvas directory.
const DIRECTORY_DEPTH_LIMIT: usize = 32;
/// Maximum total filesystem entries inspected for canvas files or rewrites.
const ENTRY_COUNT_LIMIT: usize = 100_000;
/// Maximum directories visited while finding canvas files.
const DIRECTORY_COUNT_LIMIT: usize = 10_000;

/// One JSON Canvas document, retaining unrecognised top-level fields.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct Document {
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub edges: Vec<Edge>,
    #[serde(flatten)]
    pub extra: std::collections::BTreeMap<String, serde_json::Value>,
}

/// One JSON Canvas node. Unknown fields and node kinds are retained.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct Node {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subpath: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    #[serde(
        default,
        rename = "backgroundStyle",
        skip_serializing_if = "Option::is_none"
    )]
    pub background_style: Option<String>,
    #[serde(flatten)]
    pub extra: std::collections::BTreeMap<String, serde_json::Value>,
}

/// One JSON Canvas edge, including endpoints, optional sides, labels and
/// unrecognised fields.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct Edge {
    pub id: String,
    #[serde(rename = "fromNode")]
    pub from_node: String,
    #[serde(default, rename = "fromSide", skip_serializing_if = "Option::is_none")]
    pub from_side: Option<String>,
    #[serde(default, rename = "fromEnd", skip_serializing_if = "Option::is_none")]
    pub from_end: Option<String>,
    #[serde(rename = "toNode")]
    pub to_node: String,
    #[serde(default, rename = "toSide", skip_serializing_if = "Option::is_none")]
    pub to_side: Option<String>,
    #[serde(default, rename = "toEnd", skip_serializing_if = "Option::is_none")]
    pub to_end: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(flatten)]
    pub extra: std::collections::BTreeMap<String, serde_json::Value>,
}

/// A rectangle in canvas document coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A point in canvas document coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// A JSON Canvas connection side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

impl Side {
    /// Decode a JSON Canvas side, leaving unknown strings to their caller.
    pub fn parse(value: &str) -> Option<Side> {
        match value {
            "top" => Some(Side::Top),
            "right" => Some(Side::Right),
            "bottom" => Some(Side::Bottom),
            "left" => Some(Side::Left),
            _ => None,
        }
    }

    /// The JSON Canvas spelling of this side.
    pub fn label(self) -> &'static str {
        match self {
            Side::Top => "top",
            Side::Right => "right",
            Side::Bottom => "bottom",
            Side::Left => "left",
        }
    }
}

impl Node {
    /// The node's rectangle.
    pub fn bounds(&self) -> Bounds {
        Bounds {
            x: self.x as f64,
            y: self.y as f64,
            width: self.width as f64,
            height: self.height as f64,
        }
    }

    /// Whether this node kind is drawn and accepts spatial interaction.
    pub fn is_drawn(&self) -> bool {
        matches!(self.kind.as_str(), "text" | "file" | "group")
    }
}

impl Bounds {
    /// Whether the point lies within this rectangle, including its boundary.
    pub fn contains(self, point: Point) -> bool {
        point.x >= self.x
            && point.y >= self.y
            && point.x <= self.x + self.width
            && point.y <= self.y + self.height
    }

    /// The nearest side to a point, used for drag-to-connect anchors.
    pub fn side_near(self, point: Point) -> Side {
        let distances = [
            ((point.y - self.y).abs(), Side::Top),
            ((point.x - self.x - self.width).abs(), Side::Right),
            ((point.y - self.y - self.height).abs(), Side::Bottom),
            ((point.x - self.x).abs(), Side::Left),
        ];
        distances
            .into_iter()
            .min_by(|left, right| left.0.total_cmp(&right.0))
            .map_or(Side::Top, |(_, side)| side)
    }

    /// The point on `side` facing `toward`, or the nearest side when absent.
    pub fn anchor(self, side: Option<Side>, toward: Point) -> Point {
        let center = Point {
            x: self.x + self.width / 2.0,
            y: self.y + self.height / 2.0,
        };
        let side = side.unwrap_or_else(|| {
            if ((toward.x - center.x) / self.width).abs()
                > ((toward.y - center.y) / self.height).abs()
            {
                if toward.x < center.x {
                    Side::Left
                } else {
                    Side::Right
                }
            } else if toward.y < center.y {
                Side::Top
            } else {
                Side::Bottom
            }
        });
        match side {
            Side::Top => Point {
                x: center.x,
                y: self.y,
            },
            Side::Right => Point {
                x: self.x + self.width,
                y: center.y,
            },
            Side::Bottom => Point {
                x: center.x,
                y: self.y + self.height,
            },
            Side::Left => Point {
                x: self.x,
                y: center.y,
            },
        }
    }
}

impl Document {
    /// Decode JSON Canvas 1.0 data within the file and item limits.
    pub fn parse(bytes: &[u8]) -> Result<Document, String> {
        if bytes.len() > FILE_LIMIT {
            return Err(format!("canvas exceeds the {FILE_LIMIT}-byte limit"));
        }
        let document: Document =
            serde_json::from_slice(bytes).map_err(|error| format!("canvas JSON: {error}"))?;
        document.validate()?;
        Ok(document)
    }

    /// Serialize as bounded JSON Canvas data.
    pub fn to_json(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        let mut bytes =
            serde_json::to_vec_pretty(self).map_err(|error| format!("canvas JSON: {error}"))?;
        bytes.push(b'\n');
        if bytes.len() > FILE_LIMIT {
            return Err(format!("canvas exceeds the {FILE_LIMIT}-byte limit"));
        }
        Ok(bytes)
    }

    /// The node with this id, when present.
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|node| node.id == id)
    }

    /// The topmost drawn node containing this point.
    pub fn hit_test(&self, point: Point) -> Option<&str> {
        self.nodes
            .iter()
            .rev()
            .find(|node| node.is_drawn() && node.bounds().contains(point))
            .map(|node| node.id.as_str())
    }

    /// The two card-edge points for an edge, or `None` if either node is gone.
    pub fn edge_anchors(&self, edge: &Edge) -> Option<(Point, Point)> {
        let from = self.node(&edge.from_node)?.bounds();
        let to = self.node(&edge.to_node)?.bounds();
        let from_side = edge.from_side.as_deref().and_then(Side::parse);
        let to_side = edge.to_side.as_deref().and_then(Side::parse);
        let from_center = Point {
            x: to.x + to.width / 2.0,
            y: to.y + to.height / 2.0,
        };
        let to_center = Point {
            x: from.x + from.width / 2.0,
            y: from.y + from.height / 2.0,
        };
        Some((
            from.anchor(from_side, from_center),
            to.anchor(to_side, to_center),
        ))
    }

    /// Add a text node and return its id.
    pub fn add_text(&mut self) -> Result<String, String> {
        self.ensure_node_room()?;
        let id = self.next_id("text")?;
        let text_count = self.nodes.iter().filter(|node| node.kind == "text").count();
        let offset = i64::try_from(text_count)
            .ok()
            .and_then(|count| count.checked_mul(32))
            .ok_or_else(|| "canvas has too many nodes to place another card".to_owned())?;
        let x = 80_i64
            .checked_add(offset)
            .ok_or_else(|| "canvas card position exceeds the integer range".to_owned())?;
        let y = 340_i64
            .checked_add(offset)
            .ok_or_else(|| "canvas card position exceeds the integer range".to_owned())?;
        self.nodes.push(Node {
            id: id.clone(),
            kind: "text".to_owned(),
            x,
            y,
            width: 360,
            height: 220,
            color: None,
            text: Some("New text".to_owned()),
            file: None,
            subpath: None,
            url: None,
            label: None,
            background: None,
            background_style: None,
            extra: std::collections::BTreeMap::new(),
        });
        Ok(id)
    }

    /// Add a group node and return its id.
    pub fn add_group(&mut self) -> Result<String, String> {
        self.ensure_node_room()?;
        let id = self.next_id("group")?;
        self.nodes.insert(
            0,
            Node {
                id: id.clone(),
                kind: "group".to_owned(),
                x: 40,
                y: 40,
                width: 480,
                height: 320,
                color: Some("5".to_owned()),
                text: None,
                file: None,
                subpath: None,
                url: None,
                label: Some("Group".to_owned()),
                background: None,
                background_style: None,
                extra: std::collections::BTreeMap::new(),
            },
        );
        Ok(id)
    }

    /// Add a note file node at a new position and return its id.
    pub fn add_file(&mut self, file: &str) -> Result<String, String> {
        self.ensure_node_room()?;
        if file.is_empty() || file.len() > 1_024 {
            return Err("note path must contain 1 to 1024 bytes".to_owned());
        }
        let id = self.next_id("file")?;
        let offset = i64::try_from(self.nodes.len())
            .ok()
            .and_then(|count| count.checked_mul(32))
            .ok_or_else(|| "canvas has too many nodes to place another card".to_owned())?;
        let x = 120_i64
            .checked_add(offset)
            .ok_or_else(|| "canvas card position exceeds the integer range".to_owned())?;
        self.nodes.push(Node {
            id: id.clone(),
            kind: "file".to_owned(),
            x,
            y: 120,
            width: 340,
            height: 180,
            color: None,
            text: None,
            file: Some(file.to_owned()),
            subpath: None,
            url: None,
            label: None,
            background: None,
            background_style: None,
            extra: std::collections::BTreeMap::new(),
        });
        Ok(id)
    }

    /// Add a labelled edge between existing nodes.
    pub fn connect(
        &mut self,
        from: &str,
        from_side: Side,
        to: &str,
        to_side: Side,
    ) -> Result<String, String> {
        if self.edges.len() >= ITEM_LIMIT {
            return Err(format!("canvas is limited to {ITEM_LIMIT} edges"));
        }
        if self.node(from).is_none() || self.node(to).is_none() {
            return Err("an edge must connect two existing canvas nodes".to_owned());
        }
        let id = self.next_id("edge")?;
        self.edges.push(Edge {
            id: id.clone(),
            from_node: from.to_owned(),
            from_side: Some(from_side.label().to_owned()),
            from_end: None,
            to_node: to.to_owned(),
            to_side: Some(to_side.label().to_owned()),
            to_end: None,
            color: None,
            label: None,
            extra: std::collections::BTreeMap::new(),
        });
        Ok(id)
    }

    /// Move one node by an integer offset.
    pub fn move_node(&mut self, id: &str, dx: i64, dy: i64) -> Result<(), String> {
        let node = self
            .nodes
            .iter_mut()
            .find(|node| node.id == id)
            .ok_or_else(|| "canvas node no longer exists".to_owned())?;
        node.x = node
            .x
            .checked_add(dx)
            .ok_or_else(|| "canvas node x position exceeds the integer range".to_owned())?;
        node.y = node
            .y
            .checked_add(dy)
            .ok_or_else(|| "canvas node y position exceeds the integer range".to_owned())?;
        Ok(())
    }

    /// Resize one node, refusing dimensions outside the supported card range.
    pub fn resize_node(&mut self, id: &str, width: i64, height: i64) -> Result<(), String> {
        if !(48..=10_000).contains(&width) || !(32..=10_000).contains(&height) {
            return Err("canvas card size must be 48–10000 by 32–10000 pixels".to_owned());
        }
        let node = self
            .nodes
            .iter_mut()
            .find(|node| node.id == id)
            .ok_or_else(|| "canvas node no longer exists".to_owned())?;
        node.width = width;
        node.height = height;
        Ok(())
    }

    /// Replace a text node's Markdown source.
    pub fn set_text(&mut self, id: &str, text: String) -> Result<(), String> {
        if text.len() > FILE_LIMIT {
            return Err(format!(
                "text card exceeds the {FILE_LIMIT}-byte canvas limit"
            ));
        }
        let node = self
            .nodes
            .iter_mut()
            .find(|node| node.id == id && node.kind == "text")
            .ok_or_else(|| "selected text card no longer exists".to_owned())?;
        node.text = Some(text);
        Ok(())
    }

    /// Rewrite exact file-node paths after a note rename or move.
    pub fn rewrite_file_path(&mut self, old: &str, new: &str) -> bool {
        let mut is_changed = false;
        for node in &mut self.nodes {
            if node.kind == "file" && node.file.as_deref() == Some(old) {
                node.file = Some(new.to_owned());
                is_changed = true;
            }
        }
        is_changed
    }

    fn validate(&self) -> Result<(), String> {
        if self.nodes.len() > ITEM_LIMIT || self.edges.len() > ITEM_LIMIT {
            return Err(format!("canvas is limited to {ITEM_LIMIT} nodes and edges"));
        }
        let mut ids = std::collections::BTreeSet::new();
        for node in &self.nodes {
            validate_id(&node.id)?;
            if !ids.insert(node.id.as_str()) {
                return Err(format!("duplicate canvas id {:?}", node.id));
            }
            if node.width <= 0 || node.height <= 0 {
                return Err(format!("canvas node {:?} has a non-positive size", node.id));
            }
            match node.kind.as_str() {
                "text" if node.text.is_none() => {
                    return Err(format!("text node {:?} is missing text", node.id));
                }
                "file" if node.file.as_deref().is_none_or(str::is_empty) => {
                    return Err(format!("file node {:?} is missing file", node.id));
                }
                "link" if node.url.as_deref().is_none_or(str::is_empty) => {
                    return Err(format!("link node {:?} is missing url", node.id));
                }
                "text" | "file" | "link" | "group" => {}
                _ => {}
            }
        }
        for edge in &self.edges {
            validate_id(&edge.id)?;
            if !ids.insert(edge.id.as_str()) {
                return Err(format!("duplicate canvas id {:?}", edge.id));
            }
            validate_id(&edge.from_node)?;
            validate_id(&edge.to_node)?;
        }
        Ok(())
    }

    fn ensure_node_room(&self) -> Result<(), String> {
        if self.nodes.len() >= ITEM_LIMIT {
            Err(format!("canvas is limited to {ITEM_LIMIT} nodes"))
        } else {
            Ok(())
        }
    }

    fn next_id(&self, kind: &str) -> Result<String, String> {
        let sequence = next_sequence()?;
        let process = std::process::id();
        for attempt in 0..=ITEM_LIMIT.saturating_mul(2) {
            let id = format!("{kind}-{process:x}-{sequence:x}-{attempt:x}");
            if self.node(&id).is_none() && !self.edges.iter().any(|edge| edge.id == id) {
                return Ok(id);
            }
        }
        Err("could not allocate a unique canvas id".to_owned())
    }
}

fn next_sequence() -> Result<u64, String> {
    static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    SEQUENCE
        .try_update(
            std::sync::atomic::Ordering::Relaxed,
            std::sync::atomic::Ordering::Relaxed,
            |current| current.checked_add(1),
        )
        .map_err(|_| "canvas temporary-name sequence exhausted".to_owned())
}

fn validate_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 256 {
        Err("canvas ids must contain 1 to 256 bytes".to_owned())
    } else {
        Ok(())
    }
}

/// A set of exact canvas-file rewrites prepared before a note move commits.
pub struct RewritePlan {
    root: std::path::PathBuf,
    files: Vec<PlannedFile>,
}

struct PlannedFile {
    relative: String,
    before: Vec<u8>,
    after: Vec<u8>,
}

impl RewritePlan {
    /// The number of canvas files whose file-node paths will change.
    #[allow(unknown_lints, usize_in_public_api)] // the file list is capped at FILE_COUNT_LIMIT
    pub fn file_count(&self) -> usize {
        self.files.len()
    }
}

/// Bounded JSON Canvas file operations.
pub struct Store;

impl Store {
    /// The configuration-directory location for canvases of a workspace vault.
    pub fn workspace_directory(
        settings: &std::path::Path,
        workspace: &std::path::Path,
    ) -> std::path::PathBuf {
        let root = std::fs::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
        let digest =
            mneme_core::ContentDigest::of_source_bytes(root.as_os_str().as_encoded_bytes());
        settings.join("canvases").join(digest.to_hex())
    }

    /// Read a canvas by a relative path under its vault's canvas directory.
    pub fn read(directory: &std::path::Path, relative: &str) -> Result<Document, String> {
        let path = checked_path(directory, relative, false)?;
        let bytes = read_bounded(&path)?;
        Document::parse(&bytes).map_err(|error| format!("canvas {}: {error}", path.display()))
    }

    /// Create a new canvas, refusing to replace an existing file.
    pub fn create(
        directory: &std::path::Path,
        relative: &str,
        document: &Document,
    ) -> Result<std::path::PathBuf, String> {
        let path = checked_path(directory, relative, true)?;
        if path.exists() {
            return Err(format!("canvas {} already exists", path.display()));
        }
        let bytes = document.to_json()?;
        atomic_write(&path, &bytes)?;
        Ok(path)
    }

    /// Atomically replace a canvas at a relative path under its directory.
    pub fn write(
        directory: &std::path::Path,
        relative: &str,
        document: &Document,
    ) -> Result<(), String> {
        let path = checked_path(directory, relative, true)?;
        let bytes = document.to_json()?;
        atomic_write(&path, &bytes)
    }

    /// List the relative paths of canvas files under a vault directory.
    pub fn files(directory: &std::path::Path) -> Result<Vec<String>, String> {
        if !directory.exists() {
            return Ok(Vec::new());
        }
        let root = std::fs::canonicalize(directory)
            .map_err(|error| format!("canvas directory {}: {error}", directory.display()))?;
        let paths = collect_files(&root)?;
        let mut files = paths
            .iter()
            .filter_map(|path| path.strip_prefix(&root).ok())
            .map(|path| {
                path.to_str()
                    .map(str::to_owned)
                    .ok_or_else(|| "canvas path is not valid UTF-8".to_owned())
            })
            .collect::<Result<Vec<_>, _>>()?;
        files.sort();
        Ok(files)
    }

    /// Prepare every matching canvas rewrite before the note move commits.
    pub fn plan_rewrite(
        directory: &std::path::Path,
        old: &str,
        new: &str,
    ) -> Result<RewritePlan, String> {
        if !directory.exists() {
            return Ok(RewritePlan {
                root: directory.to_path_buf(),
                files: Vec::new(),
            });
        }
        let root = std::fs::canonicalize(directory)
            .map_err(|error| format!("canvas directory {}: {error}", directory.display()))?;
        let paths = collect_files(&root)?;
        let mut files = Vec::with_capacity(paths.len());
        for path in paths {
            let before = read_bounded(&path)
                .map_err(|error| format!("canvas {}: {error}", path.display()))?;
            let mut document = Document::parse(&before)
                .map_err(|error| format!("canvas {}: {error}", path.display()))?;
            if document.rewrite_file_path(old, new) {
                let after = document.to_json()?;
                let relative = path
                    .strip_prefix(&root)
                    .ok()
                    .and_then(std::path::Path::to_str)
                    .ok_or_else(|| "canvas path is not valid UTF-8".to_owned())?
                    .to_owned();
                files.push(PlannedFile {
                    relative,
                    before,
                    after,
                });
            }
        }
        Ok(RewritePlan { root, files })
    }

    /// Apply a prepared rewrite, rolling back already-written files on failure.
    pub fn apply_rewrite(plan: RewritePlan) -> Result<(), String> {
        verify_plan(&plan)?;
        apply_files(&plan)
    }
}

fn verify_plan(plan: &RewritePlan) -> Result<(), String> {
    for file in &plan.files {
        let path = checked_path(&plan.root, &file.relative, false)?;
        let current = read_bounded(&path)?;
        if current != file.before {
            return Err(format!(
                "canvas {} changed during the note move",
                path.display()
            ));
        }
    }
    Ok(())
}

fn apply_files(plan: &RewritePlan) -> Result<(), String> {
    let mut applied = Vec::with_capacity(plan.files.len());
    for file in &plan.files {
        let result = write_plan_bytes(&plan.root, &file.relative, &file.after);
        if let Err(error) = result {
            let rollback = rollback_files(&plan.root, &plan.files, &applied);
            return Err(match rollback {
                Some(rollback_error) => format!("{error}; rollback failed: {rollback_error}"),
                None => error,
            });
        }
        applied.push(file.relative.as_str());
    }
    Ok(())
}

fn rollback_files(
    root: &std::path::Path,
    files: &[PlannedFile],
    applied: &[&str],
) -> Option<String> {
    for relative in applied.iter().rev() {
        let file = files.iter().find(|file| file.relative == **relative)?;
        if let Err(error) = write_plan_bytes(root, &file.relative, &file.before) {
            return Some(error);
        }
    }
    None
}

fn write_plan_bytes(root: &std::path::Path, relative: &str, bytes: &[u8]) -> Result<(), String> {
    let path = checked_path(root, relative, true)?;
    atomic_write(&path, bytes)
}

fn checked_path(
    directory: &std::path::Path,
    relative: &str,
    create_parents: bool,
) -> Result<std::path::PathBuf, String> {
    let suffix = checked_relative(relative)?;
    if create_parents {
        std::fs::create_dir_all(directory)
            .map_err(|error| format!("canvas directory {}: {error}", directory.display()))?;
    }
    let root = std::fs::canonicalize(directory)
        .map_err(|error| format!("canvas directory {}: {error}", directory.display()))?;
    let mut current = root.clone();
    let components: Vec<_> = suffix.components().collect();
    for (position, component) in components.iter().enumerate() {
        let std::path::Component::Normal(name) = component else {
            return Err("canvas path must stay inside its vault directory".to_owned());
        };
        current.push(name);
        let is_final = position + 1 == components.len();
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(format!("canvas path {} is a symlink", current.display()));
            }
            Ok(metadata) if !is_final && !metadata.is_dir() => {
                return Err(format!(
                    "canvas parent {} is not a directory",
                    current.display()
                ));
            }
            Ok(_) => {}
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound && create_parents && !is_final =>
            {
                std::fs::create_dir(&current)
                    .map_err(|error| format!("canvas directory {}: {error}", current.display()))?;
            }
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound && create_parents && is_final =>
            {
                return Ok(current);
            }
            Err(error) => return Err(format!("canvas path {}: {error}", current.display())),
        }
        if !is_final {
            let actual = std::fs::canonicalize(&current)
                .map_err(|error| format!("canvas parent {}: {error}", current.display()))?;
            if !actual.starts_with(&root) {
                return Err("canvas path must stay inside its vault directory".to_owned());
            }
        }
    }
    Ok(current)
}

fn checked_relative(relative: &str) -> Result<std::path::PathBuf, String> {
    if relative.is_empty() || relative.len() > 1_024 || relative.contains('\\') {
        return Err(
            "canvas path must contain 1 to 1024 UTF-8 bytes using forward slashes".to_owned(),
        );
    }
    let path = std::path::Path::new(relative);
    if path.is_absolute()
        || path.extension().and_then(std::ffi::OsStr::to_str) != Some("canvas")
        || path
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return Err(
            "canvas path must be a relative .canvas path without parent components".to_owned(),
        );
    }
    Ok(path.to_path_buf())
}

fn collect_files(root: &std::path::Path) -> Result<Vec<std::path::PathBuf>, String> {
    let mut pending = Vec::with_capacity(DIRECTORY_COUNT_LIMIT);
    pending.push((root.to_path_buf(), 0_usize));
    let mut files = Vec::with_capacity(FILE_COUNT_LIMIT);
    let mut directories = 1_usize;
    let mut entries_seen = 0_usize;
    while let Some((directory, depth)) = pending.pop() {
        let entries = std::fs::read_dir(&directory)
            .map_err(|error| format!("canvas directory {}: {error}", directory.display()))?;
        for entry in entries {
            if entries_seen >= ENTRY_COUNT_LIMIT {
                return Err(format!(
                    "canvas file scan exceeds {ENTRY_COUNT_LIMIT} filesystem entries"
                ));
            }
            entries_seen += 1;
            let entry = entry.map_err(|error| format!("canvas directory entry: {error}"))?;
            let path = entry.path();
            let name = entry.file_name();
            let file_type = entry
                .file_type()
                .map_err(|error| format!("canvas path {}: {error}", path.display()))?;
            if file_type.is_symlink() {
                if path.extension().and_then(std::ffi::OsStr::to_str) == Some("canvas") {
                    return Err(format!("canvas {} is a symlink", path.display()));
                }
                continue;
            }
            if file_type.is_dir() {
                if name == mneme_store::FOLDER_WORKSPACE_DIRECTORY {
                    continue;
                }
                if depth >= DIRECTORY_DEPTH_LIMIT {
                    return Err(format!(
                        "canvas directory depth exceeds {DIRECTORY_DEPTH_LIMIT}"
                    ));
                }
                if directories >= DIRECTORY_COUNT_LIMIT {
                    return Err(format!(
                        "canvas file scan exceeds {DIRECTORY_COUNT_LIMIT} directories"
                    ));
                }
                directories += 1;
                pending.push((path, depth + 1));
            } else if file_type.is_file()
                && path.extension().and_then(std::ffi::OsStr::to_str) == Some("canvas")
            {
                if files.len() >= FILE_COUNT_LIMIT {
                    return Err(format!(
                        "vault has more than {FILE_COUNT_LIMIT} canvas files"
                    ));
                }
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

fn read_bounded(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let metadata = std::fs::metadata(path).map_err(|error| error.to_string())?;
    if metadata.len() > FILE_LIMIT as u64 {
        return Err(format!("file exceeds the {FILE_LIMIT}-byte limit"));
    }
    let capacity = usize::try_from(metadata.len()).unwrap_or(FILE_LIMIT);
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let mut limited = std::io::Read::take(file, (FILE_LIMIT + 1) as u64);
    let mut bytes = Vec::with_capacity(capacity);
    std::io::Read::read_to_end(&mut limited, &mut bytes).map_err(|error| error.to_string())?;
    if bytes.len() > FILE_LIMIT {
        return Err(format!("file exceeds the {FILE_LIMIT}-byte limit"));
    }
    Ok(bytes)
}

fn atomic_write(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > FILE_LIMIT {
        return Err(format!("canvas exceeds the {FILE_LIMIT}-byte limit"));
    }
    let parent = path
        .parent()
        .ok_or_else(|| format!("canvas {} has no parent directory", path.display()))?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("canvas directory {}: {error}", parent.display()))?;
    if let Ok(metadata) = std::fs::symlink_metadata(path)
        && metadata.file_type().is_symlink()
    {
        return Err(format!("canvas {} is a symlink", path.display()));
    }
    let name = path
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .ok_or_else(|| "canvas filename is not valid UTF-8".to_owned())?;
    let sequence = next_sequence()?;
    let staged = parent.join(format!(".{name}.{}-{sequence:x}.tmp", std::process::id()));
    let result = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staged)
        .and_then(|mut file| {
            std::io::Write::write_all(&mut file, bytes)?;
            file.sync_all()?;
            std::fs::rename(&staged, path)
        });
    if let Err(error) = result {
        if let Err(cleanup_error) = std::fs::remove_file(&staged)
            && cleanup_error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(format!(
                "canvas {}: {error} (cleanup failed: {cleanup_error})",
                path.display()
            ));
        }
        return Err(format!("canvas {}: {error}", path.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn round_trip_keeps_unknown_fields_and_node_kinds() {
        let source = br##"{"nodes":[{"id":"future","type":"future-kind","x":1,"y":2,"width":30,"height":40,"plugin":{"nested":[1,true]}},{"id":"web","type":"link","x":5,"y":6,"width":80,"height":40,"url":"https://example.test","futureNodeField":"kept"}],"edges":[{"id":"edge","fromNode":"future","toNode":"web","label":"refers","fromSide":"bottom","toSide":"top","futureEdgeField":7}],"pluginRoot":{"enabled":true}}"##;
        let document = super::Document::parse(source).expect("valid JSON Canvas");
        let encoded = document.to_json().expect("serialize");
        let before: serde_json::Value = serde_json::from_slice(source).expect("source JSON");
        let after: serde_json::Value = serde_json::from_slice(&encoded).expect("saved JSON");
        assert_eq!(after, before);
    }

    #[test]
    fn topmost_drawn_card_wins_hit_test_and_edges_use_named_sides() {
        let source = br##"{"nodes":[{"id":"back","type":"text","x":0,"y":0,"width":100,"height":100,"text":"back"},{"id":"front","type":"group","x":20,"y":20,"width":100,"height":100,"label":"front"},{"id":"hidden","type":"link","x":20,"y":20,"width":100,"height":100,"url":"https://example.test"}],"edges":[{"id":"e","fromNode":"back","fromSide":"right","toNode":"front","toSide":"left"}]}"##;
        let document = super::Document::parse(source).expect("valid JSON Canvas");
        assert_eq!(
            document.hit_test(super::Point { x: 50.0, y: 50.0 }),
            Some("front")
        );
        assert_eq!(
            document.hit_test(super::Point { x: 101.0, y: 50.0 }),
            Some("front")
        );
        assert_eq!(document.hit_test(super::Point { x: 121.0, y: 121.0 }), None);
        let anchors = document.edge_anchors(&document.edges[0]).expect("nodes");
        assert_eq!(anchors.0, super::Point { x: 100.0, y: 50.0 });
        assert_eq!(anchors.1, super::Point { x: 20.0, y: 70.0 });
    }

    #[test]
    fn new_group_sits_behind_existing_cards() {
        let mut document = super::Document::default();
        let file = document.add_file("note.md").expect("file card");
        let group = document.add_group().expect("group");
        assert_eq!(document.nodes[0].id, group);
        assert_eq!(
            document.hit_test(super::Point { x: 130.0, y: 130.0 }),
            Some(file.as_str())
        );
    }

    #[test]
    fn bounded_write_refuses_replacement() {
        let directory = tempfile::tempdir().expect("canvas directory");
        let document = super::Document::default();
        super::Store::create(directory.path(), "Map.canvas", &document).expect("create");
        let error =
            super::Store::create(directory.path(), "Map.canvas", &document).expect_err("exists");
        assert!(error.contains("already exists"), "{error}");
        let oversized = super::Document {
            extra: [(
                "payload".to_owned(),
                serde_json::Value::String("x".repeat(super::FILE_LIMIT)),
            )]
            .into_iter()
            .collect(),
            ..super::Document::default()
        };
        assert!(oversized.to_json().is_err());
    }

    #[test]
    fn workspace_location_stays_in_settings_directory() {
        let settings = tempfile::tempdir().expect("settings directory");
        let workspace = tempfile::tempdir().expect("workspace directory");
        let directory = super::Store::workspace_directory(settings.path(), workspace.path());
        assert!(directory.starts_with(settings.path()));
        assert!(!directory.starts_with(workspace.path()));
    }

    #[test]
    fn relative_path_refuses_parent_components_and_symlinks() {
        let directory = tempfile::tempdir().expect("canvas directory");
        assert!(super::Store::read(directory.path(), "../outside.canvas").is_err());
        assert!(super::Store::read(directory.path(), "absolute/path.txt").is_err());
        let outside = tempfile::tempdir().expect("outside");
        let link = directory.path().join("linked");
        if std::os::unix::fs::symlink(outside.path(), &link).is_ok() {
            assert!(super::Store::read(directory.path(), "linked/map.canvas").is_err());
        }
    }

    #[test]
    fn rename_plan_rewrites_only_exact_file_node_paths() {
        let directory = tempfile::tempdir().expect("canvas directory");
        let mut document = super::Document::default();
        document.add_file("folder/old.md").expect("file card");
        document.add_file("folder/old note.md").expect("other card");
        super::Store::create(directory.path(), "one.canvas", &document).expect("canvas");
        let plan = super::Store::plan_rewrite(directory.path(), "folder/old.md", "new.md")
            .expect("plan rewrite");
        assert_eq!(plan.file_count(), 1);
        super::Store::apply_rewrite(plan).expect("apply rewrite");
        let saved = super::Store::read(directory.path(), "one.canvas").expect("read");
        assert_eq!(saved.nodes[0].file.as_deref(), Some("new.md"));
        assert_eq!(saved.nodes[1].file.as_deref(), Some("folder/old note.md"));
    }

    #[test]
    fn invalid_required_fields_and_duplicate_ids_are_refused() {
        let missing_text =
            br##"{"nodes":[{"id":"a","type":"text","x":0,"y":0,"width":1,"height":1}]}"##;
        assert!(super::Document::parse(missing_text).is_err());
        let duplicate = br##"{"nodes":[{"id":"a","type":"group","x":0,"y":0,"width":1,"height":1},{"id":"a","type":"group","x":2,"y":2,"width":1,"height":1}]}"##;
        assert!(super::Document::parse(duplicate).is_err());
    }
}
