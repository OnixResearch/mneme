use super::*;

pub(super) const ACTOR: &str = "local-operator";

pub(super) struct Fixture {
    pub temp: tempfile::TempDir,
    pub workspace: mneme_store::Workspace,
    pub service: mneme_desktop::model::direction::Service,
    pub scope: mneme_core::ScopeId,
}

/// The exact facts one synthetic lifecycle decision records about its target.
pub(super) struct Decision<'a> {
    pub target: mneme_core::RecordId,
    pub byte: u8,
    pub lifecycle: mneme_core::Lifecycle,
    pub kind: mneme_memory::DecisionKind,
    pub outcome: &'a str,
    pub successor: Option<mneme_core::Reference>,
}

impl Fixture {
    pub fn new() -> Result<Self, String> {
        let mut space = Self::open()?;
        space.seed_entity()?;
        Ok(space)
    }

    fn open() -> Result<Self, String> {
        let temp = tempfile::tempdir().map_err(err)?;
        let scope = fixture_scope()?;
        let workspace = open_workspace(temp.path())?;
        let service = open_service(temp.path(), &scope);
        Ok(Self {
            temp,
            workspace,
            service,
            scope,
        })
    }

    fn seed_entity(&mut self) -> Result<(), String> {
        let scope = self.scope.clone();
        self.commit(
            "entity",
            vec![mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Entity,
                record_id: mneme_core::fixtures::entity_id(),
                revision_id: revision(0x0b),
                predecessor: None,
                scope,
                payload: mneme_core::fixtures::entity().payload,
            }],
            Vec::new(),
        )
    }

    pub fn commit(
        &mut self,
        key: &str,
        records: Vec<mneme_store::RecordDraft>,
        sources: Vec<mneme_store::SourceBlobDraft>,
    ) -> Result<(), String> {
        mneme_memory::Engine::new(
            &mut self.workspace,
            mneme_memory::Access::scopes([self.scope.clone()]),
        )
        .commit(mneme_memory::Batch {
            actor: ACTOR.to_owned(),
            scope: self.scope.clone(),
            idempotency_key: key.to_owned(),
            records,
            source_blobs: sources,
            publications: Vec::new(),
        })
        .map(|_| ())
        .map_err(err)
    }

    pub fn record(&self, id: mneme_core::RecordId) -> Result<mneme_core::RecordEnvelope, String> {
        self.workspace
            .record_revisions(id)
            .map_err(err)?
            .into_iter()
            .last()
            .ok_or_else(|| "record is missing".to_owned())
    }

    pub fn pin(&self, id: mneme_core::RecordId) -> Result<mneme_notes::direction::Pin, String> {
        self.record(id)
            .map(|record| mneme_notes::direction::Pin::of(&record))
    }

    pub fn profile(
        &self,
        input: &Input,
        references: Vec<mneme_notes::direction::Reference>,
    ) -> mneme_notes::direction::Profile {
        mneme_notes::direction::Profile {
            version: 1,
            objective: input.objective.clone(),
            interpretation: "A bounded local investigation, not an executed plan".to_owned(),
            change_reason: "Initial recorded direction".to_owned(),
            references,
            questions: Vec::new(),
            delegation: None,
        }
    }

    pub fn edit(
        &self,
        profile: mneme_notes::direction::Profile,
        key: &str,
    ) -> Result<mneme_desktop::model::direction::Edit, String> {
        let (base, generation) = self.service.metadata().map_err(err)?;
        Ok(mneme_desktop::model::direction::Edit {
            id: id(0xe0).to_hex(),
            expected: self
                .workspace
                .record_revisions(id(0xe0))
                .map_err(err)?
                .last()
                .map(mneme_notes::direction::Pin::of),
            base,
            generation,
            operation_key: key.to_owned(),
            profile,
        })
    }

    pub fn save(
        &self,
        profile: mneme_notes::direction::Profile,
        key: &str,
    ) -> Result<mneme_desktop::model::direction::Receipt, String> {
        self.service.save(&self.edit(profile, key)?).map_err(err)
    }

    pub fn query(&self, input: &Input) -> mneme_desktop::model::direction::Query {
        mneme_desktop::model::direction::Query::new(
            id(0xe0).to_hex(),
            input.problem.clone(),
            "2026-11-17T00:00:00Z".to_owned(),
            "campaign:cedar/task:one".to_owned(),
        )
    }

    pub fn mutation<T>(
        &self,
        value: T,
        key: &str,
    ) -> Result<mneme_desktop::model::direction::Mutation<T>, String> {
        let (base, generation) = self.service.metadata().map_err(err)?;
        Ok(mneme_desktop::model::direction::Mutation {
            base,
            generation,
            value,
            operation_key: key.to_owned(),
        })
    }

    pub fn binding(
        &self,
        direction: mneme_notes::direction::Pin,
        decisions: Vec<mneme_notes::direction::Pin>,
        assumptions: Vec<mneme_notes::direction::Pin>,
    ) -> Result<mneme_desktop::model::direction::Mutation<mneme_notes::direction::Binding>, String>
    {
        let (workspace, _) = self.service.metadata().map_err(err)?;
        self.mutation(
            mneme_notes::direction::Binding {
                version: 1,
                direction,
                decisions,
                assumptions,
                work: native("openspec", "change#task", "spec-a"),
                attempt: native("kiln", "attempt-1", "attempt-revision-1"),
                subject: Some(subject()),
                workspace,
                open: true,
            },
            "bind-attempt-1",
        )
    }

    pub fn entity(&mut self, byte: u8, title: &str) -> Result<mneme_notes::direction::Pin, String> {
        let mut payload = mneme_core::fixtures::entity().payload;
        payload.insert("label", mneme_core::Value::string(title));
        self.commit(
            &format!("entity-{byte}"),
            vec![mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Entity,
                record_id: id(byte),
                revision_id: revision(byte),
                predecessor: None,
                scope: self.scope.clone(),
                payload,
            }],
            Vec::new(),
        )?;
        self.pin(id(byte))
    }

    pub fn source(&mut self, byte: u8, text: &str) -> Result<mneme_notes::direction::Pin, String> {
        let (record, blob) = mneme_memory::build_source(
            id(byte),
            revision(byte + 1),
            &self.scope,
            mneme_memory::SourceOptions {
                bytes: text.as_bytes(),
                media_type: "text/plain",
                entity: Some(mneme_core::fixtures::entity_id()),
                path_hint: None,
            },
        )
        .map_err(err)?;
        self.commit(&format!("source-{byte}"), vec![record], vec![blob])?;
        self.pin(id(byte))
    }

    pub fn claim(
        &mut self,
        byte: u8,
        text: &str,
        sources: &[mneme_notes::direction::Pin],
        accepted: bool,
    ) -> Result<mneme_notes::direction::Pin, String> {
        // One evidence record per source, then the assertion they support.
        let mut records = Vec::with_capacity(sources.len() + 1);
        let mut evidence = Vec::with_capacity(sources.len());
        for (index, source) in sources.iter().enumerate() {
            let evidence_id = id(byte + 0x10 + u8::try_from(index).map_err(err)?);
            records.push(mneme_memory::build_evidence(
                evidence_id,
                revision(byte + 0x10 + u8::try_from(index).map_err(err)?),
                &self.scope,
                mneme_memory::EvidenceOptions {
                    assertion: id(byte),
                    source: mneme_core::RecordId::from_hex(&source.record).map_err(err)?,
                    source_revision: mneme_core::RevisionId::from_hex(&source.revision)
                        .map_err(err)?,
                    span: Some(mneme_core::SourceSpan::new(0, 0).map_err(err)?),
                    anchor: None,
                    relation: mneme_memory::SupportRelation::Supports,
                    origin: mneme_core::Origin::AuthoredStatement,
                    ancestry: &[],
                },
            ));
            evidence.push(mneme_core::Reference::local(
                evidence_id,
                mneme_core::RecordKind::Evidence,
            ));
        }
        records.push(mneme_memory::build_proposed_assertion(
            id(byte),
            revision(byte + 1),
            &self.scope,
            mneme_memory::ProposedAssertionOptions {
                subject: mneme_core::fixtures::entity_id(),
                predicate: "direction-observation",
                value: mneme_core::Value::string(text),
                stance: mneme_memory::Stance::Affirm,
                origin: mneme_core::Origin::AuthoredStatement,
                asserted_by: ACTOR,
                valid_time: mneme_core::ValidTime::always(),
                evidence: &evidence,
                extraction: None,
                superseded_by: None,
            },
        ));
        self.commit(&format!("claim-{byte}"), records, Vec::new())?;
        if accepted {
            self.decide(Decision {
                target: id(byte),
                byte: byte + 0x30,
                lifecycle: mneme_core::Lifecycle::Accepted,
                kind: mneme_memory::DecisionKind::Acceptance,
                outcome: "accepted",
                successor: None,
            })?;
        }
        self.pin(id(byte))
    }

    pub fn decide(&mut self, decision: Decision<'_>) -> Result<(), String> {
        let current = self.record(decision.target)?;
        let base = self.workspace.current_revision().map_err(err)?;
        let built = mneme_memory::build_decision(
            id(decision.byte),
            revision(decision.byte + 1),
            &self.scope,
            mneme_memory::DecisionOptions {
                kind: decision.kind,
                target: decision.target,
                actor: ACTOR,
                policy: "direction-fixture/1",
                input_revision: base,
                outcome: decision.outcome,
                rationale: "Explicit synthetic owner decision",
                evidence: &[],
                related: &[],
            },
        );
        let next = mneme_memory::build_assertion_revision(
            &current,
            revision(decision.byte + 2),
            decision.lifecycle,
            mneme_core::Reference::local(id(decision.byte), mneme_core::RecordKind::Decision),
            decision.successor,
        );
        self.commit(
            &format!("decision-{}", decision.byte),
            vec![built, next],
            Vec::new(),
        )
    }

    pub fn retain(
        &mut self,
        operation: mneme_retention::OperationKind,
        selector: mneme_retention::Selector,
        key: &str,
    ) -> Result<(), String> {
        let request = mneme_retention::Request {
            actor: ACTOR.to_owned(),
            scope: self.scope.clone(),
            base_revision: self.workspace.current_revision().map_err(err)?,
            idempotency_key: key.to_owned(),
            operation,
            selector,
            effective: None,
            policy: mneme_retention::Policy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        };
        mneme_retention::Engine::new(&mut self.workspace)
            .execute(request)
            .map(|_| ())
            .map_err(err)
    }
}

fn fixture_scope() -> Result<mneme_core::ScopeId, String> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").map_err(err)
}

fn open_workspace(root: &std::path::Path) -> Result<mneme_store::Workspace, String> {
    mneme_store::Workspace::create(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(err)
}

fn open_service(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
) -> mneme_desktop::model::direction::Service {
    mneme_desktop::model::direction::Service::new(
        root,
        ACTOR,
        scope.clone(),
        mneme_store::SharedRecordCache::new(),
    )
}
