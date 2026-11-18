//! Ordinary engine entities, revisions and coordinator-backed idempotency.

pub(super) fn is_type(record: &mneme_core::RecordEnvelope, kind: &str) -> bool {
    record.kind == mneme_core::RecordKind::Entity
        && record
            .payload
            .get("entity-type")
            .and_then(mneme_core::Value::as_symbol)
            .is_some_and(|symbol| symbol.as_str() == kind)
}

pub(super) fn property<'a>(record: &'a mneme_core::RecordEnvelope, key: &str) -> Option<&'a str> {
    record
        .payload
        .get("properties")?
        .as_dictionary()?
        .get(&mneme_core::Value::symbol(key))?
        .as_string()
}

pub(super) fn decode<T: serde::de::DeserializeOwned>(
    record: &mneme_core::RecordEnvelope,
    kind: &str,
) -> Result<T, crate::model::UiError> {
    if !is_type(record, kind) {
        return Err(crate::model::direction::invalid(
            "record is not the requested direction entity",
        ));
    }
    let json = property(record, super::JSON_PROPERTY)
        .ok_or_else(|| crate::model::direction::invalid("direction payload is missing"))?;
    if json.len() > mneme_notes::direction::MAX_PROFILE_BYTES {
        return Err(crate::model::direction::invalid(
            "direction payload exceeds bound",
        ));
    }
    Ok(serde_json::from_str(json)?)
}

pub(super) fn actor(record: &mneme_core::RecordEnvelope) -> Result<String, crate::model::UiError> {
    property(record, "actor")
        .map(str::to_owned)
        .ok_or_else(|| crate::model::direction::invalid("direction actor is missing"))
}

pub(super) fn human_actor(actor: &str) -> bool {
    matches!(actor, "desktop-user" | "local-operator")
}

/// Generic agent record writes can create arbitrary entity properties. A
/// claimed actor or a prompt flag is not a human answer. Consult the engine's
/// introducing commit, not the JSON label. Answers made by the operator API
/// are immutable, so only the current bounded revision page is needed.
pub(super) fn human_answer_actor(
    workspace: &mneme_store::Workspace,
    record: &mneme_core::RecordEnvelope,
) -> Result<Option<String>, crate::model::UiError> {
    let Some(claimed) = actor(record).ok() else {
        return Ok(None);
    };
    if !human_actor(&claimed) {
        return Ok(None);
    }
    let page = workspace.record_revision_commits(record.record_id, None)?;
    Ok(page
        .entries
        .into_iter()
        .find(|entry| entry.record == *record && entry.commit.actor == claimed)
        .map(|entry| entry.commit.actor))
}

pub(super) fn eligible(
    view: &mneme_memory::View,
    record: &mneme_core::RecordEnvelope,
    scope: &mneme_core::ScopeId,
) -> Result<(), crate::model::UiError> {
    if record.scope != *scope
        || view.suppression_for(record).is_some()
        || view.is_withdrawn(record.record_id)
    {
        return Err(crate::model::UiError::Denied);
    }
    let current = view.record(record.record_id)?;
    if current.scope != *scope || view.suppression_for(current).is_some() {
        return Err(crate::model::UiError::Denied);
    }
    if let Some(status) = current.assertion_lifecycle()
        && matches!(
            status,
            mneme_core::Lifecycle::Retracted | mneme_core::Lifecycle::Superseded
        )
    {
        return Err(crate::model::UiError::Denied);
    }
    Ok(())
}

/// Current revision only: an old citation remains an exact historical binding,
/// but cannot release superseded/corrected content as current context.
pub(super) fn resolve<'a>(
    view: &'a mneme_memory::View,
    pin: &mneme_notes::direction::Pin,
    scope: &mneme_core::ScopeId,
) -> Result<&'a mneme_core::RecordEnvelope, crate::model::UiError> {
    pin.validate().map_err(crate::model::direction::invalid)?;
    let record = view.record(super::record_id(&pin.record)?)?;
    eligible(view, record, scope)?;
    if mneme_notes::direction::Pin::of(record) != *pin {
        return Err(crate::model::direction::invalid(
            "exact reference was revised; revalidation required",
        ));
    }
    research_inputs_current(view, record, scope)?;
    Ok(record)
}

