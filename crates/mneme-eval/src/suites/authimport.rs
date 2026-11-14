//! Behavioral acceptance for bounded authenticated assertion imports.
//!
//! Each case constructs a deterministic synthetic Ed25519 bundle and drives
//! the production authentication, admission, memory-commit, and retention APIs.
//! Synthetic signing keys and claims are evaluation-only fixtures, not trust
//! roots or credentials for a real workspace.

use ed25519_dalek::Signer as _;

/// One fixture-declared scenario and its production behavior.
struct ScenarioRunner {
    id: &'static str,
    expect: &'static str,
    run: fn(&std::path::Path, &crate::cases::Case) -> Result<(), String>,
}

const SCENARIOS: &[ScenarioRunner] = &[
    ScenarioRunner {
        id: "trusted-import-remains-proposed-and-idempotent",
        expect: "trusted-import-remains-proposed-and-idempotent",
        run: trusted_transaction_is_proposed_and_idempotent,
    },
    ScenarioRunner {
        id: "invalid-signature-and-policy-no-mutation",
        expect: "invalid-signature-and-policy-no-mutation",
        run: invalid_authentication_and_admission_do_not_mutate,
    },
    ScenarioRunner {
        id: "forget-and-stale-policy-replay-refused",
        expect: "forget-and-stale-policy-replay-refused",
        run: forget_and_stale_policy_block_replay,
    },
];

const SYNTHETIC_KEY_ONE: [u8; 32] = [0x41; 32];
const SYNTHETIC_KEY_TWO: [u8; 32] = [0x42; 32];
const SYNTHETIC_ATTACKER_KEY: [u8; 32] = [0x43; 32];
const ACTOR: &str = "authenticated-import-evaluation";

/// Fixture-authored signed inputs and expected application behavior.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Scenario {
    issuer: String,
    external_record: String,
    external_revision: String,
    foreign_subject: String,
    audience: String,
    scope_local: String,
    source: String,
    predicate: String,
    claim: String,
    not_before_unix_seconds: i64,
    expires_at_unix_seconds: i64,
    trusted_now_unix_seconds: i64,
    expected_lifecycle: Option<String>,
    expected_records_after_first: Option<usize>,
    expected_exact_replay: Option<String>,
    expected_records_after_replay: Option<usize>,
    expected_source_exact: Option<bool>,
    expected_evidence_count: Option<usize>,
    expected_equivocation_conflict: Option<String>,
    expected_resign_outcome: Option<String>,
    expected_auth_error: Option<String>,
    expected_signature_controls: Option<Vec<String>>,
    expected_admission_controls: Option<std::collections::BTreeMap<String, String>>,
    expected_revision_unchanged: Option<bool>,
    expected_records_after_forget: Option<usize>,
    expected_stale_policy_commit: Option<String>,
    expected_forget_barrier_commit: Option<String>,
    expected_post_forget_admission: Option<String>,
}

fn scenario(case: &crate::cases::Case) -> Result<Scenario, String> {
    let value = case
        .value
        .as_ref()
        .ok_or_else(|| format!("fixture case {} is missing its scenario", case.id))?;
    serde_json::from_value(value.clone())
        .map_err(|error| format!("fixture case {} has an invalid scenario: {error}", case.id))
}

fn need<T>(value: Option<T>, name: &str, case: &crate::cases::Case) -> Result<T, String> {
    value.ok_or_else(|| format!("fixture case {} is missing {name}", case.id))
}

fn scope(input: &Scenario) -> Result<mneme_core::ScopeId, String> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, &input.scope_local)
        .map_err(|error| error.to_owned())
}

fn other_scope(input: &Scenario) -> Result<mneme_core::ScopeId, String> {
    let local = if input.scope_local == "cedar" {
        "birch"
    } else {
        "cedar"
    };
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, local)
        .map_err(|error| error.to_owned())
}

struct Harness {
    temp: tempfile::TempDir,
    workspace: mneme_store::Workspace,
}

