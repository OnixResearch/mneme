//! Socketteer-style nested JSON: `id`, `text` and `children` only.
//!
//! Organizational links become nested children. A shared item is duplicated
//! under each parent, which is how a single tree carries multi-parent topology.
//! Every non-organizational relation has no place in the document.

pub struct Decoded {
    pub prose: std::collections::BTreeMap<String, String>,
    pub organization: std::collections::BTreeSet<(String, String)>,
    pub duplicates: std::collections::BTreeSet<String>,
    pub nodes: usize,
}

pub fn encode(
    investigation: &crate::contract::types::Investigation,
    prose: &std::collections::BTreeMap<String, String>,
) -> Result<Vec<u8>, String> {
    let children = organization_children(investigation);
    let mut path = Vec::new();
    let mut visited = std::collections::BTreeSet::new();
    let root = render("investigation", prose, &children, &mut path, &mut visited)?;
    let expected: std::collections::BTreeSet<String> = prose.keys().map(String::clone).collect();
    if visited != expected {
        return Err(
            "socketteer JSON can only encode items reachable from the investigation by organization links"
                .to_owned(),
        );
    }
    serde_json::to_vec(&serde_json::json!({ "root": root })).map_err(|error| error.to_string())
}

fn organization_children(
    investigation: &crate::contract::types::Investigation,
) -> std::collections::BTreeMap<String, Vec<String>> {
    let mut children = std::collections::BTreeMap::new();
    for link in &investigation.links {
        if link.relation == crate::contract::types::Relation::Organization {
            children
                .entry(link.from.clone())
                .or_insert_with(Vec::new)
                .push(link.to.clone());
        }
    }
    for list in children.values_mut() {
        list.sort();
        list.dedup();
    }
    children
}

fn render(
    id: &str,
    prose: &std::collections::BTreeMap<String, String>,
    children: &std::collections::BTreeMap<String, Vec<String>>,
    path: &mut Vec<String>,
    visited: &mut std::collections::BTreeSet<String>,
) -> Result<serde_json::Value, String> {
    if path.iter().any(|seen| seen.as_str() == id) {
        return Err(format!("organization links form a cycle through {id}"));
    }
    let text = prose
        .get(id)
        .ok_or_else(|| format!("no rendered text for {id}"))?
        .to_owned();
    visited.insert(id.to_owned());
    path.push(id.to_owned());
    let mut nested = Vec::new();
    for child in children.get(id).cloned().unwrap_or_default() {
        nested.push(render(&child, prose, children, path, visited)?);
    }
    let _ = path.pop();
    Ok(serde_json::json!({
        "id": id,
        "text": text,
        "children": nested,
    }))
}

pub fn decode(bytes: &[u8]) -> Result<Decoded, String> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|error| format!("invalid nested JSON: {error}"))?;
    let root = value
        .get("root")
        .ok_or_else(|| "nested JSON has no root object".to_owned())?;
    let mut decoded = Decoded {
        prose: std::collections::BTreeMap::new(),
        organization: std::collections::BTreeSet::new(),
        duplicates: std::collections::BTreeSet::new(),
        nodes: 0,
    };
    walk(root, None, 0, &mut decoded)?;
    Ok(decoded)
}

fn walk(
    value: &serde_json::Value,
    parent: Option<&str>,
    depth: usize,
    decoded: &mut Decoded,
) -> Result<(), String> {
    if depth > 128 {
        return Err("nested JSON exceeds the depth bound".to_owned());
    }
    let object = value
        .as_object()
        .ok_or_else(|| "nested node is not an object".to_owned())?;
    let id = object
        .get("id")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "nested node has no string id".to_owned())?;
    let text = object
        .get("text")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| format!("nested node {id} has no string text"))?;
    let children = object
        .get("children")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| format!("nested node {id} has no children array"))?;
    if let Some(existing) = decoded.prose.get(id) {
        if existing != text {
            return Err(format!("duplicate node {id} carries different text"));
        }
        decoded.duplicates.insert(id.to_owned());
    } else {
        decoded.prose.insert(id.to_owned(), text.to_owned());
    }
    decoded.nodes += 1;
    if let Some(parent) = parent {
        decoded
            .organization
            .insert((parent.to_owned(), id.to_owned()));
    }
    for child in children {
        walk(child, Some(id), depth + 1, decoded)?;
    }
    Ok(())
}
