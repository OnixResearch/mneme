//! Stable identities and bounded state for an incremental dictation session.
//!
//! Provisional text is a replaceable view of the next sequence. Final text is
//! immutable, ordered, and deduplicated by its session and sequence identity.
//! A source comment anchors insertion in the note draft and receipts make a
//! replay after an uncertain delivery idempotent.

use serde::{Deserialize, Serialize};

pub mod files;
pub mod publication;
pub mod streaming;

/// The maximum number of utterances retained in one interrupted session.
pub const MAX_UTTERANCES: usize = 4096;
/// The maximum byte length of one backend hypothesis or finalized utterance.
pub const MAX_UTTERANCE_BYTES: usize = 16 * 1024;
/// Leave space for locations, receipts and identities inside the journal cap.
pub const MAX_FINAL_TEXT_BYTES: usize = 4 * 1024 * 1024;
/// The maximum number of session journals discovered for one vault.
pub const MAX_SESSIONS: usize = 64;
/// The maximum encoded journal size read from the app-owned state directory.
pub const MAX_JOURNAL_BYTES: usize = 8 * 1024 * 1024;
const MS_PER_SECOND: u64 = 1000;

/// The original-audio millisecond at which `frame` starts.
pub fn frame_ms(frame: u64, sample_rate: u32) -> Result<u64, String> {
    frame
        .saturating_mul(MS_PER_SECOND)
        .checked_div(u64::from(sample_rate))
        .ok_or_else(|| "dictation audio declares no sample rate".to_owned())
}

/// Whether the original audio is retained as a scoped media source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Retention {
    Retained,
    NonRetained,
}

/// The lifecycle of one session, separate from the backend's worker state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Lifecycle {
    Starting,
    Listening,
    Stopping,
    Interrupted,
    Complete,
    Cancelled,
    Failed,
    TargetClosed,
}

/// A finalized utterance with its stable identity and original sample range.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Utterance {
    pub id: String,
    pub sequence: u64,
    pub text: String,
    /// The server's segment start: the utterance's identity on replay and
    /// the origin of its stable-text latency.
    pub start_frame: u64,
    /// Where the retained original's interval for this utterance starts. A
    /// silent endpoint can fire after the next word has begun but before any
    /// token for it, so speech after one starts at that silent segment.
    pub source_start_frame: u64,
    pub end_frame: u64,
}

/// A replaceable partial hypothesis for the next finalized sequence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provisional {
    pub id: String,
    pub sequence: u64,
    pub text: String,
    pub start_frame: u64,
    pub end_frame: u64,
}

/// What a new session is pinned to before its capture or worker starts: its
/// identity, the target note and selection, and how its audio is kept.
#[derive(Clone, Debug)]
pub struct Start {
    pub session_id: String,
    pub target_document: String,
    pub target_scope: String,
    pub retention: Retention,
    pub anchor: String,
    pub selection: String,
    pub audio_path: String,
    pub sample_rate: u32,
    pub channels: u16,
}

/// Durable session information needed to recover delivery after a restart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Journal {
    pub version: u32,
    pub session_id: String,
    pub target_document: String,
    pub target_scope: String,
    pub retention: Retention,
    pub lifecycle: Lifecycle,
    pub anchor: String,
    pub selection: String,
    pub audio_path: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub next_sequence: u64,
    pub provisional: Option<Provisional>,
    pub finalized: Vec<Utterance>,
    pub finalized_bytes: usize,
    pub first_provisional_ms: Option<u64>,
    pub stable_latencies_ms: Vec<u64>,
    pub backend_identity: Option<String>,
    pub capture: Option<String>,
    pub original_available: bool,
    pub last_error: Option<String>,
    pub generation: u64,
    pub expected_source_digest: String,
    pub delivered: std::collections::BTreeSet<u64>,
    pub captured_frames: u64,
    /// Start of the most recent silent segment since the last utterance:
    /// the server ended it with an empty final.
    pub silence_start_frame: Option<u64>,
    pub elapsed_ms: u64,
    pub original_unavailable_reason: Option<String>,
    pub publication_version: Option<u64>,
    pub audio_digest: Option<String>,
    pub asciidoc: bool,
    /// Once the recorder reports lost samples, compacted WAV time cannot be
    /// presented as original time, including after process restart.
    #[serde(default)]
    pub audio_has_gaps: bool,
}

