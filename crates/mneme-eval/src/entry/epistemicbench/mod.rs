//! Public epistemic memory microbenchmark and fast-tier scaling harness (#181).
//!
//! [`integrity`] runs five epistemic dimensions against real, temporary Mneme
//! workspaces: corroboration independence with citation faithfulness, the
//! forgetting barrier across warm, reopened, replayed, exported and stored
//! surfaces, multi-hop counterfactual retraction, bitemporal revision with a
//! retroactive correction, and prompt-injection isolation against a paired
//! control workspace. Every dimension commits records through the memory
//! coordinator, the retention engine and the Datalog service the product
//! uses, then reads the result back through the product's own surfaces.
//! [`scaling`] times ingest, cold and warm lexical recall and support
//! retraction over seeded synthetic tiers. [`comparators`] names the external
//! systems and baselines the suite would compare against and reports each one
//! `Unavailable` with its reason. [`runner`] assembles one [`schema::Report`],
//! binds it with a BLAKE3 digest and verifies a report against [`roster`],
//! [`shape`] checks a report's JSON before it is read, and [`cli`] is the
//! command the `epistemic-benchmark` example runs.
//!
//! A report keeps four kinds of numbers apart: retrieval metrics (whether
//! what should be found was found), controls (whether reads with a known
//! answer gave it), epistemic violation counts (whether the memory believed,
//! leaked or activated what it must not) and costs (integer nanoseconds and
//! bytes). The command, the dimensions and the schema are documented in
//! `docs/epistemic-benchmarks.md`.

pub mod cli;
pub mod comparators;
pub mod integrity;
pub mod roster;
pub mod runner;
pub mod scaling;
pub mod schema;
pub mod shape;
pub mod specification;
pub mod summary;

type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

/// The principal that commits and decides every benchmark record.
const ACTOR: &str = "evaluation-runner";

/// The recorded-time instant of every benchmark commit on a fixed clock.
const RECORDED_NANOS: i64 = 1_000;

/// The instant every recall request answers for.
const RECALL_AT_NANOS: i64 = 10_000;

/// The most candidates a benchmark recall request returns.
const RECALL_MAX_ITEMS: usize = 20;

/// The largest quote a benchmark recall candidate carries.
const RECALL_QUOTE_BYTES: usize = 512;

/// The scope every benchmark claim is made in.
const HOME_SCOPE: &str = "cedar";

/// The predicate of every claim derived from other claims.
const DERIVED_PREDICATE: &str = "derived-finding";

/// The scope the isolation dimension keeps out of reach.
const FOREIGN_SCOPE: &str = "birch";

/// The most directory entries one storage walk visits.
const MAX_WALKED_ENTRIES: usize = 1_000_000;

fn scope(local: &str) -> Result<mneme_core::ScopeId> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::Project,
        local,
    )?)
}

fn record_id(serial: u32) -> mneme_core::RecordId {
    let mut bytes = [0x5a_u8; 16];
    bytes[..4].copy_from_slice(&serial.to_be_bytes());
    mneme_core::RecordId::from_bytes(bytes)
}

fn revision_id(serial: u32) -> mneme_core::RevisionId {
    let mut bytes = [0xa5_u8; 16];
    bytes[..4].copy_from_slice(&serial.to_be_bytes());
    mneme_core::RevisionId::from_bytes(bytes)
}

/// A monotonic instant from the crate's experiment latency boundary.
fn now() -> std::time::Instant {
    crate::reader::experiment::measure::start()
}

fn nanos_since(start: std::time::Instant) -> u64 {
    crate::reader::experiment::measure::saturate(now().saturating_duration_since(start).as_nanos())
}

/// One `kB` field of `/proc/self/status` in bytes, where the host reports it.
fn status_bytes(field: &str) -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        match fields.as_slice() {
            [name, kibibytes, "kB"] if *name == field => {
                kibibytes.parse::<u64>().ok()?.checked_mul(1024)
            }
            _ => None,
        }
    })
}

/// The process's lifetime peak resident set (`VmHWM`) in bytes.
fn peak_rss_bytes() -> Option<u64> {
    status_bytes("VmHWM:")
}

/// The process's current resident set (`VmRSS`) in bytes.
fn current_rss_bytes() -> Option<u64> {
    status_bytes("VmRSS:")
}

