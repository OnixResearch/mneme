//! Mneme desktop design tokens and component styles.
//!
//! One visual language for the notes shell: layered surfaces, a restrained
//! accent, compact typography, and explicit hover/pressed/focused/selected
//! states. Tokens are derived from the active Iced theme so dark and light stay
//! readable.
#![forbid(unsafe_code)]
#![allow(unknown_lints, explicit_defaults)] // documented boundary allowance

/// Spacing scale in pixels.
pub const SPACE_XS: f32 = 4.0;
pub const SPACE_SM: f32 = 8.0;
pub const SPACE_MD: f32 = 12.0;
pub const SPACE_LG: f32 = 16.0;
pub const SPACE_XL: f32 = 24.0;

/// Corner radii in pixels.
pub const RADIUS_SM: f32 = 6.0;
pub const RADIUS_MD: f32 = 10.0;
pub const RADIUS_LG: f32 = 14.0;

/// Type scale in pixels.
pub const TEXT_XS: f32 = 10.0;
pub const TEXT_SM: f32 = 11.0;
pub const TEXT_BASE: f32 = 12.0;
pub const TEXT_BODY: f32 = 13.0;
pub const TEXT_MD: f32 = 15.0;
pub const TEXT_LG: f32 = 18.0;
pub const TEXT_XL: f32 = 24.0;
pub const TEXT_TITLE: f32 = 28.0;

/// A semantic color role for badges and status surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

/// The application theme mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

/// The application theme for one mode.
pub fn theme(mode: ThemeMode) -> iced::Theme {
    if mode == ThemeMode::Dark {
        iced::Theme::custom("Mneme Dark", dark_palette())
    } else {
        iced::Theme::custom("Mneme Light", light_palette())
    }
}

fn dark_palette() -> iced::theme::Palette {
    iced::theme::Palette {
        background: color(0x0E, 0x10, 0x14),
        text: color(0xE6, 0xE9, 0xF0),
        primary: color(0x7A, 0xA2, 0xF7),
        success: color(0x7B, 0xD8, 0x8F),
        warning: color(0xE0, 0xAF, 0x68),
        danger: color(0xF7, 0x76, 0x8E),
    }
}

fn light_palette() -> iced::theme::Palette {
    iced::theme::Palette {
        background: color(0xF6, 0xF7, 0xF9),
        text: color(0x1B, 0x1D, 0x22),
        primary: color(0x3B, 0x6F, 0xF6),
        success: color(0x2E, 0x9E, 0x6B),
        warning: color(0xB7, 0x79, 0x1F),
        danger: color(0xD1, 0x43, 0x43),
    }
}

const fn color(r: u8, g: u8, b: u8) -> iced::Color {
    iced::Color {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

fn mix(left: iced::Color, right: iced::Color, amount: f32) -> iced::Color {
    iced::Color {
        r: left.r + (right.r - left.r) * amount,
        g: left.g + (right.g - left.g) * amount,
        b: left.b + (right.b - left.b) * amount,
        a: left.a + (right.a - left.a) * amount,
    }
}

fn lighten(color: iced::Color, amount: f32) -> iced::Color {
    mix(color, iced::Color::WHITE, amount)
}

fn darken(color: iced::Color, amount: f32) -> iced::Color {
    mix(color, iced::Color::BLACK, amount)
}

/// Muted secondary text that stays readable on the base surface.
pub fn muted(theme: &iced::Theme) -> iced::Color {
    mix(theme.palette().text, theme.palette().background, 0.42)
}

/// Faint tertiary text for counts and hints.
pub fn faint(theme: &iced::Theme) -> iced::Color {
    mix(theme.palette().text, theme.palette().background, 0.58)
}

/// Muted text style for secondary labels.
pub fn muted_text(theme: &iced::Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(muted(theme)),
    }
}

/// Faint text style for counts and hints.
pub fn faint_text(theme: &iced::Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(faint(theme)),
    }
}

/// Accent text style for active labels.
pub fn accent_text(theme: &iced::Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(theme.palette().primary),
    }
}

/// Danger text style for errors and unavailable states.
pub fn danger_text(theme: &iced::Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(theme.palette().danger),
    }
}

/// A slightly stronger border for inputs and the editor.
fn input_border_color(theme: &iced::Theme) -> iced::Color {
    if theme.extended_palette().is_dark {
        iced::Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.16,
        }
    } else {
        iced::Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.14,
        }
    }
}

/// A subtle 1 px border color for the active mode.
pub fn border_color(theme: &iced::Theme) -> iced::Color {
    if theme.extended_palette().is_dark {
        iced::Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.10,
        }
    } else {
        iced::Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.10,
        }
    }
}

fn accent_soft(theme: &iced::Theme) -> iced::Color {
    mix(theme.palette().primary, theme.palette().background, 0.82)
}

