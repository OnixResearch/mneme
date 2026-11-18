use super::*;

pub(super) fn history(input: &Input) -> Result<(), String> {
    let space = crate::suites::direction::space::Fixture::new()?;
    let first_edit = space.edit(space.profile(input, Vec::new()), "direction-one")?;
    let first = space.service.save(&first_edit).map_err(err)?;
    require(
        space.service.save(&first_edit).map_err(err)? == first,
        "lost-response retry changed its outcome",
    )?;
    let binding = space.binding(first.pin.clone(), Vec::new(), Vec::new())?;
    let bound = space.service.bind(&binding).map_err(err)?;
    require(
        space.service.bind(&binding).map_err(err)? == bound,
        "binding retry created another outcome",
    )?;
    let mut winner = space.edit(first_edit.profile.clone(), "direction-two")?;
    winner.profile.interpretation =
        "Unrelated clarification; candidate and decisions unchanged".to_owned();
    winner.profile.change_reason =
        "Clarify interpretation without changing any proof subject".to_owned();
    let mut stale = winner.clone();
    stale.operation_key = "stale-proposal".to_owned();
    stale.profile.objective = "Preserve these proposed bytes on conflict".to_owned();
    let original_proposal = stale.clone();
    let second = space.service.save(&winner).map_err(err)?;
    require(
        space.service.save(&stale).is_err() && stale == original_proposal,
        "stale save overwrote or mutated the proposed form",
    )?;
    let mut changed_retry = first_edit.clone();
    changed_retry.profile.objective = "Changed content under an already committed key".to_owned();
    require(
        space.service.save(&changed_retry).is_err(),
        "changed-content retry was accepted",
    )?;
    require(
        space.service.save(&first_edit).map_err(err)? == first,
        "retry after a later direction edit lost the original receipt",
    )?;
    require(
        space.service.bind(&binding).map_err(err)? == bound,
        "historical binding retry was rewritten by a new direction",
    )?;
    let revisions = space.service.history(&first.pin.record, 16).map_err(err)?;
    require(
        revisions.len() == 2 && revisions[0].pin == second.pin && revisions[1].pin == first.pin,
        "direction history is not exact immutable revision history",
    )?;
    require(
        revisions[0].predecessor.as_ref() == Some(&first.pin.revision),
        "direction predecessor changed",
    )?;
    let stored = space
        .workspace
        .record_revisions(mneme_core::RecordId::from_hex(&bound.pin.record).map_err(err)?)
        .map_err(err)?;
    require(
        stored.len() == 1,
        "a direction edit rewrote the historical attempt binding",
    )?;
    let old = planning_change_impact(input, &space, &first, binding)?;
    require(
        space.service.context(&old).map_err(err)?.direction == first.pin,
        "explicit historical revision slid to the current direction",
    )
}

fn planning_change_impact(
    input: &Input,
    space: &space::Fixture,
    first: &mneme_desktop::model::direction::Receipt,
    binding: mneme_desktop::model::direction::Mutation<mneme_notes::direction::Binding>,
) -> Result<mneme_desktop::model::direction::Query, String> {
    let mut query = space.query(input);
    query.current_work = Some(binding.value.work.clone());
    query.requested_subject = binding.value.subject.clone();
    let context = space.service.context(&query).map_err(err)?;
    let impact = context.impacts.first().ok_or("bound attempt was omitted")?;
    require(
        impact.planning == mneme_notes::direction::Freshness::Changed
            && impact.candidate == mneme_notes::direction::Freshness::Same
            && impact.recommendation == mneme_notes::direction::Recommendation::Continue,
        "unrelated planning revision invalidated an unchanged candidate",
    )?;
    let mut old = query.clone();
    old.direction_revision = Some(first.pin.revision.clone());
    Ok(old)
}

