//! Synthetic, production-store decision and passage acceptance. No model calls.

mod citations;
mod evidence;

pub fn execute(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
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

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn investigation() -> mneme_desktop::model::research::Investigation {
    let mut data = mneme_desktop::model::research::Investigation::new(
        "Which Cedar storage approach should we pursue?".to_owned(),
    );
    data.interpretation = "Local interpretation, not empirical evidence".to_owned();
    data.alternatives = vec![
        mneme_desktop::model::research::Alternative {
            id: "baseline".to_owned(),
            title: "Keep baseline".to_owned(),
            approach: "Retain current storage".to_owned(),
            status: mneme_desktop::model::research::AlternativeStatus::Recommended,
            reason: "Pending qualification".to_owned(),
        },
        mneme_desktop::model::research::Alternative {
            id: "candidate".to_owned(),
            title: "Try candidate".to_owned(),
            approach: "Evaluate a separate candidate".to_owned(),
            status: mneme_desktop::model::research::AlternativeStatus::Rejected,
            reason: "The retained attempt failed to start".to_owned(),
        },
    ];
    data.attempts = vec![
        mneme_desktop::model::research::Attempt {
            id: "failure".to_owned(),
            alternative: "candidate".to_owned(),
            setup: "Synthetic implementation attempt".to_owned(),
            sources: Vec::new(),
            artifacts: Vec::new(),
            outcome: mneme_desktop::model::research::Outcome::FailedImplementation,
            observation: "Implementation did not start; this is not evidence against the idea"
                .to_owned(),
            unavailable: vec![
                "No historical benchmark artifact is claimed by this synthetic fixture".to_owned(),
            ],
        },
        mneme_desktop::model::research::Attempt {
            id: "inconclusive".to_owned(),
            alternative: "candidate".to_owned(),
            setup: "Synthetic repeat in a different environment".to_owned(),
            sources: Vec::new(),
            artifacts: Vec::new(),
            outcome: mneme_desktop::model::research::Outcome::UnsupportedEnvironment,
            observation: "Required device unavailable".to_owned(),
            unavailable: vec!["No device observation".to_owned()],
        },
    ];
    data.decisions
        .push(mneme_desktop::model::research::Decision {
            id: "keep".to_owned(),
            option: "baseline".to_owned(),
            kind: mneme_desktop::model::research::ChoiceKind::LocalResearch,
            maker: "ui-eval".to_owned(),
            rationale: "Retain the baseline pending actual qualification".to_owned(),
            effective_scope: "project:cedar".to_owned(),
            authority_policy: "local research only".to_owned(),
            assumptions: Vec::new(),
            claims: Vec::new(),
            subsequent_work: Vec::new(),
            supersedes: None,
        });
    data
}

fn save(
    vault: &mneme_desktop::notes::Vault,
    data: mneme_desktop::model::research::Investigation,
) -> Result<mneme_desktop::model::research::Saved, String> {
    let mut edit = vault
        .prepare_research(None, Some(&data.question))
        .map_err(text)?;
    edit.proposal = data;
    vault.save_research(&edit).map_err(text)
}

fn projection(
    vault: &mneme_desktop::notes::Vault,
    id: &str,
    limit: u32,
) -> Result<mneme_desktop::model::research::Projection, String> {
    vault
        .research_projection(
            mneme_core::RecordId::from_hex(id).map_err(text)?,
            None,
            limit,
        )
        .map_err(text)
}

fn require_refusal<T>(
    result: Result<T, mneme_desktop::model::UiError>,
    fragment: &str,
) -> Result<(), String> {
    match result {
        Err(error) if error.to_string().contains(fragment) => Ok(()),
        Err(error) => Err(format!("wrong refusal: {error}; expected {fragment}")),
        Ok(_) => Err(format!("accepted forbidden operation ({fragment})")),
    }
}

fn history() -> Result<(), String> {
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let saved = save(&vault, investigation())?;
    let mut stale = vault
        .prepare_research(Some(&saved.id), None)
        .map_err(text)?;
    stale.proposal.interpretation =
        "User's proposed reinterpretation must survive a conflict".to_owned();
    let retained = serde_json::to_vec(&stale).map_err(text)?;
    let mut winner = stale.clone();
    winner.operation_key.push_str("-winner");
    winner.proposal.interpretation = "Concurrent winner".to_owned();
    let committed = vault.save_research(&winner).map_err(text)?;
    let replay = vault.save_research(&winner).map_err(text)?;
    if replay.workspace_revision != committed.workspace_revision {
        return Err("lost-response retry created a second commit".to_owned());
    }
    if vault.save_research(&stale).is_ok() || serde_json::to_vec(&stale).map_err(text)? != retained
    {
        return Err("stale edit overwrote the winner or lost the proposal".to_owned());
    }
    let mut rewritten = vault
        .prepare_research(Some(&saved.id), None)
        .map_err(text)?;
    rewritten.proposal.attempts[0].observation = "Pretend the failure succeeded".to_owned();
    require_refusal(vault.save_research(&rewritten), "retain prior")?;
    let mut next = vault
        .prepare_research(Some(&saved.id), None)
        .map_err(text)?;
    let mut choice = next.proposal.decisions[0].clone();
    choice.id = "changed-mind".to_owned();
    choice.kind = mneme_desktop::model::research::ChoiceKind::Proposed;
    choice.option = "candidate".to_owned();
    choice.rationale = "Reconsider, without erasing the earlier local choice".to_owned();
    choice.supersedes = Some("keep".to_owned());
    next.proposal.decisions.push(choice);
    vault.save_research(&next).map_err(text)?;
    let current = projection(&vault, &saved.id, 32)?;
    if current.data.decisions.len() != 2 || current.data.attempts != investigation().attempts {
        return Err("changes of mind erased decision/failed-attempt history".to_owned());
    }
    let historic = vault
        .research_projection(
            mneme_core::RecordId::from_hex(&saved.id).map_err(text)?,
            Some(
                mneme_core::WorkspaceRevisionId::from_hex(&saved.workspace_revision)
                    .map_err(text)?,
            ),
            32,
        )
        .map_err(text)?;
    if historic.data.decisions.len() != 1 || historic.pin.revision != saved.record_revision {
        return Err("historical decision silently became the current summary".to_owned());
    }
    Ok(())
}

fn native_adr(case: &crate::cases::Case) -> Result<(), String> {
    let receipt: serde_json::Value = super::ui::decode(case)?;
    let receipt_text = serde_json::to_string(&receipt).map_err(text)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let doc = native_receipt_note(&vault, &receipt_text)?;
    let selection = citations::select(&vault, doc, "adr-reader", 0, 0..receipt_text.len())?;
    let adr = mneme_desktop::model::research::native::receipt(&receipt_text, selection.citation)
        .map_err(text)?;
    require_native_receipt(&adr, &receipt)?;
    let citation = require_local_adr_refused(&vault, adr)?;
    require_forged_lifecycle_refused(receipt, citation)?;
    Ok(())
}

fn create_source_note(
    vault: &mneme_desktop::notes::Vault,
    note: mneme_desktop::notes::creation::AuthoredNote<'_>,
) -> Result<mneme_core::RecordId, String> {
    vault.create_note_from_source(note).map_err(text)
}

fn native_receipt_note(
    vault: &mneme_desktop::notes::Vault,
    receipt_text: &str,
) -> Result<mneme_core::RecordId, String> {
    create_source_note(
        vault,
        mneme_desktop::notes::creation::AuthoredNote {
            title: "Synthetic native receipt",
            format: mneme_notes::Format::Markdown,
            source: receipt_text,
        },
    )
}

fn require_native_receipt(
    adr: &mneme_desktop::model::research::native::Adr,
    receipt: &serde_json::Value,
) -> Result<(), String> {
    if adr.lifecycle != "accepted"
        || adr.owner_state["lifecycle"]["actor"] != "synthetic-approver"
        || adr.state_identity != receipt["state_identity"]
    {
        return Err("native lifecycle/attribution/identity was lost or fabricated".to_owned());
    }
    Ok(())
}

fn require_local_adr_refused(
    vault: &mneme_desktop::notes::Vault,
    adr: mneme_desktop::model::research::native::Adr,
) -> Result<mneme_desktop::model::research::passage::Citation, String> {
    let citation = adr.receipt.clone();
    let mut local = vault
        .prepare_research(None, Some("Can the graph accept an ADR?"))
        .map_err(text)?;
    local.proposal.adrs.push(adr);
    require_refusal(vault.save_research(&local), "revision changed")?;
    Ok(citation)
}

fn require_forged_lifecycle_refused(
    receipt: serde_json::Value,
    citation: mneme_desktop::model::research::passage::Citation,
) -> Result<(), String> {
    let mut forged = receipt;
    forged["lifecycle"] = serde_json::json!("accepted");
    let text = serde_json::to_string(&forged).map_err(text)?;
    if mneme_desktop::model::research::native::receipt(&text, citation).is_ok() {
        return Err("invented lifecycle shape was accepted as a native owner receipt".to_owned());
    }
    Ok(())
}

fn native_work() -> Result<(), String> {
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let report = "{\"schema\":\"mneme.local-verification-observation\",\"version\":1,\"status\":\"unavailable\",\"accepted\":false,\"candidateCommit\":\"synthetic-candidate\",\"work\":{\"workVersion\":\"synthetic-version\"}}";
    let source = verifier_observation(&vault, report)?;
    let mut data = investigation();
    data.work.push(verifier_work(&source));
    let saved = save(&vault, data)?;
    let projected = projection(&vault, &saved.id, 32)?;
    if projected.work[0].text.as_deref() != Some(report)
        || projected.data.work[0].cue != "ready (planning cue only)"
    {
        return Err("cue replaced the exact unavailable verification observation".to_owned());
    }
    Ok(())
}

fn verifier_observation(
    vault: &mneme_desktop::notes::Vault,
    report: &str,
) -> Result<mneme_doc::DocumentView, String> {
    let document = create_source_note(
        vault,
        mneme_desktop::notes::creation::AuthoredNote {
            title: "Synthetic captured verifier observation",
            format: mneme_notes::Format::Markdown,
            source: report,
        },
    )?;
    vault.scoped_document(document).map_err(text)
}

fn verifier_work(source: &mneme_doc::DocumentView) -> mneme_desktop::model::research::NativeWork {
    mneme_desktop::model::research::NativeWork {
        id: "verify".to_owned(),
        owner: mneme_desktop::model::research::Owner::CandidateVerifier,
        identity: "synthetic-slice".to_owned(),
        version: "synthetic-version".to_owned(),
        source: mneme_desktop::model::research::RecordPin::new(
            source.source.source,
            source.source.revision,
        ),
        cue: "ready (planning cue only)".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn synthetic_acceptance() -> Result<(), String> {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/evaluation/ui/research.json");
        for case in crate::suites::load_cases(&path, "ui/research").map_err(super::text)? {
            crate::suites::declared_expectation(&case, &case.id)?;
            super::run_case(&case).map_err(|error| format!("{}: {error}", case.id))?;
        }
        Ok(())
    }
}
