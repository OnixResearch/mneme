//! Projected entity and property views over one authorized snapshot.

use serde::{Deserialize, Serialize};

/// Stable projection/component identity. It is intentionally not a canonical ID.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ProjectionId(pub String);

/// A canonical selection plus the projection/revision that produced it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub projection: ProjectionId,
    pub canonical: mneme_core::RecordId,
    pub revision: mneme_core::WorkspaceRevisionId,
    pub generation: u64,
}

/// A projected entity in the Rats adapter snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectedEntity {
    pub projection: ProjectionId,
    pub canonical: mneme_core::RecordId,
    pub label: String,
    pub editable_properties: Vec<PropertyControl>,
}

/// A typed property control. Unsupported types are shown read-only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropertyControl {
    pub name: String,
    pub value: mneme_core::Value,
    pub editable: bool,
    pub reason: Option<String>,
}

impl PropertyControl {
    pub(crate) fn from_value(name: String, value: mneme_core::Value) -> Self {
        let is_editable = editable_scalar(&value);
        PropertyControl {
            name,
            value,
            editable: is_editable,
            reason: if is_editable {
                None
            } else {
                Some("unsupported typed value; inspect as data, not an editable string".to_owned())
            },
        }
    }
}

/// One bounded, revision-labelled application projection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceProjection {
    pub revision: mneme_core::WorkspaceRevisionId,
    pub generation: u64,
    pub scope: mneme_core::ScopeId,
    pub schema_version: u32,
    pub rule_version: String,
    pub index_version: String,
    pub entities: Vec<ProjectedEntity>,
}

pub(crate) fn project_snapshot(
    snapshot: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
) -> Vec<ProjectedEntity> {
    let mut entities = Vec::with_capacity(snapshot.records.len());
    for record in snapshot
        .records
        .iter()
        .filter(|record| record.scope == *scope && record.kind == mneme_core::RecordKind::Entity)
    {
        entities.push(project_record(record));
    }
    entities
}

fn project_record(record: &mneme_core::RecordEnvelope) -> ProjectedEntity {
    ProjectedEntity {
        projection: ProjectionId(format!("component.{}", record.record_id)),
        canonical: record.record_id,
        label: record
            .payload
            .get("label")
            .and_then(mneme_core::Value::as_string)
            .unwrap_or("<unlabelled>")
            .to_owned(),
        editable_properties: record
            .payload
            .get("properties")
            .and_then(mneme_core::Value::as_dictionary)
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|(key, value)| {
                        key.as_symbol().map(|name| {
                            PropertyControl::from_value(name.as_str().to_owned(), value.clone())
                        })
                    })
                    .collect()
            })
            .unwrap_or_default(),
    }
}

pub(crate) fn editable_scalar(value: &mneme_core::Value) -> bool {
    matches!(
        value,
        mneme_core::Value::String(_)
            | mneme_core::Value::Boolean(_)
            | mneme_core::Value::SignedInteger(_)
            | mneme_core::Value::Double(_)
    )
}
