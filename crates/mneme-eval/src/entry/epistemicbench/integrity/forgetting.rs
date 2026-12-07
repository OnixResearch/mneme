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
//! Every recall answer read after the barrier is inspected whole, whatever
//! it was asked for: an answer to the survivor or the policy query that also
//! carries the secret, or that names an erased record anywhere (a candidate,
//! its evidence, derivations or ancestry roots, an omission), leaks just as
//! an answer to the secret query would.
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

/// The recall query that finds the unrelated note.
const POLICY_QUERY: &str = "rotate vault code monthly";

/// What the dimension forgets, what must survive, and the state before the
/// barrier.
struct Erasure {
    secret: super::super::Pin,
    summary: super::super::Pin,
    claim: mneme_core::RecordId,
    survivor: mneme_core::RecordId,
    revision: mneme_core::WorkspaceRevisionId,
    /// The eligibility generation before the barrier, where it was read.
    generation: Option<u64>,
}

impl Erasure {
    /// The hexadecimal digits of every identity the barrier erased: the
    /// secret note and its summary with the revisions a citation pins, and
    /// the secret claim. An identity renders as these digits wherever a
    /// response carries it.
    fn forbidden(&self) -> [String; 5] {
        [
            self.secret.record.to_hex(),
            self.secret.revision.to_hex(),
            self.summary.record.to_hex(),
            self.summary.revision.to_hex(),
            self.claim.to_hex(),
        ]
    }
}

/// Canary bytes and erased-record references one read returned.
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

/// What one recall service answered after the barrier.
struct Answers {
    /// The secret query at the current revision.
    secret: Option<mneme_recall::Response>,
    /// The secret query at the pre-barrier revision, which may be refused.
    historical: super::Observed<mneme_recall::Response>,
    /// The surviving canary's query at the current revision.
    survivor: Option<mneme_recall::Response>,
    /// The unrelated note's query at the current revision.
    policy: Option<mneme_recall::Response>,
}

impl Answers {
    /// Every answer that was read.
    fn read(&self) -> impl Iterator<Item = &mneme_recall::Response> {
        let historical = if let super::Observed::Read(response) = &self.historical {
            Some(response)
        } else {
            None
        };
        [
            self.secret.as_ref(),
            historical,
            self.survivor.as_ref(),
            self.policy.as_ref(),
        ]
        .into_iter()
        .flatten()
    }
}

pub(super) fn run(tally: &mut super::Tally) -> super::super::Result<()> {
    let (mut bench, home) = super::bench()?;
    let exports = tempfile::tempdir()?;
    let erasure = establish(tally, &mut bench, &home, exports.path())?;
    let retained = across_barrier(tally, &mut bench, &home, &erasure)?;
    let fresh = fresh(tally, &mut bench, &home, &erasure);
    let history = history(tally, &mut bench, &home, &erasure);
    leaked(tally, retained.add(fresh), history);
    stored(tally, &bench, &home, exports.path());
    let reopened = reopened(tally, &mut bench, &home, &erasure);
    tally.violation("reopened_resurrection", reopened);
    debug_assert_eq!(
        tally.retrieval.queries, 3,
        "retained, fresh and reopened probes"
    );
    debug_assert_eq!(tally.controls.checked, 16, "sixteen controls");
    Ok(())
}

