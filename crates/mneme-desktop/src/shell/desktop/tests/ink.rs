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
