use super::*;

#[test]
fn the_inbox_lists_and_settles_what_a_sync_tool_left() {
    let temp = tempfile::tempdir().expect("temp");
    let folder = temp.path();
    let copy = "Beds.sync-conflict-20260501-101010-ABCDEFG.md";
    std::fs::write(folder.join("Beds.md"), "# Beds\n\nPeas.\n").expect("beds");
    std::fs::write(folder.join(copy), "# Beds\n\nBeans.\n").expect("copy");
    std::fs::write(
        folder.join("Plan.md"),
        "# Plan\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> other\n",
    )
    .expect("plan");
    let mut state = State::new(Config {
        workspace: folder.to_path_buf(),
        scope: parse_scope("project:cedar").expect("scope"),
        document: None,
        is_folder: true,
        settings: None,
    });
    let copies: Vec<&str> = state
        .conflicts
        .iter()
        .map(|item| item.conflict.copy.as_str())
        .collect();
    assert_eq!(copies, vec![copy]);
    let unmerged: Vec<&str> = state
        .unmerged
        .iter()
        .map(|note| note.title.as_str())
        .collect();
    assert_eq!(unmerged, vec!["Plan"]);

    let syncing = |state: &mut State, action: navigation::Syncing| {
        let _ = update(state, Message::Syncing(action));
    };
    syncing(&mut state, navigation::Syncing::Compare(copy.to_owned()));
    assert_eq!(state.compared_copy.as_deref(), Some(copy));
    let old_review = state.conflicts[0].review().expect("compare").clone();
    std::fs::write(folder.join(copy), "# Beds\n\nNew beans.\n").expect("update copy");
    syncing(
        &mut state,
        navigation::Syncing::Settle(
            Box::new(old_review.clone()),
            mneme_desktop::notes::folder::Resolution::KeepCurrent,
        ),
    );
    assert!(state.message.contains("changed since the comparison"));
    let review = state.conflicts[0]
        .review()
        .expect("refreshed comparison")
        .clone();
    assert_ne!(review, old_review);
    syncing(
        &mut state,
        navigation::Syncing::Settle(
            Box::new(review),
            mneme_desktop::notes::folder::Resolution::UseOther,
        ),
    );
    assert_eq!(state.message, "Beds.md now holds the other version");
    assert!(state.conflicts.is_empty());
    assert_eq!(state.compared_copy, None);
    assert_eq!(
        std::fs::read_to_string(folder.join("Beds.md")).expect("beds"),
        "# Beds\n\nNew beans.\n"
    );
    assert!(!folder.join(copy).exists());
    syncing(
        &mut state,
        navigation::Syncing::Settle(
            Box::new(old_review),
            mneme_desktop::notes::folder::Resolution::KeepCurrent,
        ),
    );
    assert!(state.message.contains("review the current versions"));
    syncing(&mut state, navigation::Syncing::IgnoreWorkspace);
    assert_eq!(
        state.message,
        "the workspace has rules in .gitignore and .stignore"
    );
}

#[test]
fn forgetting_a_missing_note_needs_its_own_confirmation() {
    let directory = tempfile::tempdir().expect("folder");
    let root = directory.path();
    let missing = root.join("Beds.md");
    std::fs::write(&missing, "# Beds\nPeas.\n").expect("note");
    let config = || Config {
        workspace: root.to_path_buf(),
        scope: parse_scope("project:cedar").expect("scope"),
        document: None,
        is_folder: true,
        settings: None,
    };
    let before = State::new(config());
    assert!(before.controller.is_some());
    drop(before);
    std::fs::remove_file(missing).expect("remove working file");
    let mut state = State::new(config());
    navigate(&mut state, navigation::Action::OpenInbox);
    let review = state.missing_files.first().expect("missing in Inbox");
    let action = |choice| {
        Message::Syncing(navigation::Syncing::Missing(
            Box::new(review.clone()),
            choice,
        ))
    };
    let ask = action(navigation::MissingChoice::AskForget);
    let confirm = action(navigation::MissingChoice::ConfirmForget);
    drop(update(&mut state, confirm.clone()));
    assert_eq!(state.missing_files.len(), 1);
    drop(update(&mut state, ask.clone()));
    assert!(state.missing_confirmation.is_some());
    drop(update(
        &mut state,
        Message::Syncing(navigation::Syncing::CancelMissingForget),
    ));
    drop(update(&mut state, confirm.clone()));
    assert_eq!(state.missing_files.len(), 1);
    drop(update(&mut state, ask));
    drop(update(&mut state, confirm));
    assert!(state.missing_files.is_empty());
    assert!(state.message.contains("forgotten"));
}
