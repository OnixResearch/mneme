//! The pinned `IndependentWeave` DAG at 57a9212.
//!
//! Both variants map every typed link to the weave's single `from`/`to` edge
//! kind. The typed variant stores each item's exact contract JSON in contents;
//! the text variant stores rendered prose only. The DAG can keep multi-parent
//! topology, but it has no edge label or evidence-pin field.

use serde::{Deserialize, Serialize};
use universal_weave::{IndependentContents, Weave};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Investigation,
    Alternative,
    Assumption,
    Attempt,
    Decision,
    Work,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TextContents {
    id: String,
    text: String,
}

impl IndependentContents for TextContents {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TypedContents {
    id: String,
    kind: Kind,
    payload: serde_json::Value,
}

impl IndependentContents for TypedContents {}

trait IdentifiedContents {
    fn identity(&self) -> &str;
}

trait ItemIdentity {
    fn item_id(&self) -> &str;
}

impl ItemIdentity for crate::contract::types::Alternative {
    fn item_id(&self) -> &str {
        &self.id
    }
}

impl ItemIdentity for crate::contract::types::Assumption {
    fn item_id(&self) -> &str {
        &self.id
    }
}

impl ItemIdentity for crate::contract::types::Attempt {
    fn item_id(&self) -> &str {
        &self.id
    }
}

impl ItemIdentity for crate::contract::types::Decision {
    fn item_id(&self) -> &str {
        &self.id
    }
}

impl ItemIdentity for crate::contract::types::NativeWork {
    fn item_id(&self) -> &str {
        &self.id
    }
}

impl IdentifiedContents for TextContents {
    fn identity(&self) -> &str {
        &self.id
    }
}

impl IdentifiedContents for TypedContents {
    fn identity(&self) -> &str {
        &self.id
    }
}

#[derive(Clone, Copy)]
struct Fnv1a(u64);

impl Default for Fnv1a {
    fn default() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl std::hash::Hasher for Fnv1a {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            // Hash mixing is defined to wrap; it is not a product budget.
            self.0 = self.0.wrapping_mul(0x100_0000_01b3);
        }
    }
}

type WeaveHasher = std::hash::BuildHasherDefault<Fnv1a>;

struct Topology {
    order: Vec<String>,
    parents: std::collections::BTreeMap<String, Vec<String>>,
}

pub struct TypedDecoded {
    pub investigation: crate::contract::types::Investigation,
    pub edges: std::collections::BTreeSet<(String, String)>,
    pub nodes: usize,
}

pub struct TextDecoded {
    pub prose: std::collections::BTreeMap<String, String>,
    pub edges: std::collections::BTreeSet<(String, String)>,
    pub nodes: usize,
}

pub fn encode_text(
    investigation: &crate::contract::types::Investigation,
    prose: &std::collections::BTreeMap<String, String>,
) -> Result<Vec<u8>, String> {
    let topology = topology(investigation)?;
    let mut contents = std::collections::BTreeMap::new();
    for id in &topology.order {
        let text = prose
            .get(id)
            .ok_or_else(|| format!("no rendered text for {id}"))?
            .to_owned();
        contents.insert(
            id.to_owned(),
            TextContents {
                id: id.to_owned(),
                text,
            },
        );
    }
    let weave = build(&topology, &mut contents)?;
    serde_json::to_vec(&weave).map_err(|error| error.to_string())
}

pub fn encode_typed(
    investigation: &crate::contract::types::Investigation,
) -> Result<Vec<u8>, String> {
    let topology = topology(investigation)?;
    let mut contents = std::collections::BTreeMap::new();
    let document = DocumentPayload {
        version: investigation.version,
        question: &investigation.question,
        interpretation: &investigation.interpretation,
        unresolved: &investigation.unresolved,
        passages: investigation.passages.len(),
        adrs: investigation.adrs.len(),
    };
    contents.insert(
        "investigation".to_owned(),
        TypedContents {
            id: "investigation".to_owned(),
            kind: Kind::Investigation,
            payload: serde_json::to_value(&document).map_err(|error| error.to_string())?,
        },
    );
    for alternative in &investigation.alternatives {
        insert_typed(&mut contents, &alternative.id, Kind::Alternative, alternative)?;
    }
    for assumption in &investigation.assumptions {
        insert_typed(&mut contents, &assumption.id, Kind::Assumption, assumption)?;
    }
    for attempt in &investigation.attempts {
        insert_typed(&mut contents, &attempt.id, Kind::Attempt, attempt)?;
    }
    for decision in &investigation.decisions {
        insert_typed(&mut contents, &decision.id, Kind::Decision, decision)?;
    }
    for work in &investigation.work {
        insert_typed(&mut contents, &work.id, Kind::Work, work)?;
    }
    let weave = build(&topology, &mut contents)?;
    serde_json::to_vec(&weave).map_err(|error| error.to_string())
}

