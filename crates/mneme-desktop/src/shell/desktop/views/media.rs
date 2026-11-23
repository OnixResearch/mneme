//! The Media tab: each medium the open note references, its original, its
//! recognized text in located segments, corrections and alternatives.

use super::*;

/// The open note's media, and voice notes, which make notes of their own and
/// so need no open note.
pub(super) fn section(state: &State) -> iced::Element<'_, Message> {
    if state.controller.is_none() {
        return iced::widget::column![
            super::voice::section(state),
            super::pages::section(state),
            editing::ink::intake(state),
            muted("Open a note to review the media it references."),
        ]
        .spacing(mneme_desktop::design::SPACE_SM)
        .into();
    }
    let mut content = iced::widget::column![
        iced::widget::text("Media")
            .size(mneme_desktop::design::TEXT_MD)
            .font(bold_font()),
        iced::widget::text(
            "Recognized text is machine output until a person corrects it. It is searched as text, never accepted as a claim."
        )
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::muted_text),
    ]
    .spacing(mneme_desktop::design::SPACE_SM);
    if !state.media.message.is_empty() {
        content = content.push(muted(state.media.message.as_str()));
    }
    if let Some((_, error)) = state.media.playback_error.as_ref() {
        content = content.push(
            iced::widget::text(format!("Playback unavailable: {error}"))
                .size(mneme_desktop::design::TEXT_XS),
        );
    }
    if let Some(failure) = state.media.failure.as_ref() {
        content = content.push(
            iced::widget::text(failure.as_str())
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::danger_text),
        );
    }
    // A kept correction stays visible while the tab cannot be read.
    if let (None, Some(edit)) = (state.media.review.as_ref(), state.media.edit.as_ref()) {
        content = content.push(detached_editor(edit));
    }
    content = content.push(super::voice::section(state));
    content = content.push(super::pages::section(state));
    content = content.push(editing::ink::intake(state));
    content = content.push(editing::dictating::section(state));
    if let Some(review) = state.media.review.as_ref() {
        // A detached correction whose original the note no longer embeds.
        if let Some(edit) = state
            .media
            .edit
            .as_ref()
            .filter(|edit| edit.is_detached && review.medium(edit.capture).is_none())
        {
            content = content.push(detached_editor(edit));
        }
        for medium in &review.media {
            content = content.push(medium_card(state, medium));
        }
    }
    content.into()
}

fn muted(text: &str) -> iced::Element<'_, Message> {
    iced::widget::text(text)
        .size(mneme_desktop::design::TEXT_SM)
        .style(mneme_desktop::design::muted_text)
        .into()
}

fn medium_card<'a>(
    state: &'a State,
    medium: &'a mneme_desktop::model::media::Medium,
) -> iced::Element<'a, Message> {
    let mut card = iced::widget::column![header(medium), original(state, medium)]
        .spacing(mneme_desktop::design::SPACE_SM);
    if medium.kind == mneme_notes::linking::media::Medium::Audio {
        card = card.push(super::voice::transcription(state, medium));
    } else {
        card = card.push(super::pages::recognition(state, medium));
    }
    if medium.selected.is_empty() {
        card = card.push(muted("No recognized text yet."));
    }
    for text in &medium.selected {
        card = card.push(text_block(state, medium, text));
    }
    if let Some(edit) = state
        .media
        .edit
        .as_ref()
        .filter(|edit| edit.is_detached && edit.capture == medium.pin)
    {
        card = card.push(detached_editor(edit));
    }
    if !medium.alternatives.is_empty() {
        card = card.push(alternatives(state, medium));
    }
    iced::widget::container(card)
        .padding(mneme_desktop::design::SPACE_SM)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::card)
        .into()
}