impl Harness {
    fn new(input: &Scenario) -> Result<Self, String> {
        let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
        let workspace = mneme_store::Workspace::create(
            temp.path(),
            mneme_store::WorkspaceConfig {
                clock: Box::new(mneme_store::FixedClock::new(
                    mneme_core::Timestamp::from_nanos(1_000),
                )),
                faults: Box::new(mneme_store::NoFaults),
            },
        )
        .map_err(|error| error.to_string())?;
        let mut harness = Harness { temp, workspace };
        let target_scope = scope(input)?;
        let base = harness
            .workspace
            .current_revision()
            .map_err(|error| error.to_string())?;
        harness
            .workspace
            .commit(mneme_store::CommitCommand {
                base,
                actor: ACTOR.to_owned(),
                scope: target_scope,
                idempotency_key: "authenticated-import-evaluation-entity".to_owned(),
                records: vec![mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: mneme_core::fixtures::entity_id(),
                    revision_id: mneme_core::RevisionId::from_bytes([0x51; 16]),
                    predecessor: None,
                    scope: scope(input)?,
                    payload: mneme_core::fixtures::entity().payload,
                }],
                source_blobs: Vec::new(),
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .map_err(|error| error.to_string())?;
        Ok(harness)
    }
}

#[derive(Clone)]
struct WorkspaceMark {
    revision: mneme_core::WorkspaceRevisionId,
    record_count: usize,
}

fn mark(workspace: &mneme_store::Workspace) -> Result<WorkspaceMark, String> {
    Ok(WorkspaceMark {
        revision: workspace
            .current_revision()
            .map_err(|error| error.to_string())?,
        record_count: workspace
            .snapshot()
            .map_err(|error| error.to_string())?
            .records
            .len(),
    })
}

fn assert_unchanged(
    workspace: &mneme_store::Workspace,
    before: &WorkspaceMark,
    context: &str,
) -> Result<(), String> {
    let after = mark(workspace)?;
    if after.revision != before.revision || after.record_count != before.record_count {
        return Err(format!(
            "{context} changed the workspace ({} records before, {} after)",
            before.record_count, after.record_count
        ));
    }
    Ok(())
}

fn key(seed: [u8; 32]) -> ed25519_dalek::SigningKey {
    ed25519_dalek::SigningKey::from_bytes(&seed)
}

fn policy(
    input: &Scenario,
    signing_key: &ed25519_dalek::SigningKey,
    key_state: mneme_memory::KeyState,
    generation: u64,
) -> Result<mneme_memory::ImportPolicy, String> {
    let mut allowed_audiences = std::collections::BTreeSet::new();
    allowed_audiences.insert(input.audience.clone());
    let mut allowed_scopes = std::collections::BTreeSet::new();
    allowed_scopes.insert(scope(input)?);
    let mut subject_mappings = std::collections::BTreeMap::new();
    subject_mappings.insert(
        input.foreign_subject.clone(),
        mneme_core::fixtures::entity_id(),
    );
    mneme_memory::ImportPolicy::new(mneme_memory::ImportPolicyConfig {
        issuer: input.issuer.clone(),
        key_epoch: 1,
        public_key: signing_key.verifying_key().to_bytes(),
        key_state,
        generation,
        allowed_audiences,
        allowed_scopes,
        subject_mappings,
    })
    .map_err(|error| error.to_string())
}

fn signed_bundle(
    input: &Scenario,
    import_policy: &mneme_memory::ImportPolicy,
    signing_key: &ed25519_dalek::SigningKey,
    claim: &str,
) -> Result<mneme_memory::Bundle, String> {
    let source_len = u64::try_from(input.source.len())
        .map_err(|_| "synthetic source length is not representable".to_owned())?;
    let span_end = source_len
        .checked_sub(1)
        .ok_or_else(|| "synthetic source must not be empty".to_owned())?;
    let mut bundle = mneme_memory::Bundle {
        issuer: input.issuer.clone(),
        key_id: import_policy.key_id().to_owned(),
        key_epoch: 1,
        external_record: input.external_record.clone(),
        external_revision: input.external_revision.clone(),
        audience: input.audience.clone(),
        scope: scope(input)?,
        sequence: 1,
        predecessor: None,
        not_before_unix_seconds: input.not_before_unix_seconds,
        expires_at_unix_seconds: input.expires_at_unix_seconds,
        source_bytes: input.source.as_bytes().to_vec(),
        assertion: mneme_memory::ExternalAssertion {
            subject: input.foreign_subject.clone(),
            predicate: input.predicate.clone(),
            value: mneme_core::Value::string(claim),
            stance: mneme_memory::Stance::Affirm,
            valid_time: mneme_core::ValidTime::always(),
            source_span: mneme_core::SourceSpan::new(0, span_end)
                .map_err(|error| error.to_owned())?,
            relation: mneme_memory::SupportRelation::Supports,
        },
        signature: [0; 64],
    };
    bundle.signature = signing_key
        .sign(
            &bundle
                .canonical_signing_bytes()
                .map_err(|error| error.to_string())?,
        )
        .to_bytes();
    Ok(bundle)
}

fn document(bundle: &mneme_memory::Bundle) -> Result<Vec<u8>, String> {
    bundle
        .to_json_document()
        .map(String::into_bytes)
        .map_err(|error| error.to_string())
}

fn authenticate(
    bundle: &mneme_memory::Bundle,
    import_policy: &mneme_memory::ImportPolicy,
) -> Result<mneme_memory::AuthenticatedBundle, String> {
    mneme_memory::authenticate_json(&document(bundle)?, import_policy)
        .map_err(|error| error.to_string())
}

fn auth_code(error: &mneme_memory::AuthenticationError) -> &'static str {
    match error {
        mneme_memory::AuthenticationError::InvalidSignature => "invalid-signature",
        mneme_memory::AuthenticationError::InputTooLarge => "input-too-large",
        mneme_memory::AuthenticationError::SourceTooLarge => "source-too-large",
        mneme_memory::AuthenticationError::AssertionTooLarge => "assertion-too-large",
        mneme_memory::AuthenticationError::InvalidUtf8 => "invalid-utf8",
        mneme_memory::AuthenticationError::MalformedDocument => "malformed-document",
        mneme_memory::AuthenticationError::UnsupportedProfile => "unsupported-profile",
        mneme_memory::AuthenticationError::SourceDigestMismatch => "source-digest-mismatch",
        mneme_memory::AuthenticationError::AssertionDigestMismatch => "assertion-digest-mismatch",
        mneme_memory::AuthenticationError::EvidenceDigestMismatch => "evidence-digest-mismatch",
    }
}

