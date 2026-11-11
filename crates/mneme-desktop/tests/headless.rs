//! Rats/Iced consumer smoke without a window or display server.
#![allow(unknown_lints, clippy::expect_used, non_trait_imports)]

use iced::Color;
use iced::widget::{column, text};
use iced_widgets::headless::HeadlessSurface;
use iced_widgets::theme::built_in_iced_themes;

#[test]
fn rats_theme_and_iced_headless_render_are_available_to_mneme() {
    let themes = built_in_iced_themes().expect("built-in Rats themes");
    assert!(!themes.is_empty());
    assert!(themes[0].color("text").is_some());
    let mut surface = HeadlessSurface::new(520, 140, Color::WHITE).expect("headless surface");
    let capture = surface.render::<()>(
        column![
            text("Mneme workspace").size(28),
            text(format!("Rats themes: {}", themes.len())),
            text("DRAFT · source revision · coverage"),
        ]
        .spacing(8)
        .padding(16),
        &iced::Theme::Light,
    );
    assert_eq!(capture.width(), 520);
    assert_eq!(capture.height(), 140);
    assert!(capture.rgba().iter().any(|byte| *byte != 255));
    assert!(!capture.blake3().is_empty());
}