pub(super) fn freshness(input: &Input) -> Result<(), String> {
    let mut space = crate::suites::direction::space::Fixture::new()?;
    let source = space.source(0x20, "Cedar evidence for the selected decision")?;
    let decision = space.claim(
        0x40,
        "Use the cedar decision",
        std::slice::from_ref(&source),
        true,
    )?;
    let mut profile = space.profile(
        input,
        vec![mneme_notes::direction::Reference {
            role: mneme_notes::direction::Role::Decision,
            pin: decision.clone(),
        }],
    );
    let direction = space.save(profile.clone(), "initial")?;
    let binding = space.binding(direction.pin, vec![decision.clone()], Vec::new())?;
    let _ = space.service.bind(&binding).map_err(err)?;
    let mut query = space.query(input);
    query.current_work = Some(binding.value.work.clone());
    query.requested_subject = Some(subject());
    let replacement = distinct_freshness_axes(&mut space, source, binding, &mut query)?;
    profile.references = vec![mneme_notes::direction::Reference {
        role: mneme_notes::direction::Role::Decision,
        pin: replacement.clone(),
    }];
    profile.change_reason =
        "The owner chose a different decision; the candidate did not change".to_owned();
    let _ = space.save(profile, "replace-decision")?;
    let changed = space.service.context(&query).map_err(err)?;
    let changed = changed
        .impacts
        .first()
        .ok_or("changed decision impact missing")?;
    require(
        changed.decisions == mneme_notes::direction::Freshness::Changed
            && changed.candidate == mneme_notes::direction::Freshness::Same
            && changed.recommendation == mneme_notes::direction::Recommendation::Adjust,
        "changed decision was confused with candidate change or lost access",
    )?;
    space.decide(space::Decision {
        target: id(0x40),
        byte: 0xa0,
        lifecycle: mneme_core::Lifecycle::Superseded,
        kind: mneme_memory::DecisionKind::Supersession,
        outcome: "superseded",
        successor: Some(mneme_core::Reference::pinned(
            id(0x44),
            mneme_core::RevisionId::from_hex(&replacement.revision).map_err(err)?,
            mneme_core::RecordKind::Assertion,
        )),
    })?;
    let retired = space.service.context(&query).map_err(err)?;
    let retired = retired
        .impacts
        .first()
        .ok_or("superseded decision impact missing")?;
    require(
        retired.decisions == mneme_notes::direction::Freshness::Superseded
            && retired.candidate == mneme_notes::direction::Freshness::Same
            && retired.recommendation == mneme_notes::direction::Recommendation::Stop,
        "supersession was not distinct from changed or unavailable input",
    )
}

fn distinct_freshness_axes(
    space: &mut space::Fixture,
    source: mneme_notes::direction::Pin,
    binding: mneme_desktop::model::direction::Mutation<mneme_notes::direction::Binding>,
    query: &mut mneme_desktop::model::direction::Query,
) -> Result<mneme_notes::direction::Pin, String> {
    let baseline = space.service.context(&*query).map_err(err)?;
    let baseline = baseline.impacts.first().ok_or("missing baseline impact")?;
    require(
        baseline.decisions == mneme_notes::direction::Freshness::Same
            && baseline.candidate == mneme_notes::direction::Freshness::Same
            && baseline.workspace == mneme_notes::direction::Freshness::Changed
            && baseline.verification.starts_with("unknown"),
        "workspace and candidate acceptance axes were collapsed",
    )?;
    query
        .requested_subject
        .as_mut()
        .ok_or("subject missing")?
        .candidate = native("candidate-verifier", "candidate", "tree-b");
    let changed = space.service.context(&*query).map_err(err)?;
    let changed = changed
        .impacts
        .first()
        .ok_or("missing changed candidate impact")?;
    require(
        changed.decisions == mneme_notes::direction::Freshness::Same
            && changed.candidate == mneme_notes::direction::Freshness::Changed
            && changed.policy == mneme_notes::direction::Freshness::Same
            && changed.verifier == mneme_notes::direction::Freshness::Same
            && changed.recommendation == mneme_notes::direction::Recommendation::Adjust,
        "changed candidate reused an unchanged-decision proof",
    )?;
    query.requested_subject = Some(subject());
    query.current_work = Some(native("openspec", "a-different-task", "spec-b"));
    require(
        space
            .service
            .context(&*query)
            .map_err(err)?
            .impacts
            .first()
            .ok_or("impact missing")?
            .work
            == mneme_notes::direction::Freshness::Unknown,
        "a comparison for another work identity invalidated this work",
    )?;
    query.current_work = Some(binding.value.work.clone());
    let replacement = space.claim(0x44, "Use the revised cedar decision", &[source], true)?;
    Ok(replacement)
}

pub(super) fn unknown(input: &Input) -> Result<(), String> {
    let mut space = crate::suites::direction::space::Fixture::new()?;
    let profile = uncertain_profile(input, &mut space)?;
    let _ = space.save(profile, "direction")?;
    let before = space.workspace.snapshot().map_err(err)?;
    let query = space.query(input);
    let context = space.service.context(&query).map_err(err)?;
    let repeated = space.service.context(&query).map_err(err)?;
    require_unknown_attempt(&context)?;
    require_preserved_obligations(&context)?;
    require_checkpoint_expansion(&context)?;
    require_read_only_inspection(&space, &before)?;
    require_stable_identity(&context, &repeated)?;
    require_unknown_budget(&context)
}

