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
    let show_diarization = medium.original == mneme_desktop::model::media::Original::Retained
        && (has_text || state.voice.diarizations.contains_key(&capture));
    if !show_diarization {
        return line.into();
    }
    iced::widget::column![line, diarization_panel(state, medium)]
        .spacing(mneme_desktop::design::SPACE_XS)
        .into()
}

/// Opt-in local speaker diarization controls, Entity bindings, speaker-attributed
/// turns with playback jump, and extracted meeting-memory proposals.
fn diarization_panel<'a>(
    state: &'a State,
    medium: &mneme_desktop::model::media::Medium,
) -> iced::Element<'a, Message> {
    let capture = medium.pin;
    let mut section = iced::widget::column![].spacing(mneme_desktop::design::SPACE_XS);
    match state.voice.diarizations.get(&capture) {
        None => {
            section = section.push(
                iced::widget::row![
                    iced::widget::text("Speakers not diarized yet (opt-in local analysis).")
                        .size(mneme_desktop::design::TEXT_XS)
                        .style(mneme_desktop::design::faint_text)
                        .width(iced::Length::Fill),
                    iced::widget::button(
                        iced::widget::text("Diarize speakers").size(mneme_desktop::design::TEXT_XS)
                    )
                    .padding([3, 7])
                    .style(mneme_desktop::design::ghost_button)
                    .on_press(Message::Voice(
                        editing::voice::Event::RunDiarization(capture)
                    )),
                ]
                .spacing(mneme_desktop::design::SPACE_XS)
                .align_y(iced::Alignment::Center),
            );
        }
        Some(editing::voice::DiarizationView::Running) => {
            section = section.push(
                iced::widget::text("Running local speaker diarization…")
                    .size(mneme_desktop::design::TEXT_XS)
                    .style(mneme_desktop::design::muted_text),
            );
        }
        Some(editing::voice::DiarizationView::Unavailable(reason)) => {
            section = section.push(
                iced::widget::row![
                    iced::widget::text(format!("Speaker diarization unavailable: {reason}"))
                        .size(mneme_desktop::design::TEXT_XS)
                        .style(mneme_desktop::design::danger_text)
                        .width(iced::Length::Fill),
                    iced::widget::button(
                        iced::widget::text("Retry diarization")
                            .size(mneme_desktop::design::TEXT_XS)
                    )
                    .padding([3, 7])
                    .style(mneme_desktop::design::ghost_button)
                    .on_press(Message::Voice(
                        editing::voice::Event::RunDiarization(capture)
                    )),
                ]
                .spacing(mneme_desktop::design::SPACE_XS)
                .align_y(iced::Alignment::Center),
            );
        }
        Some(editing::voice::DiarizationView::Ready(persisted)) => {
            let diarization = &persisted.diarization;
            section = section.push(
                iced::widget::row![
                    iced::widget::text(format!(
                        "Speakers: {} cluster(s) · {} turn(s)",
                        diarization.speakers.len(),
                        diarization.turns.len()
                    ))
                    .size(mneme_desktop::design::TEXT_XS)
                    .font(bold_font())
                    .width(iced::Length::Fill),
                    iced::widget::button(
                        iced::widget::text("Re-diarize").size(mneme_desktop::design::TEXT_XS)
                    )
                    .padding([2, 6])
                    .style(mneme_desktop::design::ghost_button)
                    .on_press(Message::Voice(
                        editing::voice::Event::RunDiarization(capture)
                    )),
                    iced::widget::button(
                        iced::widget::text("Extract proposals")
                            .size(mneme_desktop::design::TEXT_XS)
                    )
                    .padding([2, 6])
                    .style(mneme_desktop::design::secondary_button)
                    .on_press(Message::Voice(
                        editing::voice::Event::ExtractProposals(capture)
                    )),
                ]
                .spacing(mneme_desktop::design::SPACE_XS)
                .align_y(iced::Alignment::Center),
            );

            for cluster in &diarization.speakers {
                section = section.push(speaker_binding_row(state, capture, cluster));
            }
            for turn in &diarization.turns {
                section = section.push(speaker_turn_row(state, capture, diarization, turn));
            }
            if let Some(proposals) = state.voice.proposals.get(&capture)
                && !proposals.is_empty()
            {
                section = section.push(proposals_summary(capture, proposals));
            }
        }
    }
    section.into()
}

