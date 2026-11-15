//! Shell tests for link hover cards.

use super::*;

/// The shell with a plan open that links to a section of a compost note and
/// to a note that does not exist.
fn glance_state() -> (tempfile::TempDir, State, mneme_core::RecordId) {
    let (temp, _) = demo_state();
    let vault = mneme_desktop::notes::Vault::open(
        temp.path(),
        "ui-test",
        parse_scope("project:cedar").expect("scope"),
    );
    let save = |title: &str, source: &str| {
        let document = vault
            .create_note(title, mneme_notes::Format::Markdown)
            .expect("note");
        let mut controller = vault.open_note(document).expect("open");
        controller.set_draft(source).expect("draft");
        controller.save_draft().expect("save");
        document
    };
    let compost = save(
        "Compost",
        "# Compost\n\nTurn it weekly.\n\n## Greens\n\nScraps.\n\n## Browns\n\nDry leaves.\n",
    );
    let plan = save(
        "Plan",
        "# Plan\n\nSee [[Compost#Browns]] and [[Nowhere]].\n",
    );
    let state = State::new(Config {
        workspace: temp.path().to_path_buf(),
        scope: parse_scope("project:cedar").expect("scope"),
        document: Some(plan),
        is_folder: false,
        settings: None,
    });
    (temp, state, compost)
}

fn glance(state: &mut State, left: Option<&str>, entered: Option<&str>) {
    let link =
        |target: Option<&str>| target.map(|target| navigation::Glance::Link(target.to_owned()));
    let _ = update(
        state,
        Message::Glance {
            left: link(left),
            entered: link(entered),
        },
    );
}

fn card_text(state: &State) -> Option<String> {
    let (_, card) = state.navigation.glancing.card()?;
    Some(match card {
        mneme_desktop::preview::transclusion::Embedded::Note { title, blocks } => {
            format!("{title}: {blocks:?}")
        }
        mneme_desktop::preview::transclusion::Embedded::Missing(reason) => reason.clone(),
    })
}

#[test]
fn a_link_card_opens_after_the_pointer_rests_and_closes_when_it_leaves() {
    let (_temp, mut state, _) = glance_state();
    let start = std::time::Instant::now();
    glance(&mut state, None, Some("Compost#Browns"));
    assert!(state.navigation.glancing.is_waiting());
    let _ = update(&mut state, Message::GlanceTick(start));
    assert_eq!(card_text(&state), None, "the card waits for the delay");
    let _ = update(
        &mut state,
        Message::GlanceTick(
            start + navigation::GLANCE_DELAY + std::time::Duration::from_millis(50),
        ),
    );
    let Some(card) = card_text(&state) else {
        assert!(card_text(&state).is_some(), "the card opened");
        return;
    };
    assert!(card.starts_with("Compost: "), "{card}");
    assert!(card.contains("Browns"), "{card}");
    assert!(card.contains("Dry leaves"), "{card}");
    assert!(
        !card.contains("Greens"),
        "only the linked section shows: {card}"
    );
    glance(&mut state, Some("Compost#Browns"), None);
    assert_eq!(card_text(&state), None);
    assert!(!state.navigation.glancing.is_waiting());
}

#[test]
fn moving_across_links_restarts_the_delay_and_a_late_leave_keeps_the_new_card() {
    let (_temp, mut state, _) = glance_state();
    let start = std::time::Instant::now();
    let later = start + navigation::GLANCE_DELAY * 4;
    let reads = format!("{:?}", state.work.reads);
    let loads = state.work.load_generation;
    glance(&mut state, None, Some("Compost#Browns"));
    glance(&mut state, None, Some("Nowhere"));
    // The text that held the first link reports leaving it after the second
    // was entered.
    glance(&mut state, Some("Compost#Browns"), None);
    let _ = update(&mut state, Message::GlanceTick(start));
    let _ = update(&mut state, Message::GlanceTick(later));
    assert_eq!(
        card_text(&state).as_deref(),
        Some("No note has this name yet."),
        "the card is for the link the pointer rests on"
    );
    assert_eq!(format!("{:?}", state.work.reads), reads, "no read started");
    assert_eq!(state.work.load_generation, loads, "no load started");
}

#[test]
fn a_note_card_from_the_links_or_graph_shows_the_start_of_the_note() {
    let (_temp, mut state, compost) = glance_state();
    let start = std::time::Instant::now();
    let later = start + navigation::GLANCE_DELAY * 4;
    let _ = update(
        &mut state,
        Message::Glance {
            left: None,
            entered: Some(navigation::Glance::Node(compost)),
        },
    );
    let _ = update(&mut state, Message::GlanceTick(start));
    let _ = update(&mut state, Message::GlanceTick(later));
    let card = card_text(&state).unwrap_or_default();
    assert!(card.starts_with("Compost: "), "{card}");
    assert!(card.contains("Greens"), "{card}");
    assert!(card.contains("Browns"), "{card}");
}
