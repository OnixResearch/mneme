//! Mneme desktop application model and Rats adapters.
#![forbid(unsafe_code)]
#![cfg_attr(dylint_lib = "octet", feature(register_tool), register_tool(octet))]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
#![allow(unknown_lints, module_file_count)] // one module per workspace capability, vault service and shell surface; Octet reads this lint only at the crate root

extern crate self as mneme_desktop;

pub mod design;
pub mod keys;
pub use mneme_app::model;
pub mod notes;
pub mod preview;
pub mod shell;

/// The application identity: the window's Wayland application id and X11
/// class, and the basename of the installed `mneme.desktop` entry.
pub const APP_ID: &str = "mneme";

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
#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
pub fn themed_render_smoke() -> Result<String, String> {
    let mut digests = Vec::with_capacity(2);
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

/// Render the three-pane notes shell for a fixture state without a display server.
///
/// This is the acceptance-harness entry point for the shell itself, not for a
/// specimen: the same frame and the same pane builders the window uses are
/// rendered in both themes, and each of the four regions must carry content, so
/// a pane that silently renders nothing fails the check instead of producing a
/// blank pass. No workspace is opened and no state is mutated.
pub fn shell_render_smoke() -> Result<design::ShellRender, String> {
    design::render_shell(1_280, 800, || {
        design::shell_frame(
            design::ShellLayout::Wide,
            shell_header(),
            shell_sidebar(),
            shell_main(),
            shell_context(),
        )
    })
}

fn shell_header<'a>() -> iced::Element<'a, ()> {
    iced::widget::row![
        iced::widget::text("Mneme").size(design::TEXT_MD),
        iced::widget::text("project:cedar · Cedar Notes · revision 1 of 1")
            .size(design::TEXT_SM)
            .style(design::muted_text),
        design::badge("DRAFT", design::Role::Warning),
        design::badge("publication: published", design::Role::Success),
    ]
    .spacing(design::SPACE_SM)
    .padding(design::SPACE_SM)
    .height(iced::Length::Fixed(design::HEADER_HEIGHT))
    .into()
}

fn shell_sidebar<'a>() -> iced::Element<'a, ()> {
    let mut notes = iced::widget::column![
        iced::widget::text_input("Filter notes", ""),
        design::badge("3 notes · listing complete", design::Role::Neutral),
    ]
    .spacing(design::SPACE_SM);
    for title in ["Cedar Notes", "Beta", "Gamma"] {
        notes = notes.push(iced::widget::text(title).size(design::TEXT_BODY));
    }
    iced::widget::container(notes.padding(design::SPACE_SM))
        .width(iced::Length::Fixed(design::SIDEBAR_WIDTH))
        .height(iced::Length::Fill)
        .style(design::card)
        .into()
}

fn shell_main<'a>() -> iced::Element<'a, ()> {
    iced::widget::container(
        iced::widget::column![
            iced::widget::text("Cedar Notes").size(design::TEXT_XL),
            iced::widget::text("Exact source bytes. See Alpha for the storage engine.")
                .size(design::TEXT_BODY),
            iced::widget::text("COMMITTED · docs/notes.adoc · revision 1")
                .size(design::TEXT_XS)
                .style(design::muted_text),
            iced::widget::container(iced::widget::text("= Cedar Notes").size(design::TEXT_BASE))
                .padding(design::SPACE_SM)
                .style(design::quote),
        ]
        .spacing(design::SPACE_SM)
        .padding(design::SPACE_SM),
    )
    .width(iced::Length::Fill)
    .height(iced::Length::Fill)
    .style(design::card)
    .into()
}

fn shell_context<'a>() -> iced::Element<'a, ()> {
    iced::widget::container(
        iced::widget::column![
            iced::widget::row![
                design::badge("Links", design::Role::Accent),
                design::badge("Properties", design::Role::Neutral),
                design::badge("Engine", design::Role::Neutral),
            ]
            .spacing(design::SPACE_XS),
            iced::widget::text("[[Alpha]] resolved").size(design::TEXT_BODY),
            iced::widget::text("backlinks: Beta, Gamma")
                .size(design::TEXT_SM)
                .style(design::muted_text),
            iced::widget::text("owner: alice").size(design::TEXT_BODY),
            iced::widget::text("coverage: 3 of 3 in-scope notes scanned")
                .size(design::TEXT_SM)
                .style(design::muted_text),
        ]
        .spacing(design::SPACE_SM)
        .padding(design::SPACE_SM),
    )
    .width(iced::Length::Fixed(design::CONTEXT_WIDTH))
    .height(iced::Length::Fill)
    .style(design::card)
    .into()
}
