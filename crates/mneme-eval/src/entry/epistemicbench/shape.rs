//! The JSON object shape of a report, checked before it is typed.
//!
//! [`read_report`] first refuses report bytes in which any object, at any
//! depth, repeats a member name: a map-building parser keeps only one of the
//! two, so a first-member reader and the verifier would read different
//! reports from the same authenticated bytes. The same pass over the raw
//! bytes refuses a cardinality no report has (an array of more than
//! [`MAX_ITEMS`] items, an object of more than [`MAX_MEMBERS`] members, more
//! than [`MAX_VALUES`] values in all) and a member name or string value whose
//! decoded text is longer than [`MAX_TEXT_BYTES`], measured before any
//! string is decoded, so the parser never expands or allocates one. Only
//! then are the bytes parsed into a generic JSON value and checked against
//! [`REPORT`], one value at a time: every object must be an object (not an
//! array of its values), must hold exactly its schema keys (a nullable field
//! must be present, holding `null` or a value), every scalar must have its
//! schema type and every string at most [`MAX_TEXT_BYTES`] bytes. Only a
//! value that passes is read into [`super::schema::Report`]. Key order and
//! whitespace are free; JSON objects are unordered.
//!
//! Every stage reports into one [`Diagnostics`] budget: at most
//! [`MAX_DIAGNOSTICS`] defects, each rendered into at most
//! [`MAX_DEFECT_BYTES`] bytes as it is written, with names taken from the
//! input and control characters escaped, so each defect is one line. A
//! verifier that checks the typed report next reports into the same budget.

mod members;

/// One node of the expected JSON shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Node {
    Text,
    Unsigned,
    Signed,
    Flag,
    /// `null` or the inner shape; the key must still be present.
    Nullable(&'static Node),
    List(&'static Node),
    /// An object holding exactly these keys.
    Record(&'static [(&'static str, Node)]),
    /// An object holding exactly one of these keys (an externally tagged enum).
    OneOf(&'static [(&'static str, Node)]),
}

const NULLABLE_UNSIGNED: Node = Node::Nullable(&Node::Unsigned);

const RETRIEVAL: Node = Node::Record(&[("queries", Node::Unsigned), ("hits", Node::Unsigned)]);

const CONTROLS: Node = Node::Record(&[("checked", Node::Unsigned), ("passed", Node::Unsigned)]);

const VIOLATION: Node = Node::Record(&[("kind", Node::Text), ("count", Node::Unsigned)]);

const COST: Node = Node::Record(&[
    ("elapsed_ns", Node::Unsigned),
    ("process_peak_rss_bytes", NULLABLE_UNSIGNED),
    ("rss_delta_bytes", Node::Nullable(&Node::Signed)),
]);

const DIMENSION: Node = Node::Record(&[
    ("dimension", Node::Text),
    ("passed", Node::Flag),
    ("operations", Node::List(&Node::Text)),
    ("retrieval", RETRIEVAL),
    ("controls", CONTROLS),
    ("violations", Node::List(&VIOLATION)),
    ("violation_total", Node::Unsigned),
    ("cost", COST),
]);

const OPERATION: Node = Node::Record(&[
    ("operation", Node::Text),
    ("cache", Node::Text),
    ("samples", Node::Unsigned),
    ("p50_ns", NULLABLE_UNSIGNED),
    ("p95_ns", NULLABLE_UNSIGNED),
    ("p99_ns", NULLABLE_UNSIGNED),
    ("ops_per_sec", NULLABLE_UNSIGNED),
]);

const TIER: Node = Node::Record(&[
    ("notes", Node::Unsigned),
    ("load1_centis", NULLABLE_UNSIGNED),
    ("storage_bytes", Node::Unsigned),
    ("retrieval", RETRIEVAL),
    ("violations", Node::List(&VIOLATION)),
    ("violation_total", Node::Unsigned),
    ("operations", Node::List(&OPERATION)),
    ("cost", COST),
]);

const METRIC: Node = Node::Record(&[
    ("name", Node::Text),
    ("unit", Node::Text),
    ("value", Node::Unsigned),
]);

