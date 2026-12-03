//! Behavioral suites for the durable workspace capability.
//!
//! Each case builds a real temporary workspace and exercises the production
//! coordinator: commits, snapshots, idempotent retries, injected faults,
//! recovery, publication divergence, and eligibility barriers. Every case
//! declares the scenario it implements and the outcome it expects; the runner
//! compares those fixture-authored expectations with the store's real results.
//! Nothing is simulated in place of the store, and no expected value is
//! hard-coded in this module.

use mneme_store::FaultInjector;

pub mod backup;

/// One declared scenario: the fixture case id it implements, the expectation
/// name the fixture must declare for it, and the runner comparing the two.
struct Scenario {
    id: &'static str,
    expect: &'static str,
    run: fn(&std::path::Path, &crate::cases::Case) -> Result<(), String>,
}

/// Fixture-authored expectations for a workspace case.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Outcome {
    sequence: Option<u64>,
    record_count: Option<usize>,
    first_publication_state: Option<String>,
    publication_states: Option<Vec<String>>,
    replay_returns_outcome: Option<bool>,
    stale_base_retry_replays: Option<bool>,
    different_fingerprint_conflicts: Option<bool>,
    sequence_after_retry: Option<u64>,
    recovery_cleans_staged: Option<bool>,
    revision_unchanged: Option<bool>,
    blob_readable: Option<bool>,
    outside_entries: Option<usize>,
    external_edit: Option<String>,
    second_draft: Option<String>,
    working_text: Option<String>,
    committed_text: Option<String>,
    projection_behind: Option<bool>,
    pinned_compatible: Option<bool>,
    missing_projection: Option<bool>,
    barrier_invalidates: Option<bool>,
    suppressed_publications: Option<usize>,
}

/// One publication input authored by a fixture.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PublicationSpec {
    path: String,
    text: Option<String>,
    bytes_file: Option<String>,
    expected_previous_text: Option<String>,
    expected_previous_hex: Option<String>,
}

fn scope() -> Result<mneme_core::ScopeId, String> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar")
        .map_err(|error| error.to_owned())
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
    case: &crate::cases::Case,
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
    case: &crate::cases::Case,
) -> Result<Vec<mneme_store::SourceBlobDraft>, String> {
    let Some(files) = &case.source_files else {
        return Ok(Vec::new());
    };
    files
        .iter()
        .map(|file| {
            Ok(mneme_store::SourceBlobDraft::inline(
                crate::suites::load_fixture_bytes(root, file)?,
                mneme_core::Symbol::from("text/asciidoc"),
            ))
        })
        .collect()
}

fn publications(
    root: &std::path::Path,
    case: &crate::cases::Case,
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
        mneme_core::HashAlgorithm::Blake3,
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

/// The records, source blobs and publications one suite command carries.
struct CommandBodies {
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
    publications: Vec<mneme_store::PublicationDraft>,
}

/// The bodies one suite command carries.
fn bodies(
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
    publications: Vec<mneme_store::PublicationDraft>,
) -> CommandBodies {
    CommandBodies {
        records,
        source_blobs,
        publications,
    }
}

/// The bodies one fixture case declares, including its publications.
fn case_bodies(root: &std::path::Path, case: &crate::cases::Case) -> Result<CommandBodies, String> {
    Ok(bodies(
        drafts(root, case)?,
        source_blobs(root, case)?,
        publications(root, case)?,
    ))
}

/// The records and source blobs one fixture case declares, with `publications`.
fn case_bodies_with(
    root: &std::path::Path,
    case: &crate::cases::Case,
    publications: Vec<mneme_store::PublicationDraft>,
) -> Result<CommandBodies, String> {
    Ok(bodies(
        drafts(root, case)?,
        source_blobs(root, case)?,
        publications,
    ))
}

fn command(
    scope: &mneme_core::ScopeId,
    base: mneme_core::WorkspaceRevisionId,
    key: &str,
    payload: CommandBodies,
) -> mneme_store::CommitCommand {
    mneme_store::CommitCommand {
        base,
        actor: "evaluation-runner".to_owned(),
        scope: scope.clone(),
        idempotency_key: key.to_owned(),
        records: payload.records,
        source_blobs: payload.source_blobs,
        publications: payload.publications,
        import_candidates: Vec::<mneme_store::ImportCandidateDraft>::new(),
        retention: None,
    }
}

/// A request fingerprint over every input that changes a command's outcome.
fn request_fingerprint(
    key: &str,
    records: &[mneme_store::RecordDraft],
    sources: &[mneme_store::SourceBlobDraft],
    publications: &[mneme_store::PublicationDraft],
) -> mneme_core::ContentDigest {
    mneme_core::request_fingerprint(&mneme_core::Value::record_named(
        "evaluation-commit-request",
        vec![
            mneme_core::Value::symbol(key),
            mneme_core::Value::sequence(
                records
                    .iter()
                    .map(|record| mneme_core::Value::string(record.revision_id.to_hex()))
                    .collect(),
            ),
            mneme_core::Value::sequence(
                sources
                    .iter()
                    .map(|source| source.digest().to_value())
                    .collect(),
            ),
            mneme_core::Value::sequence(
                publications
                    .iter()
                    .map(|publication| {
                        mneme_core::Value::record_named(
                            "publication",
                            vec![
                                mneme_core::Value::string(publication.path.clone()),
                                mneme_core::ContentDigest::of_source_bytes(&publication.bytes)
                                    .to_value(),
                            ],
                        )
                    })
                    .collect(),
            ),
        ],
    ))
}

fn store_text(error: mneme_store::Failure) -> String {
    format!("{} [{}]", error, store_code(&error))
}

fn store_code(error: &mneme_store::Failure) -> &'static str {
    match error {
        mneme_store::Failure::StaleBase { .. } => "stale-base",
        mneme_store::Failure::IdempotencyConflict { .. } => "idempotency-conflict",
        mneme_store::Failure::PathEscapes(_) => "path-escapes",
        mneme_store::Failure::BarrierAdvanced { .. } => "barrier-advanced",
        mneme_store::Failure::InvalidCandidate { .. } => "invalid-candidate",
        mneme_store::Failure::SourceLengthMismatch { .. } => "source-length-mismatch",
        mneme_store::Failure::BindingConflict(_) => "binding-conflict",
        mneme_store::Failure::JobBusy => "job-busy",
        mneme_store::Failure::JobBound => "job-bound",
        mneme_store::Failure::Integrity { .. } => "integrity",
        mneme_store::Failure::InjectedFault(_) => "injected-fault",
        mneme_store::Failure::Validation(_) => "validation",
        mneme_store::Failure::MissingBlob { .. } | mneme_store::Failure::CorruptBlob { .. } => {
            "blob-integrity"
        }
        mneme_store::Failure::ScopeMismatch { .. } => "scope-mismatch",
        mneme_store::Failure::InvalidCommand(_) => "invalid-command",
        mneme_store::Failure::MissingSource { .. } => "missing-source",
        mneme_store::Failure::RetentionSuppressed { .. } => "retention-suppressed",
        mneme_store::Failure::MissingRetentionState { .. } => "missing-retention-state",
        mneme_store::Failure::MissingRetentionParticipant { .. } => "missing-retention-participant",
        mneme_store::Failure::ValueOutOfRange(_) => "value-out-of-range",
        mneme_store::Failure::HistoryLimitExceeded => "history-limit-exceeded",
        mneme_store::Failure::PortableArchive(_) => "portable-archive",
        mneme_store::Failure::UnsupportedLayout(_) => "unsupported-layout",
        mneme_store::Failure::Io { .. } | mneme_store::Failure::Sqlite(_) => "io",
        mneme_store::Failure::Random(_) => "random",
        mneme_store::Failure::ClockSkewExceeded(_) => "clock-skew-exceeded",
        mneme_store::Failure::CryptographicallyErased { .. } => "cryptographically-erased",
    }
}