fn insert_typed<T: Serialize>(
    contents: &mut std::collections::BTreeMap<String, TypedContents>,
    id: &str,
    kind: Kind,
    item: &T,
) -> Result<(), String> {
    let payload = serde_json::to_value(item).map_err(|error| error.to_string())?;
    if contents
        .insert(
            id.to_owned(),
            TypedContents {
                id: id.to_owned(),
                kind,
                payload,
            },
        )
        .is_some()
    {
        return Err(format!("duplicate item identity {id}"));
    }
    Ok(())
}

fn topology(
    investigation: &crate::contract::types::Investigation,
) -> Result<Topology, String> {
    let ids = node_ids(investigation);
    let (parents, children) = edge_maps(investigation, &ids)?;
    let mut remaining: std::collections::BTreeMap<String, usize> = ids
        .iter()
        .map(|id| {
            (
                id.to_owned(),
                parents.get(id).map(Vec::len).unwrap_or_default(),
            )
        })
        .collect();
    let mut ready: std::collections::BTreeSet<String> = remaining
        .iter()
        .filter(|(_, count)| **count == 0)
        .map(|(id, _)| id.to_owned())
        .collect();
    let mut order = Vec::with_capacity(ids.len());
    while let Some(id) = ready.pop_first() {
        order.push(id.clone());
        for child in children.get(&id).into_iter().flatten() {
            if let Some(count) = remaining.get_mut(child) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    ready.insert(child.to_owned());
                }
            }
        }
    }
    if order.len() != ids.len() {
        return Err("the links form a cycle that a DAG cannot represent".to_owned());
    }
    Ok(Topology { order, parents })
}

fn node_ids(
    investigation: &crate::contract::types::Investigation,
) -> std::collections::BTreeSet<String> {
    let mut ids = std::collections::BTreeSet::from(["investigation".to_owned()]);
    for alternative in &investigation.alternatives {
        ids.insert(alternative.id.clone());
    }
    for assumption in &investigation.assumptions {
        ids.insert(assumption.id.clone());
    }
    for attempt in &investigation.attempts {
        ids.insert(attempt.id.clone());
    }
    for decision in &investigation.decisions {
        ids.insert(decision.id.clone());
    }
    for work in &investigation.work {
        ids.insert(work.id.clone());
    }
    ids
}

fn edge_maps(
    investigation: &crate::contract::types::Investigation,
    ids: &std::collections::BTreeSet<String>,
) -> Result<
    (
        std::collections::BTreeMap<String, Vec<String>>,
        std::collections::BTreeMap<String, Vec<String>>,
    ),
    String,
> {
    let mut parents: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    let mut children: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    for link in &investigation.links {
        if !ids.contains(&link.from) || !ids.contains(&link.to) {
            return Err("a link endpoint is not an investigation item".to_owned());
        }
        parents
            .entry(link.to.clone())
            .or_insert_with(Vec::new)
            .push(link.from.clone());
        children
            .entry(link.from.clone())
            .or_insert_with(Vec::new)
            .push(link.to.clone());
    }
    for list in parents.values_mut().chain(children.values_mut()) {
        list.sort();
        list.dedup();
    }
    Ok((parents, children))
}

fn build<T: IndependentContents>(
    topology: &Topology,
    contents: &mut std::collections::BTreeMap<String, T>,
) -> Result<universal_weave::independent::IndependentWeave<u16, T, (), WeaveHasher>, String> {
    let mut indices = std::collections::BTreeMap::new();
    for (position, id) in topology.order.iter().enumerate() {
        let index =
            u16::try_from(position).map_err(|_| "the fixture exceeds the node index range")?;
        indices.insert(id.to_owned(), index);
    }
    let mut weave: universal_weave::independent::IndependentWeave<u16, T, (), WeaveHasher> =
        universal_weave::independent::IndependentWeave::new(());
    for id in &topology.order {
        let index = indices
            .get(id)
            .copied()
            .ok_or_else(|| format!("no node index for {id}"))?;
        let mut from = Vec::new();
        for parent in topology.parents.get(id).into_iter().flatten() {
            from.push(
                indices
                    .get(parent)
                    .copied()
                    .ok_or_else(|| format!("no node index for parent {parent}"))?,
            );
        }
        let node = universal_weave::independent::IndependentNode {
            id: index,
            from: from.into_iter().collect(),
            to: Default::default(),
            active: false,
            bookmarked: false,
            contents: contents
                .remove(id)
                .ok_or_else(|| format!("no contents for {id}"))?,
        };
        if !weave.insert(node) {
            return Err(format!("the weave refused node {id}"));
        }
    }
    if !weave.validate() {
        return Err("the built weave is not internally consistent".to_owned());
    }
    Ok(weave)
}

