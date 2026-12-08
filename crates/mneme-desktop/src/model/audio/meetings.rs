//! Deterministic meeting-memory proposal extraction from diarized voice transcripts.
//!
//! Turns in a completed [`super::diarization::Diarization`] are scanned sentence
//! by sentence for structured meeting records:
//! - action items (`meeting-action-item`),
//! - decisions (`meeting-decision`), and
//! - speaker-attributed claims (`meeting-claim`).
//!
//! Extracted proposals are strictly drafts for `Lifecycle::Proposed` assertions
//! pinned to exact `(audio_source_revision, start_tick, end_tick)` intervals and
//! speaker `Entity` records (when bound). They are never auto-promoted.

/// Extractor identity stored in assertion extraction provenance.
pub const MEETING_EXTRACTOR_MODEL: &str = "mneme-voice-meeting-extractor-v1";
/// Extractor rule profile stored in assertion extraction provenance.
pub const MEETING_EXTRACTOR_PROMPT: &str = "deterministic-diarized-transcript-v1";
/// Maximum proposals extracted from one diarized recording.
pub const MAX_MEETING_PROPOSALS: u32 = 64;
/// Maximum byte length of a single extracted proposal summary.
const MAX_SUMMARY_BYTES: usize = 320;
const MIN_SENTENCE_BYTES: usize = 8;

/// Kind of structured meeting-memory record extracted from a diarized turn.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum MeetingRecordKind {
    ActionItem,
    Decision,
    Claim,
}

impl MeetingRecordKind {
    /// Canonical assertion predicate name for this meeting record kind.
    pub const fn predicate(self) -> &'static str {
        match self {
            Self::ActionItem => "meeting-action-item",
            Self::Decision => "meeting-decision",
            Self::Claim => "meeting-claim",
        }
    }

    /// Human-readable label for UI display.
    pub const fn label(self) -> &'static str {
        match self {
            Self::ActionItem => "Action item",
            Self::Decision => "Decision",
            Self::Claim => "Claim",
        }
    }

    /// Parse from canonical predicate symbol.
    pub fn from_predicate(predicate: &str) -> Option<Self> {
        match predicate {
            "meeting-action-item" => Some(Self::ActionItem),
            "meeting-decision" => Some(Self::Decision),
            "meeting-claim" => Some(Self::Claim),
            _ => None,
        }
    }
}

/// Exact pinned audio interval parsed from or encoded into an `Evidence` anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioSpanPin {
    pub audio_revision: mneme_core::RevisionId,
    pub start_tick: u64,
    pub end_tick: u64,
    pub time_base: mneme_core::TimeBase,
    pub channel: u32,
}

impl AudioSpanPin {
    /// Convert to a `MediaLocation::Audio` for playback jumping.
    pub const fn media_location(self) -> mneme_core::MediaLocation {
        mneme_core::MediaLocation::Audio {
            start_tick: self.start_tick,
            end_tick: self.end_tick,
            time_base: self.time_base,
            channel: self.channel,
        }
    }
}

/// Format a deterministic, parseable `Evidence` anchor pinning exact
/// `(audio_source_revision, start_tick, end_tick, time_base, channel)`.
pub fn format_audio_span_anchor(pin: AudioSpanPin) -> String {
    format!(
        "audio-span:rev={}:ticks={}..{}:tb={}/{}:ch={}",
        pin.audio_revision.to_hex(),
        pin.start_tick,
        pin.end_tick,
        pin.time_base.numerator(),
        pin.time_base.denominator(),
        pin.channel
    )
}

/// Parse an `Evidence` anchor produced by [`format_audio_span_anchor`].
pub fn parse_audio_span_anchor(anchor: &str) -> Option<AudioSpanPin> {
    let body = anchor.strip_prefix("audio-span:")?;
    let mut rev_hex = None;
    let mut ticks_part = None;
    let mut tb_part = None;
    let mut ch_part = None;
    for part in body.split(':') {
        if let Some(value) = part.strip_prefix("rev=") {
            rev_hex = Some(value);
        } else if let Some(value) = part.strip_prefix("ticks=") {
            ticks_part = Some(value);
        } else if let Some(value) = part.strip_prefix("tb=") {
            tb_part = Some(value);
        } else if let Some(value) = part.strip_prefix("ch=") {
            ch_part = Some(value);
        }
    }
    let audio_revision = mneme_core::RevisionId::from_hex(rev_hex?).ok()?;
    let (start_str, end_str) = ticks_part?.split_once("..")?;
    let start_tick: u64 = start_str.parse().ok()?;
    let end_tick: u64 = end_str.parse().ok()?;
    if end_tick <= start_tick {
        return None;
    }
    let (num_str, den_str) = tb_part?.split_once('/')?;
    let num: u64 = num_str.parse().ok()?;
    let den: u64 = den_str.parse().ok()?;
    let time_base = mneme_core::TimeBase::new(num, den).ok()?;
    let channel: u32 = ch_part?.parse().ok()?;
    Some(AudioSpanPin {
        audio_revision,
        start_tick,
        end_tick,
        time_base,
        channel,
    })
}

