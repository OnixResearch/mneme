//! The JSON object shape of a report, checked before it is typed.
//!
//! [`read_report`] first refuses report bytes in which any object, at any
//! depth, repeats a member name: a map-building parser keeps only one of the
//! two, so a first-member reader and the verifier would read different
//! reports from the same authenticated bytes. Only then are the bytes parsed
//! into a generic JSON value and checked against [`REPORT`]: every object
//! must be an object (not an array of its values), must hold exactly its
//! schema keys (a nullable field must be present, holding `null` or a value)
//! and every scalar must have its schema type. Only a value that passes is
//! read into [`super::schema::Report`]. Key order and whitespace are free;
//! JSON objects are unordered. Names taken from the input are escaped in
//! every defect, so each defect is one line.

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

/// The most JSON values one check visits.
const MAX_VISITED: usize = 10_000_000;

/// One value still to check: the value, its expected node and its JSON path.
type Pending<'a> = (&'a serde_json::Value, Node, String);

/// Every place `value` departs from `node`, each named by its JSON path.
pub fn defects(value: &serde_json::Value, node: Node) -> Vec<String> {
    let mut found = Vec::with_capacity(8);
    let mut pending: Vec<Pending<'_>> = Vec::with_capacity(64);
    pending.push((value, node, "$".to_owned()));
    let mut visited = 0_usize;
    while let Some((value, node, path)) = pending.pop() {
        visited = visited.saturating_add(1);
        if visited > MAX_VISITED {
            found.push(format!("the report holds more than {MAX_VISITED} values"));
            break;
        }
        found.extend(scalar_defect(value, node, &path));
        pending.extend(children(value, node, &path, &mut found));
    }
    debug_assert!(visited > 0, "the root was checked");
    debug_assert!(
        pending.is_empty() || visited > MAX_VISITED,
        "every value was checked"
    );
    found
}

/// What a scalar node requires and whether `value` meets it, or `None` for
/// a composite node.
fn scalar_defect(value: &serde_json::Value, node: Node, path: &str) -> Option<String> {
    let (is_expected, expected) = if node == Node::Text {
        (value.is_string(), "a string")
    } else if node == Node::Unsigned {
        (value.is_u64(), "an unsigned integer")
    } else if node == Node::Signed {
        (value.is_i64(), "a signed integer")
    } else if node == Node::Flag {
        (value.is_boolean(), "a boolean")
    } else {
        return None;
    };
    (!is_expected).then(|| format!("{path} must be {expected}"))
}

/// The values inside `value` a composite node requires, each with its node
/// and path; structural defects are added to `found`.
fn children<'a>(
    value: &'a serde_json::Value,
    node: Node,
    path: &str,
    found: &mut Vec<String>,
) -> Vec<Pending<'a>> {
    debug_assert!(path.starts_with('$'), "paths start at the root");
    if let Node::Nullable(inner) = node {
        return if value.is_null() {
            Vec::new()
        } else {
            vec![(value, *inner, path.to_owned())]
        };
    }
    if let Node::List(inner) = node {
        let Some(items) = value.as_array() else {
            found.push(format!("{path} must be an array"));
            return Vec::new();
        };
        return items
            .iter()
            .enumerate()
            .map(|(position, item)| (item, *inner, format!("{path}[{position}]")))
            .collect();
    }
    if let Node::Record(fields) = node {
        return record(value, fields, path, found);
    }
    if let Node::OneOf(variants) = node {
        return one_of(value, variants, path, found);
    }
    debug_assert!(
        matches!(
            node,
            Node::Text | Node::Unsigned | Node::Signed | Node::Flag
        ),
        "only a scalar has no children"
    );
    Vec::new()
}

/// The fields of an object that must hold exactly `fields`.
fn record<'a>(
    value: &'a serde_json::Value,
    fields: &[(&'static str, Node)],
    path: &str,
    found: &mut Vec<String>,
) -> Vec<Pending<'a>> {
    debug_assert!(!fields.is_empty(), "a record names its fields");
    let Some(object) = value.as_object() else {
        found.push(format!("{path} must be an object"));
        return Vec::new();
    };
    found.extend(
        fields
            .iter()
            .filter(|(key, _node)| !object.contains_key(*key))
            .map(|(key, _node)| format!("{path}.{key} is missing")),
    );
    found.extend(
        object
            .keys()
            .filter(|key| !fields.iter().any(|(field, _node)| field == key))
            .map(|key| format!("{path}.{} is not a report field", key.escape_debug())),
    );
    let present: Vec<Pending<'a>> = fields
        .iter()
        .filter_map(|(key, node)| {
            object
                .get(*key)
                .map(|field| (field, *node, format!("{path}.{key}")))
        })
        .collect();
    debug_assert!(present.len() <= fields.len(), "one child per field");
    present
}

/// The variant of an object that must hold exactly one variant key.
fn one_of<'a>(
    value: &'a serde_json::Value,
    variants: &[(&'static str, Node)],
    path: &str,
    found: &mut Vec<String>,
) -> Vec<Pending<'a>> {
    debug_assert!(!variants.is_empty(), "a tagged enum has a variant");
    let Some(object) = value.as_object() else {
        found.push(format!("{path} must be an object"));
        return Vec::new();
    };
    let mut entries = object.iter();
    let (Some((key, inner)), None) = (entries.next(), entries.next()) else {
        found.push(format!("{path} must hold exactly one variant"));
        return Vec::new();
    };
    let Some((_variant, node)) = variants.iter().find(|(variant, _node)| variant == key) else {
        found.push(format!(
            "{path}.{} is not a known variant",
            key.escape_debug()
        ));
        return Vec::new();
    };
    debug_assert!(object.len() == 1, "exactly one variant key");
    vec![(inner, *node, format!("{path}.{key}"))]
}

/// Read report bytes: refuse a repeated member name, parse them as JSON,
/// check the shape, then type them. Every defect found is returned when the
/// bytes do not hold a report.
pub fn read_report(bytes: &[u8]) -> Result<super::schema::Report, Vec<String>> {
    let repeated = members::repeated(bytes);
    if !repeated.is_empty() {
        return Err(repeated);
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|error| vec![format!("not JSON: {error}")])?;
    let found = defects(&value, REPORT);
    if !found.is_empty() {
        return Err(found);
    }
    serde_json::from_value(value).map_err(|error| vec![format!("not a report: {error}")])
}
