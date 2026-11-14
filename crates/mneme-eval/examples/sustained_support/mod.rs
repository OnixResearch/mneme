//! Mixed workload through the real memory, recall, consolidation and retention services.

pub(super) fn mixed(
    root: &std::path::Path,
    parameters: &super::Parameters,
    samples: &mut Vec<super::Sample>,
) -> super::Result<()> {
    let mut workspace = mneme_store::Workspace::open(root, super::config())?;
    for iteration in 0..parameters.mixed_cycles {
        let start = 5_000_000 + u64::from(iteration) * 100;
        let context = Cycle { iteration, start };
        let before = workspace.snapshot()?;
        let (records, blobs) = context.proposal()?;
        let batch = batch(format!("mixed-{iteration}"), records, blobs)?;
        let initial = super::timed(
            samples,
            "record-source-episode-claim",
            "mixed-private",
            iteration,
            || {
                Ok(
                    mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
                        .commit_at_base(batch.clone(), before.revision)?,
                )
            },
        )?;
        let replay = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
            .commit_at_base(batch, before.revision)?;
        if initial != replay {
            return Err("mixed identical replay changed its receipt".into());
        }
        let after = workspace.snapshot_at(before.revision, Some(before.eligibility_generation))?;
        if before != after {
            return Err("append changed an earlier snapshot".into());
        }
        context.decide(&mut workspace, samples, false)?;
        context.decide(&mut workspace, samples, true)?;
        context.checkpoint(&mut workspace, samples)?;
        context.observe(&mut workspace, samples)?;
        context.consolidate(&mut workspace, samples)?;
        context.forget(&mut workspace, samples)?;
    }
    Ok(())
}

struct Cycle {
    iteration: u32,
    start: u64,
}

impl Cycle {
    fn record(&self, offset: u64) -> mneme_core::RecordId {
        super::rid(self.start + offset)
    }
    fn revision(&self, offset: u64) -> mneme_core::RevisionId {
        super::revision(self.start + offset)
    }

    fn proposal(
        &self,
    ) -> super::Result<(
        Vec<mneme_store::RecordDraft>,
        Vec<mneme_store::SourceBlobDraft>,
    )> {
        let scope = super::scope(0)?;
        let text = format!(
            "Cedar uses SQLite. Synthetic continuous memory cycle {}.",
            self.iteration
        );
        let (source, blob) = self.proposal_source(&scope, &text)?;
        let (episode, evidence, claim) = self.proposal_claim_records(&scope, &text)?;
        Ok((vec![source, episode, evidence, claim], vec![blob]))
    }

    fn proposal_source(
        &self,
        scope: &mneme_core::ScopeId,
        text: &str,
    ) -> super::Result<(mneme_store::RecordDraft, mneme_store::SourceBlobDraft)> {
        let (source, blob) = mneme_memory::build_source(
            self.record(0),
            self.revision(0),
            scope,
            mneme_memory::SourceOptions {
                bytes: text.as_bytes(),
                media_type: "text/plain",
                entity: Some(super::rid(1)),
                path_hint: None,
            },
        )?;
        Ok((source, blob))
    }

    fn proposal_claim_records(
        &self,
        scope: &mneme_core::ScopeId,
        text: &str,
    ) -> super::Result<(
        mneme_store::RecordDraft,
        mneme_store::RecordDraft,
        mneme_store::RecordDraft,
    )> {
        let episode = mneme_memory::build_episode(
            self.record(1),
            self.revision(1),
            scope,
            mneme_memory::EpisodeOptions {
                actor: "synthetic-workload",
                episode_type: "observation",
                occurred: mneme_core::ValidTime::always(),
                summary: text,
                source: Some(mneme_core::Reference::Pinned {
                    target: self.record(0),
                    revision: self.revision(0),
                    kind: mneme_core::RecordKind::SourceRevision,
                }),
                related: &[],
            },
        );
        let evidence = mneme_memory::build_evidence(
            self.record(2),
            self.revision(2),
            scope,
            mneme_memory::EvidenceOptions {
                assertion: self.record(3),
                source: self.record(0),
                source_revision: self.revision(0),
                span: Some(mneme_core::SourceSpan::new(0, 17)?),
                anchor: None,
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::Observation,
                ancestry: &[mneme_core::Reference::local(
                    self.record(1),
                    mneme_core::RecordKind::Episode,
                )],
            },
        );
        let claim = mneme_memory::build_proposed_assertion(
            self.record(3),
            self.revision(3),
            scope,
            mneme_memory::ProposedAssertionOptions {
                subject: super::rid(1),
                predicate: "storage-engine",
                value: mneme_core::Value::string("SQLite"),
                stance: mneme_memory::Stance::Affirm,
                origin: mneme_core::Origin::Observation,
                asserted_by: "synthetic-workload",
                valid_time: mneme_core::ValidTime::always(),
                evidence: &[mneme_core::Reference::local(
                    self.record(2),
                    mneme_core::RecordKind::Evidence,
                )],
                extraction: None,
                superseded_by: None,
            },
        );
        Ok((episode, evidence, claim))
    }

