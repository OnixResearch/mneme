//! Pure-Rust deterministic local speaker diarization over PCM audio and timed
//! recognition segments.
//!
//! Each timed segment is analyzed frame-by-frame using a 20 ms Hann window with
//! 10 ms hop to build a bounded 12-dimensional voiceprint vector (weighted log
//! fundamental frequency `F0`, pitch spread, zero-crossing rate, spectral
//! centroid, 85% spectral rolloff, voicing strength, and 6 relative formant-band
//! log energies). Segments are clustered deterministically via cosine similarity
//! with online prototype seeding followed by bounded centroid refinement, then
//! canonically relabeled in order of first appearance (`Speaker 1`, `Speaker 2`,
//! ...). Raw audio and original machine assignments are never overwritten.

/// Version tag recorded on derived diarization metadata records.
pub const DIARIZATION_VERSION: &str = "mneme-local-diarization-v1";
/// Maximum number of speaker clusters admitted in one diarization pass.
pub const MAX_SPEAKER_CLUSTERS: u32 = 16;
/// Default upper bound on distinct speaker clusters.
pub const DEFAULT_MAX_SPEAKERS: u32 = 8;
/// Default cosine similarity threshold for merging a segment into an existing speaker.
pub const DEFAULT_SIMILARITY_THRESHOLD: f64 = 0.78;
/// Default minimum RMS amplitude for a frame to be treated as voiced speech.
pub const DEFAULT_MIN_VOICED_RMS: f64 = 0.005;
/// Maximum number of segments processed in a single diarization pass.
pub const MAX_DIARIZATION_SEGMENTS: u32 = 10_000;

const FRAME_MS: u64 = 20;
const HOP_MS: u64 = 10;
const MS_PER_SECOND: u128 = 1000;
const MIN_PITCH_HZ: f64 = 70.0;
const MAX_PITCH_HZ: f64 = 450.0;
const MIN_VOICING_CORR: f64 = 0.25;
const VOICEPRINT_DIMS: usize = 12;
const FORMANT_BANDS: usize = 6;
const LLOYD_MAX_ITERATIONS: u32 = 8;
const EPSILON: f64 = 1e-12;
const ROLLOFF_SHARE: f64 = 0.85;
const LOG_ENERGY_FLOOR: f64 = 1e-9;
const BASE_PITCH_REF_HZ: f64 = 100.0;

/// Feature weights balancing pitch, spectral shape, and formant-band contour.
const WEIGHT_LOG_F0: f64 = 2.2;
const WEIGHT_F0_STD: f64 = 0.5;
const WEIGHT_ZCR: f64 = 1.0;
const WEIGHT_CENTROID: f64 = 1.6;
const WEIGHT_ROLLOFF: f64 = 1.2;
const WEIGHT_VOICING: f64 = 0.7;
const WEIGHT_FORMANT_BAND: f64 = 1.5;

/// 24 logarithmically spaced speech-band probes (Hz) grouped into 6 formant bands.
const SPECTRUM_PROBES_HZ: [f64; 24] = [
    90.0, 120.0, 160.0, 210.0, // Band 0: fundamental / low voice (80-250 Hz)
    260.0, 320.0, 390.0, 470.0, // Band 1: upper F0 / low F1 (250-500 Hz)
    560.0, 670.0, 800.0, 950.0, // Band 2: F1 vowel region (500-1000 Hz)
    1120.0, 1320.0, 1560.0, 1850.0, // Band 3: lower F2 region (1000-2000 Hz)
    2180.0, 2550.0, 3000.0, 3550.0, // Band 4: upper F2 / F3 region (2000-4000 Hz)
    4200.0, 4900.0, 5700.0, 6600.0, // Band 5: fricative / brilliance (4000-7500 Hz)
];
const PROBES_PER_BAND: usize = 4;

/// Configuration for the local deterministic speaker diarization stage.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiarizationConfig {
    /// Upper bound on distinct speaker clusters (clamped to `1..=16`).
    pub max_speakers: u32,
    /// Cosine similarity threshold in `[-1.0, 1.0]` to assign to an existing cluster.
    pub similarity_threshold: f64,
    /// Minimum RMS amplitude for a frame to count as voiced speech.
    pub min_voiced_rms: f64,
}

impl Default for DiarizationConfig {
    fn default() -> Self {
        Self {
            max_speakers: DEFAULT_MAX_SPEAKERS,
            similarity_threshold: DEFAULT_SIMILARITY_THRESHOLD,
            min_voiced_rms: DEFAULT_MIN_VOICED_RMS,
        }
    }
}

impl DiarizationConfig {
    /// Validate bounds before running diarization.
    pub fn validate(&self) -> Result<(), String> {
        if self.max_speakers == 0 || self.max_speakers > MAX_SPEAKER_CLUSTERS {
            return Err(format!(
                "max_speakers must be between 1 and {MAX_SPEAKER_CLUSTERS}"
            ));
        }
        if !self.similarity_threshold.is_finite()
            || !(-1.0..=1.0).contains(&self.similarity_threshold)
        {
            return Err("similarity_threshold must be finite in [-1.0, 1.0]".to_owned());
        }
        if !self.min_voiced_rms.is_finite() || self.min_voiced_rms < 0.0 {
            return Err("min_voiced_rms must be finite and non-negative".to_owned());
        }
        Ok(())
    }
}

/// One timed transcript segment supplied to the local diarizer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimedSegment {
    /// Ordinal of the segment within its text revision.
    pub segment_index: u32,
    /// Exact recognized or corrected text revision pin holding this segment.
    pub text_source: Option<mneme_core::SourcePin>,
    /// Inclusive UTF-8 byte span inside `text_source`.
    pub text_span: Option<mneme_core::SourceSpan>,
    /// Start of the audio interval in `time_base` ticks.
    pub start_tick: u64,
    /// End of the audio interval in `time_base` ticks.
    pub end_tick: u64,
    /// Rational time base of `start_tick` and `end_tick`.
    pub time_base: mneme_core::TimeBase,
    /// Zero-based audio channel index.
    pub channel: u32,
    /// Segment text as shown when diarized.
    pub text: String,
}

/// Acoustic summary of one speaker cluster or segment.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Voiceprint {
    /// L2-normalized 12-dimensional acoustic feature vector.
    pub features: [f64; VOICEPRINT_DIMS],
    /// Mean estimated fundamental frequency in Hz across voiced frames (0 if unvoiced).
    pub mean_pitch_hz: f64,
    /// Mean zero-crossing rate in `[0.0, 1.0]`.
    pub mean_zcr: f64,
    /// Mean spectral centroid normalized to Nyquist `[0.0, 1.0]`.
    pub mean_centroid_norm: f64,
    /// Mean RMS energy across analyzed frames.
    pub mean_rms: f64,
    /// Count of voiced frames contributing to this voiceprint.
    pub voiced_frames: u32,
}

impl Voiceprint {
    /// Cosine similarity between two L2-normalized voiceprints.
    pub fn cosine_similarity(&self, other: &Self) -> f64 {
        cosine(&self.features, &other.features)
    }
}

/// Binding of a speaker cluster (`Speaker 1`, ...) to a canonical Mneme `Entity`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpeakerEntityBinding {
    /// Canonical `RecordId` hex of the bound `Entity` record in the same scope.
    pub entity_id_hex: String,
    /// Display label of the bound `Entity` when bound.
    pub entity_label: String,
}

