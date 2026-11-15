//! Shell tests for keyboard access, remembered window settings and graph
//! filters.

use super::*;

/// Run the palette command labelled `label` among those for pointer-only
/// actions; false when the palette does not offer it.
fn run_pointer_command(state: &mut State, label: &str) -> bool {
    let Some((_, message)) = navigation::pointer_commands(state)
        .into_iter()
        .find(|(offered, _)| offered == label)
    else {
        return false;
    };
    let _ = update(state, message);
    true
}

#[test]
fn board_moves_and_property_removal_run_from_the_palette() {
    let (_temp, mut state, _board, beds) = board_state();
    assert!(run_pointer_command(&mut state, "Move card “Beds” to done"));
    assert_eq!(
        lanes_of(&state),
        vec![
            ("todo".to_owned(), Vec::new()),
            ("done".to_owned(), vec!["Beds".to_owned()]),
        ]
    );
    let _ = update(&mut state, Message::OpenNote(beds));
    assert!(run_pointer_command(&mut state, "Remove property “status”"));
    assert!(
        state.note_properties.is_empty(),
        "{:?}",
        state.note_properties
    );
    assert!(
        !state.editor.text().contains("status:"),
        "{}",
        state.editor.text()
    );
}

/// A shell over the demo workspace whose settings live in `settings`.
fn state_with_settings(workspace: &std::path::Path, settings: &std::path::Path) -> State {
    State::new(Config {
        workspace: workspace.to_path_buf(),
        scope: parse_scope("project:cedar").expect("scope"),
        document: None,
        is_folder: false,
        settings: Some(settings.to_path_buf()),
    })
}

#[test]
fn the_window_remembers_zoom_theme_and_sidebar_between_runs() {
    let (temp, _) = demo_state();
    let settings = tempfile::tempdir().expect("settings");
    let mut state = state_with_settings(temp.path(), settings.path());
    assert!(state.dark);
    let _ = update(&mut state, Message::ToggleTheme);
    let _ = update(&mut state, Message::Zoom(ZoomChange::In));
    navigate(
        &mut state,
        navigation::Action::SetSidebar(navigation::SidebarMode::Folders),
    );
    let restarted = state_with_settings(temp.path(), settings.path());
    assert!(!restarted.dark);
    assert_eq!(restarted.zoom.percent(), 110);
    assert_eq!(
        restarted.navigation.sidebar,
        navigation::SidebarMode::Folders
    );
    assert!(
        !temp.path().join("window.json").exists(),
        "nothing is written into the workspace"
    );
}

#[test]
fn a_damaged_window_settings_file_leaves_the_defaults_and_says_so() {
    let (temp, _) = demo_state();
    let settings = tempfile::tempdir().expect("settings");
    std::fs::write(settings.path().join("window.json"), "not json").expect("write");
    let state = state_with_settings(temp.path(), settings.path());
    assert!(state.dark);
    assert_eq!(state.zoom.percent(), 100);
    assert!(
        state
            .message
            .contains("the window starts with its defaults"),
        "{}",
        state.message
    );
    assert_eq!(
        std::fs::read_to_string(settings.path().join("window.json")).expect("read"),
        "not json",
        "the damaged file is left for the reader to inspect"
    );
}

#[test]
fn graph_filters_groups_and_depth_apply_and_are_kept_per_vault() {
    let (temp, _) = demo_state();
    let settings = tempfile::tempdir().expect("settings");
    let vault = mneme_desktop::notes::Vault::open(
        temp.path(),
        "ui-test",
        parse_scope("project:cedar").expect("scope"),
    );
    for (title, source) in [
        ("Kale", "---\ntags: [veg]\n---\n# Kale\n\n[[Peas]]\n"),
        ("Peas", "---\ntags: [veg]\n---\n# Peas\n\n[[Soil]]\n"),
        ("Soil", "# Soil\n"),
    ] {
        let document = vault
            .create_note(title, mneme_notes::Format::Markdown)
            .expect("note");
        let mut controller = vault.open_note(document).expect("open");
        controller.set_draft(source).expect("draft");
        controller.save_draft().expect("save");
    }
    let mut state = state_with_settings(temp.path(), settings.path());
    let drawn = |state: &State| -> Vec<(String, Option<String>)> {
        state
            .link_graph
            .as_ref()
            .map(|graph| {
                graph
                    .nodes
                    .iter()
                    .map(|node| (node.title.clone(), node.group.clone()))
                    .collect()
            })
            .unwrap_or_default()
    };
    structured(&mut state, navigation::Structured::OpenGraph);
    structured(
        &mut state,
        navigation::Structured::SetGraphScope(navigation::GraphScope::Whole),
    );
    structured(
        &mut state,
        navigation::Structured::GraphFilter("tag:veg".to_owned()),
    );
    structured(
        &mut state,
        navigation::Structured::GraphGroups(mneme_notes::listing::graph::Grouping::Tag),
    );
    assert_eq!(
        drawn(&state),
        vec![
            ("Peas".to_owned(), Some("veg".to_owned())),
            ("Kale".to_owned(), Some("veg".to_owned())),
        ]
    );
    structured(&mut state, navigation::Structured::GraphDepth(9));
    assert_eq!(
        state.navigation.graph_depth,
        mneme_notes::listing::graph::DEPTH_LIMIT
    );
    let mut restarted = state_with_settings(temp.path(), settings.path());
    assert_eq!(restarted.navigation.graph_lens.query, "tag:veg");
    assert_eq!(
        restarted.navigation.graph_depth,
        mneme_notes::listing::graph::DEPTH_LIMIT
    );
    structured(&mut restarted, navigation::Structured::OpenGraph);
    structured(
        &mut restarted,
        navigation::Structured::SetGraphScope(navigation::GraphScope::Whole),
    );
    assert_eq!(
        drawn(&restarted),
        drawn(&state),
        "the kept filter draws the same graph"
    );
}
