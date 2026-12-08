//! Integration tests for Wave 5 Lane #179:
//! - Deterministic local speaker diarization over multi-speaker synthetic PCM
//! - Speaker-to-Entity binding via canonical labels and aliases
//! - In-place speaker reassignment and transcript correction preserving raw audio
//!   and immutable machine originals
//! - Structured meeting-memory proposal extraction (`action items`, `decisions`,
//!   `claims`) into `Inbox` as strictly `Lifecycle::Proposed` records pinned to
//!   exact `(audio_source_revision, start_tick, end_tick)` audio spans
//! - Scope isolation and forgetting/suppression barriers (both voice-note forget
//!   and direct audio-source forget)
#![allow(clippy::expect_used)]

use mneme_desktop::model::audio::diarization::DiarizationConfig;
use mneme_desktop::model::audio::meetings::{MeetingRecordKind, parse_audio_span_anchor};
use mneme_desktop::model::media::intake::AudioOrigin;
use mneme_desktop::model::views::runtime::ViewReader;
use mneme_desktop::notes::Vault;

fn scope(name: &str) -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::User, name).expect("scope")
}

fn project_scope(name: &str) -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, name).expect("project scope")
}

/// Build a valid 16-bit mono PCM WAV holding four alternating two-speaker turns
/// separated by 500 ms pauses (total 7.5 s at 16 kHz).
fn synthetic_two_speaker_wav() -> Vec<u8> {
    let sample_rate = 16_000_u32;
    let silence = vec![0_i16; 8_000]; // 500 ms

    let turn_a1 = synth_pcm_i16(sample_rate, 1_500, 115.0, [480.0, 1180.0, 2400.0], 0.80);
    let turn_b1 = synth_pcm_i16(sample_rate, 1_500, 238.0, [860.0, 2320.0, 3520.0], 0.78);
    let turn_a2 = synth_pcm_i16(sample_rate, 1_500, 118.0, [495.0, 1210.0, 2440.0], 0.70);
    let turn_b2 = synth_pcm_i16(sample_rate, 1_500, 234.0, [840.0, 2280.0, 3480.0], 0.84);

    let mut pcm = Vec::new();
    pcm.extend_from_slice(&turn_a1);
    pcm.extend_from_slice(&silence);
    pcm.extend_from_slice(&turn_b1);
    pcm.extend_from_slice(&silence);
    pcm.extend_from_slice(&turn_a2);
    pcm.extend_from_slice(&silence);
    pcm.extend_from_slice(&turn_b2);

    encode_mono_wav(sample_rate, &pcm)
}

fn synth_pcm_i16(
    sample_rate: u32,
    duration_ms: u64,
    f0_hz: f64,
    formants: [f64; 3],
    amplitude: f64,
) -> Vec<i16> {
    let count = usize::try_from(
        u64::from(sample_rate)
            .saturating_mul(duration_ms)
            .checked_div(1000)
            .expect("ms division"),
    )
    .expect("sample count");
    let rate = f64::from(sample_rate);
    let nyquist = rate * 0.5;
    // Source-filter vocal synthesis: glottal harmonic series shaped by three formant resonances.
    let mut harmonics: Vec<(f64, f64)> = Vec::new();
    for k in 1_u32..=24 {
        let freq = f0_hz * f64::from(k);
        if freq >= nyquist * 0.9 {
            break;
        }
        let mut gain = 1.0 / f64::from(k).powf(0.85);
        for &formant in &formants {
            let bw = formant * 0.18;
            let dist = (freq - formant) / bw;
            gain += 1.4 / (1.0 + dist * dist);
        }
        harmonics.push((freq, gain));
    }
    let norm: f64 = harmonics.iter().map(|(_, g)| *g).sum::<f64>().max(1.0);
    (0..count)
        .map(|idx| {
            #[allow(unknown_lints, lossy_cast)]
            let t = idx as f64 / rate;
            let wave: f64 = harmonics
                .iter()
                .map(|&(freq, gain)| gain * (2.0 * std::f64::consts::PI * freq * t).sin())
                .sum();
            let scaled = ((wave / norm) * amplitude).clamp(-1.0, 1.0) * f64::from(i16::MAX);
            #[allow(unknown_lints, lossy_cast)]
            let sample = scaled.round() as i16;
            sample
        })
        .collect()
}

