#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

fn run(tool: &mut Tool, signals: &[Signal]) -> Vec<crate::Report> {
    let mut reports = Vec::with_capacity(signals.len());
    for signal in signals {
        tool.apply(*signal, &mut |report| reports.push(report));
    }
    reports
}

fn over_window(kind: crate::Kind) -> Tool {
    let mut tool = Tool::new(3);
    let reports = run(
        &mut tool,
        &[
            Signal::Kind(Some(kind)),
            Signal::Enter { is_window: true },
            Signal::Motion { x: 10.0, y: 20.0 },
            Signal::Frame(1_000),
        ],
    );
    assert!(reports.is_empty(), "hovering reports nothing: {reports:?}");
    tool
}

#[test]
fn a_stroke_reports_down_moves_and_up_with_the_reported_axes() {
    let mut tool = over_window(crate::Kind::Pen);
    let reports = run(
        &mut tool,
        &[
            Signal::Down,
            Signal::Pressure(32_768),
            Signal::Tilt { x: 12.5, y: -4.0 },
            Signal::Frame(1_004),
            Signal::Motion { x: 11.0, y: 22.0 },
            Signal::Pressure(65_535),
            Signal::Frame(1_012),
            Signal::Up,
            Signal::Frame(1_020),
        ],
    );
    let phases: Vec<_> = reports.iter().map(|report| report.phase).collect();
    assert_eq!(
        phases,
        [crate::Phase::Down, crate::Phase::Move, crate::Phase::Up]
    );
    let down = reports[0];
    assert_eq!((down.tool, down.kind), (3, crate::Kind::Pen));
    assert_eq!((down.x, down.y, down.elapsed_ms), (10.0, 20.0, 0));
    assert!((down.pressure.unwrap() - 0.5).abs() < 1e-4);
    assert_eq!((down.tilt_x, down.tilt_y), (Some(12.5), Some(-4.0)));
    let moved = reports[1];
    assert_eq!((moved.x, moved.y, moved.elapsed_ms), (11.0, 22.0, 8));
    assert_eq!(moved.pressure, Some(1.0));
    assert_eq!(reports[2].elapsed_ms, 16);
}

#[test]
fn a_tap_in_one_frame_goes_down_then_up() {
    let mut tool = over_window(crate::Kind::Pen);
    let reports = run(&mut tool, &[Signal::Down, Signal::Up, Signal::Frame(1_001)]);
    let phases: Vec<_> = reports.iter().map(|report| report.phase).collect();
    assert_eq!(phases, [crate::Phase::Down, crate::Phase::Up]);
}

#[test]
fn contact_over_another_surface_reports_nothing() {
    let mut tool = Tool::new(1);
    let reports = run(
        &mut tool,
        &[
            Signal::Kind(Some(crate::Kind::Pen)),
            Signal::Enter { is_window: false },
            Signal::Down,
            Signal::Motion { x: 5.0, y: 5.0 },
            Signal::Frame(10),
            Signal::Up,
            Signal::Frame(20),
        ],
    );
    assert!(reports.is_empty(), "{reports:?}");
}

#[test]
fn leaving_mid_contact_finishes_it_and_removal_cancels_it() {
    let mut tool = over_window(crate::Kind::Pen);
    let reports = run(
        &mut tool,
        &[
            Signal::Down,
            Signal::Frame(1_002),
            Signal::Motion { x: 30.0, y: 40.0 },
            Signal::Frame(1_010),
            Signal::Leave,
            Signal::Frame(1_011),
        ],
    );
    let last = reports.last().expect("a finished contact");
    assert_eq!((last.phase, last.x, last.y), (crate::Phase::Up, 30.0, 40.0));

    let mut tool = over_window(crate::Kind::Pen);
    let reports = run(
        &mut tool,
        &[Signal::Down, Signal::Frame(1_002), Signal::Removed],
    );
    assert_eq!(
        reports.last().map(|report| report.phase),
        Some(crate::Phase::Cancel)
    );
}

#[test]
fn the_eraser_end_is_reported_and_a_lens_tool_is_not() {
    let mut eraser = over_window(crate::Kind::Eraser);
    let reports = run(&mut eraser, &[Signal::Down, Signal::Frame(1_001)]);
    assert_eq!(reports[0].kind, crate::Kind::Eraser);

    let mut lens = Tool::new(2);
    let reports = run(
        &mut lens,
        &[
            Signal::Kind(None),
            Signal::Enter { is_window: true },
            Signal::Down,
            Signal::Frame(1),
            Signal::Up,
            Signal::Frame(2),
        ],
    );
    assert!(reports.is_empty(), "{reports:?}");
}

#[test]
fn axes_stay_absent_until_reported_and_do_not_survive_reentry() {
    let mut tool = over_window(crate::Kind::Pen);
    let reports = run(&mut tool, &[Signal::Down, Signal::Frame(1_001)]);
    assert_eq!(
        (reports[0].pressure, reports[0].tilt_x, reports[0].tilt_y),
        (None, None, None)
    );
    let reports = run(
        &mut tool,
        &[
            Signal::Pressure(65_535),
            Signal::Frame(1_002),
            Signal::Up,
            Signal::Frame(1_003),
            Signal::Leave,
            Signal::Enter { is_window: true },
            Signal::Down,
            Signal::Frame(1_100),
        ],
    );
    assert_eq!(reports.last().and_then(|report| report.pressure), None);
}

#[test]
fn elapsed_time_survives_the_compositor_clock_wrapping() {
    let mut tool = over_window(crate::Kind::Pen);
    let reports = run(
        &mut tool,
        &[
            Signal::Down,
            Signal::Frame(u32::MAX - 5),
            Signal::Motion { x: 1.0, y: 1.0 },
            Signal::Frame(10),
        ],
    );
    assert_eq!(reports[1].elapsed_ms, 16);
}