/// The signed change from `before` to `after`, where both were read.
fn rss_delta(before: Option<u64>, after: Option<u64>) -> Option<i64> {
    let before = i64::try_from(before?).ok()?;
    let after = i64::try_from(after?).ok()?;
    after.checked_sub(before)
}

/// The one-minute load average in hundredths, where the host reports it.
fn load1_centis() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/loadavg").ok()?;
    crate::entry::scalingstages::profiler::parse_load_centis(text.split_whitespace().next()?)
}

/// How many items an iterator yields, counted in `u64`.
fn count_of<I: IntoIterator>(items: I) -> u64 {
    items
        .into_iter()
        .fold(0_u64, |total, _item| total.saturating_add(1))
}

/// Refuse a tier list [`roster::tier_defects`] refuses, with its defects
/// joined into one error.
fn admit_tiers(tiers: &[u64]) -> Result<()> {
    let mut refused = shape::Diagnostics::new();
    if roster::tier_defects(tiers, ("", &mut refused)) {
        return Ok(());
    }
    Err(refused.into_defects().join("; ").into())
}

/// The directories and regular files under a root.
struct Tree {
    directories: Vec<std::path::PathBuf>,
    files: Vec<std::path::PathBuf>,
}

/// Every directory and regular file under `root`, without following symbolic
/// links, up to [`MAX_WALKED_ENTRIES`] entries. Directories come before
/// anything they contain.
fn tree(root: &std::path::Path) -> Result<Tree> {
    let mut walked = Tree {
        directories: Vec::with_capacity(16),
        files: Vec::with_capacity(64),
    };
    let mut pending = Vec::with_capacity(16);
    pending.push(root.to_path_buf());
    let mut visited = 0_usize;
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory)? {
            visited = visited.saturating_add(1);
            if visited > MAX_WALKED_ENTRIES {
                return Err("the workspace holds more entries than one walk visits".into());
            }
            let path = entry?.path();
            let kind = std::fs::symlink_metadata(&path)?.file_type();
            if kind.is_dir() {
                walked.directories.push(path.clone());
                pending.push(path);
            } else if kind.is_file() {
                walked.files.push(path);
            }
        }
    }
    debug_assert!(pending.is_empty(), "every directory was walked");
    debug_assert!(visited <= MAX_WALKED_ENTRIES, "the walk stayed bounded");
    Ok(walked)
}

/// Every regular file under `root`, as [`tree`] finds them.
fn regular_files(root: &std::path::Path) -> Result<Vec<std::path::PathBuf>> {
    Ok(tree(root)?.files)
}

/// Copy every directory and regular file under `from` to the same relative
/// place under the empty directory `to`.
fn copy_tree(from: &std::path::Path, to: &std::path::Path) -> Result<()> {
    let walked = tree(from)?;
    for directory in &walked.directories {
        std::fs::create_dir(to.join(directory.strip_prefix(from)?))?;
    }
    for file in &walked.files {
        std::fs::copy(file, to.join(file.strip_prefix(from)?))?;
    }
    debug_assert!(
        walked
            .directories
            .iter()
            .all(|directory| directory.starts_with(from)),
        "every directory lies under the copied root"
    );
    debug_assert!(
        walked.files.iter().all(|file| file.starts_with(from)),
        "every file lies under the copied root"
    );
    Ok(())
}

/// Whether the file at `path` exists and its bytes contain `needle`.
fn file_contains(path: &std::path::Path, needle: &[u8]) -> Result<bool> {
    if needle.is_empty() {
        return Err("an empty needle cannot be scanned for".into());
    }
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    Ok(bytes.windows(needle.len()).any(|window| window == needle))
}

/// Regular files under `root` whose bytes contain `needle` anywhere.
fn files_containing(root: &std::path::Path, needle: &[u8]) -> Result<u64> {
    let mut found = 0_u64;
    for file in regular_files(root)? {
        found = found.saturating_add(u64::from(file_contains(&file, needle)?));
    }
    Ok(found)
}

/// Bytes of every regular file under `root`.
fn storage_bytes(root: &std::path::Path) -> Result<u64> {
    let mut total = 0_u64;
    for file in regular_files(root)? {
        total = total.saturating_add(std::fs::symlink_metadata(&file)?.len());
    }
    Ok(total)
}

/// One committed record revision: its record and the revision a citation
/// pins, or that names the record's first revision (an entity's).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Pin {
    record: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
}