/// Historical bindings remain legal records, not current-context authority.
/// Reapply the current access/withdrawal gate before reading retained bytes.
pub(super) fn retained(
    workspace: &mneme_store::Workspace,
    view: &mneme_memory::View,
    pin: &mneme_notes::direction::Pin,
    scope: &mneme_core::ScopeId,
) -> Result<mneme_core::RecordEnvelope, crate::model::UiError> {
    pin.validate().map_err(crate::model::direction::invalid)?;
    eligible(view, view.record(super::record_id(&pin.record)?)?, scope)?;
    let record = workspace
        .record_revisions(super::record_id(&pin.record)?)?
        .into_iter()
        .find(|record| mneme_notes::direction::Pin::of(record) == *pin)
        .ok_or_else(|| {
            crate::model::direction::invalid("exact historical reference is not retained")
        })?;
    eligible(view, &record, scope)?;
    research_inputs_current(view, &record, scope)?;
    Ok(record)
}

/// ResearchDesk owns its JSON. Consume real engine inputs, not a second
/// investigation/decision schema. Also fence nested direction/episode/checkpoint
/// prose: recall must not export an indirect copy the main check withheld.
fn research_inputs_current(
    view: &mneme_memory::View,
    root: &mneme_core::RecordEnvelope,
    scope: &mneme_core::ScopeId,
) -> Result<(), crate::model::UiError> {
    let mut pending = vec![root];
    let mut seen = std::collections::BTreeSet::new();
    while let Some(record) = pending.pop() {
        if !seen.insert(record.record_id) {
            continue;
        }
        if seen.len() > mneme_notes::direction::selection::MAX_VISITS {
            return Err(crate::model::direction::invalid(
                "authored dependency inspection bound exceeded",
            ));
        }
        pending.extend(direct_inputs(view, record, scope)?);
    }
    Ok(())
}

/// The authored inputs one record depends on, each current and eligible:
/// a direction profile's pins, an episode's source and related records, a
/// checkpoint's episodes and outcomes, or an investigation's typed inputs.
fn direct_inputs<'a>(
    view: &'a mneme_memory::View,
    record: &mneme_core::RecordEnvelope,
    scope: &mneme_core::ScopeId,
) -> Result<Vec<&'a mneme_core::RecordEnvelope>, crate::model::UiError> {
    if is_type(record, super::PROFILE_TYPE) {
        profile_inputs(view, record, scope)
    } else if record.kind == mneme_core::RecordKind::Episode {
        let related = record
            .payload
            .get("related")
            .and_then(mneme_core::Value::as_set);
        current_inputs(
            view,
            record
                .payload
                .get("source")
                .into_iter()
                .chain(related.into_iter().flatten()),
            scope,
        )
    } else if record.kind == mneme_core::RecordKind::Checkpoint {
        let mut inputs = current_inputs(view, inventory(record, "episodes")?, scope)?;
        inputs.extend(current_inputs(
            view,
            inventory(record, "verified-outcomes")?,
            scope,
        )?);
        Ok(inputs)
    } else if is_type(record, "research-investigation") {
        let inputs = record
            .payload
            .get("research-inputs")
            .and_then(mneme_core::Value::as_set)
            .ok_or_else(|| {
                crate::model::direction::invalid("research projection has no typed input inventory")
            })?;
        if inputs.len() > 512 {
            return Err(crate::model::direction::invalid(
                "research input inventory exceeds context bound",
            ));
        }
        current_inputs(view, inputs, scope)
    } else {
        Ok(Vec::new())
    }
}

