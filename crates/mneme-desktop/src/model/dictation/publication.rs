//! Retain the session's original under a stable pin, then publish durable
//! endpoint finals through the existing core recognition job supervisor.
//! The publication worker does not run a second recognizer or invent finals.

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

pub fn capture_pin(
    journal: &crate::model::dictation::Journal,
) -> Result<mneme_core::SourcePin, String> {
    let seed = format!("dictation-original:{}", journal.session_id);
    Ok(mneme_core::SourcePin::new(
        crate::model::derived_record_id(&seed).map_err(error)?,
        crate::model::derived_revision_id(&seed).map_err(error)?,
    ))
}

pub fn capture_target(journal: &crate::model::dictation::Journal) -> Result<String, String> {
    Ok(mneme_notes::linking::media::target(
        mneme_notes::linking::media::Medium::Audio,
        capture_pin(journal)?,
    ))
}

/// How a dictation session ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// Stopped or interrupted: a retained session keeps its audio.
    Stopped,
    /// Cancelled: temporary capture is discarded.
    Cancelled,
}

/// Called only after the capture thread is stopped. A cancellation discards
/// temporary capture, while a normal/interrupted retained session keeps it.
/// Resolve the publication worker only after a retained original is admitted.
pub fn finish(
    store: &mut crate::model::dictation::files::Store,
    journal: &mut crate::model::dictation::Journal,
    ending: Ending,
    worker: impl FnOnce() -> Result<std::path::PathBuf, String>,
) -> Result<(), String> {
    journal.provisional = None;
    let is_cancelled =
        ending == Ending::Cancelled || journal.lifecycle == super::Lifecycle::Cancelled;
    if is_cancelled || journal.retention == crate::model::dictation::Retention::NonRetained {
        store.discard_audio()?;
        journal.original_available = false;
        journal.original_unavailable_reason = Some(
            if is_cancelled {
                "dictation cancelled: temporary audio discarded"
            } else {
                "non-retained dictation: original audio discarded"
            }
            .to_owned(),
        );
        return store.save(journal);
    }
    retain_original(store, journal)?;
    let worker = worker()?;
    store.freeze(journal)?;
    let job = job(store, journal, &worker)?;
    let report = store
        .vault()
        .run_job(&job, &mneme_recall::inference::InvocationControl::new())
        .map_err(error)?;
    if report.state != mneme_consolidation::recognition::JobState::Complete {
        return Err(format!(
            "dictation original retained; endpoint publication is {:?}; retry publication, not inference",
            report.state
        ));
    }
    store.discard_audio()?;
    store.save(journal)
}

/// Admit the exact finished WAV independently of optional publication tooling.
/// Repeating an uncertain admission uses the same source and command identity.
fn retain_original(
    store: &mut crate::model::dictation::files::Store,
    journal: &mut crate::model::dictation::Journal,
) -> Result<(), String> {
    if journal.accepts_output() || journal.audio_has_gaps {
        return Err(
            "only a stopped retained session with a known clock can admit its original".to_owned(),
        );
    }
    store.check()?;
    if !journal.original_available {
        let bytes = match store.audio_bytes() {
            Ok(bytes) => bytes,
            Err(error) => {
                journal.original_unavailable_reason =
                    Some(format!("original not retained: {error}"));
                store.save(journal)?;
                return Err(error);
            }
        };
        let frames = captured_frames(&bytes, journal)?;
        journal.captured_frames = frames;
        journal.audio_digest = Some(mneme_core::ContentDigest::of_source_bytes(&bytes).to_hex());
        commit_original(store, journal, &bytes)?;
        journal.capture = Some(capture_target(journal)?);
        journal.original_available = true;
        journal.original_unavailable_reason = None;
        store.save(journal)?;
    }
    Ok(())
}

/// The whole frames a finished capture holds, once its WAV format is the
/// session's and every final refers to audio that was durably written.
fn captured_frames(
    bytes: &[u8],
    journal: &crate::model::dictation::Journal,
) -> Result<u64, String> {
    let probe = crate::model::audio::probe(bytes)?;
    if probe.sample_rate != journal.sample_rate || probe.channels != journal.channels {
        return Err("dictation capture format changed before retention".to_owned());
    }
    let frame_bytes = u64::from(journal.channels) * 2;
    let frames = (bytes.len() as u64)
        .checked_sub(44)
        .ok_or("capture has no WAV header")?
        .checked_div(frame_bytes)
        .ok_or("capture declares no channels")?;
    if journal.finalized.iter().any(|u| u.end_frame > frames) {
        return Err("a dictation final refers to audio that was not durably written".to_owned());
    }
    Ok(frames)
}