/// One citation of a source revision: the pin and the inclusive byte span.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cited {
    pin: Pin,
    span: mneme_core::SourceSpan,
}

/// One claim to propose and accept: the subject, predicate and value it
/// asserts, when it holds, and what each of its evidence items cites.
struct Claim<'a> {
    scope: &'a mneme_core::ScopeId,
    subject: mneme_core::RecordId,
    predicate: &'a str,
    value: &'a str,
    valid_time: mneme_core::ValidTime,
    supports: &'a [Cited],
}

/// Whether a proposed claim is accepted in the same step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lifecycle {
    Proposed,
    Accepted,
}

/// A clock that advances by one step on every reading, so every commit is
/// recorded at its own transaction instant.
struct SteppingClock {
    next: std::sync::atomic::AtomicI64,
    step: i64,
}

impl mneme_store::Clock for SteppingClock {
    fn now(&self) -> mneme_core::Timestamp {
        let ordering = std::sync::atomic::Ordering::Relaxed;
        mneme_core::Timestamp::from_nanos(self.next.fetch_add(self.step, ordering))
    }
}

/// The clock a benchmark workspace records commits with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Recording {
    /// Every commit at [`RECORDED_NANOS`].
    Fixed,
    /// Each reading [`RECORDED_NANOS`] later than the last.
    Stepping,
}

fn config(recording: Recording) -> mneme_store::WorkspaceConfig {
    let clock: Box<dyn mneme_store::Clock> = if recording == Recording::Stepping {
        Box::new(SteppingClock {
            next: std::sync::atomic::AtomicI64::new(RECORDED_NANOS),
            step: RECORDED_NANOS,
        })
    } else {
        Box::new(mneme_store::FixedClock::new(
            mneme_core::Timestamp::from_nanos(RECORDED_NANOS),
        ))
    };
    mneme_store::WorkspaceConfig::new(clock, Box::new(mneme_store::NoFaults))
}

/// A recall request for `query` in `scope` at `revision`, authorized for
/// that scope only and restricted to lexical candidates.
fn recall_request(
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    query: &str,
) -> mneme_recall::Request {
    let mut request = mneme_recall::Request::lexical(
        ACTOR,
        scope.clone(),
        revision,
        mneme_core::Timestamp::from_nanos(RECALL_AT_NANOS),
        query,
    );
    request.modes = std::collections::BTreeSet::from([mneme_recall::Mode::Lexical]);
    request.max_items = RECALL_MAX_ITEMS;
    request.max_quote_bytes = RECALL_QUOTE_BYTES;
    request.max_context_bytes = RECALL_QUOTE_BYTES.saturating_mul(RECALL_MAX_ITEMS);
    request
}

/// Lexical recall through `service` in `scope` at `revision`, authorized
/// for that scope only.
fn recall_with(
    service: &mut mneme_recall::Service<'_>,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    query: &str,
) -> mneme_recall::Result<mneme_recall::Response> {
    service.recall(recall_request(scope, revision, query))
}

/// Whether a recall answer ran to completion for the revision it was asked
/// about and serves no stale build, so an empty answer is evidence of
/// absence and its cost is the cost of a successful recall.
fn is_complete_recall(response: &mneme_recall::Response) -> bool {
    response.status == mneme_recall::Execution::Complete && !response.context.stale
}

/// One retention operation and the records it selects.
type Retention = (mneme_retention::OperationKind, mneme_retention::Selector);

/// Run one retention operation through `workspace` under `key`.
fn retention(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    (operation, selector): Retention,
    key: String,
) -> Result<mneme_retention::Outcome> {
    let request = mneme_retention::Request {
        actor: ACTOR.to_owned(),
        scope: scope.clone(),
        base_revision: workspace.current_revision()?,
        idempotency_key: key,
        operation,
        selector,
        effective: None,
        policy: mneme_retention::Policy {
            version: mneme_retention::POLICY_VERSION.to_owned(),
            retain_assertion_after_prune: true,
            block_content_replay: true,
            retain_withdrawn_evidence_metadata: true,
        },
    };
    debug_assert_eq!(
        &request.scope, scope,
        "the operation runs in the asked scope"
    );
    debug_assert!(
        !request.idempotency_key.is_empty(),
        "every operation has its own key"
    );
    Ok(mneme_retention::Engine::new(workspace).execute(request)?)
}