impl Journal {
    /// Make a fresh session record before starting its capture or worker.
    pub fn new(start: Start) -> Result<Self, String> {
        let Start {
            session_id,
            target_document,
            target_scope,
            retention,
            anchor,
            selection,
            audio_path,
            sample_rate,
            channels,
        } = start;
        if !valid_session_id(&session_id) {
            return Err("dictation session identity is not canonical lowercase hex".to_owned());
        }
        if target_document.is_empty() || target_scope.is_empty() {
            return Err("dictation requires a pinned target note and scope".to_owned());
        }
        if !(8000..=192_000).contains(&sample_rate) || !(1..=8).contains(&channels) {
            return Err("dictation audio format is outside the supported bounds".to_owned());
        }
        if anchor != anchor_marker(&session_id) {
            return Err("dictation anchor does not match its session".to_owned());
        }
        Ok(Journal {
            version: 1,
            session_id,
            target_document,
            target_scope,
            retention,
            lifecycle: Lifecycle::Starting,
            anchor,
            selection,
            audio_path,
            sample_rate,
            channels,
            next_sequence: 0,
            provisional: None,
            finalized: Vec::new(),
            finalized_bytes: 0,
            first_provisional_ms: None,
            stable_latencies_ms: Vec::new(),
            backend_identity: None,
            capture: None,
            original_available: false,
            last_error: None,
            generation: 0,
            expected_source_digest: String::new(),
            delivered: std::collections::BTreeSet::new(),
            captured_frames: 0,
            silence_start_frame: None,
            elapsed_ms: 0,
            original_unavailable_reason: Some("capture has not been retained".to_owned()),
            publication_version: None,
            audio_digest: None,
            asciidoc: false,
            audio_has_gaps: false,
        })
    }

    /// A stopped, interrupted or detached session never accepts late output.
    pub fn accepts_output(&self) -> bool {
        self.lifecycle == Lifecycle::Listening
    }

    /// Explicit recovery delivers only durable finals. It never resumes a
    /// decoder, accepts another hypothesis, or revives a stopped session.
    pub fn may_recover_finals(&self) -> bool {
        matches!(
            self.lifecycle,
            Lifecycle::Starting
                | Lifecycle::Listening
                | Lifecycle::Stopping
                | Lifecycle::Interrupted
                | Lifecycle::Failed
        )
    }

    /// Both supported note syntaxes keep session metadata out of rendered prose.
    pub fn anchor_line(&self) -> String {
        if self.asciidoc {
            format!("// {}", self.anchor)
        } else {
            self.anchor.clone()
        }
    }

    pub fn source_prefix(&self) -> Result<String, String> {
        if self.retention == Retention::Retained {
            let target = publication::capture_target(self)?;
            Ok(if self.asciidoc {
                format!("\nimage::{target}[Dictation audio]\n")
            } else {
                format!("\n![Dictation audio]({target})\n")
            })
        } else {
            Ok(if self.asciidoc {
                "\n// Dictation: original audio is not retained.\n"
            } else {
                "\n<!-- Dictation: original audio is not retained. -->\n"
            }
            .to_owned())
        }
    }

    /// Fence delivery before stopping a device or waiting for a backend.
    pub fn fence(&mut self, lifecycle: Lifecycle, reason: impl Into<String>) {
        self.lifecycle = lifecycle;
        self.provisional = None;
        self.last_error = Some(reason.into());
    }

    /// Account for the recorder's outcome before publishing or recovering
    /// timed audio. The caller must persist a refusal as well as a success.
    pub fn finish_capture(
        &mut self,
        outcome: Result<super::audio::Recorded, String>,
    ) -> Result<(), String> {
        let result = outcome.and_then(|recorded| {
            self.captured_frames = self.captured_frames.max(recorded.frames()?);
            recorded.check_clock()?;
            if recorded.is_cut_short && self.lifecycle == Lifecycle::Complete {
                self.fence(
                    Lifecycle::Interrupted,
                    "capture ended before Stop; only durable finals were inserted",
                );
            }
            Ok(())
        });
        if let Err(reason) = &result {
            self.audio_has_gaps = true;
            self.original_available = false;
            self.original_unavailable_reason =
                Some(format!("original time cannot be established: {reason}"));
            if !matches!(
                self.lifecycle,
                Lifecycle::Cancelled | Lifecycle::TargetClosed
            ) {
                self.fence(Lifecycle::Interrupted, reason.as_str());
            }
        }
        result
    }