fn outcome(case: &crate::cases::Case) -> Result<Outcome, String> {
    let value = case
        .value
        .as_ref()
        .ok_or_else(|| format!("fixture case {} is missing its outcome", case.id))?;
    serde_json::from_value(value.clone()).map_err(|error| {
        format!(
            "fixture case {} has an invalid outcome expectation: {error}",
            case.id
        )
    })
}

fn need<T>(value: Option<T>, name: &str, case: &crate::cases::Case) -> Result<T, String> {
    value.ok_or_else(|| format!("fixture case {} is missing {name}", case.id))
}

/// Compare a refused operation with the case's declared error code.
fn rejects_with(case: &crate::cases::Case, error: &mneme_store::Failure) -> Result<(), String> {
    let expected = case.error_code.as_deref().ok_or_else(|| {
        format!(
            "fixture case {} declares no errorCode for a refusal",
            case.id
        )
    })?;
    let observed = store_code(error);
    if observed == expected {
        return Ok(());
    }
    Err(format!(
        "fixture expects {expected}, production refused with {error} [{observed}]"
    ))
}

fn state_names(outcomes: &[mneme_store::PublicationOutcome]) -> Vec<String> {
    outcomes
        .iter()
        .map(|outcome| outcome.state.as_str().to_owned())
        .collect()
}

fn expect_states(
    observed: &[mneme_store::PublicationOutcome],
    case: &crate::cases::Case,
) -> Result<(), String> {
    let expected = need(outcome(case)?.publication_states, "publicationStates", case)?;
    let observed = state_names(observed);
    if observed != expected {
        return Err(format!(
            "fixture expects publication states {expected:?}, production reports {observed:?}"
        ));
    }
    Ok(())
}

fn check_lifecycle(
    case: &crate::cases::Case,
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
            "fixture expects lifecycle {}, production reports {}",
            expectation.value,
            lifecycle.symbol()
        ));
    }
    Ok(())
}

/// The declared commit scenarios.
const COMMIT: &[Scenario] = &[
    Scenario {
        id: "commits-a-complete-batch-and-publishes",
        expect: "commits-batch",
        run: commits_batch,
    },
    Scenario {
        id: "stale-base-is-rejected-without-mutation",
        expect: "stale-base",
        run: stale_base,
    },
    Scenario {
        id: "projection-boundaries-are-explicit",
        expect: "projection-boundaries",
        run: projection_boundaries,
    },
];

