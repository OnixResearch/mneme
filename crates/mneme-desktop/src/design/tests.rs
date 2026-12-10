#![allow(clippy::expect_used)]

use super::*;

#[test]
fn every_supported_window_width_leaves_a_usable_main_pane() {
    // Half of a 1462-pixel laptop screen and a third of a 3072-pixel
    // monitor are both in this range.
    let mut width = MIN_WINDOW_WIDTH;
    while width <= 4_000.0 {
        let layout = ShellLayout::for_width(width);
        assert!(
            layout.main_width(width) >= MAIN_MIN_WIDTH,
            "{layout:?} at {width} leaves {} for the main pane",
            layout.main_width(width)
        );
        width += 1.0;
    }
}

#[test]
fn the_three_pane_layout_starts_where_it_fits() {
    assert_eq!(
        ShellLayout::for_width(WIDE_MIN_WIDTH - 1.0),
        ShellLayout::Compact
    );
    assert_eq!(ShellLayout::for_width(WIDE_MIN_WIDTH), ShellLayout::Wide);
    // The acceptance render keeps its three-region geometry.
    assert_eq!(ShellLayout::for_width(1_200.0), ShellLayout::Wide);
    assert_eq!(ShellLayout::for_width(720.0), ShellLayout::Compact);
}

#[test]
fn both_themes_keep_primary_text_readable() {
    for (mode, label) in [(ThemeMode::Dark, "dark"), (ThemeMode::Light, "light")] {
        let theme = theme(mode);
        let palette = theme.palette();
        assert!(
            palette.text.is_readable_on(palette.background),
            "primary text is not readable on the canvas ({label})"
        );
        assert!(
            palette.text.relative_contrast(palette.background) >= 4.5,
            "primary text contrast is below 4.5 ({label})"
        );
        let muted = muted(&theme);
        assert!(
            muted.relative_contrast(palette.background) >= 3.0,
            "muted text contrast is below 3.0 ({label})"
        );
    }
}

#[test]
fn button_variants_have_distinct_states() {
    let theme = theme(ThemeMode::Dark);
    let active = primary_button(&theme, iced::widget::button::Status::Active).background;
    let hovered = primary_button(&theme, iced::widget::button::Status::Hovered).background;
    let pressed = primary_button(&theme, iced::widget::button::Status::Pressed).background;
    assert!(active.is_some());
    assert_ne!(active, hovered);
    assert_ne!(hovered, pressed);

    let secondary = secondary_button(&theme, iced::widget::button::Status::Active);
    assert!(secondary.border.width > 0.0);
    assert!(
        ghost_button(&theme, iced::widget::button::Status::Active)
            .background
            .is_none()
    );
    assert!(
        ghost_button(&theme, iced::widget::button::Status::Hovered)
            .background
            .is_some()
    );
}

#[test]
fn selected_rows_use_the_accent_surface() {
    let theme = theme(ThemeMode::Dark);
    let selected = selectable(Selected::Yes)(&theme, iced::widget::button::Status::Active);
    let resting = selectable(Selected::No)(&theme, iced::widget::button::Status::Active);
    assert!(selected.background.is_some());
    assert!(resting.background.is_none());
    // A selected row is marked by an accent-tinted surface and an accent
    // border, while its text keeps readable contrast. The previous
    // accent-on-accent text was 3.27:1 and failed the readability tier
    // (DesktopAudit-18); the visible marker beside the style is the row
    // prefix, so selection is still not colour-only.
    assert_eq!(selected.border.width, 1.0);
    assert_eq!(selected.border.color, theme.palette().primary);
    assert!(
        selected.text_color.relative_contrast(accent_soft(&theme)) >= 4.5,
        "selected row text is not readable on its accent surface"
    );
}

#[test]
fn inputs_and_editor_show_focus() {
    let theme = theme(ThemeMode::Light);
    let active = text_input_style(&theme, iced::widget::text_input::Status::Active);
    let focused = text_input_style(
        &theme,
        iced::widget::text_input::Status::Focused { is_hovered: false },
    );
    assert_ne!(active.border.color, focused.border.color);
    let editor_active = editor_style(&theme, iced::widget::text_editor::Status::Active);
    let editor_focused = editor_style(
        &theme,
        iced::widget::text_editor::Status::Focused { is_hovered: false },
    );
    assert_ne!(editor_active.border.color, editor_focused.border.color);
}

#[test]
fn disabled_inputs_and_editor_look_disabled() {
    // EvalSuitesAudit-15: the disabled variant must not look editable.
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let theme = theme(mode);
        let active = text_input_style(&theme, iced::widget::text_input::Status::Active);
        let disabled = text_input_style(&theme, iced::widget::text_input::Status::Disabled);
        assert_ne!(
            active.background, disabled.background,
            "{mode:?} input fill"
        );
        assert_ne!(active.value, disabled.value, "{mode:?} input value");
        assert_ne!(
            active.border.color, disabled.border.color,
            "{mode:?} input border"
        );
        let editor_active = editor_style(&theme, iced::widget::text_editor::Status::Active);
        let editor_disabled = editor_style(&theme, iced::widget::text_editor::Status::Disabled);
        assert_ne!(
            editor_active.background, editor_disabled.background,
            "{mode:?} editor fill"
        );
        assert_ne!(
            editor_active.value, editor_disabled.value,
            "{mode:?} editor value"
        );
    }
}

