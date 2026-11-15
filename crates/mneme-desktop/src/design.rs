//! Mneme desktop design tokens and component styles.
//!
//! One visual language for the notes shell: layered surfaces, a restrained
//! accent, compact typography, and explicit hover/pressed/focused/selected
//! states. Tokens are derived from the active Iced theme so dark and light stay
//! readable.
#![forbid(unsafe_code)]
#![allow(unknown_lints, explicit_defaults)] // documented boundary allowance

pub mod typeface;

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

/// Interface zoom levels in percent, smallest first.
pub const ZOOM_PERCENTS: [u16; 8] = [80, 90, 100, 110, 125, 150, 175, 200];

/// The position of 100% in [`ZOOM_PERCENTS`].
const ZOOM_DEFAULT: usize = 2;

/// One interface zoom level: every size in the window scales by it, and the
/// layout responds to the smaller logical width a larger zoom leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zoom(usize);

impl Default for Zoom {
    fn default() -> Zoom {
        Zoom::unscaled()
    }
}

impl Zoom {
    /// 100%: the interface at its designed size.
    pub fn unscaled() -> Zoom {
        Zoom(ZOOM_DEFAULT)
    }

    /// The level of `percent`, when it is one of [`ZOOM_PERCENTS`].
    pub fn of_percent(percent: u16) -> Option<Zoom> {
        ZOOM_PERCENTS
            .iter()
            .position(|level| *level == percent)
            .map(Zoom)
    }

    /// The level in percent.
    pub fn percent(self) -> u16 {
        ZOOM_PERCENTS.get(self.0).copied().unwrap_or(100)
    }

    /// The scale factor the window applies.
    pub fn factor(self) -> f32 {
        f32::from(self.percent()) / 100.0
    }

    /// The next larger level, or this one at the largest.
    pub fn larger(self) -> Zoom {
        Zoom(
            self.0
                .saturating_add(1)
                .min(ZOOM_PERCENTS.len().saturating_sub(1)),
        )
    }

    /// The next smaller level, or this one at the smallest.
    pub fn smaller(self) -> Zoom {
        Zoom(self.0.saturating_sub(1))
    }

    /// Whether a window `width` by `height` logical pixels at 100% still
    /// holds the narrowest supported layout at this level.
    pub fn fits(self, width: f32, height: f32) -> bool {
        width / self.factor() >= MIN_WINDOW_WIDTH && height / self.factor() >= MIN_WINDOW_HEIGHT
    }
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

/// A theme file's palettes: its own colors for the dark mode, the light mode,
/// or both. A mode the file leaves out keeps Mneme's palette.
#[derive(Clone, Debug, PartialEq)]
pub struct Palettes {
    pub name: String,
    pub dark: Option<iced::theme::Palette>,
    pub light: Option<iced::theme::Palette>,
}

/// The format name a theme file declares.
const THEME_FORMAT: &str = "mneme.theme";

/// One mode's colors as a theme file writes them, `#rrggbb` each.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenPalette {
    background: String,
    text: String,
    primary: String,
    success: String,
    warning: String,
    danger: String,
}

/// A theme file as written.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenTheme {
    format: String,
    name: String,
    dark: Option<WrittenPalette>,
    light: Option<WrittenPalette>,
}

impl Palettes {
    /// Read a theme file: `{"format": "mneme.theme", "name": …, "dark": {…},
    /// "light": {…}}`, each palette giving `#rrggbb` colors for
    /// `background`, `text`, `primary`, `success`, `warning` and
    /// `danger`. A file whose palettes break the contrast rules every built-in
    /// theme keeps is refused with the rule it breaks.
    pub fn parse(text: &str) -> Result<Palettes, String> {
        let written: WrittenTheme =
            serde_json::from_str(text).map_err(|error| format!("not a theme file: {error}"))?;
        if written.format != THEME_FORMAT {
            return Err(format!("not a theme file: format is {:?}", written.format));
        }
        if written.dark.is_none() && written.light.is_none() {
            return Err("the theme gives no dark or light palette".to_owned());
        }
        let palettes = Palettes {
            name: written.name,
            dark: written
                .dark
                .map(|palette| palette_of(&palette))
                .transpose()?,
            light: written
                .light
                .map(|palette| palette_of(&palette))
                .transpose()?,
        };
        for (mode, label) in [(ThemeMode::Dark, "dark"), (ThemeMode::Light, "light")] {
            check_theme(&palettes.theme(mode), label)?;
        }
        Ok(palettes)
    }