/// The declared idempotency scenarios.
const IDEMPOTENCY: &[Scenario] = &[
    Scenario {
        id: "identical-retry-returns-the-original-revision",
        expect: "retry-returns-original",
        run: retry_replays,
    },
    Scenario {
        id: "same-key-changed-payload-is-rejected",
        expect: "changed-payload-conflicts",
        run: changed_payload_conflicts,
    },
];

/// The declared recovery scenarios.
const RECOVERY: &[Scenario] = &[
    Scenario {
        id: "crash-before-commit-keeps-prior-revision",
        expect: "crash-before-commit",
        run: crash_before_commit,
    },
    Scenario {
        id: "crash-after-commit-resumes-publication",
        expect: "crash-after-commit",
        run: crash_after_commit,
    },
    Scenario {
        id: "missing-required-blob-is-not-visible",
        expect: "missing-required-blob",
        run: missing_required_blob,
    },
    Scenario {
        id: "sweep-before-insert-does-not-strand-commit",
        expect: "sweep-before-insert",
        run: sweep_before_insert,
    },
];

/// The declared publication scenarios.
const PUBLICATION: &[Scenario] = &[
    Scenario {
        id: "external-edit-during-publication-diverges",
        expect: "external-edit-diverges",
        run: external_edit,
    },
    Scenario {
        id: "publication-path-escape-is-refused",
        expect: "path-escapes",
        run: path_escape,
    },
    Scenario {
        id: "symlinked-working-directory-creates-nothing-outside",
        expect: "symlink-escapes",
        run: symlink_escape,
    },
];

/// The declared eligibility-barrier scenarios.
const BARRIERS: &[Scenario] = &[
    Scenario {
        id: "barrier-suppresses-pending-publication",
        expect: "barrier-suppresses-publication",
        run: barrier_suppresses_publication,
    },
    Scenario {
        id: "pinned-read-rejected-after-barrier",
        expect: "pinned-read-rejected",
        run: pinned_read_rejected,
    },
];

fn commits_batch(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let scope = scope()?;
    let expected = outcome(case)?;
    let (_temp, mut workspace) = fresh(Box::new(mneme_store::NoFaults))?;
    let base = workspace.current_revision().map_err(store_text)?;
    let drafts = drafts(root, case)?;
    let blobs = source_blobs(root, case)?;
    let planned = publications(root, case)?;
    let committed = workspace
        .commit(command(
            &scope,
            base,
            "commit-batch",
            bodies(drafts, blobs, planned.clone()),
        ))
        .map_err(store_text)?;
    let sequence = need(expected.sequence, "sequence", case)?;
    if committed.sequence != sequence {
        return Err(format!(
            "fixture expects sequence {sequence}, production reports {}",
            committed.sequence
        ));
    }
    if let Some(expected_records) = expected.record_count {
        let status = workspace.status().map_err(store_text)?;
        if status.record_count != expected_records {
            return Err(format!(
                "fixture expects {expected_records} records, the workspace holds {}",
                status.record_count
            ));
        }
    }
    expect_states(&committed.publications, case)?;
    for publication in &planned {
        let bytes = mneme_store::payload::read_working_file(workspace.root(), &publication.path)
            .map_err(store_text)?;
        if bytes.as_deref() != Some(publication.bytes.as_slice()) {
            return Err(format!(
                "published bytes at {:?} differ from the fixture's payload",
                publication.path
            ));
        }
    }
    check_lifecycle(case, &workspace)
}

fn stale_base(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let scope = scope()?;
    let (_temp, mut workspace) = fresh(Box::new(mneme_store::NoFaults))?;
    let genesis = workspace.current_revision().map_err(store_text)?;
    let drafts = drafts(root, case)?;
    let blobs = source_blobs(root, case)?;
    workspace
        .commit(command(
            &scope,
            genesis,
            "winner",
            bodies(drafts.clone(), blobs.clone(), Vec::new()),
        ))
        .map_err(store_text)?;
    let before = workspace.snapshot().map_err(store_text)?;
    let result = workspace.commit(command(
        &scope,
        genesis,
        "loser",
        bodies(drafts, blobs, Vec::new()),
    ));
    match result {
        Ok(_) => Err("fixture requires the stale command to be refused".to_owned()),
        Err(error) => {
            rejects_with(case, &error)?;
            let after = workspace.snapshot().map_err(store_text)?;
            if after.revision != before.revision || after.records != before.records {
                return Err("a stale command changed the committed snapshot".to_owned());
            }
            Ok(())
        }
    }
}

fn register_projections(
    workspace: &mut mneme_store::Workspace,
    first: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
) -> Result<(), String> {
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
            eligibility_generation: first.eligibility_generation,
            schema_version: 1,
            rule_version: "none".to_owned(),
            index_version: "v1".to_owned(),
            scope: scope.to_string(),
        })
        .map_err(store_text)?;
    Ok(())
}

fn projection_boundaries(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let scope = scope()?;
    let expected = outcome(case)?;
    let (_temp, mut workspace) = fresh(Box::new(mneme_store::NoFaults))?;
    let base = workspace.current_revision().map_err(store_text)?;
    workspace
        .commit(command(
            &scope,
            base,
            "projection-base",
            bodies(drafts(root, case)?, source_blobs(root, case)?, Vec::new()),
        ))
        .map_err(store_text)?;
    let first = workspace.snapshot().map_err(store_text)?;
    register_projections(&mut workspace, &first, &scope)?;
    if need(expected.pinned_compatible, "pinnedCompatible", case)? {
        assert_projection_compatible(&mut workspace, &scope, first.revision)?;
    }
    let second = commit_second_revision(&mut workspace, &scope, root, case)?;
    assert_projection_boundaries(&mut workspace, &scope, case, first.revision, second)
}