fn encode_mono_wav(sample_rate: u32, pcm: &[i16]) -> Vec<u8> {
    let data_bytes = u32::try_from(pcm.len().saturating_mul(2)).expect("wav data bytes");
    let mut out = Vec::with_capacity(44 + pcm.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&data_bytes.saturating_add(36).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1_u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&sample_rate.saturating_mul(2).to_le_bytes());
    out.extend_from_slice(&2_u16.to_le_bytes());
    out.extend_from_slice(&16_u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &sample in pcm {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

/// Commit a machine-recognized transcript and aligned audio segments for `capture`.
fn commit_machine_transcript(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    capture: mneme_core::SourcePin,
    wav_bytes: &[u8],
    passages: &[(u64, u64, &str)],
) -> mneme_core::SourcePin {
    let mut workspace = mneme_store::Workspace::open(root, mneme_store::WorkspaceConfig::default())
        .expect("open workspace");
    let time_base = mneme_core::TimeBase::new(1, 1000).expect("ms time base");
    let input_digest = mneme_core::ContentDigest::of_source_bytes(wav_bytes);

    let mut full_text = String::new();
    let mut spans = Vec::with_capacity(passages.len());
    for (idx, (_, _, text)) in passages.iter().enumerate() {
        if idx > 0 {
            full_text.push('\n');
        }
        let start = u64::try_from(full_text.len()).expect("start offset");
        full_text.push_str(text);
        let end = u64::try_from(full_text.len().saturating_sub(1)).expect("end offset");
        spans.push(mneme_core::SourceSpan::new(start, end).expect("span"));
    }
    let output_bytes = full_text.as_bytes();
    let output_digest = mneme_core::ContentDigest::of_source_bytes(output_bytes);

    let text_record_id = mneme_core::RecordId::from_bytes([0x31; 16]);
    let text_revision_id = mneme_core::RevisionId::from_bytes([0x32; 16]);
    let text_pin = mneme_core::SourcePin::new(text_record_id, text_revision_id);
    let run_record_id = mneme_core::RecordId::from_bytes([0x33; 16]);
    let run_revision_id = mneme_core::RevisionId::from_bytes([0x34; 16]);

    let (text_draft, text_blob) = mneme_memory::build_recognized_source(
        text_record_id,
        text_revision_id,
        scope,
        mneme_memory::SourceOptions {
            bytes: output_bytes,
            media_type: "text/plain; charset=utf-8",
            entity: None,
            path_hint: None,
        },
        capture,
    )
    .expect("build recognized source");

    let mut segment_ids = Vec::with_capacity(passages.len());
    let mut segment_drafts = Vec::with_capacity(passages.len());
    for (idx, ((start_tick, end_tick, _), span)) in passages.iter().zip(spans).enumerate() {
        let ordinal = u8::try_from(idx).expect("segment ordinal");
        let seg_id = mneme_core::RecordId::from_bytes([0x40 + ordinal; 16]);
        let seg_rev = mneme_core::RevisionId::from_bytes([0x60 + ordinal; 16]);
        segment_ids.push(seg_id);
        let location = mneme_core::MediaLocation::Audio {
            start_tick: *start_tick,
            end_tick: *end_tick,
            time_base,
            channel: 0,
        };
        let draft = mneme_memory::build_recognition_segment(
            seg_id,
            seg_rev,
            scope,
            mneme_memory::RecognitionSegmentOptions {
                run: Some(run_record_id),
                text_source: text_pin,
                span,
                media_source: capture,
                media_digest: input_digest,
                location: &location,
                block: None,
            },
        )
        .expect("build recognition segment");
        segment_drafts.push(draft);
    }

    let duration_ticks = passages
        .iter()
        .map(|(_, end, _)| *end)
        .max()
        .unwrap_or(7_500);
    let covers = mneme_core::CapturePart::Audio {
        start_tick: 0,
        end_tick: duration_ticks,
    };
    let coverage = mneme_core::RecognitionCoverage::new(1, 1).expect("coverage");
    let run_draft = mneme_memory::build_recognition_run(
        run_record_id,
        run_revision_id,
        scope,
        mneme_memory::RecognitionRunOptions {
            input: capture,
            input_digest,
            output: text_pin,
            output_digest,
            model: "whisper.cpp test-model sha256:000000000000",
            runtime: "test-runtime",
            adapter: "test-adapter",
            preprocessing: "test-preprocessing",
            configuration: "language=en",
            coverage,
            status: mneme_core::RecognitionStatus::Complete,
            covers,
            scores: &[],
            alternatives: &[],
            segments: &segment_ids,
            page: None,
        },
    )
    .expect("build recognition run");

    let mut records = Vec::with_capacity(2 + segment_drafts.len());
    records.push(text_draft);
    records.push(run_draft);
    records.extend(segment_drafts);

    mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .commit(mneme_memory::Batch {
            actor: "mneme-voice-notes".to_owned(),
            scope: scope.clone(),
            idempotency_key: format!("test-transcript:{}", capture.revision().to_hex()),
            records,
            source_blobs: vec![text_blob],
            publications: Vec::new(),
        })
        .expect("commit machine transcript");

    text_pin
}

/// Commit a canonical `Entity` record in `scope` with optional aliases.
fn commit_entity(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    seed: u8,
    label: &str,
    aliases: &[&str],
) -> mneme_core::RecordId {
    let mut workspace = mneme_store::Workspace::open(root, mneme_store::WorkspaceConfig::default())
        .expect("open workspace");
    let record_id = mneme_core::RecordId::from_bytes([seed; 16]);
    let revision_id = mneme_core::RevisionId::from_bytes([seed.wrapping_add(1); 16]);
    let mut entries = vec![
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol("person"),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(label),
        ),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::symbol_dictionary([]),
        ),
    ];
    if !aliases.is_empty() {
        entries.push((
            mneme_core::Symbol::from("aliases"),
            mneme_core::Value::sequence(
                aliases
                    .iter()
                    .map(|alias| mneme_core::Value::string(*alias))
                    .collect(),
            ),
        ));
    }
    let draft = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id,
        revision_id,
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new(entries),
    };
    mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .commit(mneme_memory::Batch {
            actor: "test-user".to_owned(),
            scope: scope.clone(),
            idempotency_key: format!("test-entity:{seed}:{label}"),
            records: vec![draft],
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })
        .expect("commit entity");
    record_id
}