const STATUS: Node = Node::OneOf(&[
    (
        "executed",
        Node::Record(&[
            ("adapter_version", Node::Text),
            ("runtime_version", Node::Text),
            ("dataset_digest", Node::Text),
            ("metrics", Node::List(&METRIC)),
            ("receipt_digest", Node::Text),
        ]),
    ),
    ("unavailable", Node::Record(&[("reason", Node::Text)])),
]);

const COMPARATOR: Node = Node::Record(&[
    ("name", Node::Text),
    ("upstream", Node::Text),
    ("runtime", Node::Text),
    ("status", STATUS),
]);

const SPEC: Node = Node::Record(&[
    ("suite", Node::Text),
    ("roster_version", Node::Text),
    ("dimensions", Node::List(&Node::Text)),
    ("tiers", Node::List(&Node::Unsigned)),
    ("seed", Node::Unsigned),
    ("recall_queries", Node::Unsigned),
    ("retractions", Node::Unsigned),
    ("engine", Node::Text),
    (
        "harness",
        Node::Record(&[
            ("crate_version", Node::Text),
            ("source_digest", Node::Text),
            ("lock_digest", Node::Text),
        ]),
    ),
    (
        "corpus",
        Node::Record(&[("generator", Node::Text), ("manifest_digest", Node::Text)]),
    ),
    ("unexecuted_axes", Node::List(&Node::Text)),
]);

/// The whole report's shape.
pub const REPORT: Node = Node::Record(&[
    ("format", Node::Text),
    ("spec", SPEC),
    ("spec_digest", Node::Text),
    (
        "mneme",
        Node::Record(&[
            ("integrity", Node::List(&DIMENSION)),
            ("scaling", Node::List(&TIER)),
        ]),
    ),
    ("comparators", Node::List(&COMPARATOR)),
    ("violation_total", Node::Unsigned),
    ("passed", Node::Flag),
    ("report_digest", Node::Text),
]);

/// The most items one report array may hold; no report needs more.
const MAX_ITEMS: usize = 64;

/// The most members one report object may hold; no report needs more.
const MAX_MEMBERS: usize = 64;

/// The most JSON values one report may hold; no report needs more.
const MAX_VALUES: usize = 65_536;

/// The longest string one report field may hold, in bytes.
const MAX_TEXT_BYTES: usize = 4_096;

/// The most defects one verification reports, across every stage.
const MAX_DIAGNOSTICS: usize = 32;

/// The most bytes one reported defect holds, its cut marker included.
const MAX_DEFECT_BYTES: usize = 512;

/// The most bytes a line prefix takes of a reported defect's
/// [`MAX_DEFECT_BYTES`], its cut marker included; the rest is left for the
/// defect.
const MAX_PREFIX_BYTES: usize = 256;

/// The most bytes every reported defect holds together.
const MAX_DIAGNOSTIC_BYTES: usize = 16 * 1_024;

/// What a cut text ends with.
const CUT: char = '…';

/// Text written up to a byte limit, control characters escaped; a write past
/// the limit fails and marks the text cut, so rendering stops instead of
/// copying the rest. A cut text ends with [`CUT`] within the limit.
struct Bounded {
    text: String,
    limit_bytes: usize,
    is_cut: bool,
}

impl Bounded {
    fn new(limit_bytes: usize) -> Self {
        Bounded {
            text: String::new(),
            limit_bytes,
            is_cut: false,
        }
    }

    /// Add one character, unless it would pass the limit.
    fn put(&mut self, character: char) -> std::fmt::Result {
        if self.text.len().saturating_add(character.len_utf8()) > self.limit_bytes {
            self.is_cut = true;
            return Err(std::fmt::Error);
        }
        self.text.push(character);
        Ok(())
    }

    /// The text, ending with [`CUT`] when it was cut; never longer than the
    /// limit.
    fn finish(mut self) -> String {
        if self.is_cut {
            let room = self.limit_bytes.saturating_sub(CUT.len_utf8());
            for _excess in 0..self.text.len() {
                if self.text.len() <= room {
                    break;
                }
                self.text.pop();
            }
            self.text.push(CUT);
        }
        debug_assert!(
            self.text.len() <= self.limit_bytes,
            "the text stayed bounded"
        );
        debug_assert!(!self.text.contains('\n'), "the text is one line");
        self.text
    }
}