fn uncertain_profile(
    input: &Input,
    space: &mut space::Fixture,
) -> Result<mneme_notes::direction::Profile, String> {
    seed_episodes(space)?;
    seed_checkpoint(space, &input.objective)?;
    let obligation = space.entity(0x35, "Reconcile the uncertain result before any retry")?;
    Ok(space.profile(
        input,
        vec![
            mneme_notes::direction::Reference {
                role: mneme_notes::direction::Role::UnknownOutcome,
                pin: space.pin(id(0x31))?,
            },
            mneme_notes::direction::Reference {
                role: mneme_notes::direction::Role::FailedAttempt,
                pin: space.pin(id(0x33))?,
            },
            mneme_notes::direction::Reference {
                role: mneme_notes::direction::Role::Checkpoint,
                pin: space.pin(id(0x34))?,
            },
            mneme_notes::direction::Reference {
                role: mneme_notes::direction::Role::Obligation,
                pin: obligation,
            },
        ],
    ))
}

fn seed_episodes(space: &mut space::Fixture) -> Result<(), String> {
    let episodes = [
        (
            0x30,
            mneme_memory::EpisodeType::Intent,
            "Plan the cedar action",
            Vec::new(),
        ),
        (
            0x31,
            mneme_memory::EpisodeType::Attempt,
            "Cedar external action invoked; result unknown",
            vec![mneme_core::Reference::local(
                id(0x30),
                mneme_core::RecordKind::Episode,
            )],
        ),
        (
            0x32,
            mneme_memory::EpisodeType::Attempt,
            "Earlier cedar action invoked",
            Vec::new(),
        ),
        (
            0x33,
            mneme_memory::EpisodeType::Outcome,
            "Earlier cedar action failed",
            vec![mneme_core::Reference::local(
                id(0x32),
                mneme_core::RecordKind::Episode,
            )],
        ),
    ];
    let mut records = Vec::with_capacity(episodes.len());
    for (byte, kind, text, related) in episodes {
        records.push(mneme_memory::build_episode(
            id(byte),
            revision(byte),
            &space.scope,
            mneme_memory::EpisodeOptions {
                actor: space::ACTOR,
                episode_type: kind.name(),
                occurred: mneme_core::ValidTime::Unknown,
                summary: text,
                source: None,
                related: &related,
            },
        ));
    }
    space.commit("episodes", records, Vec::new())
}

fn seed_checkpoint(space: &mut space::Fixture, objective: &str) -> Result<(), String> {
    let checkpoint = mneme_memory::build_checkpoint(
        id(0x34),
        revision(0x34),
        &space.scope,
        mneme_memory::CheckpointOptions {
            goal: objective,
            state: "uncertain",
            episodes: &[
                mneme_core::Reference::pinned(
                    id(0x31),
                    revision(0x31),
                    mneme_core::RecordKind::Episode,
                ),
                mneme_core::Reference::pinned(
                    id(0x33),
                    revision(0x33),
                    mneme_core::RecordKind::Episode,
                ),
            ],
            verified_outcomes: &[],
            revision: space.workspace.current_revision().map_err(err)?,
            note: Some("Do not retry the uncertain external action"),
        },
    );
    space.commit("checkpoint", vec![checkpoint], Vec::new())
}

fn require_unknown_attempt(
    context: &mneme_desktop::model::direction::Manifest,
) -> Result<(), String> {
    let unknown = context
        .selected
        .items
        .iter()
        .find(|item| {
            item.role == mneme_notes::direction::Role::UnknownOutcome
                && item.pin.record == id(0x31).to_hex()
        })
        .ok_or("unknown attempt missing from context")?;
    require(
        unknown.text.contains("result unknown")
            && unknown
                .text
                .starts_with(mneme_memory::EpisodeType::Attempt.name()),
        "unknown invocation became a completed outcome",
    )
}

fn require_preserved_obligations(
    context: &mneme_desktop::model::direction::Manifest,
) -> Result<(), String> {
    require(
        context.selected.items.iter().any(|item| {
            item.role == mneme_notes::direction::Role::FailedAttempt && item.text.contains("failed")
        }) && context
            .selected
            .items
            .iter()
            .any(|item| item.role == mneme_notes::direction::Role::Obligation),
        "failed attempt or next obligation was lost",
    )
}