    /// The theme for `mode`: this file's palette when it has one, otherwise
    /// Mneme's.
    pub fn theme(&self, mode: ThemeMode) -> iced::Theme {
        let palette = match mode {
            ThemeMode::Dark => self.dark,
            ThemeMode::Light => self.light,
        };
        match palette {
            Some(palette) => iced::Theme::custom(self.name.clone(), palette),
            None => theme(mode),
        }
    }
}

/// The palette a theme file writes, with every color read.
fn palette_of(written: &WrittenPalette) -> Result<iced::theme::Palette, String> {
    Ok(iced::theme::Palette {
        background: hex_color("background", &written.background)?,
        text: hex_color("text", &written.text)?,
        primary: hex_color("primary", &written.primary)?,
        success: hex_color("success", &written.success)?,
        warning: hex_color("warning", &written.warning)?,
        danger: hex_color("danger", &written.danger)?,
    })
}

/// A `#rrggbb` color.
fn hex_color(role: &str, text: &str) -> Result<iced::Color, String> {
    let digits = text
        .strip_prefix('#')
        .filter(|digits| digits.len() == 6 && digits.is_ascii())
        .ok_or_else(|| format!("{role} is {text:?}, not a #rrggbb color"))?;
    let channel = |range: std::ops::Range<usize>| {
        digits
            .get(range)
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
            .ok_or_else(|| format!("{role} is {text:?}, not a #rrggbb color"))
    };
    Ok(color(channel(0..2)?, channel(2..4)?, channel(4..6)?))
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

/// The light palette. Its role colors are deep enough to read as text at
/// 4.5:1 on every surface and badge fill (see [`token_self_check`]).
fn light_palette() -> iced::theme::Palette {
    iced::theme::Palette {
        background: color(0xF6, 0xF7, 0xF9),
        text: color(0x1B, 0x1D, 0x22),
        primary: color(0x2D, 0x55, 0xBD),
        success: color(0x20, 0x6F, 0x4B),
        warning: color(0x86, 0x58, 0x17),
        danger: color(0xAD, 0x38, 0x38),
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
    mix(theme.palette().text, theme.palette().background, 0.28)
}

/// Faint tertiary text for counts, hints and caveats.
///
/// The mix is chosen so the tier still reaches 4.5:1 against both the canvas
/// and a card surface in each theme: caveat text such as "showing 5 of 8" or
/// "results may be incomplete" carries meaning and is never decorative.
pub fn faint(theme: &iced::Theme) -> iced::Color {
    mix(theme.palette().text, theme.palette().background, 0.35)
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
            a: 0.18,
        }
    } else {
        iced::Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.16,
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

/// A card floating over the page, such as a link's hover card. It has no
/// shadow: the software renderer's redraw does not cover a shadow drawn
/// past the card, so one would leave a trace when the card closes.
pub fn popover(theme: &iced::Theme) -> iced::widget::container::Style {
    iced::widget::container::Style {
        background: Some(theme.palette().background.into()),
        text_color: Some(theme.palette().text),
        border: border(1.0, theme.palette().primary, RADIUS_LG),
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

/// One row of a previewed table, outlined with the subtle border.
pub fn table_cell(theme: &iced::Theme) -> iced::widget::container::Style {
    iced::widget::container::Style {
        border: iced::Border {
            color: border_color(theme),
            width: 1.0,
            radius: 0.0.into(),
        },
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

/// An irreversible action: danger fill with readable text.
pub fn danger_button(
    theme: &iced::Theme,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let danger = theme.palette().danger;
    let background = match status {
        iced::widget::button::Status::Active => danger,
        iced::widget::button::Status::Hovered => lighten(danger, 0.12),
        iced::widget::button::Status::Pressed => darken(danger, 0.10),
        iced::widget::button::Status::Disabled => mix(danger, theme.palette().background, 0.62),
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
        let (background, text_color, accent_border) = if is_active {
            match status {
                iced::widget::button::Status::Hovered => (
                    Some(mix(accent, theme.palette().background, 0.72)),
                    theme.palette().text,
                    true,
                ),
                iced::widget::button::Status::Pressed => (
                    Some(mix(accent, theme.palette().background, 0.62)),
                    theme.palette().text,
                    true,
                ),
                iced::widget::button::Status::Disabled => (None, faint(theme), false),
                iced::widget::button::Status::Active => {
                    (Some(accent_soft(theme)), theme.palette().text, true)
                }
            }
        } else {
            match status {
                iced::widget::button::Status::Active => (None, muted(theme), false),
                iced::widget::button::Status::Hovered => {
                    (Some(raised(theme)), theme.palette().text, false)
                }
                iced::widget::button::Status::Pressed => {
                    let pressed = theme.extended_palette().background.strong.color;
                    (
                        Some(mix(pressed, theme.palette().background, 0.55)),
                        theme.palette().text,
                        false,
                    )
                }
                iced::widget::button::Status::Disabled => (None, faint(theme), false),
            }
        };
        iced::widget::button::Style {
            background: background.map(Into::into),
            text_color,
            border: if accent_border {
                border(1.0, accent, RADIUS_SM)
            } else {
                border(0.0, iced::Color::TRANSPARENT, RADIUS_SM)
            },
            shadow: iced::Shadow::default(),
            snap: true,
        }
    }
}

/// A badge role's text color and fill.
fn badge_colors(theme: &iced::Theme, role: Role) -> (iced::Color, iced::Color) {
    let palette = theme.palette();
    match role {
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
    }
}

/// A small status pill.
pub fn badge_style(theme: &iced::Theme, role: Role) -> iced::widget::container::Style {
    let palette = theme.palette();
    let (base, background) = badge_colors(theme, role);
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
    if matches!(status, iced::widget::text_input::Status::Disabled) {
        // A disabled input must not look editable: flatter surface, fainter
        // value, and a dimmer border than any interactive state.
        return iced::widget::text_input::Style {
            background: mix(input_surface(theme), theme.palette().background, 0.55).into(),
            border: border(1.0, border_color(theme).scale_alpha(0.5), RADIUS_SM),
            icon: faint(theme),
            placeholder: faint(theme),
            value: faint(theme),
            selection: theme.extended_palette().background.strong.color,
        };
    }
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
    if matches!(status, iced::widget::text_editor::Status::Disabled) {
        return iced::widget::text_editor::Style {
            background: mix(surface(theme), theme.palette().background, 0.55).into(),
            border: border(1.0, border_color(theme).scale_alpha(0.5), RADIUS_SM),
            placeholder: faint(theme),
            value: faint(theme),
            selection: theme.extended_palette().background.strong.color,
        };
    }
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
    check_theme(&theme(ThemeMode::Dark), "dark")?;
    check_theme(&theme(ThemeMode::Light), "light")?;
    let theme = theme(ThemeMode::Dark);
    check_button_states(&theme)?;
    check_selectable_states(&theme)?;
    check_input_states(&theme)?;
    check_editor_states(&theme)
}

/// Check one theme's text contrast and surface separation.
fn check_theme(theme: &iced::Theme, label: &str) -> Result<(), String> {
    let palette = theme.palette();
    if !palette.text.is_readable_on(palette.background) {
        return Err(format!(
            "{label}: primary text is not readable on the canvas"
        ));
    }
    if palette.text.relative_contrast(palette.background) < 4.5 {
        return Err(format!("{label}: primary text contrast is below 4.5"));
    }
    if muted(theme).relative_contrast(palette.background) < 3.0 {
        return Err(format!("{label}: muted text contrast is below 3.0"));
    }
    if !palette.text.is_readable_on(surface(theme)) {
        return Err(format!("{label}: primary text is not readable on a card"));
    }
    // Caveat text ("showing 5 of 8", "results may be incomplete") carries
    // meaning, so every text tier reaches 4.5:1 on canvas and card.
    for (tier, color) in [("muted", muted(theme)), ("faint", faint(theme))] {
        for (name, background) in [
            ("canvas", palette.background),
            ("card", surface(theme)),
            ("raised", raised(theme)),
        ] {
            if color.relative_contrast(background) < 4.5 {
                return Err(format!(
                    "{label}: {tier} text contrast is below 4.5 on the {name}"
                ));
            }
        }
    }
    // Role colors label badges, links, errors and compared lines, so each
    // reaches 4.5:1 on every surface and on its own badge fill.
    for role in [
        Role::Neutral,
        Role::Accent,
        Role::Success,
        Role::Warning,
        Role::Danger,
    ] {
        let (color, badge) = badge_colors(theme, role);
        for (name, background) in [
            ("canvas", palette.background),
            ("card", surface(theme)),
            ("raised", raised(theme)),
            ("badge", badge),
        ] {
            if color.relative_contrast(background) < 4.5 {
                return Err(format!(
                    "{label}: {role:?} text contrast is below 4.5 on the {name}"
                ));
            }
        }
    }
    // Layered surfaces need a visible separation: either the fill or the
    // border must differ from the canvas.
    if surface(theme) == palette.background {
        return Err(format!("{label}: card and canvas share one fill"));
    }
    if border_color(theme).a < 0.12 {
        return Err(format!("{label}: the card border is invisible"));
    }
    Ok(())
}

/// Check that the button tiers distinguish their states.
fn check_button_states(theme: &iced::Theme) -> Result<(), String> {
    let active = primary_button(theme, iced::widget::button::Status::Active).background;
    let hovered = primary_button(theme, iced::widget::button::Status::Hovered).background;
    let pressed = primary_button(theme, iced::widget::button::Status::Pressed).background;
    let disabled = primary_button(theme, iced::widget::button::Status::Disabled).background;
    if active == hovered || hovered == pressed || pressed == disabled {
        return Err("primary button states do not differ".to_owned());
    }
    if ghost_button(theme, iced::widget::button::Status::Active)
        .background
        .is_some()
        || ghost_button(theme, iced::widget::button::Status::Hovered)
            .background
            .is_none()
    {
        return Err("ghost button hover state is wrong".to_owned());
    }
    let secondary_active = secondary_button(theme, iced::widget::button::Status::Active);
    let secondary_disabled = secondary_button(theme, iced::widget::button::Status::Disabled);
    if secondary_active == secondary_disabled {
        return Err("secondary button disabled state does not differ".to_owned());
    }
    Ok(())
}

/// Check that a selectable row distinguishes every button state.
fn check_selectable_states(theme: &iced::Theme) -> Result<(), String> {
    let states = [
        iced::widget::button::Status::Active,
        iced::widget::button::Status::Hovered,
        iced::widget::button::Status::Pressed,
        iced::widget::button::Status::Disabled,
    ];
    for (index, first) in states.iter().enumerate() {
        for second in &states[index + 1..] {
            if selectable(Selected::Yes)(theme, *first) == selectable(Selected::Yes)(theme, *second)
            {
                return Err(format!(
                    "selected row states {first:?} and {second:?} are identical"
                ));
            }
            if selectable(Selected::No)(theme, *first) == selectable(Selected::No)(theme, *second) {
                return Err(format!(
                    "unselected row states {first:?} and {second:?} are identical"
                ));
            }
        }
    }
    if selectable(Selected::Yes)(theme, iced::widget::button::Status::Active)
        .background
        .is_none()
    {
        return Err("selected rows have no accent surface".to_owned());
    }
    Ok(())
}

/// Check that the text input tiers distinguish their states.
fn check_input_states(theme: &iced::Theme) -> Result<(), String> {
    let active_input = text_input_style(theme, iced::widget::text_input::Status::Active);
    let focused_input = text_input_style(
        theme,
        iced::widget::text_input::Status::Focused { is_hovered: false },
    );
    if active_input.border.color == focused_input.border.color {
        return Err("text input focus border does not differ".to_owned());
    }
    let disabled_input = text_input_style(theme, iced::widget::text_input::Status::Disabled);
    if disabled_input == active_input
        || disabled_input.value == active_input.value
        || disabled_input.background == active_input.background
    {
        return Err("text input disabled style does not differ".to_owned());
    }
    Ok(())
}

/// Check that the source editor tiers distinguish their states.
fn check_editor_states(theme: &iced::Theme) -> Result<(), String> {
    let active_editor = editor_style(theme, iced::widget::text_editor::Status::Active);
    let focused_editor = editor_style(
        theme,
        iced::widget::text_editor::Status::Focused { is_hovered: false },
    );
    if active_editor.border.color == focused_editor.border.color {
        return Err("editor focus border does not differ".to_owned());
    }
    let disabled_editor = editor_style(theme, iced::widget::text_editor::Status::Disabled);
    if disabled_editor == active_editor
        || disabled_editor.value == active_editor.value
        || disabled_editor.background == active_editor.background
    {
        return Err("source editor disabled style does not differ".to_owned());
    }
    Ok(())
}

/// Width of the notes sidebar pane, in logical pixels.
pub const SIDEBAR_WIDTH: f32 = 264.0;
/// Width of the context pane, in logical pixels.
pub const CONTEXT_WIDTH: f32 = 380.0;
/// Narrowest main pane the shell lays out, in logical pixels.
pub const MAIN_MIN_WIDTH: f32 = 420.0;
/// Width of the notes sidebar in the compact layout, in logical pixels.
pub const COMPACT_SIDEBAR_WIDTH: f32 = 220.0;
/// Narrowest window the shell supports: the compact layout at its minimum.
pub const MIN_WINDOW_WIDTH: f32 = COMPACT_SIDEBAR_WIDTH + MAIN_MIN_WIDTH + 3.0 * SPACE_MD;
/// Lowest window the shell supports, in logical pixels.
pub const MIN_WINDOW_HEIGHT: f32 = 560.0;
/// Narrowest window that fits the sidebar, a usable main pane and the context
/// pane side by side.
pub const WIDE_MIN_WIDTH: f32 = SIDEBAR_WIDTH + CONTEXT_WIDTH + MAIN_MIN_WIDTH + 4.0 * SPACE_MD;

/// How the shell arranges its panes for one window width.
///
/// Tiling compositors give a window a share of the screen rather than its
/// requested size: half of a laptop screen is about 720 logical pixels, where
/// three fixed panes leave the main pane no width at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellLayout {
    /// Sidebar, main pane and context pane side by side.
    Wide,
    /// A narrower sidebar beside the main pane, with the context pane below
    /// the main pane.
    Compact,
}

impl ShellLayout {
    /// The layout for a window `width` logical pixels wide.
    pub fn for_width(width: f32) -> Self {
        if width >= WIDE_MIN_WIDTH {
            ShellLayout::Wide
        } else {
            ShellLayout::Compact
        }
    }

    /// Width of the notes sidebar.
    pub const fn sidebar_width(self) -> f32 {
        match self {
            ShellLayout::Wide => SIDEBAR_WIDTH,
            ShellLayout::Compact => COMPACT_SIDEBAR_WIDTH,
        }
    }

    /// Width of the context pane.
    pub const fn context_width(self) -> iced::Length {
        match self {
            ShellLayout::Wide => iced::Length::Fixed(CONTEXT_WIDTH),
            ShellLayout::Compact => iced::Length::Fill,
        }
    }

    /// Width left for the main pane in a window `width` logical pixels wide.
    pub fn main_width(self, width: f32) -> f32 {
        let beside = match self {
            ShellLayout::Wide => CONTEXT_WIDTH + SPACE_MD,
            ShellLayout::Compact => 0.0,
        };
        width - 2.0 * SPACE_MD - self.sidebar_width() - SPACE_MD - beside
    }
}

/// Header bar height, in logical pixels, used to place the pane row.
pub const HEADER_HEIGHT: f32 = 44.0;
/// Smallest ink count a rendered shell region must show.
///
/// Ink is the number of pixels that differ from the region's dominant colour,
/// so a region whose content is missing (title, editor, preview, links tab)
/// collapses to canvas colour and falls below this floor.
pub const SHELL_MIN_REGION_INK: usize = 200;

/// A named pane of the three-pane shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellRegion {
    /// The header bar with the workspace, status and theme control.
    Header,
    /// The notes sidebar.
    Sidebar,
    /// The writing or Engine pane.
    Main,
    /// The context pane holding Links, Properties and Engine tabs.
    Context,
}

impl ShellRegion {
    /// Stable label used by evidence and tests.
    pub fn label(self) -> &'static str {
        match self {
            ShellRegion::Header => "header",
            ShellRegion::Sidebar => "sidebar",
            ShellRegion::Main => "main",
            ShellRegion::Context => "context",
        }
    }
}

/// Ink counts for every shell region of one capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShellInk {
    /// Ink pixels in the header.
    pub header: usize,
    /// Ink pixels in the sidebar.
    pub sidebar: usize,
    /// Ink pixels in the main pane.
    pub main: usize,
    /// Ink pixels in the context pane.
    pub context: usize,
}

impl ShellInk {
    /// Ink pixels in one region.
    #[allow(unknown_lints, usize_in_public_api)] // ink pixel counts mirror the capture surface's pixel count
    pub fn get(&self, region: ShellRegion) -> usize {
        match region {
            ShellRegion::Header => self.header,
            ShellRegion::Sidebar => self.sidebar,
            ShellRegion::Main => self.main,
            ShellRegion::Context => self.context,
        }
    }
}

/// The three-pane shell frame: header above a row of sidebar, main and context.
///
/// Every render of the application shell goes through this function so the
/// acceptance render and the running window share one layout, and so
/// [`shell_ink`] can name the regions it measures.
pub fn shell_frame<'a, Message: 'a>(
    layout: ShellLayout,
    header: iced::Element<'a, Message>,
    sidebar: iced::Element<'a, Message>,
    main: iced::Element<'a, Message>,
    context: iced::Element<'a, Message>,
) -> iced::Element<'a, Message> {
    let body: iced::Element<'a, Message> = match layout {
        ShellLayout::Wide => iced::widget::row![sidebar, main, context]
            .spacing(SPACE_MD)
            .height(iced::Length::Fill)
            .into(),
        ShellLayout::Compact => iced::widget::row![
            sidebar,
            iced::widget::column![
                iced::widget::container(main).height(iced::Length::FillPortion(3)),
                iced::widget::container(context).height(iced::Length::FillPortion(2)),
            ]
            .spacing(SPACE_MD)
            .width(iced::Length::Fill)
            .height(iced::Length::Fill),
        ]
        .spacing(SPACE_MD)
        .height(iced::Length::Fill)
        .into(),
    };
    iced::widget::container(
        iced::widget::column![header, body]
            .spacing(SPACE_MD)
            .padding(SPACE_MD),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .style(canvas)
    .into()
}

/// A rendered pair of shell captures with the ink measured in each region.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellRender {
    /// Content digest of the dark capture.
    pub dark_digest: String,
    /// Content digest of the light capture.
    pub light_digest: String,
    /// Region ink for the dark capture.
    pub dark_ink: ShellInk,
    /// Region ink for the light capture.
    pub light_ink: ShellInk,
}