/// Speaker-to-Entity binding row for one discovered speaker cluster.
fn speaker_binding_row<'a>(
    state: &'a State,
    capture: mneme_core::SourcePin,
    cluster: &'a mneme_desktop::model::audio::diarization::SpeakerCluster,
) -> iced::Element<'a, Message> {
    let speaker_id = cluster.speaker_id.clone();
    let heading = if let Some(binding) = &cluster.entity {
        format!(
            "{} -> {} ({} turn(s))",
            cluster.default_label, binding.entity_label, cluster.turn_count
        )
    } else {
        format!(
            "{} (unbound · {} turn(s))",
            cluster.default_label, cluster.turn_count
        )
    };
    let mut top = iced::widget::row![
        iced::widget::text(heading)
            .size(mneme_desktop::design::TEXT_XS)
            .width(iced::Length::Fill),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .align_y(iced::Alignment::Center);
    if cluster.entity.is_some() {
        top = top.push(
            iced::widget::button(iced::widget::text("Unbind").size(mneme_desktop::design::TEXT_XS))
                .padding([2, 6])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::Voice(editing::voice::Event::UnbindSpeaker {
                    capture,
                    speaker_id: speaker_id.clone(),
                })),
        );
    }

    let input_value = state
        .voice
        .bind_inputs
        .get(&(capture, speaker_id.clone()))
        .map_or("", String::as_str);
    let mut block = iced::widget::column![
        top,
        iced::widget::row![
            iced::widget::text_input("Bind to entity name or alias", input_value)
                .on_input({
                    let speaker_id = speaker_id.clone();
                    move |value| {
                        Message::Voice(editing::voice::Event::BindInputChanged {
                            capture,
                            speaker_id: speaker_id.clone(),
                            value,
                        })
                    }
                })
                .on_submit(Message::Voice(editing::voice::Event::BindSpeaker {
                    capture,
                    speaker_id: speaker_id.clone(),
                }))
                .size(mneme_desktop::design::TEXT_XS),
            iced::widget::button(iced::widget::text("Bind").size(mneme_desktop::design::TEXT_XS))
                .padding([2, 6])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::Voice(editing::voice::Event::BindSpeaker {
                    capture,
                    speaker_id: speaker_id.clone(),
                })),
        ]
        .spacing(mneme_desktop::design::SPACE_XS)
        .align_y(iced::Alignment::Center),
    ]
    .spacing(2);

    // Quick-pick workspace Entity chips matching the typed filter (up to 4).
    let filter = mneme_notes::linking::normalize(input_value.trim());
    let mut chips = iced::widget::row![].spacing(4);
    let mut shown = 0_usize;
    for candidate in &state.voice.entity_candidates {
        let matches = filter.is_empty()
            || mneme_notes::linking::normalize(&candidate.label).contains(&filter)
            || candidate
                .aliases
                .iter()
                .any(|alias| mneme_notes::linking::normalize(alias).contains(&filter));
        if !matches {
            continue;
        }
        chips = chips.push(
            iced::widget::button(
                iced::widget::text(candidate.label.as_str()).size(mneme_desktop::design::TEXT_XS),
            )
            .padding([1, 5])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::Voice(editing::voice::Event::BindSpeakerEntity {
                capture,
                speaker_id: speaker_id.clone(),
                entity_id: candidate.record_id,
            })),
        );
        shown = shown.saturating_add(1);
        if shown >= 4 {
            break;
        }
    }
    if shown > 0 {
        block = block.push(chips);
    }
    block.into()
}