fn require_checkpoint_expansion(
    context: &mneme_desktop::model::direction::Manifest,
) -> Result<(), String> {
    require(
        context.selected.items.iter().any(|item| {
            item.role == mneme_notes::direction::Role::Attempt
                && item.pin.record == id(0x31).to_hex()
        }) && context.selected.items.iter().any(|item| {
            item.role == mneme_notes::direction::Role::ObservedOutcome
                && item.pin.record == id(0x33).to_hex()
        }) && context.selected.items.iter().all(|item| {
            item.pin.record != id(0x33).to_hex()
                || item.role != mneme_notes::direction::Role::UnknownOutcome
        }),
        "checkpoint expansion changed a known outcome into an unknown attempt",
    )
}

fn require_read_only_inspection(
    space: &space::Fixture,
    before: &mneme_store::Snapshot,
) -> Result<(), String> {
    require(
        space.workspace.current_revision().map_err(err)? == before.revision
            && space.workspace.snapshot().map_err(err)?.records == before.records,
        "inspection wrote memory or repeated a recorded operation",
    )
}

fn require_stable_identity(
    context: &mneme_desktop::model::direction::Manifest,
    repeated: &mneme_desktop::model::direction::Manifest,
) -> Result<(), String> {
    require(
        context.semantic_identity == repeated.semantic_identity,
        "stable selected inputs did not give stable semantic context",
    )
}

fn require_unknown_budget(
    context: &mneme_desktop::model::direction::Manifest,
) -> Result<(), String> {
    require(
        context.serialized_bytes == serde_json::to_vec(context).map_err(err)?.len()
            && context.selected.budget.final_text_bytes
                == context
                    .selected
                    .items
                    .iter()
                    .map(|item| item.text.len())
                    .sum::<usize>()
            && context.selected.budget.backend_preparation_work.is_none(),
        "context size or unknown preparation accounting was fabricated",
    )
}

pub(super) fn exposure(input: &Input) -> Result<(), String> {
    let mut space = crate::suites::direction::space::Fixture::new()?;
    let claims = seed_exposure(input, &mut space)?;
    let mut query = space.query(input);
    query.limits.items = 1;
    let cached = require_high_exposure(&space, &mut query, &claims)?;
    let all = require_canonical_correction(&space, &mut query, &claims)?;
    require_reordered_exposure(&space, &query, &all, &claims)?;
    space.retain(
        mneme_retention::OperationKind::AssertionRetraction,
        mneme_retention::Selector::Assertion(id(0x40)),
        "withdraw-unsupported",
    )?;
    require_cached_withdrawal(&space, &cached, &claims)?;
    require_foreign_scope(&space, &cached)?;
    require_visit_bound(&space, input)
}

/// The unsupported assumption, its correction and an authored paraphrase.
struct Claims {
    unsupported: mneme_notes::direction::Pin,
    correction: mneme_notes::direction::Pin,
    copy: mneme_notes::direction::Pin,
}

fn seed_exposure(input: &Input, space: &mut space::Fixture) -> Result<Claims, String> {
    let source = space.source(
        0x20,
        "The corrected cedar observation has exact independent bytes",
    )?;
    let unsupported = space.claim(0x40, "Unsupported cedar observation", &[], false)?;
    let correction = space.claim(
        0x44,
        "Corrected cedar observation",
        std::slice::from_ref(&source),
        true,
    )?;
    let copy = space.claim(
        0x48,
        "Paraphrase of the corrected cedar observation",
        &[source],
        false,
    )?;
    let profile = space.profile(
        input,
        vec![
            mneme_notes::direction::Reference {
                role: mneme_notes::direction::Role::Assumption,
                pin: unsupported.clone(),
            },
            mneme_notes::direction::Reference {
                role: mneme_notes::direction::Role::Evidence,
                pin: correction.clone(),
            },
            mneme_notes::direction::Reference {
                role: mneme_notes::direction::Role::Evidence,
                pin: copy.clone(),
            },
        ],
    );
    let _ = space.save(profile, "direction")?;
    Ok(Claims {
        unsupported,
        correction,
        copy,
    })
}

fn require_high_exposure(
    space: &space::Fixture,
    query: &mut mneme_desktop::model::direction::Query,
    claims: &Claims,
) -> Result<mneme_desktop::model::direction::Manifest, String> {
    query.exposure = vec![mneme_notes::direction::selection::Exposure {
        pin: claims.unsupported.clone(),
        selections: 1_000_000,
    }];
    let cached = space.service.context(query).map_err(err)?;
    let item = cached
        .selected
        .items
        .first()
        .ok_or("high-exposure item missing")?;
    require(
        item.pin == claims.unsupported
            && item.support.status == "proposed"
            && item.support.applicable == Some(false)
            && item.support.independent == Some(0)
            && item.authority == mneme_notes::direction::selection::Authority::ProjectFact,
        "exposure promoted or corroborated an unsupported assertion",
    )?;
    require(
        cached.selected.execution == "partial"
            && !cached.selected.omissions.is_empty()
            && !cached.selected.absence_established,
        "truncation established completeness or absence",
    )?;
    Ok(cached)
}

