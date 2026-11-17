//! Prolog capability, bounded-execution, and proposal conformance suites.
//!
//! Cases that need a real engine read the engine path from
//! `MNEME_SCRYER_PROLOG` and are reported `skipped` (never `passed`) when it is
//! not configured. Worker containment is exercised with a controlled engine that
//! `exec`s its final command, and every containment case asserts that no process
//! the worker started outlives the reported outcome.

/// What one case observed.
enum CaseRun {
    /// The case ran and its assertions held.
    Passed,
    /// A prerequisite is absent on this host, so the case did not run.
    Skipped(String),
}

type CaseCheck = Result<CaseRun, String>;

/// The retained text of the one source every seeded claim cites.
const SOURCE_TEXT: &str = "The Cedar project uses SQLite for its revision manifest.";

fn scope() -> Result<mneme_core::ScopeId, String> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar")
        .map_err(|error| format!("invalid fixture scope: {error}"))
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn store_text(error: mneme_store::Failure) -> String {
    error.to_string()
}

fn memory_text(error: mneme_memory::EvidenceError) -> String {
    error.to_string()
}

fn response_text(error: mneme_recall::QueryError) -> String {
    error.to_string()
}

fn capability_text(error: mneme_prolog::CapabilityError) -> String {
    error.to_string()
}

/// The stable lower-case name of one execution status.
fn status_name(status: mneme_prolog::ExecutionStatus) -> &'static str {
    match status {
        mneme_prolog::ExecutionStatus::Complete => "complete",
        mneme_prolog::ExecutionStatus::Partial => "partial",
        mneme_prolog::ExecutionStatus::Timeout => "timeout",
        mneme_prolog::ExecutionStatus::Cancelled => "cancelled",
        mneme_prolog::ExecutionStatus::Failed => "failed",
        mneme_prolog::ExecutionStatus::Disabled => "disabled",
    }
}

/// One request sealed against the image it may search.
fn with_digest(
    mut request: mneme_prolog::Request,
    image: &mneme_prolog::snapshot::InputImage,
) -> mneme_prolog::Request {
    request.image_digest = image.context.image_digest.clone();
    request
}

/// The configured engine, or the skip reason when none is configured.
#[allow(unknown_lints, ambient_env)] // the engine path is this suite's configuration boundary
fn engine() -> Result<std::path::PathBuf, String> {
    match std::env::var_os("MNEME_SCRYER_PROLOG") {
        Some(path) if !path.is_empty() => Ok(std::path::PathBuf::from(path)),
        _ => Err(
            "MNEME_SCRYER_PROLOG is not set: no Prolog engine is configured on this host"
                .to_owned(),
        ),
    }
}

fn metadata() -> mneme_prolog::CapabilityMetadata {
    mneme_prolog::CapabilityMetadata {
        adapter_version: "1".to_owned(),
        profile: "positive-minimal/v1".to_owned(),
        engine: Some(mneme_prolog::EngineIdentity {
            name: "scryer".to_owned(),
            version: "0.10.0".to_owned(),
            source_revision: "pinned".to_owned(),
        }),
        state: mneme_prolog::CapabilityState::Enabled,
        features: std::collections::BTreeSet::from([mneme_prolog::Feature::PositiveQuery]),
        allowed_predicates: std::collections::BTreeSet::from([
            "assertion".to_owned(),
            "relation".to_owned(),
        ]),
        limits: mneme_prolog::ProfileLimits {
            max_time_ms: 5_000,
            max_solutions: 8,
            max_output_bytes: 65_536,
            max_term_depth: 8,
            max_rule_count: 4,
        },
        terms: mneme_prolog::TermProfile {
            max_depth: 8,
            max_collection: 16,
            references_allowed: false,
        },
    }
}

fn image_goal() -> mneme_prolog::Atom {
    mneme_prolog::Atom {
        predicate: mneme_prolog::ASSERTION_RELATION.to_owned(),
        terms: vec![
            mneme_prolog::Term::String("deployment".to_owned()),
            mneme_prolog::Term::Variable("Subject".to_owned()),
            mneme_prolog::Term::Variable("Value".to_owned()),
        ],
    }
}

fn request(
    revision: mneme_core::WorkspaceRevisionId,
    generation: u64,
    goal: mneme_prolog::Atom,
    max_time_ms: u64,
    max_solutions: usize,
) -> Result<mneme_prolog::Request, String> {
    Ok(mneme_prolog::Request {
        actor: "evaluation-runner".to_owned(),
        scope: scope()?,
        revision,
        eligibility_generation: generation,
        image_digest: String::new(),
        mode: mneme_prolog::QueryMode::Enumerate,
        variables: mneme_prolog::goal_variables(&goal)
            .into_iter()
            .map(|name| mneme_prolog::QueryVariable {
                name,
                role: mneme_prolog::VariableRole::Output,
            })
            .collect(),
        goal,
        rules: Vec::new(),
        assumptions: Vec::new(),
        features: std::collections::BTreeSet::from([mneme_prolog::Feature::PositiveQuery]),
        limits: mneme_prolog::RequestLimits {
            max_time_ms,
            max_solutions,
            max_output_bytes: 65_536,
        },
    })
}

fn enumerated_solutions(
    outcome: &mneme_prolog::Outcome,
) -> Result<&[mneme_prolog::Solution], String> {
    match &outcome.result {
        mneme_prolog::QueryResult::Enumerate { solutions } => Ok(solutions),
        mneme_prolog::QueryResult::GroundTest { .. } => {
            Err("enumeration returned a different query result shape".to_owned())
        }
        mneme_prolog::QueryResult::FindOne { .. } => {
            Err("enumeration returned a different query result shape".to_owned())
        }
        mneme_prolog::QueryResult::Collect { .. } => {
            Err("enumeration returned a different query result shape".to_owned())
        }
    }
}

/// An image with the canonical facts supplied, sealed over their content.
fn sealed_image(
    revision: mneme_core::WorkspaceRevisionId,
    generation: u64,
    canonical: Vec<mneme_prolog::snapshot::CanonicalFact>,
    relations: Vec<mneme_prolog::snapshot::SelectedRelation>,
) -> Result<mneme_prolog::snapshot::InputImage, String> {
    let mut image = mneme_prolog::snapshot::InputImage {
        context: mneme_prolog::SearchContext {
            revision,
            scope: scope()?,
            eligibility_generation: generation,
            image_digest: String::new(),
            profile: "positive-minimal/v1".to_owned(),
            rule_versions: std::collections::BTreeMap::new(),
        },
        canonical,
        relations,
        coverage: mneme_prolog::InputCoverage {
            complete: true,
            reason: None,
        },
    };
    image.seal();
    Ok(image)
}