impl SpeakerEntityBinding {
    /// Parse the canonical `Entity` record id.
    pub fn entity_id(&self) -> Result<mneme_core::RecordId, String> {
        mneme_core::RecordId::from_hex(&self.entity_id_hex)
            .map_err(|error| format!("invalid speaker entity id: {error}"))
    }
}

/// One discovered speaker cluster over an audio original.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpeakerCluster {
    /// Stable cluster identifier (`speaker-1`, `speaker-2`, ...).
    pub speaker_id: String,
    /// Default human-readable cluster label (`Speaker 1`, `Speaker 2`, ...).
    pub default_label: String,
    /// Number of turns currently assigned to this speaker.
    pub turn_count: u32,
    /// Total ticks across turns currently assigned to this speaker.
    pub total_ticks: u64,
    /// Mean estimated fundamental frequency (Hz) of this cluster.
    pub mean_pitch_hz: f64,
    /// Optional binding to a workspace `Entity` record.
    pub entity: Option<SpeakerEntityBinding>,
}

impl SpeakerCluster {
    /// Active display label: the bound Entity label when present, else `default_label`.
    pub fn display_label(&self) -> &str {
        self.entity
            .as_ref()
            .map_or(self.default_label.as_str(), |binding| {
                binding.entity_label.as_str()
            })
    }
}

/// Immutable machine-generated assignment for one turn, preserved across edits.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MachineTurnOriginal {
    pub turn_index: u32,
    pub speaker_id: String,
    pub start_tick: u64,
    pub end_tick: u64,
    pub text: String,
}

/// One speaker-attributed turn pinned to an exact audio interval.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpeakerTurn {
    /// Zero-based turn ordinal in chronological order.
    pub turn_index: u32,
    /// Original segment index inside its recognition text revision.
    pub segment_index: u32,
    /// Active speaker cluster id (may differ from `machine_speaker_id` after reassignment).
    pub speaker_id: String,
    /// Immutable machine-assigned speaker cluster id.
    pub machine_speaker_id: String,
    /// Start of the audio interval in `time_base` ticks.
    pub start_tick: u64,
    /// End of the audio interval in `time_base` ticks.
    pub end_tick: u64,
    /// Numerator of the audio rational time base.
    pub time_base_num: u64,
    /// Denominator of the audio rational time base.
    pub time_base_den: u64,
    /// Zero-based audio channel.
    pub channel: u32,
    /// Active text of this turn (reflecting any in-place human correction).
    pub text: String,
    /// Immutable machine-recognized text preserved before human correction.
    pub machine_text: String,
    /// Pinned recognition text source id hex, when derived from a recognized text.
    pub text_source_hex: Option<String>,
    /// Pinned recognition text revision id hex, when derived from a recognized text.
    pub text_revision_hex: Option<String>,
    /// Inclusive start byte offset inside the recognition text source.
    pub text_span_start: Option<u64>,
    /// Inclusive end byte offset inside the recognition text source.
    pub text_span_end: Option<u64>,
}

impl SpeakerTurn {
    /// Reconstruct the rational time base for this turn.
    pub fn time_base(&self) -> Result<mneme_core::TimeBase, String> {
        mneme_core::TimeBase::new(self.time_base_num, self.time_base_den).map_err(str::to_owned)
    }

    /// Reconstruct the `MediaLocation::Audio` for playback jump and evidence alignment.
    pub fn media_location(&self) -> Result<mneme_core::MediaLocation, String> {
        Ok(mneme_core::MediaLocation::Audio {
            start_tick: self.start_tick,
            end_tick: self.end_tick,
            time_base: self.time_base()?,
            channel: self.channel,
        })
    }

    /// Reconstruct the pinned text source revision, when known.
    pub fn text_pin(&self) -> Option<mneme_core::SourcePin> {
        let source = mneme_core::RecordId::from_hex(self.text_source_hex.as_deref()?).ok()?;
        let revision = mneme_core::RevisionId::from_hex(self.text_revision_hex.as_deref()?).ok()?;
        Some(mneme_core::SourcePin::new(source, revision))
    }

    /// Reconstruct the inclusive UTF-8 byte span inside the text source, when known.
    pub fn text_span(&self) -> Option<mneme_core::SourceSpan> {
        mneme_core::SourceSpan::new(self.text_span_start?, self.text_span_end?).ok()
    }

    /// Whether a human reassigned this turn's speaker away from the machine cluster.
    pub fn is_speaker_overridden(&self) -> bool {
        self.speaker_id != self.machine_speaker_id
    }

    /// Whether a human corrected this turn's text away from the machine original.
    pub fn is_text_overridden(&self) -> bool {
        self.text != self.machine_text
    }
}

/// Complete durable speaker diarization metadata for one exact audio source revision.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Diarization {
    /// Schema/algorithm identifier (`DIARIZATION_VERSION`).
    pub version: String,
    /// Exact audio original source record id hex.
    pub audio_source_hex: String,
    /// Exact audio original source revision id hex.
    pub audio_revision_hex: String,
    /// Optional voice-note document source record id hex that embeds this capture.
    pub note_source_hex: Option<String>,
    /// Optional voice-note document source revision id hex.
    pub note_revision_hex: Option<String>,
    /// Sample rate decoded from the audio original.
    pub sample_rate: u32,
    /// Diarization configuration used for the machine pass.
    pub config: DiarizationConfig,
    /// Speaker clusters in canonical first-appearance order.
    pub speakers: Vec<SpeakerCluster>,
    /// Active speaker-attributed turns pinned to exact `(start_tick, end_tick)` intervals.
    pub turns: Vec<SpeakerTurn>,
    /// Immutable snapshot of the machine diarization before any human edits.
    pub machine_original: Vec<MachineTurnOriginal>,
}

impl Diarization {
    /// Exact pinned audio capture this diarization belongs to.
    pub fn audio_pin(&self) -> Result<mneme_core::SourcePin, String> {
        let source = mneme_core::RecordId::from_hex(&self.audio_source_hex)
            .map_err(|error| format!("invalid audio source id: {error}"))?;
        let revision = mneme_core::RevisionId::from_hex(&self.audio_revision_hex)
            .map_err(|error| format!("invalid audio revision id: {error}"))?;
        Ok(mneme_core::SourcePin::new(source, revision))
    }

    /// Optional pinned voice-note document source embedding this capture.
    pub fn note_pin(&self) -> Option<mneme_core::SourcePin> {
        let source = mneme_core::RecordId::from_hex(self.note_source_hex.as_deref()?).ok()?;
        let revision = mneme_core::RevisionId::from_hex(self.note_revision_hex.as_deref()?).ok()?;
        Some(mneme_core::SourcePin::new(source, revision))
    }

    /// Look up a speaker cluster by `speaker_id`.
    pub fn speaker(&self, speaker_id: &str) -> Option<&SpeakerCluster> {
        self.speakers
            .iter()
            .find(|speaker| speaker.speaker_id == speaker_id)
    }