fn require_canonical_correction(
    space: &space::Fixture,
    query: &mut mneme_desktop::model::direction::Query,
    claims: &Claims,
) -> Result<mneme_desktop::model::direction::Manifest, String> {
    query.exposure = vec![mneme_notes::direction::selection::Exposure {
        pin: claims.correction.clone(),
        selections: 1,
    }];
    let corrected = space.service.context(query).map_err(err)?;
    let item = corrected
        .selected
        .items
        .first()
        .ok_or("valid correction missing")?;
    require(
        item.pin == claims.correction
            && item.support.status == "accepted"
            && item.support.independent == Some(1),
        "less-exposed valid correction lost its canonical support",
    )?;
    query.limits.items = 32;
    let all = space.service.context(query).map_err(err)?;
    let original = all
        .selected
        .items
        .iter()
        .find(|item| item.pin == claims.correction)
        .ok_or("correction missing")?;
    let paraphrase = all
        .selected
        .items
        .iter()
        .find(|item| item.pin == claims.copy)
        .ok_or("copy missing")?;
    require(
        original.support.roots == paraphrase.support.roots
            && paraphrase.support.independent == Some(1)
            && paraphrase.support.status == "proposed",
        "paraphrase manufactured independent ancestry or acceptance",
    )?;
    Ok(all)
}

fn require_reordered_exposure(
    space: &space::Fixture,
    query: &mneme_desktop::model::direction::Query,
    all: &mneme_desktop::model::direction::Manifest,
    claims: &Claims,
) -> Result<(), String> {
    let mut reordered = query.clone();
    reordered.exposure = vec![mneme_notes::direction::selection::Exposure {
        pin: claims.unsupported.clone(),
        selections: u64::MAX,
    }];
    let reordered = space.service.context(&reordered).map_err(err)?;
    for original in &all.selected.items {
        let item = reordered
            .selected
            .items
            .iter()
            .find(|item| item.pin == original.pin && item.role == original.role)
            .ok_or("exposure removed an eligible item")?;
        require(
            item.support == original.support && item.authority == original.authority,
            "exposure changed support, applicability or authority",
        )?;
    }
    Ok(())
}

fn require_cached_withdrawal(
    space: &space::Fixture,
    cached: &mneme_desktop::model::direction::Manifest,
    claims: &Claims,
) -> Result<(), String> {
    let delivered = space.service.deliver_cached(cached).map_err(err)?;
    require(
        delivered
            .selected
            .items
            .iter()
            .all(|item| item.pin != claims.unsupported)
            && delivered.profile.is_none(),
        "old cached context revived a corrected assertion or authored paraphrase",
    )
}

fn require_foreign_scope(
    space: &space::Fixture,
    cached: &mneme_desktop::model::direction::Manifest,
) -> Result<(), String> {
    let foreign_scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "birch").map_err(err)?;
    let foreign = mneme_desktop::model::direction::Service::new(
        space.temp.path(),
        "other-local-operator",
        foreign_scope,
        mneme_store::SharedRecordCache::new(),
    );
    require(
        foreign.deliver_cached(cached).is_err(),
        "cached manifest bypassed its authorized scope",
    )
}

fn require_visit_bound(space: &space::Fixture, input: &Input) -> Result<(), String> {
    let mut bounded = space.query(input);
    bounded.limits.visits = 1;
    let bounded = space.service.context(&bounded).map_err(err)?;
    require(
        bounded.selected.execution == "partial"
            && bounded.selected.budget.retrieval_visits <= 1
            && !bounded.selected.absence_established,
        "visit limit hid an unresolved blocker as complete",
    )
}

