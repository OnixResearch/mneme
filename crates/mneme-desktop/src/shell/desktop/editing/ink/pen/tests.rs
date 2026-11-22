#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

const CANVAS: iced::Rectangle = iced::Rectangle {
    x: 300.0,
    y: 400.0,
    width: 500.0,
    height: 450.0,
};

fn report(phase: mneme_tablet::Phase, x: f64, y: f64) -> mneme_tablet::Report {
    mneme_tablet::Report {
        tool: 4,
        kind: mneme_tablet::Kind::Pen,
        phase,
        x,
        y,
        elapsed_ms: 12,
        pressure: Some(0.5),
        tilt_x: Some(10.0),
        tilt_y: Some(-5.0),
    }
}

#[test]
fn a_contact_is_measured_from_the_canvas_origin_at_the_window_zoom() {
    // At 125% a surface point (500, 600) is the layout point (400, 480).
    let (phase, sample) = contact(
        report(mneme_tablet::Phase::Down, 500.0, 600.0),
        1.25,
        CANVAS,
    )
    .expect("inside");
    assert_eq!(phase, mneme_desktop::shell::ink::PointerPhase::Down);
    assert_eq!(sample.point, mneme_notes::ink::Point { x: 100.0, y: 80.0 });
    assert_eq!(sample.input, mneme_notes::ink::Input::Stylus);
    assert_eq!(
        (sample.pointer, sample.time_ms, sample.pressure),
        (4, 12, Some(0.5))
    );
    assert_eq!((sample.tilt_x, sample.tilt_y), (Some(10.0), Some(-5.0)));
    assert!(!sample.is_eraser);
}

#[test]
fn a_press_outside_the_canvas_starts_nothing_but_a_lift_there_still_arrives() {
    assert!(contact(report(mneme_tablet::Phase::Down, 10.0, 10.0), 1.0, CANVAS).is_none());
    let (phase, _) =
        contact(report(mneme_tablet::Phase::Up, 10.0, 10.0), 1.0, CANVAS).expect("a lift");
    assert_eq!(phase, mneme_desktop::shell::ink::PointerPhase::Up);
}

#[test]
fn the_eraser_end_is_marked_and_an_unusable_zoom_maps_nothing() {
    let mut eraser = report(mneme_tablet::Phase::Down, 400.0, 500.0);
    eraser.kind = mneme_tablet::Kind::Eraser;
    let (_, sample) = contact(eraser, 1.0, CANVAS).expect("inside");
    assert!(sample.is_eraser);
    assert!(contact(eraser, 0.0, CANVAS).is_none());
    assert!(contact(eraser, f32::NAN, CANVAS).is_none());
}
