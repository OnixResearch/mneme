#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

fn panel() -> (tempfile::TempDir, crate::notes::Vault, Panel) {
    let directory = tempfile::tempdir().expect("private folder");
    let scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "ink-pointer").expect("scope");
    let vault =
        crate::notes::Vault::ensure_folder(directory.path(), "pointer-test", scope).expect("vault");
    let note = vault
        .create_ink("Pointer note", mneme_notes::ink::Capabilities::UNOBSERVED)
        .expect("note");
    let mut panel = Panel::open(&vault, note.document, note.capture).expect("panel");
    panel.viewport = mneme_notes::ink::Viewport {
        scale: 2.0,
        origin: mneme_notes::ink::Point { x: 10.0, y: 20.0 },
    };
    (directory, vault, panel)
}

fn sample(pointer: u64, x: f64, y: f64, time_ms: u64) -> PointerSample {
    PointerSample {
        pointer,
        input: mneme_notes::ink::Input::Finger,
        point: mneme_notes::ink::Point { x, y },
        time_ms,
        pressure: None,
        tilt_x: None,
        tilt_y: None,
        is_eraser: false,
    }
}

/// Render `panel` inset from the window origin at `scale`, the way a
/// fractional-scale display shows it, and return the RGBA pixels.
fn render_scaled(
    renderer: &mut iced::Renderer,
    panel: &Panel,
    physical: iced::Size<u32>,
    scale: f32,
) -> Vec<u8> {
    let logical = iced::Size::new(
        physical.width as f32 / scale,
        physical.height as f32 / scale,
    );
    let view = iced::widget::container(panel.view()).padding(40);
    let mut interface = iced_runtime::UserInterface::build(
        view,
        logical,
        iced_runtime::user_interface::Cache::new(),
        renderer,
    );
    interface.draw(
        renderer,
        &iced::Theme::Light,
        &iced::advanced::renderer::Style {
            text_color: iced::Color::BLACK,
        },
        iced::mouse::Cursor::Unavailable,
    );
    let rgba = iced::advanced::renderer::Headless::screenshot(
        renderer,
        physical,
        scale,
        iced::Color::WHITE,
    );
    // The interface owns the text the renderer drew; it outlives the read.
    drop(interface);
    rgba
}

#[test]
fn native_pointer_obeys_viewport_pointer_ownership_and_cancel() {
    let (_directory, vault, mut panel) = panel();
    panel.pointer(&vault, PointerPhase::Down, sample(7, 30.0, 60.0, 10));
    panel.pointer(&vault, PointerPhase::Up, sample(8, 90.0, 120.0, 20));
    assert!(
        panel.session.editor.document().pages[0].layers[0]
            .strokes
            .is_empty()
    );
    panel.pointer(&vault, PointerPhase::Up, sample(7, 90.0, 120.0, 30));
    let stored = vault
        .ink_document(panel.session.pin)
        .expect("saved original");
    let stroke = &stored.pages[0].layers[0].strokes[0];
    assert_eq!(
        stroke.samples[0].point,
        mneme_notes::ink::Point { x: 10.0, y: 20.0 }
    );
    assert_eq!(
        stroke.samples[1].point,
        mneme_notes::ink::Point { x: 40.0, y: 50.0 }
    );
    assert!(stroke.samples.iter().all(|sample| sample.pressure.is_none()
        && sample.tilt_x.is_none()
        && sample.tilt_y.is_none()));
    let before = panel.session.pin;
    panel.pointer(&vault, PointerPhase::Down, sample(9, 50.0, 50.0, 40));
    panel.pointer(&vault, PointerPhase::Cancel, sample(9, 50.0, 50.0, 50));
    panel.pointer(&vault, PointerPhase::Up, sample(9, 80.0, 80.0, 60));
    assert_eq!(panel.session.pin, before);
}

#[test]
fn navigation_never_publishes_strokes_and_pan_does_not_accumulate_error() {
    let (_directory, vault, mut panel) = panel();
    panel.update(&vault, Event::Mode(Mode::Navigate));
    panel.pointer(&vault, PointerPhase::Down, sample(1, 30.0, 60.0, 10));
    panel.pointer(&vault, PointerPhase::Move, sample(1, 50.0, 80.0, 20));
    panel.pointer(&vault, PointerPhase::Up, sample(1, 70.0, 90.0, 30));
    assert_eq!(
        panel.viewport.origin,
        mneme_notes::ink::Point { x: 50.0, y: 50.0 }
    );
    assert!(
        panel.session.editor.document().pages[0].layers[0]
            .strokes
            .is_empty()
    );
}

#[test]
fn fast_native_erase_sweeps_between_samples_and_is_undoable() {
    let (_directory, vault, mut panel) = panel();
    panel.pointer(&vault, PointerPhase::Down, sample(1, 110.0, 60.0, 1));
    panel.pointer(&vault, PointerPhase::Up, sample(1, 110.0, 220.0, 2));
    let id = panel.session.editor.document().pages[0].layers[0].strokes[0]
        .id
        .clone();
    panel.update(&vault, Event::Mode(Mode::Erase));
    panel.pointer(&vault, PointerPhase::Down, sample(2, 30.0, 140.0, 3));
    panel.pointer(&vault, PointerPhase::Up, sample(2, 210.0, 140.0, 4));
    assert!(
        panel.session.editor.document().pages[0].layers[0]
            .strokes
            .is_empty()
    );
    panel.update(&vault, Event::Undo);
    assert_eq!(
        panel.session.editor.document().pages[0].layers[0].strokes[0].id,
        id
    );
}