impl std::fmt::Write for Bounded {
    fn write_str(&mut self, piece: &str) -> std::fmt::Result {
        for character in piece.chars() {
            if character.is_control() {
                character
                    .escape_default()
                    .try_for_each(|escaped| self.put(escaped))?;
            } else {
                self.put(character)?;
            }
        }
        Ok(())
    }
}

/// The defects every stage of one verification found, under one budget: at
/// most [`MAX_DIAGNOSTICS`] defects and [`MAX_DIAGNOSTIC_BYTES`] bytes, each
/// defect rendered as one line after the sink's prefix, the two together cut
/// at [`MAX_DEFECT_BYTES`] as they are rendered. A defect past the budget is
/// not rendered; it sets the overflow flag, and the list then ends with one
/// more line, kept apart from the budgeted defects, saying so.
#[derive(Debug, Default)]
pub struct Diagnostics {
    prefix: String,
    found: Vec<String>,
    bytes: usize,
    reported: u64,
    is_overflowed: bool,
}

impl Diagnostics {
    pub fn new() -> Self {
        Diagnostics::default()
    }

    /// A sink whose every line starts with `prefix`, itself rendered within
    /// [`MAX_PREFIX_BYTES`] with control characters escaped, so a long
    /// prefix still leaves room for the defect; the prefix counts against
    /// each line's [`MAX_DEFECT_BYTES`].
    pub fn prefixed(prefix: std::fmt::Arguments<'_>) -> Self {
        Diagnostics {
            prefix: render(MAX_PREFIX_BYTES, format_args!("{prefix}")),
            ..Diagnostics::default()
        }
    }

    /// Report one defect, rendering it within the budget; `false` once the
    /// budget is spent, when this defect was counted but not kept.
    pub fn push(&mut self, defect: std::fmt::Arguments<'_>) -> bool {
        self.reported = self.reported.saturating_add(1);
        let room = MAX_DIAGNOSTIC_BYTES.saturating_sub(self.bytes);
        if self.is_full() || room == 0 {
            self.is_overflowed = true;
            return false;
        }
        let prefix = self.prefix.as_str();
        let text = render(room.min(MAX_DEFECT_BYTES), format_args!("{prefix}{defect}"));
        self.bytes = self.bytes.saturating_add(text.len());
        self.found.push(text);
        debug_assert!(
            self.found.len() <= MAX_DIAGNOSTICS,
            "the count stayed bounded"
        );
        debug_assert!(
            self.bytes <= MAX_DIAGNOSTIC_BYTES,
            "the bytes stayed bounded"
        );
        true
    }

    /// Whether no further defect can be kept.
    pub fn is_full(&self) -> bool {
        self.found.len() >= MAX_DIAGNOSTICS
    }

    /// How many defects were reported, kept or not.
    pub fn reported(&self) -> u64 {
        self.reported
    }

    /// The kept defects, then one line, prefixed and within
    /// [`MAX_DEFECT_BYTES`] too, when a defect was found past the budget:
    /// only a defect actually found and dropped is announced.
    pub fn into_defects(mut self) -> Vec<String> {
        let kept = super::count_of(self.found.iter());
        if self.is_overflowed {
            let dropped = self.reported.saturating_sub(kept);
            let prefix = self.prefix.as_str();
            self.found.push(render(
                MAX_DEFECT_BYTES,
                format_args!(
                    "{prefix}the check stopped after reporting {kept} defects; at least {dropped} more were found"
                ),
            ));
        }
        debug_assert_eq!(
            self.is_overflowed,
            self.reported > kept,
            "only a dropped defect overflows"
        );
        self.found
    }
}

/// `text` rendered as one line of at most `limit_bytes` bytes, control
/// characters escaped, cut with [`CUT`] when it does not fit.
fn render(limit_bytes: usize, text: std::fmt::Arguments<'_>) -> String {
    let mut bounded = Bounded::new(limit_bytes);
    // A write past the limit fails only to stop rendering; the cut text is
    // kept.
    if std::fmt::write(&mut bounded, text).is_err() {
        debug_assert!(bounded.is_cut, "only a cut stops rendering");
    }
    bounded.finish()
}