/// A canonical fact naming one accepted claim.
fn canonical_fact(
    record: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
    subject: mneme_core::RecordId,
    value: &str,
) -> Result<mneme_prolog::snapshot::CanonicalFact, String> {
    Ok(mneme_prolog::snapshot::CanonicalFact {
        record_id: record,
        revision_id: revision,
        scope: scope()?,
        subject,
        predicate: "deployment".to_owned(),
        value: mneme_core::Value::string(value),
        valid_time: mneme_core::ValidTime::always(),
    })
}

struct WorkspaceFixture {
    _temp: tempfile::TempDir,
    workspace: mneme_store::Workspace,
}

/// The identities one seeded accepted claim is built from.
struct ClaimSeed {
    assertion: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
    evidence: mneme_core::RecordId,
    evidence_revision: mneme_core::RevisionId,
    decision: mneme_core::RecordId,
    decision_revision: mneme_core::RevisionId,
    accepted_revision: mneme_core::RevisionId,
    subject: mneme_core::RecordId,
    value: &'static str,
}

/// The evidence and proposed-assertion records one seeded claim commits.
fn claim_records(
    seed: &ClaimSeed,
    scope: &mneme_core::ScopeId,
) -> Result<(mneme_store::RecordDraft, mneme_store::RecordDraft), String> {
    let span_end = u64::try_from(SOURCE_TEXT.len())
        .map_err(|_| "fixture text is too long".to_owned())?
        .checked_sub(1)
        .ok_or_else(|| "fixture text is empty".to_owned())?;
    let evidence_record = mneme_memory::build_evidence(
        seed.evidence,
        seed.evidence_revision,
        scope,
        mneme_memory::EvidenceOptions {
            assertion: seed.assertion,
            source: rid(0x20),
            source_revision: rev(0x21),
            span: Some(mneme_core::SourceSpan::new(0, span_end).map_err(|error| error.to_owned())?),
            anchor: Some("deployment"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let proposed = mneme_memory::build_proposed_assertion(
        seed.assertion,
        seed.revision,
        scope,
        mneme_memory::ProposedAssertionOptions {
            subject: seed.subject,
            predicate: "deployment",
            value: mneme_core::Value::string(seed.value),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "author",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[mneme_core::Reference::local(
                seed.evidence,
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    Ok((evidence_record, proposed))
}

fn workspace_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::FixedClock::new(
            mneme_core::Timestamp::from_nanos(1_000),
        )),
        Box::new(mneme_store::NoFaults),
    )
}

impl WorkspaceFixture {
    /// One committed workspace: an entity, a source, and two accepted claims.
    fn new() -> Result<Self, String> {
        let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
        let workspace =
            mneme_store::Workspace::create(temp.path(), workspace_config()).map_err(store_text)?;
        let mut fixture = WorkspaceFixture {
            _temp: temp,
            workspace,
        };
        fixture.seed()?;
        Ok(fixture)
    }

    fn current(&self) -> Result<mneme_core::WorkspaceRevisionId, String> {
        self.workspace.current_revision().map_err(store_text)
    }

    fn generation(&self) -> Result<u64, String> {
        self.workspace.eligibility_generation().map_err(store_text)
    }

    fn commit(
        &mut self,
        key: &str,
        records: Vec<mneme_store::RecordDraft>,
        blobs: Vec<mneme_store::SourceBlobDraft>,
    ) -> Result<(), String> {
        self.workspace
            .commit(mneme_store::CommitCommand {
                base: self.current()?,
                actor: "evaluation-runner".to_owned(),
                scope: scope()?,
                idempotency_key: key.to_owned(),
                records,
                source_blobs: blobs,
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .map(|_| ())
            .map_err(store_text)
    }

    fn seed(&mut self) -> Result<(), String> {
        let scope = scope()?;
        for (key, id, revision, label) in [
            ("entity-a", rid(0x10), rev(0x11), "Cedar"),
            ("entity-b", rid(0x14), rev(0x15), "Birch"),
        ] {
            self.commit(
                key,
                vec![mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: id,
                    revision_id: revision,
                    predecessor: None,
                    scope: scope.clone(),
                    payload: entity_payload(label),
                }],
                Vec::new(),
            )?;
        }
        let (source, blob) = mneme_memory::build_source(
            rid(0x20),
            rev(0x21),
            &scope,
            mneme_memory::SourceOptions {
                bytes: SOURCE_TEXT.as_bytes(),
                media_type: "text/plain",
                entity: Some(rid(0x10)),
                path_hint: Some("docs/cedar.txt"),
            },
        )
        .map_err(memory_text)?;
        self.commit("source", vec![source], vec![blob])?;
        self.add_claim(ClaimSeed {
            assertion: rid(0x40),
            revision: rev(0x41),
            evidence: rid(0x30),
            evidence_revision: rev(0x31),
            decision: rid(0x50),
            decision_revision: rev(0x51),
            accepted_revision: rev(0x42),
            subject: rid(0x10),
            value: "SQLite",
        })?;
        self.add_claim(ClaimSeed {
            assertion: rid(0x44),
            revision: rev(0x45),
            evidence: rid(0x34),
            evidence_revision: rev(0x35),
            decision: rid(0x54),
            decision_revision: rev(0x55),
            accepted_revision: rev(0x46),
            subject: rid(0x14),
            value: "PostgreSQL",
        })
    }

    fn add_claim(&mut self, seed: ClaimSeed) -> Result<(), String> {
        let scope = scope()?;
        let (evidence_record, proposed) = claim_records(&seed, &scope)?;
        self.commit(
            &format!("claim-{}", seed.assertion.to_hex()),
            vec![evidence_record, proposed],
            Vec::new(),
        )?;
        let decision_record = mneme_memory::build_decision(
            seed.decision,
            seed.decision_revision,
            &scope,
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::Acceptance,
                target: seed.assertion,
                actor: "evaluation-runner",
                policy: "prolog-policy/v1",
                input_revision: self.current()?,
                outcome: "accepted",
                rationale: "prolog fixture",
                evidence: &[],
                related: &[],
            },
        );
        let current = self
            .workspace
            .record_revisions(seed.assertion)
            .map_err(store_text)?
            .into_iter()
            .next_back()
            .ok_or_else(|| "the fixture claim has no revision".to_owned())?;
        let accepted = mneme_memory::build_assertion_revision(
            &current,
            seed.accepted_revision,
            mneme_core::Lifecycle::Accepted,
            mneme_core::Reference::local(seed.decision, mneme_core::RecordKind::Decision),
            None,
        );
        self.commit(
            &format!("accept-{}", seed.assertion.to_hex()),
            vec![decision_record, accepted],
            Vec::new(),
        )
    }

    fn add_entity(&mut self, id: mneme_core::RecordId, label: &str) -> Result<(), String> {
        let revision = rev(id.as_bytes()[0].wrapping_add(0x20));
        self.commit(
            &format!("entity-{}", id.to_hex()),
            vec![mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Entity,
                record_id: id,
                revision_id: revision,
                predecessor: None,
                scope: scope()?,
                payload: entity_payload(label),
            }],
            Vec::new(),
        )
    }

    /// The canonical facts of every accepted claim in the view.
    fn canonical_facts(&mut self) -> Result<Vec<mneme_prolog::snapshot::CanonicalFact>, String> {
        let view = mneme_memory::Engine::new(&mut self.workspace, mneme_memory::Access::Operator)
            .view()
            .map_err(memory_text)?;
        let assertions = view.assertions().map_err(memory_text)?;
        let mut facts = Vec::with_capacity(assertions.len());
        for assertion in assertions {
            facts.push(mneme_prolog::snapshot::CanonicalFact {
                record_id: assertion.record.record_id,
                revision_id: assertion.record.revision_id,
                scope: assertion.record.scope.clone(),
                subject: assertion.subject,
                predicate: assertion.predicate.clone(),
                value: assertion.value.clone(),
                valid_time: assertion.valid_time,
            });
        }
        if facts.is_empty() {
            return Err("the fixture workspace holds no accepted claim".to_owned());
        }
        Ok(facts)
    }

    /// The number of recalled candidates for one query.
    fn recall_count(&mut self, query: &str) -> Result<usize, String> {
        let revision = self.current()?;
        let request = mneme_recall::Request::lexical(
            "evaluation-runner",
            scope()?,
            revision,
            mneme_core::Timestamp::from_nanos(2_000),
            query,
        );
        let response = mneme_recall::Service::new(&mut self.workspace)
            .recall(request)
            .map_err(response_text)?;
        Ok(response.candidates.len())
    }
}

fn entity_payload(label: &str) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol("project"),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(label.to_owned()),
        ),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::dictionary([]),
        ),
    ])
}