fn admission_code(error: &mneme_memory::AdmissionError) -> &'static str {
    match error {
        mneme_memory::AdmissionError::StalePolicy => "stale-policy",
        mneme_memory::AdmissionError::IssuerMismatch => "issuer-mismatch",
        mneme_memory::AdmissionError::KeyMismatch => "key-mismatch",
        mneme_memory::AdmissionError::KeyEpochMismatch => "key-epoch-mismatch",
        mneme_memory::AdmissionError::Revoked => "revoked",
        mneme_memory::AdmissionError::AudienceMismatch => "audience-mismatch",
        mneme_memory::AdmissionError::ScopeMismatch => "scope-mismatch",
        mneme_memory::AdmissionError::NotYetValid => "not-yet-valid",
        mneme_memory::AdmissionError::Expired => "expired",
        mneme_memory::AdmissionError::UnsupportedRevisionChain => "unsupported-revision-chain",
        mneme_memory::AdmissionError::SubjectUnmapped => "subject-unmapped",
        mneme_memory::AdmissionError::InvalidActor => "invalid-actor",
        mneme_memory::AdmissionError::WorkspaceChanged => "workspace-changed",
        mneme_memory::AdmissionError::EligibilityGenerationChanged => {
            "eligibility-generation-changed"
        }
        mneme_memory::AdmissionError::IdentityConflict => "identity-conflict",
        mneme_memory::AdmissionError::Suppressed => "suppressed",
        mneme_memory::AdmissionError::InvalidSource => "invalid-source",
        mneme_memory::AdmissionError::Workspace(_) => "workspace-error",
    }
}

fn commit_code(error: &mneme_memory::ImportCommitError) -> &'static str {
    match error {
        mneme_memory::ImportCommitError::Admission(admission) => admission_code(admission),
        mneme_memory::ImportCommitError::UnauthorizedScope => "unauthorized-scope",
        mneme_memory::ImportCommitError::EligibilityGenerationChanged => {
            "eligibility-generation-changed"
        }
        mneme_memory::ImportCommitError::StaleBase => "stale-base",
        mneme_memory::ImportCommitError::IdentityConflict => "identity-conflict",
        mneme_memory::ImportCommitError::SourceUnavailable => "source-unavailable",
        mneme_memory::ImportCommitError::Workspace(_) => "workspace-error",
        mneme_memory::ImportCommitError::Memory(_) => "memory-error",
    }
}

fn request<'a>(
    input: &'a Scenario,
    target_scope: &'a mneme_core::ScopeId,
    audience: &'a str,
) -> mneme_memory::ImportRequest<'a> {
    mneme_memory::ImportRequest {
        audience,
        scope: target_scope,
        actor: ACTOR,
        trusted_now_unix_seconds: input.trusted_now_unix_seconds,
    }
}

fn plan(
    workspace: &mneme_store::Workspace,
    bundle: &mneme_memory::Bundle,
    import_policy: &mneme_memory::ImportPolicy,
    input: &Scenario,
) -> Result<mneme_memory::ImportPlan, String> {
    let authenticated = authenticate(bundle, import_policy)?;
    let target_scope = scope(input)?;
    mneme_memory::plan_import(
        workspace,
        authenticated,
        import_policy,
        request(input, &target_scope, &input.audience),
    )
    .map_err(|error| error.to_string())
}

fn outcome_name(outcome: &mneme_memory::ImportCommitOutcome) -> &'static str {
    match outcome {
        mneme_memory::ImportCommitOutcome::Committed(_) => "committed",
        mneme_memory::ImportCommitOutcome::AlreadyImported => "already-imported",
    }
}

fn record_count(workspace: &mneme_store::Workspace) -> Result<usize, String> {
    workspace
        .snapshot()
        .map(|snapshot| snapshot.records.len())
        .map_err(|error| error.to_string())
}

struct AuthenticatedFixture<'a> {
    input: &'a Scenario,
    case: &'a crate::cases::Case,
    bundle: &'a mneme_memory::Bundle,
    policy: &'a mneme_memory::ImportPolicy,
}

fn commit_first(
    harness: &mut Harness,
    fixture: &AuthenticatedFixture<'_>,
) -> Result<mneme_memory::LocalMapping, String> {
    let import_plan = plan(
        &harness.workspace,
        fixture.bundle,
        fixture.policy,
        fixture.input,
    )?;
    let mapping = import_plan.mapping();
    let outcome = mneme_memory::commit_import(
        &mut harness.workspace,
        import_plan,
        fixture.policy,
        fixture.input.trusted_now_unix_seconds,
        mneme_memory::Access::Operator,
    )
    .map_err(|error| error.to_string())?;
    if outcome_name(&outcome) != "committed" {
        return Err(
            "first authenticated import did not create its ordinary memory commit".to_owned(),
        );
    }
    Ok(mapping)
}