fn surface(theme: &iced::Theme) -> iced::Color {
    if theme.extended_palette().is_dark {
        mix(theme.palette().background, iced::Color::WHITE, 0.045)
    } else {
        iced::Color::WHITE
    }
}

fn raised(theme: &iced::Theme) -> iced::Color {
    if theme.extended_palette().is_dark {
        mix(theme.palette().background, iced::Color::WHITE, 0.085)
    } else {
        mix(iced::Color::WHITE, theme.palette().background, 0.55)
    }
}

fn input_surface(theme: &iced::Theme) -> iced::Color {
    if theme.extended_palette().is_dark {
        mix(theme.palette().background, iced::Color::BLACK, 0.15)
    } else {
        iced::Color::WHITE
    }
}

fn border(width: f32, color: iced::Color, radius: f32) -> iced::Border {
    iced::Border {
        color,
        width,
        radius: radius.into(),
    }
}

/// The window canvas below the cards.
pub fn canvas(theme: &iced::Theme) -> iced::widget::container::Style {
    iced::widget::container::Style {
        background: Some(theme.palette().background.into()),
        text_color: Some(theme.palette().text),
        ..iced::widget::container::Style::default()
    }
}

/// A raised card that holds one pane.
pub fn card(theme: &iced::Theme) -> iced::widget::container::Style {
    iced::widget::container::Style {
        background: Some(surface(theme).into()),
        text_color: Some(theme.palette().text),
        border: border(1.0, border_color(theme), RADIUS_LG),
        ..iced::widget::container::Style::default()
    }
}

/// The brand mark: a small rounded accent square.
pub fn brand_dot(theme: &iced::Theme) -> iced::widget::container::Style {
    iced::widget::container::Style {
        background: Some(theme.palette().primary.into()),
        border: iced::Border {
            color: iced::Color::TRANSPARENT,
            width: 0.0,
            radius: 3.0.into(),
        },
        ..iced::widget::container::Style::default()
    }
}

/// The header bar background.
pub fn header(theme: &iced::Theme) -> iced::widget::container::Style {
    iced::widget::container::Style {
        background: Some(surface(theme).into()),
        text_color: Some(theme.palette().text),
        border: border(1.0, border_color(theme), RADIUS_MD),
        ..iced::widget::container::Style::default()
    }
}

/// A raised inner surface such as a code block.
pub fn raised_surface(theme: &iced::Theme) -> iced::widget::container::Style {
    iced::widget::container::Style {
        background: Some(raised(theme).into()),
        text_color: Some(theme.palette().text),
        border: border(1.0, border_color(theme), RADIUS_SM),
        ..iced::widget::container::Style::default()
    }
}

/// A quote surface with an accent rule.
pub fn quote(theme: &iced::Theme) -> iced::widget::container::Style {
    iced::widget::container::Style {
        text_color: Some(theme.palette().text),
        border: iced::Border {
            color: theme.palette().primary,
            width: 3.0,
            radius: RADIUS_SM.into(),
        },
        ..iced::widget::container::Style::default()
    }
}

/// An admonition surface in the warning role.
pub fn admonition(theme: &iced::Theme) -> iced::widget::container::Style {
    let warning = theme.palette().warning;
    iced::widget::container::Style {
        background: Some(mix(warning, theme.palette().background, 0.86).into()),
        text_color: Some(theme.palette().text),
        border: border(
            1.0,
            mix(warning, theme.palette().background, 0.55),
            RADIUS_SM,
        ),
        ..iced::widget::container::Style::default()
    }
}

/// A full-width rule.
pub fn rule(theme: &iced::Theme) -> iced::widget::container::Style {
    iced::widget::container::Style {
        background: Some(border_color(theme).into()),
        ..iced::widget::container::Style::default()
    }
}

/// A forward action: accent fill with readable text.
pub fn primary_button(
    theme: &iced::Theme,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let accent = theme.palette().primary;
    let background = match status {
        iced::widget::button::Status::Active => accent,
        iced::widget::button::Status::Hovered => lighten(accent, 0.12),
        iced::widget::button::Status::Pressed => darken(accent, 0.10),
        iced::widget::button::Status::Disabled => mix(accent, theme.palette().background, 0.62),
    };
    iced::widget::button::Style {
        background: Some(background.into()),
        text_color: if iced::Color::WHITE.is_readable_on(background) {
            iced::Color::WHITE
        } else {
            theme.palette().background
        },
        border: border(0.0, iced::Color::TRANSPARENT, RADIUS_SM),
        shadow: iced::Shadow::default(),
        snap: true,
    }
}