fn edges<T: IndependentContents + IdentifiedContents>(
    weave: &universal_weave::independent::IndependentWeave<u16, T, (), WeaveHasher>,
) -> Result<std::collections::BTreeSet<(String, String)>, String> {
    let mut identities = std::collections::BTreeMap::new();
    for (key, node) in weave.nodes() {
        identities.insert(*key, node.contents.identity().to_owned());
    }
    let mut edges = std::collections::BTreeSet::new();
    for (key, node) in weave.nodes() {
        let to = identities
            .get(key)
            .ok_or_else(|| "a weave node has no identity".to_owned())?;
        for parent in &node.from {
            let from = identities
                .get(parent)
                .ok_or_else(|| "a weave parent has no identity".to_owned())?;
            edges.insert((from.to_owned(), to.to_owned()));
        }
    }
    Ok(edges)
}

pub fn decode_typed(bytes: &[u8]) -> Result<TypedDecoded, String> {
    let weave: universal_weave::independent::IndependentWeave<
        u16,
        TypedContents,
        (),
        WeaveHasher,
    > = serde_json::from_slice(bytes).map_err(|error| format!("invalid weave: {error}"))?;
    if !weave.validate() {
        return Err("the decoded weave is not internally consistent".to_owned());
    }
    let mut contents: Vec<TypedContents> = weave
        .nodes()
        .values()
        .map(|node| node.contents.clone())
        .collect();
    contents.sort_by(|left, right| left.id.cmp(&right.id));
    let mut document: Option<DocumentRecord> = None;
    let mut alternatives = Vec::new();
    let mut assumptions = Vec::new();
    let mut attempts = Vec::new();
    let mut decisions = Vec::new();
    let mut work = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for content in contents {
        if !seen.insert(content.id.clone()) {
            return Err(format!("duplicate node identity {}", content.id));
        }
        let id = content.id.clone();
        match content.kind {
            Kind::Investigation => {
                if id != "investigation" {
                    return Err("the investigation payload must be the root node".to_owned());
                }
                document = Some(
                    serde_json::from_value(content.payload)
                        .map_err(|error| format!("invalid document payload: {error}"))?,
                );
            }
            Kind::Alternative => alternatives.push(parse_item(&id, content.payload)?),
            Kind::Assumption => assumptions.push(parse_item(&id, content.payload)?),
            Kind::Attempt => attempts.push(parse_item(&id, content.payload)?),
            Kind::Decision => decisions.push(parse_item(&id, content.payload)?),
            Kind::Work => work.push(parse_item(&id, content.payload)?),
        }
    }
    let document = document.ok_or_else(|| "the weave has no investigation node".to_owned())?;
    if document.passages != 0 || document.adrs != 0 {
        return Err("typed contents claim native projections; this experiment refuses them".to_owned());
    }
    let mut investigation = crate::contract::types::Investigation::new(document.question);
    investigation.version = document.version;
    investigation.interpretation = document.interpretation;
    investigation.unresolved = document.unresolved;
    investigation.alternatives = alternatives;
    investigation.assumptions = assumptions;
    investigation.attempts = attempts;
    investigation.decisions = decisions;
    investigation.work = work;
    investigation.validate()?;
    let nodes = weave.len();
    Ok(TypedDecoded {
        investigation,
        edges: edges(&weave)?,
        nodes,
    })
}

pub fn decode_text(bytes: &[u8]) -> Result<TextDecoded, String> {
    let weave: universal_weave::independent::IndependentWeave<
        u16,
        TextContents,
        (),
        WeaveHasher,
    > = serde_json::from_slice(bytes).map_err(|error| format!("invalid weave: {error}"))?;
    if !weave.validate() {
        return Err("the decoded weave is not internally consistent".to_owned());
    }
    let mut prose = std::collections::BTreeMap::new();
    for node in weave.nodes().values() {
        if prose
            .insert(node.contents.id.clone(), node.contents.text.clone())
            .is_some()
        {
            return Err(format!("duplicate node identity {}", node.contents.id));
        }
    }
    if !prose.contains_key("investigation") {
        return Err("the weave has no investigation node".to_owned());
    }
    let nodes = weave.len();
    Ok(TextDecoded {
        prose,
        edges: edges(&weave)?,
        nodes,
    })
}

fn parse_payload<T: for<'de> Deserialize<'de>>(
    payload: serde_json::Value,
) -> Result<T, String> {
    serde_json::from_value(payload).map_err(|error| format!("invalid item payload: {error}"))
}

fn parse_item<T: for<'de> Deserialize<'de> + ItemIdentity>(
    id: &str,
    payload: serde_json::Value,
) -> Result<T, String> {
    let value: T = parse_payload(payload)?;
    if value.item_id() != id {
        return Err(format!(
            "node {id} carries a payload for {}",
            value.item_id()
        ));
    }
    Ok(value)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DocumentPayload<'a> {
    version: u32,
    question: &'a str,
    interpretation: &'a str,
    unresolved: &'a [String],
    passages: usize,
    adrs: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DocumentRecord {
    version: u32,
    question: String,
    interpretation: String,
    unresolved: Vec<String>,
    passages: usize,
    adrs: usize,
}
