//! Tests of the cached note index and its delta refresh.
#![allow(clippy::expect_used)]

use super::*;
use crate::notes::{IndexRefresh, Vault, creation};

type Outcome = Result<(), Box<dyn std::error::Error>>;

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
}

/// The index the vault cached last.
fn cached(vault: &Vault) -> Result<std::sync::Arc<CachedIndex>, Box<dyn std::error::Error>> {
    Ok(vault.cached_index().ok_or("no index was cached")?)
}

/// Cache `index` in place of the cached one, keeping the state that one
/// was read under.
fn recache(vault: &Vault, index: mneme_notes::vault::NoteIndex) -> Outcome {
    let current = cached(vault)?;
    replace_cached(
        vault,
        CachedIndex {
            index,
            ..copy_of(&current)
        },
    );
    Ok(())
}

/// Every part of `cached`, shared.
fn copy_of(cached: &CachedIndex) -> CachedIndex {
    CachedIndex {
        index: cached.index.clone(),
        sequence: cached.sequence,
        observed: cached.observed,
        custody: cached.custody.clone(),
        sources: std::sync::Arc::clone(&cached.sources),
        media: std::sync::Arc::clone(&cached.media),
        bounds: cached.bounds.clone(),
    }
}

/// Put `cached` in the vault's slot, whatever it holds.
fn replace_cached(vault: &Vault, cached: CachedIndex) -> std::sync::Arc<CachedIndex> {
    let cached = std::sync::Arc::new(cached);
    vault
        .index_cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .cached = Some(std::sync::Arc::clone(&cached));
    cached
}

/// Read a candidate index of the current revision without publishing it.
fn read_candidate(
    vault: &Vault,
) -> Result<(mneme_store::Workspace, Box<CachedIndex>, IndexRefresh), Box<dyn std::error::Error>> {
    let mut workspace = vault.open_workspace_handle()?;
    let state = ReadState::read(&workspace, vault.scope())?;
    let drafts = crate::model::views::persistence::DraftStore::new(vault.root());
    match vault.rebuild(&mut workspace, &state, &drafts, "test read".to_owned())? {
        Read::Candidate(candidate, refresh) => Ok((workspace, candidate, refresh)),
        Read::Moved(reason) => Err(reason.into()),
    }
}

