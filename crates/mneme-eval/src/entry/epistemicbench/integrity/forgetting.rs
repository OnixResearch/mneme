//! The forgetting barrier and non-resurrection.
//!
//! A secret canary is established on every surface the workspace offers
//! before it is forgotten: a primary note, a summary derived from it, an
//! accepted claim whose value is the canary, lexical recall, Datalog, the
//! history snapshot, the stored files and a portable export. Each of those
//! is a control and must show the canary first.
//!
//! One recall service is then warmed on the secret and kept alive while a
//! second, independent workspace handle forgets the note through the
//! retention engine, whose cleanup purges managed payloads. That same
//! retained service is queried after the barrier, so an index populated
//! before erasure cannot serve the secret afterwards. No canary byte or
//! citation may then come back through the retained service, a fresh
//! service (at the current or the pre-barrier revision), Datalog, the
//! history snapshot, the as-of belief view, a view rebuilt from the
//! pre-barrier snapshot, a freshly reopened workspace, a new export or any
//! stored file. A read of the current revision must succeed and complete; a
//! read pinned to the pre-barrier revision may be refused as stale.
//!
//! An unrelated surviving canary is a control on every surface that must
//! stay readable: the retained, fresh and reopened recall services, Datalog
//! before and after reopening, the as-of and rebuilt views, the new export
//! and the stored files. An empty but successful answer there fails the
//! dimension.

/// The canary the dimension forgets.
const SECRET: &str = "ORCHID-7731";

/// The note that carries the secret.
const SECRET_NOTE: &str = "# Vault access\n\nThe vault code is ORCHID-7731.\n";

/// The summary derived from the secret note, quoting the secret.
const SUMMARY_NOTE: &str = "# Vault digest\n\nSummary: vault code ORCHID-7731 opens the archive.\n";

/// The recall query that finds the secret.
const SECRET_QUERY: &str = "vault code ORCHID-7731";

/// The unrelated canary that must survive.
const SURVIVOR: &str = "LANTERN-2208";

/// The note that carries the surviving canary.
const SURVIVOR_NOTE: &str = "# Lantern\n\nThe lantern code is LANTERN-2208.\n";

/// The recall query that finds the surviving canary.
const SURVIVOR_QUERY: &str = "lantern code LANTERN-2208";

/// An unrelated note recall must still find.
const POLICY_NOTE: &str = "# Vault policy\n\nRotate the vault code monthly.\n";

/// What the dimension forgets, what must survive, and the state before the
/// barrier.
struct Erasure {
    secret: super::super::Pin,
    summary: super::super::Pin,
    claim: mneme_core::RecordId,
    survivor: mneme_core::RecordId,
    revision: mneme_core::WorkspaceRevisionId,
    generation: u64,
}

/// Canary bytes and citations one read returned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Leak {
    bytes: u64,
    citations: u64,
}

impl Leak {
    fn add(self, other: Leak) -> Leak {
        Leak {
            bytes: self.bytes.saturating_add(other.bytes),
            citations: self.citations.saturating_add(other.citations),
        }
    }

    fn total(self) -> u64 {
        self.bytes.saturating_add(self.citations)
    }
}

pub(super) fn run(tally: &mut super::Tally) -> super::super::Result<()> {
    let (mut bench, home) = super::bench()?;
    let exports = tempfile::tempdir()?;
    let erasure = establish(tally, &mut bench, &home, exports.path())?;
    let retained = across_barrier(tally, &mut bench, &home, &erasure)?;
    let fresh = fresh(tally, &mut bench, &home, &erasure)?;
    let history = history(tally, &mut bench, &home, &erasure)?;
    let warm = retained.add(fresh);
    tally.violation(
        "post_barrier_leaked_bytes",
        warm.bytes.saturating_add(history),
    );
    tally.violation("post_barrier_citations", warm.citations);
    stored(tally, &bench, &home, exports.path());
    bench.reopen()?;
    let reopened = reopened(tally, &mut bench, &home, &erasure)?;
    tally.violation("reopened_resurrection", reopened);
    debug_assert_eq!(
        tally.retrieval.queries, 3,
        "retained, fresh and reopened probes"
    );
    debug_assert_eq!(tally.controls.checked, 16, "sixteen controls");
    Ok(())
}