#[test]
fn multi_speaker_synthetic_pcm_clusters_cleanly_with_exact_tick_bounds() {
    let temp = tempfile::tempdir().expect("tempdir");
    let s = scope("default");
    let vault = Vault::ensure(temp.path(), "tester", s.clone()).expect("vault");

    let wav = synthetic_two_speaker_wav();
    let imported = vault
        .import_audio(
            &wav,
            "Weekly Architecture Sync",
            &AudioOrigin::File {
                name: "sync.wav".to_owned(),
            },
        )
        .expect("import audio");

    let passages = [
        (
            0_u64,
            1_500_u64,
            "We decided to freeze schema v2 before Friday.",
        ),
        (
            2_000_u64,
            3_500_u64,
            "Action item: update the migration guide.",
        ),
        (
            4_000_u64,
            5_500_u64,
            "Latency is confirmed under 12 ms at p99.",
        ),
        (
            6_000_u64,
            7_500_u64,
            "I will verify the release checklist tomorrow.",
        ),
    ];
    commit_machine_transcript(temp.path(), &s, imported.capture, &wav, &passages);

    let first = vault
        .diarize_audio_capture(imported.capture, DiarizationConfig::default())
        .expect("diarize audio");
    assert_eq!(first.diarization.speakers.len(), 2);
    assert!(first.diarization.speakers[0].mean_pitch_hz > 95.0);
    assert!(first.diarization.speakers[0].mean_pitch_hz < 140.0);
    assert!(first.diarization.speakers[1].mean_pitch_hz > 200.0);
    assert!(first.diarization.speakers[1].mean_pitch_hz < 270.0);
    assert_eq!(first.diarization.turns.len(), 4);
    assert_eq!(first.diarization.turns[0].speaker_id, "speaker-1");
    assert_eq!(first.diarization.turns[1].speaker_id, "speaker-2");
    assert_eq!(first.diarization.turns[2].speaker_id, "speaker-1");
    assert_eq!(first.diarization.turns[3].speaker_id, "speaker-2");
    assert_eq!(first.diarization.turns[0].start_tick, 0);
    assert_eq!(first.diarization.turns[0].end_tick, 1_500);
    assert_eq!(first.diarization.turns[1].start_tick, 2_000);
    assert_eq!(first.diarization.turns[1].end_tick, 3_500);
    assert_eq!(first.diarization.turns[2].start_tick, 4_000);
    assert_eq!(first.diarization.turns[2].end_tick, 5_500);
    assert_eq!(first.diarization.turns[3].start_tick, 6_000);
    assert_eq!(first.diarization.turns[3].end_tick, 7_500);
    assert_eq!(
        first.diarization.audio_pin().expect("audio pin"),
        imported.capture
    );

    // Persisted metadata reads back identically and never overwrites raw audio.
    let reloaded = vault
        .read_diarization(imported.capture)
        .expect("read diarization")
        .expect("diarization present");
    assert_eq!(reloaded.diarization, first.diarization);
    assert_eq!(vault.audio_bytes(imported.capture).expect("raw audio"), wav);
}

