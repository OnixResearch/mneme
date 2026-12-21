//! Durable voice-note speaker diarization persistence, speaker-to-Entity
//! binding, in-place turn correction, and meeting-memory proposal extraction.
//!
//! Diarization metadata is persisted as a derived `SourceRevision` record
//! (`Acquisition::Derived`, `derived_from = Some(capture)`) pinned to the exact
//! audio capture revision. Edits (Entity bindings, speaker reassignments, and
//! in-place turn text corrections) commit new revisions while preserving the
//! raw audio original, the machine transcript, and the immutable machine
//! diarization snapshot.
//!
//! Extracted meeting records (action items, decisions, and speaker-attributed
//! claims) are committed strictly as `Lifecycle::Proposed` assertions backed by
//! `Evidence` pinned to exact `(audio_source_revision, start_tick, end_tick)`
//! spans and ancestry-linked to both the audio capture and the embedding voice
//! note so scope isolation and forgetting barriers propagate natively.

use crate::model::audio::diarization::{
    DIARIZATION_VERSION, Diarization, DiarizationConfig, TimedSegment, diarize_audio_bytes,
};
use crate::model::audio::meetings::{
    AudioSpanPin, MEETING_EXTRACTOR_MODEL, MEETING_EXTRACTOR_PROMPT, MeetingRecordKind,
    extract_proposals, parse_audio_span_anchor,
};

const DIARIZATION_BACKEND: &str = "mneme-voice-diarization";
const DIARIZATION_MEDIA_TYPE: &str = "application/vnd.mneme.voice-diarization+json";
const VOICE_SPEAKER_ENTITY_TYPE: &str = "voice-speaker";
const RESEARCH_ENTITY_TYPE: &str = "research-investigation";
const MAX_DIARIZATION_JSON_BYTES: usize = 4 * 1024 * 1024;
const MAX_ENTITY_CANDIDATES: usize = 64;

/// A persisted diarization record pinned to one exact audio capture revision.
#[derive(Clone, Debug, PartialEq)]
pub struct PersistedDiarization {
    /// Source pin of the derived diarization metadata record itself.
    pub pin: mneme_core::SourcePin,
    /// Decoded diarization payload (clusters, active turns, and machine original).
    pub diarization: Diarization,
}

/// An in-scope workspace `Entity` that a speaker cluster can be bound to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpeakerEntityCandidate {
    pub record_id: mneme_core::RecordId,
    pub label: String,
    pub entity_type: Option<String>,
    pub aliases: Vec<String>,
}

/// One committed meeting-memory proposal read back from the workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommittedMeetingProposal {
    pub assertion_id: mneme_core::RecordId,
    pub evidence_id: mneme_core::RecordId,
    pub kind: MeetingRecordKind,
    pub subject: mneme_core::RecordId,
    pub subject_label: String,
    pub value: String,
    pub lifecycle: mneme_core::Lifecycle,
    pub audio_source: mneme_core::RecordId,
    pub audio_span: AudioSpanPin,
    pub evidence_anchor: String,
}

/// Outcome of extracting and committing meeting-memory proposals for a capture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtractedMeetingProposals {
    pub committed: u32,
    pub existing: u32,
    pub proposals: Vec<CommittedMeetingProposal>,
}

/// Deterministic `RecordId` of the derived diarization source for `capture`.
pub fn diarization_record_id(
    capture: mneme_core::SourcePin,
) -> Result<mneme_core::RecordId, crate::model::UiError> {
    let seed = format!(
        "voice-diarization:{}:{}",
        capture.source().to_hex(),
        capture.revision().to_hex()
    );
    Ok(derived_record_id(&seed))
}

fn derived_record_id(seed: &str) -> mneme_core::RecordId {
    let digest = mneme_core::ContentDigest::of_source_bytes(seed.as_bytes());
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest.as_bytes()[..16]);
    mneme_core::RecordId::from_bytes(bytes)
}

fn derived_revision_id(seed: &str) -> mneme_core::RevisionId {
    let digest = mneme_core::ContentDigest::of_source_bytes(seed.as_bytes());
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest.as_bytes()[16..32]);
    mneme_core::RevisionId::from_bytes(bytes)
}

impl crate::notes::Vault {
    /// List in-scope workspace `Entity` candidates matching `filter` across
    /// canonical labels, entity aliases, note aliases, and exact record ids.
    pub fn speaker_entity_candidates(
        &self,
        filter: &str,
    ) -> Result<Vec<SpeakerEntityCandidate>, crate::model::UiError> {
        self.collect_speaker_entity_candidates(filter, Some(MAX_ENTITY_CANDIDATES))
    }