    /// Replace the current partial hypothesis, or clear it when text is empty.
    pub fn revise(
        &mut self,
        sequence: u64,
        text: String,
        start_frame: u64,
        end_frame: u64,
        latency_ms: u64,
    ) -> Result<bool, String> {
        if !self.accepts_output() || sequence != self.next_sequence {
            return Ok(false);
        }
        if text.len() > MAX_UTTERANCE_BYTES || text.contains('\0') {
            return Err("dictation hypothesis exceeds its text bound".to_owned());
        }
        if end_frame < start_frame {
            return Err("dictation hypothesis has a reversed audio interval".to_owned());
        }
        if text.trim().is_empty() {
            let has_changed = self.provisional.take().is_some();
            return Ok(has_changed);
        }
        let provisional = Provisional {
            id: utterance_id(&self.session_id, sequence),
            sequence,
            text,
            start_frame,
            end_frame,
        };
        let has_changed = self.provisional.as_ref() != Some(&provisional);
        if self.first_provisional_ms.is_none() {
            self.first_provisional_ms = Some(latency_ms);
        }
        self.provisional = Some(provisional);
        Ok(has_changed)
    }

    /// Accept one final result once; an identical replay is acknowledged but
    /// never creates another edit. An empty final only ends a silent stretch:
    /// it clears the provisional line and is not an utterance, because the
    /// online server keeps that segment number for the next utterance; its
    /// start bounds where that next utterance's retained interval begins.
    pub fn finalize(
        &mut self,
        sequence: u64,
        text: String,
        start_frame: u64,
        end_frame: u64,
        latency_ms: u64,
    ) -> Result<bool, String> {
        if !self.accepts_output() {
            return Ok(false);
        }
        let text = text.trim().to_owned();
        if text.is_empty() && sequence >= self.next_sequence {
            self.provisional = None;
            self.silence_start_frame = Some(start_frame);
            return Ok(false);
        }
        if sequence < self.next_sequence {
            let prior = usize::try_from(sequence)
                .ok()
                .and_then(|index| self.finalized.get(index));
            return match prior {
                Some(prior)
                    if prior.id == utterance_id(&self.session_id, sequence)
                        && prior.text == text
                        && prior.start_frame == start_frame =>
                {
                    Ok(false)
                }
                Some(_) => Err("a finalized dictation sequence changed on replay".to_owned()),
                None => Err("dictation sequence history is incomplete".to_owned()),
            };
        }
        if sequence != self.next_sequence {
            return Err("dictation backend skipped an utterance sequence".to_owned());
        }
        if self.finalized.len() >= MAX_UTTERANCES {
            return Err("dictation session reached its utterance bound".to_owned());
        }
        if text.len() > MAX_UTTERANCE_BYTES || text.contains('\0') {
            return Err("final dictation text exceeds its bound".to_owned());
        }
        let finalized_bytes = self
            .finalized_bytes
            .checked_add(text.len())
            .filter(|bytes| *bytes <= MAX_FINAL_TEXT_BYTES)
            .ok_or("dictation session reached its finalized text bound")?;
        if end_frame <= start_frame {
            return Err("final dictation text has no valid audio interval".to_owned());
        }
        if self
            .finalized
            .last()
            .is_some_and(|prior| start_frame < prior.start_frame)
        {
            return Err("dictation final moved backwards on the original clock".to_owned());
        }
        let source_start_frame = self
            .silence_start_frame
            .map_or(start_frame, |silence| silence.min(start_frame));
        self.finalized.push(Utterance {
            id: utterance_id(&self.session_id, sequence),
            sequence,
            text,
            start_frame,
            source_start_frame,
            end_frame,
        });
        self.next_sequence = self
            .next_sequence
            .checked_add(1)
            .ok_or("dictation sequence overflow")?;
        self.provisional = None;
        self.silence_start_frame = None;
        self.finalized_bytes = finalized_bytes;
        self.stable_latencies_ms.push(latency_ms);
        self.captured_frames = self.captured_frames.max(end_frame);
        Ok(true)
    }