fn validate_initial_assertion(
    harness: &mut Harness,
    fixture: &AuthenticatedFixture<'_>,
    mapping: mneme_memory::LocalMapping,
) -> Result<(), String> {
    let view = mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator)
        .view()
        .map_err(|error| error.to_string())?;
    let assertion = view
        .assertion(mapping.assertion)
        .map_err(|error| error.to_string())?;
    let expected_lifecycle = need(
        fixture.input.expected_lifecycle.clone(),
        "expectedLifecycle",
        fixture.case,
    )?;
    let lifecycle = match assertion.lifecycle {
        mneme_core::Lifecycle::Proposed => "proposed",
        mneme_core::Lifecycle::Accepted => "accepted",
        mneme_core::Lifecycle::Disputed => "disputed",
        mneme_core::Lifecycle::Superseded => "superseded",
        mneme_core::Lifecycle::Retracted => "retracted",
    };
    if lifecycle != expected_lifecycle {
        return Err(format!(
            "fixture expects lifecycle {expected_lifecycle}, import produced {lifecycle}"
        ));
    }
    if assertion.value != mneme_core::Value::string(fixture.input.claim.clone()) {
        return Err("import changed the fixture-authored assertion value".to_owned());
    }
    let evidence = view
        .evidence_for(mapping.assertion)
        .map_err(|error| error.to_string())?;
    let expected_evidence = need(
        fixture.input.expected_evidence_count,
        "expectedEvidenceCount",
        fixture.case,
    )?;
    if evidence.len() != expected_evidence {
        return Err(format!(
            "fixture expects {expected_evidence} evidence records, import produced {}",
            evidence.len()
        ));
    }
    if evidence.len() != 1
        || evidence[0].source != mapping.source
        || evidence[0].span != Some(fixture.bundle.assertion.source_span)
        || evidence[0]
            .record
            .payload
            .get("import-authentication")
            .is_none()
    {
        return Err(
            "import did not retain one source-linked authenticated evidence record".to_owned(),
        );
    }
    Ok(())
}

fn validate_initial_source_and_count(
    harness: &Harness,
    fixture: &AuthenticatedFixture<'_>,
    records_before: usize,
) -> Result<(), String> {
    let is_expected_exact = need(
        fixture.input.expected_source_exact,
        "expectedSourceExact",
        fixture.case,
    )?;
    let source_digest = mneme_core::ContentDigest::of_source_bytes(fixture.input.source.as_bytes());
    let retained_source = mneme_store::payload::read(harness.temp.path(), source_digest)
        .map_err(|error| error.to_string())?;
    if (retained_source == fixture.input.source.as_bytes()) != is_expected_exact {
        return Err("fixture expectation for exact source-byte retention was not met".to_owned());
    }
    let expected_after_first = need(
        fixture.input.expected_records_after_first,
        "expectedRecordsAfterFirst",
        fixture.case,
    )?;
    if record_count(&harness.workspace)? != expected_after_first
        || expected_after_first != records_before.saturating_add(3)
    {
        return Err(format!(
            "import must add exactly source, evidence, and proposed assertion records; expected {expected_after_first} total"
        ));
    }
    Ok(())
}

fn verify_exact_replay(
    harness: &mut Harness,
    fixture: &AuthenticatedFixture<'_>,
    mapping: mneme_memory::LocalMapping,
) -> Result<(), String> {
    let before_replay = mark(&harness.workspace)?;
    let replay_plan = plan(
        &harness.workspace,
        fixture.bundle,
        fixture.policy,
        fixture.input,
    )?;
    if replay_plan.mapping() != mapping {
        return Err("exact replay changed the deterministic foreign-to-local mapping".to_owned());
    }
    let replay_outcome = mneme_memory::commit_import(
        &mut harness.workspace,
        replay_plan,
        fixture.policy,
        fixture.input.trusted_now_unix_seconds,
        mneme_memory::Access::Operator,
    )
    .map_err(|error| error.to_string())?;
    let expected_replay = need(
        fixture.input.expected_exact_replay.clone(),
        "expectedExactReplay",
        fixture.case,
    )?;
    if outcome_name(&replay_outcome) != expected_replay {
        return Err(format!(
            "fixture expects replay outcome {expected_replay}, production returned {}",
            outcome_name(&replay_outcome)
        ));
    }
    let expected_after_replay = need(
        fixture.input.expected_records_after_replay,
        "expectedRecordsAfterReplay",
        fixture.case,
    )?;
    if record_count(&harness.workspace)? != expected_after_replay {
        return Err("exact replay added records instead of remaining idempotent".to_owned());
    }
    assert_unchanged(&harness.workspace, &before_replay, "exact import replay")
}

fn verify_equivocation(
    harness: &Harness,
    fixture: &AuthenticatedFixture<'_>,
    signing_key: &ed25519_dalek::SigningKey,
) -> Result<(), String> {
    let mut equivocation = fixture.bundle.clone();
    equivocation.assertion.value =
        mneme_core::Value::string(format!("{} (equivocated)", fixture.input.claim));
    equivocation.signature = signing_key
        .sign(
            &equivocation
                .canonical_signing_bytes()
                .map_err(|error| error.to_string())?,
        )
        .to_bytes();
    let expected = need(
        fixture.input.expected_equivocation_conflict.clone(),
        "expectedEquivocationConflict",
        fixture.case,
    )?;
    let target_scope = scope(fixture.input)?;
    match mneme_memory::authenticate_json(&document(&equivocation)?, fixture.policy) {
        Ok(authenticated) => match mneme_memory::plan_import(
            &harness.workspace,
            authenticated,
            fixture.policy,
            request(fixture.input, &target_scope, &fixture.input.audience),
        ) {
            Err(error) if admission_code(&error) == expected => Ok(()),
            Err(error) => Err(format!(
                "fixture expects same-revision equivocation {expected}, got {error}"
            )),
            Ok(_) => Err("same-revision equivocation was admitted".to_owned()),
        },
        Err(error) => Err(format!(
            "validly re-signed same-revision equivocation failed authentication: {error}"
        )),
    }
}