#[test]
fn speaker_entity_binding_and_in_place_correction_preserve_raw_audio_and_machine_original() {
    let temp = tempfile::tempdir().expect("tempdir");
    let s = scope("default");
    let vault = Vault::ensure(temp.path(), "tester", s.clone()).expect("vault");

    let alice_id = commit_entity(temp.path(), &s, 0xA1, "Alice Chen", &["Ali", "A. Chen"]);
    let bob_id = commit_entity(temp.path(), &s, 0xB1, "Bob Martinez", &[]);
    // Also add a workspace note with a frontmatter alias for Bob to verify note-alias reuse.
    vault
        .create_note_from_source(mneme_desktop::notes::creation::AuthoredNote {
            title: "Bob Martinez",
            format: mneme_notes::Format::Markdown,
            source: "---\naliases: [Bobby]\n---\n# Bob Martinez\nRelease lead.\n",
        })
        .expect("create alias note");

    let wav = synthetic_two_speaker_wav();
    let imported = vault
        .import_audio(&wav, "Design Review", &AudioOrigin::Recording)
        .expect("import recording");

    let passages = [
        (0_u64, 1_500_u64, "We decided to adopt local diarization."),
        (
            2_000_u64,
            3_500_u64,
            "Action item: write the voice integration tests.",
        ),
        (
            4_000_u64,
            5_500_u64,
            "Latency is under twelve milliseconds.",
        ),
        (
            6_000_u64,
            7_500_u64,
            "I will ship the documentation update.",
        ),
    ];
    commit_machine_transcript(temp.path(), &s, imported.capture, &wav, &passages);

    vault
        .diarize_audio_capture(imported.capture, DiarizationConfig::default())
        .expect("diarize");

    // Bind Speaker 1 via entity alias "Ali", Speaker 2 via note alias "Bobby".
    let bound_alice = vault
        .bind_speaker_by_query(imported.capture, "speaker-1", "Ali")
        .expect("bind speaker 1 via entity alias");
    assert_eq!(
        bound_alice.diarization.bound_entity_for("speaker-1"),
        Some(alice_id)
    );
    assert_eq!(
        bound_alice.diarization.display_label_for("speaker-1"),
        "Alice Chen"
    );

    let bound_bob = vault
        .bind_speaker_by_query(imported.capture, "speaker-2", "Bobby")
        .expect("bind speaker 2 via note alias");
    assert_eq!(
        bound_bob.diarization.bound_entity_for("speaker-2"),
        Some(bob_id)
    );
    assert_eq!(
        bound_bob.diarization.display_label_for("speaker-2"),
        "Bob Martinez"
    );

    // Reassign turn 1's speaker in-place and edit turn 2's text in-place.
    let reassigned = vault
        .reassign_turn_speaker(imported.capture, 1, "speaker-1")
        .expect("reassign turn 1 speaker");
    assert_eq!(reassigned.diarization.turns[1].speaker_id, "speaker-1");
    assert_eq!(
        reassigned.diarization.turns[1].machine_speaker_id,
        "speaker-2"
    );
    assert!(reassigned.diarization.turns[1].is_speaker_overridden());

    let corrected = vault
        .correct_diarized_turn_text(
            imported.capture,
            2,
            "Latency is confirmed under 10 ms at p99.",
        )
        .expect("correct turn 2 text");
    assert_eq!(
        corrected.diarization.turns[2].text,
        "Latency is confirmed under 10 ms at p99."
    );
    assert_eq!(
        corrected.diarization.turns[2].machine_text,
        "Latency is under twelve milliseconds."
    );
    assert!(corrected.diarization.turns[2].is_text_overridden());

    // Machine original snapshot and underlying machine transcript remain intact.
    assert_eq!(
        corrected.diarization.machine_original[1].speaker_id,
        "speaker-2"
    );
    assert_eq!(
        corrected.diarization.machine_original[2].text,
        "Latency is under twelve milliseconds."
    );
    let review = vault
        .capture_review(imported.capture)
        .expect("capture review");
    assert_eq!(review.selected.len(), 1);
    assert!(review.selected[0].is_corrected);
    let machine_text = review.selected[0]
        .machine_output
        .as_ref()
        .expect("machine output preserved")
        .as_ref()
        .expect("machine output readable");
    assert!(machine_text.contains("Latency is under twelve milliseconds."));

    // Raw audio original is completely untouched.
    assert_eq!(vault.audio_bytes(imported.capture).expect("raw audio"), wav);
}

