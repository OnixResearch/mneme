//! Semantic facts derived from the live contract value.
//!
//! A fact names one field or one typed relation. Comparing the canonical fact
//! set with what a decoded arm can still report produces the loss list; no
//! loss is authored by hand.

use serde::Serialize;

pub fn canonical(
    investigation: &crate::contract::types::Investigation,
) -> Result<std::collections::BTreeSet<String>, String> {
    let mut facts = document_items(investigation)?;
    facts.extend(link_facts(investigation)?);
    Ok(facts)
}

/// Document and item facts, without relation edges. A decoded arm that carries
/// item payloads but no relation labels compares against this subset.
pub fn document_items(
    investigation: &crate::contract::types::Investigation,
) -> Result<std::collections::BTreeSet<String>, String> {
    let mut facts = std::collections::BTreeSet::new();
    facts.insert(format!("document:version={}", investigation.version));
    facts.insert(hashed("document:question", &investigation.question));
    facts.insert(hashed(
        "document:interpretation",
        &investigation.interpretation,
    ));
    for (index, text) in investigation.unresolved.iter().enumerate() {
        facts.insert(hashed(&format!("document:unresolved:{index}"), text));
    }
    facts.insert(format!("document:passages={}", investigation.passages.len()));
    facts.insert(format!("document:adrs={}", investigation.adrs.len()));
    for alternative in &investigation.alternatives {
        insert(
            &mut facts,
            &alternative.id,
            alternative_facts(alternative)?,
        )?;
    }
    for assumption in &investigation.assumptions {
        insert(&mut facts, &assumption.id, assumption_facts(assumption))?;
    }
    for attempt in &investigation.attempts {
        insert(&mut facts, &attempt.id, attempt_facts(attempt)?)?;
    }
    for decision in &investigation.decisions {
        insert(&mut facts, &decision.id, decision_facts(decision)?)?;
    }
    for work in &investigation.work {
        insert(&mut facts, &work.id, work_facts(work)?)?;
    }
    let prose = crate::prose::all(investigation)?;
    for (id, text) in prose {
        facts.insert(format!("prose:{id}:sha256={}", crate::digest::hex(text.as_bytes())));
        facts.insert(format!("item:{id}"));
        facts.insert(format!("identity-unique:{id}"));
    }
    Ok(facts)
}

pub fn link_facts(
    investigation: &crate::contract::types::Investigation,
) -> Result<std::collections::BTreeSet<String>, String> {
    let mut facts = std::collections::BTreeSet::new();
    for link in &investigation.links {
        let relation = word(&link.relation)?;
        facts.insert(format!("link:{}->{}:{relation}", link.from, link.to));
        facts.insert(format!("linkpair:{}->{}", link.from, link.to));
        if link.relation == crate::contract::types::Relation::Organization {
            facts.insert(format!("organization:{}->{}", link.from, link.to));
        }
        if let Some(evidence) = &link.evidence {
            facts.insert(format!(
                "evidence:{}->{}:{relation}:{}",
                link.from,
                link.to,
                pin(evidence)
            ));
        }
    }
    Ok(facts)
}

pub fn prose_facts(
    prose: &std::collections::BTreeMap<String, String>,
) -> std::collections::BTreeSet<String> {
    let mut facts = std::collections::BTreeSet::new();
    for (id, text) in prose {
        facts.insert(format!("prose:{id}:sha256={}", crate::digest::hex(text.as_bytes())));
        facts.insert(format!("item:{id}"));
        facts.insert(format!("identity-unique:{id}"));
    }
    facts
}

pub fn edge_facts(
    edges: &std::collections::BTreeSet<(String, String)>,
) -> std::collections::BTreeSet<String> {
    edges
        .iter()
        .map(|(from, to)| format!("linkpair:{from}->{to}"))
        .collect()
}

fn insert(
    facts: &mut std::collections::BTreeSet<String>,
    id: &str,
    item: Vec<String>,
) -> Result<(), String> {
    if item.is_empty() {
        return Err(format!("item {id} produced no facts"));
    }
    facts.extend(item);
    Ok(())
}

fn alternative_facts(
    alternative: &crate::contract::types::Alternative,
) -> Result<Vec<String>, String> {
    Ok(vec![
        hashed(&format!("alternative:{}:title", alternative.id), &alternative.title),
        hashed(
            &format!("alternative:{}:approach", alternative.id),
            &alternative.approach,
        ),
        format!(
            "alternative:{}:status={}",
            alternative.id,
            word(&alternative.status)?
        ),
        hashed(
            &format!("alternative:{}:reason", alternative.id),
            &alternative.reason,
        ),
    ])
}

fn assumption_facts(assumption: &crate::contract::types::Assumption) -> Vec<String> {
    vec![
        hashed(
            &format!("assumption:{}:statement", assumption.id),
            &assumption.statement,
        ),
        format!(
            "assumption:{}:claim={}",
            assumption.id,
            pin(&assumption.claim)
        ),
    ]
}

fn attempt_facts(attempt: &crate::contract::types::Attempt) -> Result<Vec<String>, String> {
    let mut facts = vec![
        format!("attempt:{}:alternative={}", attempt.id, attempt.alternative),
        hashed(&format!("attempt:{}:setup", attempt.id), &attempt.setup),
        format!(
            "attempt:{}:outcome={}",
            attempt.id,
            word(&attempt.outcome)?
        ),
        hashed(
            &format!("attempt:{}:observation", attempt.id),
            &attempt.observation,
        ),
    ];
    for (index, reason) in attempt.unavailable.iter().enumerate() {
        facts.push(hashed(
            &format!("attempt:{}:unavailable:{index}", attempt.id),
            reason,
        ));
    }
    for (index, source) in attempt.sources.iter().enumerate() {
        facts.push(format!(
            "attempt:{}:source:{index}={}",
            attempt.id,
            pin(source)
        ));
    }
    for (index, artifact) in attempt.artifacts.iter().enumerate() {
        facts.push(format!(
            "attempt:{}:artifact:{index}={}",
            attempt.id,
            pin(artifact)
        ));
    }
    Ok(facts)
}