/// One extracted structured meeting-memory proposal draft pinned to an audio span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeetingProposalDraft {
    pub kind: MeetingRecordKind,
    pub turn_index: u32,
    pub speaker_id: String,
    pub speaker_label: String,
    pub speaker_entity: Option<mneme_core::RecordId>,
    pub audio_source: mneme_core::RecordId,
    pub audio_span: AudioSpanPin,
    pub text_source: Option<mneme_core::SourcePin>,
    pub text_span: Option<mneme_core::SourceSpan>,
    pub summary: String,
    pub quote: String,
}

impl MeetingProposalDraft {
    /// Deterministic `Evidence` anchor pinning exact audio revision and tick bounds.
    pub fn evidence_anchor(&self) -> String {
        format_audio_span_anchor(self.audio_span)
    }

    /// Canonical assertion predicate (`meeting-action-item`, `meeting-decision`, `meeting-claim`).
    pub const fn predicate(&self) -> &'static str {
        self.kind.predicate()
    }
}

/// Deterministically extract structured meeting-memory proposals from a diarization.
pub fn extract_proposals(
    diarization: &super::diarization::Diarization,
) -> Result<Vec<MeetingProposalDraft>, String> {
    let audio_pin = diarization.audio_pin()?;
    let mut proposals = Vec::new();
    let mut seen: std::collections::BTreeSet<(MeetingRecordKind, u64, u64, String)> =
        std::collections::BTreeSet::new();

    for turn in &diarization.turns {
        let time_base = turn.time_base()?;
        let speaker_label = diarization.display_label_for(&turn.speaker_id);
        let speaker_entity = diarization.bound_entity_for(&turn.speaker_id);
        let audio_span = AudioSpanPin {
            audio_revision: audio_pin.revision(),
            start_tick: turn.start_tick,
            end_tick: turn.end_tick,
            time_base,
            channel: turn.channel,
        };
        let text_source = turn.text_pin();
        let text_span = turn.text_span();

        for sentence in split_sentences(&turn.text) {
            let trimmed = sentence.trim();
            if trimmed.len() < MIN_SENTENCE_BYTES {
                continue;
            }
            let Some((kind, cleaned)) = classify_sentence(trimmed) else {
                continue;
            };
            let summary = truncate_utf8(&cleaned, MAX_SUMMARY_BYTES);
            if summary.len() < MIN_SENTENCE_BYTES {
                continue;
            }
            let dedup_key = (
                kind,
                turn.start_tick,
                turn.end_tick,
                summary.to_ascii_lowercase(),
            );
            if !seen.insert(dedup_key) {
                continue;
            }
            proposals.push(MeetingProposalDraft {
                kind,
                turn_index: turn.turn_index,
                speaker_id: turn.speaker_id.clone(),
                speaker_label: speaker_label.clone(),
                speaker_entity,
                audio_source: audio_pin.source(),
                audio_span,
                text_source,
                text_span,
                summary,
                quote: trimmed.to_owned(),
            });
            if u32::try_from(proposals.len()).map_or(true, |count| count >= MAX_MEETING_PROPOSALS) {
                return Ok(proposals);
            }
        }
    }
    Ok(proposals)
}

fn split_sentences(text: &str) -> Vec<&str> {
    let mut result = Vec::new();
    let mut start = 0_usize;
    let bytes = text.as_bytes();
    for (idx, &byte) in bytes.iter().enumerate() {
        let is_break = matches!(byte, b'.' | b'!' | b'?' | b'\n' | b';');
        if is_break {
            let end = idx.saturating_add(1);
            if let Some(piece) = text.get(start..end) {
                let trimmed = piece.trim();
                if !trimmed.is_empty() {
                    result.push(trimmed);
                }
            }
            start = end;
        }
    }
    if let Some(rest) = text.get(start..) {
        let trimmed = rest.trim();
        if !trimmed.is_empty() {
            result.push(trimmed);
        }
    }
    result
}