/// One value still to check: the value, its expected node and its JSON path.
type Pending<'a> = (&'a serde_json::Value, Node, String);

/// Every place `value` departs from `node`, each named by its JSON path.
pub fn defects(value: &serde_json::Value, node: Node) -> Vec<String> {
    let mut diagnostics = Diagnostics::new();
    check(value, node, &mut diagnostics);
    diagnostics.into_defects()
}

/// Check `value` against `node` one value at a time, reporting into
/// `diagnostics`; the walk stops once the budget is spent or after
/// [`MAX_VALUES`] values.
fn check(value: &serde_json::Value, node: Node, diagnostics: &mut Diagnostics) {
    let mut pending: Vec<Pending<'_>> = Vec::with_capacity(64);
    pending.push((value, node, "$".to_owned()));
    debug_assert_eq!(pending.len(), 1, "the walk starts at the root");
    for _visit in 0..MAX_VALUES {
        let Some((value, node, path)) = pending.pop() else {
            return;
        };
        if let Some(expected) = scalar_defect(value, node) {
            diagnostics.push(format_args!("{path} must be {expected}"));
        }
        children(value, node, &path, (&mut pending, diagnostics));
        if diagnostics.is_full() {
            return;
        }
    }
    if !pending.is_empty() {
        debug_assert!(!diagnostics.is_full(), "a full budget stops the walk first");
        diagnostics.push(format_args!(
            "the report holds more than {MAX_VALUES} values"
        ));
    }
}

/// What a scalar node requires, when `value` does not meet it; `None` for
/// a value that does and for a composite node.
fn scalar_defect(value: &serde_json::Value, node: Node) -> Option<&'static str> {
    let (is_expected, expected) = if node == Node::Text {
        let is_bounded = value
            .as_str()
            .is_some_and(|text| text.len() <= MAX_TEXT_BYTES);
        (is_bounded, "a string of at most 4096 bytes")
    } else if node == Node::Unsigned {
        (value.is_u64(), "an unsigned integer")
    } else if node == Node::Signed {
        (value.is_i64(), "a signed integer")
    } else if node == Node::Flag {
        (value.is_boolean(), "a boolean")
    } else {
        return None;
    };
    (!is_expected).then_some(expected)
}

/// The values a check still has to visit, and where it reports.
type Walk<'w, 'a> = (&'w mut Vec<Pending<'a>>, &'w mut Diagnostics);

/// Queue the values inside `value` a composite node requires, each with its
/// node and path; structural defects are reported instead. An array of more
/// than [`MAX_ITEMS`] items is refused before any of them is queued.
fn children<'a>(
    value: &'a serde_json::Value,
    node: Node,
    path: &str,
    (pending, diagnostics): Walk<'_, 'a>,
) {
    debug_assert!(path.starts_with('$'), "paths start at the root");
    if let Node::Nullable(inner) = node {
        if !value.is_null() {
            pending.push((value, *inner, path.to_owned()));
        }
    } else if let Node::List(inner) = node {
        list(value, *inner, path, (pending, diagnostics));
    } else if let Node::Record(fields) = node {
        record(value, fields, path, (pending, diagnostics));
    } else if let Node::OneOf(variants) = node {
        one_of(value, variants, path, (pending, diagnostics));
    } else {
        debug_assert!(
            matches!(
                node,
                Node::Text | Node::Unsigned | Node::Signed | Node::Flag
            ),
            "only a scalar has no children"
        );
    }
}

/// The items of an array of `inner`, refused whole when it holds more than
/// [`MAX_ITEMS`].
fn list<'a>(value: &'a serde_json::Value, inner: Node, path: &str, walk: Walk<'_, 'a>) {
    debug_assert!(path.starts_with('$'), "paths start at the root");
    let (pending, diagnostics) = walk;
    let Some(items) = value.as_array() else {
        diagnostics.push(format_args!("{path} must be an array"));
        return;
    };
    if items.len() > MAX_ITEMS {
        diagnostics.push(format_args!(
            "{path} holds {} items; no report array holds more than {MAX_ITEMS}",
            items.len()
        ));
        return;
    }
    pending.extend(
        items
            .iter()
            .enumerate()
            .map(|(position, item)| (item, inner, format!("{path}[{position}]"))),
    );
    debug_assert!(items.len() <= MAX_ITEMS, "a bounded array was queued");
}