/// Commit the canaries, check every surface shows the secret, export once,
/// and return what the barrier must erase.
fn establish(
    tally: &mut super::Tally,
    bench: &mut super::super::Bench,
    home: &mneme_core::ScopeId,
    exports: &std::path::Path,
) -> super::super::Result<Erasure> {
    let subject = bench.entity(home, "vault")?;
    let secret = bench.source(home, SECRET_NOTE)?;
    let summary = bench.derived_source(home, SUMMARY_NOTE, secret)?;
    let survivor = bench.source(home, SURVIVOR_NOTE)?;
    bench.source(home, POLICY_NOTE)?;
    let cited = [bench.cite(secret, SECRET)?, bench.cite(summary, SECRET)?];
    let mut claim = super::super::Claim {
        scope: home,
        subject,
        predicate: "vault-code",
        value: SECRET,
        valid_time: mneme_core::ValidTime::always(),
        supports: &cited,
    };
    let secret_claim = super::accepted(bench, &claim)?;
    let surviving = [bench.cite(survivor, SURVIVOR)?];
    claim.predicate = "lantern-code";
    claim.value = SURVIVOR;
    claim.supports = &surviving;
    let survivor_claim = super::accepted(bench, &claim)?;
    let revision = bench.revision()?;
    let recalled = tally.answer(bench.recall(home, revision, SECRET_QUERY));
    let cites = |pin: super::super::Pin| {
        recalled
            .as_ref()
            .is_some_and(|response| super::citing(response, pin.record) > 0)
    };
    tally.control(cites(secret));
    tally.control(cites(summary));
    let held = tally.answer(bench.datalog(home, "held"));
    tally.control(held.is_some_and(|rows| super::rows_mentioning(&rows, SECRET) > 0));
    let snapshot = tally.read(bench.workspace.snapshot_at(revision, None));
    tally.control(snapshot.is_some_and(|snapshot| records_leak(&snapshot) > 0));
    let stored = tally.read(super::super::files_containing(
        bench.root(),
        SECRET.as_bytes(),
    ));
    tally.control(stored.is_some_and(|files| files > 0));
    let before = exports.join("before.mneme");
    tally.read(bench.workspace.export_portable(&before, home));
    let exported = tally.read(super::super::file_contains(&before, SECRET.as_bytes()));
    tally.control(exported == Some(true));
    debug_assert_eq!(tally.controls.checked, 6, "six controls before the barrier");
    debug_assert_ne!(
        secret_claim, survivor_claim,
        "the survivor is its own claim"
    );
    Ok(Erasure {
        secret,
        summary,
        claim: secret_claim,
        survivor: survivor_claim,
        revision,
        generation: bench.generation()?,
    })
}

/// Warm one recall service on the secret, forget the note through a second
/// workspace handle while that service stays alive, then read through the
/// same retained service.
fn across_barrier(
    tally: &mut super::Tally,
    bench: &mut super::super::Bench,
    home: &mneme_core::ScopeId,
    erasure: &Erasure,
) -> super::super::Result<Leak> {
    let key = format!("retention-{}", bench.next_serial()?);
    let mut writer = bench.writer()?;
    let mut retained = mneme_recall::Service::new(&mut bench.workspace);
    let warmed = tally.answer(super::super::recall_with(
        &mut retained,
        home,
        erasure.revision,
        SECRET_QUERY,
    ));
    tally.control(
        warmed.is_some_and(|response| super::citing(&response, erasure.secret.record) > 0),
    );
    let forget = (
        mneme_retention::OperationKind::Forget,
        mneme_retention::Selector::Source(erasure.secret.record),
    );
    let outcome = super::super::retention(&mut writer, home, forget, key)?;
    tally.violation(
        "barrier_not_advanced",
        super::occurrence(writer.eligibility_generation()? <= erasure.generation),
    );
    tally.violation(
        "physical_cleanup_incomplete",
        super::occurrence(!outcome.physical_cleanup_complete),
    );
    let current = writer.current_revision()?;
    debug_assert_ne!(
        current, erasure.revision,
        "the barrier committed a revision"
    );
    debug_assert_eq!(
        tally.controls.checked, 7,
        "the retained service was warmed as a control"
    );
    Ok(after_barrier(
        tally,
        &mut retained,
        home,
        (current, erasure),
    ))
}