    /// Validate a journal loaded after process restart before using its paths
    /// or replaying any text.
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1
            || !valid_session_id(&self.session_id)
            || self.anchor != anchor_marker(&self.session_id)
            || self.target_document.is_empty()
            || self.target_scope.is_empty()
            || !(8000..=192_000).contains(&self.sample_rate)
            || !(1..=8).contains(&self.channels)
            || self.selection.len() > MAX_UTTERANCE_BYTES
        {
            return Err("dictation journal identity is invalid".to_owned());
        }
        if self.finalized.len() > MAX_UTTERANCES
            || self.finalized.len() as u64 != self.next_sequence
            || self.stable_latencies_ms.len() != self.finalized.len()
            || self.finalized_bytes > MAX_FINAL_TEXT_BYTES
            || self.finalized.iter().map(|u| u.text.len()).sum::<usize>() != self.finalized_bytes
            || self
                .delivered
                .iter()
                .any(|sequence| *sequence >= self.next_sequence)
            || self.expected_source_digest.len() != 64 && !self.expected_source_digest.is_empty()
            || self.audio_has_gaps && self.original_available
            || self.original_available
                && (self.retention != Retention::Retained
                    || self.capture.is_none()
                    || self.audio_digest.is_none())
        {
            return Err("dictation journal exceeds its sequence bound".to_owned());
        }
        for (index, utterance) in self.finalized.iter().enumerate() {
            let sequence = u64::try_from(index).map_err(|error| error.to_string())?;
            if utterance.sequence != sequence
                || utterance.id != utterance_id(&self.session_id, sequence)
                || utterance.text.len() > MAX_UTTERANCE_BYTES
                || utterance.text.contains('\0')
                || utterance.end_frame <= utterance.start_frame
                || utterance.source_start_frame > utterance.start_frame
                || utterance.end_frame > self.captured_frames
                || index > 0 && utterance.start_frame < self.finalized[index - 1].start_frame
                || index > 0
                    && utterance.source_start_frame < self.finalized[index - 1].source_start_frame
            {
                return Err("dictation journal contains a noncanonical utterance".to_owned());
            }
        }
        if self
            .silence_start_frame
            .is_some_and(|silence| silence > self.captured_frames)
        {
            return Err("dictation journal's silent segment lies beyond its capture".to_owned());
        }
        if let Some(provisional) = &self.provisional
            && (provisional.sequence != self.next_sequence
                || provisional.id != utterance_id(&self.session_id, self.next_sequence)
                || provisional.text.len() > MAX_UTTERANCE_BYTES
                || provisional.end_frame < provisional.start_frame)
        {
            return Err("dictation journal contains an invalid hypothesis".to_owned());
        }
        Ok(())
    }
}

/// A text edit that replaces the live anchor with a finalized utterance and
/// a durable receipt, preserving the anchor for the next result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Insertion {
    pub start: usize,
    pub end: usize,
    pub replacement: String,
}

/// Put the hidden insertion anchor after the captured selection without
/// replacing any selected note text.
// `offset` indexes the in-memory note source; usize is the slicing type.
#[allow(unknown_lints, usize_in_public_api)]
pub fn place_anchor(source: &str, offset: usize, session_id: &str) -> Result<Insertion, String> {
    if !valid_session_id(session_id) || offset > source.len() || !source.is_char_boundary(offset) {
        return Err("dictation insertion point is invalid".to_owned());
    }
    let marker = anchor_marker(session_id);
    Ok(Insertion {
        start: offset,
        end: offset,
        replacement: marker,
    })
}