/// Commit the exact original under the session's capture pin, against the
/// same current eligibility as the draft.
fn commit_original(
    store: &crate::model::dictation::files::Store,
    journal: &crate::model::dictation::Journal,
    bytes: &[u8],
) -> Result<(), String> {
    let pin = capture_pin(journal)?;
    let (record, blob) = mneme_memory::build_captured_source(
        pin.source(),
        pin.revision(),
        store.vault().scope(),
        mneme_memory::SourceOptions {
            bytes,
            media_type: "audio/wav",
            entity: None,
            path_hint: None,
        },
        mneme_core::MediaExtent::Audio {
            duration_ticks: journal.captured_frames,
            time_base: mneme_core::TimeBase::new(1, u64::from(journal.sample_rate))
                .map_err(str::to_owned)?,
            channels: u32::from(journal.channels),
        },
    )
    .map_err(error)?;
    let mut workspace = store.vault().open_workspace_handle().map_err(error)?;
    let _guard = workspace
        .eligibility_guard(journal.generation)
        .map_err(error)?;
    mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .commit(mneme_memory::Batch {
            actor: "mneme-live-dictation".to_owned(),
            scope: store.vault().scope().clone(),
            idempotency_key: format!("dictation-original:{}", journal.session_id),
            records: vec![record],
            source_blobs: vec![blob],
            publications: Vec::new(),
        })
        .map_err(error)?;
    Ok(())
}

pub fn job(
    store: &crate::model::dictation::files::Store,
    journal: &crate::model::dictation::Journal,
    worker: &std::path::Path,
) -> Result<mneme_consolidation::recognition::Job, String> {
    if !worker.is_absolute() || !journal.original_available || journal.captured_frames == 0 {
        return Err(
            "dictation publication needs its retained original and absolute worker executable"
                .to_owned(),
        );
    }
    let path = store.publication_path(journal)?;
    let digest = super::streaming::file_digest(&path)?;
    let backend = journal
        .backend_identity
        .clone()
        .ok_or("dictation backend identity is unavailable")?;
    let recognizer = mneme_consolidation::recognition::Recognizer {
        worker: mneme_recall::inference::WorkerCommand { executable: worker.to_path_buf(),
            args: vec!["dictation".into(), "publish-worker".into(), "--journal".into(),
                path.into_os_string(), "--sha256".into(), digest.clone().into()] },
        model: backend.clone(), runtime: backend,
        adapter: format!("mneme endpoint publication/1; worker-sha256:{}", super::streaming::file_digest(worker)?),
        preprocessing: "continuous PCM16 mixed to mono; original sample clock; endpoint interval through audio sent, not word timestamps".to_owned(),
        configuration: format!("session={}; frozen-journal-sha256={digest}", journal.session_id),
    };
    Ok(mneme_consolidation::recognition::Job {
        job_id: format!("dictation:{}", journal.session_id),
        actor: "mneme-live-dictation".to_owned(),
        scope: store.vault().scope().clone(),
        access: mneme_memory::Access::Operator,
        media: capture_pin(journal)?,
        recognizer,
        plan: mneme_consolidation::recognition::UnitPlan::AudioSpans {
            ends: vec![journal.captured_frames],
        },
        limits: mneme_consolidation::recognition::Limits {
            max_units: 1,
            max_attempts_per_unit: 3,
            unit: mneme_recall::inference::MediaInvocationLimits {
                max_media_bytes: crate::model::audio::MAX_AUDIO_BYTES,
                max_output_bytes: mneme_recall::inference::MAX_INVOCATION_OUTPUT_BYTES,
                max_wall_time: std::time::Duration::from_secs(120),
            },
            max_run_time: mneme_consolidation::recognition::MAX_RUN_TIME,
        },
    })
}

/// Engine worker answer: exact finalized text, with inclusive UTF-8 spans.
/// Silence finalizes a sequence but publishes no words or invented alignment.
pub fn answer(journal: &crate::model::dictation::Journal) -> Result<serde_json::Value, String> {
    journal.validate()?;
    if !journal.original_available
        || matches!(
            journal.lifecycle,
            crate::model::dictation::Lifecycle::Starting
                | crate::model::dictation::Lifecycle::Listening
        )
        || journal.retention != crate::model::dictation::Retention::Retained
    {
        return Err(
            "live or non-retained dictation cannot publish retained-media recognition".to_owned(),
        );
    }
    let mut text = String::new();
    let mut segments = Vec::with_capacity(journal.finalized.len());
    for utterance in &journal.finalized {
        if utterance.text.is_empty() {
            continue;
        }
        if utterance.end_frame > journal.captured_frames {
            return Err("utterance exceeds the retained original".to_owned());
        }
        if !text.is_empty() {
            text.push('\n');
        }
        let start = text.len();
        text.push_str(&utterance.text);
        segments.push(serde_json::json!({"start": start, "end": text.len() - 1,
            "location": {"kind":"audio", "start-tick":utterance.source_start_frame,
                "end-tick":utterance.end_frame, "channel":0}}));
    }
    Ok(serde_json::json!({"status":"complete", "text":text, "segments":segments}))
}

pub fn sibling_worker() -> Result<std::path::PathBuf, String> {
    let current = std::env::current_exe().map_err(error)?;
    let worker = current
        .parent()
        .ok_or("current executable has no directory")?
        .join("mneme");
    if worker.is_file() {
        Ok(worker)
    } else {
        Err("mneme CLI is not beside the desktop; retained capture remains recoverable".to_owned())
    }
}