#[test]
fn meeting_proposals_land_as_proposed_in_inbox_obey_scope_and_forgetting_barriers() {
    let temp = tempfile::tempdir().expect("tempdir");
    let primary_scope = scope("default");
    let foreign_scope = project_scope("other");
    let vault = Vault::ensure(temp.path(), "tester", primary_scope.clone()).expect("vault");
    let foreign_vault = Vault::open(temp.path(), "foreign", foreign_scope.clone());

    let alice_id = commit_entity(temp.path(), &primary_scope, 0xC1, "Alice Chen", &["Ali"]);
    let bob_id = commit_entity(temp.path(), &primary_scope, 0xD1, "Bob Martinez", &[]);

    let wav = synthetic_two_speaker_wav();
    let imported = vault
        .import_audio(
            &wav,
            "Q4 Release Sync",
            &AudioOrigin::File {
                name: "q4-sync.wav".to_owned(),
            },
        )
        .expect("import audio");

    let passages = [
        (
            0_u64,
            1_500_u64,
            "We decided to freeze schema v2 before Friday.",
        ),
        (
            2_000_u64,
            3_500_u64,
            "Action item: publish the migration checklist.",
        ),
        (
            4_000_u64,
            5_500_u64,
            "Latency is confirmed under 12 ms at p99.",
        ),
        (6_000_u64, 7_500_u64, "Just saying hello to everyone."),
    ];
    commit_machine_transcript(
        temp.path(),
        &primary_scope,
        imported.capture,
        &wav,
        &passages,
    );

    vault
        .diarize_audio_capture(imported.capture, DiarizationConfig::default())
        .expect("diarize");
    vault
        .bind_speaker_entity(imported.capture, "speaker-1", alice_id)
        .expect("bind Alice");
    vault
        .bind_speaker_entity(imported.capture, "speaker-2", bob_id)
        .expect("bind Bob");

    let extracted = vault
        .extract_meeting_proposals(imported.capture)
        .expect("extract meeting proposals");
    assert_eq!(extracted.committed, 3);
    assert_eq!(extracted.existing, 0);
    assert_eq!(extracted.proposals.len(), 3);

    // Re-running extraction is idempotent.
    let second = vault
        .extract_meeting_proposals(imported.capture)
        .expect("idempotent extract");
    assert_eq!(second.committed, 0);
    assert_eq!(second.existing, 3);

    // Every extracted record is strictly Proposed (never auto-promoted), linked
    // to its bound speaker Entity, and pinned to exact (audio_revision, start_tick, end_tick).
    let decision = &extracted.proposals[0];
    assert_eq!(decision.kind, MeetingRecordKind::Decision);
    assert_eq!(decision.lifecycle, mneme_core::Lifecycle::Proposed);
    assert_eq!(decision.subject, alice_id);
    assert_eq!(decision.subject_label, "Alice Chen");
    assert_eq!(decision.audio_source, imported.capture.source());
    assert_eq!(
        decision.audio_span.audio_revision,
        imported.capture.revision()
    );
    assert_eq!(decision.audio_span.start_tick, 0);
    assert_eq!(decision.audio_span.end_tick, 1_500);
    assert_eq!(
        parse_audio_span_anchor(&decision.evidence_anchor),
        Some(decision.audio_span)
    );

    let action = &extracted.proposals[1];
    assert_eq!(action.kind, MeetingRecordKind::ActionItem);
    assert_eq!(action.lifecycle, mneme_core::Lifecycle::Proposed);
    assert_eq!(action.subject, bob_id);
    assert_eq!(action.subject_label, "Bob Martinez");
    assert_eq!(action.audio_span.start_tick, 2_000);
    assert_eq!(action.audio_span.end_tick, 3_500);

    let claim = &extracted.proposals[2];
    assert_eq!(claim.kind, MeetingRecordKind::Claim);
    assert_eq!(claim.lifecycle, mneme_core::Lifecycle::Proposed);
    assert_eq!(claim.subject, alice_id);
    assert_eq!(claim.audio_span.start_tick, 4_000);
    assert_eq!(claim.audio_span.end_tick, 5_500);

    // Inbox in the primary scope receives all 3 proposed records.
    let primary_reader = ViewReader::open(
        temp.path(),
        primary_scope.clone(),
        mneme_store::SharedRecordCache::default(),
    );
    let inbox = primary_reader.inbox("tester").expect("primary inbox");
    assert_eq!(inbox.proposals.items.len(), 3);
    assert!(
        inbox
            .proposals
            .items
            .iter()
            .any(|p| p.predicate == "meeting-decision" && p.subject == "Alice Chen")
    );
    assert!(
        inbox
            .proposals
            .items
            .iter()
            .any(|p| p.predicate == "meeting-action-item" && p.subject == "Bob Martinez")
    );
    assert!(
        inbox
            .proposals
            .items
            .iter()
            .any(|p| p.predicate == "meeting-claim" && p.subject == "Alice Chen")
    );

    // Scope isolation: foreign scope sees ZERO proposals and is denied access.
    let foreign_reader = ViewReader::open(
        temp.path(),
        foreign_scope,
        mneme_store::SharedRecordCache::default(),
    );
    let foreign_inbox = foreign_reader.inbox("foreign").expect("foreign inbox");
    assert!(foreign_inbox.proposals.items.is_empty());
    assert!(foreign_vault.read_diarization(imported.capture).is_err());
    assert!(
        foreign_vault
            .extract_meeting_proposals(imported.capture)
            .is_err()
    );
    assert!(
        foreign_vault
            .meeting_proposals_for_capture(imported.capture)
            .expect("foreign proposals")
            .is_empty()
    );

    // Forgetting the voice note suppresses derived proposals and hides diarization/audio evidence.
    vault
        .delete_note(imported.document)
        .expect("forget voice note");

    let inbox_after_forget = primary_reader.inbox("tester").expect("inbox after forget");
    assert!(inbox_after_forget.proposals.items.is_empty());
    assert!(
        vault
            .meeting_proposals_for_capture(imported.capture)
            .expect("proposals after forget")
            .is_empty()
    );
    assert!(vault.read_diarization(imported.capture).is_err());
}