fn verify_resigning(
    harness: &mut Harness,
    fixture: &AuthenticatedFixture<'_>,
    mapping: mneme_memory::LocalMapping,
) -> Result<(), String> {
    let re_signer = key(SYNTHETIC_KEY_TWO);
    let re_sign_policy = policy(fixture.input, &re_signer, mneme_memory::KeyState::Active, 2)?;
    let re_signed = signed_bundle(
        fixture.input,
        &re_sign_policy,
        &re_signer,
        &fixture.input.claim,
    )?;
    let target_scope = scope(fixture.input)?;
    let expected = need(
        fixture.input.expected_resign_outcome.clone(),
        "expectedResignOutcome",
        fixture.case,
    )?;
    let authenticated = mneme_memory::authenticate_json(&document(&re_signed)?, &re_sign_policy)
        .map_err(|error| format!("second trusted key failed to sign the test bundle: {error}"))?;
    let resign_plan = mneme_memory::plan_import(
        &harness.workspace,
        authenticated,
        &re_sign_policy,
        request(fixture.input, &target_scope, &fixture.input.audience),
    )
    .map_err(|error| format!("valid re-signing was not admitted for replay: {error}"))?;
    if resign_plan.mapping() != mapping {
        return Err("valid re-signing changed the deterministic local mapping".to_owned());
    }
    // The capability spec requires an idempotent import result for an eligible
    // re-sign, not refusal to construct a plan. Commit proves it adds no support.
    let resign_outcome = mneme_memory::commit_import(
        &mut harness.workspace,
        resign_plan,
        &re_sign_policy,
        fixture.input.trusted_now_unix_seconds,
        mneme_memory::Access::Operator,
    )
    .map_err(|error| error.to_string())?;
    if outcome_name(&resign_outcome) != expected {
        return Err(format!(
            "fixture expects re-signing outcome {expected}, production returned {}",
            outcome_name(&resign_outcome)
        ));
    }
    Ok(())
}

fn trusted_transaction_is_proposed_and_idempotent(
    _root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let input = scenario(case)?;
    let signing_key = key(SYNTHETIC_KEY_ONE);
    let import_policy = policy(&input, &signing_key, mneme_memory::KeyState::Active, 1)?;
    let bundle = signed_bundle(&input, &import_policy, &signing_key, &input.claim)?;
    let mut harness = Harness::new(&input)?;
    let fixture = AuthenticatedFixture {
        input: &input,
        case,
        bundle: &bundle,
        policy: &import_policy,
    };
    let records_before = record_count(&harness.workspace)?;
    let mapping = commit_first(&mut harness, &fixture)?;
    validate_initial_assertion(&mut harness, &fixture, mapping)?;
    validate_initial_source_and_count(&harness, &fixture, records_before)?;
    verify_exact_replay(&mut harness, &fixture, mapping)?;
    let before_conflicts = mark(&harness.workspace)?;
    verify_equivocation(&harness, &fixture, &signing_key)?;
    verify_resigning(&mut harness, &fixture, mapping)?;
    assert_unchanged(
        &harness.workspace,
        &before_conflicts,
        "conflicting or re-signed import",
    )
}

fn expect_auth_failure(
    case: &crate::cases::Case,
    bundle: &mneme_memory::Bundle,
    import_policy: &mneme_memory::ImportPolicy,
    expected: &str,
    control: &str,
) -> Result<(), String> {
    let document = document(bundle)?;
    match mneme_memory::authenticate_json(&document, import_policy) {
        Err(error) if auth_code(&error) == expected => Ok(()),
        Err(error) => Err(format!(
            "fixture case {} expects {control} to fail with {expected}, got {error}",
            case.id
        )),
        Ok(_) => Err(format!(
            "fixture case {} requires {control} to be rejected before admission",
            case.id
        )),
    }
}

/// One host-selected admission control expected to refuse before commit.
struct AdmissionControl<'a> {
    target_scope: &'a mneme_core::ScopeId,
    audience: &'a str,
    expected: &'a str,
    control: &'a str,
}

struct AuthenticationAdmission<'a> {
    case: &'a crate::cases::Case,
    input: &'a Scenario,
    bundle: &'a mneme_memory::Bundle,
    policy: &'a mneme_memory::ImportPolicy,
    workspace: &'a mneme_store::Workspace,
    baseline: &'a WorkspaceMark,
}

fn expect_admission_failure(
    test: &AuthenticationAdmission<'_>,
    admission: AdmissionControl<'_>,
) -> Result<(), String> {
    let AdmissionControl {
        target_scope,
        audience,
        expected,
        control,
    } = admission;
    let authenticated = authenticate(test.bundle, test.policy)?;
    match mneme_memory::plan_import(
        test.workspace,
        authenticated,
        test.policy,
        request(test.input, target_scope, audience),
    ) {
        Err(error) if admission_code(&error) == expected => Ok(()),
        Err(error) => Err(format!(
            "fixture case {} expects {control} to fail with {expected}, got {error}",
            test.case.id
        )),
        Ok(_) => Err(format!(
            "fixture case {} requires {control} to be refused before commit",
            test.case.id
        )),
    }
}

