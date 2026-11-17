//! Synthetic, production-store decision and passage acceptance. No model calls.

use mneme_desktop::model::research as domain;

mod citations;
mod evidence;

pub fn execute(_root: &std::path::Path, fixtures: &[crate::cases::ResolvedFixture]) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/research", "decision-workspace", run_case)
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "retained-attempts-decisions-and-stale-edits" => history(),
        "decisive-assumption-and-independent-support" => evidence::impact(),
        "summaries-share-one-ancestry-root" => evidence::ancestry(),
        "typed-edges-do-not-borrow-authority" => evidence::relations(),
        "native-adr-owner-lifecycle-is-not-locally-accepted" => native_adr(case),
        "native-work-cues-remain-separate-from-owner-reports" => native_work(),
        "passage-restart-edit-rename-and-exact-capture" => citations::restart(case),
        "passage-view-revision-scope-and-forget-fences" => citations::fences(case),
        "checked-unicode-repeated-markup-and-code-maps" => citations::maps(case),
        other => Err(format!("unknown research acceptance case {other}")),
    }
}

fn text(error: impl std::fmt::Display) -> String { error.to_string() }

fn investigation() -> domain::Investigation {
    let mut data = domain::Investigation::new("Which Cedar storage approach should we pursue?".to_owned());
    data.interpretation = "Local interpretation, not empirical evidence".to_owned();
    data.alternatives = vec![
        domain::Alternative { id: "baseline".to_owned(), title: "Keep baseline".to_owned(), approach: "Retain current storage".to_owned(), status: domain::AlternativeStatus::Recommended, reason: "Pending qualification".to_owned() },
        domain::Alternative { id: "candidate".to_owned(), title: "Try candidate".to_owned(), approach: "Evaluate a separate candidate".to_owned(), status: domain::AlternativeStatus::Rejected, reason: "The retained attempt failed to start".to_owned() },
    ];
    data.attempts = vec![
        domain::Attempt { id: "failure".to_owned(), alternative: "candidate".to_owned(), setup: "Synthetic implementation attempt".to_owned(), sources: Vec::new(), artifacts: Vec::new(), outcome: domain::Outcome::FailedImplementation, observation: "Implementation did not start; this is not evidence against the idea".to_owned(), unavailable: vec!["No historical benchmark artifact is claimed by this synthetic fixture".to_owned()] },
        domain::Attempt { id: "inconclusive".to_owned(), alternative: "candidate".to_owned(), setup: "Synthetic repeat in a different environment".to_owned(), sources: Vec::new(), artifacts: Vec::new(), outcome: domain::Outcome::UnsupportedEnvironment, observation: "Required device unavailable".to_owned(), unavailable: vec!["No device observation".to_owned()] },
    ];
    data.decisions.push(domain::Decision { id: "keep".to_owned(), option: "baseline".to_owned(), kind: domain::ChoiceKind::LocalResearch,
        maker: "ui-eval".to_owned(), rationale: "Retain the baseline pending actual qualification".to_owned(), effective_scope: "project:cedar".to_owned(), authority_policy: "local research only".to_owned(), assumptions: Vec::new(), claims: Vec::new(), subsequent_work: Vec::new(), supersedes: None });
    data
}

fn save(vault: &mneme_desktop::notes::Vault, data: domain::Investigation) -> Result<domain::Saved, String> {
    let mut edit = vault.prepare_research(None, Some(&data.question)).map_err(text)?;
    edit.proposal = data;
    vault.save_research(&edit).map_err(text)
}

fn projection(vault: &mneme_desktop::notes::Vault, id: &str, limit: usize) -> Result<domain::Projection, String> {
    vault.research_projection(mneme_core::RecordId::from_hex(id).map_err(text)?, None, limit).map_err(text)
}

fn require_refusal<T>(result: Result<T, mneme_desktop::model::UiError>, fragment: &str) -> Result<(), String> {
    match result { Err(error) if error.to_string().contains(fragment) => Ok(()), Err(error) => Err(format!("wrong refusal: {error}; expected {fragment}")), Ok(_) => Err(format!("accepted forbidden operation ({fragment})")) }
}