#[test]
fn caveat_text_reaches_readable_contrast() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let theme = theme(mode);
        let palette = theme.palette();
        for (name, color) in [("muted", muted(&theme)), ("faint", faint(&theme))] {
            for (surface_name, background) in
                [("canvas", palette.background), ("card", surface(&theme))]
            {
                assert!(
                    color.relative_contrast(background) >= 4.5,
                    "{name} text is below 4.5:1 on the {surface_name} ({mode:?})"
                );
            }
        }
    }
}

#[test]
fn selectable_rows_have_distinct_states() {
    let theme = theme(ThemeMode::Light);
    let resting = selectable(Selected::Yes)(&theme, iced::widget::button::Status::Active);
    let hovered = selectable(Selected::Yes)(&theme, iced::widget::button::Status::Hovered);
    let pressed = selectable(Selected::Yes)(&theme, iced::widget::button::Status::Pressed);
    assert_ne!(resting.background, hovered.background);
    assert_ne!(hovered.background, pressed.background);
    assert_ne!(resting.background, pressed.background);
    let row_resting = selectable(Selected::No)(&theme, iced::widget::button::Status::Active);
    let row_hovered = selectable(Selected::No)(&theme, iced::widget::button::Status::Hovered);
    let row_pressed = selectable(Selected::No)(&theme, iced::widget::button::Status::Pressed);
    assert_ne!(row_hovered.background, row_pressed.background);
    assert_ne!(row_resting.background, row_hovered.background);
}

fn labelled_shell(with_content: bool) -> iced::Element<'static, ()> {
    let pane = |width: f32, label: &'static str| -> iced::Element<'static, ()> {
        let body: iced::Element<'static, ()> = if with_content {
            iced::widget::text(label).size(TEXT_BODY).into()
        } else {
            iced::widget::space().into()
        };
        iced::widget::container(body)
            .width(if width > 0.0 {
                iced::Length::Fixed(width)
            } else {
                iced::Length::Fill
            })
            .height(iced::Length::Fill)
            .style(card)
            .into()
    };
    shell_frame(
        ShellLayout::Wide,
        iced::widget::container(iced::widget::text("Mneme · project:cedar · committed"))
            .height(HEADER_HEIGHT)
            .width(iced::Length::Fill)
            .style(header)
            .into(),
        pane(SIDEBAR_WIDTH, "Notes"),
        pane(0.0, "Source"),
        pane(CONTEXT_WIDTH, "Outgoing links"),
    )
}

#[test]
fn shell_render_reports_ink_for_every_region() {
    let render = render_shell(1200, 800, || labelled_shell(true)).expect("shell render");
    for region in [
        ShellRegion::Header,
        ShellRegion::Sidebar,
        ShellRegion::Main,
        ShellRegion::Context,
    ] {
        assert!(
            render.dark_ink.get(region) >= SHELL_MIN_REGION_INK,
            "{:?} region has {} ink pixels",
            region,
            render.dark_ink.get(region)
        );
        assert!(render.light_ink.get(region) >= SHELL_MIN_REGION_INK);
    }
    assert_ne!(render.dark_digest, render.light_digest);
}

#[test]
fn shell_render_fails_when_a_pane_has_no_content() {
    // DesktopAudit-8 / EvalSuitesAudit-11: a shell whose panes render
    // nothing must be rejected, not accepted on background pixels.
    let error = render_shell(1200, 800, || labelled_shell(false))
        .expect_err("an empty shell has no ink to verify");
    assert!(error.contains("ink pixels"), "unexpected error: {error}");
}

/// A dark theme file whose colors keep every contrast rule.
const PAPER: &str = r##"{
    "format": "mneme.theme",
    "name": "Paper",
    "dark": {
        "background": "#101820",
        "text": "#f2efe6",
        "primary": "#8ab4f8",
        "success": "#81c995",
        "warning": "#fdd663",
        "danger": "#f28b82"
    }
}"##;

#[test]
fn a_theme_file_restyles_its_mode_and_leaves_the_other_alone() {
    let palettes = super::Palettes::parse(PAPER).expect("a readable theme");
    let dark = palettes.theme(super::ThemeMode::Dark);
    assert_eq!(dark.palette().background, super::color(0x10, 0x18, 0x20));
    assert_eq!(
        palettes.theme(super::ThemeMode::Light).palette(),
        super::theme(super::ThemeMode::Light).palette(),
        "a mode the file leaves out keeps Mneme's palette"
    );
}

#[test]
fn a_theme_file_that_breaks_a_rule_is_refused_with_the_rule() {
    let faint = PAPER.replace("#f2efe6", "#2a3038");
    let error = super::Palettes::parse(&faint).expect_err("unreadable text");
    assert!(error.contains("dark: primary text"), "{error}");
    let malformed = PAPER.replace("#8ab4f8", "blue");
    let error = super::Palettes::parse(&malformed).expect_err("not a color");
    assert!(error.contains("primary is \"blue\""), "{error}");
    let empty = r#"{"format": "mneme.theme", "name": "None"}"#;
    assert!(super::Palettes::parse(empty).is_err());
}