/// Render the shell in both themes and fail when a region carries no content.
///
/// `build` is called once per theme because an Iced element is consumed by
/// rendering. Our own content is data-only, so both builds render the same
/// model state in a different palette.
pub fn render_shell<'a, Message: 'a>(
    width: u32,
    height: u32,
    build: impl Fn() -> iced::Element<'a, Message>,
) -> Result<ShellRender, String> {
    let mut digests = Vec::with_capacity(2);
    let mut inks = Vec::with_capacity(2);
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let mut surface = iced_widgets::headless::HeadlessSurface::new(width, height, {
            theme(mode).palette().background
        })
        .map_err(|error| format!("headless surface: {error:?}"))?;
        let capture = surface.render::<Message>(build(), &theme(mode));
        let ink = shell_ink(&capture)?;
        verify_shell_ink(mode, &ink)?;
        inks.push(ink);
        digests.push(capture.blake3());
    }
    if digests[0] == digests[1] {
        return Err("dark and light shell captures are identical".to_owned());
    }
    let light_ink = inks.pop().ok_or_else(|| "missing light ink".to_owned())?;
    let dark_ink = inks.pop().ok_or_else(|| "missing dark ink".to_owned())?;
    let light_digest = digests
        .pop()
        .ok_or_else(|| "missing light digest".to_owned())?;
    let dark_digest = digests
        .pop()
        .ok_or_else(|| "missing dark digest".to_owned())?;
    Ok(ShellRender {
        dark_digest,
        light_digest,
        dark_ink,
        light_ink,
    })
}

