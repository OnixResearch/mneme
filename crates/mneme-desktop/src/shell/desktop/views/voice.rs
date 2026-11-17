//! Voice-note controls: an audio original's transcription in its Media card,
//! and recording, importing and recovering audio as notes.

use super::*;

/// Where an audio original's transcription stands, with what can be done.
pub(super) fn transcription<'a>(
    state: &'a State,
    medium: &mneme_desktop::model::media::Medium,
) -> iced::Element<'a, Message> {
    let capture = medium.pin;
    let has_text = !medium.selected.is_empty();
    let (status, action) = match &state.voice.recognizer {
        editing::voice::Recognizer::NotConfigured if has_text => (
            "Transcribed. Configure a recognizer in recognizer.json to transcribe it again."
                .to_owned(),
            None,
        ),
        editing::voice::Recognizer::NotConfigured => (
            "Not transcribed. Configure a recognizer in recognizer.json to transcribe it."
                .to_owned(),
            None,
        ),
        editing::voice::Recognizer::Unusable(reason) => {
            (format!("The recognizer cannot run: {reason}"), None)
        }
        editing::voice::Recognizer::Configured { .. } => configured(state, capture, has_text),
    };
    let mut line = iced::widget::row![
        iced::widget::text(status)
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text)
            .width(iced::Length::Fill)
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .align_y(iced::Alignment::Center);
    if let Some((label, event)) = action {
        line = line.push(
            iced::widget::button(iced::widget::text(label).size(mneme_desktop::design::TEXT_XS))
                .padding([3, 7])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::Voice(event)),
        );
    }
    line.into()
}

/// The status and action of a configured recognizer's job.
fn configured(
    state: &State,
    capture: mneme_core::SourcePin,
    has_text: bool,
) -> (String, Option<(&'static str, editing::voice::Event)>) {
    let transcribe = Some(("Transcribe", editing::voice::Event::Transcribe(capture)));
    match state.voice.transcriptions.get(&capture) {
        None => ("Reading the transcription status…".to_owned(), None),
        // A job is named by its recognizer, so text from before the
        // recognizer changed belongs to no current job.
        Some(editing::voice::Transcription::NotQueued) if has_text => (
            "Transcribed with an earlier recognizer.".to_owned(),
            Some((
                "Transcribe again",
                editing::voice::Event::Transcribe(capture),
            )),
        ),
        Some(editing::voice::Transcription::NotQueued) => {
            ("Not transcribed.".to_owned(), transcribe)
        }
        Some(editing::voice::Transcription::Running { published, total }) => (
            if *total == 0 {
                "Transcribing…".to_owned()
            } else {
                format!("Transcribing: {published} of {total} parts")
            },
            Some(("Stop", editing::voice::Event::Cancel)),
        ),
        Some(editing::voice::Transcription::Unavailable(reason)) => (
            format!("Transcription failed: {reason}"),
            Some(("Retry", editing::voice::Event::Transcribe(capture))),
        ),
        Some(editing::voice::Transcription::Settled(summary)) => settled(summary, capture),
    }
}

fn settled(
    summary: &editing::voice::Summary,
    capture: mneme_core::SourcePin,
) -> (String, Option<(&'static str, editing::voice::Event)>) {
    let detail = summary
        .detail
        .as_ref()
        .map_or_else(String::new, |detail| format!("; {detail}"));
    let retry = Some(("Continue", editing::voice::Event::Transcribe(capture)));
    match summary.state {
        mneme_consolidation::recognition::JobState::Complete if summary.runs == 0 => {
            ("No speech was recognized.".to_owned(), None)
        }
        mneme_consolidation::recognition::JobState::Complete => (
            format!(
                "Transcribed: speech in {} of {} part(s), in {:.1} s.",
                summary.runs,
                summary.total,
                seconds(summary.elapsed_ms)
            ),
            None,
        ),
        mneme_consolidation::recognition::JobState::Queued => (
            format!(
                "Queued: {} of {} parts transcribed.",
                summary.published, summary.total
            ),
            retry,
        ),
        mneme_consolidation::recognition::JobState::Partial => (
            format!(
                "Partly transcribed: {} of {} parts{detail}.",
                summary.published, summary.total
            ),
            retry,
        ),
        mneme_consolidation::recognition::JobState::Failed => {
            (format!("Not transcribed{detail}."), retry)
        }
        mneme_consolidation::recognition::JobState::Cancelled => (
            format!(
                "Stopped: {} of {} parts transcribed.",
                summary.published, summary.total
            ),
            retry,
        ),
    }
}

const fn seconds(milliseconds: u64) -> f64 {
    #[allow(unknown_lints, lossy_cast)] // a duration shown to the reader
    let seconds = milliseconds as f64 / 1000.0;
    seconds
}

/// Recording, importing and recovering audio as notes.
pub(super) fn section(state: &State) -> iced::Element<'_, Message> {
    let record: iced::Element<'_, Message> = match state.voice.recording.as_ref() {
        Some(recording) => iced::widget::button(
            iced::widget::text(format!(
                "■ Stop recording · {}",
                super::media::clock(recording.seconds())
            ))
            .size(mneme_desktop::design::TEXT_SM),
        )
        .padding([4, 9])
        .style(mneme_desktop::design::secondary_button)
        .on_press(Message::Voice(editing::voice::Event::StopRecording))
        .into(),
        None if state.voice.finishing.is_some() => iced::widget::button(
            iced::widget::text("Finishing the recording…").size(mneme_desktop::design::TEXT_SM),
        )
        .padding([4, 9])
        .style(mneme_desktop::design::secondary_button)
        .into(),
        None => iced::widget::button(
            iced::widget::text("● Record voice note").size(mneme_desktop::design::TEXT_SM),
        )
        .padding([4, 9])
        .style(mneme_desktop::design::secondary_button)
        .on_press(Message::Voice(editing::voice::Event::StartRecording))
        .into(),
    };
    let import = iced::widget::row![
        iced::widget::text_input(
            "Audio file path (WAV, FLAC, MP3, Ogg)",
            &state.voice.import_path
        )
        .on_input(|path| Message::Voice(editing::voice::Event::ImportPathChanged(path)))
        .on_submit(Message::Voice(editing::voice::Event::Import))
        .size(mneme_desktop::design::TEXT_SM),
        iced::widget::button(
            iced::widget::text("Import audio").size(mneme_desktop::design::TEXT_SM)
        )
        .padding([4, 9])
        .style(mneme_desktop::design::ghost_button)
        .on_press(Message::Voice(editing::voice::Event::Import)),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .align_y(iced::Alignment::Center);
    let mut content = iced::widget::column![
        iced::widget::text("New voice note")
            .size(mneme_desktop::design::TEXT_SM)
            .font(bold_font()),
        record,
        import,
    ]
    .spacing(mneme_desktop::design::SPACE_XS);
    for path in &state.voice.interrupted {
        let is_pending = state.voice.pending_discard.as_ref() == Some(path);
        content = content.push(interrupted(path, is_pending));
    }
    if !state.voice.message.is_empty() {
        content = content.push(
            iced::widget::text(state.voice.message.as_str())
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::muted_text),
        );
    }
    iced::widget::container(content)
        .padding(mneme_desktop::design::SPACE_SM)
        .width(iced::Length::Fill)
        .style(mneme_desktop::design::card)
        .into()
}