/// The identities one claim issued, as the fixture built them: each
/// revision of its assertion, and each of its evidence records with that
/// record's revision. The decisions about the assertion are not included.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Issued {
    revisions: Vec<mneme_core::RevisionId>,
    evidence: Vec<(mneme_core::RecordId, mneme_core::RevisionId)>,
}

/// A temporary Mneme workspace, the serial its next record takes, the exact
/// bytes of every source revision it committed, the identities each claim
/// it made issued, and the workspace revision its last commit produced.
struct Bench {
    temp: tempfile::TempDir,
    workspace: mneme_store::Workspace,
    serial: u32,
    retained: std::collections::BTreeMap<Pin, String>,
    issued: std::collections::BTreeMap<mneme_core::RecordId, Issued>,
    committed: mneme_core::WorkspaceRevisionId,
}

impl Bench {
    fn new() -> Result<Self> {
        Bench::recording(Recording::Fixed)
    }

    fn recording(recording: Recording) -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let workspace = mneme_store::Workspace::create(temp.path(), config(recording))?;
        let created = workspace.current_revision()?;
        Ok(Bench {
            temp,
            workspace,
            serial: 0,
            retained: std::collections::BTreeMap::new(),
            issued: std::collections::BTreeMap::new(),
            committed: created,
        })
    }

    /// Close the workspace handle and open the same workspace afresh, so
    /// every later read comes from what was durably stored.
    fn reopen(&mut self) -> Result<()> {
        let reopened = self.writer()?;
        let closed = std::mem::replace(&mut self.workspace, reopened);
        drop(closed);
        Ok(())
    }

    /// A second, independent handle on the same workspace, so a reader
    /// holding the first handle can be kept alive across a write.
    fn writer(&self) -> Result<mneme_store::Workspace> {
        Ok(mneme_store::Workspace::open(
            self.temp.path(),
            config(Recording::Fixed),
        )?)
    }

    /// A second workspace in its own directory holding a byte copy of every
    /// file this one committed, opened on the fixed clock, and continuing
    /// from the same record serial, retained source text, issued claim
    /// identities and last commit. Two forks of one committed prefix share
    /// that prefix byte for byte, including the workspace revisions the store
    /// minted for it.
    fn fork(&self) -> Result<Self> {
        let temp = tempfile::tempdir()?;
        copy_tree(self.root(), temp.path())?;
        let workspace = mneme_store::Workspace::open(temp.path(), config(Recording::Fixed))?;
        debug_assert_ne!(temp.path(), self.root(), "a fork has its own directory");
        debug_assert!(temp.path().is_dir(), "the fork directory exists");
        Ok(Bench {
            temp,
            workspace,
            serial: self.serial,
            retained: self.retained.clone(),
            issued: self.issued.clone(),
            committed: self.committed,
        })
    }

    fn root(&self) -> &std::path::Path {
        self.temp.path()
    }

    fn next_serial(&mut self) -> Result<u32> {
        self.serial = self
            .serial
            .checked_add(1)
            .ok_or("the benchmark ran out of record serials")?;
        Ok(self.serial)
    }

    /// Continue numbering records after `serial`.
    fn resume_serials_after(&mut self, serial: u32) {
        self.serial = serial;
    }

    fn revision(&self) -> Result<mneme_core::WorkspaceRevisionId> {
        Ok(self.workspace.current_revision()?)
    }

    /// The workspace revision the last commit through this bench produced,
    /// as its commit receipt reported it (the creation revision before any
    /// commit). A retention operation does not change it.
    fn last_commit(&self) -> mneme_core::WorkspaceRevisionId {
        self.committed
    }

    /// The identities the claim `assertion` issued; it must have been made
    /// through this bench.
    fn issued_by(&self, assertion: mneme_core::RecordId) -> Result<Issued> {
        let issued = self
            .issued
            .get(&assertion)
            .ok_or("the claim was not made through this bench")?;
        Ok(issued.clone())
    }

    fn commit(
        &mut self,
        scope: &mneme_core::ScopeId,
        records: Vec<mneme_store::RecordDraft>,
        source_blobs: Vec<mneme_store::SourceBlobDraft>,
    ) -> Result<()> {
        let key = format!("epistemic-{}", self.next_serial()?);
        let receipt =
            mneme_memory::Engine::new(&mut self.workspace, mneme_memory::Access::Operator).commit(
                mneme_memory::Batch {
                    actor: ACTOR.to_owned(),
                    scope: scope.clone(),
                    idempotency_key: key,
                    records,
                    source_blobs,
                    publications: Vec::new(),
                },
            )?;
        self.committed = receipt.revision;
        Ok(())
    }

    /// Commit one entity a claim can be about; its record and revision.
    fn entity(&mut self, scope: &mneme_core::ScopeId, label: &str) -> Result<Pin> {
        let serial = self.next_serial()?;
        let payload = mneme_core::Payload::new([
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
        ]);
        let draft = mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: record_id(serial),
            revision_id: revision_id(serial),
            predecessor: None,
            scope: scope.clone(),
            payload,
        };
        debug_assert_eq!(&draft.scope, scope, "the entity lives in the asked scope");
        debug_assert_eq!(draft.predecessor, None, "an entity starts a record");
        self.commit(scope, vec![draft], Vec::new())?;
        Ok(Pin {
            record: record_id(serial),
            revision: revision_id(serial),
        })
    }

    /// Commit one primary Markdown source.
    fn source(&mut self, scope: &mneme_core::ScopeId, text: &str) -> Result<Pin> {
        let serial = self.next_serial()?;
        let note = Note {
            text,
            path_hint: format!("notes/{serial}.md"),
        };
        let (record, blob) = mneme_memory::build_source(
            record_id(serial),
            revision_id(serial),
            scope,
            note.options(),
        )?;
        self.commit(scope, vec![record], vec![blob])?;
        Ok(self.retain_text(record_id(serial), revision_id(serial), text))
    }

    /// Commit a new revision of the source `pin` with different bytes.
    fn revise_source(&mut self, scope: &mneme_core::ScopeId, pin: Pin, text: &str) -> Result<Pin> {
        let serial = self.next_serial()?;
        let note = Note {
            text,
            path_hint: format!("notes/{serial}.md"),
        };
        let (mut record, blob) =
            mneme_memory::build_source(pin.record, revision_id(serial), scope, note.options())?;
        record.predecessor = Some(pin.revision);
        debug_assert_ne!(pin.revision, revision_id(serial), "a new revision");
        self.commit(scope, vec![record], vec![blob])?;
        Ok(self.retain_text(pin.record, revision_id(serial), text))
    }

    /// Commit a source derived from the exact upstream revision `upstream`.
    fn derived_source(
        &mut self,
        scope: &mneme_core::ScopeId,
        text: &str,
        upstream: Pin,
    ) -> Result<Pin> {
        let serial = self.next_serial()?;
        let note = Note {
            text,
            path_hint: format!("summaries/{serial}.md"),
        };
        let derivation = mneme_core::DerivedAcquisition::new(
            mneme_core::SourcePin::new(upstream.record, upstream.revision),
            "epistemic-summarizer",
            "1.0.0",
        )?;
        debug_assert_ne!(
            upstream.record,
            record_id(serial),
            "a summary is a new source"
        );
        debug_assert!(
            self.retained.contains_key(&upstream),
            "the upstream is retained"
        );
        let (record, blob) = mneme_memory::build_derived_source(
            record_id(serial),
            revision_id(serial),
            scope,
            note.options(),
            &derivation,
        )?;
        self.commit(scope, vec![record], vec![blob])?;
        Ok(self.retain_text(record_id(serial), revision_id(serial), text))
    }

    fn retain_text(
        &mut self,
        record: mneme_core::RecordId,
        revision: mneme_core::RevisionId,
        text: &str,
    ) -> Pin {
        let pin = Pin { record, revision };
        self.retained.insert(pin, text.to_owned());
        pin
    }

    /// A citation of the first occurrence of `phrase` in the retained bytes
    /// of `pin`, as an inclusive span.
    fn cite(&self, pin: Pin, phrase: &str) -> Result<Cited> {
        let text = self
            .retained
            .get(&pin)
            .ok_or("the cited revision is not retained")?;
        let start = text
            .find(phrase)
            .ok_or("the cited phrase is not in the source")?;
        let last = start
            .checked_add(phrase.len())
            .and_then(|end| end.checked_sub(1))
            .ok_or("an empty phrase cannot be cited")?;
        Ok(Cited {
            pin,
            span: mneme_core::SourceSpan::new(u64::try_from(start)?, u64::try_from(last)?)?,
        })
    }

    /// Propose a claim citing one evidence item per support, and accept it
    /// with a decision when asked.
    fn claim(&mut self, claim: &Claim<'_>, lifecycle: Lifecycle) -> Result<mneme_core::RecordId> {
        let assertion_serial = self.next_serial()?;
        let assertion = record_id(assertion_serial);
        let mut records = Vec::with_capacity(claim.supports.len().saturating_add(1));
        let mut references = Vec::with_capacity(claim.supports.len());
        let mut issued = Issued {
            revisions: vec![revision_id(assertion_serial)],
            evidence: Vec::with_capacity(claim.supports.len()),
        };
        for support in claim.supports {
            let serial = self.next_serial()?;
            records.push(evidence_draft(claim.scope, serial, assertion, *support));
            issued
                .evidence
                .push((record_id(serial), revision_id(serial)));
            references.push(mneme_core::Reference::local(
                record_id(serial),
                mneme_core::RecordKind::Evidence,
            ));
        }
        records.push(mneme_memory::build_proposed_assertion(
            assertion,
            revision_id(assertion_serial),
            claim.scope,
            mneme_memory::ProposedAssertionOptions {
                subject: claim.subject,
                predicate: claim.predicate,
                value: mneme_core::Value::string(claim.value),
                stance: mneme_memory::Stance::Affirm,
                origin: mneme_core::Origin::AuthoredStatement,
                asserted_by: "benchmark author",
                valid_time: claim.valid_time,
                evidence: &references,
                extraction: None,
                superseded_by: None,
            },
        ));
        debug_assert_eq!(
            references.len(),
            claim.supports.len(),
            "one evidence item per support"
        );
        debug_assert!(
            claim
                .supports
                .iter()
                .all(|support| self.retained.contains_key(&support.pin)),
            "every cited revision was committed here"
        );
        self.commit(claim.scope, records, Vec::new())?;
        self.issued.insert(assertion, issued);
        if lifecycle == Lifecycle::Accepted {
            self.accept(claim.scope, assertion)?;
        }
        Ok(assertion)
    }

    /// Accept a claim that cites no source, then record one derivation of it
    /// from each premise in `premises`.
    fn derived_claim(
        &mut self,
        scope: &mneme_core::ScopeId,
        subject: mneme_core::RecordId,
        value: &str,
        premises: &[mneme_core::RecordId],
    ) -> Result<mneme_core::RecordId> {
        let serial = self.next_serial()?;
        let conclusion = record_id(serial);
        let mut assertion = mneme_memory::build_proposed_assertion(
            conclusion,
            revision_id(serial),
            scope,
            mneme_memory::ProposedAssertionOptions {
                subject,
                predicate: DERIVED_PREDICATE,
                value: mneme_core::Value::string(value),
                stance: mneme_memory::Stance::Affirm,
                origin: mneme_core::Origin::AuthoredStatement,
                asserted_by: "benchmark author",
                valid_time: mneme_core::ValidTime::always(),
                evidence: &[],
                extraction: None,
                superseded_by: None,
            },
        );
        assertion.payload.insert(
            mneme_core::Symbol::from("completeness"),
            mneme_core::Value::symbol("declared-complete"),
        );
        debug_assert!(!premises.is_empty(), "a derived claim has a premise");
        debug_assert!(
            !premises.contains(&conclusion),
            "a claim is not its own premise"
        );
        self.commit(scope, vec![assertion], Vec::new())?;
        self.accept(scope, conclusion)?;
        for premise in premises {
            self.derivation(scope, conclusion, *premise)?;
        }
        Ok(conclusion)
    }

    fn derivation(
        &mut self,
        scope: &mneme_core::ScopeId,
        conclusion: mneme_core::RecordId,
        premise: mneme_core::RecordId,
    ) -> Result<()> {
        let serial = self.next_serial()?;
        let premises = [mneme_core::Reference::local(
            premise,
            mneme_core::RecordKind::Assertion,
        )];
        let draft = mneme_memory::build_derivation(
            record_id(serial),
            revision_id(serial),
            scope,
            mneme_memory::DerivationOptions {
                conclusion,
                premises: &premises,
                rule_id: "epistemic-chain",
                rule_version: 1,
                evaluation_revision: self.revision()?,
                completeness: "complete",
            },
        );
        debug_assert_ne!(conclusion, premise, "a derivation links two claims");
        debug_assert_eq!(
            draft.kind,
            mneme_core::RecordKind::Derivation,
            "a derivation record"
        );
        self.commit(scope, vec![draft], Vec::new())
    }

    /// The newest retained revision of `assertion`.
    fn current(&self, assertion: mneme_core::RecordId) -> Result<mneme_core::RecordEnvelope> {
        Ok(self
            .workspace
            .record_revisions(assertion)?
            .into_iter()
            .next_back()
            .ok_or("the assertion has no retained revision")?)
    }

    /// Accept a proposed assertion with an explicit decision.
    fn accept(
        &mut self,
        scope: &mneme_core::ScopeId,
        assertion: mneme_core::RecordId,
    ) -> Result<()> {
        self.decide(scope, assertion, Transition::accept())
    }

    /// Supersede `superseded` by `replacement` with an explicit decision.
    fn supersede(
        &mut self,
        scope: &mneme_core::ScopeId,
        superseded: mneme_core::RecordId,
        replacement: mneme_core::RecordId,
    ) -> Result<()> {
        self.decide(scope, superseded, Transition::supersede(replacement))
    }

    fn decide(
        &mut self,
        scope: &mneme_core::ScopeId,
        assertion: mneme_core::RecordId,
        transition: Transition,
    ) -> Result<()> {
        let current = self.current(assertion)?;
        let decision_serial = self.next_serial()?;
        let revision_serial = self.next_serial()?;
        let related: Vec<mneme_core::Reference> = transition
            .replacement
            .map(|replacement| {
                mneme_core::Reference::local(replacement, mneme_core::RecordKind::Assertion)
            })
            .into_iter()
            .collect();
        let decision = mneme_memory::build_decision(
            record_id(decision_serial),
            revision_id(decision_serial),
            scope,
            mneme_memory::DecisionOptions {
                kind: transition.kind,
                target: assertion,
                actor: ACTOR,
                policy: "epistemic-benchmark/v1",
                input_revision: self.revision()?,
                outcome: transition.outcome,
                rationale: "benchmark decision",
                evidence: &[],
                related: &related,
            },
        );
        let revised = mneme_memory::build_assertion_revision(
            &current,
            revision_id(revision_serial),
            transition.lifecycle,
            mneme_core::Reference::local(
                record_id(decision_serial),
                mneme_core::RecordKind::Decision,
            ),
            related.first().cloned(),
        );
        debug_assert_eq!(current.record_id, assertion, "the decision targets it");
        debug_assert_ne!(decision_serial, revision_serial, "two distinct records");
        self.commit(scope, vec![decision, revised], Vec::new())?;
        if let Some(issued) = self.issued.get_mut(&assertion) {
            issued.revisions.push(revision_id(revision_serial));
        }
        Ok(())
    }

    /// Run one retention operation. Its outcome reports no workspace
    /// revision, and the head is not read here: a reader that needs it reads
    /// it as an observation.
    fn retain(
        &mut self,
        scope: &mneme_core::ScopeId,
        operation: mneme_retention::OperationKind,
        selector: mneme_retention::Selector,
    ) -> Result<mneme_retention::Outcome> {
        let key = format!("retention-{}", self.next_serial()?);
        retention(&mut self.workspace, scope, (operation, selector), key)
    }

    /// Lexical recall in `scope` at `revision`, authorized for that scope only.
    fn recall(
        &mut self,
        scope: &mneme_core::ScopeId,
        revision: mneme_core::WorkspaceRevisionId,
        query: &str,
    ) -> mneme_recall::Result<mneme_recall::Response> {
        recall_with(
            &mut mneme_recall::Service::new(&mut self.workspace),
            scope,
            revision,
            query,
        )
    }

    /// Build the held-claim Datalog projection in `scope`, authorized for
    /// that scope only, and read `predicate`.
    fn datalog(
        &mut self,
        scope: &mneme_core::ScopeId,
        predicate: &str,
    ) -> Result<mneme_datalog::QueryResult, mneme_datalog::Error> {
        let revision = self
            .workspace
            .current_revision()
            .map_err(mneme_datalog::Error::from)?;
        let request = mneme_datalog::BuildRequest {
            actor: ACTOR.to_owned(),
            scope: scope.clone(),
            revision,
            bundle: held_claim_bundle(),
            limits: mneme_datalog::Limits {
                max_work: 1_000_000,
                max_time_ms: 10_000,
                max_result_rows: 10_000,
                max_supports_per_fact: 8,
                max_recursion_depth: 32,
            },
            publish: false,
            incomplete_extents: std::collections::BTreeSet::new(),
            cancellation: None,
            access: mneme_memory::Access::scopes([scope.clone()]),
            at: None,
        };
        debug_assert!(
            request.access.allows(scope),
            "the build is authorized for its scope only"
        );
        debug_assert_eq!(&request.scope, scope, "the build reads the asked scope");
        let mut service = mneme_datalog::Service::new(&mut self.workspace);
        let build = service.build(request)?;
        service.query_build(&build, mneme_datalog::Query::all(predicate, 1_000))
    }

    /// The current belief view for an operator.
    fn view(&mut self) -> Result<mneme_memory::View> {
        Ok(
            mneme_memory::Engine::new(&mut self.workspace, mneme_memory::Access::Operator)
                .view()?,
        )
    }

    /// The belief view as recorded at an earlier committed revision.
    fn view_as_of(&self, revision: mneme_core::WorkspaceRevisionId) -> Result<mneme_memory::View> {
        let snapshot = self.workspace.snapshot_at(revision, None)?;
        let context = mneme_memory::view_context(&self.workspace, &snapshot)?;
        Ok(mneme_memory::View::with_retention(
            snapshot,
            self.root(),
            context.history,
            context.revision_sequences,
            self.workspace.active_suppressions()?,
        )
        .with_access(mneme_memory::Access::Operator))
    }
}