    fn collect_speaker_entity_candidates(
        &self,
        filter: &str,
        limit: Option<usize>,
    ) -> Result<Vec<SpeakerEntityCandidate>, crate::model::UiError> {
        let note_aliases = collect_note_aliases(self);
        let mut workspace = self.open_workspace_handle()?;
        let view =
            mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
        let normalized_filter = mneme_notes::linking::normalize(filter.trim());
        let exact_id = mneme_core::RecordId::from_hex(filter.trim()).ok();

        let mut candidates = Vec::new();
        for record in &view.snapshot().records {
            if record.scope != *self.scope() || record.kind != mneme_core::RecordKind::Entity {
                continue;
            }
            if is_forgotten(&view, record) {
                continue;
            }
            let entity_type = record
                .payload
                .get("entity-type")
                .and_then(mneme_core::Value::as_symbol)
                .map(|symbol| symbol.as_str().to_owned());
            let is_internal = matches!(
                entity_type.as_deref(),
                Some(RESEARCH_ENTITY_TYPE | VOICE_SPEAKER_ENTITY_TYPE)
            );
            if is_internal && exact_id != Some(record.record_id) {
                continue;
            }
            let Some(label) = record
                .payload
                .get("label")
                .and_then(mneme_core::Value::as_string)
                .filter(|label| !label.trim().is_empty())
                .map(str::to_owned)
            else {
                continue;
            };
            let aliases = entity_aliases(record, &label, &note_aliases);
            let matches = normalized_filter.is_empty()
                || exact_id == Some(record.record_id)
                || mneme_notes::linking::normalize(&label).contains(&normalized_filter)
                || aliases.iter().any(|alias| {
                    mneme_notes::linking::normalize(alias).contains(&normalized_filter)
                });
            if matches {
                candidates.push(SpeakerEntityCandidate {
                    record_id: record.record_id,
                    label,
                    entity_type,
                    aliases,
                });
            }
        }
        candidates.sort_by(|left, right| {
            left.label
                .to_ascii_lowercase()
                .cmp(&right.label.to_ascii_lowercase())
                .then_with(|| left.record_id.cmp(&right.record_id))
        });
        if let Some(max_items) = limit {
            candidates.truncate(max_items);
        }
        Ok(candidates)
    }