/// Commit a new revision of `document` in `to`, as promoting a
/// hypothesis record into an operational scope does.
fn promote(
    root: &std::path::Path,
    document: mneme_core::RecordId,
    to: &mneme_core::ScopeId,
) -> Outcome {
    let mut workspace = mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )?;
    let current = workspace
        .current_record(document)?
        .ok_or("the note is missing")?;
    let base = workspace.current_revision()?;
    workspace.commit(mneme_store::CommitCommand {
        base,
        actor: "ui-test".to_owned(),
        scope: to.clone(),
        idempotency_key: format!("promote-{document}"),
        records: vec![mneme_store::RecordDraft {
            schema_version: current.schema_version,
            kind: current.kind,
            record_id: document,
            revision_id: mneme_core::RevisionId::from_bytes(mneme_store::payload::random_bytes()?),
            predecessor: Some(current.revision_id),
            scope: to.clone(),
            payload: current.payload,
        }],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;
    Ok(())
}

#[test]
fn a_cached_index_whose_revision_the_ledger_lacks_is_rebuilt() -> Outcome {
    let temp = tempfile::tempdir()?;
    let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
    let note = vault.create_note("First", mneme_notes::Format::AsciiDoc)?;
    let (served, _) = vault.refresh_index()?;
    // Cache an index of a revision the ledger never committed, holding a
    // note the current revision does not list.
    let mut key = served.key().clone();
    key.revision = mneme_core::WorkspaceRevisionId::from_bytes([0xEE; 16]);
    let ghost = mneme_core::RecordId::from_bytes([0xEF; 16]);
    let stale = mneme_notes::vault::NoteIndex::build(mneme_notes::ports::Catalog {
        key,
        notes: vec![mneme_notes::ports::CatalogNote {
            document: ghost,
            title: "Ghost".to_owned(),
            path: Some("ghost.adoc".to_owned()),
            text: mneme_notes::ports::NoteText::Text("= Ghost\n".to_owned()),
            has_draft: false,
            recognized: Vec::new(),
        }],
    });
    recache(&vault, stale)?;
    let (index, refresh) = vault.refresh_index()?;
    assert!(
        matches!(&refresh, IndexRefresh::Rebuilt(reason) if reason.contains("revision delta")),
        "{refresh:?}"
    );
    assert!(index.note(ghost).is_none());
    assert!(index.note(note).is_some());
    assert_eq!(index, served);
    Ok(())
}

#[test]
fn an_omitted_note_leaving_a_truncated_index_rebuilds_it() -> Outcome {
    let temp = tempfile::tempdir()?;
    let hypothesis = mneme_core::ScopeId::new(mneme_core::ScopeClass::Hypothesis, "ideas")?;
    let vault = Vault::ensure(temp.path(), "ui-test", hypothesis)?;
    for title in ["Alpha", "Beta", "Gamma"] {
        vault.create_note(title, mneme_notes::Format::AsciiDoc)?;
    }
    let (full, _) = vault.refresh_index()?;
    let omitted = full
        .notes()
        .find(|note| note.title == "Gamma")
        .map(|note| note.document)
        .ok_or("Gamma is not indexed")?;
    // The vault indexed up to a bound of two notes: Gamma sorts last and
    // is omitted, so the index reports three notes and is incomplete.
    let bounded = mneme_notes::vault::NoteIndex::build_with_limit(vault.catalog()?, 2);
    assert!(bounded.is_truncated());
    assert!(bounded.note(omitted).is_none());
    recache(&vault, bounded)?;
    // The omitted note leaves the vault's scope without an erasure
    // barrier. A delta cannot remove a note the index never held, so the
    // whole catalog is read again: 3 -> 2 notes, complete.
    promote(temp.path(), omitted, &scope())?;
    let (index, refresh) = vault.refresh_index()?;
    assert!(
        matches!(&refresh, IndexRefresh::Rebuilt(reason) if reason.contains("bound")),
        "{refresh:?}"
    );
    assert_eq!(index.total(), 2);
    assert!(!index.is_truncated());
    assert!(index.note(omitted).is_none());
    assert_eq!(
        index,
        mneme_notes::vault::NoteIndex::build(vault.catalog()?)
    );
    Ok(())
}

#[test]
fn a_read_overtaken_by_an_erasure_barrier_is_neither_cached_nor_served() -> Outcome {
    let temp = tempfile::tempdir()?;
    let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
    vault.create_note("First", mneme_notes::Format::AsciiDoc)?;
    vault.refresh_index()?;
    let before = cached(&vault)?;
    let (reader, candidate, refresh) = read_candidate(&vault)?;
    // The barrier lands after the read and before its publication.
    vault
        .open_workspace_handle()?
        .advance_eligibility_barrier()?;
    assert!(matches!(
        vault.publish(&reader, *candidate, refresh)?,
        Attempt::Moved(_)
    ));
    assert!(std::sync::Arc::ptr_eq(&before, &cached(&vault)?));
    let (_, refresh) = vault.refresh_index()?;
    assert!(
        matches!(&refresh, IndexRefresh::Rebuilt(reason) if reason.contains("erasure generation")),
        "{refresh:?}"
    );
    Ok(())
}

/// Bounded contention window held inside the publication guard so a writer that
/// failed to block on `exclusive_sweep_lock()` would complete during it.
const CONTENTION_WINDOW: std::time::Duration = std::time::Duration::from_millis(100);

/// A writer started on another thread between a publication's check and
/// its caching, whether the guard opposed the exclusive lock, and whether
/// the writer stayed blocked until the guard was released.
struct Contender {
    writer: Option<std::thread::JoinHandle<bool>>,
    done: Option<std::sync::mpsc::Receiver<bool>>,
    was_held_off: bool,
    stayed_blocked: bool,
}

type SharedContender = std::rc::Rc<std::cell::RefCell<Contender>>;

/// Land `write` on another thread from inside the publication's guard: the
/// hook waits at a barrier for the writer to start, verifies the workspace's
/// exclusive lock cannot be taken while the guard is held, and holds the guard
/// for [`CONTENTION_WINDOW`] while confirming the writer does not finish until
/// the guard drops.
fn contend_during_publication(
    root: &std::path::Path,
    write: impl FnOnce(&std::path::Path) -> bool + Send + 'static,
) -> SharedContender {
    let contender = std::rc::Rc::new(std::cell::RefCell::new(Contender {
        writer: None,
        done: None,
        was_held_off: false,
        stayed_blocked: false,
    }));
    let slot = std::rc::Rc::clone(&contender);
    let root = root.to_path_buf();
    BEFORE_CACHING.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            let started = std::sync::Arc::new(std::sync::Barrier::new(2));
            let writer_started = std::sync::Arc::clone(&started);
            let (done_tx, done_rx) = std::sync::mpsc::sync_channel(1);
            let writer_root = root.clone();
            let writer = std::thread::spawn(move || {
                writer_started.wait();
                let landed = write(&writer_root);
                done_tx.send(landed).expect("contender keeps receiver");
                landed
            });
            started.wait();
            let lock = std::fs::File::open(root.join(mneme_store::coordinator::LOCK_FILE));
            let was_held_off = lock.is_ok_and(|file| {
                matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock))
            });
            let finished_under_guard = done_rx.recv_timeout(CONTENTION_WINDOW).is_ok();
            let stayed_blocked = !finished_under_guard && !writer.is_finished();
            let mut slot = slot.borrow_mut();
            slot.writer = Some(writer);
            slot.done = Some(done_rx);
            slot.was_held_off = was_held_off;
            slot.stayed_blocked = stayed_blocked;
        }));
    });
    contender
}

