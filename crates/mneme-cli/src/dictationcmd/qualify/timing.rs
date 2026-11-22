//! Withheld speech boundaries are scored against observed finals, not against
//! the recognizer's own segment start or the end of the WAV container.

const MAX_LABEL_BYTES: u64 = 256 * 1024;
const SAMPLE_RATE_HZ: u32 = 16_000;

#[derive(serde::Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Labels {
    version: u32,
    audio_sha256: String,
    speech_end_frames: Vec<u64>,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
struct Sample {
    sequence: u64,
    speech_end_frame: u64,
    final_elapsed_ms: u64,
    final_minus_paced_speech_end_ms: i64,
}

pub(super) fn record(
    args: &super::Args,
    report: &mut serde_json::Value,
    journal: &mneme_desktop::model::dictation::Journal,
    is_speech_expected: bool,
    frames: u64,
) -> Result<bool, String> {
    let (path, digest) = match (&args.speech_ends, &args.speech_ends_sha256) {
        (None, None) => return Ok(true),
        (Some(path), Some(digest)) => (path, digest),
        (None, Some(_)) | (Some(_), None) => {
            return Err("speech ends require an exact digest".to_owned());
        }
    };
    let labels = load(path, digest, &args.audio_sha256, is_speech_expected, frames)?;
    let events = report["events"]
        .as_array()
        .ok_or("qualification events are missing")?;
    let pacing_origin_ms = report["pacing-origin-elapsed-ms"]
        .as_u64()
        .ok_or("pacing clock was not observed")?;
    let measured = samples(
        &labels.speech_end_frames,
        &journal.finalized,
        events,
        pacing_origin_ms,
    );
    let is_complete = measured.is_ok();
    report["endpoint-timing"] = match measured {
        Ok(samples) => serde_json::json!({
            "status": if samples.is_empty() { "not-applicable" } else { "measured" },
            "speech-end-frames": labels.speech_end_frames,
            "samples": samples,
        }),
        Err(reason) => serde_json::json!({
            "status": "incomplete", "reason": reason,
            "speech-end-frames": labels.speech_end_frames, "samples": null,
        }),
    };
    Ok(is_complete)
}

fn load(
    path: &std::path::Path,
    digest: &str,
    audio_sha256: &str,
    is_speech_expected: bool,
    frames: u64,
) -> Result<Labels, String> {
    let bytes = mneme_desktop::model::dictation::files::bounded_file(path, MAX_LABEL_BYTES)?;
    if mneme_desktop::model::dictation::streaming::sha256_bytes(&bytes) != digest {
        return Err("speech ends differ from the frozen digest".to_owned());
    }
    let labels: Labels = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    if labels.version != 1 || labels.audio_sha256 != audio_sha256 {
        return Err("speech ends must use version 1 and identify the exact audio".to_owned());
    }
    let ends = &labels.speech_end_frames;
    if ends.len() > mneme_desktop::model::dictation::MAX_UTTERANCES
        || ends.is_empty() == is_speech_expected
    {
        return Err(
            "speech-end population does not match the reference or exceeds the utterance bound"
                .to_owned(),
        );
    }
    if ends.first() == Some(&0)
        || ends.last().is_some_and(|end| *end > frames)
        || ends.windows(2).any(|pair| pair[0] >= pair[1])
    {
        return Err("speech ends must increase on the original audio frame clock".to_owned());
    }
    Ok(labels)
}

fn samples(
    ends: &[u64],
    finals: &[mneme_desktop::model::dictation::Utterance],
    events: &[serde_json::Value],
    pacing_origin_ms: u64,
) -> Result<Vec<Sample>, String> {
    if ends.len() != finals.len() {
        return Err(
            "speech-end labels and observed nonempty finals have different counts".to_owned(),
        );
    }
    let mut samples = Vec::with_capacity(ends.len());
    let mut observed = events.iter().filter(|event| event["is-final"] == true);
    let mut following = ends.iter().copied().skip(1);
    let mut earlier_end = None;
    for (utterance, &end) in finals.iter().zip(ends) {
        if earlier_end.is_some_and(|earlier| earlier > utterance.source_start_frame)
            || end <= utterance.source_start_frame
            || end > utterance.end_frame
            || following
                .next()
                .is_some_and(|next| next <= utterance.end_frame)
        {
            return Err("a final does not contain exactly its labeled speech end".to_owned());
        }
        let event = observed
            .find(|event| {
                event["sequence"].as_u64() == Some(utterance.sequence)
                    && event["text"]
                        .as_str()
                        .is_some_and(|text| !text.trim().is_empty())
            })
            .ok_or("the first nonempty final observation is missing")?;
        samples.push(sample(event, end, pacing_origin_ms)?);
        earlier_end = Some(end);
    }
    Ok(samples)
}