/// A secondary action on a raised surface.
pub fn secondary_button(
    theme: &iced::Theme,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let (background, text_color) = match status {
        iced::widget::button::Status::Active => (Some(surface(theme)), theme.palette().text),
        iced::widget::button::Status::Hovered => (Some(raised(theme)), theme.palette().text),
        iced::widget::button::Status::Pressed => {
            let pressed = theme.extended_palette().background.strong.color;
            (Some(pressed), theme.palette().text)
        }
        iced::widget::button::Status::Disabled => (Some(surface(theme)), faint(theme)),
    };
    iced::widget::button::Style {
        background: background.map(Into::into),
        text_color,
        border: border(1.0, border_color(theme), RADIUS_SM),
        shadow: iced::Shadow::default(),
        snap: true,
    }
}

/// A quiet action that only shows a surface on hover.
pub fn ghost_button(
    theme: &iced::Theme,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let (background, text_color) = match status {
        iced::widget::button::Status::Active => (None, muted(theme)),
        iced::widget::button::Status::Hovered => (Some(raised(theme)), theme.palette().text),
        iced::widget::button::Status::Pressed => {
            let pressed = theme.extended_palette().background.strong.color;
            (Some(pressed), theme.palette().text)
        }
        iced::widget::button::Status::Disabled => (None, faint(theme)),
    };
    iced::widget::button::Style {
        background: background.map(Into::into),
        text_color,
        border: border(0.0, iced::Color::TRANSPARENT, RADIUS_SM),
        shadow: iced::Shadow::default(),
        snap: true,
    }
}

/// Whether a row or tab is selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selected {
    Yes,
    No,
}

/// A selectable row or tab: ghost at rest, accent-tinted when active.
pub fn selectable(
    selection: Selected,
) -> impl Fn(&iced::Theme, iced::widget::button::Status) -> iced::widget::button::Style {
    let is_active = selection == Selected::Yes;
    move |theme, status| {
        let accent = theme.palette().primary;
        let (background, text_color) = if is_active {
            match status {
                iced::widget::button::Status::Hovered => (Some(accent_soft(theme)), accent),
                iced::widget::button::Status::Pressed => (
                    Some(mix(accent, theme.palette().background, 0.72)),
                    theme.palette().text,
                ),
                _ => (Some(accent_soft(theme)), accent),
            }
        } else {
            match status {
                iced::widget::button::Status::Active => (None, muted(theme)),
                iced::widget::button::Status::Hovered => {
                    (Some(raised(theme)), theme.palette().text)
                }
                iced::widget::button::Status::Pressed => {
                    (Some(raised(theme)), theme.palette().text)
                }
                iced::widget::button::Status::Disabled => (None, faint(theme)),
            }
        };
        iced::widget::button::Style {
            background: background.map(Into::into),
            text_color,
            border: border(0.0, iced::Color::TRANSPARENT, RADIUS_SM),
            shadow: iced::Shadow::default(),
            snap: true,
        }
    }
}

/// A small status pill.
pub fn badge_style(theme: &iced::Theme, role: Role) -> iced::widget::container::Style {
    let palette = theme.palette();
    let (base, background) = match role {
        Role::Neutral => (muted(theme), raised(theme)),
        Role::Accent => (palette.primary, accent_soft(theme)),
        Role::Success => (
            palette.success,
            mix(palette.success, palette.background, 0.86),
        ),
        Role::Warning => (
            palette.warning,
            mix(palette.warning, palette.background, 0.86),
        ),
        Role::Danger => (
            palette.danger,
            mix(palette.danger, palette.background, 0.86),
        ),
    };
    iced::widget::container::Style {
        background: Some(background.into()),
        text_color: Some(base),
        border: iced::Border {
            color: mix(base, palette.background, 0.7),
            width: 1.0,
            radius: 8.0.into(),
        },
        ..iced::widget::container::Style::default()
    }
}

/// Render a small status pill.
pub fn badge<'a, Message: 'a>(label: impl Into<String>, role: Role) -> iced::Element<'a, Message> {
    iced::widget::container(iced::widget::text(label.into()).size(TEXT_XS))
        .padding([2, 7])
        .style(move |theme| badge_style(theme, role))
        .into()
}

/// Text input surface with an accent focus border.
pub fn text_input_style(
    theme: &iced::Theme,
    status: iced::widget::text_input::Status,
) -> iced::widget::text_input::Style {
    let accent = theme.palette().primary;
    let border_color = match status {
        iced::widget::text_input::Status::Focused { .. } => accent,
        iced::widget::text_input::Status::Hovered => mix(accent, theme.palette().background, 0.65),
        iced::widget::text_input::Status::Disabled => input_border_color(theme),
        iced::widget::text_input::Status::Active => input_border_color(theme),
    };
    iced::widget::text_input::Style {
        background: input_surface(theme).into(),
        border: border(1.0, border_color, RADIUS_SM),
        icon: muted(theme),
        placeholder: faint(theme),
        value: theme.palette().text,
        selection: accent_soft(theme),
    }
}

