//! Acceptance suite for the inbox: proposed claims waiting for a person's
//! decision, what other actors recorded, a decision taking a proposal out, the
//! bounds of both lists and how elapsed time reads.
//!
//! Each case runs the desktop vault's inbox read over a real workspace with
//! records committed through the memory engine, or the pure ordering core.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProposalExpectation {
    subject: String,
    /// Predicate, value and proposer of each proposal, in commit order.
    proposals: Vec<(String, String, String)>,
    /// The inbox's claims, newest first.
    claims: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ActivityExpectation {
    /// Actor and summary of each observation, in commit order.
    observations: Vec<(String, String)>,
    lines: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DecisionExpectation {
    subject: String,
    proposals: Vec<(String, String, String)>,
    /// The predicate of the proposal the reader accepts.
    accepted: String,
    remaining: Vec<String>,
    activity: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BoundExpectation {
    proposals: usize,
    listed: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ElapsedExpectation {
    /// Seconds elapsed and how the inbox words them.
    cases: Vec<(i64, String)>,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "proposals-wait-in-the-inbox" => proposal_case(case),
        "activity-leaves-out-the-reader" => activity_case(case),
        "a-decision-takes-a-proposal-out" => decision_case(case),
        "long-lists-are-bounded" => bound_case(case),
        "elapsed-time-reads-in-words" => elapsed_case(case),
        other => Err(format!("unknown inbox acceptance case {other}")),
    }
}

/// The inbox over the production vault read and the pure ordering core.
pub fn review(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/inbox", "notes-first-surface", run_case)
}

/// Commit `records` in `scope` as `actor` through the memory engine.
fn commit(
    root: &std::path::Path,
    actor: &str,
    scope: &mneme_core::ScopeId,
    key: &str,
    records: Vec<mneme_store::RecordDraft>,
) -> Result<(), String> {
    let mut workspace = super::ui::open_workspace(root)?;
    mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .commit(mneme_memory::Batch {
            actor: actor.to_owned(),
            scope: scope.clone(),
            idempotency_key: key.to_owned(),
            records,
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// Commit the fixture entity, labelled `label`, in the eval scope.
fn add_entity(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    label: &str,
) -> Result<(), String> {
    let mut payload = mneme_core::fixtures::entity().payload;
    payload.insert(
        mneme_core::Symbol::from("label"),
        mneme_core::Value::string(label),
    );
    let entity = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: mneme_core::fixtures::entity_id(),
        revision_id: mneme_core::RevisionId::from_bytes([0x60; 16]),
        predecessor: None,
        scope: scope.clone(),
        payload,
    };
    commit(
        root,
        "ui-eval",
        scope,
        &format!("entity-{scope}"),
        vec![entity],
    )
}

/// Commit one proposal per entry, each in its own revision, and return their
/// identities in order.
fn add_proposals(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    proposals: &[(String, String, String)],
    first_byte: u8,
) -> Result<Vec<mneme_core::RecordId>, String> {
    proposals
        .iter()
        .zip(first_byte..)
        .map(|((predicate, value, by), byte)| {
            let claim = mneme_core::RecordId::from_bytes([byte; 16]);
            let draft = mneme_memory::build_proposed_assertion(
                claim,
                mneme_core::RevisionId::from_bytes([byte; 16]),
                scope,
                mneme_memory::ProposedAssertionOptions {
                    subject: mneme_core::fixtures::entity_id(),
                    predicate,
                    value: mneme_core::Value::string(value.as_str()),
                    stance: mneme_memory::Stance::Affirm,
                    origin: mneme_memory::Origin::AuthoredStatement,
                    asserted_by: by,
                    valid_time: mneme_core::ValidTime::since(mneme_core::Timestamp::from_nanos(10)),
                    evidence: &[],
                    extraction: None,
                    superseded_by: None,
                },
            );
            commit(root, by, scope, &format!("proposal-{byte}"), vec![draft])?;
            Ok(claim)
        })
        .collect()
}

fn claims_of(inbox: &mneme_desktop::model::review::Inbox) -> Vec<String> {
    inbox
        .proposals
        .items
        .iter()
        .map(mneme_notes::listing::inbox::claim_text)
        .collect()
}

fn proposal_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ProposalExpectation = super::ui::decode(case)?;
    let (_temp, root, vault) = super::ui::fresh_vault()?;
    let scope = super::ui::scope()?;
    add_entity(&root, &scope, &expectation.subject)?;
    add_proposals(&root, &scope, &expectation.proposals, 0x10)?;
    // A proposal in another scope never reaches this vault's inbox.
    let other = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "birch")
        .map_err(|error| error.to_string())?;
    add_proposals(&root, &other, &expectation.proposals, 0x30)?;
    let inbox = vault.inbox().map_err(|error| error.to_string())?;
    let claims = claims_of(&inbox);
    if claims != expectation.claims || inbox.proposals.total != expectation.claims.len() {
        return Err(format!("the inbox lists {claims:?}"));
    }
    Ok(())
}

fn activity_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ActivityExpectation = super::ui::decode(case)?;
    let (_temp, root, vault) = super::ui::fresh_vault()?;
    let scope = super::ui::scope()?;
    for ((actor, summary), byte) in expectation.observations.iter().zip(0x50_u8..) {
        let episode = mneme_memory::build_episode(
            mneme_core::RecordId::from_bytes([byte; 16]),
            mneme_core::RevisionId::from_bytes([byte; 16]),
            &scope,
            mneme_memory::EpisodeOptions {
                actor,
                episode_type: "observation",
                occurred: mneme_core::ValidTime::since(mneme_core::Timestamp::from_nanos(5)),
                summary,
                source: None,
                related: &[],
            },
        );
        commit(
            &root,
            actor,
            &scope,
            &format!("episode-{byte}"),
            vec![episode],
        )?;
    }
    let inbox = vault.inbox().map_err(|error| error.to_string())?;
    let lines: Vec<String> = inbox
        .activity
        .items
        .iter()
        .map(mneme_notes::listing::inbox::sentence)
        .collect();
    if lines != expectation.lines {
        return Err(format!("the activity reads {lines:?}"));
    }
    Ok(())
}

fn decision_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: DecisionExpectation = super::ui::decode(case)?;
    let (_temp, root, vault) = super::ui::fresh_vault()?;
    let scope = super::ui::scope()?;
    add_entity(&root, &scope, &expectation.subject)?;
    let claims = add_proposals(&root, &scope, &expectation.proposals, 0x10)?;
    let accepted = expectation
        .proposals
        .iter()
        .zip(claims)
        .find(|((predicate, _, _), _)| *predicate == expectation.accepted)
        .map(|(_, claim)| claim)
        .ok_or_else(|| format!("no proposal of {}", expectation.accepted))?;
    let note = vault
        .create_note("Review notes", mneme_notes::Format::Markdown)
        .map_err(|error| error.to_string())?;
    let mut controller = vault.open_note(note).map_err(|error| error.to_string())?;
    let inspector = controller
        .claim_inspector(accepted)
        .map_err(|error| error.to_string())?;
    controller
        .accept_proposal(&inspector, "checked against the source")
        .map_err(|error| error.to_string())?;
    let inbox = vault.inbox().map_err(|error| error.to_string())?;
    let remaining = claims_of(&inbox);
    if remaining != expectation.remaining || inbox.activity.total != expectation.activity {
        return Err(format!(
            "after the decision the inbox lists {remaining:?} with {} events",
            inbox.activity.total
        ));
    }
    Ok(())
}

