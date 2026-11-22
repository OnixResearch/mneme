fn stroke(id: &str, x: f64) -> super::Stroke {
    super::Stroke {
        id: id.to_owned(),
        pen: super::Pen::Pen,
        input: super::Input::Mouse,
        color: [20, 30, 40, 255],
        width: 2.0,
        offset: super::Point { x: 0.0, y: 0.0 },
        samples: vec![
            super::Sample {
                point: super::Point { x, y: 10.0 },
                time_ms: 12,
                pressure: None,
                tilt_x: None,
                tilt_y: None,
            },
            super::Sample {
                point: super::Point {
                    x: x + 5.0,
                    y: 20.0,
                },
                time_ms: 25,
                pressure: None,
                tilt_x: None,
                tilt_y: None,
            },
        ],
    }
}

fn editor() -> super::Editor {
    super::Editor::new(super::Document::new(
        "document-1".to_owned(),
        super::Capabilities::default(),
    ))
    .expect("editor")
}

// Holders keep an editor in place; each helper hands it to one transition
// and stores its successor, as the desktop session does.
fn apply(editor: &mut super::Editor, change: super::Change) -> Result<(), String> {
    let (next, outcome) = std::mem::take(editor).apply(change);
    *editor = next;
    outcome
}

fn observe(editor: &mut super::Editor, observed: super::Capabilities) -> Result<(), String> {
    let (next, outcome) = std::mem::take(editor).observe_capabilities(observed);
    *editor = next;
    outcome
}

fn undo(editor: &mut super::Editor) -> bool {
    let (next, has_stepped) = std::mem::take(editor).undo();
    *editor = next;
    has_stepped
}

fn redo(editor: &mut super::Editor) -> bool {
    let (next, has_stepped) = std::mem::take(editor).redo();
    *editor = next;
    has_stepped
}

fn add(editor: &mut super::Editor, id: &str, x: f64) {
    apply(
        editor,
        super::Change::Add {
            page: "page-1".to_owned(),
            layer: "layer-1".to_owned(),
            stroke: stroke(id, x),
        },
    )
    .expect("add");
}

fn ids(editor: &super::Editor) -> Vec<&str> {
    editor.document().pages[0].layers[0]
        .strokes
        .iter()
        .map(|stroke| stroke.id.as_str())
        .collect()
}

#[test]
fn removing_and_moving_preserve_identity_order_samples_and_exact_undo() {
    let mut editor = editor();
    add(&mut editor, "a", 10.0);
    add(&mut editor, "b", 30.0);
    add(&mut editor, "c", 50.0);
    let original = editor.document().clone();
    apply(
        &mut editor,
        super::Change::Move {
            page: "page-1".to_owned(),
            layer: "layer-1".to_owned(),
            ids: vec!["c".to_owned(), "a".to_owned()],
            dx: 0.1,
            dy: 5.2,
        },
    )
    .expect("move");
    assert!(editor.document().validate().is_ok());
    assert_eq!(ids(&editor), ["a", "b", "c"]);
    assert_eq!(
        editor.document().pages[0].layers[0].strokes[0].samples,
        original.pages[0].layers[0].strokes[0].samples
    );
    assert!(undo(&mut editor));
    assert_eq!(editor.document(), &original);
    assert!(redo(&mut editor));
    let moved = editor.document().clone();
    apply(
        &mut editor,
        super::Change::Remove {
            page: "page-1".to_owned(),
            layer: "layer-1".to_owned(),
            ids: vec!["c".to_owned(), "a".to_owned()],
        },
    )
    .expect("erase");
    assert_eq!(ids(&editor), ["b"]);
    assert!(undo(&mut editor));
    assert_eq!(editor.document(), &moved);
    assert!(redo(&mut editor));
    assert_eq!(ids(&editor), ["b"]);
}