/// One controlled engine that records its own pid and then `exec`s a command.
///
/// `exec` keeps the recorded pid valid, so a case can prove that the process the
/// worker started has exited rather than only that the direct child is gone.
///
/// The script runs once with `--warm` before any timed case uses it: macOS
/// assesses a newly written executable on its first exec (127 to 219 ms
/// measured on an Apple Silicon Mac, about 5 ms afterwards), which would
/// otherwise let a 100 ms wall limit stop the stub before it records its pid.
struct StubEngine {
    _temp: tempfile::TempDir,
    engine: std::path::PathBuf,
    pid_file: std::path::PathBuf,
}

fn stub_engine(command: &str) -> Result<StubEngine, String> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let engine = temp.path().join("stub-engine");
    let pid_file = temp.path().join("worker.pid");
    std::fs::write(
        &engine,
        format!(
            "#!/bin/sh\n[ \"$1\" = --warm ] && exit 0\necho $$ > \"{}\"\nexec {command}\n",
            pid_file.display()
        ),
    )
    .map_err(|error| error.to_string())?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&engine, std::fs::Permissions::from_mode(0o755))
        .map_err(|error| error.to_string())?;
    let warmed = std::process::Command::new(&engine)
        .arg("--warm")
        .status()
        .map_err(|error| format!("cannot warm the stub engine: {error}"))?;
    if !warmed.success() {
        return Err(format!("the stub engine's warm-up run failed: {warmed}"));
    }
    if pid_file.exists() {
        return Err("the stub engine's warm-up run recorded a pid".to_owned());
    }
    Ok(StubEngine {
        _temp: temp,
        engine,
        pid_file,
    })
}