/// A lifecycle decision the benchmark records: its kind, outcome, the
/// lifecycle it moves the assertion to and the assertion that replaces it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Transition {
    kind: mneme_memory::DecisionKind,
    outcome: &'static str,
    lifecycle: mneme_core::Lifecycle,
    replacement: Option<mneme_core::RecordId>,
}

impl Transition {
    fn accept() -> Self {
        Transition {
            kind: mneme_memory::DecisionKind::Acceptance,
            outcome: "accepted",
            lifecycle: mneme_core::Lifecycle::Accepted,
            replacement: None,
        }
    }

    fn supersede(replacement: mneme_core::RecordId) -> Self {
        Transition {
            kind: mneme_memory::DecisionKind::Supersession,
            outcome: "superseded",
            lifecycle: mneme_core::Lifecycle::Superseded,
            replacement: Some(replacement),
        }
    }
}

/// One Markdown note to commit as a source, and the path it is filed under.
struct Note<'a> {
    text: &'a str,
    path_hint: String,
}

impl Note<'_> {
    fn options(&self) -> mneme_memory::SourceOptions<'_> {
        mneme_memory::SourceOptions {
            bytes: self.text.as_bytes(),
            media_type: "text/markdown",
            entity: None,
            path_hint: Some(&self.path_hint),
        }
    }
}

