use super::*;

pub(super) const ACTOR: &str = "local-operator";

pub(super) struct Space {
    pub temp: tempfile::TempDir,
    pub workspace: mneme_store::Workspace,
    pub service: Service,
    pub scope: mneme_core::ScopeId,
}

impl Space {
    pub fn new() -> Result<Self, String> {
        let temp = tempfile::tempdir().map_err(err)?;
        let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").map_err(err)?;
        let workspace = mneme_store::Workspace::create(temp.path(), mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::FixedClock::new(mneme_core::Timestamp::from_nanos(1_000))),
            Box::new(mneme_store::NoFaults))).map_err(err)?;
        let service = Service::new(temp.path(), ACTOR, scope.clone(), mneme_store::SharedRecordCache::new());
        let mut space = Self { temp, workspace, service, scope };
        space.commit("entity", vec![mneme_store::RecordDraft { schema_version: 1,
            kind: mneme_core::RecordKind::Entity, record_id: mneme_core::fixtures::entity_id(),
            revision_id: revision(0x0b), predecessor: None, scope: space.scope.clone(),
            payload: mneme_core::fixtures::entity().payload }], Vec::new())?;
        Ok(space)
    }

    pub fn commit(&mut self, key: &str, records: Vec<mneme_store::RecordDraft>, sources: Vec<mneme_store::SourceBlobDraft>) -> Result<(), String> {
        mneme_memory::Engine::new(&mut self.workspace, mneme_memory::Access::scopes([self.scope.clone()]))
            .commit(mneme_memory::Batch { actor: ACTOR.to_owned(), scope: self.scope.clone(),
                idempotency_key: key.to_owned(), records, source_blobs: sources, publications: Vec::new() })
            .map(|_| ()).map_err(err)
    }

    pub fn record(&self, id: mneme_core::RecordId) -> Result<mneme_core::RecordEnvelope, String> {
        self.workspace.record_revisions(id).map_err(err)?.into_iter().last().ok_or_else(|| "record is missing".to_owned())
    }

    pub fn pin(&self, id: mneme_core::RecordId) -> Result<Pin, String> { self.record(id).map(|record| Pin::of(&record)) }

    pub fn profile(&self, input: &Input, references: Vec<Reference>) -> Profile {
        Profile { version: 1, objective: input.objective.clone(), interpretation: "A bounded local investigation, not an executed plan".to_owned(),
            change_reason: "Initial recorded direction".to_owned(), references, questions: Vec::new(), delegation: None }
    }

    pub fn edit(&self, profile: Profile, key: &str) -> Result<Edit, String> {
        let (base, generation) = self.service.metadata().map_err(err)?;
        Ok(Edit { id: id(0xe0).to_hex(), expected: self.workspace.record_revisions(id(0xe0)).map_err(err)?.last().map(Pin::of),
            base, generation, operation_key: key.to_owned(), profile })
    }

    pub fn save(&self, profile: Profile, key: &str) -> Result<Receipt, String> { self.service.save(&self.edit(profile, key)?).map_err(err) }

    pub fn query(&self, input: &Input) -> Query {
        Query::new(id(0xe0).to_hex(), input.problem.clone(), "2026-11-17T00:00:00Z".to_owned(), "campaign:cedar/task:one".to_owned())
    }

    pub fn mutation<T>(&self, value: T, key: &str) -> Result<Mutation<T>, String> {
        let (base, generation) = self.service.metadata().map_err(err)?;
        Ok(Mutation { base, generation, value, operation_key: key.to_owned() })
    }

    pub fn binding(&self, direction: Pin, decisions: Vec<Pin>, assumptions: Vec<Pin>) -> Result<Mutation<Binding>, String> {
        let (workspace, _) = self.service.metadata().map_err(err)?;
        self.mutation(Binding { version: 1, direction, decisions, assumptions,
            work: native("openspec", "change#task", "spec-a"), attempt: native("kiln", "attempt-1", "attempt-revision-1"),
            subject: Some(subject()), workspace, open: true }, "bind-attempt-1")
    }

    pub fn entity(&mut self, byte: u8, title: &str) -> Result<Pin, String> {
        let mut payload = mneme_core::fixtures::entity().payload;
        payload.insert("label", mneme_core::Value::string(title));
        self.commit(&format!("entity-{byte}"), vec![mneme_store::RecordDraft { schema_version: 1,
            kind: mneme_core::RecordKind::Entity, record_id: id(byte), revision_id: revision(byte),
            predecessor: None, scope: self.scope.clone(), payload }], Vec::new())?;
        self.pin(id(byte))
    }

    pub fn source(&mut self, byte: u8, text: &str) -> Result<Pin, String> {
        let (record, blob) = mneme_memory::build_source(id(byte), revision(byte + 1), &self.scope,
            mneme_memory::SourceOptions { bytes: text.as_bytes(), media_type: "text/plain", entity: Some(mneme_core::fixtures::entity_id()), path_hint: None }).map_err(err)?;
        self.commit(&format!("source-{byte}"), vec![record], vec![blob])?;
        self.pin(id(byte))
    }

    pub fn claim(&mut self, byte: u8, text: &str, sources: &[Pin], accepted: bool) -> Result<Pin, String> {
        let mut records = Vec::new();
        let mut evidence = Vec::new();
        for (index, source) in sources.iter().enumerate() {
            let evidence_id = id(byte + 0x10 + u8::try_from(index).map_err(err)?);
            records.push(mneme_memory::build_evidence(evidence_id, revision(byte + 0x10 + u8::try_from(index).map_err(err)?),
                &self.scope, mneme_memory::EvidenceOptions { assertion: id(byte),
                    source: mneme_core::RecordId::from_hex(&source.record).map_err(err)?,
                    source_revision: mneme_core::RevisionId::from_hex(&source.revision).map_err(err)?,
                    span: Some(mneme_core::SourceSpan::new(0, 0).map_err(err)?), anchor: None,
                    relation: mneme_memory::SupportRelation::Supports, origin: mneme_core::Origin::AuthoredStatement, ancestry: &[] }));
            evidence.push(mneme_core::Reference::local(evidence_id, mneme_core::RecordKind::Evidence));
        }
        records.push(mneme_memory::build_proposed_assertion(id(byte), revision(byte + 1), &self.scope,
            mneme_memory::ProposedAssertionOptions { subject: mneme_core::fixtures::entity_id(), predicate: "direction-observation",
                value: mneme_core::Value::string(text), stance: mneme_memory::Stance::Affirm,
                origin: mneme_core::Origin::AuthoredStatement, asserted_by: ACTOR, valid_time: mneme_core::ValidTime::always(),
                evidence: &evidence, extraction: None, superseded_by: None }));
        self.commit(&format!("claim-{byte}"), records, Vec::new())?;
        if accepted { self.decide(id(byte), byte + 0x30, mneme_core::Lifecycle::Accepted,
            mneme_memory::DecisionKind::Acceptance, "accepted", None)?; }
        self.pin(id(byte))
    }

    pub fn decide(&mut self, target: mneme_core::RecordId, byte: u8, lifecycle: mneme_core::Lifecycle,
        kind: mneme_memory::DecisionKind, outcome: &str, successor: Option<mneme_core::Reference>) -> Result<(), String> {
        let current = self.record(target)?;
        let base = self.workspace.current_revision().map_err(err)?;
        let decision = mneme_memory::build_decision(id(byte), revision(byte + 1), &self.scope,
            mneme_memory::DecisionOptions { kind, target, actor: ACTOR, policy: "direction-fixture/1", input_revision: base,
                outcome, rationale: "Explicit synthetic owner decision", evidence: &[], related: &[] });
        let next = mneme_memory::build_assertion_revision(&current, revision(byte + 2), lifecycle,
            mneme_core::Reference::local(id(byte), mneme_core::RecordKind::Decision), successor);
        self.commit(&format!("decision-{byte}"), vec![decision, next], Vec::new())
    }

    pub fn retain(&mut self, operation: mneme_retention::OperationKind, selector: mneme_retention::Selector,
        key: &str) -> Result<(), String> {
        let request = mneme_retention::Request { actor: ACTOR.to_owned(), scope: self.scope.clone(),
            base_revision: self.workspace.current_revision().map_err(err)?, idempotency_key: key.to_owned(), operation, selector,
            effective: None, policy: mneme_retention::Policy { version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true, block_content_replay: true, retain_withdrawn_evidence_metadata: true } };
        mneme_retention::Engine::new(&mut self.workspace).execute(request).map(|_| ()).map_err(err)
    }
}