fn header(medium: &mneme_desktop::model::media::Medium) -> iced::Element<'_, Message> {
    let kind = match medium.kind {
        mneme_notes::linking::media::Medium::Audio => "Audio",
        mneme_notes::linking::media::Medium::Image => "Image",
        mneme_notes::linking::media::Medium::Pages => "Retained pages",
        mneme_notes::linking::media::Medium::Ink => "Editable ink",
    };
    let extent = match medium.extent {
        Some(mneme_core::MediaExtent::Audio {
            duration_ticks,
            time_base,
            ..
        }) => mneme_desktop::model::audio::seconds(duration_ticks, time_base)
            .map_or_else(String::new, clock),
        Some(mneme_core::MediaExtent::Pages { page_count }) => format!("{page_count} page(s)"),
        Some(mneme_core::MediaExtent::InkPages { page_count }) => {
            format!("{page_count} ink page(s)")
        }
        None => String::new(),
    };
    let original = match &medium.original {
        mneme_desktop::model::media::Original::Retained => "original retained".to_owned(),
        mneme_desktop::model::media::Original::Arriving { received, total } => {
            arriving(*received, *total)
        }
        mneme_desktop::model::media::Original::Unavailable(reason) => reason.clone(),
    };
    iced::widget::column![
        iced::widget::text(kind)
            .size(mneme_desktop::design::TEXT_BODY)
            .font(bold_font()),
        iced::widget::text(format!("{extent} · {original}"))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        iced::widget::text(format!(
            "Original source {}\nrevision {}",
            medium.pin.source().to_hex(),
            medium.pin.revision().to_hex()
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text),
    ]
    .into()
}

fn original<'a>(
    state: &'a State,
    medium: &'a mneme_desktop::model::media::Medium,
) -> iced::Element<'a, Message> {
    match &medium.original {
        mneme_desktop::model::media::Original::Unavailable(reason) => {
            return muted(reason.as_str());
        }
        // Nothing plays until every chunk is here and the whole original
        // checks out.
        mneme_desktop::model::media::Original::Arriving { received, total } => {
            return iced::widget::text(arriving(*received, *total))
                .size(mneme_desktop::design::TEXT_SM)
                .style(mneme_desktop::design::muted_text)
                .into();
        }
        mneme_desktop::model::media::Original::Retained => {}
    }
    match medium.kind {
        mneme_notes::linking::media::Medium::Audio => transport(state, medium),
        mneme_notes::linking::media::Medium::Image | mneme_notes::linking::media::Medium::Pages => {
            super::pages::original(state, medium)
        }
        mneme_notes::linking::media::Medium::Ink => {
            let location = state
                .media
                .focus
                .as_ref()
                .filter(|focus| focus.capture == medium.pin)
                .and_then(|focus| focus.location.clone());
            iced::widget::button("Open exact ink revision / focused strokes")
                .on_press(Message::Ink(editing::ink::Event::Open {
                    capture: medium.pin,
                    location,
                }))
                .style(mneme_desktop::design::secondary_button)
                .into()
        }
    }
}

/// How much of an original arriving from another device is here.
fn arriving(received: u32, total: u32) -> String {
    format!("arriving from another device: {received} of {total} parts")
}

/// Play or stop the focused passage, with the playback position.
fn transport<'a>(
    state: &'a State,
    medium: &'a mneme_desktop::model::media::Medium,
) -> iced::Element<'a, Message> {
    let capture = medium.pin;
    let playing = match state.media.playback {
        mneme_desktop::model::audio::State::Playing {
            interval,
            position_seconds,
        } if interval.capture == capture => Some((interval, position_seconds)),
        mneme_desktop::model::audio::State::Playing { .. }
        | mneme_desktop::model::audio::State::Idle => None,
    };
    let focused = state
        .media
        .focus
        .as_ref()
        .filter(|focus| focus.capture == capture)
        .and_then(|focus| focus.location.as_ref());
    let (label, press, status) = match (playing, focused) {
        (Some((interval, position)), _) => (
            "■ Stop",
            Some(Message::Media(editing::media::Event::Stop)),
            format!(
                "playing {} of {}–{}",
                clock(position),
                clock(interval.start_seconds),
                clock(interval.end_seconds)
            ),
        ),
        (None, Some(location)) => (
            "▶ Play passage",
            Some(Message::Media(editing::media::Event::Play)),
            location_label(Some(location)),
        ),
        (None, None) => (
            "▶ Play passage",
            None,
            "choose a passage to play it".to_owned(),
        ),
    };
    iced::widget::row![
        iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_SM))
            .padding([4, 10])
            .style(mneme_desktop::design::ghost_button)
            .on_press_maybe(press),
        iced::widget::text(status)
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::muted_text),
    ]
    .spacing(mneme_desktop::design::SPACE_SM)
    .align_y(iced::Alignment::Center)
    .into()
}