fn sample(event: &serde_json::Value, end: u64, pacing_origin_ms: u64) -> Result<Sample, String> {
    let sequence = event["sequence"]
        .as_u64()
        .ok_or("final sequence was not observed")?;
    let final_elapsed_ms = event["elapsed-ms"]
        .as_u64()
        .ok_or("final event has no observed elapsed time")?;
    let paced_end_ms = pacing_origin_ms
        .checked_add(mneme_desktop::model::dictation::frame_ms(
            end,
            SAMPLE_RATE_HZ,
        )?)
        .ok_or("paced speech end exceeds the timing range")?;
    let difference = i128::from(final_elapsed_ms) - i128::from(paced_end_ms);
    Ok(Sample {
        sequence,
        speech_end_frame: end,
        final_elapsed_ms,
        final_minus_paced_speech_end_ms: i64::try_from(difference)
            .map_err(|error| error.to_string())?,
    })
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    fn final_at(
        sequence: u64,
        start_frame: u64,
        end_frame: u64,
    ) -> mneme_desktop::model::dictation::Utterance {
        mneme_desktop::model::dictation::Utterance {
            id: format!("test:{sequence}"),
            sequence,
            text: "Speech".to_owned(),
            start_frame,
            source_start_frame: start_frame,
            end_frame,
        }
    }

    fn observation(sequence: u64, elapsed_ms: u64, text: &str) -> serde_json::Value {
        serde_json::json!({"sequence": sequence, "is-final": true, "elapsed-ms": elapsed_ms, "text": text})
    }

    #[test]
    fn offsets_use_the_first_nonempty_final_and_the_pacing_clock() {
        let finals = [final_at(0, 0, 24_000), final_at(1, 24_000, 48_000)];
        let events = [
            observation(0, 600, ""),
            observation(0, 1_620, "Speech"),
            observation(0, 1_630, "Speech"),
            observation(1, 2_480, "Speech"),
        ];
        let observed =
            super::samples(&[16_000, 40_000], &finals, &events, 20).expect("two annotated ends");
        assert_eq!(observed[0].final_minus_paced_speech_end_ms, 600);
        assert_eq!(observed[1].final_minus_paced_speech_end_ms, -40);
    }

    #[test]
    fn missing_or_ambiguous_finals_cannot_produce_apparent_latency() {
        let events = [
            observation(0, 1_650, "Speech"),
            observation(1, 2_480, "Speech"),
        ];
        let cases: &[(&[u64], &[mneme_desktop::model::dictation::Utterance])] = &[
            (&[16_000, 40_000], &[final_at(0, 0, 48_000)]),
            (
                &[16_000, 40_000],
                &[final_at(0, 0, 41_000), final_at(1, 24_000, 48_000)],
            ),
            (
                &[16_000, 40_000],
                &[final_at(0, 0, 15_000), final_at(1, 24_000, 48_000)],
            ),
            (
                &[16_000, 40_000],
                &[final_at(0, 0, 24_000), final_at(1, 14_000, 48_000)],
            ),
        ];
        for &(ends, finals) in cases {
            assert!(super::samples(ends, finals, &events, 0).is_err());
        }
    }

    #[test]
    fn labels_bind_frozen_bytes_and_the_original_frame_clock() {
        let root = tempfile::tempdir().expect("label directory");
        let file = root.path().join("ends.json");
        let bytes = br#"{"version":1,"audio-sha256":"audio-a","speech-end-frames":[16000,40000]}"#;
        std::fs::write(&file, bytes).expect("frozen labels");
        let digest = mneme_desktop::model::dictation::streaming::sha256_bytes(bytes);
        assert!(super::load(&file, &digest, "audio-a", true, 40_000).is_ok());
        assert!(super::load(&file, &digest, "audio-b", true, 40_000).is_err());
        assert!(super::load(&file, &digest, "audio-a", true, 39_999).is_err());
        std::fs::write(&file, b"{}").expect("changed labels");
        assert!(super::load(&file, &digest, "audio-a", true, 40_000).is_err());
    }
}