    /// Display label for `speaker_id`: bound `Entity` label if bound, else cluster label.
    pub fn display_label_for(&self, speaker_id: &str) -> String {
        self.speaker(speaker_id).map_or_else(
            || speaker_id.to_owned(),
            |cluster| cluster.display_label().to_owned(),
        )
    }

    /// Bound `Entity` id for `speaker_id`, if any.
    pub fn bound_entity_for(&self, speaker_id: &str) -> Option<mneme_core::RecordId> {
        self.speaker(speaker_id)
            .and_then(|cluster| cluster.entity.as_ref())
            .and_then(|binding| binding.entity_id().ok())
    }

    /// Bind `speaker_id` to a canonical Mneme `Entity`, preserving `machine_original`.
    pub fn bind_speaker(
        &mut self,
        speaker_id: &str,
        entity_id: mneme_core::RecordId,
        entity_label: String,
    ) -> Result<(), String> {
        let Some(cluster) = self
            .speakers
            .iter_mut()
            .find(|cluster| cluster.speaker_id == speaker_id)
        else {
            return Err(format!("unknown speaker cluster `{speaker_id}`"));
        };
        cluster.entity = Some(SpeakerEntityBinding {
            entity_id_hex: entity_id.to_hex(),
            entity_label,
        });
        Ok(())
    }

    /// Clear any Entity binding on `speaker_id`.
    pub fn unbind_speaker(&mut self, speaker_id: &str) -> Result<(), String> {
        let Some(cluster) = self
            .speakers
            .iter_mut()
            .find(|cluster| cluster.speaker_id == speaker_id)
        else {
            return Err(format!("unknown speaker cluster `{speaker_id}`"));
        };
        cluster.entity = None;
        Ok(())
    }

    /// Reassign one turn to `target_speaker_id`, creating the cluster if new and
    /// keeping `turn.machine_speaker_id` and `machine_original` untouched.
    pub fn reassign_turn_speaker(
        &mut self,
        turn_index: u32,
        target_speaker_id: &str,
    ) -> Result<(), String> {
        let trimmed = target_speaker_id.trim();
        if trimmed.is_empty() || trimmed.len() > 64 {
            return Err("speaker id must be between 1 and 64 bytes".to_owned());
        }
        let Some(turn) = self
            .turns
            .iter_mut()
            .find(|turn| turn.turn_index == turn_index)
        else {
            return Err(format!("unknown turn index {turn_index}"));
        };
        turn.speaker_id = trimmed.to_owned();
        if !self
            .speakers
            .iter()
            .any(|cluster| cluster.speaker_id == trimmed)
        {
            let existing_count = u32::try_from(self.speakers.len())
                .map_err(|_| format!("cannot exceed {MAX_SPEAKER_CLUSTERS} speaker clusters"))?;
            if existing_count >= MAX_SPEAKER_CLUSTERS {
                return Err(format!(
                    "cannot exceed {MAX_SPEAKER_CLUSTERS} speaker clusters"
                ));
            }
            let next_ordinal = existing_count.saturating_add(1);
            let default_label = speaker_default_label(trimmed, next_ordinal);
            self.speakers.push(SpeakerCluster {
                speaker_id: trimmed.to_owned(),
                default_label,
                turn_count: 0,
                total_ticks: 0,
                mean_pitch_hz: 0.0,
                entity: None,
            });
        }
        self.recompute_cluster_stats();
        Ok(())
    }

    /// Update the active text of one turn after an in-place correction while
    /// keeping `turn.machine_text` and `machine_original` immutable.
    pub fn apply_turn_text_correction(
        &mut self,
        turn_index: u32,
        replacement: String,
        new_text_pin: Option<mneme_core::SourcePin>,
        new_span: Option<mneme_core::SourceSpan>,
    ) -> Result<(), String> {
        let Some(turn) = self
            .turns
            .iter_mut()
            .find(|turn| turn.turn_index == turn_index)
        else {
            return Err(format!("unknown turn index {turn_index}"));
        };
        turn.text = replacement;
        if let Some(pin) = new_text_pin {
            turn.text_source_hex = Some(pin.source().to_hex());
            turn.text_revision_hex = Some(pin.revision().to_hex());
        }
        if let Some(span) = new_span {
            turn.text_span_start = Some(span.start());
            turn.text_span_end = Some(span.end());
        }
        Ok(())
    }

    fn recompute_cluster_stats(&mut self) {
        for cluster in &mut self.speakers {
            let mut count = 0_u32;
            let mut ticks = 0_u64;
            for turn in &self.turns {
                if turn.speaker_id == cluster.speaker_id {
                    count = count.saturating_add(1);
                    ticks = ticks.saturating_add(turn.end_tick.saturating_sub(turn.start_tick));
                }
            }
            cluster.turn_count = count;
            cluster.total_ticks = ticks;
        }
    }
}

/// Detect speech intervals separated by silence directly from decoded mono PCM.
/// Useful when segmenting raw audio by silence/turn boundaries.
pub fn detect_speech_turns(
    pcm: &super::pcm::DecodedPcm,
    time_base: mneme_core::TimeBase,
    min_silence_ms: u64,
    min_turn_ms: u64,
    min_voiced_rms: f64,
) -> Result<Vec<(u64, u64)>, String> {
    if pcm.sample_rate == 0 || time_base.numerator() == 0 || time_base.denominator() == 0 {
        return Err("invalid sample rate or time base".to_owned());
    }
    if !min_voiced_rms.is_finite() || min_voiced_rms < 0.0 {
        return Err("min_voiced_rms must be finite and non-negative".to_owned());
    }
    let frame_samples = usize::try_from(
        u64::from(pcm.sample_rate)
            .saturating_mul(HOP_MS)
            .checked_div(1000)
            .ok_or("hop length is invalid")?,
    )
    .map_err(|error| error.to_string())?
    .max(1);
    let silence_frames = usize::try_from(
        min_silence_ms
            .checked_div(HOP_MS)
            .ok_or("hop length is invalid")?,
    )
    .map_err(|error| error.to_string())?
    .max(1);
    let min_turn_frames = usize::try_from(
        min_turn_ms
            .checked_div(HOP_MS)
            .ok_or("hop length is invalid")?,
    )
    .map_err(|error| error.to_string())?
    .max(1);

    let total_frames = pcm.samples.len().checked_div(frame_samples).unwrap_or(0);
    let mut intervals_frames: Vec<(usize, usize)> = Vec::new();
    let mut active_start: Option<usize> = None;
    let mut last_voiced = 0_usize;
    let mut quiet_run = 0_usize;

    for frame_idx in 0..total_frames {
        let start = frame_idx.saturating_mul(frame_samples);
        let end = start.saturating_add(frame_samples).min(pcm.samples.len());
        let slice = pcm.samples.get(start..end).unwrap_or(&[]);
        let rms = slice_rms(slice);
        if rms >= min_voiced_rms {
            if active_start.is_none() {
                active_start = Some(frame_idx);
            }
            last_voiced = frame_idx.saturating_add(1);
            quiet_run = 0;
        } else if let Some(start_frame) = active_start {
            quiet_run = quiet_run.saturating_add(1);
            if quiet_run >= silence_frames {
                if last_voiced.saturating_sub(start_frame) >= min_turn_frames {
                    intervals_frames.push((start_frame, last_voiced));
                }
                active_start = None;
                quiet_run = 0;
            }
        }
    }
    if let Some(start_frame) = active_start
        && last_voiced.saturating_sub(start_frame) >= min_turn_frames
    {
        intervals_frames.push((start_frame, last_voiced));
    }

    let mut ticks = Vec::with_capacity(intervals_frames.len());
    for (start_frame, end_frame) in intervals_frames {
        let start_ms = u64::try_from(start_frame)
            .map_err(|error| error.to_string())?
            .saturating_mul(HOP_MS);
        let end_ms = u64::try_from(end_frame)
            .map_err(|error| error.to_string())?
            .saturating_mul(HOP_MS);
        let start_tick = ms_to_ticks(start_ms, time_base)?;
        let end_tick = ms_to_ticks(end_ms, time_base)?;
        if end_tick > start_tick {
            ticks.push((start_tick, end_tick));
        }
    }
    Ok(ticks)
}