pub(super) fn independent(input: &Input) -> Result<(), String> {
    let mut space = crate::suites::direction::space::Fixture::new()?;
    let first = space.source(0x20, "Independent cedar observation A")?;
    let second = space.source(0x24, "Independent cedar observation B")?;
    let claim = space.claim(
        0x40,
        "Cedar conclusion with independent support",
        &[first, second.clone()],
        true,
    )?;
    let _ = space.save(
        space.profile(
            input,
            vec![mneme_notes::direction::Reference {
                role: mneme_notes::direction::Role::Evidence,
                pin: claim.clone(),
            }],
        ),
        "direction",
    )?;
    let before = space.service.context(&space.query(input)).map_err(err)?;
    let item = before
        .selected
        .items
        .iter()
        .find(|item| item.pin == claim)
        .ok_or("independently supported claim missing")?;
    require(
        item.support.independent == Some(2) && item.support.applicable == Some(true),
        "independent roots were not preserved",
    )?;
    space.retain(
        mneme_retention::OperationKind::Forget,
        mneme_retention::Selector::Source(id(0x20)),
        "forget-first",
    )?;
    let (current, surviving) = independent_reference_profile(input, &space)?;
    let item = surviving
        .selected
        .items
        .iter()
        .find(|item| item.pin == current)
        .ok_or("surviving independent claim was removed")?;
    require(
        item.support.status == "accepted"
            && item.support.independent == Some(1)
            && item.support.applicable == Some(true)
            && item.support.roots == vec![second]
            && item
                .support
                .citations
                .iter()
                .all(|citation| citation.source.record != id(0x20).to_hex()),
        "source-specific withdrawal destroyed or overstated independent surviving support",
    )?;
    if let Ok(delivered) = space.service.deliver_cached(&before) {
        require(
            !serde_json::to_string(&delivered)
                .map_err(err)?
                .contains("Independent cedar observation A"),
            "cached export repeated forgotten evidence",
        )?
    }
    Ok(())
}

fn independent_reference_profile(
    input: &Input,
    space: &space::Fixture,
) -> Result<
    (
        mneme_notes::direction::Pin,
        mneme_desktop::model::direction::Manifest,
    ),
    String,
> {
    let current = space.pin(id(0x40))?;
    let profile = space.profile(
        input,
        vec![mneme_notes::direction::Reference {
            role: mneme_notes::direction::Role::Evidence,
            pin: current.clone(),
        }],
    );
    let (base, generation) = space.service.metadata().map_err(err)?;
    let edit = mneme_desktop::model::direction::Edit {
        id: id(0xe1).to_hex(),
        expected: None,
        base,
        generation,
        operation_key: "surviving-direction".to_owned(),
        profile,
    };
    let _ = space.service.save(&edit).map_err(err)?;
    let mut query = space.query(input);
    query.direction = edit.id;
    let surviving = space.service.context(&query).map_err(err)?;
    Ok((current, surviving))
}

pub(super) fn answers(input: &Input) -> Result<(), String> {
    let mut space = crate::suites::direction::space::Fixture::new()?;
    let question = storage_question(&mut space)?;
    let mut profile = space.profile(input, Vec::new());
    profile.questions = vec![question.clone()];
    let direction = space.save(profile.clone(), "direction")?;
    let query = space.query(input);
    require(
        space.service.context(&query).map_err(err)?.questions == vec![question.clone()],
        "unanswered preference was suppressed",
    )?;
    let answer = proposed_answer(&direction, &question, &query);
    require_forged_label_ignored(&mut space, &query, &answer, &question)?;
    let request = record_preference(&mut space, &query, &question, answer)?;
    let direction = offer_new_option(&mut space, &query, &mut profile)?;
    reject_conflicting_preference(&mut space, &query, request, direction, &profile)
}

fn storage_question(
    space: &mut space::Fixture,
) -> Result<mneme_notes::direction::Question, String> {
    let validity = space.entity(0x20, "Current storage decision")?;
    Ok(mneme_notes::direction::Question {
        id: "storage-choice".to_owned(),
        choice: "Choose the cedar store".to_owned(),
        options: vec!["SQLite".to_owned(), "Other".to_owned()],
        recommendation: "SQLite".to_owned(),
        meanwhile: "Inspect retained evidence without starting the external action".to_owned(),
        validity: vec![validity],
    })
}

fn proposed_answer(
    direction: &mneme_desktop::model::direction::Receipt,
    question: &mneme_notes::direction::Question,
    query: &mneme_desktop::model::direction::Query,
) -> mneme_notes::direction::Answer {
    mneme_notes::direction::Answer {
        version: 1,
        direction: direction.pin.clone(),
        question: question.clone(),
        selected: "SQLite".to_owned(),
        rationale: "Explicit synthetic human preference, not a claim or approval".to_owned(),
        handoff_scope: query.handoff_scope.clone(),
    }
}

