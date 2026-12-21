//! Bounded investigation workflow over canonical records and engine evidence.
//! UI, CLI and continuation-context consumers share this read/write boundary.

mod citations;
mod inspection;
pub mod native;
mod owners;
pub mod passage;
mod pilot;
pub mod types;

pub use citations::{PassageUse, Select};
pub use inspection::{EvidenceSource, Impact, Projection, Support};
pub use owners::WorkSource;
pub use types::*;

const ENTITY_TYPE: &str = "research-investigation";

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub id: String,
    pub base: String,
    pub generation: u64,
    pub expected: Option<String>,
    pub operation_key: String,
    pub proposal: Investigation,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Saved {
    pub id: String,
    pub record_revision: String,
    pub workspace_revision: String,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Summary {
    pub pin: RecordPin,
    pub question: String,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Listing {
    pub revision: String,
    pub generation: u64,
    pub scope: String,
    pub entries: Vec<Summary>,
    pub offset: usize,
    pub total: usize,
    pub omitted: usize,
    pub unavailable: usize,
}

fn invalid(message: impl Into<String>) -> super::UiError {
    super::UiError::State(message.into())
}

fn decode(record: &mneme_core::RecordEnvelope) -> Result<Investigation, super::UiError> {
    if record.kind != mneme_core::RecordKind::Entity
        || record.payload.get("entity-type") != Some(&mneme_core::Value::symbol(ENTITY_TYPE))
    {
        return Err(invalid("record is not an investigation"));
    }
    let Some(mneme_core::Value::Dictionary(properties)) = record.payload.get("properties") else {
        return Err(invalid("investigation has no properties"));
    };
    let Some(mneme_core::Value::String(text)) =
        properties.get(&mneme_core::Value::symbol("research"))
    else {
        return Err(invalid("investigation has no supported payload"));
    };
    if text.len() > MAX_BYTES {
        return Err(invalid("investigation exceeds read bound"));
    }
    let data: Investigation = serde_json::from_str(text)?;
    data.validate().map_err(invalid)?;
    Ok(data)
}

/// Build a view at exactly the requested data revision, with CURRENT barriers.
fn view_at(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: Option<mneme_core::WorkspaceRevisionId>,
) -> Result<mneme_memory::View, super::UiError> {
    let generation = workspace.eligibility_generation()?;
    let snapshot = workspace.snapshot_at(
        revision.unwrap_or(workspace.current_revision()?),
        Some(generation),
    )?;
    let context = mneme_memory::view_context(workspace, &snapshot)?;
    Ok(mneme_memory::View::with_retention(
        snapshot,
        workspace.root(),
        context.history,
        context.revision_sequences,
        workspace.active_suppressions()?,
    )
    .with_access(mneme_memory::Access::scopes([scope.clone()])))
}

fn scoped_record<'a>(
    view: &'a mneme_memory::View,
    id: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
) -> Result<&'a mneme_core::RecordEnvelope, super::UiError> {
    let record = view.record(id).map_err(|_| super::UiError::Denied)?;
    if record.scope != *scope
        || view
            .suppression_for(record)
            .is_some_and(|s| s.mode == mneme_store::SuppressionMode::Forgotten)
    {
        return Err(super::UiError::Denied);
    }
    Ok(record)
}

/// Suppress the entire authored projection if one dependency was forgotten or
/// made inaccessible. This avoids leaking paraphrases from retained JSON.
fn current_access(
    data: &Investigation,
    workspace: &mneme_store::Workspace,
    current: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
) -> Result<(), super::UiError> {
    let suppressions = workspace.active_suppressions()?;
    for pin in data.pins() {
        let (id, revision) = pin.ids().map_err(invalid)?;
        if suppressions.iter().any(|s| {
            s.target == id
                && s.revision.is_none_or(|r| r == revision)
                && s.mode == mneme_store::SuppressionMode::Forgotten
        }) {
            return Err(super::UiError::Denied);
        }
        scoped_record(current, id, scope)?;
    }
    for citation in data
        .passages
        .iter()
        .map(|a| &a.citation)
        .chain(data.adrs.iter().map(|a| &a.receipt))
    {
        let id = mneme_core::RecordId::from_hex(&citation.document).map_err(invalid)?;
        scoped_record(current, id, scope)?;
        let pin = citation.pin().map_err(invalid)?;
        let source = current
            .source_at(pin.source(), pin.revision())
            .map_err(|_| super::UiError::Denied)?;
        if source.record.scope != *scope
            || matches!(
                current.source_status_for(&source)?,
                mneme_memory::SourceStatus::Erased | mneme_memory::SourceStatus::Inaccessible(_)
            )
        {
            return Err(super::UiError::Denied);
        }
    }
    Ok(())
}