/// A page region as fractions of the page.
pub(super) fn normalized_region(
    location: &mneme_core::MediaLocation,
) -> Option<(f32, f32, f32, f32)> {
    let mneme_core::MediaLocation::PageRegion {
        frame: used,
        x,
        y,
        width,
        height,
        ..
    } = location
    else {
        return None;
    };
    let (page_width, page_height) = frame_size(*used);
    if page_width <= 0.0 || page_height <= 0.0 {
        return None;
    }
    #[allow(unknown_lints, lossy_cast)] // display geometry only
    let region = (
        (x / page_width) as f32,
        (y / page_height) as f32,
        (width / page_width) as f32,
        (height / page_height) as f32,
    );
    Some(region)
}

/// A frame's width and height in its own units; the unit square when
/// normalized.
fn frame_size(frame: mneme_core::CoordinateFrame) -> (f64, f64) {
    match frame {
        mneme_core::CoordinateFrame::Normalized => (1.0, 1.0),
        mneme_core::CoordinateFrame::Pixels { width, height } => {
            (f64::from(width), f64::from(height))
        }
        mneme_core::CoordinateFrame::PagePoints { width, height } => (width, height),
    }
}

/// The outline of a focused page region over its original.
pub(super) struct Highlight {
    pub(super) region: Option<(f32, f32, f32, f32)>,
    /// Regions a recognizer detected on this page but could not read.
    pub(super) unread: Vec<(f32, f32, f32, f32)>,
}

impl iced::widget::canvas::Program<Message> for Highlight {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &iced::Renderer,
        theme: &iced::Theme,
        bounds: iced::Rectangle,
        _: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        let mut frame = iced::widget::canvas::Frame::new(renderer, bounds.size());
        // A clear rectangle over the page repaints all of it when the focus
        // moves, so no edge of the previous outline is left behind.
        frame.fill_rectangle(iced::Point::ORIGIN, bounds.size(), iced::Color::TRANSPARENT);
        let warning = theme.palette().danger;
        for (x, y, width, height) in &self.unread {
            let top_left = iced::Point::new(x * bounds.width, y * bounds.height);
            let size = iced::Size::new(width * bounds.width, height * bounds.height);
            frame.stroke(
                &iced::widget::canvas::Path::rectangle(top_left, size),
                iced::widget::canvas::Stroke {
                    style: iced::widget::canvas::Style::Solid(warning),
                    width: 2.0,
                    line_cap: iced::widget::canvas::LineCap::Butt,
                    line_join: iced::widget::canvas::LineJoin::Miter,
                    line_dash: iced::widget::canvas::LineDash {
                        segments: &[6.0, 4.0],
                        offset: 0,
                    },
                },
            );
        }
        if let Some((x, y, width, height)) = self.region {
            let accent = theme.palette().primary;
            let top_left = iced::Point::new(x * bounds.width, y * bounds.height);
            let size = iced::Size::new(width * bounds.width, height * bounds.height);
            frame.fill_rectangle(top_left, size, iced::Color { a: 0.2, ..accent });
            frame.stroke(
                &iced::widget::canvas::Path::rectangle(top_left, size),
                iced::widget::canvas::Stroke {
                    style: iced::widget::canvas::Style::Solid(accent),
                    width: 2.0,
                    line_cap: iced::widget::canvas::LineCap::Butt,
                    line_join: iced::widget::canvas::LineJoin::Miter,
                    line_dash: iced::widget::canvas::LineDash {
                        segments: &[],
                        offset: 0,
                    },
                },
            );
        }
        vec![frame.into_geometry()]
    }
}

/// One recognized text: its labels and its segments.
fn text_block<'a>(
    state: &'a State,
    medium: &'a mneme_desktop::model::media::Medium,
    text: &'a mneme_desktop::model::media::Text,
) -> iced::Element<'a, Message> {
    let mut block = iced::widget::column![labels(text)].spacing(mneme_desktop::design::SPACE_XS);
    let is_ink = medium.kind == mneme_notes::linking::media::Medium::Ink;
    if is_ink && let Some(page) = &text.page {
        for line in mneme_desktop::model::media::ink_page_report(page) {
            block = block.push(iced::widget::text(line).size(mneme_desktop::design::TEXT_XS));
        }
    }
    block = block.push(muted(&text.provenance));
    for telemetry in &text.telemetry {
        block = block.push(muted(telemetry));
    }
    match &text.content {
        Err(reason) => return block.push(muted(reason.as_str())).into(),
        Ok(content) if content.is_empty() => {
            block = block.push(muted(if is_ink {
                mneme_desktop::model::media::NO_READABLE_INK
            } else {
                "No readable text in this result; this is not evidence that the page is blank."
            }));
        }
        Ok(content) if text.segments.is_empty() => {
            block = block.push(
                iced::widget::text(content.as_str())
                    .size(mneme_desktop::design::TEXT_SM)
                    .style(mneme_desktop::design::muted_text),
            );
        }
        Ok(_) => {}
    }
    for (position, segment) in text.segments.iter().enumerate() {
        block = block.push(segment_row(state, (medium, text), position, segment));
    }
    if let Some(output) = &text.machine_output {
        block = block.push(machine_output(state, text.pin, output));
    }
    block.into()
}