/// One speaker-attributed turn with exact interval playback jump, speaker
/// reassignment, and in-place text correction controls.
fn speaker_turn_row<'a>(
    state: &'a State,
    capture: mneme_core::SourcePin,
    diarization: &'a mneme_desktop::model::audio::diarization::Diarization,
    turn: &'a mneme_desktop::model::audio::diarization::SpeakerTurn,
) -> iced::Element<'a, Message> {
    let time_base = turn.time_base().ok();
    let span_label = time_base.map_or_else(
        || format!("{}–{}", turn.start_tick, turn.end_tick),
        |tb| {
            let start = mneme_desktop::model::audio::seconds(turn.start_tick, tb);
            let end = mneme_desktop::model::audio::seconds(turn.end_tick, tb);
            match (start, end) {
                (Some(s), Some(e)) => {
                    format!("{}–{}", super::media::clock(s), super::media::clock(e))
                }
                _ => format!("{}–{}", turn.start_tick, turn.end_tick),
            }
        },
    );
    let mut header_parts = vec![diarization.display_label_for(&turn.speaker_id), span_label];
    if turn.is_speaker_overridden() {
        header_parts.push(format!("machine: {}", turn.machine_speaker_id));
    }
    if turn.is_text_overridden() {
        header_parts.push("corrected".to_owned());
    }

    let mut header = iced::widget::row![
        iced::widget::text(header_parts.join(" · "))
            .size(mneme_desktop::design::TEXT_XS)
            .style(mneme_desktop::design::faint_text)
            .width(iced::Length::Fill),
    ]
    .spacing(mneme_desktop::design::SPACE_XS)
    .align_y(iced::Alignment::Center);

    if let Some(tb) = time_base {
        header = header.push(
            iced::widget::button(iced::widget::text("▶ Play").size(mneme_desktop::design::TEXT_XS))
                .padding([2, 6])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::Voice(editing::voice::Event::PlayTurn {
                    capture,
                    start_tick: turn.start_tick,
                    end_tick: turn.end_tick,
                    time_base: tb,
                    channel: turn.channel,
                })),
        );
    }

    // Cycle speaker reassignment to the next discovered speaker cluster.
    let speaker_count = diarization.speakers.len();
    if speaker_count > 1 {
        let next_speaker = diarization
            .speakers
            .iter()
            .position(|speaker| speaker.speaker_id == turn.speaker_id)
            .and_then(|pos| pos.saturating_add(1).checked_rem(speaker_count))
            .and_then(|next| diarization.speakers.get(next))
            .map(|speaker| speaker.speaker_id.clone());
        if let Some(next_id) = next_speaker {
            header = header.push(
                iced::widget::button(
                    iced::widget::text("Reassign").size(mneme_desktop::design::TEXT_XS),
                )
                .padding([2, 6])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::Voice(
                    editing::voice::Event::ReassignTurnSpeaker {
                        capture,
                        turn_index: turn.turn_index,
                        speaker_id: next_id,
                    },
                )),
            );
        }
    }

    header = header.push(
        iced::widget::button(iced::widget::text("Edit").size(mneme_desktop::design::TEXT_XS))
            .padding([2, 6])
            .style(mneme_desktop::design::ghost_button)
            .on_press(Message::Voice(editing::voice::Event::StartEditTurn {
                capture,
                turn_index: turn.turn_index,
                text: turn.text.clone(),
            })),
    );

    let editing = state
        .voice
        .turn_edit
        .as_ref()
        .filter(|edit| edit.capture == capture && edit.turn_index == turn.turn_index);
    let body: iced::Element<'a, Message> = if let Some(edit) = editing {
        iced::widget::column![
            iced::widget::text_input("Corrected turn text", &edit.buffer)
                .on_input(|text| Message::Voice(editing::voice::Event::TurnEditChanged(text)))
                .on_submit(Message::Voice(editing::voice::Event::SaveTurnEdit))
                .size(mneme_desktop::design::TEXT_XS),
            iced::widget::row![
                iced::widget::button(
                    iced::widget::text("Save").size(mneme_desktop::design::TEXT_XS)
                )
                .padding([2, 6])
                .on_press(Message::Voice(editing::voice::Event::SaveTurnEdit)),
                iced::widget::button(
                    iced::widget::text("Cancel").size(mneme_desktop::design::TEXT_XS)
                )
                .padding([2, 6])
                .style(mneme_desktop::design::ghost_button)
                .on_press(Message::Voice(editing::voice::Event::CancelTurnEdit)),
            ]
            .spacing(mneme_desktop::design::SPACE_XS),
        ]
        .spacing(2)
        .into()
    } else {
        iced::widget::text(turn.text.as_str())
            .size(mneme_desktop::design::TEXT_SM)
            .into()
    };

    iced::widget::column![header, body].spacing(2).into()
}

/// Summary of extracted `proposed` meeting records backed by this audio original.
fn proposals_summary<'a>(
    capture: mneme_core::SourcePin,
    proposals: &'a [mneme_desktop::notes::workers::recognizer::diarization::CommittedMeetingProposal],
) -> iced::Element<'a, Message> {
    let mut column = iced::widget::column![
        iced::widget::text(format!(
            "Proposed meeting records in Inbox: {} (never auto-promoted)",
            proposals.len()
        ))
        .size(mneme_desktop::design::TEXT_XS)
        .style(mneme_desktop::design::faint_text),
    ]
    .spacing(2);
    for proposal in proposals {
        let span = proposal.audio_span;
        column = column.push(
            iced::widget::row![
                iced::widget::text(format!(
                    "[{}] {} · {}",
                    proposal.kind.label(),
                    proposal.subject_label,
                    proposal.value
                ))
                .size(mneme_desktop::design::TEXT_XS)
                .width(iced::Length::Fill),
                iced::widget::button(iced::widget::text("▶").size(mneme_desktop::design::TEXT_XS))
                    .padding([1, 5])
                    .style(mneme_desktop::design::ghost_button)
                    .on_press(Message::Voice(editing::voice::Event::PlayTurn {
                        capture,
                        start_tick: span.start_tick,
                        end_tick: span.end_tick,
                        time_base: span.time_base,
                        channel: span.channel,
                    })),
            ]
            .spacing(mneme_desktop::design::SPACE_XS)
            .align_y(iced::Alignment::Center),
        );
    }
    column.into()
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