fn expect_auth_failure_without_mutation(
    test: &AuthenticationAdmission<'_>,
    bundle: &mneme_memory::Bundle,
    expected: &str,
    control: &str,
    context: &str,
) -> Result<(), String> {
    expect_auth_failure(test.case, bundle, test.policy, expected, control)?;
    assert_unchanged(test.workspace, test.baseline, context)
}

fn verify_tampered_bundle_controls(
    test: &AuthenticationAdmission<'_>,
    expected_error: &str,
) -> Result<(), String> {
    let mut altered_source = test.bundle.clone();
    let first_byte = altered_source
        .source_bytes
        .first_mut()
        .ok_or_else(|| "synthetic source must not be empty".to_owned())?;
    *first_byte ^= 1;
    expect_auth_failure_without_mutation(
        test,
        &altered_source,
        expected_error,
        "altered source bytes",
        "altered source refusal",
    )?;

    let mut altered_audience = test.bundle.clone();
    altered_audience.audience.push_str("-tampered");
    expect_auth_failure_without_mutation(
        test,
        &altered_audience,
        expected_error,
        "altered audience",
        "altered audience refusal",
    )?;

    let mut altered_scope = test.bundle.clone();
    altered_scope.scope = other_scope(test.input)?;
    expect_auth_failure_without_mutation(
        test,
        &altered_scope,
        expected_error,
        "altered scope",
        "altered scope refusal",
    )?;

    let mut altered_revision = test.bundle.clone();
    altered_revision.external_revision.push_str("-tampered");
    expect_auth_failure_without_mutation(
        test,
        &altered_revision,
        expected_error,
        "altered external revision",
        "altered revision refusal",
    )?;

    Ok(())
}

fn verify_spoofed_signature_control(
    test: &AuthenticationAdmission<'_>,
    expected_error: &str,
) -> Result<(), String> {
    let attacker = key(SYNTHETIC_ATTACKER_KEY);
    let mut spoofed_key = test.bundle.clone();
    spoofed_key.signature = attacker
        .sign(
            &spoofed_key
                .canonical_signing_bytes()
                .map_err(|error| error.to_string())?,
        )
        .to_bytes();
    expect_auth_failure_without_mutation(
        test,
        &spoofed_key,
        expected_error,
        "spoofed key",
        "spoofed-key refusal",
    )
}

fn verify_authentication_controls(
    test: &AuthenticationAdmission<'_>,
    expected_error: &str,
    expected_controls: &[String],
) -> Result<(), String> {
    verify_tampered_bundle_controls(test, expected_error)?;
    verify_spoofed_signature_control(test, expected_error)?;
    let signature_controls = [
        "altered-source-bytes",
        "altered-audience",
        "altered-scope",
        "altered-external-revision",
        "spoofed-key",
    ];
    if !expected_controls
        .iter()
        .map(String::as_str)
        .eq(signature_controls)
    {
        return Err(format!(
            "fixture case {} does not declare the exact executable signature controls",
            test.case.id
        ));
    }
    Ok(())
}

fn verify_scope_and_audience_controls(
    test: &AuthenticationAdmission<'_>,
    expected_controls: &std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    if expected_controls.len() != 3 {
        return Err("fixture declares unexpected authenticated-import policy controls".to_owned());
    }
    let allowed_scope = scope(test.input)?;
    let disallowed_scope = other_scope(test.input)?;
    let expected_audience = expected_controls
        .get("wrong-audience")
        .ok_or_else(|| "fixture is missing wrong-audience outcome".to_owned())?;
    expect_admission_failure(
        test,
        AdmissionControl {
            target_scope: &allowed_scope,
            audience: "untrusted-workspace-audience",
            expected: expected_audience,
            control: "wrong host-selected audience",
        },
    )?;
    assert_unchanged(test.workspace, test.baseline, "audience-policy refusal")?;

    let expected_scope = expected_controls
        .get("wrong-scope")
        .ok_or_else(|| "fixture is missing wrong-scope outcome".to_owned())?;
    expect_admission_failure(
        test,
        AdmissionControl {
            target_scope: &disallowed_scope,
            audience: &test.input.audience,
            expected: expected_scope,
            control: "wrong host-selected scope",
        },
    )?;
    assert_unchanged(test.workspace, test.baseline, "scope-policy refusal")
}

fn verify_revoked_key_control(
    test: &AuthenticationAdmission<'_>,
    signing_key: &ed25519_dalek::SigningKey,
    expected_controls: &std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    let expected = expected_controls
        .get("revoked-key")
        .ok_or_else(|| "fixture is missing revoked-key outcome".to_owned())?;
    let revoked_policy = policy(test.input, signing_key, mneme_memory::KeyState::Revoked, 1)?;
    let revoked_authenticated = authenticate(test.bundle, &revoked_policy)?;
    let target_scope = scope(test.input)?;
    match mneme_memory::plan_import(
        test.workspace,
        revoked_authenticated,
        &revoked_policy,
        request(test.input, &target_scope, &test.input.audience),
    ) {
        Err(error) if admission_code(&error) == expected => {}
        Err(error) => {
            return Err(format!(
                "fixture expects revoked-key refusal {expected}, got {error}"
            ));
        }
        Ok(_) => return Err("revoked key admitted a signed bundle".to_owned()),
    }
    assert_unchanged(test.workspace, test.baseline, "revoked-key refusal")
}

