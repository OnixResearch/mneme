//! Acceptance suite for signed record exchange between independent workspaces.
//!
//! The cases write signed bundles into one shared temporary folder, authenticate
//! them against each receiver's own trust policy, and pass records through the
//! production memory and retention engines.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ConvergenceExpectation {
    orders: Vec<String>,
    claims: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ForgetExpectation {
    source_availability: String,
    assertion_lifecycle: String,
    expected_claim: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RefusalExpectation {
    result: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DecisionExpectation {
    lifecycle: String,
    decision_kind: String,
    decision_outcome: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NoteExpectation {
    path: String,
    content: String,
    claim: String,
}

fn scope() -> Result<mneme_core::ScopeId, String> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "exchange")
        .map_err(|error| error.to_owned())
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn full_span(bytes: &[u8]) -> Result<mneme_core::SourceSpan, String> {
    let end = bytes
        .len()
        .checked_sub(1)
        .ok_or_else(|| "exchange evidence source is empty".to_owned())?;
    let end = u64::try_from(end).map_err(|error| error.to_string())?;
    mneme_core::SourceSpan::new(0, end).map_err(|error| error.to_string())
}

fn workspace_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::FixedClock::new(
            mneme_core::Timestamp::from_nanos(1_000),
        )),
        Box::new(mneme_store::NoFaults),
    )
}

fn create_workspace(root: &std::path::Path) -> Result<mneme_store::Workspace, String> {
    mneme_store::Workspace::create(root, workspace_config()).map_err(|error| error.to_string())
}

fn add_entity(
    workspace: &mut mneme_store::Workspace,
    seed: u8,
    scope: &mneme_core::ScopeId,
) -> Result<(), String> {
    let entity_id = rid(seed);
    let fixture_entity = mneme_core::fixtures::entity();
    let mut entity_payload = fixture_entity.payload;
    entity_payload.insert(
        mneme_core::Symbol::from("label"),
        mneme_core::Value::string(format!("device entity {seed}")),
    );
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: format!("device-{seed}"),
            scope: scope.clone(),
            idempotency_key: format!("entity-{seed}"),
            records: vec![mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Entity,
                record_id: entity_id,
                revision_id: rev(seed.wrapping_add(1)),
                predecessor: None,
                scope: scope.clone(),
                payload: entity_payload,
            }],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn source_draft(
    seed: u8,
    scope: &mneme_core::ScopeId,
    value: &str,
) -> Result<(mneme_store::RecordDraft, mneme_store::SourceBlobDraft), String> {
    let entity_id = rid(seed);
    let source_id = rid(seed.wrapping_add(2));
    let source_revision = rev(seed.wrapping_add(3));
    let source_bytes = format!("This device records {value}.").into_bytes();
    mneme_memory::build_source(
        source_id,
        source_revision,
        scope,
        mneme_memory::SourceOptions {
            bytes: &source_bytes,
            media_type: "text/plain",
            entity: Some(entity_id),
            path_hint: None,
        },
    )
    .map_err(|error| error.to_string())
}

