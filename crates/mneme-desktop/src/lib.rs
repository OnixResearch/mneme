//! Mneme desktop application model and Rats adapters.
#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod model;
pub mod notes;
pub mod preview;

/// Render a small real Iced/Rats widget tree without a display server.
///
/// This is the repeatable native-rendering check used by the acceptance
/// harness. It returns the content digest of the rendered surface.
pub fn headless_render_smoke() -> Result<String, String> {
    use iced::Color;
    use iced::widget::{column, text};
    use iced_widgets::headless::HeadlessSurface;
    use iced_widgets::theme::built_in_iced_themes;

    let themes = built_in_iced_themes().map_err(|error| format!("{error:?}"))?;
    if themes.is_empty() {
        return Err("Rats theme catalog is empty".to_owned());
    }
    let mut surface =
        HeadlessSurface::new(640, 220, Color::WHITE).map_err(|error| format!("{error:?}"))?;
    let capture = surface.render::<()>(
        column![
            text("Mneme workspace").size(28),
            text("DRAFT · source revision · coverage · keyboard focus"),
            text(format!("Rats themes: {}", themes.len())),
        ]
        .spacing(8)
        .padding(16),
        &iced::Theme::Light,
    );
    if capture.width() != 640 || capture.height() != 220 {
        return Err("headless render surface has an unexpected size".to_owned());
    }
    if !capture.rgba().iter().any(|byte| *byte != 255) {
        return Err("headless render produced no visible content".to_owned());
    }
    Ok(capture.blake3())
}
