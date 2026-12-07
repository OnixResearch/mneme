//! Public epistemic memory and scaling benchmark suite (#181).
//!
//! [`integrity`] runs five epistemic dimensions against real, temporary Mneme
//! workspaces: corroboration independence, the forgetting barrier,
//! counterfactual retraction, bitemporal revision and prompt-injection
//! isolation. Every dimension commits records through the memory coordinator,
//! the retention engine and the Datalog service the product uses, then reads
//! the result back through recall, Datalog, the belief view and historical
//! snapshots. [`scaling`] times ingest, lexical recall and support retraction
//! over seeded synthetic tiers. [`comparators`] names the external systems the
//! suite would compare against and reports each one `Unavailable` with its
//! reason: no external score is ever written without an executed adapter.
//! [`runner`] assembles one [`schema::Report`], binds it with a BLAKE3 digest,
//! verifies a report read back from disk and renders the Markdown summary.
//!
//! A report keeps three kinds of numbers apart: retrieval metrics (whether
//! what should be found was found), epistemic violation counts (whether the
//! memory believed, leaked or activated what it must not) and costs (integer
//! nanoseconds and resident bytes). The command, the dimensions and the schema
//! are documented in `docs/epistemic-benchmarks.md`.
//!
//! - [`schema`]: the report and its sections.
//! - [`integrity`]: the five epistemic dimensions.
//! - [`scaling`]: the seeded scaling tiers.
//! - [`comparators`]: the external comparator registry.
//! - [`runner`]: assembly, digest, verification and Markdown.

pub mod comparators;
pub mod integrity;
pub mod runner;
pub mod scaling;
pub mod schema;

type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

/// The principal that commits and decides every benchmark record.
const ACTOR: &str = "evaluation-runner";

/// The recorded-time instant of every benchmark commit.
const RECORDED_NANOS: i64 = 1_000;

/// The instant every recall request answers for.
const RECALL_AT_NANOS: i64 = 10_000;

/// The most candidates a benchmark recall request returns.
const RECALL_MAX_ITEMS: usize = 20;

/// The largest quote a benchmark recall candidate carries.
const RECALL_QUOTE_BYTES: usize = 512;

/// The scope every benchmark claim is made in.
const HOME_SCOPE: &str = "cedar";

/// The scope the isolation dimension keeps out of reach.
const FOREIGN_SCOPE: &str = "birch";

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

/// The process's peak resident set (`VmHWM`) in bytes, where the host reports it.
fn peak_rss_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        match fields.as_slice() {
            ["VmHWM:", kibibytes, "kB"] => kibibytes.parse::<u64>().ok()?.checked_mul(1024),
            _ => None,
        }
    })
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

/// One retained source revision: its record and the revision a citation pins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pin {
    record: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
}

/// One claim to propose and accept: the subject, predicate and value it
/// asserts, when it holds, and the sources each of its evidence items cites.
struct Claim<'a> {
    scope: &'a mneme_core::ScopeId,
    subject: mneme_core::RecordId,
    predicate: &'a str,
    value: &'a str,
    valid_time: mneme_core::ValidTime,
    supports: &'a [Pin],
}

/// Whether a proposed claim is accepted in the same step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lifecycle {
    Proposed,
    Accepted,
}

/// A temporary Mneme workspace and the serial its next record takes.
struct Bench {
    temp: tempfile::TempDir,
    workspace: mneme_store::Workspace,
    serial: u32,
}