/// Run deterministic local speaker diarization over encoded audio bytes and timed segments.
pub fn diarize_audio_bytes(
    audio_bytes: &[u8],
    capture: mneme_core::SourcePin,
    note_pin: Option<mneme_core::SourcePin>,
    segments: &[TimedSegment],
    config: DiarizationConfig,
) -> Result<Diarization, String> {
    let pcm = super::pcm::mono_samples(audio_bytes)?;
    diarize_pcm(&pcm, capture, note_pin, segments, config)
}

/// Run deterministic local speaker diarization over decoded mono PCM and timed segments.
pub fn diarize_pcm(
    pcm: &super::pcm::DecodedPcm,
    capture: mneme_core::SourcePin,
    note_pin: Option<mneme_core::SourcePin>,
    segments: &[TimedSegment],
    config: DiarizationConfig,
) -> Result<Diarization, String> {
    config.validate()?;
    if segments.is_empty() {
        return Err("no timed transcript segments available to diarize".to_owned());
    }
    if u32::try_from(segments.len()).map_or(true, |count| count > MAX_DIARIZATION_SEGMENTS) {
        return Err(format!(
            "cannot diarize more than {MAX_DIARIZATION_SEGMENTS} segments"
        ));
    }

    let mut ordered: Vec<&TimedSegment> = segments.iter().collect();
    ordered.sort_by_key(|segment| (segment.start_tick, segment.end_tick, segment.segment_index));

    let mut voiceprints = Vec::with_capacity(ordered.len());
    for segment in &ordered {
        if segment.end_tick <= segment.start_tick {
            return Err("timed segment must have end_tick > start_tick".to_owned());
        }
        let (start_sample, end_sample) = tick_interval_to_samples(
            segment.start_tick,
            segment.end_tick,
            segment.time_base,
            pcm.sample_rate,
            pcm.samples.len(),
        )?;
        let slice = pcm.samples.get(start_sample..end_sample).unwrap_or(&[]);
        voiceprints.push(extract_voiceprint(
            slice,
            pcm.sample_rate,
            config.min_voiced_rms,
        ));
    }

    let assignments = cluster_voiceprints(&voiceprints, config);
    build_diarization(
        capture,
        note_pin,
        pcm.sample_rate,
        config,
        &ordered,
        &voiceprints,
        &assignments,
    )
}

/// Extract a deterministic 12-dimensional voiceprint from a mono PCM slice.
pub fn extract_voiceprint(samples: &[f32], sample_rate: u32, min_voiced_rms: f64) -> Voiceprint {
    if samples.is_empty() || sample_rate == 0 {
        return empty_voiceprint();
    }
    let frame_len_u64 = u64::from(sample_rate).saturating_mul(FRAME_MS) / 1000;
    let frame_len = usize::try_from(frame_len_u64).map_or(samples.len(), |n| n.max(32));
    let hop_len_u64 = u64::from(sample_rate).saturating_mul(HOP_MS) / 1000;
    let hop_len = usize::try_from(hop_len_u64).map_or(samples.len().max(1), |n| n.max(16));

    let mut frame_stats: Vec<FrameMetrics> = Vec::new();
    let mut offset = 0_usize;
    while offset.saturating_add(frame_len) <= samples.len() {
        let frame = &samples[offset..offset.saturating_add(frame_len)];
        frame_stats.push(analyze_frame(frame, sample_rate));
        offset = offset.saturating_add(hop_len);
    }
    if frame_stats.is_empty() {
        frame_stats.push(analyze_frame(samples, sample_rate));
    }

    let voiced: Vec<&FrameMetrics> = frame_stats
        .iter()
        .filter(|frame| frame.rms >= min_voiced_rms)
        .collect();
    let active: Vec<&FrameMetrics> = if voiced.is_empty() {
        frame_stats.iter().collect()
    } else {
        voiced
    };

    aggregate_voiceprint(&active)
}

struct FrameMetrics {
    rms: f64,
    zcr: f64,
    pitch_hz: Option<f64>,
    voicing: f64,
    centroid_norm: f64,
    rolloff_norm: f64,
    band_energies: [f64; FORMANT_BANDS],
}