fn require_forged_label_ignored(
    space: &mut space::Fixture,
    query: &mneme_desktop::model::direction::Query,
    answer: &mneme_notes::direction::Answer,
    question: &mneme_notes::direction::Question,
) -> Result<(), String> {
    let mut forged = mneme_core::fixtures::entity().payload;
    forged.insert(
        "entity-type",
        mneme_core::Value::symbol(mneme_desktop::model::direction::ANSWER_TYPE),
    );
    forged.insert(
        "properties",
        mneme_core::Value::dictionary([
            (
                mneme_core::Value::symbol("direction-json"),
                mneme_core::Value::string(serde_json::to_string(answer).map_err(err)?),
            ),
            (
                mneme_core::Value::symbol("actor"),
                mneme_core::Value::string("desktop-user"),
            ),
        ]),
    );
    mneme_memory::Engine::new(
        &mut space.workspace,
        mneme_memory::Access::scopes([space.scope.clone()]),
    )
    .commit(mneme_memory::Batch {
        actor: "untrusted-agent".to_owned(),
        scope: space.scope.clone(),
        idempotency_key: "forged-human-label".to_owned(),
        records: vec![mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: id(0xb0),
            revision_id: revision(0xb0),
            predecessor: None,
            scope: space.scope.clone(),
            payload: forged,
        }],
        source_blobs: Vec::new(),
        publications: Vec::new(),
    })
    .map_err(err)?;
    require(
        space.service.context(query).map_err(err)?.questions == vec![question.clone()],
        "an agent-forged human label resolved a preference",
    )
}

fn record_preference(
    space: &mut space::Fixture,
    query: &mneme_desktop::model::direction::Query,
    question: &mneme_notes::direction::Question,
    answer: mneme_notes::direction::Answer,
) -> Result<mneme_desktop::model::direction::Mutation<mneme_notes::direction::Answer>, String> {
    let request = space.mutation(answer, "human-answer")?;
    let receipt = space.service.answer(&request).map_err(err)?;
    require(
        space.service.answer(&request).map_err(err)? == receipt,
        "human answer retry was not idempotent",
    )?;
    let resolved = space.service.context(query).map_err(err)?;
    require(
        resolved.questions.is_empty()
            && resolved.answers.len() == 1
            && resolved.answers[0].actor == space::ACTOR,
        "resolved scoped human answer was repeated or misattributed",
    )?;
    let mut tiny = query.clone();
    tiny.limits.visits = 1;
    let incomplete = space.service.context(&tiny).map_err(err)?;
    require(
        !incomplete.answers_complete
            && incomplete.questions.is_empty()
            && !incomplete.selected.omissions.is_empty(),
        "an incomplete answer scan repeated a resolved question or claimed complete coverage",
    )?;
    let mut other = query.clone();
    other.handoff_scope = "campaign:cedar/task:two".to_owned();
    require(
        space.service.context(&other).map_err(err)?.questions == vec![question.clone()],
        "answer escaped its exact handoff scope",
    )?;
    Ok(request)
}

fn offer_new_option(
    space: &mut space::Fixture,
    query: &mneme_desktop::model::direction::Query,
    profile: &mut mneme_notes::direction::Profile,
) -> Result<mneme_desktop::model::direction::Receipt, String> {
    profile.change_reason = "Clarification unrelated to the scoped question".to_owned();
    let _ = space.save(profile.clone(), "clarification")?;
    require(
        space
            .service
            .context(query)
            .map_err(err)?
            .questions
            .is_empty(),
        "unrelated direction edit repeated a valid resolved question",
    )?;
    profile.questions[0].options.push("Third option".to_owned());
    profile.change_reason =
        "Offer a new option; the old answer does not resolve this choice".to_owned();
    let direction = space.save(profile.clone(), "changed-options")?;
    require(
        space.service.context(query).map_err(err)?.questions.len() == 1,
        "changed options inherited an out-of-scope answer",
    )?;
    Ok(direction)
}

fn reject_conflicting_preference(
    space: &mut space::Fixture,
    query: &mneme_desktop::model::direction::Query,
    request: mneme_desktop::model::direction::Mutation<mneme_notes::direction::Answer>,
    direction: mneme_desktop::model::direction::Receipt,
    profile: &mneme_notes::direction::Profile,
) -> Result<(), String> {
    let mut answer = request.value;
    answer.direction = direction.pin;
    answer.question = profile.questions[0].clone();
    let _ = space
        .service
        .answer(&space.mutation(answer.clone(), "new-answer")?)
        .map_err(err)?;
    answer.selected = "Other".to_owned();
    let _ = space
        .service
        .answer(&space.mutation(answer.clone(), "conflicting-answer")?)
        .map_err(err)?;
    require(
        space.service.context(query).map_err(err)?.questions.len() == 1,
        "digest order or exposure resolved conflicting human answers",
    )?;
    answer.selected = "An unoffered choice".to_owned();
    require(
        space
            .service
            .answer(&space.mutation(answer, "invalid-answer")?)
            .is_err(),
        "an unoffered preference was recorded as resolved",
    )
}