/// The recognizer's output a correction replaced, behind a toggle.
fn machine_output<'a>(
    state: &'a State,
    text: mneme_core::SourcePin,
    output: &'a Result<String, String>,
) -> iced::Element<'a, Message> {
    let is_shown = state.media.machine_shown == Some(text);
    let toggle = iced::widget::button(
        iced::widget::text(if is_shown {
            "Hide machine output"
        } else {
            "Show machine output"
        })
        .size(mneme_desktop::design::TEXT_XS),
    )
    .padding([2, 6])
    .style(mneme_desktop::design::ghost_button)
    .on_press(Message::Media(editing::media::Event::ShowMachineOutput(
        (!is_shown).then_some(text),
    )));
    if !is_shown {
        return toggle.into();
    }
    let body = match output {
        Ok(content) => content.as_str(),
        Err(reason) => reason.as_str(),
    };
    iced::widget::column![
        toggle,
        iced::widget::text("machine output, before the correction")
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
        iced::widget::text(body)
            .size(mneme_desktop::design::TEXT_SM)
            .style(mneme_desktop::design::muted_text),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .into()
}

/// Hex digits of a `sha256:` digest a label shows; the rest is elided.
const SHOWN_DIGEST_DIGITS: usize = 12;

/// A recognizer's description with each `sha256:` digest cut to its first
/// digits: a whole digest is one unbreakable word wider than the panel. The
/// record keeps the full identity.
fn short_digests(model: &str) -> String {
    model
        .split(' ')
        .map(|word| {
            word.strip_prefix("sha256:")
                .filter(|digest| digest.len() > SHOWN_DIGEST_DIGITS)
                .and_then(|digest| digest.get(..SHOWN_DIGEST_DIGITS))
                .map_or_else(|| word.to_owned(), |shown| format!("sha256:{shown}…"))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn labels(text: &mneme_desktop::model::media::Text) -> iced::Element<'_, Message> {
    let mut parts = vec![if text.is_corrected {
        "corrected by a person".to_owned()
    } else {
        format!("machine recognition · {}", short_digests(&text.model))
    }];
    if text.is_alignment_invalidated {
        parts.push("alignment invalidated: passages have no location".to_owned());
    }
    let (completed, total) = text.coverage;
    if completed < total {
        let basis = if text.page.is_some() {
            "detected blocks read"
        } else {
            "units recognized"
        };
        parts.push(format!("partial: {completed} of {total} {basis}"));
    }
    iced::widget::text(parts.join(" · "))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text)
        .into()
}

/// A correction whose passage changed under it: the typed text stays to be
/// copied, but cannot be saved.
fn detached_editor(edit: &editing::media::Edit) -> iced::Element<'_, Message> {
    iced::widget::column![
        iced::widget::text(
            "The passage changed since this correction began. Copy what you typed, then open the passage again."
        )
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text),
        iced::widget::text_input("Corrected text", &edit.buffer)
            .id(editing::media::SEGMENT_EDITOR)
            .on_input(|buffer| Message::Media(editing::media::Event::EditChanged(buffer)))
            .size(mneme_desktop::design::TEXT_SM),
        iced::widget::button(iced::widget::text("Cancel").size(mneme_desktop::design::TEXT_XS))
            .padding([3, 7])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::Media(editing::media::Event::CancelEdit)),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .into()
}

