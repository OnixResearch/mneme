//! Rats/Iced consumer smoke without a window or display server.
#![allow(unknown_lints, clippy::expect_used)]

#[test]
fn rats_theme_and_iced_headless_render_are_available_to_mneme() {
    let themes = iced_widgets::theme::built_in_iced_themes().expect("built-in Rats themes");
    assert!(!themes.is_empty());
    assert!(themes[0].color("text").is_some());
    let mut surface = iced_widgets::headless::HeadlessSurface::new(520, 140, iced::Color::WHITE)
        .expect("headless surface");
    let capture = surface.render::<()>(
        iced::widget::column![
            iced::widget::text("Mneme workspace").size(28),
            iced::widget::text(format!("Rats themes: {}", themes.len())),
            iced::widget::text("DRAFT · source revision · coverage"),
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
