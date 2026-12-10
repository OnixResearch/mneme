#![allow(clippy::expect_used)]

use super::*;

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
}

#[test]
fn titles_reject_empty_long_and_control_input() {
    assert!(validate_title("  ").is_err());
    assert!(validate_title(&"x".repeat(creation::NOTE_TITLE_LIMIT + 1)).is_err());
    assert!(validate_title("bad\u{7}title").is_err());
    assert_eq!(
        validate_title("  Good\tTitle ").expect("title"),
        "Good Title"
    );
}

#[test]
fn workspace_path_resolution_prefers_explicit_then_xdg_then_home() {
    assert_eq!(
        creation::workspace_path_for(
            Some(std::path::PathBuf::from("/explicit")),
            Some(std::path::PathBuf::from("/xdg")),
            Some(std::path::PathBuf::from("/home/user")),
        ),
        std::path::PathBuf::from("/explicit")
    );
    assert_eq!(
        creation::workspace_path_for(
            None,
            Some(std::path::PathBuf::from("/xdg")),
            Some(std::path::PathBuf::from("/home/user")),
        ),
        std::path::PathBuf::from("/xdg/mneme")
    );
    assert_eq!(
        creation::workspace_path_for(None, None, Some(std::path::PathBuf::from("/home/user"))),
        std::path::PathBuf::from("/home/user/.local/share/mneme")
    );
    assert_eq!(
        creation::workspace_path_for(None, None, None),
        std::path::PathBuf::from("./mneme")
    );
}

#[test]
fn workspace_path_resolution_ignores_empty_and_relative_values() {
    assert_eq!(
        creation::workspace_path_for(
            Some(std::path::PathBuf::from("")),
            Some(std::path::PathBuf::from("relative/data")),
            Some(std::path::PathBuf::from("/home/user")),
        ),
        std::path::PathBuf::from("/home/user/.local/share/mneme")
    );
    assert_eq!(
        creation::workspace_path_for(
            Some(std::path::PathBuf::from("")),
            Some(std::path::PathBuf::from("")),
            Some(std::path::PathBuf::from("")),
        ),
        std::path::PathBuf::from("./mneme")
    );
    assert_eq!(
        creation::workspace_path_for(None, Some(std::path::PathBuf::from("/xdg")), None),
        std::path::PathBuf::from("/xdg/mneme")
    );
}

#[test]
fn ensure_creates_a_missing_workspace_and_refuses_a_non_empty_directory() {
    let temp = tempfile::tempdir().expect("temp");
    let root = temp.path().join("vault");
    let vault = Vault::ensure(&root, "ui-test", scope()).expect("create missing");
    vault
        .create_note("First", mneme_notes::Format::AsciiDoc)
        .expect("first note");
    assert_eq!(vault.notes().expect("notes").total, 1);
    assert!(root.join(mneme_store::LEDGER_FILE).exists());

    let occupied = temp.path().join("occupied");
    std::fs::create_dir_all(&occupied).expect("occupied");
    std::fs::write(occupied.join("unrelated.txt"), b"keep").expect("file");
    let error = Vault::ensure(&occupied, "ui-test", scope()).expect_err("refuse non-empty");
    assert!(error.to_string().contains("refusing to initialize"));
    assert_eq!(
        std::fs::read(occupied.join("unrelated.txt")).expect("file"),
        b"keep"
    );
}

#[test]
fn history_page_and_source_avoid_full_snapshot_builds_and_honor_forgetting() {
    let temp = tempfile::tempdir().expect("temp");
    let root = temp.path().join("vault");
    let vault = Vault::ensure(&root, "ui-test", scope()).expect("vault");
    let target = vault
        .create_note("History Target", mneme_notes::Format::Markdown)
        .expect("target");
    let mut controller = vault.open_note(target).expect("open target");
    let expected_revisions = [
        "# History Target\n\n".to_owned(),
        "# History Target\n\nSecond revision.\n".to_owned(),
        "# History Target\n\nThird revision with extra text.\n".to_owned(),
    ];
    for body in &expected_revisions[1..] {
        controller.set_draft(body.as_str()).expect("draft");
        controller.save_draft().expect("save");
    }
    for index in 0..25 {
        vault
            .create_note(
                &format!("Distractor {index}"),
                mneme_notes::Format::Markdown,
            )
            .expect("distractor");
    }

    // Pin directly on a cold workspace handle and prove zero snapshot/membership builds.
    let cold = mneme_store::Workspace::open(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("cold workspace");
    let head = crate::model::points::HeadPin::capture(&cold).expect("head");
    let suppressions = cold.active_suppressions().expect("suppressions");
    let current = history_current_document(&vault, &cold, &suppressions, target)
        .expect("current")
        .expect("present");
    let history = HistorySnapshot {
        workspace: cold,
        head,
        suppressions,
        current,
    };
    let page_entries = history_commit_page(&history, None).expect("commit page");
    let trace_before_result = history.workspace.read_trace();
    assert_eq!(trace_before_result.snapshot_builds, 0);
    assert_eq!(trace_before_result.membership_builds, 0);
    let page = history_page_result(&vault, history, page_entries).expect("history page");
    assert_eq!(page.entries.len(), expected_revisions.len());
    assert_eq!(page.entries[0].current_minus_revision_bytes, 0);

    // Public API produces exact byte-for-byte revision sources in newest-first order.
    let public_page = vault
        .history_page(target, None)
        .expect("public history page");
    assert_eq!(public_page, page);
    for (entry, expected) in public_page
        .entries
        .iter()
        .zip(expected_revisions.iter().rev())
    {
        let read = vault
            .read_history_revision(target, entry.sequence)
            .expect("read revision");
        assert_eq!(read.source, *expected);
        let expected_delta = i64::try_from(expected_revisions[2].len()).expect("i64")
            - i64::try_from(expected.len()).expect("i64");
        assert_eq!(entry.current_minus_revision_bytes, expected_delta);
    }

    // Forgetting the target leaves history empty and revision source unavailable.
    vault.delete_note(target).expect("forget target");
    let after = vault
        .history_page(target, None)
        .expect("empty after forget");
    assert!(after.entries.is_empty());
    assert!(!after.has_more);
    assert!(
        vault
            .read_history_revision(target, page.entries[0].sequence)
            .is_err()
    );
}
