//! Handwriting controls and bounded original-page display, without inference in views.

use super::*;

fn caption(text: impl Into<String>) -> iced::Element<'static, Message> {
    iced::widget::text(text.into())
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::muted_text)
        .into()
}

fn action(label: &'static str, event: editing::pages::Event) -> iced::Element<'static, Message> {
    iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_SM))
        .padding([4, 9])
        .style(mneme_desktop::design::ghost_button)
        .on_press(Message::Pages(event))
        .into()
}

pub(super) fn section(state: &State) -> iced::Element<'_, Message> {
    let mut content = iced::widget::column![
        iced::widget::text("Handwriting: photo, scan or PDF").size(mneme_desktop::design::TEXT_SM).font(bold_font()),
        iced::widget::row![
            iced::widget::text_input("PNG, JPEG or PDF path", &state.pages.import_path)
                .on_input(|path| Message::Pages(editing::pages::Event::ImportPath(path)))
                .on_submit(Message::Pages(editing::pages::Event::Import))
                .size(mneme_desktop::design::TEXT_SM),
            action("Import pages", editing::pages::Event::Import),
        ].spacing(mneme_desktop::design::SPACE_XS),
        action("Paste image or copied files as pages", editing::pages::Event::Paste),
        caption("Exact originals are saved before recognition. PNG/JPEG: 8 MiB, 8192 per dimension, 16,777,216 pixels. PDF: 256 MiB, 32 pages. Oversized input is refused, never silently downsampled."),
    ].spacing(mneme_desktop::design::SPACE_XS);
    if let Some(reason) = &state.pages.configuration_error {
        content = content.push(caption(format!(
            "Handwriting configuration unavailable: {reason}"
        )));
    } else if state.pages.settings.is_none() {
        content = content.push(caption(
            "No handwriting.json configured. Import and inspect originals without a recognizer.",
        ));
    }
    if let Some(reason) = &state.pages.renderer_error {
        content = content.push(caption(format!(
            "PDF renderer unavailable: {reason}. PNG/JPEG are independent of it."
        )));
    } else if state.pages.renderer.is_none() {
        content = content.push(caption(
            "Configure pinned Poppler in page-renderer.json for PDF admission and page renders.",
        ));
    }
    if !state.pages.message.is_empty() {
        content = content.push(caption(state.pages.message.clone()));
    }
    if let Some(capture) = editing::pages::running_capture(state) {
        content = content
            .push(caption(format!(
                "Handwriting job in progress for original {} / {}",
                capture.source().to_hex(),
                capture.revision().to_hex()
            )))
            .push(action("Cancel recognition", editing::pages::Event::Cancel));
    }
    iced::widget::container(content)
        .padding(mneme_desktop::design::SPACE_SM)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::card)
        .into()
}

pub(super) fn recognition<'a>(
    state: &'a State,
    medium: &mneme_desktop::model::media::Medium,
) -> iced::Element<'a, Message> {
    let capture = medium.pin;
    let is_running = editing::pages::running_capture(state) == Some(capture);
    let has_attempt = !medium.selected.is_empty()
        || matches!(state.pages.statuses.get(&capture), Some(Ok(Some(_))));
    let mut content = iced::widget::column![].spacing(mneme_desktop::design::SPACE_XS);
    if is_running {
        content = content.push(action("Cancel recognition", editing::pages::Event::Cancel));
    } else if state.pages.settings.is_some()
        && matches!(
            medium.original,
            mneme_desktop::model::media::Original::Retained
        )
    {
        content = content.push(action(
            if has_attempt {
                "Retry / continue unfinished pages"
            } else {
                "Recognize handwriting"
            },
            editing::pages::Event::Recognize {
                capture,
                reprocess: false,
            },
        ));
        if has_attempt {
            content = content.push(action(
                "Reprocess as a new result",
                editing::pages::Event::Recognize {
                    capture,
                    reprocess: true,
                },
            ));
        }
    }
    match state.pages.statuses.get(&capture) {
        Some(Ok(Some(summary))) => {
            content = content.push(caption(format!(
                "{:?}: {} of {} pages published",
                summary.state, summary.published, summary.total
            )));
            for page in &summary.pages {
                content = content.push(caption(page.clone()));
            }
        }
        Some(Err(reason)) => content = content.push(caption(format!("Job unavailable: {reason}"))),
        Some(Ok(None)) | None => {}
    }
    content.push(caption("Published pages may still miss regions. Literal transcription, recovered structure and semantic interpretation are separate readings, never verified assertions. Inspect formulas, tables, diagrams and strikeouts in the original.")).into()
}

pub(super) fn original<'a>(
    state: &'a State,
    medium: &mneme_desktop::model::media::Medium,
) -> iced::Element<'a, Message> {
    let capture = medium.pin;
    let Some(shown) = state
        .pages
        .preview
        .as_ref()
        .filter(|shown| shown.capture == capture)
    else {
        return action(
            "View original page",
            editing::pages::Event::View { capture, page: 0 },
        );
    };
    let page_count = match medium.extent {
        Some(mneme_core::MediaExtent::Pages { page_count }) => page_count,
        _ => 1,
    };
    let content = iced::widget::column![page_controls(shown, capture, page_count)]
        .spacing(mneme_desktop::design::SPACE_XS);
    let content = page_body(state, medium, shown, capture, content);
    export_controls(state, capture, content)
}