impl crate::notes::Vault {
    pub fn prepare_research(
        &self,
        id: Option<&str>,
        question: Option<&str>,
    ) -> Result<Edit, super::UiError> {
        let workspace = self.open_workspace_handle()?;
        let base = workspace.current_revision()?;
        let generation = workspace.eligibility_generation()?;
        let (id, expected, proposal) = match id {
            Some(id) => {
                let id = mneme_core::RecordId::from_hex(id).map_err(invalid)?;
                let projected = self.research_projection(id, Some(base), MAX_PAGE)?;
                (id, Some(projected.pin.revision), projected.data)
            }
            None => (
                mneme_core::RecordId::from_bytes(mneme_store::payload::random_bytes()?),
                None,
                Investigation::new(
                    question
                        .unwrap_or("What question are we investigating?")
                        .to_owned(),
                ),
            ),
        };
        let operation =
            mneme_core::RecordId::from_bytes(mneme_store::payload::random_bytes()?).to_hex();
        Ok(Edit {
            id: id.to_hex(),
            base: base.to_hex(),
            generation,
            expected,
            operation_key: format!("research-{operation}"),
            proposal,
        })
    }

    pub fn research_list(&self, offset: u32, limit: u32) -> Result<Listing, super::UiError> {
        if limit == 0 || limit > MAX_PAGE {
            return Err(invalid("research page limit must be 1–32"));
        }
        let offset = usize::try_from(offset).map_err(|error| invalid(error.to_string()))?;
        let limit = usize::try_from(limit).map_err(|error| invalid(error.to_string()))?;
        let workspace = self.open_workspace_handle()?;
        let view = view_at(&workspace, self.scope(), None)?;
        let mut entries = Vec::with_capacity(limit);
        let mut unavailable = 0;
        let mut total = 0;
        for record in &view.snapshot().records {
            if record.scope != *self.scope()
                || record.kind != mneme_core::RecordKind::Entity
                || record.payload.get("entity-type")
                    != Some(&mneme_core::Value::symbol(ENTITY_TYPE))
            {
                continue;
            }
            let data = decode(record)?;
            if scoped_record(&view, record.record_id, self.scope()).is_err()
                || current_access(&data, &workspace, &view, self.scope()).is_err()
            {
                unavailable += 1;
                continue;
            }
            if total >= offset && entries.len() < limit {
                entries.push(Summary {
                    pin: RecordPin::new(record.record_id, record.revision_id),
                    question: data.question,
                });
            }
            total += 1;
        }
        workspace.recheck(view.snapshot())?;
        Ok(Listing {
            revision: view.revision().to_hex(),
            generation: view.snapshot().eligibility_generation,
            scope: self.scope().to_string(),
            offset,
            total,
            omitted: total.saturating_sub(entries.len()),
            unavailable,
            entries,
        })
    }

    /// Commit one user intent. The caller retains Edit verbatim on any refusal.
    pub fn save_research(&self, edit: &Edit) -> Result<Saved, super::UiError> {
        self.save_research_inner(edit, false)
    }