/// Whether the contending writer started, was held off and blocked by the
/// guard, and landed cleanly once the publication returned.
fn contender_landed(contender: &SharedContender) -> Result<bool, Box<dyn std::error::Error>> {
    let mut contender = contender.borrow_mut();
    assert!(
        contender.was_held_off,
        "the guard did not oppose the exclusive lock"
    );
    assert!(
        contender.stayed_blocked,
        "the contending writer finished while the publication guard was still held"
    );
    let writer = contender.writer.take().ok_or("the writer never started")?;
    let landed = writer.join().map_err(|_| "the writer panicked")?;
    let received = contender
        .done
        .take()
        .ok_or("missing contender channel")?
        .recv()?;
    assert_eq!(landed, received);
    Ok(landed)
}

fn config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    )
}

/// A restore marked while a publication holds the eligibility guard waits
/// for the guard (`open_restored` takes the exclusive workspace lock), so
/// the index checked under the guard is served, and the next read is
/// denied.
#[test]
fn a_restore_marked_during_publication_waits_for_the_guard_and_denies_the_next_read() -> Outcome {
    let temp = tempfile::tempdir()?;
    let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
    vault.create_note("First", mneme_notes::Format::AsciiDoc)?;
    vault.refresh_index()?;
    let (reader, candidate, refresh) = read_candidate(&vault)?;
    let contender = contend_during_publication(temp.path(), |root| {
        mneme_store::Workspace::open_restored(root, config()).is_ok()
    });
    let published = vault.publish(&reader, *candidate, refresh)?;
    drop(reader);
    assert!(
        matches!(published, Attempt::Served(..)),
        "the restore landed under the guard"
    );
    assert!(contender_landed(&contender)?, "the restore was not marked");
    let Err(error) = vault.refresh_index() else {
        return Err("an index was served after a restore became pending".into());
    };
    assert!(withholds_index(&error), "{error}");
    Ok(())
}

/// Portable retention merged while a publication holds the eligibility
/// guard waits for the guard (`merge_portable_retention` takes the
/// exclusive workspace lock), so the index checked under the guard is
/// served, and the next read rebuilds without the forgotten note.
#[test]
fn portable_retention_merged_during_publication_waits_for_the_guard_and_is_read_next() -> Outcome {
    let temp = tempfile::tempdir()?;
    let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
    let note = vault.create_note("First", mneme_notes::Format::AsciiDoc)?;
    vault.refresh_index()?;
    let generation = vault.open_workspace_handle()?.eligibility_generation()?;
    let (reader, candidate, refresh) = read_candidate(&vault)?;
    let vault_scope = scope();
    let delta = mneme_store::portability::PortableDelta {
        scope: vault_scope.clone(),
        remote_revision: reader.current_revision()?,
        remote_sequence: reader.current_sequence()?,
        revisions: Vec::new(),
        blobs: Vec::new(),
        retention: Some(mneme_store::portability::PortableRetentionState {
            generation: generation.max(1),
            suppressions: vec![mneme_store::portability::PortableSuppression {
                target: note,
                revision: None,
                target_kind: "document".to_owned(),
                mode: mneme_store::SuppressionMode::Forgotten,
                content_digest: None,
                generation: generation.max(1),
            }],
            prunings: Vec::new(),
            key_punctures: Vec::new(),
        }),
    };
    let contender = contend_during_publication(temp.path(), move |root| {
        mneme_store::Workspace::open(root, config()).is_ok_and(|mut workspace| {
            mneme_store::portability::ingest_delta(&delta, &mut workspace).is_ok()
        })
    });
    let published = vault.publish(&reader, *candidate, refresh)?;
    drop(reader);
    assert!(
        matches!(published, Attempt::Served(..)),
        "the merge landed under the guard"
    );
    assert!(contender_landed(&contender)?, "the merge failed");
    let after = vault.open_workspace_handle()?;
    assert!(
        after.eligibility_generation()? > generation,
        "the portable retention merge did not land"
    );
    let (index, refresh) = vault.refresh_index()?;
    assert!(matches!(refresh, IndexRefresh::Rebuilt(_)), "{refresh:?}");
    assert!(index.note(note).is_none(), "the forgotten note was served");
    Ok(())
}