fn decision_facts(
    decision: &crate::contract::types::Decision,
) -> Result<Vec<String>, String> {
    let mut facts = vec![
        format!("decision:{}:option={}", decision.id, decision.option),
        format!("decision:{}:kind={}", decision.id, word(&decision.kind)?),
        hashed(&format!("decision:{}:maker", decision.id), &decision.maker),
        hashed(
            &format!("decision:{}:rationale", decision.id),
            &decision.rationale,
        ),
        hashed(
            &format!("decision:{}:scope", decision.id),
            &decision.effective_scope,
        ),
        hashed(
            &format!("decision:{}:authority", decision.id),
            &decision.authority_policy,
        ),
    ];
    for (index, assumption) in decision.assumptions.iter().enumerate() {
        facts.push(format!(
            "decision:{}:assumption:{index}={assumption}",
            decision.id
        ));
    }
    for (index, claim) in decision.claims.iter().enumerate() {
        facts.push(format!(
            "decision:{}:claim:{index}={}",
            decision.id,
            pin(claim)
        ));
    }
    for (index, work) in decision.subsequent_work.iter().enumerate() {
        facts.push(format!("decision:{}:work:{index}={work}", decision.id));
    }
    if let Some(previous) = &decision.supersedes {
        facts.push(format!("decision:{}:supersedes={previous}", decision.id));
    }
    Ok(facts)
}

fn work_facts(work: &crate::contract::types::NativeWork) -> Result<Vec<String>, String> {
    Ok(vec![
        format!("work:{}:owner={}", work.id, word(&work.owner)?),
        hashed(&format!("work:{}:identity", work.id), &work.identity),
        hashed(&format!("work:{}:version", work.id), &work.version),
        format!("work:{}:source={}", work.id, pin(&work.source)),
        hashed(&format!("work:{}:cue", work.id), &work.cue),
    ])
}

fn word<T: Serialize>(value: &T) -> Result<String, String> {
    match serde_json::to_value(value).map_err(|error| error.to_string())? {
        serde_json::Value::String(text) => Ok(text),
        other => Err(format!("expected a unit enum string, found {other}")),
    }
}

fn pin(value: &crate::contract::types::RecordPin) -> String {
    format!("{}@{}", value.record, value.revision)
}

fn hashed(name: &str, text: &str) -> String {
    format!("{name}=sha256:{}", crate::digest::hex(text.as_bytes()))
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Loss {
    pub missing: Vec<String>,
    pub added: Vec<String>,
    pub missing_categories: std::collections::BTreeMap<String, usize>,
    pub added_categories: std::collections::BTreeMap<String, usize>,
}

pub fn compare(
    canonical: &std::collections::BTreeSet<String>,
    observed: &std::collections::BTreeSet<String>,
) -> Loss {
    let missing: Vec<String> = canonical.difference(observed).map(String::clone).collect();
    let added: Vec<String> = observed.difference(canonical).map(String::clone).collect();
    Loss {
        missing_categories: categories(&missing),
        added_categories: categories(&added),
        missing,
        added,
    }
}

fn categories(facts: &[String]) -> std::collections::BTreeMap<String, usize> {
    let mut counts = std::collections::BTreeMap::new();
    for fact in facts {
        let category = fact.split(':').next().unwrap_or("unknown").to_owned();
        *counts.entry(category).or_insert(0) += 1;
    }
    counts
}

/// Direct answers to the issue's four loss questions, computed from facts.
pub fn checks(
    observed: &std::collections::BTreeSet<String>,
) -> std::collections::BTreeMap<String, bool> {
    let mut checks = std::collections::BTreeMap::new();
    let support = observed.contains("link:assumption-fixture-stable->decision-jsonl:support");
    let challenge =
        observed.contains("link:attempt-weave-template->decision-weave:challenge");
    let organization = observed.contains("organization:investigation->alt-weave");
    checks.insert(
        "failedAttemptOutcome".to_owned(),
        observed.contains("attempt:attempt-weave-template:outcome=failed-implementation"),
    );
    checks.insert(
        "rejectedOptionStatus".to_owned(),
        observed.contains("alternative:alt-tree:status=rejected"),
    );
    checks.insert(
        "supersedesField".to_owned(),
        observed.contains("decision:decision-jsonl:supersedes=decision-weave"),
    );
    checks.insert(
        "supersedesRelation".to_owned(),
        observed.contains("link:decision-jsonl->decision-weave:supersession"),
    );
    checks.insert(
        "supportRelation".to_owned(),
        support,
    );
    checks.insert(
        "challengeRelation".to_owned(),
        challenge,
    );
    checks.insert(
        "organizationRelation".to_owned(),
        organization,
    );
    checks.insert(
        "relationKindsDistinct".to_owned(),
        support && challenge && organization,
    );
    checks.insert(
        "failedAttemptProse".to_owned(),
        observed
            .iter()
            .any(|fact| fact.starts_with("prose:attempt-weave-template:sha256=")),
    );
    checks
}