/// Require the projection pinned at `revision` to stay compatible.
fn assert_projection_compatible(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
) -> Result<(), String> {
    match workspace
        .resolve_projection("lexical", revision, scope)
        .map_err(store_text)?
    {
        mneme_store::ProjectionResolution::Compatible(_) => Ok(()),
        other => Err(format!(
            "fixture expects a compatible pinned projection, production reports {other:?}"
        )),
    }
}

/// Commit a second revision of the projection case entity.
fn commit_second_revision(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<mneme_core::WorkspaceRevisionId, String> {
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
            scope,
            workspace.current_revision().map_err(store_text)?,
            "projection-next",
            bodies(vec![entity], Vec::new(), Vec::new()),
        ))
        .map_err(store_text)?;
    let second = workspace.snapshot().map_err(store_text)?;
    Ok(second.revision)
}

/// Require the lagging, missing and barrier-invalidated projection states.
fn assert_projection_boundaries(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    case: &crate::cases::Case,
    first: mneme_core::WorkspaceRevisionId,
    second: mneme_core::WorkspaceRevisionId,
) -> Result<(), String> {
    let expected = outcome(case)?;
    if need(expected.projection_behind, "projectionBehind", case)? {
        match workspace
            .resolve_projection("lexical", second, scope)
            .map_err(store_text)?
        {
            mneme_store::ProjectionResolution::Behind { .. } => {}
            other => {
                return Err(format!(
                    "fixture expects a lagging projection, production reports {other:?}"
                ));
            }
        }
    }
    if need(expected.missing_projection, "missingProjection", case)? {
        match workspace
            .resolve_projection("absent", first, scope)
            .map_err(store_text)?
        {
            mneme_store::ProjectionResolution::Missing => {}
            other => {
                return Err(format!(
                    "fixture expects a missing projection, production reports {other:?}"
                ));
            }
        }
    }
    if need(expected.barrier_invalidates, "barrierInvalidates", case)? {
        workspace
            .advance_eligibility_barrier()
            .map_err(store_text)?;
        match workspace
            .resolve_projection("lexical", first, scope)
            .map_err(store_text)?
        {
            mneme_store::ProjectionResolution::BarrierAdvanced { .. } => {}
            other => {
                return Err(format!(
                    "fixture expects the barrier to invalidate the projection, production reports {other:?}"
                ));
            }
        }
    }
    Ok(())
}

fn retry_replays(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let scope = scope()?;
    let expected = outcome(case)?;
    let (_temp, mut workspace) = fresh(Box::new(mneme_store::NoFaults))?;
    let base = workspace.current_revision().map_err(store_text)?;
    let drafts = drafts(root, case)?;
    let blobs = source_blobs(root, case)?;
    let fingerprint = request_fingerprint("retry-key", &drafts, &blobs, &[]);
    let first = commit_retry(
        &mut workspace,
        &scope,
        base,
        bodies(drafts.clone(), blobs.clone(), Vec::new()),
        fingerprint,
    )?;
    if need(
        expected.replay_returns_outcome,
        "replayReturnsOutcome",
        case,
    )? {
        replay_of_committed(&workspace, &scope, &first, &fingerprint)?;
    }
    // An unrelated commit advances the workspace beyond the retry's base.
    commit_unrelated(&mut workspace, &scope, &drafts)?;
    if need(
        expected.stale_base_retry_replays,
        "staleBaseRetryReplays",
        case,
    )? {
        let replayed = commit_retry(
            &mut workspace,
            &scope,
            base,
            bodies(drafts.clone(), blobs.clone(), Vec::new()),
            fingerprint,
        )?;
        if replayed.revision != first.revision || replayed.sequence != first.sequence {
            return Err(format!(
                "a stale-base retry produced revision {} sequence {}, the original was {} sequence {}",
                replayed.revision, replayed.sequence, first.revision, first.sequence
            ));
        }
    }
    if let Some(sequence) = expected.sequence_after_retry {
        let status = workspace.status().map_err(store_text)?;
        if status.sequence != sequence {
            return Err(format!(
                "fixture expects sequence {sequence} after the retry, production reports {}",
                status.sequence
            ));
        }
    }
    if need(
        expected.different_fingerprint_conflicts,
        "differentFingerprintConflicts",
        case,
    )? {
        assert_changed_fingerprint_conflicts(&workspace, &scope, &drafts, &blobs)?;
    }
    Ok(())
}

/// Commit the retry command under its request fingerprint.
fn commit_retry(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    base: mneme_core::WorkspaceRevisionId,
    payload: CommandBodies,
    fingerprint: mneme_core::ContentDigest,
) -> Result<mneme_store::CommitOutcome, String> {
    workspace
        .commit_bound(command(scope, base, "retry-key", payload), fingerprint)
        .map_err(store_text)
}