#[test]
fn a_delta_beyond_the_document_record_bound_is_decided_by_a_full_read() -> Outcome {
    let temp = tempfile::tempdir()?;
    let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
    vault.create_note("First", mneme_notes::Format::AsciiDoc)?;
    vault.refresh_index()?;
    let current = cached(&vault)?;
    // The indexed revision held exactly as many records as one document
    // read admits; any commit adding a record goes beyond it.
    let mut bounds = current.bounds.clone();
    bounds.records = CONTEXT_RECORD_BOUND;
    replace_cached(
        &vault,
        CachedIndex {
            bounds,
            ..copy_of(&current)
        },
    );
    vault.create_note("Second", mneme_notes::Format::AsciiDoc)?;
    let (index, refresh) = vault.refresh_index()?;
    assert!(
        matches!(&refresh, IndexRefresh::Rebuilt(reason) if reason.contains("record bound")),
        "{refresh:?}"
    );
    assert_eq!(
        index,
        mneme_notes::vault::NoteIndex::build(vault.catalog()?)
    );
    Ok(())
}

#[test]
fn a_source_change_while_an_ancestry_is_cut_at_its_bound_reads_every_note() -> Outcome {
    let temp = tempfile::tempdir()?;
    let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
    let first = vault.create_note("First", mneme_notes::Format::AsciiDoc)?;
    let second = vault.create_note("Second", mneme_notes::Format::AsciiDoc)?;
    vault.refresh_index()?;
    let current = cached(&vault)?;
    // The second note's ancestry was cut at its bound: which sources it
    // reads is unknown, so a changed source cannot be mapped to notes.
    let mut sources = (*current.sources).clone();
    sources.incomplete.insert(second);
    replace_cached(
        &vault,
        CachedIndex {
            sources: std::sync::Arc::new(sources),
            ..copy_of(&current)
        },
    );
    let mut controller = vault.open_note(first)?;
    controller.set_draft("= First\n\nnew words\n")?;
    controller.save_draft()?;
    let (_, refresh) = vault.refresh_index()?;
    assert!(
        matches!(&refresh, IndexRefresh::Rebuilt(reason) if reason.contains("ancestry")),
        "{refresh:?}"
    );
    Ok(())
}

#[test]
fn a_delta_whose_document_read_reaches_the_history_bound_is_decided_by_a_full_read() -> Outcome {
    let temp = tempfile::tempdir()?;
    let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
    vault.create_note("First", mneme_notes::Format::AsciiDoc)?;
    vault.refresh_index()?;
    let current = cached(&vault)?;
    // A document read of the indexed revision loads as many retained
    // source revisions as it admits; any change to the pins it visits is
    // decided by a full read, which reports whether it still admits them.
    let mut bounds = current.bounds.clone();
    let mut pins = (*bounds.pins).clone();
    pins.history = CONTEXT_RECORD_BOUND;
    bounds.pins = std::sync::Arc::new(pins);
    replace_cached(
        &vault,
        CachedIndex {
            bounds,
            ..copy_of(&current)
        },
    );
    vault.create_note("Second", mneme_notes::Format::AsciiDoc)?;
    let (index, refresh) = vault.refresh_index()?;
    assert!(
        matches!(&refresh, IndexRefresh::Rebuilt(reason) if reason.contains("history bound")),
        "{refresh:?}"
    );
    assert_eq!(
        index,
        mneme_notes::vault::NoteIndex::build(vault.catalog()?)
    );
    Ok(())
}

