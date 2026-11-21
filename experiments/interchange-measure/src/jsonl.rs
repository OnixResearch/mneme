//! Typed JSONL: one record per item or relation, with explicit parent and
//! predecessor ids. Item fields are the live contract fields, not a copy.

use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Header {
    record: String,
    id: String,
    version: u32,
    question: String,
    interpretation: String,
    unresolved: Vec<String>,
    passages: usize,
    adrs: usize,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RelationLine {
    record: String,
    from: String,
    to: String,
    relation: String,
    evidence: Option<crate::contract::types::RecordPin>,
}

struct ItemLine {
    tag: String,
    parent: Vec<String>,
    predecessor: Vec<String>,
    data: serde_json::Value,
}

pub fn encode(
    investigation: &crate::contract::types::Investigation,
) -> Result<Vec<u8>, String> {
    if !investigation.passages.is_empty() || !investigation.adrs.is_empty() {
        return Err(
            "typed JSONL does not encode passage attachments or native ADR projections".to_owned(),
        );
    }
    let parents = organization_parents(investigation);
    let mut lines = Vec::new();
    let header = Header {
        record: "investigation".to_owned(),
        id: "investigation".to_owned(),
        version: investigation.version,
        question: investigation.question.clone(),
        interpretation: investigation.interpretation.clone(),
        unresolved: investigation.unresolved.clone(),
        passages: investigation.passages.len(),
        adrs: investigation.adrs.len(),
    };
    lines.push(serde_json::to_value(header).map_err(|error| error.to_string())?);
    for alternative in &investigation.alternatives {
        lines.push(item_line("alternative", alternative, parent_of(&parents, &alternative.id), &[])?);
    }
    for assumption in &investigation.assumptions {
        lines.push(item_line("assumption", assumption, parent_of(&parents, &assumption.id), &[])?);
    }
    for attempt in &investigation.attempts {
        lines.push(item_line("attempt", attempt, parent_of(&parents, &attempt.id), &[])?);
    }
    for decision in &investigation.decisions {
        let predecessor: Vec<String> = decision
            .supersedes
            .iter()
            .map(String::clone)
            .collect();
        lines.push(item_line(
            "decision",
            decision,
            parent_of(&parents, &decision.id),
            &predecessor,
        )?);
    }
    for work in &investigation.work {
        lines.push(item_line("work", work, parent_of(&parents, &work.id), &[])?);
    }
    for link in &investigation.links {
        lines.push(serde_json::to_value(RelationLine {
            record: "relation".to_owned(),
            from: link.from.clone(),
            to: link.to.clone(),
            relation: serde_json::to_value(&link.relation)
                .map_err(|error| error.to_string())?
                .as_str()
                .ok_or_else(|| "relation does not render as a string".to_owned())?
                .to_owned(),
            evidence: link.evidence.clone(),
        })
        .map_err(|error| error.to_string())?);
    }
    let mut output = String::new();
    for line in lines {
        output.push_str(&serde_json::to_string(&line).map_err(|error| error.to_string())?);
        output.push('\n');
    }
    Ok(output.into_bytes())
}

fn item_line<T: Serialize>(
    tag: &str,
    item: &T,
    parent: Vec<String>,
    predecessor: &[String],
) -> Result<serde_json::Value, String> {
    let mut value = serde_json::to_value(item).map_err(|error| error.to_string())?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| format!("{tag} did not serialize as an object"))?;
    object.insert("record".to_owned(), serde_json::Value::String(tag.to_owned()));
    object.insert(
        "parent".to_owned(),
        serde_json::Value::Array(parent.into_iter().map(serde_json::Value::String).collect()),
    );
    object.insert(
        "predecessor".to_owned(),
        serde_json::Value::Array(
            predecessor
                .iter()
                .map(String::clone)
                .map(serde_json::Value::String)
                .collect(),
        ),
    );
    Ok(value)
}

fn organization_parents(
    investigation: &crate::contract::types::Investigation,
) -> std::collections::BTreeMap<String, Vec<String>> {
    let mut parents = std::collections::BTreeMap::new();
    for link in &investigation.links {
        if link.relation == crate::contract::types::Relation::Organization {
            parents
                .entry(link.to.clone())
                .or_insert_with(Vec::new)
                .push(link.from.clone());
        }
    }
    for list in parents.values_mut() {
        list.sort();
        list.dedup();
    }
    parents
}

fn parent_of(
    parents: &std::collections::BTreeMap<String, Vec<String>>,
    id: &str,
) -> Vec<String> {
    parents.get(id).cloned().unwrap_or_default()
}

