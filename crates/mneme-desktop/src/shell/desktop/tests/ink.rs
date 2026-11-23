//! Shell tests for the native ink surface: a finalized gesture keeps its
//! mounted drawing surface and publishes one original revision.

use super::*;

/// The shell with a fresh ink note open on its canvas.
fn drawing_state() -> (tempfile::TempDir, State) {
    let (temp, mut state) = demo_state();
    let vault = state.vault.clone().expect("open vault");
    let note = vault
        .create_ink(
            "Ink",
            mneme_notes::ink::Capabilities {
                has_stylus: false,
                has_pressure: false,
                has_tilt: false,
            },
        )
        .expect("ink note");
    state.controller = Some(vault.open_note(note.document).expect("owning note"));
    let panel = crate::shell::ink::Panel::open(&vault, note.document, note.capture).expect("panel");
    state.ink.mount(panel);
    (temp, state)
}

fn stroke() -> crate::shell::ink::Event {
    let sample = |x: f64, y: f64, time_ms: u64| mneme_notes::ink::Sample {
        point: mneme_notes::ink::Point { x, y },
        time_ms,
        pressure: None,
        tilt_x: None,
        tilt_y: None,
    };
    crate::shell::ink::Event::Stroke {
        input: mneme_notes::ink::Input::Mouse,
        samples: vec![sample(20.0, 20.0, 0), sample(64.0, 48.0, 40)],
    }
}

#[test]
fn a_finalized_gesture_keeps_the_drawing_surface_and_publishes_its_stroke() {
    let (_temp, mut state) = drawing_state();
    let capture = state.ink.panel().expect("panel").session.pin;
    let _ = update(
        &mut state,
        Message::Ink(editing::ink::Event::Surface(stroke())),
    );
    let panel = state
        .ink
        .panel()
        .expect("a finalized gesture keeps its mounted drawing surface");
    let strokes = &panel.session.editor.document().pages[0].layers[0].strokes;
    assert_eq!(strokes.len(), 1, "the finalized stroke is in the drawing");
    assert_eq!(strokes[0].samples.len(), 2);
    assert_ne!(
        panel.session.pin, capture,
        "the gesture published a new exact original revision"
    );
}

#[test]
fn moving_a_stroke_replaces_the_media_embed_and_rejects_late_review() {
    let (_temp, mut state) = drawing_state();
    send_surface(&mut state, stroke());
    let panel = state.ink.panel().expect("drawing");
    let original = panel.session.pin;
    let id = panel.session.editor.document().pages[0].layers[0].strokes[0]
        .id
        .clone();
    drop(handle_context_tab(&mut state, ContextTab::Media));
    let stale = state.media.review.clone().expect("original note media");
    assert!(stale.medium(original).is_some());
    let old_read = reads::ReadResult {
        kind: reads::ReadKind::Media,
        generation: state.work.reads.generation(reads::ReadKind::Media),
        outcome: reads::ReadOutcome::Media(Ok(stale)),
    };
    send_surface(
        &mut state,
        crate::shell::ink::Event::Select(crate::model::media::ink::raster::Rect {
            x: 10.0,
            y: 10.0,
            width: 100.0,
            height: 100.0,
        }),
    );
    send_surface(
        &mut state,
        crate::shell::ink::Event::Move { dx: 15.0, dy: 5.0 },
    );
    let moved = state
        .ink
        .panel()
        .expect("drawing stays mounted")
        .session
        .pin;
    assert_ne!(moved, original);
    drop(reads::apply_read(&mut state, old_read));
    let review = state.media.review.as_ref().expect("refreshed note media");
    assert!(
        review.medium(moved).is_some(),
        "the Media tab follows the note embed"
    );
    assert!(
        review.medium(original).is_none(),
        "a late read did not restore the old embed"
    );
    send_surface(&mut state, crate::shell::ink::Event::OpenRevision(original));
    let panel = state.ink.panel().expect("old drawing");
    assert!(panel.read_only);
    assert_eq!(panel.session.pin, original);
    assert_eq!(
        panel.session.editor.document().pages[0].layers[0].strokes[0].id,
        id
    );
    assert!(
        state
            .media
            .review
            .as_ref()
            .expect("note media")
            .medium(moved)
            .is_some()
    );
}

fn send_surface(state: &mut State, event: crate::shell::ink::Event) {
    drop(update(
        state,
        Message::Ink(editing::ink::Event::Surface(event)),
    ));
}