    fn decide(
        &self,
        workspace: &mut mneme_store::Workspace,
        samples: &mut Vec<super::Sample>,
        correction: bool,
    ) -> super::Result<()> {
        let snapshot = workspace.snapshot()?;
        let claim = snapshot
            .records
            .iter()
            .find(|record| record.record_id == self.record(3))
            .ok_or("mixed claim disappeared")?;
        let offset = if correction { 8 } else { 5 };
        let decision = mneme_memory::build_decision(
            self.record(offset),
            self.revision(offset),
            &super::scope(0)?,
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::Acceptance,
                target: claim.record_id,
                actor: "synthetic-workload",
                policy: "sustained/v1",
                input_revision: snapshot.revision,
                outcome: "accepted",
                rationale: "synthetic review",
                evidence: &[],
                related: &[],
            },
        );
        let mut next = mneme_memory::build_assertion_revision(
            claim,
            self.revision(offset + 1),
            mneme_core::Lifecycle::Accepted,
            mneme_core::Reference::local(decision.record_id, mneme_core::RecordKind::Decision),
            None,
        );
        if correction {
            next.payload.insert(
                mneme_core::Symbol::from("value"),
                mneme_core::Value::string("SQLite WAL"),
            );
        }
        let operation = if correction {
            "correction"
        } else {
            "acceptance"
        };
        let request = batch(
            format!("{operation}-{}", self.iteration),
            vec![decision, next],
            Vec::new(),
        )?;
        super::timed(samples, operation, "mixed-private", self.iteration, || {
            Ok(
                mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator)
                    .commit(request)?,
            )
        })?;
        let history = workspace.record_revisions(self.record(3))?;
        let expected = if correction {
            vec![self.revision(3), self.revision(6), self.revision(9)]
        } else {
            vec![self.revision(3), self.revision(6)]
        };
        if history
            .iter()
            .map(|record| record.revision_id)
            .collect::<Vec<_>>()
            != expected
        {
            return Err(
                "mixed assertion history differs from the independent transition sequence".into(),
            );
        }
        Ok(())
    }

    fn checkpoint(
        &self,
        workspace: &mut mneme_store::Workspace,
        samples: &mut Vec<super::Sample>,
    ) -> super::Result<()> {
        let checkpoint = mneme_memory::build_checkpoint(
            self.record(12),
            self.revision(12),
            &super::scope(0)?,
            mneme_memory::CheckpointOptions {
                goal: "verify Cedar memory",
                state: "paused",
                episodes: &[mneme_core::Reference::local(
                    self.record(1),
                    mneme_core::RecordKind::Episode,
                )],
                verified_outcomes: &[],
                revision: workspace.current_revision()?,
                note: Some("No tool action has run"),
            },
        );
        let request = batch(
            format!("checkpoint-{}", self.iteration),
            vec![checkpoint],
            Vec::new(),
        )?;
        super::timed(
            samples,
            "checkpoint",
            "mixed-private",
            self.iteration,
            || {
                Ok(
                    mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator)
                        .commit(request)?,
                )
            },
        )?;
        Ok(())
    }

    fn observe(
        &self,
        workspace: &mut mneme_store::Workspace,
        samples: &mut Vec<super::Sample>,
    ) -> super::Result<()> {
        let revision = workspace.current_revision()?;
        let explanation =
            super::timed(samples, "explain", "mixed-private", self.iteration, || {
                Ok(
                    mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator).explain(
                        self.record(3),
                        mneme_memory::Policy {
                            max_explanation_nodes: 64,
                            max_excerpt_bytes: 4096,
                        },
                    )?,
                )
            })?;
        if explanation.workspace_revision != revision
            || explanation.assertion.lifecycle != mneme_core::Lifecycle::Accepted
            || explanation.assertion.value != mneme_core::Value::string("SQLite WAL")
            || explanation.evidence.len() != 1
            || explanation.evidence[0].source != self.record(0)
            || explanation.evidence[0].source_revision != self.revision(0)
            || explanation.evidence[0]
                .excerpt
                .as_ref()
                .map(|excerpt| excerpt.bytes.as_slice())
                != Some(b"Cedar uses SQLite.".as_slice())
        {
            return Err(format!("explanation differs from independently authored content, identity or lifecycle: {explanation:#?}").into());
        }
        let request = mneme_recall::Request::lexical(
            "synthetic-workload",
            super::scope(0)?,
            revision,
            mneme_core::Timestamp::from_nanos(2_000),
            "Cedar SQLite",
        );
        let response = super::timed(samples, "recall", "mixed-private", self.iteration, || {
            Ok(mneme_recall::Service::new(workspace).recall(request)?)
        })?;
        let has_exact_support = response.candidates.iter().any(|candidate| {
            candidate.assertion == Some(self.record(3))
                && candidate.evidence.iter().any(|evidence| {
                    evidence.source == self.record(0)
                        && evidence.source_revision == Some(self.revision(0))
                        && evidence.eligible
                })
        });
        if response.context.served_revision != revision || !has_exact_support {
            return Err(
                "recall omitted the accepted claim and its exact eligible source support".into(),
            );
        }
        Ok(())
    }

    fn consolidate(
        &self,
        workspace: &mut mneme_store::Workspace,
        samples: &mut Vec<super::Sample>,
    ) -> super::Result<()> {
        let id = format!("mixed-consolidation-{}", self.iteration);
        let query = "continuous";
        let job = mneme_consolidation::adapter::WorkspaceJob::new(
            super::scope(0)?,
            mneme_memory::Access::Operator,
            mneme_consolidation::adapter::JobRequest {
                actor: "synthetic-workload",
                job_id: &id,
                idempotency_key: &id,
                query,
                at: mneme_core::Timestamp::from_nanos(2_000),
                recorded_at: mneme_core::Timestamp::from_nanos(3_000),
            },
        );
        let receipt = super::timed(
            samples,
            "consolidation",
            "mixed-private",
            self.iteration,
            || {
                Ok(mneme_consolidation::adapter::consolidate_workspace(
                    workspace, &job,
                )?)
            },
        )?;
        if let Some(sample) = samples.last_mut() {
            sample.outcome = match receipt.status {
                mneme_consolidation::JobStatus::Complete => "complete",
                mneme_consolidation::JobStatus::Partial => "partial",
                _ => "unsuccessful",
            };
        }
        // Ranked recall never proves exhaustive coverage; a valid proposal from
        // that bounded selection must retain the partial job classification.
        if receipt.status != mneme_consolidation::JobStatus::Partial || receipt.committed.len() != 1
        {
            return Err(format!(
                "consolidation differs from the bounded one-source model: {receipt:#?}"
            )
            .into());
        }
        let explanation = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator)
            .explain(
                receipt.committed[0].assertion,
                mneme_memory::Policy {
                    max_explanation_nodes: 64,
                    max_excerpt_bytes: 4096,
                },
            )?;
        if explanation.assertion.lifecycle != mneme_core::Lifecycle::Proposed
            || explanation.evidence.len() != 1
            || explanation.evidence[0].source != self.record(0)
            || explanation.evidence[0].source_revision != self.revision(0)
        {
            return Err("consolidation changed proposal status or exact evidence identity".into());
        }
        Ok(())
    }

    fn forget(
        &self,
        workspace: &mut mneme_store::Workspace,
        samples: &mut Vec<super::Sample>,
    ) -> super::Result<()> {
        let snapshot = workspace.snapshot()?;
        let request = mneme_retention::Request {
            actor: "synthetic-workload".to_owned(),
            scope: super::scope(0)?,
            base_revision: snapshot.revision,
            idempotency_key: format!("forget-{}", self.iteration),
            operation: mneme_retention::OperationKind::Forget,
            selector: mneme_retention::Selector::Source(self.record(0)),
            effective: None,
            policy: mneme_retention::Policy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        };
        let outcome = super::timed(samples, "forget", "mixed-private", self.iteration, || {
            Ok(mneme_retention::Engine::new(workspace).execute(request)?)
        })?;
        super::timed(
            samples,
            "cleanup-resume",
            "mixed-private",
            self.iteration,
            || Ok(mneme_retention::Engine::new(workspace).resume(&outcome.operation_id)?),
        )?;
        if workspace
            .snapshot_at(snapshot.revision, Some(snapshot.eligibility_generation))
            .is_ok()
        {
            return Err("stale eligibility generation survived forgetting".into());
        }
        let current = workspace.snapshot_at(snapshot.revision, None)?;
        if current
            .records
            .iter()
            .any(|record| record.record_id == self.record(0))
        {
            return Err("historical snapshot resurrected forgotten source".into());
        }
        Ok(())
    }
}

fn batch(
    key: String,
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
) -> super::Result<mneme_memory::Batch> {
    Ok(mneme_memory::Batch {
        actor: "synthetic-workload".to_owned(),
        scope: super::scope(0)?,
        idempotency_key: key,
        records,
        source_blobs,
        publications: Vec::new(),
    })
}