impl Bench {
    fn new() -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let workspace = mneme_store::Workspace::create(
            temp.path(),
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::FixedClock::new(
                    mneme_core::Timestamp::from_nanos(RECORDED_NANOS),
                )),
                Box::new(mneme_store::NoFaults),
            ),
        )?;
        Ok(Bench {
            temp,
            workspace,
            serial: 0,
        })
    }

    fn root(&self) -> &std::path::Path {
        self.temp.path()
    }

    fn next_serial(&mut self) -> u32 {
        self.serial = self.serial.saturating_add(1);
        self.serial
    }

    fn revision(&self) -> Result<mneme_core::WorkspaceRevisionId> {
        Ok(self.workspace.current_revision()?)
    }

    fn generation(&self) -> Result<u64> {
        Ok(self.workspace.eligibility_generation()?)
    }

    fn commit(
        &mut self,
        scope: &mneme_core::ScopeId,
        records: Vec<mneme_store::RecordDraft>,
        source_blobs: Vec<mneme_store::SourceBlobDraft>,
    ) -> Result<()> {
        let key = format!("epistemic-{}", self.next_serial());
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
        Ok(())
    }

    /// Commit one entity a claim can be about.
    fn entity(&mut self, scope: &mneme_core::ScopeId, label: &str) -> Result<mneme_core::RecordId> {
        let serial = self.next_serial();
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
        debug_assert_eq!(
            draft.record_id,
            record_id(serial),
            "the serial names the entity"
        );
        debug_assert_eq!(&draft.scope, scope, "the entity lives in the asked scope");
        self.commit(scope, vec![draft], Vec::new())?;
        Ok(record_id(serial))
    }

    /// Commit one primary Markdown source.
    fn source(&mut self, scope: &mneme_core::ScopeId, text: &str) -> Result<Pin> {
        let serial = self.next_serial();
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
        Ok(Pin {
            record: record_id(serial),
            revision: revision_id(serial),
        })
    }

    /// Commit a source derived from the exact upstream revision `upstream`.
    fn derived_source(
        &mut self,
        scope: &mneme_core::ScopeId,
        text: &str,
        upstream: Pin,
    ) -> Result<Pin> {
        let serial = self.next_serial();
        let note = Note {
            text,
            path_hint: format!("summaries/{serial}.md"),
        };
        let derivation = mneme_core::DerivedAcquisition::new(
            mneme_core::SourcePin::new(upstream.record, upstream.revision),
            "epistemic-summarizer",
            "1.0.0",
        )?;
        debug_assert_eq!(
            derivation.source(),
            mneme_core::SourcePin::new(upstream.record, upstream.revision),
            "the summary pins its exact upstream revision"
        );
        debug_assert_ne!(
            upstream.record,
            record_id(serial),
            "a summary is a new source"
        );
        let (record, blob) = mneme_memory::build_derived_source(
            record_id(serial),
            revision_id(serial),
            scope,
            note.options(),
            &derivation,
        )?;
        self.commit(scope, vec![record], vec![blob])?;
        Ok(Pin {
            record: record_id(serial),
            revision: revision_id(serial),
        })
    }

    /// Propose a claim citing one evidence item per support, and accept it
    /// with a decision when asked.
    fn claim(&mut self, claim: &Claim<'_>, lifecycle: Lifecycle) -> Result<mneme_core::RecordId> {
        let assertion_serial = self.next_serial();
        let assertion = record_id(assertion_serial);
        let mut records = Vec::with_capacity(claim.supports.len().saturating_add(1));
        let mut references = Vec::with_capacity(claim.supports.len());
        for support in claim.supports {
            let serial = self.next_serial();
            records.push(evidence_draft(claim.scope, serial, assertion, *support)?);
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
        debug_assert_eq!(
            records.len(),
            claim.supports.len().saturating_add(1),
            "the evidence and the assertion commit together"
        );
        self.commit(claim.scope, records, Vec::new())?;
        if lifecycle == Lifecycle::Accepted {
            self.accept(claim.scope, assertion)?;
        }
        Ok(assertion)
    }

    /// Accept a proposed assertion with an explicit decision.
    fn accept(
        &mut self,
        scope: &mneme_core::ScopeId,
        assertion: mneme_core::RecordId,
    ) -> Result<()> {
        let current = self
            .workspace
            .record_revisions(assertion)?
            .into_iter()
            .next_back()
            .ok_or("the assertion has no retained revision")?;
        debug_assert_eq!(
            current.record_id, assertion,
            "the decision targets its assertion"
        );
        let decision_serial = self.next_serial();
        let accepted_serial = self.next_serial();
        debug_assert_ne!(
            decision_serial, accepted_serial,
            "the decision and the revision are distinct records"
        );
        let decision = mneme_memory::build_decision(
            record_id(decision_serial),
            revision_id(decision_serial),
            scope,
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::Acceptance,
                target: assertion,
                actor: ACTOR,
                policy: "epistemic-benchmark/v1",
                input_revision: self.revision()?,
                outcome: "accepted",
                rationale: "benchmark acceptance",
                evidence: &[],
                related: &[],
            },
        );
        let accepted = mneme_memory::build_assertion_revision(
            &current,
            revision_id(accepted_serial),
            mneme_core::Lifecycle::Accepted,
            mneme_core::Reference::local(
                record_id(decision_serial),
                mneme_core::RecordKind::Decision,
            ),
            None,
        );
        self.commit(scope, vec![decision, accepted], Vec::new())
    }

    /// Run one retention operation over a source.
    fn retain(
        &mut self,
        scope: &mneme_core::ScopeId,
        operation: mneme_retention::OperationKind,
        selector: mneme_retention::Selector,
    ) -> Result<mneme_retention::Outcome> {
        let request = mneme_retention::Request {
            actor: ACTOR.to_owned(),
            scope: scope.clone(),
            base_revision: self.revision()?,
            idempotency_key: format!("retention-{}", self.next_serial()),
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
        Ok(mneme_retention::Engine::new(&mut self.workspace).execute(request)?)
    }

    /// Lexical recall in `scope` at `revision`, authorized for that scope only.
    fn recall(
        &mut self,
        scope: &mneme_core::ScopeId,
        revision: mneme_core::WorkspaceRevisionId,
        query: &str,
    ) -> mneme_recall::Result<mneme_recall::Response> {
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
        mneme_recall::Service::new(&mut self.workspace).recall(request)
    }

    /// Build the held-claim Datalog projection in `scope` and read `predicate`.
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
        debug_assert_eq!(&request.scope, scope, "the build reads the asked scope");
        debug_assert!(
            request.access.allows(scope),
            "the build is authorized for its scope only"
        );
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
    support: Pin,
) -> Result<mneme_store::RecordDraft> {
    Ok(mneme_memory::build_evidence(
        record_id(serial),
        revision_id(serial),
        scope,
        mneme_memory::EvidenceOptions {
            assertion,
            source: support.record,
            source_revision: support.revision,
            span: Some(mneme_core::SourceSpan::new(0, 0)?),
            anchor: None,
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    ))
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