/// A recording the program stopped during, with recover and discard; a
/// discard is confirmed before the recording is deleted.
fn interrupted(path: &std::path::Path, is_pending: bool) -> iced::Element<'_, Message> {
    let name = path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    if is_pending {
        return iced::widget::row![
            iced::widget::text(format!("Delete {name} for good? It cannot be recovered."))
                .size(mneme_desktop::design::TEXT_XS)
                .style(mneme_desktop::design::danger_text)
                .width(iced::Length::Fill),
            iced::widget::button(iced::widget::text("Delete").size(mneme_desktop::design::TEXT_XS))
                .padding([3, 7])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::Voice(editing::voice::Event::ConfirmDiscard(
                    path.to_path_buf()
                ))),
            iced::widget::button(iced::widget::text("Keep").size(mneme_desktop::design::TEXT_XS))
                .padding([3, 7])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::Voice(editing::voice::Event::KeepRecording)),
        ]
        .spacing(mneme_desktop::design::SPACE_XS)
        .align_y(iced::Alignment::Center)
        .into();
    }
    iced::widget::row![
        iced::widget::text(format!("A recording was interrupted: {name}"))
            .size(mneme_desktop::design::TEXT_XS)
            .width(iced::Length::Fill),
        iced::widget::button(iced::widget::text("Recover").size(mneme_desktop::design::TEXT_XS))
            .padding([3, 7])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::Voice(editing::voice::Event::Recover(
                path.to_path_buf()
            ))),
        iced::widget::button(iced::widget::text("Discard").size(mneme_desktop::design::TEXT_XS))
            .padding([3, 7])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::Voice(editing::voice::Event::Discard(
                path.to_path_buf()
            ))),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .align_y(iced::Alignment::Center)
    .into()
}