    fn save_research_inner(
        &self,
        edit: &Edit,
        native_projection: bool,
    ) -> Result<Saved, super::UiError> {
        edit.proposal.validate().map_err(invalid)?;
        if edit.operation_key.is_empty() || edit.operation_key.len() > 128 {
            return Err(invalid("operation key must contain 1–128 bytes"));
        }
        let id = mneme_core::RecordId::from_hex(&edit.id).map_err(invalid)?;
        let base = mneme_core::WorkspaceRevisionId::from_hex(&edit.base).map_err(invalid)?;
        let expected = edit
            .expected
            .as_deref()
            .map(mneme_core::RevisionId::from_hex)
            .transpose()
            .map_err(invalid)?;
        let mut workspace = self.open_workspace_handle()?;
        let current = view_at(&workspace, self.scope(), None)?;
        if current.snapshot().eligibility_generation != edit.generation {
            return Err(super::UiError::Conflict(
                "eligibility changed; proposal retained, refresh before reconciliation".to_owned(),
            ));
        }
        let historic = view_at(&workspace, self.scope(), Some(base))?;
        self.admit_base(edit, native_projection, &historic, (id, expected))?;
        current_access(&edit.proposal, &workspace, &current, self.scope())?;
        validate_inputs(&edit.proposal, &workspace, &historic, self.scope())?;
        self.reread_citations(&edit.proposal)?;
        let (draft, revision) = self.research_draft(edit, &historic, (id, expected))?;
        let outcome = mneme_memory::Engine::new(
            &mut workspace,
            mneme_memory::Access::scopes([self.scope().clone()]),
        )
        .commit_at_base(
            mneme_memory::Batch {
                actor: self.actor().to_owned(),
                scope: self.scope().clone(),
                idempotency_key: edit.operation_key.clone(),
                records: vec![draft],
                source_blobs: Vec::new(),
                publications: Vec::new(),
            },
            base,
        )?;
        Ok(Saved {
            id: edit.id.clone(),
            record_revision: revision.to_hex(),
            workspace_revision: outcome.revision.to_hex(),
        })
    }

    /// The edit's base must still hold the revision it expects, or, for a
    /// new investigation, no record at all.
    fn admit_base(
        &self,
        edit: &Edit,
        is_native_projection: bool,
        historic: &mneme_memory::View,
        (id, expected): (mneme_core::RecordId, Option<mneme_core::RevisionId>),
    ) -> Result<(), super::UiError> {
        match (
            historic
                .snapshot()
                .records
                .iter()
                .find(|r| r.record_id == id),
            expected,
        ) {
            (Some(record), Some(expected))
                if record.scope == *self.scope() && record.revision_id == expected =>
            {
                admit_revision(edit, is_native_projection, record)
            }
            (None, None) if is_native_projection || edit.proposal.adrs.is_empty() => Ok(()),
            _ => Err(super::UiError::Conflict(
                "investigation revision changed; proposal retained".to_owned(),
            )),
        }
    }

    /// Every citation is reread, not trusted because its quote was once
    /// shown, and every native ADR must equal its exact owner receipt.
    fn reread_citations(&self, proposal: &Investigation) -> Result<(), super::UiError> {
        for citation in proposal
            .passages
            .iter()
            .map(|a| &a.citation)
            .chain(proposal.adrs.iter().map(|a| &a.receipt))
        {
            self.open_passage(citation)?;
        }
        for adr in &proposal.adrs {
            let opened = self.open_passage(&adr.receipt)?;
            if native::receipt(&opened.quote, adr.receipt.clone()).map_err(invalid)? != *adr {
                return Err(invalid(
                    "native ADR projection differs from its exact owner receipt",
                ));
            }
        }
        Ok(())
    }

    /// The investigation's next revision, derived from the actor, the base,
    /// the operation and the exact proposal, with its real input references.
    fn research_draft(
        &self,
        edit: &Edit,
        historic: &mneme_memory::View,
        (id, expected): (mneme_core::RecordId, Option<mneme_core::RevisionId>),
    ) -> Result<(mneme_store::RecordDraft, mneme_core::RevisionId), super::UiError> {
        let json = serde_json::to_string(&edit.proposal)?;
        let seed = format!(
            "research:{}:{}:{}:{}:{}",
            self.actor(),
            edit.id,
            edit.base,
            edit.operation_key,
            mneme_core::ContentDigest::of_source_bytes(json.as_bytes()).to_hex()
        );
        let revision = super::derived_revision_id(&seed)?;
        let references = input_references(&edit.proposal, historic)?;
        let draft = mneme_store::RecordDraft {
            schema_version: 2,
            kind: mneme_core::RecordKind::Entity,
            record_id: id,
            revision_id: revision,
            predecessor: expected,
            scope: self.scope().clone(),
            payload: mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("entity-type"),
                    mneme_core::Value::symbol(ENTITY_TYPE),
                ),
                (
                    mneme_core::Symbol::from("label"),
                    mneme_core::Value::string(&edit.proposal.question),
                ),
                (
                    mneme_core::Symbol::from("properties"),
                    mneme_core::Value::Dictionary(std::collections::BTreeMap::from([(
                        mneme_core::Value::symbol("research"),
                        mneme_core::Value::string(json),
                    )])),
                ),
                // Real references make provenance/retention inspectable to the engine.
                (
                    mneme_core::Symbol::from("research-inputs"),
                    mneme_core::Value::set(references),
                ),
            ]),
        };
        Ok((draft, revision))
    }
}