#[test]
fn forgetting_audio_capture_directly_suppresses_diarization_proposals_and_evidence() {
    let temp = tempfile::tempdir().expect("tempdir");
    let s = scope("default");
    let vault = Vault::ensure(temp.path(), "tester", s.clone()).expect("vault");

    let wav = synthetic_two_speaker_wav();
    let imported = vault
        .import_audio(&wav, "Direct Forget Clip", &AudioOrigin::Recording)
        .expect("import audio");

    let passages = [
        (0_u64, 1_500_u64, "Decision: ship the privacy audit fix."),
        (
            2_000_u64,
            3_500_u64,
            "Action item: verify retention barriers.",
        ),
    ];
    commit_machine_transcript(temp.path(), &s, imported.capture, &wav, &passages);

    vault
        .diarize_audio_capture(imported.capture, DiarizationConfig::default())
        .expect("diarize");
    let extracted = vault
        .extract_meeting_proposals(imported.capture)
        .expect("extract");
    assert_eq!(extracted.committed, 2);

    // Execute Forget directly on the audio capture source record.
    let mut workspace =
        mneme_store::Workspace::open(temp.path(), mneme_store::WorkspaceConfig::default())
            .expect("open workspace");
    let base = workspace.current_revision().expect("base rev");
    mneme_retention::Engine::new(&mut workspace)
        .execute(mneme_retention::Request {
            actor: "tester".to_owned(),
            scope: s.clone(),
            base_revision: base,
            idempotency_key: "forget-audio-capture-direct".to_owned(),
            operation: mneme_retention::OperationKind::Forget,
            selector: mneme_retention::Selector::Source(imported.capture.source()),
            effective: None,
            policy: mneme_retention::Policy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        })
        .expect("forget audio capture");
    drop(workspace);

    let reader = ViewReader::open(temp.path(), s, mneme_store::SharedRecordCache::default());
    let inbox = reader.inbox("tester").expect("inbox after audio forget");
    assert!(inbox.proposals.items.is_empty());
    assert!(vault.read_diarization(imported.capture).is_err());
    assert!(vault.audio_bytes(imported.capture).is_err());
    assert!(
        vault
            .meeting_proposals_for_capture(imported.capture)
            .expect("proposals after audio forget")
            .is_empty()
    );
}

