//! Behavioral suites for the durable workspace capability.
//!
//! Each case builds a real temporary workspace and exercises the production
//! coordinator: commits, snapshots, idempotent retries, injected faults,
//! recovery, publication divergence, and eligibility barriers. A case failure
//! reports the concrete store error; nothing is simulated in place of the store.
// Octet structural exception: domain-qualified names and macro-only imports are intentional
// The suite constructs its evaluation scope from a compile-time constant. A
// failure here is a harness defect that every workspace case would expose.
#![allow(no_unwrap)] // test/fixture code fails by panic, not a production path
#![allow(clippy::expect_used)]
use mneme_store::FaultInjector;
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PublicationSpec {
    path: String,
    text: Option<String>,
    bytes_file: Option<String>,
    expected_previous_text: Option<String>,
    expected_previous_hex: Option<String>,
}
fn config(faults: Box<dyn FaultInjector>) -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig {
        clock: Box::new(mneme_store::FixedClock::new(
            mneme_core::Timestamp::from_nanos(1_000),
        )),
        faults,
    }
}
fn fresh(
    faults: Box<dyn FaultInjector>,
) -> Result<(tempfile::TempDir, mneme_store::Workspace), String> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let workspace =
        mneme_store::Workspace::create(temp.path(), config(faults)).map_err(store_text)?;
    Ok((temp, workspace))
}
fn reopen(root: &std::path::Path) -> Result<mneme_store::Workspace, String> {
    mneme_store::Workspace::open(root, config(Box::new(mneme_store::NoFaults))).map_err(store_text)
}
fn drafts(
    root: &std::path::Path,
    case: &crate::fixture::Case,
) -> Result<Vec<mneme_store::RecordDraft>, String> {
    let envelopes = crate::suites::resolve_envelopes(
        root,
        case.records.as_ref(),
        case.records_file.as_ref(),
        case.record_files.as_ref(),
        "records",
    )?;
    Ok(envelopes.iter().map(draft).collect())
}
fn draft(envelope: &mneme_core::RecordEnvelope) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: envelope.schema_version,
        kind: envelope.kind,
        record_id: envelope.record_id,
        revision_id: envelope.revision_id,
        predecessor: envelope.predecessor,
        scope: envelope.scope.clone(),
        payload: envelope.payload.clone(),
    }
}
fn source_blobs(
    root: &std::path::Path,
    case: &crate::fixture::Case,
) -> Result<Vec<mneme_store::SourceBlobDraft>, String> {
    let Some(files) = &case.source_files else {
        return Ok(Vec::new());
    };
    files
        .iter()
        .map(|file| {
            Ok(mneme_store::SourceBlobDraft {
                bytes: crate::suites::load_fixture_bytes(root, file)?,
                media_type: mneme_core::Symbol::from("text/asciidoc"),
            })
        })
        .collect()
}
fn publications(
    root: &std::path::Path,
    case: &crate::fixture::Case,
) -> Result<Vec<mneme_store::PublicationDraft>, String> {
    let Some(specs) = &case.publications else {
        return Ok(Vec::new());
    };
    specs
        .iter()
        .map(|json| {
            let spec: PublicationSpec = serde_json::from_value(json.clone())
                .map_err(|error| format!("invalid publication fixture: {error}"))?;
            let bytes = if let Some(text) = &spec.text {
                text.as_bytes().to_vec()
            } else if let Some(file) = &spec.bytes_file {
                crate::suites::load_fixture_bytes(root, file)?
            } else {
                return Err("publication fixture needs text or bytesFile".to_owned());
            };
            let expected_previous = if let Some(text) = &spec.expected_previous_text {
                Some(mneme_core::ContentDigest::of_source_bytes(text.as_bytes()))
            } else if let Some(hex) = &spec.expected_previous_hex {
                Some(parse_raw_digest(hex)?)
            } else {
                None
            };
            Ok(mneme_store::PublicationDraft {
                path: spec.path,
                expected_previous,
                bytes,
            })
        })
        .collect()
}
fn parse_raw_digest(text: &str) -> Result<mneme_core::ContentDigest, String> {
    if text.len() != 64 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("digest must be 64 hexadecimal digits".to_owned());
    }
    let mut bytes = [0_u8; 32];
    for (index, chunk) in text.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        let high = nibble(chunk[0])?;
        let low = nibble(chunk[1])?;
        bytes[index] = (high << 4) | low;
    }
    mneme_core::ContentDigest::from_parts(
        mneme_core::HashAlgorithm::Sha256,
        mneme_core::EncodingProfile::RawBytesV1,
        mneme_core::ValueBoundary::SourceBytes,
        bytes,
    )
    .map_err(str::to_owned)
}
fn nibble(byte: u8) -> Result<u8, String> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err("non-hexadecimal digest character".to_owned()),
    }
}
fn command(
    base: mneme_core::WorkspaceRevisionId,
    key: &str,
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
    publications: Vec<mneme_store::PublicationDraft>,
) -> mneme_store::CommitCommand {
    mneme_store::CommitCommand {
        base,
        actor: "evaluation-runner".to_owned(),
        scope: mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope"),
        idempotency_key: key.to_owned(),
        records,
        source_blobs,
        publications,
        import_candidates: Vec::<mneme_store::ImportCandidateDraft>::new(),
        retention: None,
    }
}
fn store_text(error: mneme_store::StoreError) -> String {
    format!("{} [{}]", error, store_code(&error))
}
fn store_code(error: &mneme_store::StoreError) -> &'static str {
    match error {
        mneme_store::StoreError::StaleBase { .. } => "stale-base",
        mneme_store::StoreError::IdempotencyConflict { .. } => "idempotency-conflict",
        mneme_store::StoreError::PathEscapes(_) => "path-escapes",
        mneme_store::StoreError::BarrierAdvanced { .. } => "barrier-advanced",
        mneme_store::StoreError::InvalidCandidate { .. } => "invalid-candidate",
        mneme_store::StoreError::SourceLengthMismatch { .. } => "source-length-mismatch",
        mneme_store::StoreError::BindingConflict(_) => "binding-conflict",
        mneme_store::StoreError::Integrity { .. } => "integrity",
        mneme_store::StoreError::InjectedFault(_) => "injected-fault",
        mneme_store::StoreError::Validation(_) => "validation",
        mneme_store::StoreError::MissingBlob { .. }
        | mneme_store::StoreError::CorruptBlob { .. } => "blob-integrity",
        mneme_store::StoreError::ScopeMismatch { .. } => "scope-mismatch",
        mneme_store::StoreError::InvalidCommand(_) => "invalid-command",
        mneme_store::StoreError::MissingSource { .. } => "missing-source",
        _ => "store-error",
    }
}
fn expect_error<T>(
    result: Result<T, mneme_store::StoreError>,
    expected: &str,
) -> Result<(), String> {
    match result {
        Err(error) if store_code(&error) == expected => Ok(()),
        Err(error) => Err(format!("expected {expected}, got {}", store_text(error))),
        Ok(_) => Err(format!("expected {expected}, but the operation succeeded")),
    }
}
fn check_lifecycle(
    case: &crate::fixture::Case,
    workspace: &mneme_store::Workspace,
) -> Result<(), String> {
    let Some(expectation) = &case.lifecycle else {
        return Ok(());
    };
    let snapshot = workspace.snapshot().map_err(store_text)?;
    let record = snapshot.records.get(expectation.index).ok_or_else(|| {
        format!(
            "lifecycle index {} is outside {} records",
            expectation.index,
            snapshot.records.len()
        )
    })?;
    let lifecycle = record
        .assertion_lifecycle()
        .ok_or_else(|| "record is not an assertion".to_owned())?;
    if lifecycle.symbol() != expectation.value {
        return Err(format!(
            "expected lifecycle {}, found {}",
            expectation.value,
            lifecycle.symbol()
        ));
    }
    Ok(())
}
#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_commit(root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "commits-batch" => {
            let (_temp, mut workspace) = fresh(Box::new(mneme_store::NoFaults))?;
            let base = workspace.current_revision().map_err(store_text)?;
            let expected_records = drafts(root, case)?.len();
            let outcome = workspace
                .commit(command(
                    base,
                    "commit-batch",
                    drafts(root, case)?,
                    source_blobs(root, case)?,
                    publications(root, case)?,
                ))
                .map_err(store_text)?;
            if outcome.sequence != 1 {
                return Err(format!("expected sequence 1, found {}", outcome.sequence));
            }
            let status = workspace.status().map_err(store_text)?;
            if status.record_count != expected_records {
                return Err(format!(
                    "expected {expected_records} records, found {}",
                    status.record_count
                ));
            }
            for publication in &outcome.publications {
                if publication.state != mneme_store::PublicationState::Published {
                    return Err(format!(
                        "publication {} ended {:?}",
                        publication.path, publication.state
                    ));
                }
            }
            if let Some(publication) = publications(root, case)?.first() {
                let bytes =
                    mneme_store::blob::read_working_file(workspace.root(), &publication.path)
                        .map_err(store_text)?;
                if bytes.as_deref() != Some(publication.bytes.as_slice()) {
                    return Err("published bytes differ from the committed payload".to_owned());
                }
            }
            check_lifecycle(case, &workspace)
        }
        "stale-base" => {
            let (_temp, mut workspace) = fresh(Box::new(mneme_store::NoFaults))?;
            let genesis = workspace.current_revision().map_err(store_text)?;
            workspace
                .commit(command(
                    genesis,
                    "winner",
                    drafts(root, case)?,
                    source_blobs(root, case)?,
                    Vec::new(),
                ))
                .map_err(store_text)?;
            let before = workspace.snapshot().map_err(store_text)?;
            let result = workspace.commit(command(
                genesis,
                "loser",
                drafts(root, case)?,
                source_blobs(root, case)?,
                Vec::new(),
            ));
            expect_error(result, "stale-base")?;
            let after = workspace.snapshot().map_err(store_text)?;
            if after.revision != before.revision || after.records != before.records {
                return Err("a stale command changed the committed snapshot".to_owned());
            }
            Ok(())
        }
        "projection-boundaries" => {
            let (_temp, mut workspace) = fresh(Box::new(mneme_store::NoFaults))?;
            let base = workspace.current_revision().map_err(store_text)?;
            workspace
                .commit(command(
                    base,
                    "projection-base",
                    drafts(root, case)?,
                    source_blobs(root, case)?,
                    Vec::new(),
                ))
                .map_err(store_text)?;
            let first = workspace.snapshot().map_err(store_text)?;
            let scope =
                mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");
            workspace
                .register_retention_participant(mneme_store::RetentionParticipant {
                    name: "lexical".to_owned(),
                    storage_role: "lexical-index".to_owned(),
                    supports_invalidation: true,
                    supports_purge: true,
                    checks_generation: true,
                    inventory_locator: "index/lexical".to_owned(),
                })
                .map_err(store_text)?;
            workspace
                .register_projection(mneme_store::ProjectionRegistration {
                    name: "lexical".to_owned(),
                    revision: first.revision,
                    schema_version: 1,
                    rule_version: "none".to_owned(),
                    index_version: "v1".to_owned(),
                    scope: scope.to_string(),
                })
                .map_err(store_text)?;
            match workspace
                .resolve_projection("lexical", first.revision, &scope)
                .map_err(store_text)?
            {
                mneme_store::ProjectionResolution::Compatible(_) => {}
                other => return Err(format!("expected a compatible projection, found {other:?}")),
            }
            let mut entity = drafts(root, case)?
                .into_iter()
                .next()
                .ok_or_else(|| "projection case needs one entity record".to_owned())?;
            let previous = entity.revision_id;
            entity.revision_id = mneme_core::RevisionId::from_bytes([0x72; 16]);
            entity.predecessor = Some(previous);
            entity.payload.insert(
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string("Second"),
            );
            workspace
                .commit(command(
                    workspace.current_revision().map_err(store_text)?,
                    "projection-next",
                    vec![entity],
                    Vec::new(),
                    Vec::new(),
                ))
                .map_err(store_text)?;
            let second = workspace.snapshot().map_err(store_text)?;
            match workspace
                .resolve_projection("lexical", second.revision, &scope)
                .map_err(store_text)?
            {
                mneme_store::ProjectionResolution::Behind { .. } => {}
                other => return Err(format!("expected a lagging projection, found {other:?}")),
            }
            match workspace
                .resolve_projection("lexical", first.revision, &scope)
                .map_err(store_text)?
            {
                mneme_store::ProjectionResolution::Compatible(_) => {}
                other => {
                    return Err(format!(
                        "expected the pinned revision to remain compatible, found {other:?}"
                    ));
                }
            }
            match workspace
                .resolve_projection("absent", first.revision, &scope)
                .map_err(store_text)?
            {
                mneme_store::ProjectionResolution::Missing => {}
                other => return Err(format!("expected a missing projection, found {other:?}")),
            }
            workspace
                .advance_eligibility_barrier()
                .map_err(store_text)?;
            match workspace
                .resolve_projection("lexical", first.revision, &scope)
                .map_err(store_text)?
            {
                mneme_store::ProjectionResolution::BarrierAdvanced { .. } => Ok(()),
                other => Err(format!(
                    "expected a barrier to invalidate the projection, found {other:?}"
                )),
            }
        }
        other => Err(format!("unknown workspace/commit expectation {other:?}")),
    }
}
fn run_idempotency(root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "retry-returns-original" => {
            let (_temp, mut workspace) = fresh(Box::new(mneme_store::NoFaults))?;
            let base = workspace.current_revision().map_err(store_text)?;
            let first = command(
                base,
                "retry-key",
                drafts(root, case)?,
                source_blobs(root, case)?,
                Vec::new(),
            );
            let committed = workspace.commit(first.clone()).map_err(store_text)?;
            let retried = workspace.commit(first).map_err(store_text)?;
            if retried.revision != committed.revision || retried.sequence != committed.sequence {
                return Err("idempotent retry produced a different revision".to_owned());
            }
            let status = workspace.status().map_err(store_text)?;
            if status.sequence != 1 {
                return Err(format!(
                    "idempotent retry advanced the sequence to {}",
                    status.sequence
                ));
            }
            Ok(())
        }
        "changed-payload-conflicts" => {
            let (_temp, mut workspace) = fresh(Box::new(mneme_store::NoFaults))?;
            let base = workspace.current_revision().map_err(store_text)?;
            workspace
                .commit(command(
                    base,
                    "conflict-key",
                    drafts(root, case)?,
                    source_blobs(root, case)?,
                    Vec::new(),
                ))
                .map_err(store_text)?;
            let result = workspace.commit(command(
                base,
                "conflict-key",
                Vec::new(),
                Vec::new(),
                Vec::new(),
            ));
            expect_error(result, "idempotency-conflict")
        }
        other => Err(format!(
            "unknown workspace/idempotency expectation {other:?}"
        )),
    }
}
#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_recovery(root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "crash-before-commit" => {
            let (temp, mut workspace) = fresh(Box::new(mneme_store::FaultAt(
                mneme_store::FaultPoint::AfterBlobStaging,
            )))?;
            let base = workspace.current_revision().map_err(store_text)?;
            let result = workspace.commit(command(
                base,
                "crash-before",
                drafts(root, case)?,
                source_blobs(root, case)?,
                publications(root, case)?,
            ));
            expect_error(result, "injected-fault")?;
            if workspace.current_revision().map_err(store_text)? != base {
                return Err("a pre-commit crash exposed a new revision".to_owned());
            }
            drop(workspace);
            let mut reopened = reopen(temp.path())?;
            let report = reopened.recover().map_err(store_text)?;
            if report.staged_files_removed + report.orphan_blobs_removed == 0 {
                return Err("recovery did not clean staged orphan content".to_owned());
            }
            if report.revision != base {
                return Err("recovery changed the current revision".to_owned());
            }
            let base = reopened.current_revision().map_err(store_text)?;
            reopened
                .commit(command(
                    base,
                    "after-recovery",
                    drafts(root, case)?,
                    source_blobs(root, case)?,
                    Vec::new(),
                ))
                .map_err(store_text)?;
            Ok(())
        }
        "crash-after-commit" => {
            let (temp, mut workspace) = fresh(Box::new(mneme_store::FaultAt(
                mneme_store::FaultPoint::AfterCommit,
            )))?;
            let base = workspace.current_revision().map_err(store_text)?;
            let result = workspace.commit(command(
                base,
                "crash-after",
                drafts(root, case)?,
                source_blobs(root, case)?,
                publications(root, case)?,
            ));
            expect_error(result, "injected-fault")?;
            let status = workspace.status().map_err(store_text)?;
            if status.sequence != 1 || status.pending_publications == 0 {
                return Err(format!(
                    "expected a committed revision with pending publication, found {status:?}"
                ));
            }
            drop(workspace);
            let mut reopened = reopen(temp.path())?;
            let report = reopened.recover().map_err(store_text)?;
            if report
                .publications
                .iter()
                .any(|publication| publication.state != mneme_store::PublicationState::Published)
            {
                return Err("recovery did not publish the pending intent".to_owned());
            }
            if let Some(publication) = publications(root, case)?.first() {
                let bytes = mneme_store::blob::read_working_file(temp.path(), &publication.path)
                    .map_err(store_text)?;
                if bytes.as_deref() != Some(publication.bytes.as_slice()) {
                    return Err("recovered file bytes differ from the committed payload".to_owned());
                }
            }
            Ok(())
        }
        "missing-required-blob" => {
            let (temp, mut workspace) = fresh(Box::new(mneme_store::NoFaults))?;
            let base = workspace.current_revision().map_err(store_text)?;
            let blobs = source_blobs(root, case)?;
            let digest = blobs
                .first()
                .ok_or_else(|| "missing-required-blob fixture has no source blob".to_owned())?
                .digest();
            workspace
                .commit(command(
                    base,
                    "missing-blob",
                    drafts(root, case)?,
                    blobs,
                    Vec::new(),
                ))
                .map_err(store_text)?;
            std::fs::remove_file(mneme_store::blob::blob_path(temp.path(), digest))
                .map_err(|error| error.to_string())?;
            let result = workspace.snapshot();
            expect_error(result, "integrity")
        }
        other => Err(format!("unknown workspace/recovery expectation {other:?}")),
    }
}
#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_publication(root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "external-edit-diverges" => {
            let (temp, mut workspace) = fresh(Box::new(mneme_store::NoFaults))?;
            let base = workspace.current_revision().map_err(store_text)?;
            let first = publications(root, case)?;
            let outcome = workspace
                .commit(command(
                    base,
                    "first-publication",
                    drafts(root, case)?,
                    source_blobs(root, case)?,
                    first.clone(),
                ))
                .map_err(store_text)?;
            if outcome.publications[0].state != mneme_store::PublicationState::Published {
                return Err("first publication was not published".to_owned());
            }
            let path = &first[0].path;
            mneme_store::blob::publish_working_file(temp.path(), path, b"external edit")
                .map_err(store_text)?;
            let second = mneme_store::PublicationDraft {
                path: path.clone(),
                expected_previous: Some(mneme_core::ContentDigest::of_source_bytes(
                    &first[0].bytes,
                )),
                bytes: b"version two".to_vec(),
            };
            let outcome = workspace
                .commit(command(
                    workspace.current_revision().map_err(store_text)?,
                    "second-publication",
                    Vec::new(),
                    Vec::new(),
                    vec![second],
                ))
                .map_err(store_text)?;
            if outcome.publications[0].state != mneme_store::PublicationState::Diverged {
                return Err(format!(
                    "expected divergence, found {:?}",
                    outcome.publications[0].state
                ));
            }
            let bytes =
                mneme_store::blob::read_working_file(temp.path(), path).map_err(store_text)?;
            if bytes.as_deref() != Some(b"external edit") {
                return Err("an external edit was overwritten".to_owned());
            }
            let committed = mneme_core::ContentDigest::of_source_bytes(b"version two");
            if mneme_store::blob::read(temp.path(), committed).map_err(store_text)?
                != b"version two"
            {
                return Err("committed publication payload was not retained".to_owned());
            }
            Ok(())
        }
        "path-escapes" => {
            let (_temp, mut workspace) = fresh(Box::new(mneme_store::NoFaults))?;
            let base = workspace.current_revision().map_err(store_text)?;
            let result = workspace.commit(command(
                base,
                "escape",
                drafts(root, case)?,
                source_blobs(root, case)?,
                publications(root, case)?,
            ));
            expect_error(result, "path-escapes")
        }
        other => Err(format!(
            "unknown workspace/publication expectation {other:?}"
        )),
    }
}
fn run_barriers(root: &std::path::Path, case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "barrier-suppresses-publication" => {
            let (temp, mut workspace) = fresh(Box::new(mneme_store::FaultAt(
                mneme_store::FaultPoint::AfterCommit,
            )))?;
            let base = workspace.current_revision().map_err(store_text)?;
            let result = workspace.commit(command(
                base,
                "pending-publication",
                drafts(root, case)?,
                source_blobs(root, case)?,
                publications(root, case)?,
            ));
            expect_error(result, "injected-fault")?;
            workspace
                .advance_eligibility_barrier()
                .map_err(store_text)?;
            let outcomes = workspace.publish_pending().map_err(store_text)?;
            if outcomes.len() != 1 || outcomes[0].state != mneme_store::PublicationState::Suppressed
            {
                return Err(format!(
                    "expected one suppressed publication, found {outcomes:?}"
                ));
            }
            if let Some(publication) = publications(root, case)?.first() {
                let bytes = mneme_store::blob::read_working_file(temp.path(), &publication.path)
                    .map_err(store_text)?;
                if bytes.is_some() {
                    return Err("a suppressed publication wrote its file".to_owned());
                }
            }
            Ok(())
        }
        "pinned-read-rejected" => {
            let (_temp, mut workspace) = fresh(Box::new(mneme_store::NoFaults))?;
            let base = workspace.current_revision().map_err(store_text)?;
            workspace
                .commit(command(
                    base,
                    "pinned",
                    drafts(root, case)?,
                    source_blobs(root, case)?,
                    Vec::new(),
                ))
                .map_err(store_text)?;
            let pinned = workspace.snapshot().map_err(store_text)?;
            workspace
                .advance_eligibility_barrier()
                .map_err(store_text)?;
            let result =
                workspace.snapshot_at(pinned.revision, Some(pinned.eligibility_generation));
            expect_error(result, "barrier-advanced")
        }
        other => Err(format!("unknown workspace/barriers expectation {other:?}")),
    }
}
#[allow(unknown_lints, unbounded_collection_growth)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn load_and_run(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
    suite: &str,
    capability: &str,
    run: fn(&std::path::Path, &crate::fixture::Case) -> Result<(), String>,
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        for case in crate::suites::load_cases(&fixture.path, &fixture.entry.suite)? {
            outcomes.push(crate::suites::finish(&case, run(root, &case)));
        }
    }
    Ok(crate::report::SuiteOutcome::from_cases(
        suite, capability, outcomes,
    ))
}
/// Commit contract suite.
pub fn commit(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "workspace/commit",
        "workspace-transactions",
        run_commit,
    )
}
/// Idempotency suite.
pub fn idempotency(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "workspace/idempotency",
        "workspace-transactions",
        run_idempotency,
    )
}
/// Recovery suite.
pub fn recovery(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "workspace/recovery",
        "workspace-transactions",
        run_recovery,
    )
}
/// Publication suite.
pub fn publication(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "workspace/publication",
        "workspace-transactions",
        run_publication,
    )
}
/// Eligibility barrier suite.
pub fn barriers(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "workspace/barriers",
        "workspace-transactions",
        run_barriers,
    )
}