/// Fail when any shell region carries less ink than [`SHELL_MIN_REGION_INK`].
pub fn verify_shell_ink(mode: ThemeMode, ink: &ShellInk) -> Result<(), String> {
    for region in [
        ShellRegion::Header,
        ShellRegion::Sidebar,
        ShellRegion::Main,
        ShellRegion::Context,
    ] {
        let count = ink.get(region);
        if count < SHELL_MIN_REGION_INK {
            return Err(format!(
                "{mode:?} shell {} region has {count} ink pixels, below {SHELL_MIN_REGION_INK}",
                region.label()
            ));
        }
    }
    Ok(())
}

/// Ink pixels per shell region: pixels that differ from the region's dominant colour.
pub fn shell_ink(capture: &iced_widgets::headless::Capture) -> Result<ShellInk, String> {
    let (width, height) = (capture.width(), capture.height());
    let pad = SPACE_MD;
    let body_top = pad + HEADER_HEIGHT + SPACE_MD;
    let right = width as f32 - pad;
    let main_left = pad + SIDEBAR_WIDTH + SPACE_MD;
    let main_right = right - CONTEXT_WIDTH - SPACE_MD;
    if main_right <= main_left {
        return Err(format!("shell is too narrow for three panes: {width} px"));
    }
    let regions = [
        (
            ShellRegion::Header,
            pad + 2.0,
            pad + 2.0,
            right - 2.0,
            pad + HEADER_HEIGHT - 2.0,
        ),
        (
            ShellRegion::Sidebar,
            pad + 2.0,
            body_top + 2.0,
            pad + SIDEBAR_WIDTH - 2.0,
            height as f32 - pad - 2.0,
        ),
        (
            ShellRegion::Main,
            main_left + 2.0,
            body_top + 2.0,
            main_right - 2.0,
            height as f32 - pad - 2.0,
        ),
        (
            ShellRegion::Context,
            right - CONTEXT_WIDTH + 2.0,
            body_top + 2.0,
            right - 2.0,
            height as f32 - pad - 2.0,
        ),
    ];
    let mut ink = ShellInk {
        header: 0,
        sidebar: 0,
        main: 0,
        context: 0,
    };
    for (region, left, top, region_right, bottom) in regions {
        let count = region_ink(capture, left, top, region_right, bottom)?;
        match region {
            ShellRegion::Header => ink.header = count,
            ShellRegion::Sidebar => ink.sidebar = count,
            ShellRegion::Main => ink.main = count,
            ShellRegion::Context => ink.context = count,
        }
    }
    Ok(ink)
}