fn sanitize_sample(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

fn sanitize_f64(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
}

fn analyze_frame(frame: &[f32], sample_rate: u32) -> FrameMetrics {
    let clean: Vec<f32> = frame.iter().copied().map(sanitize_sample).collect();
    let rms = slice_rms(&clean);
    let zcr = slice_zcr(&clean);
    let (pitch_hz, voicing) = estimate_pitch_autocorr(&clean, sample_rate);
    let (centroid_norm, rolloff_norm, band_energies) = spectral_profile(&clean, sample_rate);
    FrameMetrics {
        rms,
        zcr,
        pitch_hz,
        voicing,
        centroid_norm,
        rolloff_norm,
        band_energies,
    }
}

fn aggregate_voiceprint(frames: &[&FrameMetrics]) -> Voiceprint {
    if frames.is_empty() {
        return empty_voiceprint();
    }
    let mut weight_sum = 0.0_f64;
    let mut zcr_sum = 0.0_f64;
    let mut centroid_sum = 0.0_f64;
    let mut rolloff_sum = 0.0_f64;
    let mut voicing_sum = 0.0_f64;
    let mut rms_sum = 0.0_f64;
    let mut band_sums = [0.0_f64; FORMANT_BANDS];

    let mut pitch_weight_sum = 0.0_f64;
    let mut pitch_hz_sum = 0.0_f64;
    let mut log_pitch_sum = 0.0_f64;
    let mut log_pitches: Vec<(f64, f64)> = Vec::with_capacity(frames.len());
    let mut voiced_count = 0_u32;

    for frame in frames {
        let weight = frame.rms.max(1e-4);
        weight_sum += weight;
        zcr_sum += frame.zcr * weight;
        centroid_sum += frame.centroid_norm * weight;
        rolloff_sum += frame.rolloff_norm * weight;
        voicing_sum += frame.voicing * weight;
        rms_sum += frame.rms;
        for (idx, energy) in frame.band_energies.iter().enumerate() {
            band_sums[idx] += energy * weight;
        }
        if let Some(hz) = frame.pitch_hz {
            let p_weight = weight * frame.voicing.max(0.25);
            let log_f0 = (hz / BASE_PITCH_REF_HZ).log2();
            pitch_weight_sum += p_weight;
            pitch_hz_sum += hz * p_weight;
            log_pitch_sum += log_f0 * p_weight;
            log_pitches.push((log_f0, p_weight));
            voiced_count = voiced_count.saturating_add(1);
        }
    }

    let denom = weight_sum.max(EPSILON);
    #[allow(unknown_lints, lossy_cast)] // frame count average for acoustic summary
    let frame_count_f64 = frames.len() as f64;
    let mean_zcr = zcr_sum / denom;
    let mean_centroid = centroid_sum / denom;
    let mean_rolloff = rolloff_sum / denom;
    let mean_voicing = voicing_sum / denom;
    let mean_rms = rms_sum / frame_count_f64;

    let (mean_pitch_hz, mean_log_f0, std_log_f0) = if pitch_weight_sum > EPSILON {
        let mean_hz = pitch_hz_sum / pitch_weight_sum;
        let mean_log = log_pitch_sum / pitch_weight_sum;
        let var_log: f64 = log_pitches
            .iter()
            .map(|(log_f0, w)| {
                let diff = log_f0 - mean_log;
                diff * diff * w
            })
            .sum::<f64>()
            / pitch_weight_sum;
        (mean_hz, mean_log, var_log.sqrt())
    } else {
        (0.0, 0.0, 0.0)
    };

    // Convert 6 formant-band energies to zero-mean log ratios so volume scaling cancels.
    let mut log_bands = [0.0_f64; FORMANT_BANDS];
    let mut mean_log_band = 0.0_f64;
    for idx in 0..FORMANT_BANDS {
        let energy = (band_sums[idx] / denom).max(LOG_ENERGY_FLOOR);
        log_bands[idx] = energy.log10();
        mean_log_band += log_bands[idx];
    }
    #[allow(unknown_lints, lossy_cast)] // fixed small constant FORMANT_BANDS = 6
    let bands_f64 = FORMANT_BANDS as f64;
    mean_log_band /= bands_f64;
    for band in &mut log_bands {
        // Compress dynamic range into roughly [-1, 1] per band.
        *band = ((*band - mean_log_band) / 3.0).clamp(-2.0, 2.0);
    }

    let mut raw = [0.0_f64; VOICEPRINT_DIMS];
    raw[0] = mean_log_f0 * WEIGHT_LOG_F0;
    raw[1] = std_log_f0 * WEIGHT_F0_STD;
    raw[2] = (mean_zcr * 4.0 - 0.5) * WEIGHT_ZCR;
    raw[3] = (mean_centroid * 3.0 - 0.5) * WEIGHT_CENTROID;
    raw[4] = (mean_rolloff * 3.0 - 0.5) * WEIGHT_ROLLOFF;
    raw[5] = mean_voicing * WEIGHT_VOICING;
    for idx in 0..FORMANT_BANDS {
        raw[6 + idx] = log_bands[idx] * WEIGHT_FORMANT_BAND;
    }

    normalize_in_place(&mut raw);
    Voiceprint {
        features: raw,
        mean_pitch_hz,
        mean_zcr,
        mean_centroid_norm: mean_centroid,
        mean_rms,
        voiced_frames: voiced_count,
    }
}

fn empty_voiceprint() -> Voiceprint {
    Voiceprint {
        features: [0.0; VOICEPRINT_DIMS],
        mean_pitch_hz: 0.0,
        mean_zcr: 0.0,
        mean_centroid_norm: 0.0,
        mean_rms: 0.0,
        voiced_frames: 0,
    }
}

fn slice_rms(slice: &[f32]) -> f64 {
    if slice.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = slice
        .iter()
        .map(|sample| {
            let value = f64::from(sanitize_sample(*sample));
            value * value
        })
        .sum();
    #[allow(unknown_lints, lossy_cast)] // slice length in f64 for RMS denominator
    let len = slice.len() as f64;
    sanitize_f64((sum_sq / len).sqrt())
}

fn slice_zcr(slice: &[f32]) -> f64 {
    if slice.len() < 2 {
        return 0.0;
    }
    let mut crossings = 0_u64;
    for pair in slice.windows(2) {
        let a = sanitize_sample(pair[0]);
        let b = sanitize_sample(pair[1]);
        if (a >= 0.0 && b < 0.0) || (a < 0.0 && b >= 0.0) {
            crossings = crossings.saturating_add(1);
        }
    }
    #[allow(unknown_lints, lossy_cast)] // ratio for ZCR feature
    let zcr = crossings as f64 / (slice.len().saturating_sub(1)) as f64;
    sanitize_f64(zcr)
}

/// Normalized autocorrelation pitch tracker in `[MIN_PITCH_HZ, MAX_PITCH_HZ]`.
fn estimate_pitch_autocorr(frame: &[f32], sample_rate: u32) -> (Option<f64>, f64) {
    let rate = f64::from(sample_rate);
    #[allow(unknown_lints, lossy_cast)] // bounded lag in samples
    let lag_min = (rate / MAX_PITCH_HZ).floor().max(2.0) as usize;
    #[allow(unknown_lints, lossy_cast)] // bounded lag in samples
    let lag_max = (rate / MIN_PITCH_HZ).ceil() as usize;
    if frame.len() <= lag_min.saturating_add(4) {
        return (None, 0.0);
    }
    let effective_max = lag_max.min(frame.len().saturating_sub(2));
    if effective_max <= lag_min {
        return (None, 0.0);
    }

    // Remove DC mean before autocorrelation.
    #[allow(unknown_lints, lossy_cast)] // frame length for mean
    let mean = frame.iter().map(|s| f64::from(*s)).sum::<f64>() / frame.len() as f64;
    let centered: Vec<f64> = frame.iter().map(|s| f64::from(*s) - mean).collect();

    let mut best_lag = 0_usize;
    let mut best_corr = 0.0_f64;
    let mut corrs = Vec::with_capacity(effective_max.saturating_sub(lag_min).saturating_add(1));

    for lag in lag_min..=effective_max {
        let overlap = centered.len().saturating_sub(lag);
        let mut dot = 0.0_f64;
        let mut e0 = 0.0_f64;
        let mut e1 = 0.0_f64;
        for idx in 0..overlap {
            let a = centered[idx];
            let b = centered[idx + lag];
            dot += a * b;
            e0 += a * a;
            e1 += b * b;
        }
        let denom = (e0 * e1).sqrt();
        let corr = if denom > EPSILON { dot / denom } else { 0.0 };
        corrs.push(corr);
        if corr > best_corr {
            best_corr = corr;
            best_lag = lag;
        }
    }

    if best_corr < MIN_VOICING_CORR || best_lag == 0 {
        return (None, best_corr.max(0.0));
    }

    // Prefer the shortest-lag (highest-frequency) local peak within 80% of
    // global max correlation (McLeod Pitch Method k=0.80) to prevent octave-halving.
    let peak_floor = best_corr * 0.80;
    for rel in 1..corrs.len().saturating_sub(1) {
        let value = corrs[rel];
        if value >= peak_floor && value >= corrs[rel - 1] && value >= corrs[rel + 1] {
            best_lag = lag_min.saturating_add(rel);
            best_corr = value;
            break;
        }
    }

    // Parabolic refinement around peak lag for cleaner F0 resolution.
    let rel = best_lag.saturating_sub(lag_min);
    #[allow(unknown_lints, lossy_cast)] // refined lag in f64
    let mut refined_lag = best_lag as f64;
    if rel > 0 && rel.saturating_add(1) < corrs.len() {
        let left = corrs[rel - 1];
        let mid = corrs[rel];
        let right = corrs[rel + 1];
        let denom = left - 2.0 * mid + right;
        if denom.abs() > EPSILON {
            let shift = (0.5 * (left - right) / denom).clamp(-0.5, 0.5);
            refined_lag += shift;
        }
    }
    let hz = rate / refined_lag.max(1.0);
    if (MIN_PITCH_HZ..=MAX_PITCH_HZ).contains(&hz) {
        (Some(hz), best_corr)
    } else {
        (None, best_corr.max(0.0))
    }
}

/// Hann-windowed Goertzel spectral probe bank computing normalized centroid,
/// 85% rolloff, and 6 speech formant-band energies.
fn spectral_profile(frame: &[f32], sample_rate: u32) -> (f64, f64, [f64; FORMANT_BANDS]) {
    let rate = f64::from(sample_rate);
    let nyquist = (rate * 0.5).max(1.0);
    let len = frame.len();
    let mut windowed = Vec::with_capacity(len);
    #[allow(unknown_lints, lossy_cast)] // Hann window denominator
    let span = len.saturating_sub(1).max(1) as f64;
    for (idx, sample) in frame.iter().enumerate() {
        #[allow(unknown_lints, lossy_cast)] // sample index for Hann window
        let phase = 2.0 * std::f64::consts::PI * (idx as f64) / span;
        let hann = 0.5 * (1.0 - phase.cos());
        windowed.push(f64::from(*sample) * hann);
    }

    let mut energies = [0.0_f64; SPECTRUM_PROBES_HZ.len()];
    let mut total_energy = 0.0_f64;
    let mut weighted_freq = 0.0_f64;
    let mut band_energies = [0.0_f64; FORMANT_BANDS];

    for (idx, &freq) in SPECTRUM_PROBES_HZ.iter().enumerate() {
        if freq >= nyquist * 0.96 {
            continue;
        }
        let power = goertzel_power(&windowed, freq, rate);
        energies[idx] = power;
        total_energy += power;
        weighted_freq += freq * power;
        let band = idx / PROBES_PER_BAND;
        if band < FORMANT_BANDS {
            band_energies[band] += power;
        }
    }

    if total_energy <= EPSILON {
        return (0.0, 0.0, band_energies);
    }
    let centroid_norm = (weighted_freq / total_energy / nyquist).clamp(0.0, 1.0);
    let target = total_energy * ROLLOFF_SHARE;
    let mut cumulative = 0.0_f64;
    let mut rolloff_hz = SPECTRUM_PROBES_HZ[0];
    for (idx, &power) in energies.iter().enumerate() {
        cumulative += power;
        rolloff_hz = SPECTRUM_PROBES_HZ[idx];
        if cumulative >= target {
            break;
        }
    }
    let rolloff_norm = (rolloff_hz / nyquist).clamp(0.0, 1.0);
    (centroid_norm, rolloff_norm, band_energies)
}

/// Goertzel filter power at frequency `freq_hz` for a Hann-windowed frame.
fn goertzel_power(windowed: &[f64], freq_hz: f64, sample_rate: f64) -> f64 {
    let omega = 2.0 * std::f64::consts::PI * freq_hz / sample_rate;
    let coeff = 2.0 * omega.cos();
    let mut s_prev = 0.0_f64;
    let mut s_prev2 = 0.0_f64;
    for &sample in windowed {
        let s = sample + coeff * s_prev - s_prev2;
        s_prev2 = s_prev;
        s_prev = s;
    }
    let power = s_prev2 * s_prev2 + s_prev * s_prev - coeff * s_prev * s_prev2;
    power.max(0.0)
}

/// Deterministic online cosine clustering followed by bounded Lloyd refinement.
fn cluster_voiceprints(voiceprints: &[Voiceprint], config: DiarizationConfig) -> Vec<usize> {
    let max_clusters = usize::try_from(config.max_speakers).map_or(usize::MAX, |n| n.max(1));
    let mut centroids: Vec<[f64; VOICEPRINT_DIMS]> = Vec::new();
    let mut counts: Vec<u32> = Vec::new();
    let mut assignments = Vec::with_capacity(voiceprints.len());

    // Pass 1: deterministic chronological prototype seeding.
    for vp in voiceprints {
        let best = best_cluster(&centroids, &vp.features);
        match best {
            Some((idx, sim)) if sim >= config.similarity_threshold => {
                assignments.push(idx);
                let count = f64::from(counts[idx]);
                for (slot, value) in centroids[idx].iter_mut().zip(&vp.features) {
                    *slot = *slot * count + *value;
                }
                normalize_in_place(&mut centroids[idx]);
                counts[idx] = counts[idx].saturating_add(1);
            }
            Some((idx, _)) if centroids.len() >= max_clusters => {
                assignments.push(idx);
                let count = f64::from(counts[idx]);
                for (slot, value) in centroids[idx].iter_mut().zip(&vp.features) {
                    *slot = *slot * count + *value;
                }
                normalize_in_place(&mut centroids[idx]);
                counts[idx] = counts[idx].saturating_add(1);
            }
            _ => {
                let idx = centroids.len();
                centroids.push(vp.features);
                counts.push(1);
                assignments.push(idx);
            }
        }
    }

    // Pass 2: bounded Lloyd centroid refinement until convergence.
    for _ in 0..LLOYD_MAX_ITERATIONS {
        let mut next_centroids = vec![[0.0_f64; VOICEPRINT_DIMS]; centroids.len()];
        let mut next_counts = vec![0_u32; centroids.len()];
        for (vp, &cluster_idx) in voiceprints.iter().zip(&assignments) {
            for (slot, value) in next_centroids[cluster_idx].iter_mut().zip(&vp.features) {
                *slot += *value;
            }
            next_counts[cluster_idx] = next_counts[cluster_idx].saturating_add(1);
        }
        for (idx, centroid) in next_centroids.iter_mut().enumerate() {
            if next_counts[idx] > 0 {
                normalize_in_place(centroid);
            } else {
                *centroid = centroids[idx];
            }
        }
        centroids = next_centroids;

        let mut changed = false;
        for (slot, vp) in assignments.iter_mut().zip(voiceprints) {
            if let Some((best_idx, _)) = best_cluster(&centroids, &vp.features)
                && best_idx != *slot
            {
                *slot = best_idx;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    // Pass 3: canonical relabeling in chronological order of first appearance.
    let mut remap: std::collections::BTreeMap<usize, usize> = std::collections::BTreeMap::new();
    let mut next_id = 0_usize;
    for slot in &mut assignments {
        let canonical = *remap.entry(*slot).or_insert_with(|| {
            let assigned = next_id;
            next_id = next_id.saturating_add(1);
            assigned
        });
        *slot = canonical;
    }
    assignments
}

fn best_cluster(
    centroids: &[[f64; VOICEPRINT_DIMS]],
    vector: &[f64; VOICEPRINT_DIMS],
) -> Option<(usize, f64)> {
    let mut best: Option<(usize, f64)> = None;
    for (idx, centroid) in centroids.iter().enumerate() {
        let sim = cosine(centroid, vector);
        let is_better = best.is_none_or(|(_, best_sim)| sim > best_sim);
        if is_better {
            best = Some((idx, sim));
        }
    }
    best
}

fn cosine(a: &[f64; VOICEPRINT_DIMS], b: &[f64; VOICEPRINT_DIMS]) -> f64 {
    let mut dot = 0.0_f64;
    let mut norm_a = 0.0_f64;
    let mut norm_b = 0.0_f64;
    for dim in 0..VOICEPRINT_DIMS {
        let av = sanitize_f64(a[dim]);
        let bv = sanitize_f64(b[dim]);
        dot += av * bv;
        norm_a += av * av;
        norm_b += bv * bv;
    }
    let denom = (norm_a * norm_b).sqrt();
    if !denom.is_finite() || denom <= EPSILON {
        0.0
    } else {
        sanitize_f64(dot / denom).clamp(-1.0, 1.0)
    }
}

fn normalize_in_place(vector: &mut [f64; VOICEPRINT_DIMS]) {
    for value in vector.iter_mut() {
        *value = sanitize_f64(*value);
    }
    let norm = vector.iter().map(|v| v * v).sum::<f64>().sqrt();
    if norm.is_finite() && norm > EPSILON {
        for value in vector.iter_mut() {
            *value = sanitize_f64(*value / norm);
        }
    } else {
        *vector = [0.0; VOICEPRINT_DIMS];
    }
}

fn build_diarization(
    capture: mneme_core::SourcePin,
    note_pin: Option<mneme_core::SourcePin>,
    sample_rate: u32,
    config: DiarizationConfig,
    ordered: &[&TimedSegment],
    voiceprints: &[Voiceprint],
    assignments: &[usize],
) -> Result<Diarization, String> {
    let mut cluster_count = 0_usize;
    for &idx in assignments {
        cluster_count = cluster_count.max(idx.saturating_add(1));
    }

    let mut pitch_sums = vec![0.0_f64; cluster_count];
    let mut pitch_counts = vec![0_u32; cluster_count];
    let mut turn_counts = vec![0_u32; cluster_count];
    let mut total_ticks = vec![0_u64; cluster_count];

    let mut turns = Vec::with_capacity(ordered.len());
    let mut machine_original = Vec::with_capacity(ordered.len());

    for (pos, ((segment, vp), &cluster_idx)) in
        ordered.iter().zip(voiceprints).zip(assignments).enumerate()
    {
        let turn_index = u32::try_from(pos).map_err(|error| error.to_string())?;
        let ordinal = u32::try_from(cluster_idx)
            .map_err(|error| error.to_string())?
            .saturating_add(1);
        let speaker_id = format!("speaker-{ordinal}");
        turn_counts[cluster_idx] = turn_counts[cluster_idx].saturating_add(1);
        total_ticks[cluster_idx] = total_ticks[cluster_idx]
            .saturating_add(segment.end_tick.saturating_sub(segment.start_tick));
        if vp.mean_pitch_hz > 0.0 {
            pitch_sums[cluster_idx] += vp.mean_pitch_hz;
            pitch_counts[cluster_idx] = pitch_counts[cluster_idx].saturating_add(1);
        }

        turns.push(SpeakerTurn {
            turn_index,
            segment_index: segment.segment_index,
            speaker_id: speaker_id.clone(),
            machine_speaker_id: speaker_id.clone(),
            start_tick: segment.start_tick,
            end_tick: segment.end_tick,
            time_base_num: segment.time_base.numerator(),
            time_base_den: segment.time_base.denominator(),
            channel: segment.channel,
            text: segment.text.clone(),
            machine_text: segment.text.clone(),
            text_source_hex: segment.text_source.map(|pin| pin.source().to_hex()),
            text_revision_hex: segment.text_source.map(|pin| pin.revision().to_hex()),
            text_span_start: segment.text_span.map(mneme_core::SourceSpan::start),
            text_span_end: segment.text_span.map(mneme_core::SourceSpan::end),
        });
        machine_original.push(MachineTurnOriginal {
            turn_index,
            speaker_id,
            start_tick: segment.start_tick,
            end_tick: segment.end_tick,
            text: segment.text.clone(),
        });
    }

    let mut speakers = Vec::with_capacity(cluster_count);
    for idx in 0..cluster_count {
        let ordinal = u32::try_from(idx)
            .map_err(|error| error.to_string())?
            .saturating_add(1);
        let mean_pitch_hz = if pitch_counts[idx] > 0 {
            let raw = pitch_sums[idx] / f64::from(pitch_counts[idx]);
            if raw.is_finite() {
                (raw * 100.0).round() / 100.0
            } else {
                0.0
            }
        } else {
            0.0
        };
        speakers.push(SpeakerCluster {
            speaker_id: format!("speaker-{ordinal}"),
            default_label: format!("Speaker {ordinal}"),
            turn_count: turn_counts[idx],
            total_ticks: total_ticks[idx],
            mean_pitch_hz,
            entity: None,
        });
    }

    Ok(Diarization {
        version: DIARIZATION_VERSION.to_owned(),
        audio_source_hex: capture.source().to_hex(),
        audio_revision_hex: capture.revision().to_hex(),
        note_source_hex: note_pin.map(|pin| pin.source().to_hex()),
        note_revision_hex: note_pin.map(|pin| pin.revision().to_hex()),
        sample_rate,
        config,
        speakers,
        turns,
        machine_original,
    })
}

fn speaker_default_label(speaker_id: &str, fallback_ordinal: u32) -> String {
    if let Some(rest) = speaker_id.strip_prefix("speaker-")
        && !rest.is_empty()
    {
        return format!("Speaker {rest}");
    }
    format!("Speaker {fallback_ordinal}")
}

fn tick_interval_to_samples(
    start_tick: u64,
    end_tick: u64,
    time_base: mneme_core::TimeBase,
    sample_rate: u32,
    total_samples: usize,
) -> Result<(usize, usize), String> {
    let den = u128::from(time_base.denominator());
    if den == 0 {
        return Err("time base denominator is zero".to_owned());
    }
    let scale = |tick: u64| -> Result<usize, String> {
        let num = u128::from(tick)
            .saturating_mul(u128::from(time_base.numerator()))
            .saturating_mul(u128::from(sample_rate));
        let idx = num.checked_div(den).ok_or("time base division overflow")?;
        let bounded = match usize::try_from(idx) {
            Ok(value) => value.min(total_samples),
            Err(_) => total_samples,
        };
        Ok(bounded)
    };
    let start = scale(start_tick)?;
    let end = scale(end_tick)?;
    if end <= start {
        Ok((start, start.saturating_add(1).min(total_samples)))
    } else {
        Ok((start, end))
    }
}

fn ms_to_ticks(ms: u64, time_base: mneme_core::TimeBase) -> Result<u64, String> {
    let denom = u128::from(time_base.numerator()).saturating_mul(MS_PER_SECOND);
    let ticks = u128::from(ms)
        .saturating_mul(u128::from(time_base.denominator()))
        .checked_div(denom)
        .ok_or("invalid audio time base")?;
    u64::try_from(ticks).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth_voice_segment(
        sample_rate: u32,
        duration_ms: u64,
        f0_hz: f64,
        formant_hz: [f64; 3],
        amplitude: f64,
    ) -> Vec<f32> {
        let count = usize::try_from(
            u64::from(sample_rate)
                .saturating_mul(duration_ms)
                .checked_div(1000)
                .unwrap_or(0),
        )
        .expect("sample count");
        let rate = f64::from(sample_rate);
        (0..count)
            .map(|idx| {
                #[allow(unknown_lints, lossy_cast)]
                let t = idx as f64 / rate;
                let fundamental = (2.0 * std::f64::consts::PI * f0_hz * t).sin();
                let harmonic2 = 0.55 * (2.0 * std::f64::consts::PI * (f0_hz * 2.0) * t).sin();
                let f1 = 0.45 * (2.0 * std::f64::consts::PI * formant_hz[0] * t).sin();
                let f2 = 0.35 * (2.0 * std::f64::consts::PI * formant_hz[1] * t).sin();
                let f3 = 0.20 * (2.0 * std::f64::consts::PI * formant_hz[2] * t).sin();
                #[allow(unknown_lints, lossy_cast)]
                let sample = ((fundamental + harmonic2 + f1 + f2 + f3) * amplitude * 0.35) as f32;
                sample
            })
            .collect()
    }

    #[test]
    fn alternating_synthetic_speakers_cluster_cleanly_and_deterministically() {
        let sample_rate = 16_000_u32;
        let silence = vec![0.0_f32; 8_000]; // 500 ms
        let speaker_a_1 =
            synth_voice_segment(sample_rate, 1_500, 115.0, [480.0, 1180.0, 2400.0], 0.8);
        let speaker_b_1 =
            synth_voice_segment(sample_rate, 1_500, 235.0, [850.0, 2300.0, 3500.0], 0.75);
        let speaker_a_2 =
            synth_voice_segment(sample_rate, 1_500, 118.0, [500.0, 1210.0, 2450.0], 0.65);
        let speaker_b_2 =
            synth_voice_segment(sample_rate, 1_500, 232.0, [830.0, 2260.0, 3450.0], 0.85);

        let mut samples = Vec::new();
        samples.extend_from_slice(&speaker_a_1);
        samples.extend_from_slice(&silence);
        samples.extend_from_slice(&speaker_b_1);
        samples.extend_from_slice(&silence);
        samples.extend_from_slice(&speaker_a_2);
        samples.extend_from_slice(&silence);
        samples.extend_from_slice(&speaker_b_2);

        let pcm = super::super::pcm::DecodedPcm {
            sample_rate,
            channels: 1,
            samples,
        };
        let time_base = mneme_core::TimeBase::new(1, 1000).expect("ms time base");
        let detected = detect_speech_turns(&pcm, time_base, 300, 500, 0.01).expect("turns");
        assert_eq!(detected.len(), 4);

        let segments = vec![
            TimedSegment {
                segment_index: 0,
                text_source: None,
                text_span: None,
                start_tick: 0,
                end_tick: 1_500,
                time_base,
                channel: 0,
                text: "We decided to ship v2 on Friday.".to_owned(),
            },
            TimedSegment {
                segment_index: 1,
                text_source: None,
                text_span: None,
                start_tick: 2_000,
                end_tick: 3_500,
                time_base,
                channel: 0,
                text: "Action item: update the migration guide.".to_owned(),
            },
            TimedSegment {
                segment_index: 2,
                text_source: None,
                text_span: None,
                start_tick: 4_000,
                end_tick: 5_500,
                time_base,
                channel: 0,
                text: "Latency is now under 12 ms at p99.".to_owned(),
            },
            TimedSegment {
                segment_index: 3,
                text_source: None,
                text_span: None,
                start_tick: 6_000,
                end_tick: 7_500,
                time_base,
                channel: 0,
                text: "I will verify the release checklist tomorrow.".to_owned(),
            },
        ];
        let capture = mneme_core::SourcePin::new(
            mneme_core::RecordId::from_bytes([7; 16]),
            mneme_core::RevisionId::from_bytes([8; 16]),
        );

        let first = diarize_pcm(&pcm, capture, None, &segments, DiarizationConfig::default())
            .expect("diarize first");
        let second = diarize_pcm(&pcm, capture, None, &segments, DiarizationConfig::default())
            .expect("diarize second");

        assert_eq!(first, second);
        assert_eq!(first.speakers.len(), 2);
        assert_eq!(first.turns[0].speaker_id, "speaker-1");
        assert_eq!(first.turns[1].speaker_id, "speaker-2");
        assert_eq!(first.turns[2].speaker_id, "speaker-1");
        assert_eq!(first.turns[3].speaker_id, "speaker-2");
        assert_eq!(first.turns[1].start_tick, 2_000);
        assert_eq!(first.turns[1].end_tick, 3_500);
    }

    #[test]
    fn non_finite_pcm_samples_are_sanitized_and_serialize_cleanly() {
        let sample_rate = 16_000_u32;
        let mut samples = vec![f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
        samples.extend(synth_voice_segment(
            sample_rate,
            1_000,
            140.0,
            [500.0, 1400.0, 2600.0],
            0.7,
        ));
        // Inject non-finite bursts in the middle and tail as well.
        samples[400] = f32::NAN;
        samples[800] = f32::INFINITY;
        samples[1_200] = f32::NEG_INFINITY;
        samples.extend_from_slice(&[f32::NAN; 16_000]);

        let pcm = super::super::pcm::DecodedPcm {
            sample_rate,
            channels: 1,
            samples,
        };
        let time_base = mneme_core::TimeBase::new(1, 1000).expect("ms time base");

        assert!(detect_speech_turns(&pcm, time_base, 200, 200, f64::NAN).is_err());
        assert!(detect_speech_turns(&pcm, time_base, 200, 200, f64::INFINITY).is_err());
        assert!(detect_speech_turns(&pcm, time_base, 200, 200, -0.01).is_err());
        let turns = detect_speech_turns(&pcm, time_base, 200, 200, 0.01).expect("detect turns");
        assert!(!turns.is_empty());

        let segments = vec![
            TimedSegment {
                segment_index: 0,
                text_source: None,
                text_span: None,
                start_tick: 0,
                end_tick: 1_000,
                time_base,
                channel: 0,
                text: "First segment with NaN bursts.".to_owned(),
            },
            TimedSegment {
                segment_index: 1,
                text_source: None,
                text_span: None,
                start_tick: 1_000,
                end_tick: 2_000,
                time_base,
                channel: 0,
                text: "All-NaN segment.".to_owned(),
            },
        ];
        let capture = mneme_core::SourcePin::new(
            mneme_core::RecordId::from_bytes([11; 16]),
            mneme_core::RevisionId::from_bytes([12; 16]),
        );

        let diarized = diarize_pcm(&pcm, capture, None, &segments, DiarizationConfig::default())
            .expect("diarize non-finite pcm");
        for speaker in &diarized.speakers {
            assert!(speaker.mean_pitch_hz.is_finite());
        }
        let encoded = serde_json::to_vec(&diarized).expect("serialize diarization");
        let decoded: Diarization =
            serde_json::from_slice(&encoded).expect("deserialize diarization");
        assert_eq!(decoded, diarized);
    }
}