    /// Resolve a single in-scope `Entity` by exact hex id, exact normalized
    /// label, or exact normalized alias (untruncated across the full scope).
    pub fn resolve_speaker_entity(
        &self,
        query: &str,
    ) -> Result<SpeakerEntityCandidate, crate::model::UiError> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Err(crate::model::UiError::State(
                "enter an entity name, alias, or record id".to_owned(),
            ));
        }
        let candidates = self.collect_speaker_entity_candidates(trimmed, None)?;
        if let Ok(exact_id) = mneme_core::RecordId::from_hex(trimmed)
            && let Some(found) = candidates
                .iter()
                .find(|candidate| candidate.record_id == exact_id)
        {
            return Ok(found.clone());
        }
        let normalized = mneme_notes::linking::normalize(trimmed);
        let exact: Vec<SpeakerEntityCandidate> = candidates
            .into_iter()
            .filter(|candidate| {
                mneme_notes::linking::normalize(&candidate.label) == normalized
                    || candidate
                        .aliases
                        .iter()
                        .any(|alias| mneme_notes::linking::normalize(alias) == normalized)
            })
            .collect();
        match exact.as_slice() {
            [single] => Ok(single.clone()),
            [] => Err(crate::model::UiError::State(format!(
                "no entity in this scope matches `{trimmed}`"
            ))),
            _ => Err(crate::model::UiError::Conflict(format!(
                "more than one entity matches `{trimmed}`; specify its record id"
            ))),
        }
    }

    /// Run opt-in local deterministic speaker diarization for `capture` over its
    /// retained PCM audio and selected timed recognition segments, then persist
    /// the diarization metadata as a derived source pinned to `capture`.
    pub fn diarize_audio_capture(
        &self,
        capture: mneme_core::SourcePin,
        config: DiarizationConfig,
    ) -> Result<PersistedDiarization, crate::model::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let base = workspace.current_revision()?;
        let note_pin = find_note_source_for_capture(&mut workspace, self.scope(), capture)?;
        let suppressions = workspace.active_suppressions()?;
        if is_capture_or_note_forgotten(&suppressions, capture, note_pin) {
            return Err(crate::model::UiError::Denied);
        }

        let (original_bytes, timed_segments, existing_prev, existing_bindings) = {
            let view =
                mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
            let source = view
                .source_at(capture.source(), capture.revision())
                .map_err(|_| crate::model::UiError::Denied)?;
            if source.record.scope != *self.scope() || is_forgotten(&view, &source.record) {
                return Err(crate::model::UiError::Denied);
            }
            let Some(mneme_core::MediaExtent::Audio { .. }) = source.media_extent else {
                return Err(crate::model::UiError::State(
                    "only an audio capture can be diarized".to_owned(),
                ));
            };
            let bytes = match view.source_status_for(&source)? {
                mneme_memory::SourceStatus::Retained(bytes) => bytes,
                _ => {
                    return Err(crate::model::UiError::State(
                        "the audio original is not retained".to_owned(),
                    ));
                }
            };
            let segments = collect_timed_segments(&view, self.scope(), capture)?;
            let mut prev = read_persisted_from_view(&view, self.scope(), capture)?;
            if let Some(existing) = prev.as_mut() {
                strip_forgotten_speaker_bindings(&view, self.scope(), &mut existing.diarization);
            }
            let prev_rev = prev.as_ref().map(|item| item.pin.revision());
            let prev_bindings: std::collections::BTreeMap<
                String,
                crate::model::audio::diarization::SpeakerEntityBinding,
            > = prev
                .as_ref()
                .map(|item| {
                    item.diarization
                        .speakers
                        .iter()
                        .filter_map(|speaker| {
                            speaker
                                .entity
                                .clone()
                                .map(|binding| (speaker.speaker_id.clone(), binding))
                        })
                        .collect()
                })
                .unwrap_or_default();
            (bytes, segments, prev_rev, prev_bindings)
        };

        let mut diarization =
            diarize_audio_bytes(&original_bytes, capture, note_pin, &timed_segments, config)
                .map_err(crate::model::UiError::State)?;

        // Preserve valid existing Entity bindings across re-diarization when matching speaker ids remain.
        for speaker in &mut diarization.speakers {
            if let Some(binding) = existing_bindings.get(&speaker.speaker_id) {
                speaker.entity = Some(binding.clone());
            }
        }

        self.commit_diarization(&mut workspace, capture, diarization, existing_prev, base)
    }

    /// Read the persisted diarization for `capture`, enforcing scope isolation
    /// and forgetting barriers on both the audio capture and its embedding note.
    pub fn read_diarization(
        &self,
        capture: mneme_core::SourcePin,
    ) -> Result<Option<PersistedDiarization>, crate::model::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let suppressions = workspace.active_suppressions()?;
        let view =
            mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
        let source = view
            .source_at(capture.source(), capture.revision())
            .map_err(|_| crate::model::UiError::Denied)?;
        if source.record.scope != *self.scope() || is_forgotten(&view, &source.record) {
            return Err(crate::model::UiError::Denied);
        }
        let Some(mut persisted) = read_persisted_from_view(&view, self.scope(), capture)? else {
            return Ok(None);
        };
        if is_capture_or_note_forgotten(&suppressions, capture, persisted.diarization.note_pin()) {
            return Err(crate::model::UiError::Denied);
        }
        strip_forgotten_speaker_bindings(&view, self.scope(), &mut persisted.diarization);
        // Synchronize active turn text with any newer human corrections on the
        // transcript while keeping `machine_text` and `machine_original` intact.
        if let Ok(latest_segments) = collect_timed_segments(&view, self.scope(), capture) {
            sync_turn_texts(&mut persisted.diarization, &latest_segments);
        }
        Ok(Some(persisted))
    }

    /// Bind a speaker cluster (`speaker-1`, ...) on `capture` to a canonical
    /// in-scope Mneme `Entity`, committing a new diarization revision without
    /// mutating raw audio or `machine_original`.
    pub fn bind_speaker_entity(
        &self,
        capture: mneme_core::SourcePin,
        speaker_id: &str,
        entity_id: mneme_core::RecordId,
    ) -> Result<PersistedDiarization, crate::model::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let base = workspace.current_revision()?;
        let suppressions = workspace.active_suppressions()?;
        let (mut persisted, entity_label) = {
            let view =
                mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
            let persisted = require_persisted(&view, &suppressions, self.scope(), capture)?;
            let entity = view
                .record(entity_id)
                .map_err(|_| crate::model::UiError::Denied)?;
            if entity.scope != *self.scope()
                || entity.kind != mneme_core::RecordKind::Entity
                || is_forgotten(&view, entity)
            {
                return Err(crate::model::UiError::Denied);
            }
            let label = entity
                .payload
                .get("label")
                .and_then(mneme_core::Value::as_string)
                .filter(|label| !label.trim().is_empty())
                .ok_or_else(|| {
                    crate::model::UiError::State("entity has no display label".to_owned())
                })?
                .to_owned();
            (persisted, label)
        };
        persisted
            .diarization
            .bind_speaker(speaker_id, entity_id, entity_label)
            .map_err(crate::model::UiError::State)?;
        let prev = Some(persisted.pin.revision());
        self.commit_diarization(&mut workspace, capture, persisted.diarization, prev, base)
    }

    /// Resolve a workspace `Entity` by name, alias, or hex id and bind it to `speaker_id`.
    pub fn bind_speaker_by_query(
        &self,
        capture: mneme_core::SourcePin,
        speaker_id: &str,
        query: &str,
    ) -> Result<PersistedDiarization, crate::model::UiError> {
        let candidate = self.resolve_speaker_entity(query)?;
        self.bind_speaker_entity(capture, speaker_id, candidate.record_id)
    }

    /// Remove any `Entity` binding from `speaker_id` on `capture`.
    pub fn unbind_speaker_entity(
        &self,
        capture: mneme_core::SourcePin,
        speaker_id: &str,
    ) -> Result<PersistedDiarization, crate::model::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let base = workspace.current_revision()?;
        let suppressions = workspace.active_suppressions()?;
        let mut persisted = {
            let view =
                mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
            require_persisted(&view, &suppressions, self.scope(), capture)?
        };
        persisted
            .diarization
            .unbind_speaker(speaker_id)
            .map_err(crate::model::UiError::State)?;
        let prev = Some(persisted.pin.revision());
        self.commit_diarization(&mut workspace, capture, persisted.diarization, prev, base)
    }

    /// Reassign one turn in-place to `target_speaker_id`, preserving raw audio
    /// and the immutable `machine_speaker_id` / `machine_original`.
    pub fn reassign_turn_speaker(
        &self,
        capture: mneme_core::SourcePin,
        turn_index: u32,
        target_speaker_id: &str,
    ) -> Result<PersistedDiarization, crate::model::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let base = workspace.current_revision()?;
        let suppressions = workspace.active_suppressions()?;
        let mut persisted = {
            let view =
                mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
            require_persisted(&view, &suppressions, self.scope(), capture)?
        };
        persisted
            .diarization
            .reassign_turn_speaker(turn_index, target_speaker_id)
            .map_err(crate::model::UiError::State)?;
        let prev = Some(persisted.pin.revision());
        self.commit_diarization(&mut workspace, capture, persisted.diarization, prev, base)
    }

    /// Correct a diarized turn's transcript text in-place. When the turn aligns
    /// to a recognized segment, this commits a durable `Acquisition::Corrected`
    /// text revision (preserving the immutable `Acquisition::MachineRecognized`
    /// original and exact tick alignment) and updates the diarization metadata.
    pub fn correct_diarized_turn_text(
        &self,
        capture: mneme_core::SourcePin,
        turn_index: u32,
        replacement: &str,
    ) -> Result<PersistedDiarization, crate::model::UiError> {
        let trimmed = replacement.trim();
        if trimmed.is_empty() {
            return Err(crate::model::UiError::State(
                "corrected turn text must not be empty".to_owned(),
            ));
        }
        let current = self.read_diarization(capture)?.ok_or_else(|| {
            crate::model::UiError::State("audio capture has not been diarized yet".to_owned())
        })?;
        let turn = current
            .diarization
            .turns
            .iter()
            .find(|turn| turn.turn_index == turn_index)
            .cloned()
            .ok_or_else(|| {
                crate::model::UiError::State(format!("unknown turn index {turn_index}"))
            })?;

        // Apply the durable segment correction on the underlying recognized text when linked.
        if let (Some(text_pin), Some(span)) = (turn.text_pin(), turn.text_span()) {
            let segment_pos = usize::try_from(turn.segment_index)
                .map_err(|error| crate::model::UiError::State(error.to_string()))?;
            let edit = crate::model::media::SegmentEdit {
                capture,
                text: text_pin,
                segment: segment_pos,
                span,
                replacement: trimmed.to_owned(),
            };
            self.correct_recognized_segment(&edit)?;
        }

        // Now commit a new diarization revision recording the corrected text
        // and updated text pin/span while preserving `machine_text` intact.
        let mut workspace = self.open_workspace_handle()?;
        let base = workspace.current_revision()?;
        let suppressions = workspace.active_suppressions()?;
        let (mut persisted, updated_pin_span) = {
            let view =
                mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
            let persisted = require_persisted(&view, &suppressions, self.scope(), capture)?;
            let updated = collect_timed_segments(&view, self.scope(), capture)
                .ok()
                .and_then(|segments| {
                    segments.into_iter().find(|seg| {
                        seg.start_tick == turn.start_tick
                            && seg.end_tick == turn.end_tick
                            && seg.channel == turn.channel
                    })
                })
                .map(|seg| (seg.text_source, seg.text_span));
            (persisted, updated)
        };
        let (new_pin, new_span) = updated_pin_span.unwrap_or((turn.text_pin(), turn.text_span()));
        persisted
            .diarization
            .apply_turn_text_correction(turn_index, trimmed.to_owned(), new_pin, new_span)
            .map_err(crate::model::UiError::State)?;
        let prev = Some(persisted.pin.revision());
        self.commit_diarization(&mut workspace, capture, persisted.diarization, prev, base)
    }

    /// Extract structured meeting-memory proposals (action items, decisions,
    /// and speaker-attributed claims) from a completed diarization and commit
    /// them into the workspace Inbox as strictly `Lifecycle::Proposed` assertions
    /// backed by audio-span `Evidence` pinned to `(audio_source_revision, start_tick, end_tick)`.
    pub fn extract_meeting_proposals(
        &self,
        capture: mneme_core::SourcePin,
    ) -> Result<ExtractedMeetingProposals, crate::model::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let base = workspace.current_revision()?;
        let note_pin = find_note_source_for_capture(&mut workspace, self.scope(), capture)?;
        let suppressions = workspace.active_suppressions()?;
        let persisted = {
            let view =
                mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
            require_persisted(&view, &suppressions, self.scope(), capture)?
        };
        let effective_note_pin = persisted.diarization.note_pin().or(note_pin);
        if is_capture_or_note_forgotten(&suppressions, capture, effective_note_pin) {
            return Err(crate::model::UiError::Denied);
        }

        let drafts =
            extract_proposals(&persisted.diarization).map_err(crate::model::UiError::State)?;
        if drafts.is_empty() {
            return Ok(ExtractedMeetingProposals {
                committed: 0,
                existing: 0,
                proposals: Vec::new(),
            });
        }

        let (records_to_commit, existing_count, committed_count, batch_key) = {
            let view =
                mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
            build_proposal_batch(
                &view,
                self.scope(),
                capture,
                persisted.pin,
                effective_note_pin,
                &drafts,
            )?
        };

        if !records_to_commit.is_empty() {
            mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
                .commit_at_base(
                    mneme_memory::Batch {
                        actor: super::RECOGNITION_ACTOR.to_owned(),
                        scope: self.scope().clone(),
                        idempotency_key: batch_key,
                        records: records_to_commit,
                        source_blobs: Vec::new(),
                        publications: Vec::new(),
                    },
                    base,
                )?;
        }

        let proposals = self.meeting_proposals_for_capture(capture)?;
        Ok(ExtractedMeetingProposals {
            committed: committed_count,
            existing: existing_count,
            proposals,
        })
    }

    /// Read all active, non-suppressed `Lifecycle::Proposed` meeting-memory
    /// proposals in `self.scope()` backed by audio-span evidence on `capture`.
    pub fn meeting_proposals_for_capture(
        &self,
        capture: mneme_core::SourcePin,
    ) -> Result<Vec<CommittedMeetingProposal>, crate::model::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let note_pin = find_note_source_for_capture(&mut workspace, self.scope(), capture)?;
        let suppressions = workspace.active_suppressions()?;
        let view =
            mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
        let Ok(source) = view.source_at(capture.source(), capture.revision()) else {
            return Ok(Vec::new());
        };
        if source.record.scope != *self.scope() || is_forgotten(&view, &source.record) {
            return Ok(Vec::new());
        }
        let effective_note_pin = read_persisted_from_view(&view, self.scope(), capture)?
            .and_then(|persisted| persisted.diarization.note_pin())
            .or(note_pin);
        if is_capture_or_note_forgotten(&suppressions, capture, effective_note_pin) {
            return Ok(Vec::new());
        }

        let entity_labels: std::collections::BTreeMap<mneme_core::RecordId, String> = view
            .snapshot()
            .records
            .iter()
            .filter(|record| {
                record.scope == *self.scope()
                    && record.kind == mneme_core::RecordKind::Entity
                    && !is_forgotten(&view, record)
            })
            .filter_map(|record| {
                let label = record
                    .payload
                    .get("label")
                    .and_then(mneme_core::Value::as_string)?;
                Some((record.record_id, label.to_owned()))
            })
            .collect();

        let evidences: std::collections::BTreeMap<
            mneme_core::RecordId,
            mneme_memory::EvidenceView,
        > = view
            .snapshot()
            .records
            .iter()
            .filter(|record| {
                record.scope == *self.scope()
                    && record.kind == mneme_core::RecordKind::Evidence
                    && !is_forgotten(&view, record)
            })
            .filter_map(|record| {
                let ev = mneme_memory::EvidenceView::parse(record.clone()).ok()?;
                Some((record.record_id, ev))
            })
            .collect();

        let mut results = Vec::new();
        for record in &view.snapshot().records {
            if record.scope != *self.scope()
                || record.kind != mneme_core::RecordKind::Assertion
                || is_forgotten(&view, record)
            {
                continue;
            }
            let Ok(assertion) = mneme_memory::AssertionView::parse(record.clone()) else {
                continue;
            };
            if assertion.lifecycle != mneme_core::Lifecycle::Proposed {
                continue;
            }
            let Some(kind) = MeetingRecordKind::from_predicate(&assertion.predicate) else {
                continue;
            };
            for evidence_id in &assertion.evidence {
                let Some(evidence) = evidences.get(evidence_id) else {
                    continue;
                };
                if evidence.source != capture.source() {
                    continue;
                }
                let Some(anchor) = evidence.anchor.as_deref() else {
                    continue;
                };
                let Some(audio_span) = parse_audio_span_anchor(anchor) else {
                    continue;
                };
                if audio_span.audio_revision != capture.revision() {
                    continue;
                }
                results.push(CommittedMeetingProposal {
                    assertion_id: assertion.record.record_id,
                    evidence_id: *evidence_id,
                    kind,
                    subject: assertion.subject,
                    subject_label: entity_labels
                        .get(&assertion.subject)
                        .cloned()
                        .unwrap_or_else(|| "an unnamed entity".to_owned()),
                    value: mneme_core::text::render(&assertion.value),
                    lifecycle: assertion.lifecycle,
                    audio_source: capture.source(),
                    audio_span,
                    evidence_anchor: anchor.to_owned(),
                });
                break;
            }
        }
        results.sort_by(|left, right| {
            left.audio_span
                .start_tick
                .cmp(&right.audio_span.start_tick)
                .then_with(|| left.audio_span.end_tick.cmp(&right.audio_span.end_tick))
                .then_with(|| left.kind.cmp(&right.kind))
                .then_with(|| left.assertion_id.cmp(&right.assertion_id))
        });
        Ok(results)
    }

    fn commit_diarization(
        &self,
        workspace: &mut mneme_store::Workspace,
        capture: mneme_core::SourcePin,
        diarization: Diarization,
        predecessor: Option<mneme_core::RevisionId>,
        base: mneme_core::WorkspaceRevisionId,
    ) -> Result<PersistedDiarization, crate::model::UiError> {
        let json = serde_json::to_vec(&diarization)?;
        if json.len() > MAX_DIARIZATION_JSON_BYTES {
            return Err(crate::model::UiError::State(
                "diarization metadata exceeds the size bound".to_owned(),
            ));
        }
        let record_id = diarization_record_id(capture)?;
        let digest_hex = mneme_core::ContentDigest::of_source_bytes(&json).to_hex();
        let prev_hex = predecessor.map_or_else(|| "root".to_owned(), |rev| rev.to_hex());
        let seed = format!(
            "voice-diarization-rev:{}:{}:{prev_hex}:{digest_hex}",
            capture.source().to_hex(),
            capture.revision().to_hex(),
        );
        let revision_id = derived_revision_id(&seed);
        let derivation =
            mneme_core::DerivedAcquisition::new(capture, DIARIZATION_BACKEND, DIARIZATION_VERSION)
                .map_err(|message| crate::model::UiError::State(message.to_owned()))?;
        let path_hint = format!(
            "voice-diarization:{}:{}",
            capture.source().to_hex(),
            capture.revision().to_hex()
        );
        let (mut draft, blob) = mneme_memory::build_derived_source(
            record_id,
            revision_id,
            self.scope(),
            mneme_memory::SourceOptions {
                bytes: &json,
                media_type: DIARIZATION_MEDIA_TYPE,
                entity: None,
                path_hint: Some(&path_hint),
            },
            &derivation,
        )?;
        draft.predecessor = predecessor;

        mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator).commit_at_base(
            mneme_memory::Batch {
                actor: self.actor().to_owned(),
                scope: self.scope().clone(),
                idempotency_key: seed,
                records: vec![draft],
                source_blobs: vec![blob],
                publications: Vec::new(),
            },
            base,
        )?;
        Ok(PersistedDiarization {
            pin: mneme_core::SourcePin::new(record_id, revision_id),
            diarization,
        })
    }
}

