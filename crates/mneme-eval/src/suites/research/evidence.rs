use super::*;

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}
fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

struct Seed {
    claim: mneme_desktop::model::research::RecordPin,
    sources: Vec<mneme_core::RecordId>,
    evidence: Vec<mneme_desktop::model::research::RecordPin>,
}

const SUPPORT_BYTES: [u8; 3] = [0x51, 0x53, 0x55];

/// Declared ancestry and relation of the synthetic supporting observations.
#[derive(Clone, Copy)]
enum Support {
    Independent,
    Challenging,
    SharedAncestry,
}

impl Support {
    fn has_shared_ancestry(self) -> bool {
        matches!(self, Self::SharedAncestry)
    }

    fn challenges_last(self) -> bool {
        matches!(self, Self::Challenging)
    }
}

fn commit(
    vault: &mneme_desktop::notes::Vault,
    key: &str,
    records: Vec<mneme_store::RecordDraft>,
) -> Result<(), String> {
    let mut workspace = vault.open_workspace_handle().map_err(text)?;
    mneme_memory::Engine::new(
        &mut workspace,
        mneme_memory::Access::scopes([vault.scope().clone()]),
    )
    .commit(mneme_memory::Batch {
        actor: vault.actor().to_owned(),
        scope: vault.scope().clone(),
        idempotency_key: key.to_owned(),
        records,
        source_blobs: Vec::new(),
        publications: Vec::new(),
    })
    .map_err(text)?;
    Ok(())
}

fn seed(vault: &mneme_desktop::notes::Vault, support: Support) -> Result<Seed, String> {
    let (sources, pins) = seed_sources(vault)?;
    commit_subject(vault)?;
    seed_observations(vault, support, &pins)?;
    Ok(Seed {
        claim: mneme_desktop::model::research::RecordPin::new(rid(0x60), rev(0x64)),
        sources,
        evidence: SUPPORT_BYTES
            .iter()
            .map(|b| mneme_desktop::model::research::RecordPin::new(rid(*b), rev(*b)))
            .collect(),
    })
}

fn seed_sources(
    vault: &mneme_desktop::notes::Vault,
) -> Result<(Vec<mneme_core::RecordId>, Vec<mneme_doc::SourcePin>), String> {
    let titles = [
        "Synthetic source 0",
        "Synthetic source 1",
        "Synthetic source 2",
    ];
    let mut sources = Vec::with_capacity(titles.len());
    let mut pins = Vec::with_capacity(titles.len());
    for (index, title) in titles.iter().enumerate() {
        let (source, pin) = seed_source(vault, index, title)?;
        sources.push(source);
        pins.push(pin);
    }
    Ok((sources, pins))
}

fn seed_source(
    vault: &mneme_desktop::notes::Vault,
    index: usize,
    title: &str,
) -> Result<(mneme_core::RecordId, mneme_doc::SourcePin), String> {
    let source = format!("# Source {index}\n\nRetained observation {index}.\n");
    let document = super::create_source_note(
        vault,
        mneme_desktop::notes::creation::AuthoredNote {
            title,
            format: mneme_notes::Format::Markdown,
            source: &source,
        },
    )?;
    let document = vault.scoped_document(document).map_err(text)?;
    Ok((document.source.source, document.source))
}

fn commit_subject(vault: &mneme_desktop::notes::Vault) -> Result<(), String> {
    commit(
        vault,
        "research-subject",
        vec![mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: mneme_core::fixtures::entity_id(),
            revision_id: rev(0x0b),
            predecessor: None,
            scope: vault.scope().clone(),
            payload: mneme_core::fixtures::entity().payload,
        }],
    )?;
    Ok(())
}

fn seed_observations(
    vault: &mneme_desktop::notes::Vault,
    support: Support,
    pins: &[mneme_doc::SourcePin],
) -> Result<(), String> {
    let references: Vec<_> = SUPPORT_BYTES
        .iter()
        .map(|b| mneme_core::Reference::local(rid(*b), mneme_core::RecordKind::Evidence))
        .collect();
    let records = seed_steps(vault, support, pins, &references)?;
    commit(vault, "research-observations", records)?;
    decide(
        vault,
        0x62,
        mneme_core::Lifecycle::Accepted,
        mneme_memory::DecisionKind::Acceptance,
        "accepted",
    )
}