/// Require the stored outcome of the committed retry to replay unchanged.
fn replay_of_committed(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    first: &mneme_store::CommitOutcome,
    fingerprint: &mneme_core::ContentDigest,
) -> Result<(), String> {
    let replayed = workspace
        .replay_outcome("evaluation-runner", scope, "retry-key", fingerprint)
        .map_err(store_text)?;
    match replayed {
        Some(replayed) if replayed.revision == first.revision => Ok(()),
        Some(replayed) => Err(format!(
            "replay reported revision {}, the committed one is {}",
            replayed.revision, first.revision
        )),
        None => Err("a committed key replayed as a fresh command".to_owned()),
    }
}

/// Commit one unrelated revision so the retry's base is stale.
fn commit_unrelated(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    records: &[mneme_store::RecordDraft],
) -> Result<(), String> {
    let mut next = records
        .first()
        .cloned()
        .ok_or_else(|| "idempotency case needs one record".to_owned())?;
    let previous = next.revision_id;
    next.revision_id = mneme_core::RevisionId::from_bytes([0x74; 16]);
    next.predecessor = Some(previous);
    next.payload.insert(
        mneme_core::Symbol::from("label"),
        mneme_core::Value::string("advanced"),
    );
    workspace
        .commit(command(
            scope,
            workspace.current_revision().map_err(store_text)?,
            "unrelated",
            bodies(vec![next], Vec::new(), Vec::new()),
        ))
        .map_err(store_text)
        .map(|_| ())
}

/// Require a changed request under the same key to be refused.
fn assert_changed_fingerprint_conflicts(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    records: &[mneme_store::RecordDraft],
    blobs: &[mneme_store::SourceBlobDraft],
) -> Result<(), String> {
    let conflict = changed_request_fingerprint("retry-key", records, blobs, b"different")?;
    match workspace.replay_outcome("evaluation-runner", scope, "retry-key", &conflict) {
        Err(mneme_store::Failure::IdempotencyConflict { .. }) => Ok(()),
        Err(error) => Err(format!(
            "fixture expects an idempotency conflict, production reports {}",
            store_text(error)
        )),
        Ok(_) => Err("a changed request replayed the stored outcome".to_owned()),
    }
}

/// The fingerprint of the same request with one extra source blob appended.
fn changed_request_fingerprint(
    key: &str,
    records: &[mneme_store::RecordDraft],
    blobs: &[mneme_store::SourceBlobDraft],
    extra: &[u8],
) -> Result<mneme_core::ContentDigest, String> {
    let unchanged = request_fingerprint(key, records, blobs, &[]);
    let mut changed = blobs.to_vec();
    changed.push(mneme_store::SourceBlobDraft::inline(
        extra.to_vec(),
        mneme_core::Symbol::from("text/asciidoc"),
    ));
    let conflict = request_fingerprint(key, records, &changed, &[]);
    if conflict == unchanged {
        return Err("two different requests produced the same fingerprint".to_owned());
    }
    Ok(conflict)
}

/// The committed conflict baseline a changed-retry check replays against.
struct ConflictSeed {
    scope: mneme_core::ScopeId,
    base: mneme_core::WorkspaceRevisionId,
    drafts: Vec<mneme_store::RecordDraft>,
    blobs: Vec<mneme_store::SourceBlobDraft>,
    fingerprint: mneme_core::ContentDigest,
}

fn changed_payload_conflicts(
    root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let (_temp, mut workspace) = fresh(Box::new(mneme_store::NoFaults))?;
    let seed = commit_conflict_seed(&mut workspace, root, case)?;
    let before = workspace.status().map_err(store_text)?;
    let different = changed_request_fingerprint(
        "conflict-key",
        &seed.drafts,
        &seed.blobs,
        b"changed content",
    )?;
    require_identical_fingerprint(&seed)?;
    require_conflict_refused(&mut workspace, case, &seed, before, different)
}