fn build_proposal_batch(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    capture: mneme_core::SourcePin,
    diarization_pin: mneme_core::SourcePin,
    note_pin: Option<mneme_core::SourcePin>,
    drafts: &[crate::model::audio::meetings::MeetingProposalDraft],
) -> Result<(Vec<mneme_store::RecordDraft>, u32, u32, String), crate::model::UiError> {
    let mut records = Vec::new();
    let mut created_placeholders: std::collections::BTreeSet<mneme_core::RecordId> =
        std::collections::BTreeSet::new();
    let mut existing_count = 0_u32;
    let mut committed_count = 0_u32;
    let mut batch_seed_parts = Vec::with_capacity(drafts.len());

    for draft in drafts {
        let subject_id = match draft.speaker_entity {
            Some(entity_id) => {
                // Verify bound entity is still in scope and not forgotten.
                let entity = view
                    .record(entity_id)
                    .map_err(|_| crate::model::UiError::Denied)?;
                if entity.scope != *scope
                    || entity.kind != mneme_core::RecordKind::Entity
                    || is_forgotten(view, entity)
                {
                    return Err(crate::model::UiError::Denied);
                }
                entity_id
            }
            None => {
                let placeholder_seed = format!(
                    "voice-speaker-entity:{}:{}:{}",
                    capture.source().to_hex(),
                    capture.revision().to_hex(),
                    draft.speaker_id
                );
                let entity_id = derived_record_id(&placeholder_seed);
                let already_exists =
                    view.record(entity_id).is_ok() || created_placeholders.contains(&entity_id);
                if !already_exists {
                    let entity_rev = derived_revision_id(&placeholder_seed);
                    records.push(mneme_store::RecordDraft {
                        schema_version: 1,
                        kind: mneme_core::RecordKind::Entity,
                        record_id: entity_id,
                        revision_id: entity_rev,
                        predecessor: None,
                        scope: scope.clone(),
                        payload: mneme_core::Payload::new([
                            (
                                mneme_core::Symbol::from("entity-type"),
                                mneme_core::Value::symbol(VOICE_SPEAKER_ENTITY_TYPE),
                            ),
                            (
                                mneme_core::Symbol::from("label"),
                                mneme_core::Value::string(draft.speaker_label.clone()),
                            ),
                            (
                                mneme_core::Symbol::from("properties"),
                                mneme_core::Value::symbol_dictionary([
                                    (
                                        mneme_core::Symbol::from("speaker-id"),
                                        mneme_core::Value::string(draft.speaker_id.clone()),
                                    ),
                                    (
                                        mneme_core::Symbol::from("audio-source"),
                                        mneme_core::Value::string(capture.source().to_hex()),
                                    ),
                                ]),
                            ),
                        ]),
                    });
                    created_placeholders.insert(entity_id);
                }
                entity_id
            }
        };

        let anchor = draft.evidence_anchor();
        let summary_digest =
            mneme_core::ContentDigest::of_source_bytes(draft.summary.as_bytes()).to_hex();
        let assertion_seed = format!(
            "voice-meeting-proposal:{}:{}:{}:{}:{}:{}",
            capture.source().to_hex(),
            capture.revision().to_hex(),
            draft.predicate(),
            subject_id.to_hex(),
            anchor,
            summary_digest
        );
        let assertion_id = derived_record_id(&assertion_seed);
        if view.record(assertion_id).is_ok() {
            existing_count = existing_count.saturating_add(1);
            continue;
        }
        let assertion_rev = derived_revision_id(&assertion_seed);
        let evidence_seed = format!("{assertion_seed}:evidence");
        let evidence_id = derived_record_id(&evidence_seed);
        let evidence_rev = derived_revision_id(&evidence_seed);

        let mut ancestry = vec![
            mneme_core::Reference::pinned(
                capture.source(),
                capture.revision(),
                mneme_core::RecordKind::SourceRevision,
            ),
            mneme_core::Reference::pinned(
                diarization_pin.source(),
                diarization_pin.revision(),
                mneme_core::RecordKind::SourceRevision,
            ),
        ];
        if let Some(note) = note_pin {
            ancestry.push(mneme_core::Reference::pinned(
                note.source(),
                note.revision(),
                mneme_core::RecordKind::SourceRevision,
            ));
        }
        if let Some(text_pin) = draft.text_source
            && view
                .source_at(text_pin.source(), text_pin.revision())
                .is_ok()
        {
            ancestry.push(mneme_core::Reference::pinned(
                text_pin.source(),
                text_pin.revision(),
                mneme_core::RecordKind::SourceRevision,
            ));
        }

        let evidence_draft = mneme_memory::build_evidence(
            evidence_id,
            evidence_rev,
            scope,
            mneme_memory::EvidenceOptions {
                assertion: assertion_id,
                source: capture.source(),
                source_revision: capture.revision(),
                span: None,
                anchor: Some(&anchor),
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::ModelExtraction,
                ancestry: &ancestry,
            },
        );
        let evidence_ref =
            mneme_core::Reference::local(evidence_id, mneme_core::RecordKind::Evidence);
        let extraction_prompt = format!("{MEETING_EXTRACTOR_PROMPT}:{anchor}");
        let assertion_draft = mneme_memory::build_proposed_assertion(
            assertion_id,
            assertion_rev,
            scope,
            mneme_memory::ProposedAssertionOptions {
                subject: subject_id,
                predicate: draft.predicate(),
                value: mneme_core::Value::string(draft.summary.clone()),
                stance: mneme_memory::Stance::Affirm,
                origin: mneme_core::Origin::ModelExtraction,
                asserted_by: super::RECOGNITION_ACTOR,
                valid_time: mneme_core::ValidTime::always(),
                evidence: &[evidence_ref],
                extraction: Some((MEETING_EXTRACTOR_MODEL, &extraction_prompt)),
                superseded_by: None,
            },
        );
        records.push(assertion_draft);
        records.push(evidence_draft);
        batch_seed_parts.push(assertion_id.to_hex());
        committed_count = committed_count.saturating_add(1);
    }

    let batch_digest =
        mneme_core::ContentDigest::of_source_bytes(batch_seed_parts.join(",").as_bytes()).to_hex();
    let batch_key = format!(
        "voice-meeting-proposals:{}:{}:{}",
        capture.source().to_hex(),
        capture.revision().to_hex(),
        batch_digest
    );
    Ok((records, existing_count, committed_count, batch_key))
}