/// A direction profile's pinned records, which must still read exactly as
/// pinned.
fn profile_inputs<'a>(
    view: &'a mneme_memory::View,
    record: &mneme_core::RecordEnvelope,
    scope: &mneme_core::ScopeId,
) -> Result<Vec<&'a mneme_core::RecordEnvelope>, crate::model::UiError> {
    let profile: mneme_notes::direction::Profile = decode(record, super::PROFILE_TYPE)?;
    profile
        .pins()
        .into_iter()
        .map(|pin| {
            let target = view.record(super::record_id(&pin.record)?)?;
            eligible(view, target, scope)?;
            if mneme_notes::direction::Pin::of(target) != *pin {
                return Err(crate::model::direction::invalid(
                    "nested direction input changed",
                ));
            }
            Ok(target)
        })
        .collect()
}

/// A checkpoint's dependency inventory field.
fn inventory<'r>(
    record: &'r mneme_core::RecordEnvelope,
    field: &str,
) -> Result<&'r std::collections::BTreeSet<mneme_core::Value>, crate::model::UiError> {
    record
        .payload
        .get(field)
        .and_then(mneme_core::Value::as_set)
        .ok_or_else(|| {
            crate::model::direction::invalid("checkpoint dependency inventory is unavailable")
        })
}

/// Each typed reference's current, eligible record, in order.
fn current_inputs<'a, 'r>(
    view: &'a mneme_memory::View,
    references: impl IntoIterator<Item = &'r mneme_core::Value>,
    scope: &mneme_core::ScopeId,
) -> Result<Vec<&'a mneme_core::RecordEnvelope>, crate::model::UiError> {
    references
        .into_iter()
        .map(|reference| current_input(view, reference, scope))
        .collect()
}

fn current_input<'a>(
    view: &'a mneme_memory::View,
    input: &mneme_core::Value,
    scope: &mneme_core::ScopeId,
) -> Result<&'a mneme_core::RecordEnvelope, crate::model::UiError> {
    let reference =
        mneme_core::Reference::from_value(input, &mneme_core::Path::root()).map_err(|_| {
            crate::model::direction::invalid("authored input inventory is not a typed reference")
        })?;
    let (id, revision, kind) = match reference {
        mneme_core::Reference::Local { target, kind } => (target, None, kind),
        mneme_core::Reference::Pinned {
            target,
            revision,
            kind,
        } => (target, Some(revision), kind),
        _ => {
            return Err(crate::model::direction::invalid(
                "authored input is not an available local reference",
            ));
        }
    };
    let target = view.record(id)?;
    eligible(view, target, scope)?;
    if target.kind != kind || revision.is_some_and(|revision| revision != target.revision_id) {
        return Err(crate::model::direction::invalid(
            "authored input changed; inspect its owner for revalidation",
        ));
    }
    Ok(target)
}

pub(super) struct Write<'a> {
    pub id: mneme_core::RecordId,
    pub kind: &'static str,
    pub expected: Option<&'a mneme_notes::direction::Pin>,
    pub base: &'a str,
    pub generation: u64,
    pub key: &'a str,
    pub json: String,
    pub pins: Vec<&'a mneme_notes::direction::Pin>,
}