fn invalid_authentication_and_admission_do_not_mutate(
    _root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let input = scenario(case)?;
    let signing_key = key(SYNTHETIC_KEY_ONE);
    let import_policy = policy(&input, &signing_key, mneme_memory::KeyState::Active, 1)?;
    let bundle = signed_bundle(&input, &import_policy, &signing_key, &input.claim)?;
    let harness = Harness::new(&input)?;
    let baseline = mark(&harness.workspace)?;
    let expected_auth_error = need(input.expected_auth_error.clone(), "expectedAuthError", case)?;
    let expected_signature_controls = need(
        input.expected_signature_controls.clone(),
        "expectedSignatureControls",
        case,
    )?;
    let expected_admission_controls = need(
        input.expected_admission_controls.clone(),
        "expectedAdmissionControls",
        case,
    )?;
    let admission = AuthenticationAdmission {
        case,
        input: &input,
        bundle: &bundle,
        policy: &import_policy,
        workspace: &harness.workspace,
        baseline: &baseline,
    };
    verify_authentication_controls(
        &admission,
        &expected_auth_error,
        &expected_signature_controls,
    )?;
    verify_scope_and_audience_controls(&admission, &expected_admission_controls)?;
    verify_revoked_key_control(&admission, &signing_key, &expected_admission_controls)?;

    let is_expected_unchanged = need(
        input.expected_revision_unchanged,
        "expectedRevisionUnchanged",
        case,
    )?;
    let after = mark(&harness.workspace)?;
    if (after.revision == baseline.revision && after.record_count == baseline.record_count)
        != is_expected_unchanged
    {
        return Err("fixture expectation for refusal immutability was not met".to_owned());
    }
    Ok(())
}

fn retention_forget(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    source: mneme_core::RecordId,
) -> Result<(), String> {
    let request = mneme_retention::Request {
        actor: ACTOR.to_owned(),
        scope: scope.clone(),
        base_revision: workspace
            .current_revision()
            .map_err(|error| error.to_string())?,
        idempotency_key: "authenticated-import-evaluation-forget".to_owned(),
        operation: mneme_retention::OperationKind::Forget,
        selector: mneme_retention::Selector::Source(source),
        effective: None,
        policy: mneme_retention::Policy {
            version: mneme_retention::POLICY_VERSION.to_owned(),
            retain_assertion_after_prune: true,
            block_content_replay: true,
            retain_withdrawn_evidence_metadata: true,
        },
    };
    mneme_retention::Engine::new(workspace)
        .execute(request)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

struct ForgetReplayFixture<'a> {
    case: &'a crate::cases::Case,
    input: &'a Scenario,
    bundle: &'a mneme_memory::Bundle,
    import_policy: &'a mneme_memory::ImportPolicy,
    signing_key: &'a ed25519_dalek::SigningKey,
}

struct StaleImportPlans {
    policy: mneme_memory::ImportPlan,
    barrier: mneme_memory::ImportPlan,
}

fn validate_stale_plan_refusals(
    harness: &mut Harness,
    fixture: &ForgetReplayFixture<'_>,
    plans: StaleImportPlans,
    after_forget: &WorkspaceMark,
) -> Result<(), String> {
    let updated_policy = policy(
        fixture.input,
        fixture.signing_key,
        mneme_memory::KeyState::Active,
        2,
    )?;
    let stale_policy_error = mneme_memory::commit_import(
        &mut harness.workspace,
        plans.policy,
        &updated_policy,
        fixture.input.trusted_now_unix_seconds,
        mneme_memory::Access::Operator,
    );
    let expected_stale_policy = need(
        fixture.input.expected_stale_policy_commit.clone(),
        "expectedStalePolicyCommit",
        fixture.case,
    )?;
    match stale_policy_error {
        Err(error) if commit_code(&error) == expected_stale_policy => {}
        Err(error) => {
            return Err(format!(
                "fixture expects stale policy refusal {expected_stale_policy}, got {error}"
            ));
        }
        Ok(_) => return Err("a stale issuer-policy plan committed after forget".to_owned()),
    }
    assert_unchanged(&harness.workspace, after_forget, "stale policy refusal")?;

    let barrier_error = mneme_memory::commit_import(
        &mut harness.workspace,
        plans.barrier,
        fixture.import_policy,
        fixture.input.trusted_now_unix_seconds,
        mneme_memory::Access::Operator,
    );
    let expected_barrier = need(
        fixture.input.expected_forget_barrier_commit.clone(),
        "expectedForgetBarrierCommit",
        fixture.case,
    )?;
    match barrier_error {
        Err(error) if commit_code(&error) == expected_barrier => {}
        Err(error) => {
            return Err(format!(
                "fixture expects retention barrier refusal {expected_barrier}, got {error}"
            ));
        }
        Ok(_) => {
            return Err("a pre-forget import plan crossed the current forget barrier".to_owned());
        }
    }
    assert_unchanged(&harness.workspace, after_forget, "forget barrier refusal")
}