fn require_persisted(
    view: &mneme_memory::View,
    suppressions: &[mneme_store::RetentionSuppression],
    scope: &mneme_core::ScopeId,
    capture: mneme_core::SourcePin,
) -> Result<PersistedDiarization, crate::model::UiError> {
    let source = view
        .source_at(capture.source(), capture.revision())
        .map_err(|_| crate::model::UiError::Denied)?;
    if source.record.scope != *scope || is_forgotten(view, &source.record) {
        return Err(crate::model::UiError::Denied);
    }
    let mut persisted = read_persisted_from_view(view, scope, capture)?.ok_or_else(|| {
        crate::model::UiError::State("audio capture has not been diarized yet".to_owned())
    })?;
    if is_capture_or_note_forgotten(suppressions, capture, persisted.diarization.note_pin()) {
        return Err(crate::model::UiError::Denied);
    }
    strip_forgotten_speaker_bindings(view, scope, &mut persisted.diarization);
    Ok(persisted)
}

/// Drop any speaker-to-Entity binding whose target `Entity` was forgotten,
/// removed, or lies outside `scope`, preventing cached-label leakage and
/// keeping proposal extraction unblocked.
fn strip_forgotten_speaker_bindings(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    diarization: &mut Diarization,
) {
    for speaker in &mut diarization.speakers {
        let is_valid = speaker
            .entity
            .as_ref()
            .and_then(|binding| binding.entity_id().ok())
            .and_then(|entity_id| view.record(entity_id).ok())
            .is_some_and(|record| {
                record.scope == *scope
                    && record.kind == mneme_core::RecordKind::Entity
                    && !is_forgotten(view, record)
            });
        if !is_valid {
            speaker.entity = None;
        }
    }
}