fn claim_drafts(
    seed: u8,
    scope: &mneme_core::ScopeId,
    source_id: mneme_core::RecordId,
    source_revision: mneme_core::RevisionId,
    value: &str,
) -> Result<(mneme_store::RecordDraft, mneme_store::RecordDraft), String> {
    let entity_id = rid(seed);
    let assertion_id = rid(seed.wrapping_add(4));
    let evidence_id = rid(seed.wrapping_add(5));
    let source_bytes = format!("This device records {value}.");
    let evidence = mneme_memory::build_evidence(
        evidence_id,
        rev(seed.wrapping_add(6)),
        scope,
        mneme_memory::EvidenceOptions {
            assertion: assertion_id,
            source: source_id,
            source_revision,
            span: Some(full_span(source_bytes.as_bytes())?),
            anchor: None,
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_memory::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let assertion = mneme_memory::build_proposed_assertion(
        assertion_id,
        rev(seed.wrapping_add(7)),
        scope,
        mneme_memory::ProposedAssertionOptions {
            subject: entity_id,
            predicate: "device-claim",
            value: mneme_core::Value::string(value),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_memory::Origin::AuthoredStatement,
            asserted_by: "device-owner",
            valid_time: mneme_core::ValidTime::since(mneme_core::Timestamp::from_nanos(10)),
            evidence: &[mneme_core::Reference::local(
                evidence_id,
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    Ok((evidence, assertion))
}

fn add_claim(
    workspace: &mut mneme_store::Workspace,
    seed: u8,
    value: &str,
) -> Result<(mneme_core::RecordId, mneme_core::RecordId), String> {
    let scope = scope()?;
    add_entity(workspace, seed, &scope)?;
    let source_id = rid(seed.wrapping_add(2));
    let source_revision = rev(seed.wrapping_add(3));
    let assertion_id = rid(seed.wrapping_add(4));
    let (source, source_blob) = source_draft(seed, &scope, value)?;
    let (evidence, assertion) = claim_drafts(seed, &scope, source_id, source_revision, value)?;
    mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator)
        .commit(mneme_memory::Batch {
            actor: format!("device-{seed}"),
            scope,
            idempotency_key: format!("claim-{seed}"),
            records: vec![source, evidence, assertion],
            source_blobs: vec![source_blob],
            publications: Vec::new(),
        })
        .map_err(|error| error.to_string())?;
    Ok((source_id, assertion_id))
}

fn add_note(
    workspace: &mut mneme_store::Workspace,
    path: &str,
    content: &str,
) -> Result<mneme_doc::DocumentRevision, String> {
    let request = mneme_doc::ImportRequest {
        actor: "note-owner".to_owned(),
        scope: scope()?,
        base_revision: workspace
            .current_revision()
            .map_err(|error| error.to_string())?,
        idempotency_key: format!("create-{path}"),
        document_id: None,
        path: path.to_owned(),
        title: Some("Exchange note".to_owned()),
        policy: mneme_doc::DocumentPolicy {
            allowed_roots: vec![String::new()],
            max_depth: 8,
            max_inputs: 64,
            max_total_source_bytes: 4 * 1024 * 1024,
            max_expanded_bytes: 8 * 1024 * 1024,
            max_time_ms: 1_000,
        },
        render_config: mneme_doc::RenderConfig {
            version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
            include_entity_metadata: true,
            max_output_bytes: 8 * 1024 * 1024,
            max_time_ms: 1_000,
        },
    };
    mneme_doc::Documents::new(workspace)
        .save_source(request, content.as_bytes())
        .map_err(|error| error.to_string())
}

fn add_note_claim(
    workspace: &mut mneme_store::Workspace,
    seed: u8,
    source: mneme_doc::SourcePin,
    content: &str,
    value: &str,
) -> Result<(mneme_core::RecordId, mneme_core::RecordId), String> {
    let scope = scope()?;
    add_entity(workspace, seed, &scope)?;
    let entity_id = rid(seed);
    let assertion_id = rid(seed.wrapping_add(2));
    let evidence_id = rid(seed.wrapping_add(3));
    let evidence = mneme_memory::build_evidence(
        evidence_id,
        rev(seed.wrapping_add(4)),
        &scope,
        mneme_memory::EvidenceOptions {
            assertion: assertion_id,
            source: source.source,
            source_revision: source.revision,
            span: Some(full_span(content.as_bytes())?),
            anchor: None,
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_memory::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let assertion = mneme_memory::build_proposed_assertion(
        assertion_id,
        rev(seed.wrapping_add(5)),
        &scope,
        mneme_memory::ProposedAssertionOptions {
            subject: entity_id,
            predicate: "note-claim",
            value: mneme_core::Value::string(value),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_memory::Origin::AuthoredStatement,
            asserted_by: "note-owner",
            valid_time: mneme_core::ValidTime::since(mneme_core::Timestamp::from_nanos(10)),
            evidence: &[mneme_core::Reference::local(
                evidence_id,
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator)
        .commit(mneme_memory::Batch {
            actor: "note-owner".to_owned(),
            scope,
            idempotency_key: format!("note-claim-{seed}"),
            records: vec![evidence, assertion],
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })
        .map_err(|error| error.to_string())?;
    Ok((assertion_id, evidence_id))
}

fn export_bundle(
    workspace: &mneme_store::Workspace,
    shared: &std::path::Path,
    issuer: &str,
    secret: &[u8; 32],
) -> Result<std::path::PathBuf, String> {
    let document = mneme_memory::exchange::export_workspace(
        workspace,
        issuer,
        secret,
        &std::collections::BTreeSet::from([scope()?]),
    )
    .map_err(|error| error.to_string())?
    .bundle;
    let directory = shared.join(issuer);
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let digest = mneme_core::ContentDigest::of_source_bytes(document.as_bytes()).to_hex();
    let path = directory.join(format!("{digest}.json"));
    std::fs::write(&path, document).map_err(|error| error.to_string())?;
    Ok(path)
}

fn authenticated(
    path: &std::path::Path,
    issuer: &str,
    secret: &[u8; 32],
) -> Result<mneme_memory::exchange::AuthenticatedBundle, String> {
    let policy = mneme_memory::exchange::Policy::new([mneme_memory::exchange::Peer {
        issuer: issuer.to_owned(),
        public_key: mneme_memory::exchange::public_key(secret),
        scopes: std::collections::BTreeSet::from([scope()?]),
    }])
    .map_err(|error| error.to_string())?;
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    mneme_memory::exchange::authenticate_json(&bytes, &policy).map_err(|error| error.to_string())
}

fn import_bundle(
    workspace: &mut mneme_store::Workspace,
    path: &std::path::Path,
    issuer: &str,
    secret: &[u8; 32],
) -> Result<(), String> {
    let bundle = authenticated(path, issuer, secret)?;
    for barrier in bundle.barriers() {
        mneme_retention::Engine::new(workspace)
            .apply_exchange_barrier(issuer, barrier)
            .map_err(|error| error.to_string())?;
    }
    mneme_memory::exchange::import_records(workspace, bundle, "exchange-evaluation")
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn retention_policy() -> mneme_retention::Policy {
    mneme_retention::Policy {
        version: mneme_retention::POLICY_VERSION.to_owned(),
        retain_assertion_after_prune: true,
        block_content_replay: true,
        retain_withdrawn_evidence_metadata: true,
    }
}

fn claim_values(workspace: &mut mneme_store::Workspace) -> Result<Vec<String>, String> {
    let view = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator)
        .view()
        .map_err(|error| error.to_string())?;
    let assertions = view.assertions().map_err(|error| error.to_string())?;
    let mut values = Vec::with_capacity(assertions.len());
    for assertion in assertions {
        if assertion.predicate == "device-claim" {
            let Some(value) = assertion.value.as_string() else {
                return Err("a device claim has a non-string value".to_owned());
            };
            values.push(value.to_owned());
        }
    }
    values.sort();
    Ok(values)
}

fn convergence_order(order: &str, expected: &[String]) -> Result<(), String> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let shared = temp.path().join("shared");
    let mut a = create_workspace(&temp.path().join("a"))?;
    let mut b = create_workspace(&temp.path().join("b"))?;
    add_claim(&mut a, 0x10, "cedar")?;
    add_claim(&mut b, 0x20, "birch")?;
    let secret_a = [0x31; 32];
    let secret_b = [0x42; 32];
    let bundle_a = export_bundle(&a, &shared, "device-a", &secret_a)?;
    let bundle_b = export_bundle(&b, &shared, "device-b", &secret_b)?;
    match order {
        "a-then-b" => {
            import_bundle(&mut b, &bundle_a, "device-a", &secret_a)?;
            import_bundle(&mut a, &bundle_b, "device-b", &secret_b)?;
        }
        "b-then-a" => {
            import_bundle(&mut a, &bundle_b, "device-b", &secret_b)?;
            import_bundle(&mut b, &bundle_a, "device-a", &secret_a)?;
        }
        other => return Err(format!("fixture declares unknown exchange order {other}")),
    }
    let claims_a = claim_values(&mut a)?;
    let claims_b = claim_values(&mut b)?;
    if claims_a != expected || claims_b != expected || claims_a != claims_b {
        return Err(format!(
            "exchange order {order} ended with device A {claims_a:?}, device B {claims_b:?}, expected {expected:?}"
        ));
    }
    Ok(())
}

fn convergence_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: ConvergenceExpectation = super::ui::decode(case)?;
    if expected.orders != ["a-then-b", "b-then-a"] {
        return Err(format!(
            "fixture has unexpected import orders {:?}",
            expected.orders
        ));
    }
    for order in &expected.orders {
        convergence_order(order, &expected.claims)?;
    }
    Ok(())
}

fn forget_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: ForgetExpectation = super::ui::decode(case)?;
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let shared = temp.path().join("shared");
    let mut a = create_workspace(&temp.path().join("a"))?;
    let mut b = create_workspace(&temp.path().join("b"))?;
    let (source, assertion) = add_claim(&mut a, 0x30, &expected.expected_claim)?;
    let secret_a = [0x53; 32];
    let original = export_bundle(&a, &shared, "device-a", &secret_a)?;
    import_bundle(&mut b, &original, "device-a", &secret_a)?;
    let request = mneme_retention::Request {
        actor: "device-a-owner".to_owned(),
        scope: scope()?,
        base_revision: a.current_revision().map_err(|error| error.to_string())?,
        idempotency_key: "forget-exchanged-source".to_owned(),
        operation: mneme_retention::OperationKind::Forget,
        selector: mneme_retention::Selector::Source(source),
        effective: None,
        policy: retention_policy(),
    };
    mneme_retention::Engine::new(&mut a)
        .execute(request)
        .map_err(|error| error.to_string())?;
    let forgotten = export_bundle(&a, &shared, "device-a", &secret_a)?;
    let original_bundle = authenticated(&original, "device-a", &secret_a)?;
    let forgotten_bundle = authenticated(&forgotten, "device-a", &secret_a)?;
    for bundle in [&original_bundle, &forgotten_bundle] {
        for barrier in bundle.barriers() {
            mneme_retention::Engine::new(&mut b)
                .apply_exchange_barrier("device-a", barrier)
                .map_err(|error| error.to_string())?;
        }
    }
    mneme_memory::exchange::import_records(&mut b, original_bundle, "exchange-evaluation")
        .map_err(|error| error.to_string())?;
    mneme_memory::exchange::import_records(&mut b, forgotten_bundle, "exchange-evaluation")
        .map_err(|error| error.to_string())?;
    // Replaying the old signed bundle after the deletion barrier must not restore it.
    import_bundle(&mut b, &original, "device-a", &secret_a)?;
    assert_forgotten_records(&mut b, source, assertion, &expected)
}

fn assert_forgotten_records(
    workspace: &mut mneme_store::Workspace,
    source: mneme_core::RecordId,
    assertion: mneme_core::RecordId,
    expected: &ForgetExpectation,
) -> Result<(), String> {
    let view = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator)
        .view()
        .map_err(|error| error.to_string())?;
    let availability = match view.source_status(source) {
        Ok(status) => status.availability().name().to_owned(),
        Err(mneme_memory::EvidenceError::Missing { record }) if record == source => {
            "missing".to_owned()
        }
        Err(error) => return Err(error.to_string()),
    };
    if availability != expected.source_availability {
        return Err(format!(
            "forgotten source status is {availability}, expected {}",
            expected.source_availability
        ));
    }
    let lifecycle = match view.assertion(assertion) {
        Ok(assertion) => assertion.lifecycle.symbol().to_owned(),
        Err(mneme_memory::EvidenceError::Missing { record }) if record == assertion => {
            "missing".to_owned()
        }
        Err(error) => return Err(error.to_string()),
    };
    if lifecycle != expected.assertion_lifecycle {
        return Err(format!("forgotten claim state is {lifecycle}"));
    }
    let claims = view
        .assertions()
        .map_err(|error| error.to_string())?
        .into_iter()
        .filter(|claim| claim.predicate == "device-claim")
        .collect::<Vec<_>>();
    if claims.iter().any(|claim| {
        claim.value.as_string() == Some(expected.expected_claim.as_str())
            && claim.lifecycle != mneme_core::Lifecycle::Retracted
    }) {
        return Err("the forgotten claim was restored by a replayed bundle".to_owned());
    }
    Ok(())
}

fn untrusted_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: RefusalExpectation = super::ui::decode(case)?;
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut workspace = create_workspace(&temp.path().join("a"))?;
    add_claim(&mut workspace, 0x50, "private")?;
    let path = export_bundle(
        &workspace,
        &temp.path().join("shared"),
        "unknown-device",
        &[0x64; 32],
    )?;
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let policy = mneme_memory::exchange::Policy::new(std::iter::empty())
        .map_err(|error| error.to_string())?;
    let result = mneme_memory::exchange::authenticate_json(&bytes, &policy);
    let observed = match result {
        Err(mneme_memory::exchange::Error::UntrustedIssuer) => "untrusted",
        Err(_) => "other-refusal",
        Ok(_) => "accepted",
    };
    if observed != expected.result {
        return Err(format!(
            "untrusted signer was {observed}, expected {}",
            expected.result
        ));
    }
    Ok(())
}

fn decision_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: DecisionExpectation = super::ui::decode(case)?;
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let shared = temp.path().join("shared");
    let mut a = create_workspace(&temp.path().join("a"))?;
    let mut b = create_workspace(&temp.path().join("b"))?;
    let (_, assertion) = add_claim(&mut a, 0x60, "retract-me")?;
    let request = mneme_retention::Request {
        actor: "device-a-owner".to_owned(),
        scope: scope()?,
        base_revision: a.current_revision().map_err(|error| error.to_string())?,
        idempotency_key: "retract-before-exchange".to_owned(),
        operation: mneme_retention::OperationKind::AssertionRetraction,
        selector: mneme_retention::Selector::Assertion(assertion),
        effective: None,
        policy: retention_policy(),
    };
    mneme_retention::Engine::new(&mut a)
        .execute(request)
        .map_err(|error| error.to_string())?;
    let secret = [0x75; 32];
    let bundle = export_bundle(&a, &shared, "device-a", &secret)?;
    import_bundle(&mut b, &bundle, "device-a", &secret)?;
    let view = mneme_memory::Engine::new(&mut b, mneme_memory::Access::Operator)
        .view()
        .map_err(|error| error.to_string())?;
    let imported = view
        .assertion(assertion)
        .map_err(|error| error.to_string())?;
    let decisions = view
        .decisions_for(assertion)
        .map_err(|error| error.to_string())?;
    let Some(decision) = decisions.first() else {
        return Err("the retraction decision was not exchanged".to_owned());
    };
    if imported.lifecycle.symbol() != expected.lifecycle
        || decision.decision_kind.name() != expected.decision_kind
        || decision.outcome != expected.decision_outcome
        || decisions.len() != 1
    {
        return Err(format!(
            "imported lifecycle {:?}, decisions {:?}, expected pending {} and {} / {}",
            imported.lifecycle,
            decisions,
            expected.decision_kind,
            expected.decision_outcome,
            expected.lifecycle
        ));
    }
    Ok(())
}

fn note_identity_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: NoteExpectation = super::ui::decode(case)?;
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let shared = temp.path().join("shared");
    let mut a = create_workspace(&temp.path().join("a"))?;
    let mut b = create_workspace(&temp.path().join("b"))?;
    let note_a = add_note(&mut a, &expected.path, &expected.content)?;
    let note_b = add_note(&mut b, &expected.path, &expected.content)?;
    if note_a.document_id == note_b.document_id || note_a.source.source == note_b.source.source {
        return Err("independent workspaces unexpectedly share note record identities".to_owned());
    }
    let (assertion, evidence) = add_note_claim(
        &mut a,
        0x70,
        note_a.source,
        &expected.content,
        &expected.claim,
    )?;
    let secret = [0x86; 32];
    let bundle = export_bundle(&a, &shared, "device-a", &secret)?;
    import_bundle(&mut b, &bundle, "device-a", &secret)?;
    let view = mneme_memory::Engine::new(&mut b, mneme_memory::Access::Operator)
        .view()
        .map_err(|error| error.to_string())?;
    let imported_evidence = view.evidence(evidence).map_err(|error| error.to_string())?;
    match imported_evidence.source_reference {
        mneme_core::Reference::Pinned {
            target, revision, ..
        } if target == note_b.source.source && revision == note_b.source.revision => {}
        other => {
            return Err(format!(
                "note evidence resolved to {other:?}, not the local source identity"
            ));
        }
    }
    let imported_claim = view
        .assertion(assertion)
        .map_err(|error| error.to_string())?;
    if imported_claim.lifecycle != mneme_core::Lifecycle::Proposed
        || imported_claim.origin != mneme_memory::Origin::Import
        || imported_claim.value.as_string() != Some(expected.claim.as_str())
    {
        return Err("note-referencing claim did not remain a reviewable import".to_owned());
    }
    Ok(())
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "workspaces-converge-in-either-import-order" => convergence_case(case),
        "forgotten-source-stays-removed-after-replay" => forget_case(case),
        "untrusted-device-bundle-is-refused" => untrusted_case(case),
        "retraction-decision-travels-without-auto-applying" => decision_case(case),
        "note-evidence-resolves-by-path-and-content" => note_identity_case(case),
        other => Err(format!("unknown record exchange acceptance case {other}")),
    }
}

/// Exchange records through signed bundles and the production admission paths.
pub fn run(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/exchange", "record-exchange", run_case)
}
