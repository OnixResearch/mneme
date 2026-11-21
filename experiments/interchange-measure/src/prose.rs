//! Rendered text for formats that carry prose rather than typed fields.
//!
//! Only authored string fields are rendered. Status, outcome, kind, scope and
//! record pins stay structural, so a format that carries prose alone cannot
//! silently claim to have preserved them.

pub fn all(
    investigation: &crate::contract::types::Investigation,
) -> Result<std::collections::BTreeMap<String, String>, String> {
    let mut prose = std::collections::BTreeMap::new();
    put(&mut prose, "investigation", root(investigation))?;
    for alternative in &investigation.alternatives {
        put(&mut prose, &alternative.id, alternative_text(alternative))?;
    }
    for assumption in &investigation.assumptions {
        put(&mut prose, &assumption.id, assumption.statement.clone())?;
    }
    for attempt in &investigation.attempts {
        put(&mut prose, &attempt.id, attempt_text(attempt))?;
    }
    for decision in &investigation.decisions {
        put(&mut prose, &decision.id, decision_text(decision))?;
    }
    for work in &investigation.work {
        put(&mut prose, &work.id, work_text(work))?;
    }
    Ok(prose)
}

fn put(
    prose: &mut std::collections::BTreeMap<String, String>,
    id: &str,
    text: String,
) -> Result<(), String> {
    if prose.insert(id.to_owned(), text).is_some() {
        return Err(format!("duplicate item identity {id}"));
    }
    Ok(())
}

fn lines(parts: &[&str]) -> String {
    let mut text = String::new();
    for part in parts.iter().filter(|part| !part.is_empty()) {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(part);
    }
    text
}

fn root(investigation: &crate::contract::types::Investigation) -> String {
    let mut parts = vec![
        investigation.question.as_str(),
        investigation.interpretation.as_str(),
    ];
    parts.extend(investigation.unresolved.iter().map(String::as_str));
    lines(&parts)
}

fn alternative_text(alternative: &crate::contract::types::Alternative) -> String {
    lines(&[
        alternative.title.as_str(),
        alternative.approach.as_str(),
        alternative.reason.as_str(),
    ])
}

fn attempt_text(attempt: &crate::contract::types::Attempt) -> String {
    let mut parts = vec![attempt.setup.as_str(), attempt.observation.as_str()];
    parts.extend(attempt.unavailable.iter().map(String::as_str));
    lines(&parts)
}

fn decision_text(decision: &crate::contract::types::Decision) -> String {
    lines(&[
        decision.maker.as_str(),
        decision.rationale.as_str(),
        decision.effective_scope.as_str(),
        decision.authority_policy.as_str(),
    ])
}

fn work_text(work: &crate::contract::types::NativeWork) -> String {
    lines(&[
        work.identity.as_str(),
        work.version.as_str(),
        work.cue.as_str(),
    ])
}