fn read_persisted_from_view(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    capture: mneme_core::SourcePin,
) -> Result<Option<PersistedDiarization>, crate::model::UiError> {
    let record_id = diarization_record_id(capture)?;
    let Ok(source) = view.source(record_id) else {
        return Ok(None);
    };
    if source.record.scope != *scope || is_forgotten(view, &source.record) {
        return Ok(None);
    }
    if source.derived_from != Some(capture) {
        return Ok(None);
    }
    let bytes = match view.source_status_for(&source)? {
        mneme_memory::SourceStatus::Retained(bytes)
            if bytes.len() <= MAX_DIARIZATION_JSON_BYTES =>
        {
            bytes
        }
        _ => return Ok(None),
    };
    let diarization: Diarization = serde_json::from_slice(&bytes)?;
    Ok(Some(PersistedDiarization {
        pin: mneme_core::SourcePin::new(source.record.record_id, source.record.revision_id),
        diarization,
    }))
}

fn collect_timed_segments(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    capture: mneme_core::SourcePin,
) -> Result<Vec<TimedSegment>, crate::model::UiError> {
    let selection = view.capture_texts(capture, scope);
    let mut out = Vec::new();
    for text in &selection.selected {
        let content = match view
            .source_at(text.pin.source(), text.pin.revision())
            .and_then(|source| view.source_status_for(&source))
        {
            Ok(mneme_memory::SourceStatus::Retained(bytes)) => {
                String::from_utf8(bytes).map_err(|_| {
                    crate::model::UiError::State("recognized text is not UTF-8".to_owned())
                })?
            }
            _ => continue,
        };
        let mut sorted_segments = text.segments.clone();
        sorted_segments.sort_by_key(|segment| (segment.text_span.start(), segment.text_span.end()));
        for (pos, segment) in sorted_segments.iter().enumerate() {
            let Some(mneme_core::MediaLocation::Audio {
                start_tick,
                end_tick,
                time_base,
                channel,
            }) = view.location_on_capture(capture, segment.media_source, &segment.location)
            else {
                continue;
            };
            let Some(piece) = span_text(&content, segment.text_span) else {
                continue;
            };
            let segment_index = u32::try_from(pos)
                .map_err(|error| crate::model::UiError::State(error.to_string()))?;
            out.push(TimedSegment {
                segment_index,
                text_source: Some(text.pin),
                text_span: Some(segment.text_span),
                start_tick,
                end_tick,
                time_base,
                channel,
                text: piece.to_owned(),
            });
        }
    }
    if out.is_empty() {
        return Err(crate::model::UiError::State(
            "no timed transcript segments exist for this audio capture yet".to_owned(),
        ));
    }
    Ok(out)
}