fn segment_row<'a>(
    state: &'a State,
    (medium, text): (
        &'a mneme_desktop::model::media::Medium,
        &'a mneme_desktop::model::media::Text,
    ),
    position: usize,
    segment: &'a mneme_desktop::model::media::Segment,
) -> iced::Element<'a, Message> {
    let capture = medium.pin;
    let editing = state.media.edit.as_ref().filter(|edit| {
        !edit.is_detached
            && edit.capture == capture
            && edit.text == text.pin
            && edit.segment == position
    });
    if let Some(edit) = editing {
        return editor(edit, &segment.text);
    }
    let is_focused = state.media.focus.as_ref().is_some_and(|focus| {
        focus.capture == capture && focus.segment == Some((text.pin, position))
    });
    iced::widget::row![
        iced::widget::button(iced::widget::column![
            iced::widget::text(format!(
                "{} · {}",
                location_label(segment.location.as_ref()),
                reading_label(segment.block.as_ref())
            ))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text),
            iced::widget::text(segment.text.as_str()).size(mneme_desktop::design::TEXT_SM),
        ])
        .width(iced::Length::Fill)
        .padding([3, 7])
        .style(mneme_desktop::design::selectable(if is_focused {
            mneme_desktop::design::Selected::Yes
        } else {
            mneme_desktop::design::Selected::No
        }))
        .on_press(Message::Media(editing::media::Event::Focus {
            capture,
            text: text.pin,
            segment: position,
        })),
        iced::widget::button(iced::widget::text("Edit").size(mneme_desktop::design::TEXT_XS))
            .padding([3, 7])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::Media(editing::media::Event::Edit {
                capture,
                text: text.pin,
                segment: position,
            })),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .align_y(iced::Alignment::Center)
    .into()
}

/// Reading classifications remain visible after human text corrections.
fn reading_label(block: Option<&mneme_core::RecognitionBlock>) -> String {
    let Some(block) = block else {
        return "reading class not supplied".to_owned();
    };
    let reading = match block.reading() {
        mneme_core::RecognitionReading::Literal => "Literal transcription",
        mneme_core::RecognitionReading::Structure => "Recovered structure",
        mneme_core::RecognitionReading::Interpretation => "Semantic interpretation (not verified)",
    };
    let order = block
        .order()
        .map_or_else(String::new, |order| format!(" · order {order}"));
    format!(
        "{reading} · {} · block {}{order}",
        block.label(),
        block.identity()
    )
}

/// A correction being written; when the passage now reads otherwise than
/// when the correction began, its newer wording is shown above.
fn editor<'a>(edit: &'a editing::media::Edit, current: &str) -> iced::Element<'a, Message> {
    let mut column = iced::widget::column![].spacing(mneme_desktop::design::SPACE_XS);
    if current != edit.started_from {
        column = column.push(
            iced::widget::text(format!("This passage now reads: {current}"))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::danger_text),
        );
    }
    column
        .push(
            iced::widget::column![
                iced::widget::text_input("Corrected text", &edit.buffer)
                    .id(editing::media::SEGMENT_EDITOR)
                    .on_input(|buffer| Message::Media(editing::media::Event::EditChanged(buffer)))
                    .on_submit(Message::Media(editing::media::Event::SaveEdit))
                    .size(mneme_desktop::design::TEXT_SM),
                iced::widget::row![
                    iced::widget::button(
                        iced::widget::text("Save correction").size(mneme_desktop::design::TEXT_XS)
                    )
                    .padding([3, 8])
                    .on_press(Message::Media(editing::media::Event::SaveEdit)),
                    iced::widget::button(
                        iced::widget::text("Cancel").size(mneme_desktop::design::TEXT_XS)
                    )
                    .padding([3, 8])
                    .style(mneme_desktop::design::ghost_button)
                    .on_press(Message::Media(editing::media::Event::CancelEdit)),
                ]
                .spacing(mneme_desktop::design::SPACE_XS),
            ]
            .spacing(mneme_desktop::design::SPACE_XS),
        )
        .into()
}