fn validate_post_forget_replay(
    harness: &Harness,
    fixture: &ForgetReplayFixture<'_>,
    after_forget: &WorkspaceMark,
) -> Result<(), String> {
    let expected = need(
        fixture.input.expected_post_forget_admission.clone(),
        "expectedPostForgetAdmission",
        fixture.case,
    )?;
    let authenticated = authenticate(fixture.bundle, fixture.import_policy)?;
    let target_scope = scope(fixture.input)?;
    let replay = match mneme_memory::plan_import(
        &harness.workspace,
        authenticated,
        fixture.import_policy,
        request(fixture.input, &target_scope, &fixture.input.audience),
    ) {
        Err(error) if admission_code(&error) == expected => None,
        Err(error) => {
            return Err(format!(
                "fixture expects post-forget replay refusal {expected}, got {error}"
            ));
        }
        Ok(plan) => Some(plan),
    };
    if replay.is_some() {
        return Err("post-forget replay produced a new import plan".to_owned());
    }
    assert_unchanged(
        &harness.workspace,
        after_forget,
        "post-forget replay refusal",
    )
}

fn forget_and_stale_policy_block_replay(
    _root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let input = scenario(case)?;
    let signing_key = key(SYNTHETIC_KEY_ONE);
    let import_policy = policy(&input, &signing_key, mneme_memory::KeyState::Active, 1)?;
    let bundle = signed_bundle(&input, &import_policy, &signing_key, &input.claim)?;
    let mut harness = Harness::new(&input)?;
    let initial = plan(&harness.workspace, &bundle, &import_policy, &input)?;
    let mapping = initial.mapping();
    mneme_memory::commit_import(
        &mut harness.workspace,
        initial,
        &import_policy,
        input.trusted_now_unix_seconds,
        mneme_memory::Access::Operator,
    )
    .map_err(|error| error.to_string())?;

    let stale_plans = StaleImportPlans {
        policy: plan(&harness.workspace, &bundle, &import_policy, &input)?,
        barrier: plan(&harness.workspace, &bundle, &import_policy, &input)?,
    };
    let target_scope = scope(&input)?;
    retention_forget(&mut harness.workspace, &target_scope, mapping.source)?;
    let after_forget = mark(&harness.workspace)?;
    let expected_after_forget = need(
        input.expected_records_after_forget,
        "expectedRecordsAfterForget",
        case,
    )?;
    // Forget is erasure, not source-content pruning: the imported source,
    // evidence, and assertion are withdrawn; only the fixture entity remains.
    if after_forget.record_count != expected_after_forget {
        return Err(format!(
            "fixture expects {expected_after_forget} records after forget, production has {}",
            after_forget.record_count
        ));
    }

    let fixture = ForgetReplayFixture {
        case,
        input: &input,
        bundle: &bundle,
        import_policy: &import_policy,
        signing_key: &signing_key,
    };
    validate_stale_plan_refusals(&mut harness, &fixture, stale_plans, &after_forget)?;
    validate_post_forget_replay(&harness, &fixture, &after_forget)?;

    let view = mneme_memory::Engine::new(&mut harness.workspace, mneme_memory::Access::Operator)
        .view()
        .map_err(|error| error.to_string())?;
    if view.record(mapping.assertion).is_ok() {
        return Err("forgotten imported assertion became visible again".to_owned());
    }
    Ok(())
}

fn load_and_run(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for fixture in fixtures {
        crate::suites::typedrecords::reject_unknown_case_keys(&fixture.path).map_err(
            |message| crate::HarnessError::Fixture {
                path: fixture.path.clone(),
                message,
            },
        )?;
        let cases = crate::suites::load_cases(&fixture.path, &fixture.entry.suite)?;
        outcomes.reserve(cases.len() + SCENARIOS.len());
        for case in cases {
            let Some(runner) = SCENARIOS.iter().find(|runner| runner.id == case.id) else {
                outcomes.push(crate::summary::CaseOutcome::failed(
                    &case.id,
                    format!("no scenario is declared for case id {:?}", case.id),
                ));
                continue;
            };
            if case.expect != runner.expect {
                outcomes.push(crate::summary::CaseOutcome::failed(
                    &case.id,
                    format!(
                        "fixture declares expectation {:?} but this case implements {:?}",
                        case.expect, runner.expect
                    ),
                ));
                continue;
            }
            seen.insert(runner.id);
            outcomes.push(crate::suites::finish(&case, (runner.run)(root, &case)));
        }
    }
    outcomes.reserve(SCENARIOS.len());
    for runner in SCENARIOS {
        if !seen.contains(runner.id) {
            outcomes.push(crate::summary::CaseOutcome::failed(
                runner.id,
                "no fixture case implements this declared scenario".to_owned(),
            ));
        }
    }
    Ok(crate::summary::SuiteOutcome::from_cases(
        "authenticated-import/transactions",
        "authenticated-import",
        outcomes,
    ))
}

/// Authentication, replay, conflict, and forget-barrier acceptance suite.
pub fn execute(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(root, fixtures)
}