/// Source editor surface with an accent focus border.
pub fn editor_style(
    theme: &iced::Theme,
    status: iced::widget::text_editor::Status,
) -> iced::widget::text_editor::Style {
    let accent = theme.palette().primary;
    let border_color = match status {
        iced::widget::text_editor::Status::Focused { .. } => accent,
        iced::widget::text_editor::Status::Hovered => mix(accent, theme.palette().background, 0.65),
        iced::widget::text_editor::Status::Disabled | iced::widget::text_editor::Status::Active => {
            input_border_color(theme)
        }
    };
    iced::widget::text_editor::Style {
        background: surface(theme).into(),
        border: border(1.0, border_color, RADIUS_SM),
        placeholder: faint(theme),
        value: theme.palette().text,
        selection: accent_soft(theme),
    }
}

/// Thin scrollbar rail with a muted scroller and accent hover.
pub fn scrollable_style(
    theme: &iced::Theme,
    status: iced::widget::scrollable::Status,
) -> iced::widget::scrollable::Style {
    let is_hovering = matches!(
        status,
        iced::widget::scrollable::Status::Hovered { .. }
            | iced::widget::scrollable::Status::Dragged { .. }
    );
    let scroller_color = if is_hovering {
        mix(theme.palette().primary, theme.palette().background, 0.35)
    } else {
        mix(muted(theme), theme.palette().background, 0.45)
    };
    let rail = iced::widget::scrollable::Rail {
        background: None,
        border: iced::Border::default(),
        scroller: iced::widget::scrollable::Scroller {
            background: scroller_color.into(),
            border: iced::Border {
                color: iced::Color::TRANSPARENT,
                width: 0.0,
                radius: 4.0.into(),
            },
        },
    };
    iced::widget::scrollable::Style {
        container: iced::widget::container::Style::default(),
        vertical_rail: rail,
        horizontal_rail: rail,
        gap: None,
        auto_scroll: iced::widget::scrollable::AutoScroll {
            background: surface(theme).into(),
            border: border(1.0, border_color(theme), RADIUS_SM),
            shadow: iced::Shadow::default(),
            icon: muted(theme),
        },
    }
}

/// Validate the visual tokens without panicking, for the acceptance harness.
pub fn token_self_check() -> Result<(), String> {
    for (mode, label) in [(ThemeMode::Dark, "dark"), (ThemeMode::Light, "light")] {
        let theme = theme(mode);
        let palette = theme.palette();
        if !palette.text.is_readable_on(palette.background) {
            return Err(format!(
                "{label}: primary text is not readable on the canvas"
            ));
        }
        if palette.text.relative_contrast(palette.background) < 4.5 {
            return Err(format!("{label}: primary text contrast is below 4.5"));
        }
        if muted(&theme).relative_contrast(palette.background) < 3.0 {
            return Err(format!("{label}: muted text contrast is below 3.0"));
        }
        if !palette.text.is_readable_on(surface(&theme)) {
            return Err(format!("{label}: primary text is not readable on a card"));
        }
    }
    let theme = theme(ThemeMode::Dark);
    let active = primary_button(&theme, iced::widget::button::Status::Active).background;
    let hovered = primary_button(&theme, iced::widget::button::Status::Hovered).background;
    let pressed = primary_button(&theme, iced::widget::button::Status::Pressed).background;
    if active == hovered || hovered == pressed {
        return Err("primary button states do not differ".to_owned());
    }
    if ghost_button(&theme, iced::widget::button::Status::Active)
        .background
        .is_some()
        || ghost_button(&theme, iced::widget::button::Status::Hovered)
            .background
            .is_none()
    {
        return Err("ghost button hover state is wrong".to_owned());
    }
    if selectable(Selected::Yes)(&theme, iced::widget::button::Status::Active)
        .background
        .is_none()
    {
        return Err("selected rows have no accent surface".to_owned());
    }
    let active_input = text_input_style(&theme, iced::widget::text_input::Status::Active);
    let focused_input = text_input_style(
        &theme,
        iced::widget::text_input::Status::Focused { is_hovered: false },
    );
    if active_input.border.color == focused_input.border.color {
        return Err("text input focus border does not differ".to_owned());
    }
    let active_editor = editor_style(&theme, iced::widget::text_editor::Status::Active);
    let focused_editor = editor_style(
        &theme,
        iced::widget::text_editor::Status::Focused { is_hovered: false },
    );
    if active_editor.border.color == focused_editor.border.color {
        return Err("editor focus border does not differ".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;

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
        assert_eq!(selected.text_color, theme.palette().primary);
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
}