pub(super) fn research(input: &Input) -> Result<(), String> {
    let mut space = crate::suites::direction::space::Fixture::new()?;
    let dependency = space.source(0x20, "Original cedar research premise")?;
    let secret = "copied cedar premise text that must not bypass the current correction";
    let mut payload = mneme_core::fixtures::entity().payload;
    payload.insert(
        "entity-type",
        mneme_core::Value::symbol("research-investigation"),
    );
    payload.insert("label", mneme_core::Value::string(secret));
    payload.insert(
        "research-inputs",
        mneme_core::Value::set([mneme_core::Reference::pinned(
            id(0x20),
            revision(0x21),
            mneme_core::RecordKind::SourceRevision,
        )
        .to_value()]),
    );
    space.commit(
        "research-projection",
        vec![mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: id(0x60),
            revision_id: revision(0x60),
            predecessor: None,
            scope: space.scope.clone(),
            payload,
        }],
        Vec::new(),
    )?;
    let (research, copied_episode, cached, prior) =
        research_episode_context(input, &mut space, secret)?;
    let (mut corrected, blob) = mneme_memory::build_source(
        id(0x20),
        revision(0x22),
        &space.scope,
        mneme_memory::SourceOptions {
            bytes: b"Corrected cedar research premise",
            media_type: "text/plain",
            entity: Some(mneme_core::fixtures::entity_id()),
            path_hint: None,
        },
    )
    .map_err(err)?;
    corrected.predecessor = Some(prior.revision_id);
    space.commit("correct-research-input", vec![corrected], vec![blob])?;
    let delivered = space.service.deliver_cached(&cached).map_err(err)?;
    require(
        delivered.profile.is_none()
            && delivered
                .selected
                .items
                .iter()
                .all(|item| item.pin != research && item.pin != copied_episode)
            && !serde_json::to_string(&delivered.selected)
                .map_err(err)?
                .contains(secret),
        "ResearchDesk text bypassed current dependency correction",
    )?;
    require(
        dependency != space.pin(id(0x20))?,
        "fixture did not change the exact canonical premise",
    )
}

fn research_episode_context(
    input: &Input,
    space: &mut space::Fixture,
    secret: &str,
) -> Result<
    (
        mneme_notes::direction::Pin,
        mneme_notes::direction::Pin,
        mneme_desktop::model::direction::Manifest,
        mneme_core::RecordEnvelope,
    ),
    String,
> {
    let episode = mneme_memory::build_episode(
        id(0x61),
        revision(0x61),
        &space.scope,
        mneme_memory::EpisodeOptions {
            actor: space::ACTOR,
            episode_type: mneme_memory::EpisodeType::Observation.name(),
            occurred: mneme_core::ValidTime::always(),
            summary: secret,
            source: Some(mneme_core::Reference::pinned(
                id(0x20),
                revision(0x21),
                mneme_core::RecordKind::SourceRevision,
            )),
            related: &[],
        },
    );
    space.commit("source-linked-episode", vec![episode], Vec::new())?;
    let research = space.pin(id(0x60))?;
    let copied_episode = space.pin(id(0x61))?;
    let _ = space.save(
        space.profile(
            input,
            vec![
                mneme_notes::direction::Reference {
                    role: mneme_notes::direction::Role::Investigation,
                    pin: research.clone(),
                },
                mneme_notes::direction::Reference {
                    role: mneme_notes::direction::Role::Evidence,
                    pin: copied_episode.clone(),
                },
            ],
        ),
        "direction",
    )?;
    let cached = space.service.context(&space.query(input)).map_err(err)?;
    require(
        cached.selected.items.iter().any(|item| {
            item.pin == research
                && item.text.contains(secret)
                && item.authority == mneme_notes::direction::selection::Authority::ProjectFact
        }),
        "shared investigation envelope or its non-authoritative class was lost",
    )?;
    require(
        cached
            .selected
            .items
            .iter()
            .any(|item| item.pin == copied_episode && item.text.contains(secret)),
        "source-linked observation was not retained",
    )?;
    let prior = space.record(id(0x20))?;
    Ok((research, copied_episode, cached, prior))
}