fn commit_conflict_seed(
    workspace: &mut mneme_store::Workspace,
    root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<ConflictSeed, String> {
    let scope = scope()?;
    let base = workspace.current_revision().map_err(store_text)?;
    let drafts = drafts(root, case)?;
    let blobs = source_blobs(root, case)?;
    let fingerprint = request_fingerprint("conflict-key", &drafts, &blobs, &[]);
    let seed = ConflictSeed {
        scope,
        base,
        drafts,
        blobs,
        fingerprint,
    };
    commit_conflict_baseline(workspace, &seed)?;
    Ok(seed)
}

fn commit_conflict_baseline(
    workspace: &mut mneme_store::Workspace,
    seed: &ConflictSeed,
) -> Result<(), String> {
    workspace
        .commit_bound(
            command(
                &seed.scope,
                seed.base,
                "conflict-key",
                bodies(seed.drafts.clone(), seed.blobs.clone(), Vec::new()),
            ),
            seed.fingerprint,
        )
        .map_err(store_text)?;
    Ok(())
}

fn require_identical_fingerprint(seed: &ConflictSeed) -> Result<(), String> {
    let repeated = request_fingerprint("conflict-key", &seed.drafts, &seed.blobs, &[]);
    if repeated != seed.fingerprint {
        return Err("an identical request produced a different fingerprint".to_owned());
    }
    Ok(())
}

fn require_conflict_refused(
    workspace: &mut mneme_store::Workspace,
    case: &crate::cases::Case,
    seed: &ConflictSeed,
    before: mneme_store::WorkspaceStatus,
    different: mneme_core::ContentDigest,
) -> Result<(), String> {
    match workspace.commit_bound(
        command(
            &seed.scope,
            seed.base,
            "conflict-key",
            bodies(Vec::new(), Vec::new(), Vec::new()),
        ),
        different,
    ) {
        Err(error) => {
            rejects_with(case, &error)?;
            require_status_unchanged(workspace, &before)
        }
        Ok(_) => Err("fixture requires the conflicting retry to be refused".to_owned()),
    }
}

fn require_status_unchanged(
    workspace: &mneme_store::Workspace,
    before: &mneme_store::WorkspaceStatus,
) -> Result<(), String> {
    let after = workspace.status().map_err(store_text)?;
    if after.sequence != before.sequence || after.revision != before.revision {
        return Err("a refused conflicting retry mutated the workspace".to_owned());
    }
    Ok(())
}

fn crash_before_commit(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let scope = scope()?;
    let expected = outcome(case)?;
    let (temp, mut workspace) = fresh(Box::new(mneme_store::FaultAt(
        mneme_store::FaultPoint::AfterBlobStaging,
    )))?;
    let base = workspace.current_revision().map_err(store_text)?;
    let result = workspace.commit(command(
        &scope,
        base,
        "crash-before",
        case_bodies(root, case)?,
    ));
    match result {
        Ok(_) => return Err("the injected fault was not observed".to_owned()),
        Err(error) => rejects_with(case, &error)?,
    }
    if workspace.current_revision().map_err(store_text)? != base {
        return Err("a pre-commit crash exposed a new revision".to_owned());
    }
    drop(workspace);
    let mut reopened = reopen(temp.path())?;
    let report = reopened.recover().map_err(store_text)?;
    if need(expected.revision_unchanged, "revisionUnchanged", case)? && report.revision != base {
        return Err("recovery changed the current revision".to_owned());
    }
    if need(
        expected.recovery_cleans_staged,
        "recoveryCleansStaged",
        case,
    )? && report.staged_files_removed + report.orphan_blobs_removed == 0
    {
        return Err("recovery did not clean staged orphan content".to_owned());
    }
    let base = reopened.current_revision().map_err(store_text)?;
    reopened
        .commit(command(
            &scope,
            base,
            "after-recovery",
            bodies(drafts(root, case)?, source_blobs(root, case)?, Vec::new()),
        ))
        .map_err(store_text)?;
    Ok(())
}

fn crash_after_commit(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let scope = scope()?;
    let expected = outcome(case)?;
    let (temp, mut workspace) = fresh(Box::new(mneme_store::FaultAt(
        mneme_store::FaultPoint::AfterCommit,
    )))?;
    let base = workspace.current_revision().map_err(store_text)?;
    let planned = publications(root, case)?;
    let result = workspace.commit(command(
        &scope,
        base,
        "crash-after",
        case_bodies_with(root, case, planned.clone())?,
    ));
    match result {
        Ok(_) => return Err("the injected fault was not observed".to_owned()),
        Err(error) => rejects_with(case, &error)?,
    }
    let status = workspace.status().map_err(store_text)?;
    if let Some(sequence) = expected.sequence
        && status.sequence != sequence
    {
        return Err(format!(
            "fixture expects sequence {sequence}, the ledger reports {}",
            status.sequence
        ));
    }
    if status.pending_publications == 0 {
        return Err("the committed publication was not pending".to_owned());
    }
    drop(workspace);
    let mut reopened = reopen(temp.path())?;
    let report = reopened.recover().map_err(store_text)?;
    expect_states(&report.publications, case)?;
    for publication in &planned {
        let bytes = mneme_store::payload::read_working_file(temp.path(), &publication.path)
            .map_err(store_text)?;
        if bytes.as_deref() != Some(publication.bytes.as_slice()) {
            return Err(format!(
                "recovered bytes at {:?} differ from the committed payload",
                publication.path
            ));
        }
    }
    Ok(())
}

fn missing_required_blob(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let scope = scope()?;
    let (temp, mut workspace) = fresh(Box::new(mneme_store::NoFaults))?;
    let base = workspace.current_revision().map_err(store_text)?;
    let blobs = source_blobs(root, case)?;
    let digest = blobs
        .first()
        .ok_or_else(|| "fixture case has no source blob".to_owned())?
        .digest();
    workspace
        .commit(command(
            &scope,
            base,
            "missing-blob",
            bodies(drafts(root, case)?, blobs, Vec::new()),
        ))
        .map_err(store_text)?;
    std::fs::remove_file(mneme_store::payload::blob_path(temp.path(), digest))
        .map_err(|error| error.to_string())?;
    match workspace.snapshot() {
        Ok(_) => Err("fixture requires the missing payload to be reported".to_owned()),
        Err(error) => rejects_with(case, &error),
    }
}

fn sweep_before_insert(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let scope = scope()?;
    let expected = outcome(case)?;
    let (temp, mut workspace) = fresh(Box::new(mneme_store::FaultAt(
        mneme_store::FaultPoint::AfterBlobStaging,
    )))?;
    let base = workspace.current_revision().map_err(store_text)?;
    let drafts = drafts(root, case)?;
    let blobs = source_blobs(root, case)?;
    let digest = blobs
        .first()
        .ok_or_else(|| "fixture case has no source blob".to_owned())?
        .digest();
    let fingerprint = request_fingerprint("sweep", &drafts, &blobs, &[]);
    let result = workspace.commit_bound(
        command(
            &scope,
            base,
            "sweep",
            bodies(drafts.clone(), blobs.clone(), Vec::new()),
        ),
        fingerprint,
    );
    if result.is_ok() {
        return Err("the injected fault was not observed".to_owned());
    }
    drop(workspace);
    // A recovery sweep runs between the failed attempt and the retry and may
    // remove every payload the committed ledger does not yet require.
    let mut reopened = reopen(temp.path())?;
    let report = reopened.recover().map_err(store_text)?;
    if need(
        expected.recovery_cleans_staged,
        "recoveryCleansStaged",
        case,
    )? && report.staged_files_removed + report.orphan_blobs_removed == 0
    {
        return Err("the sweep did not report removing staged content".to_owned());
    }
    let retried = reopened
        .commit_bound(
            command(&scope, base, "sweep", bodies(drafts, blobs, Vec::new())),
            fingerprint,
        )
        .map_err(store_text)?;
    if let Some(sequence) = expected.sequence
        && retried.sequence != sequence
    {
        return Err(format!(
            "fixture expects sequence {sequence} after the retry, production reports {}",
            retried.sequence
        ));
    }
    if need(expected.blob_readable, "blobReadable", case)? {
        let bytes = mneme_store::payload::read(temp.path(), digest)
            .map_err(|error| format!("the retried commit left its payload unreachable: {error}"))?;
        if bytes.is_empty() {
            return Err("the retried commit left an empty payload".to_owned());
        }
    }
    let snapshot = reopened.snapshot().map_err(store_text)?;
    if snapshot.revision != retried.revision {
        return Err("the committed snapshot does not name the retried revision".to_owned());
    }
    Ok(())
}

fn external_edit(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let scope = scope()?;
    let expected = outcome(case)?;
    let external = need(expected.external_edit, "externalEdit", case)?;
    let second_text = need(expected.second_draft, "secondDraft", case)?;
    let (temp, mut workspace) = fresh(Box::new(mneme_store::NoFaults))?;
    let base = workspace.current_revision().map_err(store_text)?;
    let first = publications(root, case)?;
    let committed = workspace
        .commit(command(
            &scope,
            base,
            "first-publication",
            case_bodies_with(root, case, first.clone())?,
        ))
        .map_err(store_text)?;
    let published = first
        .first()
        .ok_or_else(|| "publication case needs one publication".to_owned())?;
    let first_state = need(
        expected.first_publication_state,
        "firstPublicationState",
        case,
    )?;
    let observed_first = state_names(&committed.publications);
    if observed_first != vec![first_state.clone()] {
        return Err(format!(
            "fixture expects the first publication to be {first_state:?}, production reports {observed_first:?}"
        ));
    }
    mneme_store::payload::publish_working_file(temp.path(), &published.path, external.as_bytes())
        .map_err(store_text)?;
    let second = mneme_store::PublicationDraft {
        path: published.path.clone(),
        expected_previous: Some(mneme_core::ContentDigest::of_source_bytes(&published.bytes)),
        bytes: second_text.as_bytes().to_vec(),
    };
    let committed = workspace
        .commit(command(
            &scope,
            workspace.current_revision().map_err(store_text)?,
            "second-publication",
            bodies(Vec::new(), Vec::new(), vec![second]),
        ))
        .map_err(store_text)?;
    expect_states(&committed.publications, case)?;
    let bytes = mneme_store::payload::read_working_file(temp.path(), &published.path)
        .map_err(store_text)?;
    let working_text = need(expected.working_text, "workingText", case)?;
    if bytes.as_deref() != Some(working_text.as_bytes()) {
        return Err("an external edit was overwritten by publication".to_owned());
    }
    let committed_text = need(expected.committed_text, "committedText", case)?;
    let digest = mneme_core::ContentDigest::of_source_bytes(committed_text.as_bytes());
    let retained = mneme_store::payload::read(temp.path(), digest).map_err(store_text)?;
    if retained != committed_text.as_bytes() {
        return Err("the committed publication payload was not retained".to_owned());
    }
    Ok(())
}

fn path_escape(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let scope = scope()?;
    let (_temp, mut workspace) = fresh(Box::new(mneme_store::NoFaults))?;
    let base = workspace.current_revision().map_err(store_text)?;
    let result = workspace.commit(command(&scope, base, "escape", case_bodies(root, case)?));
    match result {
        Ok(_) => Err("fixture requires the escaping publication to be refused".to_owned()),
        Err(error) => {
            rejects_with(case, &error)?;
            if workspace.current_revision().map_err(store_text)? != base {
                return Err("a refused publication advanced the revision".to_owned());
            }
            Ok(())
        }
    }
}

fn symlink_escape(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let scope = scope()?;
    let expected = outcome(case)?;
    let (temp, mut workspace) = fresh(Box::new(mneme_store::NoFaults))?;
    let outside = temp.path().join("outside");
    std::fs::create_dir(&outside).map_err(|error| error.to_string())?;
    let working = temp.path().join("working");
    std::fs::create_dir_all(&working).map_err(|error| error.to_string())?;
    std::os::unix::fs::symlink(&outside, working.join("link"))
        .map_err(|error| error.to_string())?;
    let base = workspace.current_revision().map_err(store_text)?;
    let committed = workspace
        .commit(command(
            &scope,
            base,
            "symlink-escape",
            case_bodies(root, case)?,
        ))
        .map_err(store_text)?;
    expect_states(&committed.publications, case)?;
    let outside_entries = expected
        .outside_entries
        .ok_or_else(|| format!("fixture case {} is missing outsideEntries", case.id))?;
    let entries = std::fs::read_dir(&outside)
        .map_err(|error| error.to_string())?
        .count();
    if entries != outside_entries {
        return Err(format!(
            "fixture expects {outside_entries} entries outside the workspace, production created {entries}"
        ));
    }
    if working.join("link").join("newdir").exists() {
        return Err("a publication created a directory below a symbolic link".to_owned());
    }
    Ok(())
}

fn barrier_suppresses_publication(
    root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let scope = scope()?;
    let expected = outcome(case)?;
    let (temp, mut workspace) = fresh(Box::new(mneme_store::FaultAt(
        mneme_store::FaultPoint::AfterCommit,
    )))?;
    let base = workspace.current_revision().map_err(store_text)?;
    let result = workspace.commit(command(
        &scope,
        base,
        "pending-publication",
        case_bodies(root, case)?,
    ));
    match result {
        Ok(_) => return Err("the injected fault was not observed".to_owned()),
        Err(error) => rejects_with(case, &error)?,
    }
    workspace
        .advance_eligibility_barrier()
        .map_err(store_text)?;
    let outcomes = workspace.publish_pending().map_err(store_text)?;
    let suppressed = need(
        expected.suppressed_publications,
        "suppressedPublications",
        case,
    )?;
    let observed = outcomes
        .iter()
        .filter(|outcome| outcome.state == mneme_store::PublicationState::Suppressed)
        .count();
    if observed != suppressed {
        return Err(format!(
            "fixture expects {suppressed} suppressed publications, production reports {observed}"
        ));
    }
    if let Some(publication) = publications(root, case)?.first() {
        let bytes = mneme_store::payload::read_working_file(temp.path(), &publication.path)
            .map_err(store_text)?;
        if bytes.is_some() {
            return Err("a suppressed publication wrote its file".to_owned());
        }
    }
    Ok(())
}

fn pinned_read_rejected(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let scope = scope()?;
    let (_temp, mut workspace) = fresh(Box::new(mneme_store::NoFaults))?;
    let base = workspace.current_revision().map_err(store_text)?;
    workspace
        .commit(command(
            &scope,
            base,
            "pinned",
            bodies(drafts(root, case)?, source_blobs(root, case)?, Vec::new()),
        ))
        .map_err(store_text)?;
    let pinned = workspace.snapshot().map_err(store_text)?;
    workspace
        .advance_eligibility_barrier()
        .map_err(store_text)?;
    match workspace.snapshot_at(pinned.revision, Some(pinned.eligibility_generation)) {
        Ok(_) => Err("fixture requires the pinned read to be refused".to_owned()),
        Err(error) => rejects_with(case, &error),
    }
}

fn load_and_run(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
    suite: &str,
    capability: &str,
    scenarios: &[Scenario],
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
        outcomes.reserve(cases.len() + scenarios.len());
        for case in cases {
            let Some(scenario) = scenarios.iter().find(|scenario| scenario.id == case.id) else {
                outcomes.push(crate::summary::CaseOutcome::failed(
                    &case.id,
                    format!("no scenario is declared for case id {:?}", case.id),
                ));
                continue;
            };
            if case.expect != scenario.expect {
                outcomes.push(crate::summary::CaseOutcome::failed(
                    &case.id,
                    format!(
                        "fixture declares expectation {:?} but this case implements {:?}",
                        case.expect, scenario.expect
                    ),
                ));
                continue;
            }
            seen.insert(scenario.id);
            outcomes.push(crate::suites::finish(&case, (scenario.run)(root, &case)));
        }
    }
    // One failure row per declared scenario at most: reserve before the loop so
    // the collection cannot grow past the declared scenario count.
    outcomes.reserve(scenarios.len());
    for scenario in scenarios {
        if !seen.contains(scenario.id) {
            outcomes.push(crate::summary::CaseOutcome::failed(
                scenario.id,
                "no fixture case implements this declared scenario".to_owned(),
            ));
        }
    }
    Ok(crate::summary::SuiteOutcome::from_cases(
        suite, capability, outcomes,
    ))
}

/// Commit contract suite.
pub fn commit(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "workspace/commit",
        "workspace-transactions",
        COMMIT,
    )
}

/// Idempotency suite.
pub fn idempotency(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "workspace/idempotency",
        "workspace-transactions",
        IDEMPOTENCY,
    )
}

/// Recovery suite.
pub fn recovery(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "workspace/recovery",
        "workspace-transactions",
        RECOVERY,
    )
}

/// Publication suite.
pub fn publication(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "workspace/publication",
        "workspace-transactions",
        PUBLICATION,
    )
}

/// Eligibility barrier suite.
pub fn barriers(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "workspace/barriers",
        "workspace-transactions",
        BARRIERS,
    )
}