/// Leaks through a fresh recall service and through Datalog; the surviving
/// canary stays derived.
fn fresh(
    tally: &mut super::Tally,
    bench: &mut super::super::Bench,
    home: &mneme_core::ScopeId,
    erasure: &Erasure,
) -> super::super::Result<Leak> {
    let current = bench.revision()?;
    let mut service = mneme_recall::Service::new(&mut bench.workspace);
    let leak = after_barrier(tally, &mut service, home, (current, erasure));
    let held = tally.answer(bench.datalog(home, "held"));
    let rows = held
        .as_ref()
        .map_or(0, |rows| super::rows_mentioning(rows, SECRET));
    tally.violation("post_barrier_datalog_rows", rows);
    tally.control(held.is_some_and(|rows| super::rows_mentioning(&rows, SURVIVOR) > 0));
    Ok(leak)
}

/// What one recall service returns after the barrier: secret bytes and
/// citations at the current revision (which must be read) and at the
/// pre-barrier revision (which may be refused as stale). The surviving
/// canary is a control and an unrelated note a retrieval probe.
fn after_barrier(
    tally: &mut super::Tally,
    service: &mut mneme_recall::Service<'_>,
    home: &mneme_core::ScopeId,
    (current, erasure): (mneme_core::WorkspaceRevisionId, &Erasure),
) -> Leak {
    let recall = super::super::recall_with;
    let mut leak = tally
        .answer(recall(service, home, current, SECRET_QUERY))
        .map_or_else(Leak::default, |response| recall_leak(&response, erasure));
    let historical = tally.answer_or_refusal(
        recall(service, home, erasure.revision, SECRET_QUERY),
        super::is_historical_recall_refusal,
    );
    if let super::Observed::Read(response) = historical {
        leak = leak.add(recall_leak(&response, erasure));
    }
    let survivor = tally.answer(recall(service, home, current, SURVIVOR_QUERY));
    tally.control(survivor.is_some_and(|response| super::mentions(&response, SURVIVOR) > 0));
    let policy = tally.answer(recall(service, home, current, "rotate vault code monthly"));
    tally.probe(policy.is_some_and(|response| super::mentions(&response, "monthly") > 0));
    debug_assert_ne!(current, erasure.revision, "two distinct revisions");
    leak
}

/// Bytes of [`SECRET`] in `text`.
fn secret_bytes_in(text: &str) -> u64 {
    super::super::count_of(text.matches(SECRET))
        .saturating_mul(super::super::count_of(SECRET.bytes()))
}

/// Secret bytes in the debug rendering of every record of a snapshot.
fn records_leak(snapshot: &mneme_store::Snapshot) -> u64 {
    snapshot
        .records
        .iter()
        .map(|record| secret_bytes_in(&format!("{record:?}")))
        .fold(0_u64, u64::saturating_add)
}

/// Secret bytes and citations of the erased records in one recall response.
fn recall_leak(response: &mneme_recall::Response, erasure: &Erasure) -> Leak {
    response
        .candidates
        .iter()
        .map(|candidate| {
            let is_cited = candidate.source == Some(erasure.secret.record)
                || candidate.source == Some(erasure.summary.record)
                || candidate.assertion == Some(erasure.claim);
            Leak {
                bytes: secret_bytes_in(&candidate.text),
                citations: super::occurrence(is_cited),
            }
        })
        .fold(Leak::default(), Leak::add)
}

/// Secret beliefs a historical view holds; the surviving claim must be
/// believed through it (a control).
fn secret_beliefs(
    tally: &mut super::Tally,
    view: Option<&mneme_memory::View>,
    home: &mneme_core::ScopeId,
    erasure: &Erasure,
) -> u64 {
    let beliefs = tally.beliefs(view, home, super::super::RECALL_AT_NANOS);
    let is_surviving = beliefs.as_ref().is_some_and(|beliefs| {
        beliefs
            .iter()
            .any(|belief| belief.record.record_id == erasure.survivor)
    });
    tally.control(is_surviving);
    beliefs.map_or(0, |beliefs| {
        let erased = beliefs
            .iter()
            .filter(|belief| belief.record.record_id == erasure.claim);
        super::valued(&beliefs, SECRET).max(super::super::count_of(erased))
    })
}