#[test]
fn snapping_to_a_page_edge_cannot_store_a_negative_rounded_coordinate() {
    let mut document = super::Document::new("drawing".to_owned(), super::Capabilities::default());
    let mut dot = stroke("dot", 0.1);
    dot.samples.truncate(1);
    dot.offset.x = 0.2;
    document.pages[0].layers[0].strokes.push(dot);
    let original = document.clone();
    let mut editor = super::Editor::new(document).expect("valid translated dot");
    let result = apply(
        &mut editor,
        super::Change::Move {
            page: "page-1".to_owned(),
            layer: "layer-1".to_owned(),
            ids: vec!["dot".to_owned()],
            dx: -0.30000000000000004,
            dy: 0.0,
        },
    );
    assert!(
        result.is_err(),
        "the stored sample plus new offset would be negative"
    );
    assert_eq!(editor.document(), &original);
    assert!(
        !undo(&mut editor),
        "refused movement must not enter history"
    );
}

#[test]
fn refused_multi_selection_never_partially_changes_the_drawing() {
    let mut editor = editor();
    add(&mut editor, "left", 10.0);
    add(&mut editor, "edge", 990.0);
    let original = editor.document().clone();
    for change in [
        super::Change::Move {
            page: "page-1".to_owned(),
            layer: "layer-1".to_owned(),
            ids: vec!["left".to_owned(), "edge".to_owned()],
            dx: 10.0,
            dy: 0.0,
        },
        super::Change::Remove {
            page: "page-1".to_owned(),
            layer: "layer-1".to_owned(),
            ids: vec!["left".to_owned(), "missing".to_owned()],
        },
        super::Change::Remove {
            page: "page-1".to_owned(),
            layer: "layer-1".to_owned(),
            ids: vec!["left".to_owned(), "left".to_owned()],
        },
        super::Change::Add {
            page: "page-1".to_owned(),
            layer: "layer-1".to_owned(),
            stroke: stroke("left", 300.0),
        },
    ] {
        assert!(apply(&mut editor, change).is_err());
        assert_eq!(editor.document(), &original);
    }
    assert!(
        undo(&mut editor),
        "refusals must not replace the last successful undo"
    );
    assert_eq!(ids(&editor), ["left"]);
}

#[test]
fn a_new_gesture_after_undo_replaces_only_redo_history() {
    let mut editor = editor();
    add(&mut editor, "a", 10.0);
    add(&mut editor, "b", 20.0);
    assert!(undo(&mut editor));
    add(&mut editor, "c", 30.0);
    assert!(!redo(&mut editor));
    assert_eq!(ids(&editor), ["a", "c"]);
    assert!(undo(&mut editor));
    assert!(undo(&mut editor));
    assert!(ids(&editor).is_empty());
}

#[test]
fn pressure_tilt_time_and_capability_mismatches_are_not_invented_or_normalized() {
    let mut document = super::Document::new("drawing".to_owned(), super::Capabilities::default());
    document.pages[0].layers[0].strokes.push(stroke("a", 10.0));
    let good = document.clone();
    document.pages[0].layers[0].strokes[0].samples[0].pressure = Some(0.5);
    assert!(
        document.validate().is_err(),
        "a mouse has no stylus pressure"
    );
    document = good.clone();
    document.pages[0].layers[0].strokes[0].input = super::Input::Stylus;
    assert!(
        document.validate().is_err(),
        "stylus identity needs a declared device capability"
    );
    document.capabilities = super::Capabilities {
        has_stylus: true,
        has_pressure: true,
        has_tilt: true,
    };
    document.pages[0].layers[0].strokes[0].samples[0].pressure = Some(f64::NAN);
    assert!(document.validate().is_err());
    document = good.clone();
    document.pages[0].layers[0].strokes[0].samples[1].time_ms = 11;
    assert!(
        document.validate().is_err(),
        "out-of-order samples cannot be silently sorted"
    );
    document = good;
    document.pages[0].layers[0].strokes[0].samples[0].tilt_y = Some(1.0);
    assert!(
        document.validate().is_err(),
        "missing tilt must remain absent"
    );
}