impl crate::model::direction::Service {
    pub(super) fn commit(&self, write: Write<'_>) -> Result<super::Receipt, crate::model::UiError> {
        if write.key.trim().is_empty()
            || write.key.len() > 128
            || self.actor.trim().is_empty()
            || write.json.len() > mneme_notes::direction::MAX_PROFILE_BYTES
        {
            return Err(crate::model::direction::invalid(
                "direction command identity/content exceeds its bounds",
            ));
        }
        let base = mneme_core::WorkspaceRevisionId::from_hex(write.base)
            .map_err(crate::model::direction::invalid)?;
        let mut workspace = self.open()?;
        let view = mneme_memory::Engine::new(&mut workspace, self.access())
            .view_at(Some(write.generation))?;
        let (revision, properties) = self.admit_write(&write, &workspace, view)?;
        let draft = mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: write.id,
            revision_id: revision,
            predecessor: write
                .expected
                .map(|pin| mneme_core::RevisionId::from_hex(&pin.revision))
                .transpose()
                .map_err(crate::model::direction::invalid)?,
            scope: self.scope.clone(),
            payload: mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("entity-type"),
                    mneme_core::Value::symbol(write.kind),
                ),
                (
                    mneme_core::Symbol::from("label"),
                    mneme_core::Value::string(write.kind),
                ),
                (mneme_core::Symbol::from("properties"), properties),
            ]),
        };
        let _guard = workspace.eligibility_guard(write.generation)?;
        let outcome = mneme_memory::Engine::new(&mut workspace, self.access()).commit_at_base(
            mneme_memory::Batch {
                actor: self.actor.clone(),
                scope: self.scope.clone(),
                idempotency_key: format!("direction:{}", write.key),
                records: vec![draft],
                source_blobs: Vec::new(),
                publications: Vec::new(),
            },
            base,
        )?;
        let record = workspace
            .record_revisions(write.id)?
            .into_iter()
            .find(|record| record.revision_id == revision)
            .ok_or_else(|| {
                crate::model::direction::invalid("committed direction revision is unavailable")
            })?;
        Ok(super::Receipt {
            pin: mneme_notes::direction::Pin::of(&record),
            workspace: outcome.revision.to_hex(),
            actor: self.actor.clone(),
        })
    }

    /// The write's deterministic revision and properties, once its pins are
    /// retained, the id belongs to this record type and the expected revision
    /// still holds (or a retry already reached the output revision).
    fn admit_write(
        &self,
        write: &Write<'_>,
        workspace: &mneme_store::Workspace,
        view: mneme_memory::View,
    ) -> Result<(mneme_core::RevisionId, mneme_core::Value), crate::model::UiError> {
        let identity = serde_json::to_string(&(
            "direction",
            &self.scope.to_string(),
            &self.actor,
            &write.id.to_hex(),
            write.key,
        ))?;
        let revision = crate::model::derived_revision_id(&identity)?;
        let prior_output = workspace
            .record_revisions(write.id)?
            .into_iter()
            .find(|record| record.revision_id == revision);
        let mut dependencies = Vec::with_capacity(write.pins.len());
        for pin in &write.pins {
            let record = retained(workspace, &view, pin, &self.scope)?;
            dependencies.push(
                mneme_core::Reference::pinned(record.record_id, record.revision_id, record.kind)
                    .to_value(),
            );
        }
        if let Ok(current) = view.record(write.id) {
            eligible(&view, current, &self.scope)?;
            if !is_type(current, write.kind) {
                return Err(crate::model::direction::invalid(
                    "direction id is owned by another record type",
                ));
            }
            // A retry may already be at its deterministic output revision.
            if current.revision_id != revision && prior_output.is_none() {
                match write.expected {
                    Some(expected) if mneme_notes::direction::Pin::of(current) == *expected => {}
                    _ => {
                        return Err(crate::model::UiError::Conflict(
                            "direction changed; proposed edits were not overwritten".to_owned(),
                        ));
                    }
                }
            }
        } else if write.expected.is_some() {
            return Err(crate::model::UiError::Denied);
        }
        if let Some(prior) = &prior_output {
            eligible(&view, prior, &self.scope)?;
        }
        let properties = mneme_core::Value::dictionary([
            (
                mneme_core::Value::symbol(super::JSON_PROPERTY),
                mneme_core::Value::string(&write.json),
            ),
            (
                mneme_core::Value::symbol("actor"),
                mneme_core::Value::string(&self.actor),
            ),
            (
                mneme_core::Value::symbol("dependencies"),
                mneme_core::Value::set(dependencies),
            ),
        ]);
        Ok((revision, properties))
    }
}