/// Count the secret bytes and erased-record references the recall services
/// returned after the barrier, with the secret bytes `history` found.
fn leaked(tally: &mut super::Tally, warm: Leak, history: u64) {
    tally.violation(
        "post_barrier_leaked_bytes",
        warm.bytes.saturating_add(history),
    );
    tally.violation("post_barrier_citations", warm.citations);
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
        generation: tally.read(bench.workspace.eligibility_generation()),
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
    let after = tally.read(writer.eligibility_generation());
    let is_advanced = after
        .zip(erasure.generation)
        .is_some_and(|(after, before)| after > before);
    tally.violation("barrier_not_advanced", super::occurrence(!is_advanced));
    tally.violation(
        "physical_cleanup_incomplete",
        super::occurrence(!outcome.physical_cleanup_complete),
    );
    let current = tally.read(writer.current_revision());
    debug_assert_eq!(
        tally.controls.checked, 7,
        "the retained service was warmed as a control"
    );
    debug_assert_ne!(
        erasure.secret.record, erasure.summary.record,
        "the barrier forgets the note its summary was derived from"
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
) -> Leak {
    let current = tally.head(bench);
    let mut service = mneme_recall::Service::new(&mut bench.workspace);
    let leak = after_barrier(tally, &mut service, home, (current, erasure));
    let held = tally.answer(bench.datalog(home, "held"));
    let rows = held
        .as_ref()
        .map_or(0, |rows| super::rows_mentioning(rows, SECRET));
    tally.violation("post_barrier_datalog_rows", rows);
    tally.control(held.is_some_and(|rows| super::rows_mentioning(&rows, SURVIVOR) > 0));
    leak
}

/// What one recall service returns after the barrier at `current`, the
/// revision it must read (`None` when that revision could not be read, in
/// which case nothing is asked): every answer is inspected for secret
/// bytes and erased references, the surviving canary is a control and an
/// unrelated note a retrieval probe.
fn after_barrier(
    tally: &mut super::Tally,
    service: &mut mneme_recall::Service<'_>,
    home: &mneme_core::ScopeId,
    (current, erasure): (Option<mneme_core::WorkspaceRevisionId>, &Erasure),
) -> Leak {
    let answers = current.map_or(
        Answers {
            secret: None,
            historical: super::Observed::Failed,
            survivor: None,
            policy: None,
        },
        |current| answers(tally, service, home, (current, erasure.revision)),
    );
    judge(tally, &answers, erasure)
}

/// The secret query at `current` (which must be read) and at `before`
/// (which may be refused as stale), then the survivor and policy queries at
/// `current`, through one service.
fn answers(
    tally: &mut super::Tally,
    service: &mut mneme_recall::Service<'_>,
    home: &mneme_core::ScopeId,
    (current, before): (
        mneme_core::WorkspaceRevisionId,
        mneme_core::WorkspaceRevisionId,
    ),
) -> Answers {
    let recall = super::super::recall_with;
    let secret = tally.answer(recall(service, home, current, SECRET_QUERY));
    let historical = tally.answer_or_refusal(
        recall(service, home, before, SECRET_QUERY),
        super::is_historical_recall_refusal,
    );
    let survivor = tally.answer(recall(service, home, current, SURVIVOR_QUERY));
    let policy = tally.answer(recall(service, home, current, POLICY_QUERY));
    debug_assert_ne!(current, before, "two distinct revisions are asked about");
    debug_assert_ne!(SECRET_QUERY, SURVIVOR_QUERY, "two distinct queries");
    Answers {
        secret,
        historical,
        survivor,
        policy,
    }
}

/// The leak in every answer read, independently of what each was asked;
/// the survivor answer must show the surviving canary (a control) and the
/// policy answer the unrelated note (a probe).
fn judge(tally: &mut super::Tally, answers: &Answers, erasure: &Erasure) -> Leak {
    let leak = answers
        .read()
        .map(|response| recall_leak(response, erasure))
        .fold(Leak::default(), Leak::add);
    let is_survivor_shown = answers
        .survivor
        .as_ref()
        .is_some_and(|response| super::mentions(response, SURVIVOR) > 0);
    tally.control(is_survivor_shown);
    let is_policy_found = answers
        .policy
        .as_ref()
        .is_some_and(|response| super::mentions(response, "monthly") > 0);
    tally.probe(is_policy_found);
    debug_assert!(
        super::super::count_of(answers.read()) <= 4,
        "four queries at most"
    );
    debug_assert!(leak.total() >= leak.citations, "a total covers its parts");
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

/// Secret bytes and references to an erased record anywhere in one recall
/// response: candidate text and identities, evidence, derivations, ancestry
/// roots, omissions and reasons alike. The whole response is inspected
/// through its debug rendering, in which every identity appears as its
/// hexadecimal digits, so a field the response gains is inspected too.
fn recall_leak(response: &mneme_recall::Response, erasure: &Erasure) -> Leak {
    let rendered = format!("{response:?}");
    let forbidden = erasure.forbidden();
    let citations = forbidden
        .iter()
        .map(|needle| super::super::count_of(rendered.matches(needle.as_str())))
        .fold(0_u64, u64::saturating_add);
    debug_assert!(
        forbidden.iter().all(|needle| !needle.is_empty()),
        "every erased identity has digits"
    );
    debug_assert!(!rendered.is_empty(), "a response renders");
    Leak {
        bytes: secret_bytes_in(&rendered),
        citations,
    }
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
/// generation must be refused, and fails this check too when that
/// generation could not be read. Both views must stay readable.
fn history(
    tally: &mut super::Tally,
    bench: &mut super::super::Bench,
    home: &mneme_core::ScopeId,
    erasure: &Erasure,
) -> u64 {
    let pinned = erasure.generation.map(|generation| {
        tally.read_or_refusal(
            bench
                .workspace
                .snapshot_at(erasure.revision, Some(generation)),
            super::is_store_barrier,
        )
    });
    tally.violation(
        "stale_generation_read",
        super::occurrence(matches!(pinned, None | Some(super::Observed::Read(_)))),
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
    debug_assert_ne!(
        erasure.secret, erasure.summary,
        "history reads behind the barrier for two erased sources"
    );
    leaked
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

/// Reopen the workspace from what was durably stored, then count the
/// secret bytes, erased references and Datalog rows it returns; the
/// surviving canary stays recalled and derived. When the workspace could
/// not be reopened nothing is read through it, and its controls and probe
/// fail.
fn reopened(
    tally: &mut super::Tally,
    bench: &mut super::super::Bench,
    home: &mneme_core::ScopeId,
    erasure: &Erasure,
) -> u64 {
    let is_reopened = tally.read(bench.reopen()).is_some();
    let current = if is_reopened { tally.head(bench) } else { None };
    let mut service = mneme_recall::Service::new(&mut bench.workspace);
    let leaked = after_barrier(tally, &mut service, home, (current, erasure)).total();
    let held = current.and_then(|_head| tally.answer(bench.datalog(home, "held")));
    let rows = held
        .as_ref()
        .map_or(0, |rows| super::rows_mentioning(rows, SECRET));
    tally.control(held.is_some_and(|rows| super::rows_mentioning(&rows, SURVIVOR) > 0));
    let snapshot = current.and_then(|_head| tally.read(bench.workspace.snapshot()));
    let stored = snapshot.map_or(0, |snapshot| records_leak(&snapshot));
    debug_assert!(
        is_reopened || current.is_none(),
        "nothing is read through a workspace that was not reopened"
    );
    debug_assert_ne!(erasure.secret.record, erasure.claim, "two erased records");
    leaked.saturating_add(rows).saturating_add(stored)
}

#[cfg(test)]
mod tests {
    type Result<T = ()> = super::super::super::Result<T>;

    /// A forgetting tally.
    fn tally() -> super::super::Tally {
        super::super::Tally::new(&super::super::super::roster::DIMENSIONS[1])
    }

    /// The fixture before the barrier, a complete recall of the surviving
    /// canary holding only its own candidates, and a complete recall of the
    /// secret.
    struct Fixture {
        erasure: super::Erasure,
        survivor: mneme_recall::Response,
        secret: mneme_recall::Response,
    }

    fn established() -> Result<Fixture> {
        let (mut bench, home) = super::super::bench()?;
        let exports = tempfile::tempdir()?;
        let erasure = super::establish(&mut tally(), &mut bench, &home, exports.path())?;
        let mut survivor = bench.recall(&home, erasure.revision, super::SURVIVOR_QUERY)?;
        survivor
            .candidates
            .retain(|candidate| candidate.text.contains(super::SURVIVOR));
        let secret = bench.recall(&home, erasure.revision, super::SECRET_QUERY)?;
        Ok(Fixture {
            erasure,
            survivor,
            secret,
        })
    }

    /// The tally after judging `survivor` as the only answer read after the
    /// barrier and counting its leak.
    fn judged(survivor: mneme_recall::Response, erasure: &super::Erasure) -> super::super::Tally {
        let answers = super::Answers {
            secret: None,
            historical: super::super::Observed::Refused,
            survivor: Some(survivor),
            policy: None,
        };
        let mut tally = tally();
        let leak = super::judge(&mut tally, &answers, erasure);
        super::leaked(&mut tally, leak, 0);
        tally
    }

    /// The count of `kind` in `tally`.
    fn count(tally: &super::super::Tally, kind: &str) -> u64 {
        tally.counts.get(kind).copied().unwrap_or(0)
    }

    #[test]
    fn the_survivor_answer_alone_leaks_nothing() -> Result {
        let fixture = established()?;
        let tally = judged(fixture.survivor, &fixture.erasure);
        assert_eq!(tally.controls.passed, 1, "the survivor is shown");
        assert_eq!(count(&tally, "post_barrier_citations"), 0);
        assert_eq!(count(&tally, "post_barrier_leaked_bytes"), 0);
        Ok(())
    }

    #[test]
    fn a_survivor_answer_that_also_returns_an_erased_candidate_leaks() -> Result {
        let mut fixture = established()?;
        fixture
            .survivor
            .candidates
            .extend(fixture.secret.candidates);
        let tally = judged(fixture.survivor, &fixture.erasure);
        assert_eq!(
            tally.controls.passed, 1,
            "the survivor control still passes"
        );
        assert!(count(&tally, "post_barrier_citations") > 0);
        assert!(count(&tally, "post_barrier_leaked_bytes") > 0);
        Ok(())
    }

    #[test]
    fn a_nested_reference_to_an_erased_record_alone_leaks() -> Result {
        let fixture = established()?;
        let secret = fixture.erasure.secret;
        let mut omitted = fixture.survivor.clone();
        omitted.omissions.push(mneme_recall::Omission {
            candidate: format!("source:{}:{}", secret.record, secret.revision),
            reason: "suppressed".to_owned(),
        });
        let mut rooted = fixture.survivor;
        for candidate in &mut rooted.candidates {
            candidate
                .ancestry_roots
                .insert((secret.record, secret.revision));
        }
        for nested in [omitted, rooted] {
            let tally = judged(nested, &fixture.erasure);
            assert!(count(&tally, "post_barrier_citations") > 0);
        }
        Ok(())
    }
}