#[test]
fn observed_pen_capabilities_accumulate_and_admit_only_observed_axes() {
    let mut drawing = editor();
    let mut pen = stroke("pen", 10.0);
    pen.input = super::Input::Stylus;
    pen.samples[0].pressure = Some(0.4);
    let add_pen = || super::Change::Add {
        page: "page-1".to_owned(),
        layer: "layer-1".to_owned(),
        stroke: pen.clone(),
    };
    assert!(
        apply(&mut drawing, add_pen()).is_err(),
        "an unobserved stylus cannot add pressure"
    );
    observe(
        &mut drawing,
        super::Capabilities {
            has_stylus: true,
            has_pressure: true,
            has_tilt: false,
        },
    )
    .expect("observed pen");
    apply(&mut drawing, add_pen()).expect("pressure the pen reported");
    assert!(undo(&mut drawing));
    assert!(
        drawing.document().capabilities.has_pressure,
        "undoing a stroke keeps the observed device fact"
    );
    observe(&mut drawing, super::Capabilities::default()).expect("finger input");
    assert!(
        drawing.document().capabilities.has_stylus,
        "later finger input does not retract a stylus"
    );
    let mut tilted = stroke("tilted", 40.0);
    tilted.input = super::Input::Stylus;
    tilted.samples[0].tilt_x = Some(5.0);
    let add_tilted = super::Change::Add {
        page: "page-1".to_owned(),
        layer: "layer-1".to_owned(),
        stroke: tilted,
    };
    assert!(
        apply(&mut drawing, add_tilted).is_err(),
        "tilt was never observed"
    );
    let mut fresh = editor();
    let axes_without_pen = super::Capabilities {
        has_stylus: false,
        has_pressure: true,
        has_tilt: false,
    };
    assert!(observe(&mut fresh, axes_without_pen).is_err());
    assert_eq!(
        fresh.document().capabilities,
        super::Capabilities::default()
    );
}

#[test]
fn total_sample_admission_is_recovered_by_erase_undo_and_redo() {
    let mut document = super::Document::new("drawing".to_owned(), super::Capabilities::default());
    for number in 0..8 {
        let mut full = stroke(&format!("stroke-{number}"), 10.0);
        full.samples = vec![full.samples[0]; super::MAX_SAMPLES];
        document.pages[0].layers[0].strokes.push(full);
    }
    let mut editor = super::Editor::new(document).expect("exact total sample bound");
    let next = super::Change::Add {
        page: "page-1".to_owned(),
        layer: "layer-1".to_owned(),
        stroke: stroke("new", 30.0),
    };
    assert!(
        apply(&mut editor, next.clone()).is_err(),
        "the next samples exceed the declared budget"
    );
    apply(
        &mut editor,
        super::Change::Remove {
            page: "page-1".to_owned(),
            layer: "layer-1".to_owned(),
            ids: vec!["stroke-0".to_owned()],
        },
    )
    .expect("erase");
    assert!(undo(&mut editor));
    assert!(
        apply(&mut editor, next.clone()).is_err(),
        "undo restores the charged samples"
    );
    assert!(redo(&mut editor));
    assert!(
        apply(&mut editor, next).is_ok(),
        "erasing makes room without changing the bound"
    );
}

#[test]
fn panning_and_zooming_invert_the_drawing_coordinates_and_reject_invalid_views() {
    let page = super::Point {
        x: 123.25,
        y: 247.5,
    };
    for scale in [0.1, 0.5, 1.0, 8.0] {
        let view = super::Viewport {
            scale,
            origin: super::Point { x: -25.0, y: 64.0 },
        };
        let screen = view.to_screen(page).expect("screen");
        let mapped = view.to_page(screen).expect("page");
        assert!((mapped.x - page.x).abs() < 1e-9);
        assert!((mapped.y - page.y).abs() < 1e-9);
    }
    for scale in [0.0, -1.0, f64::NAN, f64::INFINITY, 8.01] {
        let view = super::Viewport {
            scale,
            origin: super::Point { x: 0.0, y: 0.0 },
        };
        assert!(view.to_page(page).is_none());
        assert!(view.to_screen(page).is_none());
    }
    let dot = stroke("dot", 10.0);
    assert!(
        dot.bounds()
            .expect("bounds")
            .contains(super::Point { x: 12.0, y: 15.0 })
    );
}
