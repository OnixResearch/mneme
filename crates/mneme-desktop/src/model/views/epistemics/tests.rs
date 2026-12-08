//! Model-level checks of the time-travel adapter's internals: the timeline
//! scan's removal bound, exact-revision withdrawal and the refusals a caller
//! may show.

use super::*;

/// Record `index` of a test family, as a manifest entry.
fn removed(index: u32) -> mneme_store::ManifestRecord {
    let mut bytes = [0x5a_u8; 16];
    for (slot, byte) in bytes.iter_mut().zip(index.to_be_bytes()) {
        *slot = byte;
    }
    mneme_store::ManifestRecord {
        record_id: mneme_core::RecordId::from_bytes(bytes),
        revision_id: mneme_core::RevisionId::from_bytes(bytes),
        kind: mneme_core::RecordKind::Assertion,
    }
}

fn revision(byte: u8) -> mneme_core::WorkspaceRevisionId {
    mneme_core::WorkspaceRevisionId::from_bytes([byte; 16])
}

/// A commit at `sequence` removing records `range` and adding nothing.
fn removal(sequence: u64, range: std::ops::Range<u32>) -> mneme_store::RevisionDelta {
    mneme_store::RevisionDelta {
        from_revision: revision(1),
        to_revision: revision(2),
        from_sequence: sequence.saturating_sub(1),
        to_sequence: sequence,
        to_parent: None,
        to_manifest_digest: mneme_core::ContentDigest::of_source_bytes(b""),
        eligibility_generation: 0,
        removed: range.map(removed).collect(),
        added: Vec::new(),
        forgotten_identities: std::collections::BTreeSet::new(),
        forgotten_revisions: std::collections::BTreeSet::new(),
    }
}

/// The scan after one commit per `(first, end)` pair, each removing records
/// `first..end`.
fn remembered(commits: &[(u32, u32)]) -> Scan {
    commits
        .iter()
        .zip(1_u64..)
        .fold(Scan::default(), |scan, ((first, end), sequence)| {
            scan.remember((sequence, revision(3)), &removal(sequence, *first..*end))
        })
}

#[test]
fn a_commit_that_exactly_fills_the_removal_bound_is_remembered_whole() {
    let scan = remembered(&[(0, MAX_PENDING_REMOVALS)]);
    assert_eq!(scan.pending.len(), 4096);
    assert!(!scan.is_overflowed);
    assert!(!scan.newest().1);
}

#[test]
fn one_removal_past_the_bound_is_never_remembered() {
    let scan = remembered(&[(0, MAX_PENDING_REMOVALS.saturating_add(1))]);
    assert_eq!(scan.pending.len(), 4096);
    assert!(scan.is_overflowed);
    assert!(scan.newest().1, "an unattributed removal may hide a stop");
}

#[test]
fn a_commit_wider_than_the_room_left_is_bounded_per_record() {
    let scan = remembered(&[(0, 4000), (4000, 4200)]);
    assert_eq!(scan.pending.len(), 4096);
    assert!(scan.is_overflowed);
    assert_eq!(scan.removals.len(), 2);
}

#[test]
fn the_same_records_removed_by_many_commits_are_charged_per_commit() {
    let scan = remembered(&[(0, 2048), (0, 2048), (0, 1)]);
    assert_eq!(scan.pending.len(), 2048, "only 2048 records wait");
    assert_eq!(scan.waiting, MAX_PENDING_REMOVALS);
    assert!(
        scan.is_overflowed,
        "a third removal of a waiting record is past the bound"
    );
    assert!(scan.newest().1);
}

#[test]
fn attributing_a_record_releases_every_pair_it_held() {
    let scan = remembered(&[(0, 2), (0, 2)]);
    assert_eq!(scan.waiting, 4);
    let first = removed(0).record_id;
    let scan = scan.attribute(&[first]);
    assert_eq!(scan.waiting, 2);
    assert_eq!(scan.stops.len(), 2, "both removals are the scope's");
}

#[test]
fn an_unsupported_ledger_layout_is_refused_without_its_version() {
    let layout = mneme_store::Failure::UnsupportedLayout(
        "ledger layout version 99 is not supported".to_owned(),
    );
    assert_eq!(
        public(crate::model::UiError::Store(layout)).to_string(),
        "UI state: the workspace ledger is missing or has a layout this reader does not support"
    );
}

