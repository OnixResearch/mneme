use super::*;

#[derive(Clone, Debug, serde::Serialize)]
pub struct Evidence {
    pub pin: RecordPin,
    pub source: RecordPin,
    pub relation: String,
    pub availability: String,
    pub withdrawn: bool,
    pub eligible: bool,
    pub changed: bool,
    pub start: Option<u64>,
    /// Engine source spans use INCLUSIVE ends.
    pub end_inclusive: Option<u64>,
    pub excerpt: Option<String>,
    pub excerpt_truncated: bool,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Derivation {
    pub id: String,
    pub eligible: bool,
    pub reasons: Vec<String>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Support {
    pub expected: RecordPin,
    pub current: Option<RecordPin>,
    pub lifecycle: String,
    pub eligible: bool,
    pub changed: bool,
    pub evidence: Vec<Evidence>,
    pub alternatives: Vec<Derivation>,
    pub independent_supports: usize,
    pub shared_ancestry: bool,
    pub roots: Vec<RecordPin>,
    pub truncated: bool,
    pub unavailable: Option<String>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Impact {
    pub decision: String,
    pub reconsider: bool,
    pub reasons: Vec<String>,
    pub surviving_claims: Vec<RecordPin>,
    pub unresolved: bool,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct PassageStatus {
    pub id: String,
    pub available: bool,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Projection {
    pub pin: RecordPin,
    pub revision: String,
    pub current_revision: String,
    pub generation: u64,
    pub scope: String,
    pub data: Investigation,
    /// Current evidence eligibility, distinct from selected historical workflow.
    pub supports: Vec<Support>,
    pub impacts: Vec<Impact>,
    pub passages: Vec<PassageStatus>,
    /// Exact captured owner reports. Cues never stand in for fences/results.
    pub work: Vec<super::WorkSource>,
    pub limit: usize,
    pub omitted: usize,
    pub coverage: String,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct EvidenceSource {
    pub evidence: RecordPin,
    pub source_pin: RecordPin,
    pub generation: u64,
    pub revision: String,
    pub source: String,
    pub start: u64,
    pub end: u64,
    pub availability: String,
    pub withdrawn: bool,
}

impl crate::notes::Vault {
    pub fn open_research_evidence(
        &self,
        pin: &RecordPin,
    ) -> Result<EvidenceSource, crate::model::UiError> {
        let workspace = self.open_workspace_handle()?;
        let view = view_at(&workspace, self.scope(), None)?;
        let (id, expected) = pin.ids().map_err(invalid)?;
        let owner = scoped_record(&view, id, self.scope())?;
        if owner.revision_id != expected {
            return Err(crate::model::UiError::Conflict(
                "evidence changed; reload its investigation".to_owned(),
            ));
        }
        let evidence = view.evidence(id)?;
        let source = view.evidence_source(&evidence)?;
        if source.record.scope != *self.scope() {
            return Err(crate::model::UiError::Denied);
        }
        let bytes = match view.source_status_for(&source)? {
            mneme_memory::SourceStatus::Retained(bytes) if bytes.len() <= passage::MAX_SOURCE => {
                bytes
            }
            status => {
                return Err(invalid(format!(
                    "evidence source unavailable: {:?}",
                    status.availability()
                )));
            }
        };
        let text = String::from_utf8(bytes).map_err(|_| invalid("evidence is not UTF-8 text"))?;
        let (start, end) = match evidence.span {
            Some(span) => (
                span.start(),
                span.end()
                    .checked_add(1)
                    .ok_or_else(|| invalid("evidence span overflows"))?,
            ),
            None => (0, text.len() as u64),
        };
        let a = usize::try_from(start).map_err(|e| invalid(e.to_string()))?;
        let b = usize::try_from(end).map_err(|e| invalid(e.to_string()))?;
        if text.get(a..b).is_none() {
            return Err(invalid("evidence span is not on retained UTF-8 boundaries"));
        }
        workspace.recheck(view.snapshot())?;
        Ok(EvidenceSource {
            evidence: pin.clone(),
            source_pin: RecordPin::new(source.record.record_id, source.record.revision_id),
            generation: view.snapshot().eligibility_generation,
            revision: view.revision().to_hex(),
            source: text,
            start,
            end,
            availability: "retained".to_owned(),
            withdrawn: view.is_withdrawn(id),
        })
    }

    pub fn research_projection(
        &self,
        id: mneme_core::RecordId,
        revision: Option<mneme_core::WorkspaceRevisionId>,
        limit: u32,
    ) -> Result<Projection, crate::model::UiError> {
        if limit == 0 || limit > MAX_PAGE {
            return Err(invalid("support limit must be 1–32"));
        }
        let limit = usize::try_from(limit).map_err(|error| invalid(error.to_string()))?;
        let workspace = self.open_workspace_handle()?;
        let selected = view_at(&workspace, self.scope(), revision)?;
        let current = view_at(&workspace, self.scope(), None)?;
        let record = scoped_record(&selected, id, self.scope())?;
        scoped_record(&current, id, self.scope())?;
        let data = decode(record)?;
        current_access(&data, &workspace, &current, self.scope())?;
        let pins = claim_pins(&data);
        let omitted = pins.len().saturating_sub(limit) + data.work.len().saturating_sub(limit);
        let supports = pins
            .values()
            .take(limit)
            .map(|pin| inspect(&selected, &current, self.scope(), pin))
            .collect::<Result<Vec<_>, _>>()?;
        let impacts = data
            .decisions
            .iter()
            .map(|decision| impact(decision, &data, &supports))
            .collect();
        let passages = self.passage_statuses(&data);
        workspace.recheck(selected.snapshot())?;
        unmoved(&workspace, &current, "research projection")?;
        let work: Vec<_> = data
            .work
            .iter()
            .take(limit)
            .map(|w| super::owners::inspect(w, &workspace, &current, self.scope()))
            .collect();
        unmoved(&workspace, &current, "native owner inspection")?;
        let is_partial = omitted > 0
            || supports
                .iter()
                .any(|s| s.truncated || s.unavailable.is_some())
            || work.iter().any(|w| w.unavailable.is_some())
            || passages.iter().any(|p| !p.available);
        Ok(Projection {
            pin: RecordPin::new(record.record_id, record.revision_id),
            revision: selected.revision().to_hex(),
            current_revision: current.revision().to_hex(),
            generation: current.snapshot().eligibility_generation,
            scope: self.scope().to_string(),
            data,
            supports,
            impacts,
            passages,
            work,
            limit,
            omitted,
            coverage: if is_partial {
                "partial: bounded support or unavailable inputs; consequences unresolved"
            } else {
                "complete for this bounded investigation; not a world-completeness claim"
            }
            .to_owned(),
        })
    }

    /// Whether each attached passage still opens exactly; an unavailable
    /// passage never falls back to current text.
    fn passage_statuses(&self, data: &Investigation) -> Vec<PassageStatus> {
        data.passages
            .iter()
            .map(|attachment| match self.open_passage(&attachment.citation) {
                Ok(_) => PassageStatus {
                    id: attachment.id.clone(),
                    available: true,
                    reason: None,
                },
                Err(_) => PassageStatus {
                    id: attachment.id.clone(),
                    available: false,
                    reason: Some(
                        "retained passage unavailable; no current-text fallback".to_owned(),
                    ),
                },
            })
            .collect()
    }
}

/// Each exact claim revision the investigation's assumptions and decisions
/// rest on, once.
fn claim_pins(data: &Investigation) -> std::collections::BTreeMap<(String, String), &RecordPin> {
    data.assumptions
        .iter()
        .map(|a| &a.claim)
        .chain(data.decisions.iter().flat_map(|d| &d.claims))
        .map(|pin| ((pin.record.clone(), pin.revision.clone()), pin))
        .collect()
}

/// Refuse when the workspace moved past `current` while a projection read it.
fn unmoved(
    workspace: &mneme_store::Workspace,
    current: &mneme_memory::View,
    during: &str,
) -> Result<(), crate::model::UiError> {
    workspace.recheck(current.snapshot())?;
    if workspace.current_revision()? != current.revision() {
        return Err(crate::model::UiError::Conflict(format!(
            "workspace moved during {during}; reload"
        )));
    }
    Ok(())
}

fn inspect(
    selected: &mneme_memory::View,
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    expected: &RecordPin,
) -> Result<Support, crate::model::UiError> {
    let (id, revision) = expected.ids().map_err(invalid)?;
    let record = scoped_record(view, id, scope)?;
    let explanation = view.explain(
        id,
        mneme_memory::Policy {
            max_explanation_nodes: 32,
            max_excerpt_bytes: 2048,
        },
    )?;
    // The engine evaluates independent derivation alternatives and root ancestry.
    // The application does not infer support by counting links or summaries.
    let evidence = scoped_evidence(selected, view, scope, &explanation)?;
    let has_evidence_changed = evidence.iter().any(|e| e.changed);
    Ok(Support {
        expected: expected.clone(),
        current: Some(RecordPin::new(id, record.revision_id)),
        lifecycle: format!("{:?}", explanation.assertion.lifecycle),
        eligible: view.assertion_eligible(id),
        changed: revision != record.revision_id || has_evidence_changed,
        evidence,
        alternatives: explanation
            .derivations
            .iter()
            .map(|d| Derivation {
                id: d.derivation.to_hex(),
                eligible: d.eligible,
                reasons: d.reasons.clone(),
            })
            .collect(),
        independent_supports: explanation.corroboration.independent_supports,
        shared_ancestry: explanation.corroboration.shared_ancestry,
        roots: explanation
            .corroboration
            .roots
            .iter()
            .map(|(id, revision)| RecordPin::new(*id, *revision))
            .collect(),
        truncated: explanation.truncated,
        unavailable: None,
    })
}

/// The accessible evidence of an explanation in `scope`, and whether each item
/// changed since `selected`.
fn scoped_evidence(
    selected: &mneme_memory::View,
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    explanation: &mneme_memory::Explanation,
) -> Result<Vec<Evidence>, crate::model::UiError> {
    let mut evidence = Vec::with_capacity(explanation.evidence.len());
    for e in &explanation.evidence {
        if e.inaccessible {
            continue;
        }
        let owner = view.evidence(e.evidence)?;
        if owner.record.scope != *scope {
            continue;
        }
        evidence.push(Evidence {
            pin: RecordPin::new(e.evidence, owner.record.revision_id),
            source: RecordPin::new(e.source, e.source_revision),
            relation: match owner.relation {
                mneme_memory::SupportRelation::Supports => "supports",
                mneme_memory::SupportRelation::Challenges => "challenges",
            }
            .to_owned(),
            availability: format!("{:?}", e.availability),
            withdrawn: e.withdrawn,
            eligible: e.eligible,
            changed: selected
                .evidence(e.evidence)
                .is_ok_and(|old| old.record.revision_id != owner.record.revision_id)
                || view
                    .current_source_revision(e.source)
                    .is_ok_and(|revision| revision != e.source_revision),
            start: e.span_start,
            end_inclusive: e.span_end,
            excerpt: e
                .excerpt
                .as_ref()
                .map(|x| String::from_utf8_lossy(&x.bytes).into_owned()),
            excerpt_truncated: e.excerpt.as_ref().is_some_and(|x| x.truncated),
        });
    }
    Ok(evidence)
}

fn impact(decision: &Decision, data: &Investigation, supports: &[Support]) -> Impact {
    let support = |claim: &RecordPin| supports.iter().find(|s| s.expected == *claim);
    let mut review = Review {
        reasons: Vec::new(),
        is_unresolved: false,
    };
    for assumption in &decision.assumptions {
        if let Some(a) = data.assumptions.iter().find(|a| a.id == *assumption) {
            review.assumption(assumption, &a.claim, support(&a.claim));
        }
    }
    let mut surviving_claims = Vec::with_capacity(decision.claims.len());
    for pin in &decision.claims {
        if let Some(current) = review.claim(pin, support(pin)) {
            surviving_claims.push(current);
        }
    }
    Impact {
        decision: decision.id.clone(),
        reconsider: !review.reasons.is_empty(),
        reasons: review.reasons,
        surviving_claims,
        unresolved: review.is_unresolved,
    }
}

/// Why one decision may need reconsidering. A reason names changed or lost
/// support; an unresolved review could not read some of that support.
struct Review {
    reasons: Vec<String>,
    is_unresolved: bool,
}

impl Review {
    fn assumption(&mut self, assumption: &str, claim: &RecordPin, support: Option<&Support>) {
        let Some(s) = support else {
            self.is_unresolved = true;
            self.reasons
                .push(format!("assumption {assumption} omitted by support bound"));
            return;
        };
        if s.changed {
            self.reasons.push(format!(
                "decisive assumption {assumption} changed from revision {}",
                claim.revision
            ));
        }
        if !s.eligible {
            self.reasons.push(format!(
                "decisive assumption {assumption} is not currently eligible ({})",
                s.lifecycle
            ));
        }
        if s.evidence.iter().any(|e| e.withdrawn) {
            self.reasons.push(format!("decisive assumption {assumption} has withdrawn justification; {} independent supports survive", s.independent_supports));
        }
        if s.evidence
            .iter()
            .any(|e| e.relation == "challenges" && e.eligible)
        {
            self.reasons.push(format!(
                "decisive assumption {assumption} has a conflicting observation (not withdrawal)"
            ));
        }
        if s.evidence.iter().any(|e| e.availability != "Retained") {
            self.reasons.push(format!(
                "decisive assumption {assumption} has uninspectable evidence, not a false value"
            ));
            self.is_unresolved = true;
        }
        self.is_unresolved |= s.truncated;
    }

    /// Review one claim a decision rests on; returns its current revision when
    /// its support is still eligible.
    fn claim(&mut self, pin: &RecordPin, support: Option<&Support>) -> Option<RecordPin> {
        let Some(s) = support else {
            self.is_unresolved = true;
            self.reasons
                .push(format!("claim {} omitted by support bound", pin.record));
            return None;
        };
        if s.changed {
            self.reasons
                .push(format!("claim {} revision changed", pin.record));
        }
        if !s.eligible {
            self.reasons.push(format!(
                "claim {} lost eligible support ({})",
                pin.record, s.lifecycle
            ));
        }
        if s.evidence.iter().any(|e| e.withdrawn) {
            self.reasons.push(format!(
                "claim {} has withdrawn justification; {} eligible alternatives survive",
                pin.record,
                s.alternatives.iter().filter(|a| a.eligible).count()
            ));
        }
        if s.evidence
            .iter()
            .any(|e| e.relation == "challenges" && e.eligible)
        {
            self.reasons.push(format!(
                "claim {} has an eligible conflicting observation (not withdrawal)",
                pin.record
            ));
        }
        if s.evidence.iter().any(|e| e.availability != "Retained") {
            self.reasons.push(format!(
                "claim {} has uninspectable/pruned evidence; this does not assert false",
                pin.record
            ));
            self.is_unresolved = true;
        }
        self.is_unresolved |= s.truncated;
        s.current.clone().filter(|_| s.eligible)
    }
}