#[test]
fn observed_pen_axes_are_retained_but_finger_axes_are_refused() {
    let (_directory, vault, mut panel) = panel();
    let mut pen = sample(1, 30.0, 60.0, 1);
    pen.input = mneme_notes::ink::Input::Stylus;
    pen.pressure = Some(0.25);
    pen.tilt_x = Some(-12.0);
    pen.tilt_y = Some(5.0);
    panel.pointer(&vault, PointerPhase::Down, pen);
    pen.time_ms = 2;
    pen.point.x = 50.0;
    pen.pressure = Some(0.75);
    panel.pointer(&vault, PointerPhase::Up, pen);
    let document = vault.ink_document(panel.session.pin).expect("pen original");
    assert!(document.capabilities.has_stylus);
    assert!(document.capabilities.has_pressure);
    assert!(document.capabilities.has_tilt);
    assert_eq!(
        document.pages[0].layers[0].strokes[0].samples[0].pressure,
        Some(0.25)
    );
    assert_eq!(
        document.pages[0].layers[0].strokes[0].samples[1].pressure,
        Some(0.75)
    );
    let before = panel.session.pin;
    pen.input = mneme_notes::ink::Input::Finger;
    pen.time_ms = 3;
    panel.pointer(&vault, PointerPhase::Down, pen);
    pen.time_ms = 4;
    panel.pointer(&vault, PointerPhase::Up, pen);
    assert_eq!(
        panel.session.pin, before,
        "finger pressure cannot invent a pen stroke"
    );
}

#[test]
fn the_stylus_eraser_end_erases_while_the_writing_tool_stays_chosen() {
    let (_directory, vault, mut panel) = panel();
    panel.mode = Mode::Write;
    let mut tip = sample(1, 30.0, 60.0, 1);
    tip.input = mneme_notes::ink::Input::Stylus;
    panel.pointer(&vault, PointerPhase::Down, tip);
    tip.point.x = 90.0;
    tip.time_ms = 2;
    panel.pointer(&vault, PointerPhase::Up, tip);
    let strokes = |panel: &Panel| {
        panel.session.editor.document().pages[0].layers[0]
            .strokes
            .len()
    };
    assert_eq!(strokes(&panel), 1, "the tip writes");

    let mut eraser = sample(2, 60.0, 40.0, 3);
    eraser.input = mneme_notes::ink::Input::Stylus;
    eraser.is_eraser = true;
    panel.pointer(&vault, PointerPhase::Down, eraser);
    eraser.point.y = 80.0;
    eraser.time_ms = 4;
    panel.pointer(&vault, PointerPhase::Up, eraser);
    assert_eq!(strokes(&panel), 0, "the eraser end erases what it crosses");
    assert_eq!(panel.mode, Mode::Write, "the chosen tool is unchanged");
}

#[test]
fn strokes_render_where_they_were_drawn_on_a_fractional_scale_display() {
    const SCALE: f32 = 1.75;
    let physical = iced::Size::new(1400, 1050);
    let (_directory, vault, mut panel) = panel();
    panel.viewport = mneme_notes::ink::Viewport {
        scale: 1.0,
        origin: mneme_notes::ink::Point { x: 0.0, y: 0.0 },
    };
    let mut renderer = iced::futures::executor::block_on(
        <iced::Renderer as iced::advanced::renderer::Headless>::new(
            iced_widgets::headless::embedded_font(),
            iced::Pixels(iced_widgets::headless::DEFAULT_TEXT_SIZE),
            Some(iced_widgets::headless::RENDERER_NAME),
        ),
    )
    .expect("software renderer");
    render_scaled(&mut renderer, &panel, physical, SCALE);
    let (_, before) = panel
        .pointer_surface()
        .expect("the canvas reported its layout");
    panel.pointer(&vault, PointerPhase::Down, sample(1, 40.0, 60.0, 1));
    panel.pointer(&vault, PointerPhase::Move, sample(1, 100.0, 60.0, 2));
    panel.pointer(&vault, PointerPhase::Up, sample(1, 160.0, 60.0, 3));
    assert_eq!(
        panel.session.editor.document().pages[0].layers[0]
            .strokes
            .len(),
        1
    );
    let rgba = render_scaled(&mut renderer, &panel, physical, SCALE);
    let (_, canvas) = panel
        .pointer_surface()
        .expect("the canvas reported its layout");
    // Saving reports the new pin in a message; the page must not move under
    // the pen when that message appears.
    assert!(
        (canvas.y - before.y).abs() < 0.5,
        "the canvas moved from {before:?} to {canvas:?}"
    );
    assert!(
        canvas.x > 0.0,
        "the canvas must sit right of the window origin"
    );
    assert!(
        canvas.y > 0.0,
        "the canvas must sit below the window origin"
    );
    // The stroke's middle sample, at the canvas origin plus its own offset,
    // all in physical pixels: the scale applies to the canvas origin too.
    let x = ((canvas.x + 100.0) * SCALE).round() as usize;
    let y = ((canvas.y + 60.0) * SCALE).round() as usize;
    let width = usize::try_from(physical.width).expect("the width fits in usize");
    let is_inked = (y.saturating_sub(3)..=y + 3).any(|row| {
        let pixel = &rgba[(row * width + x) * 4..][..4];
        pixel[0] < 96 && pixel[1] < 96 && pixel[2] < 128
    });
    assert!(is_inked, "no ink at physical ({x}, {y}) under the stroke");
}