/// The pid the stub recorded, once its process started.
fn recorded_pid(stub: &StubEngine) -> Result<String, String> {
    for _ in 0..500 {
        if let Ok(text) = std::fs::read_to_string(&stub.pid_file) {
            let pid = text.trim();
            if !pid.is_empty() {
                return Ok(pid.to_owned());
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    Err("the stub engine never recorded its pid".to_owned())
}

/// Whether a process with this pid still exists.
///
/// Asked of the kernel directly: a shell without a `kill` builtin would
/// report every process as gone.
fn process_alive(process: rustix::process::Pid) -> bool {
    // Only "no such process" means the process is gone; a permission error
    // still names a live process.
    rustix::process::test_kill_process(process) != Err(rustix::io::Errno::SRCH)
}

/// Assert that the worker's process stopped before the outcome was reported.
fn assert_stopped(pid: &str) -> Result<(), String> {
    let process = pid
        .parse::<i32>()
        .ok()
        .filter(|raw| *raw > 0)
        .and_then(rustix::process::Pid::from_raw)
        .ok_or_else(|| format!("the stub engine recorded an invalid pid {pid:?}"))?;
    for _ in 0..200 {
        if !process_alive(process) {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    Err(format!(
        "the worker process {pid} outlived the reported outcome"
    ))
}

fn worker_limits(max_wall_ms: u64) -> mneme_prolog::process::WorkerLimits {
    mneme_prolog::process::WorkerLimits {
        max_wall_ms,
        max_output_bytes: 65_536,
    }
}

/// The bounded timed request that searches one sealed image.
fn sealed_timed_request(
    revision: mneme_core::WorkspaceRevisionId,
    generation: u64,
    image: &mneme_prolog::snapshot::InputImage,
    case: &crate::cases::Case,
    expectation: &serde_json::Value,
) -> Result<mneme_prolog::Request, String> {
    let max_time_ms =
        crate::suites::datalog::expected_count(expectation, "request-max-time-ms", case)?;
    let max_time_ms = u64::try_from(max_time_ms)
        .map_err(|_| "the fixture time budget is too large".to_owned())?;
    let max_solutions = crate::suites::datalog::expected_count(expectation, "max-solutions", case)?;
    Ok(with_digest(
        request(
            revision,
            generation,
            image_goal(),
            max_time_ms,
            max_solutions,
        )?,
        image,
    ))
}

fn disabled_capability(case: &crate::cases::Case) -> CaseCheck {
    let expectation = crate::suites::datalog::expectation(case)?;
    let status = crate::suites::datalog::expected_text(expectation, "status", case)?;
    if status != "disabled" {
        return Err(format!("the fixture names status {status:?}"));
    }
    let mut fixture = WorkspaceFixture::new()?;
    let before = fixture.recall_count("SQLite")?;
    if before < crate::suites::datalog::expected_count(expectation, "minimum-candidates", case)? {
        return Err("the baseline recall returned no candidates".to_owned());
    }
    let reason = crate::suites::datalog::expected_text(expectation, "reason", case)?;
    let disabled = mneme_prolog::CapabilityMetadata::disabled(reason);
    let error = match disabled.ensure_request(&request(
        fixture.current()?,
        fixture.generation()?,
        image_goal(),
        500,
        4,
    )?) {
        Ok(()) => return Err("a disabled capability accepted a request".to_owned()),
        Err(error) => error,
    };
    if !matches!(error, mneme_prolog::CapabilityError::Unavailable { .. }) {
        return Err(format!("a disabled capability reported {error}"));
    }
    // Recall and commit stay usable while Prolog is disabled.
    let after = fixture.recall_count("SQLite")?;
    if after < before {
        return Err("the baseline recall degraded while Prolog was disabled".to_owned());
    }
    let revision = fixture.current()?;
    fixture.add_entity(rid(0x60), "Later")?;
    if fixture.current()? == revision {
        return Err("a commit did not advance the workspace".to_owned());
    }
    Ok(CaseRun::Passed)
}

fn allowlist_terms(case: &crate::cases::Case) -> CaseCheck {
    let expectation = crate::suites::datalog::expectation(case)?;
    let metadata = metadata();
    metadata
        .validate()
        .map_err(|error| format!("the enabled fixture metadata is invalid: {error}"))?;
    let mut base = request(fixture_revision(), 0, image_goal(), 500, 4)?;
    base.image_digest = "sha256:control".to_owned();
    metadata
        .ensure_request(&base)
        .map_err(|error| format!("the valid control request was refused: {error}"))?;
    let disallowed = crate::suites::datalog::expected_text(expectation, "disallowed-error", case)?;
    let mut effectful = base.clone();
    effectful.goal.predicate = "open".to_owned();
    check_error(
        metadata.ensure_request(&effectful),
        &disallowed,
        "an effectful goal",
    )?;
    let invalid = crate::suites::datalog::expected_text(expectation, "invalid-error", case)?;
    let mut unsafe_symbol = base.clone();
    unsafe_symbol.goal.predicate = "assertion".to_owned();
    unsafe_symbol.goal.terms = vec![
        mneme_prolog::Term::String("deployment".to_owned()),
        mneme_prolog::Term::Symbol("a), consult(other_file".to_owned()),
        mneme_prolog::Term::Variable("Value".to_owned()),
    ];
    check_error(
        metadata.ensure_request(&unsafe_symbol),
        &invalid,
        "an unsafe symbol",
    )?;
    let limit = crate::suites::datalog::expected_text(expectation, "limit-error", case)?;
    let mut deep = base.clone();
    let mut nested = mneme_prolog::Term::Integer(1);
    for _ in 0..16 {
        nested = mneme_prolog::Term::List(vec![nested]);
    }
    deep.goal.terms = vec![
        mneme_prolog::Term::String("deployment".to_owned()),
        nested,
        mneme_prolog::Term::Variable("Value".to_owned()),
    ];
    check_error(metadata.ensure_request(&deep), &limit, "an oversized term")?;
    let mut rules = base.clone();
    rules.rules = (0..8)
        .map(|index| mneme_prolog::Rule {
            id: format!("rule-{index}"),
            version: "1".to_owned(),
            head: mneme_prolog::Atom {
                predicate: "path".to_owned(),
                terms: vec![mneme_prolog::Term::Variable("X".to_owned())],
            },
            body: vec![mneme_prolog::Literal::Positive(mneme_prolog::Atom {
                predicate: "assertion".to_owned(),
                terms: vec![
                    mneme_prolog::Term::Variable("X".to_owned()),
                    mneme_prolog::Term::Variable("X".to_owned()),
                ],
            })],
        })
        .collect();
    check_error(
        metadata.ensure_request(&rules),
        &limit,
        "a rule count above the profile",
    )?;
    Ok(CaseRun::Passed)
}

fn fixture_revision() -> mneme_core::WorkspaceRevisionId {
    mneme_core::WorkspaceRevisionId::from_bytes([0xb0; 16])
}

fn check_error(
    result: Result<(), mneme_prolog::CapabilityError>,
    expected: &str,
    subject: &str,
) -> Result<(), String> {
    let error = match result {
        Ok(()) => return Err(format!("{subject} was accepted")),
        Err(error) => error,
    };
    let observed = match &error {
        mneme_prolog::CapabilityError::Unavailable { .. } => "unavailable",
        mneme_prolog::CapabilityError::UnsupportedFeature(_) => "unsupported-feature",
        mneme_prolog::CapabilityError::DisallowedPredicate(_) => "disallowed-predicate",
        mneme_prolog::CapabilityError::InvalidMetadata(_) => "invalid-metadata",
        mneme_prolog::CapabilityError::LimitExceeded(_) => "limit-exceeded",
        mneme_prolog::CapabilityError::InvalidRequest(_) => "invalid-request",
    };
    if observed != expected {
        return Err(format!(
            "{subject} was refused as {observed}, expected {expected}: {error}"
        ));
    }
    Ok(())
}

fn mixed_revision_image(case: &crate::cases::Case) -> CaseCheck {
    let expectation = crate::suites::datalog::expectation(case)?;
    let stub = stub_engine("/bin/sh -c 'while :; do :; done'")?;
    let image = sealed_image(
        fixture_revision(),
        1,
        vec![canonical_fact(rid(0x40), rev(0x42), rid(0x10), "SQLite")?],
        Vec::new(),
    )?;
    let mut request = request(fixture_revision(), 1, image_goal(), 500, 4)?;
    request.image_digest = "sha256:not-the-image".to_owned();
    let error = match mneme_prolog::run_query(
        &stub.engine,
        &metadata(),
        &image,
        &request,
        &mneme_prolog::process::WorkerControl::new(),
        worker_limits(500),
    ) {
        Ok(outcome) => {
            return Err(format!(
                "a mismatched image was searched: {:?}",
                outcome.status
            ));
        }
        Err(error) => error,
    };
    if !matches!(error, mneme_prolog::CapabilityError::InvalidRequest(_)) {
        return Err(format!("a mismatched image reported {error}"));
    }
    if crate::suites::datalog::expected_flag(expectation, "before-spawn", case)?
        && stub.pid_file.exists()
    {
        return Err("a mismatched image started a process".to_owned());
    }
    Ok(CaseRun::Passed)
}

fn cross_engine_callback(case: &crate::cases::Case) -> CaseCheck {
    let expectation = crate::suites::datalog::expectation(case)?;
    let predicate = crate::suites::datalog::expected_text(expectation, "predicate", case)?;
    // Metadata may never advertise a cross-engine predicate.
    let mut advertising = metadata();
    advertising.allowed_predicates.insert(predicate.clone());
    let metadata_error =
        crate::suites::datalog::expected_text(expectation, "metadata-error", case)?;
    check_error(
        advertising.validate(),
        &metadata_error,
        "an advertised cross-engine predicate",
    )?;
    // Nor may a validated profile accept a request that names one, even when a
    // caller adds it to the allow-list afterwards: the guard is the predicate
    // itself, not the allow-list.
    let mut widened = metadata();
    widened.allowed_predicates.insert(predicate.clone());
    let mut request = request(fixture_revision(), 0, image_goal(), 500, 4)?;
    request.image_digest = "sha256:control".to_owned();
    request.goal.predicate = predicate.clone();
    let request_error = crate::suites::datalog::expected_text(expectation, "request-error", case)?;
    check_error(
        widened.ensure_request(&request),
        &request_error,
        "a cross-engine request",
    )?;
    Ok(CaseRun::Passed)
}

fn single_fact_image() -> Result<mneme_prolog::snapshot::InputImage, String> {
    sealed_image(
        fixture_revision(),
        1,
        vec![canonical_fact(rid(0x40), rev(0x42), rid(0x10), "SQLite")?],
        Vec::new(),
    )
}

fn worker_timeout(case: &crate::cases::Case) -> CaseCheck {
    let expectation = crate::suites::datalog::expectation(case)?;
    let stub = stub_engine("/bin/sh -c 'while :; do :; done'")?;
    let image = single_fact_image()?;
    let request = sealed_timed_request(fixture_revision(), 1, &image, case, expectation)?;
    let outcome = mneme_prolog::run_query(
        &stub.engine,
        &metadata(),
        &image,
        &request,
        &mneme_prolog::process::WorkerControl::new(),
        worker_limits(crate::suites::datalog::expected_u64(
            expectation,
            "worker-max-wall-ms",
            case,
        )?),
    )
    .map_err(capability_text)?;
    let status = crate::suites::datalog::expected_text(expectation, "status", case)?;
    if status_name(outcome.status) != status {
        return Err(format!(
            "the timeout case reported status {:?}, expected {status}",
            status_name(outcome.status)
        ));
    }
    if outcome.exhaustive || !enumerated_solutions(&outcome)?.is_empty() {
        return Err("a timed-out worker produced an answer".to_owned());
    }
    let reason = crate::suites::datalog::expected_text(expectation, "reason-contains", case)?;
    if !outcome
        .reason
        .as_deref()
        .is_some_and(|detail| detail.contains(&reason))
    {
        return Err(format!("the timeout reason does not name {reason:?}"));
    }
    let pid = recorded_pid(&stub)?;
    assert_stopped(&pid)?;
    Ok(CaseRun::Passed)
}

fn worker_cancellation(case: &crate::cases::Case) -> CaseCheck {
    let expectation = crate::suites::datalog::expectation(case)?;
    let stub = stub_engine("/bin/sh -c 'while :; do :; done'")?;
    let image = single_fact_image()?;
    let request = sealed_timed_request(fixture_revision(), 1, &image, case, expectation)?;
    let control = mneme_prolog::process::WorkerControl::new();
    let canceller = {
        let control = control.clone();
        let pid_file = stub.pid_file.clone();
        std::thread::spawn(move || {
            for _ in 0..1_000 {
                if pid_file.is_file() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            // Cancel only after the worker's own process exists.
            control.cancel();
        })
    };
    let outcome = mneme_prolog::run_query(
        &stub.engine,
        &metadata(),
        &image,
        &request,
        &control,
        worker_limits(crate::suites::datalog::expected_u64(
            expectation,
            "worker-max-wall-ms",
            case,
        )?),
    )
    .map_err(capability_text)?;
    canceller
        .join()
        .map_err(|_| "the cancelling thread panicked".to_owned())?;
    let status = crate::suites::datalog::expected_text(expectation, "status", case)?;
    if status_name(outcome.status) != status {
        return Err(format!(
            "the cancellation case reported status {:?}, expected {status}",
            status_name(outcome.status)
        ));
    }
    if outcome.exhaustive || !enumerated_solutions(&outcome)?.is_empty() {
        return Err("a cancelled worker produced an answer".to_owned());
    }
    let pid = recorded_pid(&stub)?;
    assert_stopped(&pid)?;
    Ok(CaseRun::Passed)
}

fn baseline_during_worker(case: &crate::cases::Case) -> CaseCheck {
    let expectation = crate::suites::datalog::expectation(case)?;
    let stub = stub_engine("/bin/sh -c 'while :; do :; done'")?;
    let image = single_fact_image()?;
    let request = sealed_timed_request(fixture_revision(), 1, &image, case, expectation)?;
    let mut fixture = WorkspaceFixture::new()?;
    let worker_max_wall_ms =
        crate::suites::datalog::expected_u64(expectation, "worker-max-wall-ms", case)?;
    // The worker sends exactly one message (its recorded pid), so a capacity of
    // one can never block it; the reader waits with a timeout before joining.
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    let worker = std::thread::spawn(move || {
        let outcome = mneme_prolog::run_query(
            &stub.engine,
            &metadata(),
            &image,
            &request,
            &mneme_prolog::process::WorkerControl::new(),
            worker_limits(worker_max_wall_ms),
        );
        let pid = recorded_pid(&stub).ok();
        // A closed channel means the reader already gave up: its receive-side
        // timeout is the reported failure, so the notification is best-effort.
        sender.send(pid).unwrap_or(());
        outcome.map(|outcome| status_name(outcome.status).to_owned())
    });
    // The pid proves the worker's process is running before the baseline work
    // starts, so the recall and the commit really overlap the search.
    let pid = receiver
        .recv_timeout(std::time::Duration::from_secs(5))
        .map_err(|_| "the worker never started".to_owned())?
        .ok_or_else(|| "the worker recorded no pid".to_owned())?;
    let before = fixture.recall_count("SQLite")?;
    if before < crate::suites::datalog::expected_count(expectation, "minimum-candidates", case)? {
        return Err("recall failed while a worker was running".to_owned());
    }
    let revision = fixture.current()?;
    fixture.add_entity(rid(0x70), "DuringQuery")?;
    if fixture.current()? == revision {
        return Err("a commit during a running worker was refused".to_owned());
    }
    let status = worker
        .join()
        .map_err(|_| "the worker thread panicked".to_owned())?
        .map_err(capability_text)?;
    let expected = crate::suites::datalog::expected_text(expectation, "status", case)?;
    if status != expected {
        return Err(format!(
            "the worker reported {status:?}, expected {expected}"
        ));
    }
    assert_stopped(&pid)?;
    // The commit made during the search is still there and readable.
    if fixture.recall_count("SQLite")? < before {
        return Err("the commit made during the search was lost".to_owned());
    }
    Ok(CaseRun::Passed)
}

fn plan_state() -> Result<mneme_prolog::execution::PlanState, String> {
    let source = (rid(0x20), rev(0x21));
    Ok(mneme_prolog::execution::PlanState {
        scope: scope()?,
        base_revision: fixture_revision(),
        preconditions: std::collections::BTreeSet::from(["workspace-clean".to_owned()]),
        sources: std::collections::BTreeMap::from([(
            source,
            mneme_prolog::execution::PlanSourceState::Retained {
                digest: "sha256:source".to_owned(),
            },
        )]),
        forgotten: std::collections::BTreeSet::new(),
    })
}

fn plan() -> Result<mneme_prolog::PlanProposal, String> {
    let source = (rid(0x20), rev(0x21));
    Ok(mneme_prolog::PlanProposal {
        id: "plan-1".to_owned(),
        base_revision: fixture_revision(),
        scope: scope()?,
        actions: vec![mneme_prolog::PlanAction {
            action: "write-file".to_owned(),
            parameters: std::collections::BTreeMap::new(),
        }],
        preconditions: Vec::new(),
        assumptions: std::collections::BTreeSet::new(),
        evidence: vec![mneme_prolog::Premise {
            record_id: source.0,
            revision_id: source.1,
            span: None,
            derivation: None,
            ancestry_roots: std::collections::BTreeSet::from([source]),
            availability: mneme_prolog::PremiseAvailability::Retained,
        }],
        expected_effects: vec!["file-created".to_owned()],
    })
}

fn plan_command(
    state: &mneme_prolog::execution::PlanState,
) -> mneme_prolog::execution::PlanAcceptanceCommand {
    mneme_prolog::execution::PlanAcceptanceCommand {
        idempotency_key: "accept-plan".to_owned(),
        plan_id: "plan-1".to_owned(),
        plan_revision: 1,
        expected: state.clone(),
        decision: rid(0x60),
    }
}

fn plan_registry() -> Result<mneme_prolog::execution::PlanRegistry, String> {
    let state = plan_state()?;
    let mut registry = mneme_prolog::execution::PlanRegistry::new(state.clone());
    registry.register(plan()?, 1, state)?;
    Ok(registry)
}

fn plan_acceptance(case: &crate::cases::Case) -> CaseCheck {
    let expectation = crate::suites::datalog::expectation(case)?;
    let expected = crate::suites::datalog::expected_text(expectation, "outcome", case)?;
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let path = temp.path().join("must-not-exist");
    let mut plan = plan()?;
    plan.actions[0].action = format!("write-file:{}", path.display());
    let state = plan_state()?;
    let mut registry = mneme_prolog::execution::PlanRegistry::new(state.clone());
    registry.register(plan, 1, state)?;
    let outcome = registry.accept(plan_command(&plan_state()?));
    if plan_outcome_name(&outcome) != expected || path.exists() {
        return Err(format!(
            "plan acceptance had an effect or was refused: {outcome:?}"
        ));
    }
    // Acceptance records a disposition; it never turns a plan into a committed
    // record, and the inspected plan keeps its actions.
    let inspection = registry.inspect("plan-1")?;
    if inspection.plan.actions.is_empty() || inspection.accepted.is_none() {
        return Err("the accepted plan is not inspectable".to_owned());
    }
    Ok(CaseRun::Passed)
}

/// The stable name of one plan-registry outcome.
fn plan_outcome_name(outcome: &mneme_prolog::execution::PlanOutcome) -> &'static str {
    match outcome {
        mneme_prolog::execution::PlanOutcome::Accepted { .. } => "accepted",
        mneme_prolog::execution::PlanOutcome::PriorOutcome { .. } => "prior-outcome",
        mneme_prolog::execution::PlanOutcome::Conflict { .. } => "conflict",
    }
}

/// The stable name of one plan-registry conflict kind.
fn conflict_name(kind: mneme_prolog::execution::PlanConflictKind) -> &'static str {
    match kind {
        mneme_prolog::execution::PlanConflictKind::MissingPlan => "missing-plan",
        mneme_prolog::execution::PlanConflictKind::StalePlanRevision => "stale-plan-revision",
        mneme_prolog::execution::PlanConflictKind::StaleBase => "stale-base",
        mneme_prolog::execution::PlanConflictKind::ChangedPreconditions => "changed-preconditions",
        mneme_prolog::execution::PlanConflictKind::AlteredSource => "altered-source",
        mneme_prolog::execution::PlanConflictKind::ForgottenSource => "forgotten-source",
        mneme_prolog::execution::PlanConflictKind::PrunedSource => "pruned-source",
        mneme_prolog::execution::PlanConflictKind::AlreadyDecided => "already-decided",
        mneme_prolog::execution::PlanConflictKind::IdempotencyMismatch => "idempotency-mismatch",
    }
}

fn stale_preconditions(case: &crate::cases::Case) -> CaseCheck {
    let expectation = crate::suites::datalog::expectation(case)?;
    let mut registry = plan_registry()?;
    let precondition =
        crate::suites::datalog::expected_text(expectation, "changed-precondition", case)?;
    registry.current.preconditions.insert(precondition);
    let outcome = registry.accept(plan_command(&plan_state()?));
    if outcome_conflict(&outcome).as_deref()
        != Some(crate::suites::datalog::expected_text(expectation, "conflict", case)?.as_str())
    {
        return Err(format!(
            "changed preconditions were not refused: {outcome:?}"
        ));
    }
    Ok(CaseRun::Passed)
}

fn forgotten_support(case: &crate::cases::Case) -> CaseCheck {
    let expectation = crate::suites::datalog::expectation(case)?;
    let mut registry = plan_registry()?;
    registry.current.forgotten.insert(rid(0x20));
    let outcome = registry.accept(plan_command(&plan_state()?));
    if outcome_conflict(&outcome).as_deref()
        != Some(crate::suites::datalog::expected_text(expectation, "conflict", case)?.as_str())
    {
        return Err(format!("forgotten plan support was accepted: {outcome:?}"));
    }
    Ok(CaseRun::Passed)
}

fn repeated_acceptance(case: &crate::cases::Case) -> CaseCheck {
    let expectation = crate::suites::datalog::expectation(case)?;
    let mut registry = plan_registry()?;
    let command = plan_command(&plan_state()?);
    let first = registry.accept(command.clone());
    let first_outcome = crate::suites::datalog::expected_text(expectation, "first-outcome", case)?;
    if plan_outcome_name(&first) != first_outcome {
        return Err(format!("the initial plan acceptance failed: {first:?}"));
    }
    let repeated = registry.accept(command);
    let repeated_outcome =
        crate::suites::datalog::expected_text(expectation, "repeated-outcome", case)?;
    if plan_outcome_name(&repeated) != repeated_outcome {
        return Err(format!(
            "a repeated plan acceptance was not the prior outcome: {repeated:?}"
        ));
    }
    Ok(CaseRun::Passed)
}

fn outcome_conflict(outcome: &mneme_prolog::execution::PlanOutcome) -> Option<String> {
    match outcome {
        mneme_prolog::execution::PlanOutcome::Conflict { kind, .. } => {
            Some(conflict_name(*kind).to_owned())
        }
        mneme_prolog::execution::PlanOutcome::Accepted { .. }
        | mneme_prolog::execution::PlanOutcome::PriorOutcome { .. } => None,
    }
}

fn transient_output(case: &crate::cases::Case) -> CaseCheck {
    let expectation = crate::suites::datalog::expectation(case)?;
    let engine = match engine() {
        Ok(engine) => engine,
        Err(reason) => return Ok(CaseRun::Skipped(reason)),
    };
    let mut fixture = WorkspaceFixture::new()?;
    let facts = fixture.canonical_facts()?;
    let revision = fixture.current()?;
    let generation = fixture.generation()?;
    let image = sealed_image(revision, generation, facts, Vec::new())?;
    let request = sealed_timed_request(revision, generation, &image, case, expectation)?;
    let before = fixture.current()?;
    let outcome = mneme_prolog::run_query(
        &engine,
        &metadata(),
        &image,
        &request,
        &mneme_prolog::process::WorkerControl::new(),
        worker_limits(crate::suites::datalog::expected_u64(
            expectation,
            "worker-max-wall-ms",
            case,
        )?),
    )
    .map_err(capability_text)?;
    let status = crate::suites::datalog::expected_text(expectation, "status", case)?;
    if status_name(outcome.status) != status {
        return Err(format!(
            "the query reported status {:?}, expected {status} for a goal binding {} variables: {:?}",
            status_name(outcome.status),
            mneme_prolog::goal_variables(&request.goal).len(),
            outcome.reason
        ));
    }
    let solutions = enumerated_solutions(&outcome)?;
    if solutions.len()
        < crate::suites::datalog::expected_count(expectation, "minimum-solutions", case)?
    {
        return Err(format!("the query returned {} solutions", solutions.len()));
    }
    if !outcome.proposals.is_empty() {
        return Err("the query returned canonical proposals".to_owned());
    }
    for solution in solutions {
        if !matches!(
            solution.certification,
            mneme_prolog::Certification::Uncertified { .. }
        ) {
            return Err("an engine without proof instrumentation certified a solution".to_owned());
        }
    }
    // The parsed answer is a result document, never new canonical state.
    if fixture.current()? != before {
        return Err("query output was committed to the workspace".to_owned());
    }
    if fixture.recall_count("SQLite")? == 0 {
        return Err("the canonical claim disappeared after the query".to_owned());
    }
    Ok(CaseRun::Passed)
}

fn rollback_baseline(case: &crate::cases::Case) -> CaseCheck {
    let expectation = crate::suites::datalog::expectation(case)?;
    let engine = match engine() {
        Ok(engine) => engine,
        Err(reason) => return Ok(CaseRun::Skipped(reason)),
    };
    let mut fixture = WorkspaceFixture::new()?;
    let facts = fixture.canonical_facts()?;
    let revision = fixture.current()?;
    let generation = fixture.generation()?;
    let image = sealed_image(revision, generation, facts, Vec::new())?;
    let request = sealed_timed_request(revision, generation, &image, case, expectation)?;
    let outcome = mneme_prolog::run_query(
        &engine,
        &metadata(),
        &image,
        &request,
        &mneme_prolog::process::WorkerControl::new(),
        worker_limits(crate::suites::datalog::expected_u64(
            expectation,
            "worker-max-wall-ms",
            case,
        )?),
    )
    .map_err(capability_text)?;
    let status = crate::suites::datalog::expected_text(expectation, "status", case)?;
    if status_name(outcome.status) != status
        || outcome.exhaustive
            != crate::suites::datalog::expected_flag(expectation, "exhaustive", case)?
    {
        return Err(format!(
            "a bounded search reported status {:?} and exhaustive {} for a goal binding {} variables: {:?}",
            status_name(outcome.status),
            outcome.exhaustive,
            mneme_prolog::goal_variables(&request.goal).len(),
            outcome.reason
        ));
    }
    let solutions = enumerated_solutions(&outcome)?;
    if solutions.len() != crate::suites::datalog::expected_count(expectation, "solutions", case)? {
        return Err(format!(
            "a bounded search returned {} solutions",
            solutions.len()
        ));
    }
    // The bounded search left the workspace usable and unchanged.
    let before = fixture.current()?;
    if fixture.recall_count("SQLite")?
        < crate::suites::datalog::expected_count(expectation, "minimum-candidates", case)?
    {
        return Err("recall failed after a bounded search".to_owned());
    }
    fixture.add_entity(rid(0x64), "AfterRollback")?;
    if fixture.current()? == before {
        return Err("the workspace refused a commit after a bounded search".to_owned());
    }
    Ok(CaseRun::Passed)
}

/// One declared case: the fixture id, the expectation the fixture must declare
/// for it, and the check that runs (which may report the case skipped).
struct Scenario {
    id: &'static str,
    expect: &'static str,
    run: fn(&crate::cases::Case) -> CaseCheck,
}

fn load_and_run(
    fixtures: &[crate::cases::ResolvedFixture],
    suite: &str,
    capability: &str,
    scenarios: &[Scenario],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut seen = std::collections::BTreeSet::new();
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        let cases = crate::suites::load_cases(&fixture.path, &fixture.entry.suite)?;
        outcomes.reserve(cases.len());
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
            if !seen.insert(scenario.id) {
                outcomes.push(crate::summary::CaseOutcome::failed(
                    &case.id,
                    format!("suite {suite} declares scenario {:?} twice", scenario.id),
                ));
                continue;
            }
            let outcome = match (scenario.run)(&case) {
                Ok(CaseRun::Passed) => {
                    crate::summary::CaseOutcome::resolved(&case.id, case.declared_skip(), Ok(()))
                }
                Ok(CaseRun::Skipped(reason)) => {
                    crate::summary::CaseOutcome::resolved(&case.id, Some(reason.as_str()), Ok(()))
                }
                Err(detail) => crate::summary::CaseOutcome::resolved(
                    &case.id,
                    case.declared_skip(),
                    Err(detail),
                ),
            };
            outcomes.push(outcome);
        }
    }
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

/// The prolog/bounds scenarios this runner implements.
const BOUNDS_SCENARIOS: &[Scenario] = &[
    Scenario {
        id: "disabled-capability-preserves-baseline",
        expect: "disabled-baseline",
        run: disabled_capability,
    },
    Scenario {
        id: "allowlist-and-finite-terms-enforced",
        expect: "profile-refusals",
        run: allowlist_terms,
    },
    Scenario {
        id: "mixed-revision-image-rejected",
        expect: "image-mismatch",
        run: mixed_revision_image,
    },
    Scenario {
        id: "cross-engine-callback-denied",
        expect: "cross-engine",
        run: cross_engine_callback,
    },
];

/// The prolog/cancellation scenarios this runner implements.
const CANCELLATION_SCENARIOS: &[Scenario] = &[
    Scenario {
        id: "worker-timeout-is-qualified",
        expect: "timeout",
        run: worker_timeout,
    },
    Scenario {
        id: "worker-cancellation-is-qualified",
        expect: "cancellation",
        run: worker_cancellation,
    },
    Scenario {
        id: "timeout-leaves-baseline-workspace-usable",
        expect: "baseline-usable",
        run: baseline_during_worker,
    },
];

/// The prolog/proposals scenarios this runner implements.
const PROPOSAL_SCENARIOS: &[Scenario] = &[
    Scenario {
        id: "plan-acceptance-does-not-execute",
        expect: "plan-acceptance",
        run: plan_acceptance,
    },
    Scenario {
        id: "stale-preconditions-conflict",
        expect: "stale-preconditions",
        run: stale_preconditions,
    },
    Scenario {
        id: "forgotten-support-conflict",
        expect: "forgotten-support",
        run: forgotten_support,
    },
    Scenario {
        id: "repeated-acceptance-returns-prior",
        expect: "repeated-acceptance",
        run: repeated_acceptance,
    },
    Scenario {
        id: "transient-output-is-not-reinserted",
        expect: "result-not-reinserted",
        run: transient_output,
    },
    Scenario {
        id: "rollback-preserves-baseline",
        expect: "rollback",
        run: rollback_baseline,
    },
];

pub fn bounds(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        fixtures,
        "prolog/bounds",
        "prolog-reasoning",
        BOUNDS_SCENARIOS,
    )
}

pub fn cancellation(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        fixtures,
        "prolog/cancellation",
        "prolog-reasoning",
        CANCELLATION_SCENARIOS,
    )
}

pub fn proposals(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        fixtures,
        "prolog/proposals",
        "prolog-reasoning",
        PROPOSAL_SCENARIOS,
    )
}

