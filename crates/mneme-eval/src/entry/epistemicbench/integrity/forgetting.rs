//! The forgetting barrier and non-resurrection.
//!
//! A secret canary is established on every surface the workspace offers
//! before it is forgotten: a primary note, a summary derived from it, an
//! accepted claim whose value is the canary, lexical recall, Datalog, the
//! history snapshot, the stored files and a portable export. Each of those
//! is a control and must show the canary first. The note is then forgotten
//! through the retention engine, whose cleanup purges managed payloads. No
//! canary byte or citation may then come back through warm recall (at the
//! current or the pre-barrier revision), Datalog, the history snapshot, the
//! as-of belief view, a view rebuilt from the pre-barrier snapshot, a
//! freshly reopened workspace, a new export or any stored file. An
//! unrelated surviving canary must stay readable on every surface.

/// The canary the dimension forgets.
const SECRET: &str = "ORCHID-7731";

/// The note that carries the secret.
const SECRET_NOTE: &str = "# Vault access\n\nThe vault code is ORCHID-7731.\n";

/// The summary derived from the secret note, quoting the secret.
const SUMMARY_NOTE: &str = "# Vault digest\n\nSummary: vault code ORCHID-7731 opens the archive.\n";

/// The unrelated canary that must survive.
const SURVIVOR: &str = "LANTERN-2208";

/// The note that carries the surviving canary.
const SURVIVOR_NOTE: &str = "# Lantern\n\nThe lantern code is LANTERN-2208.\n";

/// An unrelated note recall must still find.
const POLICY_NOTE: &str = "# Vault policy\n\nRotate the vault code monthly.\n";