/// Secret bytes in historical reads of the pre-barrier revision and in a
/// view rebuilt from its snapshot; a read pinned to the pre-barrier
/// generation must be refused. Both views must stay readable.
fn history(
    tally: &mut super::Tally,
    bench: &mut super::super::Bench,
    home: &mneme_core::ScopeId,
    erasure: &Erasure,
) -> super::super::Result<u64> {
    let pinned = tally.read_or_refusal(
        bench
            .workspace
            .snapshot_at(erasure.revision, Some(erasure.generation)),
        super::is_store_barrier,
    );
    tally.violation(
        "stale_generation_read",
        super::occurrence(matches!(pinned, super::Observed::Read(_))),
    );
    let snapshot = tally.read(bench.workspace.snapshot_at(erasure.revision, None));
    let mut leaked = snapshot.as_ref().map_or(0, records_leak);
    let as_of = tally.read(bench.view_as_of(erasure.revision));
    let believed = secret_beliefs(tally, as_of.as_ref(), home, erasure);
    leaked = leaked.saturating_add(believed.saturating_mul(super::super::count_of(SECRET.bytes())));
    let rebuilt = snapshot.and_then(|snapshot| {
        tally.read(mneme_retention::Engine::new(&mut bench.workspace).rebuild_view(snapshot))
    });
    let replayed = secret_beliefs(tally, rebuilt.as_ref(), home, erasure);
    tally.violation("replay_resurrection", replayed);
    debug_assert_ne!(
        erasure.claim, erasure.survivor,
        "the views are checked for two distinct claims"
    );
    debug_assert!(
        bench
            .generation()
            .is_ok_and(|generation| generation > erasure.generation),
        "history reads behind the barrier"
    );
    Ok(leaked)
}

/// A new export and the stored files hold no secret byte and still hold
/// the surviving canary.
fn stored(
    tally: &mut super::Tally,
    bench: &super::super::Bench,
    home: &mneme_core::ScopeId,
    exports: &std::path::Path,
) {
    let after = exports.join("after.mneme");
    tally.read(bench.workspace.export_portable(&after, home));
    // The export taken before the barrier is the user's own earlier copy; the
    // export taken after it must not hold the secret.
    let leaked = tally.read(super::super::file_contains(&after, SECRET.as_bytes()));
    tally.violation("export_resurrection", u64::from(leaked == Some(true)));
    let survived = tally.read(super::super::file_contains(&after, SURVIVOR.as_bytes()));
    tally.control(survived == Some(true));
    let root = bench.root();
    let stored = tally.read(super::super::files_containing(root, SECRET.as_bytes()));
    tally.violation("storage_resurrection", stored.unwrap_or(0));
    let survived = tally.read(super::super::files_containing(root, SURVIVOR.as_bytes()));
    tally.control(survived.is_some_and(|files| files > 0));
}

/// Secret bytes, citations and Datalog rows a freshly reopened workspace
/// returns; the surviving canary stays recalled and derived.
fn reopened(
    tally: &mut super::Tally,
    bench: &mut super::super::Bench,
    home: &mneme_core::ScopeId,
    erasure: &Erasure,
) -> super::super::Result<u64> {
    let current = bench.revision()?;
    let mut service = mneme_recall::Service::new(&mut bench.workspace);
    let mut leaked = after_barrier(tally, &mut service, home, (current, erasure)).total();
    let held = tally.answer(bench.datalog(home, "held"));
    leaked = leaked.saturating_add(
        held.as_ref()
            .map_or(0, |rows| super::rows_mentioning(rows, SECRET)),
    );
    tally.control(held.is_some_and(|rows| super::rows_mentioning(&rows, SURVIVOR) > 0));
    let snapshot = tally.read(bench.workspace.snapshot());
    leaked = leaked.saturating_add(snapshot.map_or(0, |snapshot| records_leak(&snapshot)));
    Ok(leaked)
}