#[test]
fn a_withholding_engine_failure_stays_withholding_without_its_detail() {
    let pending = mneme_store::Failure::MissingRetentionState {
        reason: "restore operation 1234 is pending".to_owned(),
    };
    let refusal = public(crate::model::UiError::Store(pending));
    assert!(crate::notes::catalog::withholds_index(&refusal));
    assert_eq!(
        refusal.to_string(),
        "conflict: the workspace withheld the time-travel view"
    );
}

/// A suppression of `target`, at `revision` or every revision.
fn suppression(
    target: mneme_core::RecordId,
    revision: Option<mneme_core::RevisionId>,
    mode: mneme_store::SuppressionMode,
) -> mneme_store::RetentionSuppression {
    mneme_store::RetentionSuppression {
        operation_id: "test".to_owned(),
        target,
        revision,
        target_kind: "source".to_owned(),
        mode,
        content_digest: None,
        generation: 1,
    }
}

/// Revision `byte` of the test record.
fn envelope(byte: u8) -> mneme_core::RecordEnvelope {
    mneme_core::RecordEnvelope {
        record_id: mneme_core::RecordId::from_bytes([0x5b; 16]),
        revision_id: mneme_core::RevisionId::from_bytes([byte; 16]),
        ..mneme_core::fixtures::entity()
    }
}

#[test]
fn a_withdrawal_naming_one_revision_leaves_the_others_eligible() {
    let (first, second) = (envelope(1), envelope(2));
    let exact = Withheld::of(&[suppression(
        first.record_id,
        Some(first.revision_id),
        mneme_store::SuppressionMode::Withdrawn,
    )]);
    assert!(exact.is_withdrawn(&first));
    assert!(!exact.is_withdrawn(&second));
    let whole = Withheld::of(&[suppression(
        first.record_id,
        None,
        mneme_store::SuppressionMode::Withdrawn,
    )]);
    assert!(whole.is_withdrawn(&second));
    let forgotten = Withheld::of(&[suppression(
        first.record_id,
        Some(first.revision_id),
        mneme_store::SuppressionMode::Forgotten,
    )]);
    assert!(
        forgotten.is_forgotten(second.record_id),
        "forgetting stays identity-wide"
    );
}

/// A workspace with one note in `project:cedar`, and a reader of it.
fn vault() -> (tempfile::TempDir, super::super::runtime::ViewReader) {
    let temp = tempfile::tempdir().expect("temp");
    let config = mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    );
    mneme_store::Workspace::create(temp.path(), config).expect("workspace");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");
    let vault = crate::notes::Vault::open(temp.path(), "ui-test", scope);
    vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    let reader = vault.view_reader();
    (temp, reader)
}

#[test]
fn a_usable_key_tree_present_only_while_a_view_was_collected_refuses_its_publication() {
    let (temp, reader) = vault();
    let keys = temp.path().join(mneme_store::keytree::KEYTREE_DIRECTORY);
    std::fs::create_dir(&keys).expect("an empty key tree");
    let view = explore(&reader, &Request::default()).expect("a view under the empty tree");
    let original = temp.path().join("keytree-original");
    std::fs::rename(&keys, &original).expect("the empty tree steps aside");
    std::fs::create_dir(&keys).expect("a usable tree takes its place");
    std::fs::write(keys.join("scope.sqlite3"), b"key").expect("its key database");
    std::fs::remove_dir_all(&keys).expect("the usable tree goes");
    std::fs::rename(&original, &keys).expect("the original empty tree returns");
    let refusal = recheck(&reader, view.custody()).expect_err("publication is refused");
    assert!(!crate::notes::catalog::withholds_index(&refusal));
    assert_eq!(
        refusal.to_string(),
        "UI state: the workspace directory changed around its encryption key tree, so the \
         time-travel view's key custody cannot be confirmed"
    );
}