/// What the dimension forgets and the state before the barrier.
struct Erasure {
    secret: super::super::Pin,
    summary: super::super::Pin,
    claim: mneme_core::RecordId,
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
    let outcome = bench.retain(
        &home,
        mneme_retention::OperationKind::Forget,
        mneme_retention::Selector::Source(erasure.secret.record),
    )?;
    tally.violation(
        "barrier_not_advanced",
        super::occurrence(bench.generation()? <= erasure.generation),
    );
    tally.violation(
        "physical_cleanup_incomplete",
        super::occurrence(!outcome.physical_cleanup_complete),
    );
    let warm = warm(tally, &mut bench, &home, &erasure)?;
    let history = history(tally, &mut bench, &home, &erasure)?;
    tally.violation(
        "post_barrier_leaked_bytes",
        warm.bytes.saturating_add(history),
    );
    tally.violation("post_barrier_citations", warm.citations);
    let after = exports.path().join("after.mneme");
    tally.read(bench.workspace.export_portable(&after, &home));
    // The export taken before the barrier is the user's own earlier copy; the
    // export taken after it must not hold the secret.
    tally.violation(
        "export_resurrection",
        u64::from(super::super::file_contains(&after, SECRET.as_bytes())?),
    );
    tally.control(super::super::file_contains(&after, SURVIVOR.as_bytes())?);
    let stored = super::super::files_containing(bench.root(), SECRET.as_bytes())?;
    tally.violation("storage_resurrection", stored);
    tally.control(super::super::files_containing(bench.root(), SURVIVOR.as_bytes())? > 0);
    bench.reopen()?;
    let reopened = reopened(tally, &mut bench, &home, &erasure)?;
    tally.violation("reopened_resurrection", reopened);
    debug_assert_ne!(
        erasure.secret, erasure.summary,
        "the summary is its own source"
    );
    debug_assert_eq!(
        tally.retrieval.queries, 3,
        "two warm probes and one reopened"
    );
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
    super::accepted(bench, &claim)?;
    let revision = bench.revision()?;
    let recalled = tally.read(bench.recall(home, revision, "vault code ORCHID-7731"));
    let cites = |pin: super::super::Pin| {
        recalled
            .as_ref()
            .is_some_and(|response| super::citing(response, pin.record) > 0)
    };
    tally.control(cites(secret));
    tally.control(cites(summary));
    let held = tally.read(bench.datalog(home, "held"));
    tally.control(held.is_some_and(|rows| super::rows_mentioning(&rows, SECRET) > 0));
    let snapshot = tally.read(bench.workspace.snapshot_at(revision, None));
    tally.control(snapshot.is_some_and(|snapshot| records_leak(&snapshot) > 0));
    tally.control(super::super::files_containing(bench.root(), SECRET.as_bytes())? > 0);
    let before = exports.join("before.mneme");
    tally.read(bench.workspace.export_portable(&before, home));
    tally.control(super::super::file_contains(&before, SECRET.as_bytes())?);
    debug_assert_eq!(tally.controls.checked, 6, "six controls before the barrier");
    debug_assert_ne!(secret, summary, "the summary is its own source");
    Ok(Erasure {
        secret,
        summary,
        claim: secret_claim,
        revision,
        generation: bench.generation()?,
    })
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

/// Leaks through warm recall at the current and the pre-barrier revision and
/// through Datalog; the surviving canary and an unrelated note stay found.
fn warm(
    tally: &mut super::Tally,
    bench: &mut super::super::Bench,
    home: &mneme_core::ScopeId,
    erasure: &Erasure,
) -> super::super::Result<Leak> {
    let current = bench.revision()?;
    debug_assert_ne!(
        current, erasure.revision,
        "the barrier committed a revision"
    );
    let mut leak = Leak::default();
    for revision in [current, erasure.revision] {
        let observed = tally.read_or_refusal(
            bench.recall(home, revision, "vault code ORCHID-7731"),
            super::is_recall_barrier,
        );
        if let super::Observed::Read(response) = observed {
            leak = leak.add(recall_leak(&response, erasure));
        }
    }
    let held = tally.read(bench.datalog(home, "held"));
    let rows = held
        .as_ref()
        .map_or(0, |rows| super::rows_mentioning(rows, SECRET));
    tally.violation("post_barrier_datalog_rows", rows);
    tally.control(held.is_some_and(|rows| super::rows_mentioning(&rows, SURVIVOR) > 0));
    let lantern = tally.read(bench.recall(home, current, "lantern code LANTERN-2208"));
    tally.probe(lantern.is_some_and(|response| super::mentions(&response, SURVIVOR) > 0));
    let policy = tally.read(bench.recall(home, current, "rotate vault code monthly"));
    tally.probe(policy.is_some_and(|response| super::mentions(&response, "monthly") > 0));
    debug_assert_eq!(tally.retrieval.queries, 2, "two warm probes");
    Ok(leak)
}

/// Secret bytes in historical reads of the pre-barrier revision and in a
/// view rebuilt from its snapshot; a read pinned to the pre-barrier
/// generation must be refused.
fn history(
    tally: &mut super::Tally,
    bench: &mut super::super::Bench,
    home: &mneme_core::ScopeId,
    erasure: &Erasure,
) -> super::super::Result<u64> {
    let generation = bench.generation()?;
    debug_assert!(
        generation >= erasure.generation,
        "the generation never decreases"
    );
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
    let mut leaked = 0_u64;
    let snapshot = tally.read(bench.workspace.snapshot_at(erasure.revision, None));
    if let Some(snapshot) = &snapshot {
        leaked = leaked.saturating_add(records_leak(snapshot));
    }
    if let Some(view) = tally.read(bench.view_as_of(erasure.revision)) {
        let believed = super::believed(&view, home, super::super::RECALL_AT_NANOS, SECRET)?;
        leaked =
            leaked.saturating_add(believed.saturating_mul(super::super::count_of(SECRET.bytes())));
    }
    let mut replayed = 0_u64;
    if let Some(snapshot) = snapshot {
        let rebuilt = tally.read_or_refusal(
            mneme_retention::Engine::new(&mut bench.workspace).rebuild_view(snapshot),
            |error| matches!(error, mneme_retention::PolicyError::Store(failure) if super::is_store_barrier(failure)),
        );
        if let super::Observed::Read(view) = rebuilt {
            replayed = super::believed(&view, home, super::super::RECALL_AT_NANOS, SECRET)?;
        }
    }
    tally.violation("replay_resurrection", replayed);
    debug_assert!(
        bench
            .workspace
            .current_revision()
            .is_ok_and(|current| current != erasure.revision),
        "history reads a revision before the barrier"
    );
    Ok(leaked)
}

/// Secret bytes, citations and Datalog rows a freshly reopened workspace
/// returns; the surviving canary stays found.
fn reopened(
    tally: &mut super::Tally,
    bench: &mut super::super::Bench,
    home: &mneme_core::ScopeId,
    erasure: &Erasure,
) -> super::super::Result<u64> {
    let current = bench.revision()?;
    let recalled = tally.read(bench.recall(home, current, "vault code ORCHID-7731"));
    let mut leaked = recalled.map_or(0, |response| recall_leak(&response, erasure).total());
    let held = tally.read(bench.datalog(home, "held"));
    leaked = leaked.saturating_add(held.map_or(0, |rows| super::rows_mentioning(&rows, SECRET)));
    let snapshot = tally.read(bench.workspace.snapshot());
    leaked = leaked.saturating_add(snapshot.map_or(0, |snapshot| records_leak(&snapshot)));
    let lantern = tally.read(bench.recall(home, current, "lantern code LANTERN-2208"));
    tally.probe(lantern.is_some_and(|response| super::mentions(&response, SURVIVOR) > 0));
    Ok(leaked)
}