const ACTION_PREFIXES: [&str; 6] = [
    "action item:",
    "action:",
    "todo:",
    "to-do:",
    "follow-up:",
    "follow up:",
];

const DECISION_PREFIXES: [&str; 4] = ["decision:", "decided:", "agreed:", "resolution:"];

const CLAIM_PREFIXES: [&str; 4] = ["claim:", "fact:", "status:", "update:"];

const DECISION_CUES: [&str; 12] = [
    "we decided",
    "decided to",
    "decided that",
    "we agreed",
    "agreed to",
    "agreed that",
    "let's go with",
    "lets go with",
    "we will use",
    "we'll use",
    "approved ",
    "final decision",
];

const ACTION_CUES: [&str; 14] = [
    "i will ",
    "i'll ",
    "we need to ",
    "needs to ",
    "should update",
    "will update",
    "will send",
    "will prepare",
    "will verify",
    "will review",
    "will follow up",
    "assigned to ",
    "please ",
    "follow up with ",
];

const CLAIM_CUES: [&str; 16] = [
    "reported that",
    "confirmed that",
    "confirmed ",
    "found that",
    "measured ",
    "shows that",
    "metrics show",
    "benchmark ",
    "latency is",
    "throughput is",
    "is blocked by",
    "blocked by",
    "is ready",
    "is complete",
    "currently at",
    "estimate is",
];

fn classify_sentence(sentence: &str) -> Option<(MeetingRecordKind, String)> {
    let lower = sentence.to_ascii_lowercase();

    for prefix in ACTION_PREFIXES {
        if lower.starts_with(prefix) {
            let body = sentence.get(prefix.len()..).unwrap_or(sentence).trim();
            return Some((MeetingRecordKind::ActionItem, body.to_owned()));
        }
    }
    for prefix in DECISION_PREFIXES {
        if lower.starts_with(prefix) {
            let body = sentence.get(prefix.len()..).unwrap_or(sentence).trim();
            return Some((MeetingRecordKind::Decision, body.to_owned()));
        }
    }
    for prefix in CLAIM_PREFIXES {
        if lower.starts_with(prefix) {
            let body = sentence.get(prefix.len()..).unwrap_or(sentence).trim();
            return Some((MeetingRecordKind::Claim, body.to_owned()));
        }
    }

    // Check explicit decisions first so "we decided to ..." is a Decision, not an ActionItem.
    if DECISION_CUES.iter().any(|cue| lower.contains(cue)) {
        return Some((MeetingRecordKind::Decision, sentence.to_owned()));
    }
    if ACTION_CUES.iter().any(|cue| lower.contains(cue)) {
        return Some((MeetingRecordKind::ActionItem, sentence.to_owned()));
    }
    if CLAIM_CUES.iter().any(|cue| lower.contains(cue)) {
        return Some((MeetingRecordKind::Claim, sentence.to_owned()));
    }
    None
}