#[test]
fn a_draft_sample_holds_off_every_later_sample_until_it_is_complete() -> Outcome {
    let temp = tempfile::tempdir()?;
    let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
    let (numbers, numbered) = std::sync::mpsc::sync_channel(1);
    let (first, (early, later)) = vault.sample_drafts(|| {
        // A clone on another thread asks for a sample while this one is
        // being taken: it is neither numbered nor taken until this one is
        // complete, so it cannot observe the draft store first and publish
        // under an earlier number.
        let clone = vault.clone();
        let sent = numbers.clone();
        let later = std::thread::spawn(move || {
            let (number, ()) = clone.sample_drafts(|| ());
            sent.send(number).expect("the sample's number is received");
        });
        let early = numbered
            .recv_timeout(std::time::Duration::from_millis(100))
            .is_ok();
        (early, later)
    });
    assert!(!early, "a later sample was taken while an earlier one ran");
    later
        .join()
        .map_err(|_| "the later sample's thread panicked")?;
    assert!(numbered.recv()? > first);
    Ok(())
}

#[test]
fn a_slower_read_never_replaces_newer_draft_flags_of_the_same_revision() -> Outcome {
    let temp = tempfile::tempdir()?;
    let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
    vault.create_note("First", mneme_notes::Format::AsciiDoc)?;
    vault.refresh_index()?;
    let current = cached(&vault)?;
    // A clone sampled the draft store after the read below starts.
    let later = replace_cached(
        &vault,
        CachedIndex {
            observed: current.observed.saturating_add(1_000),
            ..copy_of(&current)
        },
    );
    let (_, refresh) = vault.clone().refresh_index()?;
    assert_eq!(refresh, IndexRefresh::Cached);
    assert!(std::sync::Arc::ptr_eq(&later, &cached(&vault)?));
    Ok(())
}

#[test]
fn an_older_read_never_replaces_a_newer_cached_index() -> Outcome {
    let temp = tempfile::tempdir()?;
    let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
    vault.create_note("First", mneme_notes::Format::AsciiDoc)?;
    let (served, _) = vault.refresh_index()?;
    let current = cached(&vault)?;
    // A concurrent clone already cached the index of a later commit.
    let later = replace_cached(
        &vault,
        CachedIndex {
            sequence: current.sequence.saturating_add(1),
            ..copy_of(&current)
        },
    );
    let (index, _) = vault.clone().refresh_index()?;
    assert_eq!(index, served);
    assert!(std::sync::Arc::ptr_eq(&later, &cached(&vault)?));
    Ok(())
}

#[test]
fn a_delta_reads_only_the_changed_notes_and_never_the_whole_workspace() -> Outcome {
    let temp = tempfile::tempdir()?;
    let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
    let mut notes = Vec::new();
    for title in ["Alpha", "Beta", "Gamma", "Delta", "Epsilon"] {
        notes.push(vault.create_note(title, mneme_notes::Format::AsciiDoc)?);
    }
    let (_, first) = vault.refresh_index()?;
    assert!(matches!(first, IndexRefresh::Rebuilt(_)), "{first:?}");
    WHOLE_READS.with(|reads| reads.set(0));
    let [alpha, beta, ..] = notes[..] else {
        return Err("the notes were not created".into());
    };
    let only = |reread: Vec<mneme_core::RecordId>| IndexRefresh::Updated {
        reread,
        dropped: Vec::new(),
    };
    let mut controller = vault.open_note(alpha)?;
    controller.set_draft("= Alpha\n\nSee [[Gamma]] #edited.\n")?;
    controller.save_draft()?;
    assert_eq!(vault.refresh_index()?.1, only(vec![alpha]));
    vault.rename_note(
        beta,
        creation::RenameRequest {
            title: "Bravo",
            path: "bravo.adoc",
        },
    )?;
    assert_eq!(vault.refresh_index()?.1, only(vec![beta]));
    let zeta = vault.create_note("Zeta", mneme_notes::Format::Markdown)?;
    assert_eq!(vault.refresh_index()?.1, only(vec![zeta]));
    Vault::open(
        temp.path(),
        "ui-test",
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "birch")?,
    )
    .create_note("Elsewhere", mneme_notes::Format::AsciiDoc)?;
    assert_eq!(vault.refresh_index()?.1, only(Vec::new()));
    assert_eq!(vault.refresh_index()?.1, IndexRefresh::Cached);
    assert_eq!(
        WHOLE_READS.with(std::cell::Cell::get),
        0,
        "a delta loaded a snapshot of the whole workspace"
    );
    let (index, _) = vault.refresh_index()?;
    assert_eq!(
        index,
        mneme_notes::vault::NoteIndex::build(vault.catalog()?)
    );
    Ok(())
}
