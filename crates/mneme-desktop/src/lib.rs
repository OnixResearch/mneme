//! Mneme desktop application model and Rats adapters.
#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
#![allow(unknown_lints)]

pub mod design;
pub mod model;
pub mod notes;
pub mod preview;

/// Render a small real Iced/Rats widget tree without a display server.
///
/// This is the repeatable native-rendering check used by the acceptance
/// harness. It returns the content digest of the rendered surface.
pub fn headless_render_smoke() -> Result<String, String> {
    let themes =
        iced_widgets::theme::built_in_iced_themes().map_err(|error| format!("{error:?}"))?;
    if themes.is_empty() {
        return Err("Rats theme catalog is empty".to_owned());
    }
    let mut surface = iced_widgets::headless::HeadlessSurface::new(640, 220, iced::Color::WHITE)
        .map_err(|error| format!("{error:?}"))?;
    let capture = surface.render::<()>(
        iced::widget::column![
            iced::widget::text("Mneme workspace").size(28),
            iced::widget::text("DRAFT · source revision · coverage · keyboard focus"),
            iced::widget::text(format!("Rats themes: {}", themes.len())),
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

/// Render a styled panel in both application themes without a display server.
///
/// Returns `dark-digest,light-digest`. The digests must differ and both
/// surfaces must contain visible pixels.
#[allow(unknown_lints, unbounded_collection_growth)] // Octet structural exception: cohesive state-machine code; split tracked separately
pub fn themed_render_smoke() -> Result<String, String> {
    let mut digests = Vec::new();
    for mode in [design::ThemeMode::Dark, design::ThemeMode::Light] {
        let mut surface =
            iced_widgets::headless::HeadlessSurface::new(520, 320, iced::Color::WHITE)
                .map_err(|error| format!("{error:?}"))?;
        let tree = iced::widget::container(
            iced::widget::column![
                iced::widget::text("Mneme").size(24),
                iced::widget::text_input("Filter notes", ""),
                iced::widget::button("Save").style(design::primary_button),
                iced::widget::button("Refresh").style(design::secondary_button),
                design::badge("COMMITTED", design::Role::Success),
            ]
            .spacing(10),
        )
        .padding(16)
        .style(design::card);
        let capture = surface.render::<()>(tree, &design::theme(mode));
        if !capture.rgba().iter().any(|byte| *byte != 255) {
            return Err(format!(
                "themed render produced no visible content (mode={mode:?})"
            ));
        }
        digests.push(capture.blake3());
    }
    if digests[0] == digests[1] {
        return Err("dark and light themes rendered identical surfaces".to_owned());
    }
    Ok(digests.join(","))
}