/// Locate the session anchor and produce a single replacement for a new final.
pub fn finalized_insertion(
    source: &str,
    session_id: &str,
    sequence: u64,
    text: &str,
) -> Result<Option<Insertion>, String> {
    if !valid_session_id(session_id)
        || text.len() > MAX_UTTERANCE_BYTES
        || text.contains('\0')
        || text.contains("<!--mneme-dictation")
    {
        return Err("dictation insertion is outside its identity or text bound".to_owned());
    }
    let receipt = receipt_marker(session_id, sequence);
    if source.matches(&receipt).count() == 1 {
        return Ok(None);
    }
    if source.contains(&receipt) {
        return Err("dictation delivery receipt is ambiguous".to_owned());
    }
    let marker = anchor_marker(session_id);
    let Some(start) = source.find(&marker) else {
        return Err("the protected dictation insertion point was removed".to_owned());
    };
    if source[start.saturating_add(marker.len())..].contains(&marker) {
        return Err("the protected dictation insertion point is ambiguous".to_owned());
    }
    if text.trim().is_empty() {
        return Err("an empty dictation result cannot be inserted".to_owned());
    }
    let after = start.saturating_add(marker.len());
    let is_comment = start >= 3
        && source.get(start - 3..start) == Some("// ")
        && (start == 3 || source[..start - 3].ends_with('\n'));
    let start = if is_comment { start - 3 } else { start };
    let prefix = if is_comment { "// " } else { "" };
    Ok(Some(Insertion {
        start,
        end: after,
        replacement: format!("{}\n{prefix}{}\n{prefix}{marker}", text.trim(), receipt),
    }))
}

/// Remove the active insertion anchor after stop or cancellation.
pub fn remove_anchor(source: &str, session_id: &str) -> Result<Option<Insertion>, String> {
    if !valid_session_id(session_id) {
        return Err("invalid dictation session identity".to_owned());
    }
    let marker = anchor_marker(session_id);
    let Some(start) = source.find(&marker) else {
        return Ok(None);
    };
    if source[start.saturating_add(marker.len())..].contains(&marker) {
        return Err("the protected dictation insertion point is ambiguous".to_owned());
    }
    Ok(Some(Insertion {
        start,
        end: start.saturating_add(marker.len()),
        replacement: String::new(),
    }))
}

/// A stable hidden source anchor belonging to one session.
pub fn anchor_marker(session_id: &str) -> String {
    format!("<!--mneme-dictation-anchor:{session_id}-->")
}

/// A durable hidden receipt for one final utterance.
pub fn receipt_marker(session_id: &str, sequence: u64) -> String {
    format!("<!--mneme-dictation:{session_id}:{sequence}-->")
}

/// Stable utterance id derived only from session identity and sequence.
pub fn utterance_id(session_id: &str, sequence: u64) -> String {
    format!("{session_id}:{sequence}")
}

fn valid_session_id(session_id: &str) -> bool {
    session_id.len() == 32
        && session_id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Source identity is checked before each final, not only at session start.
pub fn source_digest(source: &str) -> String {
    mneme_core::ContentDigest::of_source_bytes(source.as_bytes()).to_hex()
}

/// Delivery is an append-only draft edit. A receipt already present is enough
/// to acknowledge uncertain delivery, even if a person corrected its words.
pub fn delivery(
    journal: &Journal,
    source: &str,
    sequence: u64,
    generation: u64,
) -> Result<Option<Insertion>, String> {
    if !journal.accepts_output() || generation != journal.generation {
        return Err("dictation target is stopped or its eligibility changed".to_owned());
    }
    recovery_delivery(journal, source, sequence, generation)
}

/// Recovery does not change the session lifecycle to Listening. A receipt
/// acknowledges uncertain delivery even after a person corrected the words.
pub fn recovery_delivery(
    journal: &Journal,
    source: &str,
    sequence: u64,
    generation: u64,
) -> Result<Option<Insertion>, String> {
    if !journal.may_recover_finals() || generation != journal.generation {
        return Err("dictation session is closed or its eligibility changed".to_owned());
    }
    let utterance = journal
        .finalized
        .get(usize::try_from(sequence).map_err(|e| e.to_string())?)
        .ok_or("dictation final is not durable")?;
    let receipts = source
        .matches(&receipt_marker(&journal.session_id, sequence))
        .count();
    if receipts > 1 {
        return Err("dictation delivery receipt is ambiguous".to_owned());
    }
    if receipts == 1 || journal.delivered.contains(&sequence) {
        return Ok(None);
    }
    if source_digest(source) != journal.expected_source_digest {
        return Err("the dictation draft was edited; automatic insertion is fenced".to_owned());
    }
    if utterance.text.is_empty() {
        return Ok(None);
    }
    finalized_insertion(source, &journal.session_id, sequence, &utterance.text)
}