/// Other recognitions of the same parts: compared on request and chosen only
/// deliberately.
fn alternatives<'a>(
    state: &'a State,
    medium: &'a mneme_desktop::model::media::Medium,
) -> iced::Element<'a, Message> {
    let capture = medium.pin;
    let mut list = iced::widget::column![
        iced::widget::text(format!(
            "{} other recognition(s), kept in history and not searched",
            medium.alternatives.len()
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text)
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    for alternative in &medium.alternatives {
        let is_compared = state.media.compare == Some((capture, alternative.pin));
        let label = if alternative.is_corrected {
            "an earlier correction".to_owned()
        } else {
            format!(
                "machine recognition · {}",
                short_digests(&alternative.model)
            )
        };
        list = list.push(
            iced::widget::row![
                iced::widget::text(label)
                    .size(mneme_desktop::design::TEXT_XS)
                    .width(iced::Length::Fill),
                iced::widget::button(
                    iced::widget::text(if is_compared { "Close" } else { "Compare" })
                        .size(mneme_desktop::design::TEXT_XS)
                )
                .padding([3, 7])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::Media(editing::media::Event::Compare(
                    (!is_compared).then_some((capture, alternative.pin))
                ))),
            ]
            .spacing(mneme_desktop::design::SPACE_XS),
        );
        if is_compared {
            list = list.push(comparison(medium, alternative));
        }
    }
    list.into()
}

/// The selected text's lines against an alternative's, with the choice.
fn comparison<'a>(
    medium: &'a mneme_desktop::model::media::Medium,
    alternative: &'a mneme_desktop::model::media::Text,
) -> iced::Element<'a, Message> {
    let mut details = iced::widget::column![labels(alternative), muted(&alternative.provenance)]
        .spacing(mneme_desktop::design::SPACE_XS);
    for telemetry in &alternative.telemetry {
        details = details.push(muted(telemetry));
    }
    for segment in &alternative.segments {
        details = details.push(
            iced::widget::text(format!(
                "{} · {}",
                location_label(segment.location.as_ref()),
                reading_label(segment.block.as_ref())
            ))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::muted_text),
        );
    }
    let selected: String = medium
        .selected
        .iter()
        .filter_map(|text| text.content.as_deref().ok())
        .collect::<Vec<_>>()
        .join("\n");
    let mut lines = iced::widget::column![].spacing(2);
    match (
        alternative.content.as_deref(),
        mneme_notes::listing::revisions::compare(
            &selected,
            alternative.content.as_deref().unwrap_or_default(),
        ),
    ) {
        (Ok(_), Ok(changes)) => {
            for change in changes {
                let (marker, style): (&str, fn(&iced::Theme) -> iced::widget::text::Style) =
                    match change.kind {
                        mneme_notes::listing::revisions::Kind::Unchanged => {
                            ("  ", mneme_desktop::design::muted_text)
                        }
                        mneme_notes::listing::revisions::Kind::Removed => {
                            ("− ", mneme_desktop::design::faint_text)
                        }
                        mneme_notes::listing::revisions::Kind::Added => {
                            ("+ ", mneme_desktop::design::muted_text)
                        }
                    };
                lines = lines.push(
                    iced::widget::text(format!("{marker}{}", change.text))
                        .size(mneme_desktop::design::TEXT_XS)
                        .style(style),
                );
            }
        }
        (Err(reason), _) => lines = lines.push(muted(reason)),
        (Ok(_), Err(error)) => lines = lines.push(muted(error.message())),
    }
    iced::widget::column![
        details,
        lines,
        iced::widget::button(
            iced::widget::text("Use this recognition").size(mneme_desktop::design::TEXT_XS)
        )
        .padding([3, 8])
        .on_press(Message::Media(editing::media::Event::Choose {
            capture: medium.pin,
            alternative: alternative.pin,
        })),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .into()
}

/// Where a passage lies in its original, for its label.
pub(in crate::shell::desktop) fn location_label(
    location: Option<&mneme_core::MediaLocation>,
) -> String {
    match location {
        Some(mneme_core::MediaLocation::Audio {
            start_tick,
            end_tick,
            time_base,
            ..
        }) => match (
            mneme_desktop::model::audio::seconds(*start_tick, *time_base),
            mneme_desktop::model::audio::seconds(*end_tick, *time_base),
        ) {
            (Some(start), Some(end)) => format!("{}–{}", clock(start), clock(end)),
            (None, _) | (_, None) => "audio, time unknown".to_owned(),
        },
        Some(mneme_core::MediaLocation::PageRegion { page, .. }) => {
            format!("page {}", page.saturating_add(1))
        }
        Some(mneme_core::MediaLocation::InkStrokes { page, .. }) => {
            format!("ink, page {}", page.saturating_add(1))
        }
        None => "not aligned to the original".to_owned(),
    }
}

/// Seconds as minutes and seconds.
pub(super) fn clock(seconds: f64) -> String {
    #[allow(unknown_lints, lossy_cast)] // a displayed clock
    let whole = seconds.max(0.0).floor() as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
}