fn seed_steps(
    vault: &mneme_desktop::notes::Vault,
    support: Support,
    pins: &[mneme_doc::SourcePin],
    references: &[mneme_core::Reference],
) -> Result<Vec<mneme_store::RecordDraft>, String> {
    let mut records = Vec::with_capacity(SUPPORT_BYTES.len() + 1);
    for (index, byte) in SUPPORT_BYTES.iter().copied().enumerate() {
        let pin = pins.get(index).ok_or("research source pin missing")?;
        let ancestry = if support.has_shared_ancestry() && index > 0 {
            vec![
                references
                    .first()
                    .ok_or("shared ancestry reference missing")?
                    .clone(),
            ]
        } else {
            Vec::new()
        };
        records.push(mneme_memory::build_evidence(
            rid(byte),
            rev(byte),
            vault.scope(),
            mneme_memory::EvidenceOptions {
                assertion: rid(0x60),
                source: pin.source,
                source_revision: pin.revision,
                span: Some(mneme_core::SourceSpan::new(0, 0).map_err(text)?),
                anchor: None,
                relation: if support.challenges_last() && index == 2 {
                    mneme_memory::SupportRelation::Challenges
                } else {
                    mneme_memory::SupportRelation::Supports
                },
                origin: mneme_core::Origin::AuthoredStatement,
                ancestry: &ancestry,
            },
        ));
    }
    records.push(mneme_memory::build_proposed_assertion(
        rid(0x60),
        rev(0x60),
        vault.scope(),
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: "candidate-admission",
            value: mneme_core::Value::string("retain baseline"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: vault.actor(),
            valid_time: mneme_core::ValidTime::always(),
            evidence: references,
            extraction: None,
            superseded_by: None,
        },
    ));
    Ok(records)
}

fn decide(
    vault: &mneme_desktop::notes::Vault,
    byte: u8,
    lifecycle: mneme_core::Lifecycle,
    kind: mneme_memory::DecisionKind,
    outcome: &str,
) -> Result<(), String> {
    let workspace = vault.open_workspace_handle().map_err(text)?;
    let base = workspace.current_revision().map_err(text)?;
    let current = workspace
        .record_revisions(rid(0x60))
        .map_err(text)?
        .pop()
        .ok_or("claim absent")?;
    let decision = mneme_memory::build_decision(
        rid(byte),
        rev(byte),
        vault.scope(),
        mneme_memory::DecisionOptions {
            kind,
            target: rid(0x60),
            actor: vault.actor(),
            policy: "synthetic-fixture/v1",
            input_revision: base,
            outcome,
            rationale: "Explicit attributed synthetic acceptance/correction",
            evidence: &[],
            related: &[],
        },
    );
    let changed = mneme_memory::build_assertion_revision(
        &current,
        rev(byte + 2),
        lifecycle,
        mneme_core::Reference::local(rid(byte), mneme_core::RecordKind::Decision),
        None,
    );
    commit(vault, &format!("decide-{byte}"), vec![decision, changed])
}

fn withdraw(
    vault: &mneme_desktop::notes::Vault,
    source: mneme_core::RecordId,
    operation: mneme_retention::OperationKind,
) -> Result<(), String> {
    let mut workspace = vault.open_workspace_handle().map_err(text)?;
    let request = mneme_retention::Request {
        actor: vault.actor().to_owned(),
        scope: vault.scope().clone(),
        base_revision: workspace.current_revision().map_err(text)?,
        idempotency_key: format!("retention-{source}-{operation:?}"),
        operation,
        selector: if operation == mneme_retention::OperationKind::AssertionRetraction {
            mneme_retention::Selector::SourceSupport(source)
        } else {
            mneme_retention::Selector::Source(source)
        },
        effective: None,
        policy: mneme_retention::Policy {
            version: mneme_retention::POLICY_VERSION.to_owned(),
            retain_assertion_after_prune: true,
            block_content_replay: true,
            retain_withdrawn_evidence_metadata: true,
        },
    };
    mneme_retention::Engine::new(&mut workspace)
        .execute(request)
        .map_err(text)?;
    Ok(())
}