pub fn decode(
    bytes: &[u8],
) -> Result<crate::contract::types::Investigation, String> {
    let text = std::str::from_utf8(bytes).map_err(|error| error.to_string())?;
    let mut header: Option<Header> = None;
    let mut items = Vec::new();
    let mut relations = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let value: serde_json::Value =
            serde_json::from_str(line).map_err(|error| format!("invalid JSONL line: {error}"))?;
        let record = value
            .get("record")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "JSONL line has no record tag".to_owned())?
            .to_owned();
        match record.as_str() {
            "investigation" => header = Some(parse_line(value)?),
            "relation" => relations.push(parse_line::<RelationLine>(value)?),
            "alternative" | "assumption" | "attempt" | "decision" | "work" => {
                items.push(unpack(value, &record)?);
            }
            other => return Err(format!("unknown JSONL record {other}")),
        }
    }
    let header = header.ok_or_else(|| "JSONL stream has no investigation header".to_owned())?;
    if header.record != "investigation" || header.id != "investigation" {
        return Err("JSONL header is not the investigation record".to_owned());
    }
    if header.passages != 0 || header.adrs != 0 {
        return Err("JSONL header claims projections this arm does not encode".to_owned());
    }
    let mut investigation = crate::contract::types::Investigation::new(header.question);
    investigation.version = header.version;
    investigation.interpretation = header.interpretation;
    investigation.unresolved = header.unresolved;
    let mut declarations = Vec::new();
    for item in items {
        declarations.push(add_item(&mut investigation, item)?);
    }
    for relation in relations {
        if relation.record != "relation" {
            return Err("JSONL relation line has the wrong record tag".to_owned());
        }
        investigation.links.push(crate::contract::types::Link {
            from: relation.from,
            to: relation.to,
            relation: serde_json::from_value(serde_json::Value::String(relation.relation))
                .map_err(|error| format!("invalid typed relation: {error}"))?,
            evidence: relation.evidence,
        });
    }
    verify_declarations(&investigation, &declarations)?;
    investigation.validate()?;
    Ok(investigation)
}

fn parse_line<T: for<'de> Deserialize<'de>>(
    value: serde_json::Value,
) -> Result<T, String> {
    serde_json::from_value(value).map_err(|error| format!("invalid JSONL record: {error}"))
}

fn unpack(value: serde_json::Value, tag: &str) -> Result<ItemLine, String> {
    let mut object = value
        .as_object()
        .cloned()
        .ok_or_else(|| format!("{tag} record is not an object"))?;
    let parent_value = object
        .remove("parent")
        .ok_or_else(|| format!("{tag} record has no parent ids"))?;
    let predecessor_value = object
        .remove("predecessor")
        .ok_or_else(|| format!("{tag} record has no predecessor ids"))?;
    object
        .remove("record")
        .ok_or_else(|| format!("{tag} record has no tag"))?;
    Ok(ItemLine {
        tag: tag.to_owned(),
        parent: serde_json::from_value(parent_value)
            .map_err(|error| format!("invalid parent ids: {error}"))?,
        predecessor: serde_json::from_value(predecessor_value)
            .map_err(|error| format!("invalid predecessor ids: {error}"))?,
        data: serde_json::Value::Object(object),
    })
}

struct Declaration {
    id: String,
    tag: String,
    parent: Vec<String>,
    predecessor: Vec<String>,
}

fn add_item(
    investigation: &mut crate::contract::types::Investigation,
    item: ItemLine,
) -> Result<Declaration, String> {
    let ItemLine {
        tag,
        parent,
        predecessor,
        data,
    } = item;
    let declaration = |id: &str, tag: &str| Declaration {
        id: id.to_owned(),
        tag: tag.to_owned(),
        parent: parent.clone(),
        predecessor: predecessor.clone(),
    };
    match tag.as_str() {
        "alternative" => {
            let value: crate::contract::types::Alternative = serde_json::from_value(data)
                .map_err(|error| format!("invalid alternative: {error}"))?;
            let declaration = declaration(&value.id, "alternative");
            investigation.alternatives.push(value);
            Ok(declaration)
        }
        "assumption" => {
            let value: crate::contract::types::Assumption = serde_json::from_value(data)
                .map_err(|error| format!("invalid assumption: {error}"))?;
            let declaration = declaration(&value.id, "assumption");
            investigation.assumptions.push(value);
            Ok(declaration)
        }
        "attempt" => {
            let value: crate::contract::types::Attempt = serde_json::from_value(data)
                .map_err(|error| format!("invalid attempt: {error}"))?;
            let declaration = declaration(&value.id, "attempt");
            investigation.attempts.push(value);
            Ok(declaration)
        }
        "work" => {
            let value: crate::contract::types::NativeWork = serde_json::from_value(data)
                .map_err(|error| format!("invalid native work: {error}"))?;
            let declaration = declaration(&value.id, "work");
            investigation.work.push(value);
            Ok(declaration)
        }
        "decision" => {
            let value: crate::contract::types::Decision = serde_json::from_value(data)
                .map_err(|error| format!("invalid decision: {error}"))?;
            let declaration = declaration(&value.id, "decision");
            investigation.decisions.push(value);
            Ok(declaration)
        }
        other => Err(format!("unknown item record {other}")),
    }
}

fn verify_declarations(
    investigation: &crate::contract::types::Investigation,
    declarations: &[Declaration],
) -> Result<(), String> {
    let expected = organization_parents(investigation);
    for declaration in declarations {
        if declaration.parent != parent_of(&expected, &declaration.id) {
            return Err(format!(
                "{} {} has parent ids that disagree with its organization edges",
                declaration.tag, declaration.id
            ));
        }
        let expected_predecessor: Vec<String> = if declaration.tag == "decision" {
            investigation
                .decisions
                .iter()
                .find(|decision| decision.id == declaration.id)
                .and_then(|decision| decision.supersedes.clone())
                .into_iter()
                .collect()
        } else {
            Vec::new()
        };
        if declaration.predecessor != expected_predecessor {
            return Err(format!(
                "{} {} has predecessor ids that disagree with its retained choice",
                declaration.tag, declaration.id
            ));
        }
    }
    Ok(())
}