fn bound_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: BoundExpectation = super::ui::decode(case)?;
    let proposals = (0..expectation.proposals)
        .zip(0_i64..)
        .zip((0_u8..=u8::MAX).cycle())
        .map(
            |((position, at_nanos), byte)| mneme_notes::listing::inbox::Proposal {
                claim: mneme_core::RecordId::from_bytes([byte; 16]),
                subject: "Cedar".to_owned(),
                predicate: format!("p{position}"),
                value: "v".to_owned(),
                proposed_by: "agent".to_owned(),
                at_nanos,
                evidence: 0,
            },
        )
        .collect();
    let listed = mneme_notes::listing::inbox::pending(proposals);
    let is_newest_first = listed.items.windows(2).all(|pair| {
        pair.first().map(|item| item.at_nanos) >= pair.get(1).map(|item| item.at_nanos)
    });
    if listed.items.len() != expectation.listed
        || listed.total != expectation.proposals
        || !listed.is_truncated()
        || !is_newest_first
    {
        return Err(format!(
            "{} proposals listed {} of {}",
            expectation.proposals,
            listed.items.len(),
            listed.total
        ));
    }
    Ok(())
}

fn elapsed_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ElapsedExpectation = super::ui::decode(case)?;
    let now = 1_000_000_i64.saturating_mul(1_000_000_000);
    for (seconds, words) in &expectation.cases {
        let at = now.saturating_sub(seconds.saturating_mul(1_000_000_000));
        let said = mneme_notes::listing::inbox::ago(now, at);
        if said != *words {
            return Err(format!("{seconds} s reads {said:?}"));
        }
    }
    Ok(())
}