fn sync_turn_texts(diarization: &mut Diarization, latest_segments: &[TimedSegment]) {
    for turn in &mut diarization.turns {
        if let Some(matched) = latest_segments.iter().find(|seg| {
            seg.start_tick == turn.start_tick
                && seg.end_tick == turn.end_tick
                && seg.channel == turn.channel
        }) {
            turn.text = matched.text.clone();
            turn.segment_index = matched.segment_index;
            if let Some(pin) = matched.text_source {
                turn.text_source_hex = Some(pin.source().to_hex());
                turn.text_revision_hex = Some(pin.revision().to_hex());
            }
            if let Some(span) = matched.text_span {
                turn.text_span_start = Some(span.start());
                turn.text_span_end = Some(span.end());
            }
        }
    }
}

fn find_note_source_for_capture(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    capture: mneme_core::SourcePin,
) -> Result<Option<mneme_core::SourcePin>, crate::model::UiError> {
    let reads = mneme_doc::Documents::new(workspace).current_reads()?;
    for note in reads.list_sources_in(scope) {
        let Ok(bytes) = reads.source_bytes(note.document_id) else {
            continue;
        };
        let Ok(text) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let references_capture =
            mneme_notes::linking::media::references(text)
                .iter()
                .any(|reference| {
                    reference.source == capture.source() && reference.revision == capture.revision()
                });
        if references_capture && let Ok(doc) = reads.document(note.document_id) {
            return Ok(Some(mneme_core::SourcePin::new(
                doc.source.source,
                doc.source.revision,
            )));
        }
    }
    Ok(None)
}