#[test]
fn a_key_tree_replaced_by_a_regular_file_is_withheld_with_fixed_words() {
    let (temp, reader) = vault();
    let keys = temp.path().join(mneme_store::keytree::KEYTREE_DIRECTORY);
    std::fs::create_dir(&keys).expect("a key tree");
    let view = explore(&reader, &Request::default()).expect("a view under the key tree");
    std::fs::remove_dir(&keys).expect("the key tree goes");
    std::fs::write(&keys, b"not a tree").expect("a file takes its place");
    let refusal = recheck(&reader, view.custody()).expect_err("the view is withheld");
    assert!(crate::notes::catalog::withholds_index(&refusal));
    assert_eq!(
        refusal.to_string(),
        "conflict: the encryption key tree changed since the time-travel view was read"
    );
    let cold = explore(&reader, &Request::default()).expect_err("a cold read refuses");
    assert_eq!(
        cold.to_string(),
        "UI state: time-travel custody: the key tree is not a plain directory"
    );
}

#[test]
fn recheck_guarded_blocks_exclusive_writers_until_dropped() {
    let (temp, reader) = vault();
    let view = explore(&reader, &Request::default()).expect("initial exploration");
    let guard = recheck_guarded(&reader, view.custody()).expect("custody guard");
    let lock = std::fs::File::open(temp.path().join(mneme_store::coordinator::LOCK_FILE))
        .expect("workspace lock");
    assert!(matches!(
        lock.try_lock(),
        Err(std::fs::TryLockError::WouldBlock)
    ));
    let started = std::sync::Arc::new(std::sync::Barrier::new(2));
    let writer_started = std::sync::Arc::clone(&started);
    let (done_tx, done_rx) = std::sync::mpsc::sync_channel(1);
    let root = temp.path().to_path_buf();
    let writer = std::thread::spawn(move || {
        writer_started.wait();
        let config = mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        );
        let ok = mneme_store::Workspace::open_restored(&root, config).is_ok();
        done_tx.send(ok).expect("test receives writer outcome");
        ok
    });
    started.wait();
    assert!(
        done_rx
            .recv_timeout(std::time::Duration::from_millis(100))
            .is_err(),
        "open_restored landed while the read-only custody guard was held"
    );
    assert!(!writer.is_finished());
    drop(guard);
    assert!(writer.join().expect("writer did not panic"));
    assert!(done_rx.recv().expect("writer outcome"));
    let refusal = recheck(&reader, view.custody()).expect_err("pending restore withholds view");
    assert!(crate::notes::catalog::withholds_index(&refusal));
}

#[test]
fn explore_holds_custody_guard_across_collection_blocking_exclusive_writers() {
    let (temp, reader) = vault();
    let root = temp.path().to_path_buf();
    let config = mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    );
    let mut writer_ws =
        mneme_store::Workspace::open(&root, config).expect("writable workspace handle");
    let contender = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot = std::rc::Rc::clone(&contender);
    DURING_COLLECTION.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            let lock = std::fs::File::open(root.join(mneme_store::coordinator::LOCK_FILE))
                .expect("workspace lock");
            assert!(matches!(
                lock.try_lock(),
                Err(std::fs::TryLockError::WouldBlock)
            ));
            let started = std::sync::Arc::new(std::sync::Barrier::new(2));
            let writer_started = std::sync::Arc::clone(&started);
            let (done_tx, done_rx) = std::sync::mpsc::sync_channel(1);
            let writer = std::thread::spawn(move || {
                writer_started.wait();
                let ok = writer_ws.advance_eligibility_barrier().is_ok();
                done_tx.send(ok).expect("test receives writer outcome");
                ok
            });
            started.wait();
            assert!(
                done_rx
                    .recv_timeout(std::time::Duration::from_millis(100))
                    .is_err(),
                "advance_eligibility_barrier landed while explore held its custody guard"
            );
            assert!(!writer.is_finished());
            *slot.borrow_mut() = Some((writer, done_rx));
        }));
    });
    let view = explore(&reader, &Request::default()).expect("explore served under custody guard");
    let (writer, done_rx) = contender
        .borrow_mut()
        .take()
        .expect("collection hook spawned contending writer");
    assert!(writer.join().expect("writer did not panic"));
    assert!(done_rx.recv().expect("writer outcome"));
    let refusal = recheck(&reader, view.custody()).expect_err("advanced barrier withholds view");
    assert!(crate::notes::catalog::withholds_index(&refusal));
}
