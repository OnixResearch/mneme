use super::*;

#[test]
fn inbox_proposal_uses_first_note_as_workspace_controller() {
    let folder = tempfile::tempdir().expect("folder vault");
    std::fs::write(folder.path().join("Existing.md"), "# Existing\n").expect("seed synced note");
    let workspaces = tempfile::tempdir().expect("workspaces");
    let mut state = State::open_folder(folder.path(), workspaces.path());

    assert!(state.controller.is_none());
    assert!(state.ensure_review_controller().is_ok());
    assert!(state.controller.is_some());
}

#[test]
fn a_rendered_link_opens_its_note_and_back_returns_through_the_trail() {
    let folder = tempfile::tempdir().expect("folder vault");
    std::fs::write(
        folder.path().join("Garden.md"),
        "# Garden\n\nSee [[Seeds]] and [[Missing]].\n\n- Beds\n- Paths\n",
    )
    .expect("garden");
    std::fs::write(
        folder.path().join("Seeds.md"),
        "# Seeds\n\nBack to [[Garden]].\n",
    )
    .expect("seeds");
    let workspaces = tempfile::tempdir().expect("workspaces");
    let mut state = State::open_folder(folder.path(), workspaces.path());
    let garden = state
        .listing()
        .and_then(|listing| listing.notes.iter().find(|note| note.title == "Garden"))
        .map(|note| note.document)
        .expect("garden listed");
    state.update(Message::OpenNote(garden));
    assert!(
        state
            .rendered()
            .iter()
            .any(|block| matches!(block, crate::preview::Block::List { .. })),
        "the note renders its blocks"
    );
    state.update(Message::ToggleSource);
    assert!(state.is_source_shown());
    state.update(Message::ToggleSource);
    state.update(Message::OpenLink("Seeds".to_owned()));
    assert_eq!(state.open_title(), Some("Seeds"));
    state.update(Message::OpenLink("Garden".to_owned()));
    state.update(Message::OpenLink("Missing".to_owned()));
    assert_eq!(state.status(), Some("No note is named \"Missing\"."));
    state.update(Message::Back);
    assert_eq!(state.open_title(), Some("Seeds"));
    state.update(Message::Back);
    assert_eq!(
        (state.open_title(), state.route()),
        (Some("Garden"), Route::Note)
    );
    state.update(Message::Back);
    assert_eq!(state.route(), Route::List);
}

#[test]
fn folder_vault_lists_searches_captures_and_navigates_back() {
    let folder = tempfile::tempdir().expect("folder vault");
    std::fs::write(
        folder.path().join("Existing.md"),
        "# Existing\n\nneedle in the synced folder\n",
    )
    .expect("seed synced note");
    let workspaces = tempfile::tempdir().expect("workspaces");
    let mut state = State::open_folder(folder.path(), workspaces.path());
    assert_eq!(state.route(), Route::List);
    assert_eq!(state.listing().map(|listing| listing.total), Some(1));
    assert!(
        !folder.path().join(".mneme").exists(),
        "the workspace lives outside the synced folder"
    );

    let document = state.listing().expect("note listing").notes[0].document;
    state.update(Message::OpenNote(document));
    state.update(Message::ShowDetails);
    assert_eq!(state.route(), Route::Details);
    state.update(Message::Back);
    assert_eq!(state.route(), Route::Note);
    state.update(Message::Back);
    assert_eq!(state.route(), Route::List);

    state.update(Message::OpenInbox);
    assert_eq!(state.route(), Route::Inbox);
    assert!(state.inbox().is_some());
    state.update(Message::Back);

    state.update(Message::OpenSearch);
    state.update(Message::SearchInput("needle".to_owned()));
    state.update(Message::RunSearch);
    assert_eq!(
        state.search_results().map(|search| search.hits.len()),
        Some(1)
    );
    state.update(Message::Back);

    state.update(Message::StartCapture);
    state.update(Message::CaptureTitle("Phone capture".to_owned()));
    state.update(Message::CaptureEdit(
        iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(
            std::sync::Arc::new("phone capture body".to_owned()),
        )),
    ));
    state.update(Message::SaveCapture);
    assert_eq!(state.listing().map(|listing| listing.total), Some(2));
    assert_eq!(
        std::fs::read_to_string(folder.path().join("phone-capture.md")).expect("captured note"),
        "phone capture body"
    );
}