/// An edit may change only what its proposal preserves; native ADRs arrive
/// only through the read-only Cairn projection.
fn admit_revision(
    edit: &Edit,
    native_projection: bool,
    record: &mneme_core::RecordEnvelope,
) -> Result<(), super::UiError> {
    let previous = decode(record)?;
    edit.proposal.preserves(&previous).map_err(invalid)?;
    if !native_projection && edit.proposal.adrs != previous.adrs {
        return Err(invalid(
            "native ADRs can only be added by the read-only Cairn projection command",
        ));
    }
    Ok(())
}

fn validate_inputs(
    data: &Investigation,
    workspace: &mneme_store::Workspace,
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
) -> Result<(), super::UiError> {
    for pin in data.pins() {
        let (id, revision) = pin.ids().map_err(invalid)?;
        scoped_record(view, id, scope)?;
        if !workspace
            .record_revisions(id)?
            .iter()
            .any(|record| record.scope == *scope && record.revision_id == revision)
        {
            return Err(invalid("exact retained input revision is unavailable"));
        }
    }
    for a in &data.assumptions {
        view.assertion(a.claim.ids().map_err(invalid)?.0)?;
    }
    for d in &data.decisions {
        for claim in &d.claims {
            view.assertion(claim.ids().map_err(invalid)?.0)?;
        }
    }
    for link in &data.links {
        if let Some(pin) = &link.evidence {
            let evidence = view.evidence(pin.ids().map_err(invalid)?.0)?;
            let assertion = evidence.assertion.to_hex();
            let is_target_matching = data
                .assumptions
                .iter()
                .any(|a| a.id == link.to && a.claim.record == assertion)
                || data
                    .decisions
                    .iter()
                    .any(|d| d.id == link.to && d.claims.iter().any(|c| c.record == assertion));
            if !is_target_matching {
                return Err(invalid(
                    "support/challenge evidence must address the target item's engine claim",
                ));
            }
            if matches!(
                (link.relation, evidence.relation),
                (Relation::Support, mneme_memory::SupportRelation::Challenges)
                    | (Relation::Challenge, mneme_memory::SupportRelation::Supports)
            ) {
                return Err(invalid("relationship meaning differs from engine evidence"));
            }
        }
    }
    Ok(())
}

fn input_references(
    data: &Investigation,
    view: &mneme_memory::View,
) -> Result<Vec<mneme_core::Value>, super::UiError> {
    let pins = data.pins();
    // One reference per pin, then a source revision and its document per citation.
    let mut references =
        Vec::with_capacity(pins.len() + 2 * (data.passages.len() + data.adrs.len()));
    for pin in pins {
        let (id, revision) = pin.ids().map_err(invalid)?;
        let record = view.record(id)?;
        references.push(mneme_core::Reference::pinned(id, revision, record.kind).to_value());
    }
    for citation in data
        .passages
        .iter()
        .map(|a| &a.citation)
        .chain(data.adrs.iter().map(|a| &a.receipt))
    {
        let pin = citation.pin().map_err(invalid)?;
        references.push(
            mneme_core::Reference::pinned(
                pin.source(),
                pin.revision(),
                mneme_core::RecordKind::SourceRevision,
            )
            .to_value(),
        );
        references.push(
            mneme_core::Reference::local(
                mneme_core::RecordId::from_hex(&citation.document).map_err(invalid)?,
                mneme_core::RecordKind::Document,
            )
            .to_value(),
        );
    }
    Ok(references)
}