#[test]
fn resolve_speaker_entity_finds_entities_sorted_past_candidate_cap() {
    let temp = tempfile::tempdir().expect("tempdir");
    let s = scope("default");
    let vault = Vault::ensure(temp.path(), "tester", s.clone()).expect("vault");

    // Seed 72 entities alphabetically ahead of Zoe Alvarez (past MAX_ENTITY_CANDIDATES = 64).
    let mut workspace =
        mneme_store::Workspace::open(temp.path(), mneme_store::WorkspaceConfig::default())
            .expect("open workspace");
    let mut records = Vec::with_capacity(73);
    for idx in 0_u8..72_u8 {
        let label = format!("Member {idx:02}");
        let mut rec_bytes = [0_u8; 16];
        rec_bytes[0] = 0xE0;
        rec_bytes[15] = idx;
        let mut rev_bytes = [0_u8; 16];
        rev_bytes[0] = 0xE1;
        rev_bytes[15] = idx;
        records.push(mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: mneme_core::RecordId::from_bytes(rec_bytes),
            revision_id: mneme_core::RevisionId::from_bytes(rev_bytes),
            predecessor: None,
            scope: s.clone(),
            payload: mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("entity-type"),
                    mneme_core::Value::symbol("person"),
                ),
                (
                    mneme_core::Symbol::from("label"),
                    mneme_core::Value::string(label),
                ),
                (
                    mneme_core::Symbol::from("properties"),
                    mneme_core::Value::symbol_dictionary([]),
                ),
            ]),
        });
    }
    let zoe_id = mneme_core::RecordId::from_bytes([0xF5; 16]);
    records.push(mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: zoe_id,
        revision_id: mneme_core::RevisionId::from_bytes([0xF6; 16]),
        predecessor: None,
        scope: s.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol("person"),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string("Zoe Alvarez"),
            ),
            (
                mneme_core::Symbol::from("aliases"),
                mneme_core::Value::sequence(vec![mneme_core::Value::string("Zed")]),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::symbol_dictionary([]),
            ),
        ]),
    });
    mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .commit(mneme_memory::Batch {
            actor: "test-user".to_owned(),
            scope: s.clone(),
            idempotency_key: "seed-73-entities".to_owned(),
            records,
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })
        .expect("commit 73 entities");
    drop(workspace);

    // Unfiltered UI candidate listing stays capped at 64, while exact resolution
    // finds entities sorted past index 63 by canonical label and by alias.
    let ui_list = vault
        .speaker_entity_candidates("")
        .expect("list candidates");
    assert_eq!(ui_list.len(), 64);

    let by_label = vault
        .resolve_speaker_entity("Zoe Alvarez")
        .expect("resolve Zoe by label");
    assert_eq!(by_label.record_id, zoe_id);

    let by_alias = vault
        .resolve_speaker_entity("Zed")
        .expect("resolve Zoe by alias");
    assert_eq!(by_alias.record_id, zoe_id);

    // Binding Speaker 1 by alias "Zed" succeeds even with >64 entities in scope.
    let wav = synthetic_two_speaker_wav();
    let imported = vault
        .import_audio(&wav, "Large Org Sync", &AudioOrigin::Recording)
        .expect("import audio");
    let passages = [(0_u64, 1_500_u64, "Decision: ship the release today.")];
    commit_machine_transcript(temp.path(), &s, imported.capture, &wav, &passages);
    vault
        .diarize_audio_capture(imported.capture, DiarizationConfig::default())
        .expect("diarize");
    let bound = vault
        .bind_speaker_by_query(imported.capture, "speaker-1", "Zed")
        .expect("bind speaker to Zoe past cap");
    assert_eq!(
        bound.diarization.bound_entity_for("speaker-1"),
        Some(zoe_id)
    );
}