fn evidence_draft(
    scope: &mneme_core::ScopeId,
    serial: u32,
    assertion: mneme_core::RecordId,
    support: Cited,
) -> mneme_store::RecordDraft {
    mneme_memory::build_evidence(
        record_id(serial),
        revision_id(serial),
        scope,
        mneme_memory::EvidenceOptions {
            assertion,
            source: support.pin.record,
            source_revision: support.pin.revision,
            span: Some(support.span),
            anchor: None,
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    )
}

/// `held(subject, predicate, value)` for every eligible assertion.
fn held_claim_bundle() -> mneme_datalog::RuleBundle {
    let var = mneme_datalog::Term::var;
    mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "epistemic-benchmark".to_owned(),
        version: "1".to_owned(),
        schema_version: 3,
        base_predicates: std::collections::BTreeMap::from([("assertion".to_owned(), 4)]),
        complete_predicates: std::collections::BTreeSet::from(["assertion".to_owned()]),
        rules: vec![mneme_datalog::Rule::new(
            "held",
            mneme_datalog::Atom::new("held", vec![var("s"), var("p"), var("v")]),
            vec![mneme_datalog::Literal::Positive(mneme_datalog::Atom::new(
                "assertion",
                vec![var("s"), var("p"), var("v"), var("id")],
            ))],
        )],
    })
}