fn data(seed: &Seed) -> mneme_desktop::model::research::Investigation {
    let mut data = investigation();
    data.attempts[0].sources.push(seed.evidence[0].clone());
    data.attempts[0].artifacts.push(seed.evidence[0].clone());
    data.attempts[1].sources.push(seed.evidence[1].clone());
    data.assumptions
        .push(mneme_desktop::model::research::Assumption {
            id: "decisive".to_owned(),
            statement: "The current candidate is admissible under the stated limits".to_owned(),
            claim: seed.claim.clone(),
        });
    data.decisions[0].assumptions.push("decisive".to_owned());
    data.decisions[0].claims.push(seed.claim.clone());
    data.links.push(mneme_desktop::model::research::Link {
        from: "failure".to_owned(),
        to: "keep".to_owned(),
        relation: mneme_desktop::model::research::Relation::Support,
        evidence: Some(seed.evidence[0].clone()),
    });
    data
}

pub(super) fn impact() -> Result<(), String> {
    let (_temp, _root, vault) = super::super::ui::fresh_vault()?;
    let seed = seed(&vault, Support::Challenging)?;
    let saved = save(&vault, data(&seed))?;
    let before = projection(&vault, &saved.id, 32)?;
    if !before.supports[0]
        .evidence
        .iter()
        .any(|e| e.relation == "challenges")
        || !before.impacts[0]
            .reasons
            .iter()
            .any(|r| r.contains("conflicting observation"))
    {
        return Err("a conflicting observation became withdrawal or disappeared".to_owned());
    }
    withdraw(
        &vault,
        seed.sources[0],
        mneme_retention::OperationKind::AssertionRetraction,
    )?;
    let surviving = projection(&vault, &saved.id, 32)?;
    if !surviving.supports[0].eligible
        || surviving.impacts[0].surviving_claims.is_empty()
        || !surviving.supports[0]
            .evidence
            .iter()
            .any(|e| e.withdrawn && !e.eligible)
        || !surviving.impacts[0]
            .reasons
            .iter()
            .any(|r| r.contains("withdrawn justification"))
    {
        return Err(
            "withdrawal removed independent support or failed to explain the change".to_owned(),
        );
    }
    withdraw(
        &vault,
        seed.sources[1],
        mneme_retention::OperationKind::AssertionRetraction,
    )?;
    let unsupported = projection(&vault, &saved.id, 32)?;
    if unsupported.supports[0].eligible || !unsupported.impacts[0].surviving_claims.is_empty() {
        return Err("final-support withdrawal kept the conclusion eligible".to_owned());
    }
    reconsideration()?;
    let (_temp2, _root2, pruned_vault) = super::super::ui::fresh_vault()?;
    let pruned_seed = seed_for_prune(&pruned_vault)?;
    let pruned_saved = save(&pruned_vault, data(&pruned_seed))?;
    withdraw(
        &pruned_vault,
        pruned_seed.sources[0],
        mneme_retention::OperationKind::SourcePruning,
    )?;
    let pruned = projection(&pruned_vault, &pruned_saved.id, 32)?;
    if !pruned.supports[0].eligible
        || !pruned.supports[0]
            .evidence
            .iter()
            .any(|e| e.availability == "Pruned" && e.excerpt.is_none())
        || !pruned.impacts[0].unresolved
    {
        return Err("pruning asserted false, invented an excerpt or hid uncertainty".to_owned());
    }
    Ok(())
}

/// A person retracting the decisive assumption asks for reconsideration. The
/// engine refuses any claim revision that still cites withdrawn evidence, so
/// the correction is made on a vault whose support was never withdrawn.
fn reconsideration() -> Result<(), String> {
    let (_temp, _root, vault) = super::super::ui::fresh_vault()?;
    let seed = seed(&vault, Support::Challenging)?;
    let saved = save(&vault, data(&seed))?;
    decide(
        &vault,
        0x68,
        mneme_core::Lifecycle::Retracted,
        mneme_memory::DecisionKind::Retraction,
        "retracted",
    )?;
    let corrected = projection(&vault, &saved.id, 32)?;
    if !corrected.impacts[0].reconsider
        || !corrected.impacts[0]
            .reasons
            .iter()
            .any(|r| r.contains("decisive assumption decisive changed"))
    {
        return Err(
            "changed decisive assumption did not trigger inspectable reconsideration".to_owned(),
        );
    }
    Ok(())
}