fn history() -> Result<(), String> {
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let saved = save(&vault, investigation())?;
    let mut stale = vault.prepare_research(Some(&saved.id), None).map_err(text)?;
    stale.proposal.interpretation = "User's proposed reinterpretation must survive a conflict".to_owned();
    let retained = serde_json::to_vec(&stale).map_err(text)?;
    let mut winner = stale.clone();
    winner.operation_key.push_str("-winner");
    winner.proposal.interpretation = "Concurrent winner".to_owned();
    let committed = vault.save_research(&winner).map_err(text)?;
    let replay = vault.save_research(&winner).map_err(text)?;
    if replay.workspace_revision != committed.workspace_revision { return Err("lost-response retry created a second commit".to_owned()); }
    if vault.save_research(&stale).is_ok() || serde_json::to_vec(&stale).map_err(text)? != retained { return Err("stale edit overwrote the winner or lost the proposal".to_owned()); }
    let mut rewritten = vault.prepare_research(Some(&saved.id), None).map_err(text)?;
    rewritten.proposal.attempts[0].observation = "Pretend the failure succeeded".to_owned();
    require_refusal(vault.save_research(&rewritten), "retain prior")?;
    let mut next = vault.prepare_research(Some(&saved.id), None).map_err(text)?;
    let mut choice = next.proposal.decisions[0].clone();
    choice.id = "changed-mind".to_owned();
    choice.kind = domain::ChoiceKind::Proposed;
    choice.option = "candidate".to_owned();
    choice.rationale = "Reconsider, without erasing the earlier local choice".to_owned();
    choice.supersedes = Some("keep".to_owned());
    next.proposal.decisions.push(choice);
    vault.save_research(&next).map_err(text)?;
    let current = projection(&vault, &saved.id, 32)?;
    if current.data.decisions.len() != 2 || current.data.attempts != investigation().attempts { return Err("changes of mind erased decision/failed-attempt history".to_owned()); }
    let historic = vault.research_projection(mneme_core::RecordId::from_hex(&saved.id).map_err(text)?, Some(mneme_core::WorkspaceRevisionId::from_hex(&saved.workspace_revision).map_err(text)?), 32).map_err(text)?;
    if historic.data.decisions.len() != 1 || historic.pin.revision != saved.record_revision { return Err("historical decision silently became the current summary".to_owned()); }
    Ok(())
}

fn native_adr(case: &crate::cases::Case) -> Result<(), String> {
    let receipt: serde_json::Value = super::ui::decode(case)?;
    let receipt_text = serde_json::to_string(&receipt).map_err(text)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let doc = vault.create_note_from_source("Synthetic native receipt", mneme_notes::Format::Markdown, &receipt_text).map_err(text)?;
    let selection = citations::select(&vault, doc, "adr-reader", 0, 0..receipt_text.len())?;
    let adr = domain::native::receipt(&receipt_text, selection.citation).map_err(text)?;
    if adr.lifecycle != "accepted" || adr.owner_state["lifecycle"]["actor"] != "synthetic-approver"
        || adr.state_identity != receipt["state_identity"] { return Err("native lifecycle/attribution/identity was lost or fabricated".to_owned()); }
    let mut local = vault.prepare_research(None, Some("Can the graph accept an ADR?")).map_err(text)?;
    local.proposal.adrs.push(adr);
    require_refusal(vault.save_research(&local), "revision changed")?;
    let mut forged = receipt;
    forged["lifecycle"] = serde_json::json!("accepted");
    if domain::native::receipt(&serde_json::to_string(&forged).map_err(text)?, local.proposal.adrs[0].receipt.clone()).is_ok() {
        return Err("invented lifecycle shape was accepted as a native owner receipt".to_owned());
    }
    Ok(())
}

fn native_work() -> Result<(), String> {
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let report = "{\"schema\":\"mneme.local-verification-observation\",\"version\":1,\"status\":\"unavailable\",\"accepted\":false,\"candidateCommit\":\"synthetic-candidate\",\"work\":{\"workVersion\":\"synthetic-version\"}}";
    let doc = vault.create_note_from_source("Synthetic captured verifier observation", mneme_notes::Format::Markdown, report).map_err(text)?;
    let source = vault.scoped_document(doc).map_err(text)?;
    let mut data = investigation();
    data.work.push(domain::NativeWork { id: "verify".to_owned(), owner: domain::Owner::CandidateVerifier,
        identity: "synthetic-slice".to_owned(), version: "synthetic-version".to_owned(), source: domain::RecordPin::new(source.source.source, source.source.revision), cue: "ready (planning cue only)".to_owned() });
    let saved = save(&vault, data)?;
    let projected = projection(&vault, &saved.id, 32)?;
    if projected.work[0].text.as_deref() != Some(report) || projected.data.work[0].cue != "ready (planning cue only)" {
        return Err("cue replaced the exact unavailable verification observation".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn synthetic_research_acceptance() -> Result<(), String> {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/evaluation/ui/research.json");
        for case in crate::suites::load_cases(&path, "ui/research").map_err(super::text)? {
            crate::suites::declared_expectation(&case, &case.id)?;
            super::run_case(&case).map_err(|error| format!("{}: {error}", case.id))?;
        }
        Ok(())
    }
}