/// Count pixels in one rectangle that differ from the rectangle's modal colour.
fn region_ink(
    capture: &iced_widgets::headless::Capture,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
) -> Result<usize, String> {
    let to_index = |value: f32| -> u32 { value.max(0.0).round() as u32 };
    let (left, top) = (to_index(left), to_index(top));
    let (right, bottom) = (to_index(right), to_index(bottom));
    if right <= left || bottom <= top {
        return Ok(0);
    }
    // Five bits per channel keeps the histogram small while still separating
    // text, borders and fills; the exact count is taken in the second pass.
    let mut histogram = std::collections::HashMap::new();
    for y in top..bottom {
        for x in left..right {
            let pixel = capture
                .pixel(x, y)
                .ok_or_else(|| format!("pixel {x},{y} is outside the capture"))?;
            *histogram.entry(bucket(pixel)).or_insert(0usize) += 1;
        }
    }
    let dominant = histogram
        .iter()
        .max_by_key(|(key, count)| (**count, **key))
        .map(|(key, _)| *key)
        .ok_or_else(|| "empty shell region".to_owned())?;
    let mut ink = 0;
    for y in top..bottom {
        for x in left..right {
            let pixel = capture
                .pixel(x, y)
                .ok_or_else(|| format!("pixel {x},{y} is outside the capture"))?;
            if bucket(pixel) != dominant {
                ink += 1;
            }
        }
    }
    Ok(ink)
}

fn bucket(pixel: [u8; 4]) -> u32 {
    (u32::from(pixel[0] >> 3) << 10) | (u32::from(pixel[1] >> 3) << 5) | u32::from(pixel[2] >> 3)
}

#[cfg(test)]
mod tests {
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
}