fn collect_note_aliases(
    vault: &crate::notes::Vault,
) -> std::collections::BTreeMap<String, Vec<String>> {
    let mut map: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    let Ok((index, _)) = vault.refresh_index() else {
        return map;
    };
    for note in index.notes() {
        let aliases = index.aliases(note.document);
        if !aliases.is_empty() {
            let key = mneme_notes::linking::normalize(&note.title);
            map.entry(key).or_default().extend(aliases.iter().cloned());
        }
    }
    map
}

fn entity_aliases(
    record: &mneme_core::RecordEnvelope,
    label: &str,
    note_aliases: &std::collections::BTreeMap<String, Vec<String>>,
) -> Vec<String> {
    let mut aliases = Vec::new();
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut push_alias = |candidate: &str| {
        let trimmed = candidate.trim();
        if !trimmed.is_empty() {
            let norm = mneme_notes::linking::normalize(trimmed);
            if seen.insert(norm) {
                aliases.push(trimmed.to_owned());
            }
        }
    };
    if let Some(value) = record.payload.get("aliases") {
        for item in value_strings(value) {
            push_alias(&item);
        }
    }
    if let Some(props) = record
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
    {
        for key in ["aliases", "alias"] {
            if let Some(value) = props.get(&mneme_core::Value::symbol(key)) {
                for item in value_strings(value) {
                    push_alias(&item);
                }
            }
        }
    }
    let normalized_label = mneme_notes::linking::normalize(label);
    if let Some(found) = note_aliases.get(&normalized_label) {
        for alias in found {
            push_alias(alias);
        }
    }
    aliases
}

fn value_strings(value: &mneme_core::Value) -> Vec<String> {
    match value {
        mneme_core::Value::String(text) => text
            .split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect(),
        mneme_core::Value::Sequence(items) => items
            .iter()
            .filter_map(|item| item.as_string().map(str::to_owned))
            .collect(),
        mneme_core::Value::Set(items) => items
            .iter()
            .filter_map(|item| item.as_string().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

fn is_forgotten(view: &mneme_memory::View, record: &mneme_core::RecordEnvelope) -> bool {
    view.suppression_for(record)
        .is_some_and(|suppression| suppression.mode == mneme_store::SuppressionMode::Forgotten)
}

fn is_capture_or_note_forgotten(
    suppressions: &[mneme_store::RetentionSuppression],
    capture: mneme_core::SourcePin,
    note_pin: Option<mneme_core::SourcePin>,
) -> bool {
    let matches_pin = |pin: mneme_core::SourcePin| {
        suppressions.iter().any(|suppression| {
            suppression.mode == mneme_store::SuppressionMode::Forgotten
                && suppression.target == pin.source()
                && suppression
                    .revision
                    .is_none_or(|revision| revision == pin.revision())
        })
    };
    matches_pin(capture) || note_pin.is_some_and(matches_pin)
}

fn span_text(content: &str, span: mneme_core::SourceSpan) -> Option<&str> {
    let start = usize::try_from(span.start()).ok()?;
    let end = usize::try_from(span.end()).ok()?.checked_add(1)?;
    content.get(start..end)
}