fn ground_completeness(case: &crate::cases::Case) -> CaseCheck {
    let engine = match engine() {
        Ok(engine) => engine,
        Err(reason) => return Ok(CaseRun::Skipped(reason)),
    };
    let expectation = crate::suites::datalog::expectation(case)?;
    let present = crate::suites::datalog::expected_text(expectation, "present", case)?;
    let absent = crate::suites::datalog::expected_text(expectation, "absent", case)?;
    let original = sealed_image(
        fixture_revision(),
        1,
        vec![canonical_fact(rid(0x40), rev(0x41), rid(0x10), &present)?],
        Vec::new(),
    )?;
    for (value, complete, truth) in [
        (&present, true, mneme_prolog::QueryTruth::True),
        (&absent, true, mneme_prolog::QueryTruth::False),
        (&absent, false, mneme_prolog::QueryTruth::Unknown),
    ] {
        let mut image = original.clone();
        image.coverage.complete = complete;
        image.coverage.reason = if complete {
            None
        } else {
            Some("bounded input is incomplete".to_owned())
        };
        image.seal();
        let mut query = with_digest(
            request(
                fixture_revision(),
                1,
                mneme_prolog::Atom {
                    predicate: "assertion".to_owned(),
                    terms: vec![
                        mneme_prolog::Term::String("deployment".to_owned()),
                        mneme_prolog::Term::String(rid(0x10).to_hex()),
                        mneme_prolog::Term::String(value.clone()),
                    ],
                },
                5_000,
                8,
            )?,
            &image,
        );
        query.mode = mneme_prolog::QueryMode::GroundTest;
        let result = mneme_prolog::run_query(
            &engine,
            &metadata(),
            &image,
            &query,
            &mneme_prolog::process::WorkerControl::new(),
            worker_limits(5_000),
        )
        .map_err(capability_text)?;
        if result.status != mneme_prolog::ExecutionStatus::Complete
            || result.result != (mneme_prolog::QueryResult::GroundTest { truth })
            || result.exhaustive != complete
        {
            return Err(format!("ground result violated completeness: {result:?}"));
        }
    }
    Ok(CaseRun::Passed)
}

const MODE_SCENARIOS: &[Scenario] = &[Scenario {
    id: "ground-negative-requires-complete-input",
    expect: "ground-completeness",
    run: ground_completeness,
}];

/// The real Scryer result must distinguish a false ground query from unknown.
pub fn modes(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        fixtures,
        "prolog/modes",
        "bounded-query-modes",
        MODE_SCENARIOS,
    )
}