/// Page position with the moves the retained extent actually allows.
fn page_controls(
    shown: &editing::pages::preview::Shown,
    capture: mneme_core::SourcePin,
    page_count: u32,
) -> iced::Element<'static, Message> {
    let mut controls = iced::widget::row![caption(format!(
        "Page {} of {page_count}",
        shown.page.saturating_add(1)
    ))]
    .spacing(mneme_desktop::design::SPACE_XS);
    if shown.page > 0 {
        controls = controls.push(action(
            "Previous page",
            editing::pages::Event::View {
                capture,
                page: shown.page.saturating_sub(1),
            },
        ));
    }
    if shown.page.saturating_add(1) < page_count {
        controls = controls.push(action(
            "Next page",
            editing::pages::Event::View {
                capture,
                page: shown.page.saturating_add(1),
            },
        ));
    }
    controls.into()
}

/// The page's rendered pixels with the focused region and unread regions
/// outlined, or the state that explains why they are absent.
fn page_body<'a>(
    state: &'a State,
    medium: &mneme_desktop::model::media::Medium,
    shown: &editing::pages::preview::Shown,
    capture: mneme_core::SourcePin,
    mut content: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    match &shown.pixels {
        Ok(Some(ready)) => {
            let width = 300.0;
            #[allow(unknown_lints, lossy_cast)] // bounded display geometry, not source coordinates
            let height = width * ready.height as f32 / ready.width.max(1) as f32;
            let region = state.media.focus.as_ref().filter(|focus| focus.capture == capture)
                .and_then(|focus| focus.location.as_ref())
                .filter(|location| matches!(location, mneme_core::MediaLocation::PageRegion { page, .. } if *page == shown.page))
                .and_then(super::media::normalized_region);
            // The selected readings' reports for this page: their unread
            // regions are outlined, dashed, and each is named below.
            let reports: Vec<&mneme_core::RecognitionPage> = medium
                .selected
                .iter()
                .filter_map(|text| text.page.as_ref())
                .filter(|report| report.index() == shown.page)
                .collect();
            let unread = reports
                .iter()
                .flat_map(|report| report.missing())
                .filter_map(|missing| {
                    super::media::normalized_region(&missing.location(shown.page))
                })
                .collect();
            content = content.push(caption(if ready.is_rendered {
                "Noncanonical PDF page render (MediaBox); normalized highlights map to the retained original PDF. Export original for exact bytes."
            } else {
                "Retained original image; disposable decoded pixels, with the focused original region outlined."
            }));
            content = content.push(iced::widget::stack![
                iced::widget::image(ready.handle.clone())
                    .width(width)
                    .height(height),
                iced::widget::canvas(super::media::Highlight { region, unread })
                    .width(width)
                    .height(height),
            ]);
            for line in reports
                .iter()
                .flat_map(|report| mneme_desktop::model::media::page_report(report))
            {
                content = content.push(caption(line));
            }
        }
        Ok(None) => content = content.push(caption("Loading this exact original page…")),
        Err(reason) => {
            content = content
                .push(caption(format!("Page preview unavailable: {reason}")))
                .push(action(
                    "Retry page preview",
                    editing::pages::Event::View {
                        capture,
                        page: shown.page,
                    },
                ));
        }
    }
    content
}

/// The export path and its explicit, never-overwriting action.
fn export_controls<'a>(
    state: &'a State,
    capture: mneme_core::SourcePin,
    mut content: iced::widget::Column<'a, Message>,
) -> iced::Element<'a, Message> {
    content = content
        .push(
            iced::widget::text_input(
                "New file path for exact original export",
                &state.pages.export_path,
            )
            .on_input(|path| Message::Pages(editing::pages::Event::ExportPath(path)))
            .size(mneme_desktop::design::TEXT_SM),
        )
        .push(action(
            "Export exact original (never overwrite)",
            editing::pages::Event::Export(capture),
        ));
    content.into()
}

pub(super) fn embed<'a>(state: &State, target: &str, label: &'a str) -> iced::Element<'a, Message> {
    let reference = mneme_notes::linking::media::parse_target(target);
    let message = reference
        .zip(state.controller.as_ref())
        .map(|(reference, controller)| {
            Message::Media(editing::media::Event::Open(editing::media::Target {
                document: controller.state().document,
                capture: mneme_core::SourcePin::new(reference.source, reference.revision),
                location: None,
            }))
        });
    iced::widget::button(iced::widget::column![
        iced::widget::text(label).size(mneme_desktop::design::TEXT_BODY),
        caption("Retained pages · open original and recognized text in Media"),
    ])
    .padding(mneme_desktop::design::SPACE_SM)
    .on_press_maybe(message)
    .into()
}