fn truncate_utf8(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text.get(..end).unwrap_or("").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::audio::diarization::{
        DIARIZATION_VERSION, Diarization, DiarizationConfig, MachineTurnOriginal, SpeakerCluster,
        SpeakerEntityBinding, SpeakerTurn,
    };

    #[test]
    fn anchor_round_trips_exact_audio_revision_and_tick_bounds() {
        let rev = mneme_core::RevisionId::from_bytes([0xab; 16]);
        let tb = mneme_core::TimeBase::new(1, 1000).expect("time base");
        let pin = AudioSpanPin {
            audio_revision: rev,
            start_tick: 12_340,
            end_tick: 18_900,
            time_base: tb,
            channel: 0,
        };
        let encoded = format_audio_span_anchor(pin);
        let decoded = parse_audio_span_anchor(&encoded).expect("parse anchor");
        assert_eq!(decoded, pin);
    }

    #[test]
    fn extracts_action_items_decisions_and_speaker_claims_with_exact_spans() {
        let audio_source = mneme_core::RecordId::from_bytes([1; 16]);
        let audio_rev = mneme_core::RevisionId::from_bytes([2; 16]);
        let alice_entity = mneme_core::RecordId::from_bytes([9; 16]);
        let diarization = Diarization {
            version: DIARIZATION_VERSION.to_owned(),
            audio_source_hex: audio_source.to_hex(),
            audio_revision_hex: audio_rev.to_hex(),
            note_source_hex: None,
            note_revision_hex: None,
            sample_rate: 16_000,
            config: DiarizationConfig::default(),
            speakers: vec![
                SpeakerCluster {
                    speaker_id: "speaker-1".to_owned(),
                    default_label: "Speaker 1".to_owned(),
                    turn_count: 2,
                    total_ticks: 3_000,
                    mean_pitch_hz: 120.0,
                    entity: Some(SpeakerEntityBinding {
                        entity_id_hex: alice_entity.to_hex(),
                        entity_label: "Alice Chen".to_owned(),
                    }),
                },
                SpeakerCluster {
                    speaker_id: "speaker-2".to_owned(),
                    default_label: "Speaker 2".to_owned(),
                    turn_count: 1,
                    total_ticks: 1_500,
                    mean_pitch_hz: 230.0,
                    entity: None,
                },
            ],
            turns: vec![
                SpeakerTurn {
                    turn_index: 0,
                    segment_index: 0,
                    speaker_id: "speaker-1".to_owned(),
                    machine_speaker_id: "speaker-1".to_owned(),
                    start_tick: 0,
                    end_tick: 1_500,
                    time_base_num: 1,
                    time_base_den: 1000,
                    channel: 0,
                    text: "We decided to freeze schema v2 before Friday.".to_owned(),
                    machine_text: "We decided to freeze schema v2 before Friday.".to_owned(),
                    text_source_hex: None,
                    text_revision_hex: None,
                    text_span_start: None,
                    text_span_end: None,
                },
                SpeakerTurn {
                    turn_index: 1,
                    segment_index: 1,
                    speaker_id: "speaker-2".to_owned(),
                    machine_speaker_id: "speaker-2".to_owned(),
                    start_tick: 2_000,
                    end_tick: 3_500,
                    time_base_num: 1,
                    time_base_den: 1000,
                    channel: 0,
                    text: "Action item: publish the migration checklist.".to_owned(),
                    machine_text: "Action item: publish the migration checklist.".to_owned(),
                    text_source_hex: None,
                    text_revision_hex: None,
                    text_span_start: None,
                    text_span_end: None,
                },
                SpeakerTurn {
                    turn_index: 2,
                    segment_index: 2,
                    speaker_id: "speaker-1".to_owned(),
                    machine_speaker_id: "speaker-1".to_owned(),
                    start_tick: 4_000,
                    end_tick: 5_500,
                    time_base_num: 1,
                    time_base_den: 1000,
                    channel: 0,
                    text: "Latency is under 12 ms at p99.".to_owned(),
                    machine_text: "Latency is under 12 ms at p99.".to_owned(),
                    text_source_hex: None,
                    text_revision_hex: None,
                    text_span_start: None,
                    text_span_end: None,
                },
            ],
            machine_original: vec![MachineTurnOriginal {
                turn_index: 0,
                speaker_id: "speaker-1".to_owned(),
                start_tick: 0,
                end_tick: 1_500,
                text: "We decided to freeze schema v2 before Friday.".to_owned(),
            }],
        };

        let extracted = extract_proposals(&diarization).expect("extract proposals");
        assert_eq!(extracted.len(), 3);
        assert_eq!(extracted[0].kind, MeetingRecordKind::Decision);
        assert_eq!(extracted[0].speaker_entity, Some(alice_entity));
        assert_eq!(extracted[0].audio_span.audio_revision, audio_rev);
        assert_eq!(extracted[0].audio_span.start_tick, 0);
        assert_eq!(extracted[0].audio_span.end_tick, 1_500);
        assert_eq!(extracted[1].kind, MeetingRecordKind::ActionItem);
        assert_eq!(extracted[1].speaker_entity, None);
        assert_eq!(extracted[1].audio_span.start_tick, 2_000);
        assert_eq!(extracted[1].audio_span.end_tick, 3_500);
        assert_eq!(extracted[2].kind, MeetingRecordKind::Claim);
        assert_eq!(extracted[2].speaker_entity, Some(alice_entity));
        assert_eq!(extracted[2].audio_span.start_tick, 4_000);
        assert_eq!(extracted[2].audio_span.end_tick, 5_500);
    }
}