fn seed_for_prune(vault: &mneme_desktop::notes::Vault) -> Result<Seed, String> {
    seed(vault, Support::Independent)
}

pub(super) fn ancestry() -> Result<(), String> {
    let (_temp, _root, vault) = super::super::ui::fresh_vault()?;
    let seed = seed(&vault, Support::SharedAncestry)?;
    let saved = save(&vault, data(&seed))?;
    let projected = projection(&vault, &saved.id, 32)?;
    let support = &projected.supports[0];
    if support.independent_supports != 1 || !support.shared_ancestry || support.roots.len() != 1 {
        return Err(format!(
            "copied summaries inflated independent ancestry: {support:?}"
        ));
    }
    Ok(())
}

pub(super) fn relations() -> Result<(), String> {
    let (_temp, _root, vault) = super::super::ui::fresh_vault()?;
    let seed = seed(&vault, Support::Independent)?;
    let saved = save(&vault, data(&seed))?;
    let mut edit = vault
        .prepare_research(Some(&saved.id), None)
        .map_err(text)?;
    edit.proposal
        .links
        .push(mneme_desktop::model::research::Link {
            from: "baseline".to_owned(),
            to: "candidate".to_owned(),
            relation: mneme_desktop::model::research::Relation::Prerequisite,
            evidence: None,
        });
    edit.proposal
        .links
        .push(mneme_desktop::model::research::Link {
            from: "candidate".to_owned(),
            to: "baseline".to_owned(),
            relation: mneme_desktop::model::research::Relation::Prerequisite,
            evidence: None,
        });
    require_refusal(vault.save_research(&edit), "cycle")?;
    edit.proposal.links.truncate(1);
    edit.proposal.links[0].to = "candidate".to_owned();
    require_refusal(vault.save_research(&edit), "target item's engine claim")?;
    relations_steps(&vault, edit)?;
    let mut bounded = vault
        .prepare_research(Some(&saved.id), None)
        .map_err(text)?;
    bounded
        .proposal
        .assumptions
        .push(mneme_desktop::model::research::Assumption {
            id: "other".to_owned(),
            statement: "Another explicit assumption".to_owned(),
            claim: mneme_desktop::model::research::RecordPin::new(rid(0x72), rev(0x72)),
        });
    let mut successor = bounded.proposal.decisions[0].clone();
    successor.id = "bounded-successor".to_owned();
    successor.assumptions.push("other".to_owned());
    successor.supersedes = Some("keep".to_owned());
    bounded.proposal.decisions.push(successor);
    vault.save_research(&bounded).map_err(text)?;
    let bounded_projection = projection(&vault, &saved.id, 1)?;
    if bounded_projection.omitted != 1
        || !bounded_projection.coverage.starts_with("partial")
        || !bounded_projection.impacts[1].unresolved
    {
        return Err("bounded support omission was presented as complete consequences".to_owned());
    }
    if vault
        .research_projection(
            mneme_core::RecordId::from_hex(&saved.id).map_err(text)?,
            None,
            0,
        )
        .is_ok()
        || vault.research_list(0, 33).is_ok()
    {
        return Err("out-of-bounds projection was served".to_owned());
    }
    Ok(())
}

fn relations_steps(
    vault: &mneme_desktop::notes::Vault,
    mut edit: mneme_desktop::model::research::Edit,
) -> Result<(), String> {
    edit.proposal.links[0].relation = mneme_desktop::model::research::Relation::Organization;
    require_refusal(
        vault.save_research(&edit),
        "cannot borrow evidence authority",
    )?;
    let second = mneme_memory::build_proposed_assertion(
        rid(0x72),
        rev(0x72),
        vault.scope(),
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: "second-assumption",
            value: mneme_core::Value::string("unresolved"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: vault.actor(),
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[],
            extraction: None,
            superseded_by: None,
        },
    );
    commit(vault, "second-assumption", vec![second])?;
    Ok(())
}