/// The fields of an object that must hold exactly `fields`.
fn record<'a>(
    value: &'a serde_json::Value,
    fields: &[(&'static str, Node)],
    path: &str,
    (pending, diagnostics): Walk<'_, 'a>,
) {
    debug_assert!(!fields.is_empty(), "a record names its fields");
    let Some(object) = value.as_object() else {
        diagnostics.push(format_args!("{path} must be an object"));
        return;
    };
    for (key, _node) in fields
        .iter()
        .filter(|(key, _node)| !object.contains_key(*key))
    {
        diagnostics.push(format_args!("{path}.{key} is missing"));
    }
    let unknown = object
        .keys()
        .filter(|key| !fields.iter().any(|(field, _node)| field == key));
    for key in unknown {
        if !diagnostics.push(format_args!(
            "{path}.{} is not a report field",
            key.escape_debug()
        )) {
            break;
        }
    }
    let before = pending.len();
    pending.extend(fields.iter().filter_map(|(key, node)| {
        object
            .get(*key)
            .map(|field| (field, *node, format!("{path}.{key}")))
    }));
    debug_assert!(
        pending.len().saturating_sub(before) <= fields.len(),
        "one child per field"
    );
}

/// The variant of an object that must hold exactly one variant key.
fn one_of<'a>(
    value: &'a serde_json::Value,
    variants: &[(&'static str, Node)],
    path: &str,
    (pending, diagnostics): Walk<'_, 'a>,
) {
    debug_assert!(!variants.is_empty(), "a tagged enum has a variant");
    let Some(object) = value.as_object() else {
        diagnostics.push(format_args!("{path} must be an object"));
        return;
    };
    let mut entries = object.iter();
    let (Some((key, inner)), None) = (entries.next(), entries.next()) else {
        diagnostics.push(format_args!("{path} must hold exactly one variant"));
        return;
    };
    let Some((_variant, node)) = variants.iter().find(|(variant, _node)| variant == key) else {
        diagnostics.push(format_args!(
            "{path}.{} is not a known variant",
            key.escape_debug()
        ));
        return;
    };
    debug_assert_eq!(object.len(), 1, "exactly one variant key");
    pending.push((inner, *node, format!("{path}.{key}")));
}

/// Read report bytes: refuse a repeated member name, parse them as JSON,
/// check the shape, then type them. Every defect found is returned when the
/// bytes do not hold a report.
pub fn read_report(bytes: &[u8]) -> Result<super::schema::Report, Vec<String>> {
    let mut diagnostics = Diagnostics::new();
    read_report_into(bytes, &mut diagnostics).ok_or_else(|| diagnostics.into_defects())
}

/// Read report bytes as [`read_report`] does, reporting every defect into
/// `diagnostics`, whose budget a later stage keeps filling; `None` when the
/// bytes do not hold a report.
pub fn read_report_into(
    bytes: &[u8],
    diagnostics: &mut Diagnostics,
) -> Option<super::schema::Report> {
    let before = diagnostics.reported();
    members::repeated(bytes, diagnostics);
    if diagnostics.reported() != before {
        return None;
    }
    let value: serde_json::Value = match serde_json::from_slice(bytes) {
        Ok(value) => value,
        Err(error) => {
            diagnostics.push(format_args!("not JSON: {error}"));
            return None;
        }
    };
    check(&value, REPORT, diagnostics);
    if diagnostics.reported() != before {
        return None;
    }
    debug_assert!(
        value.is_object(),
        "a report that passed its shape is an object"
    );
    match serde_json::from_value(value) {
        Ok(report) => {
            debug_assert_eq!(
                diagnostics.reported(),
                before,
                "a clean read reports nothing"
            );
            Some(report)
        }
        Err(error) => {
            diagnostics.push(format_args!("not a report: {error}"));
            None
        }
    }
}
