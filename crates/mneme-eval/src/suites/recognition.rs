//! Acceptance cases for reviewing and searching the recognized text of the
//! media a note references.
//!
//! Each case commits synthetic captures and recognition results to a real
//! workspace and drives the desktop vault (search, media review, corrections)
//! and the agent API (recall) over it.

use serde::Deserialize;

const ACTOR: &str = "ui-eval";
/// One millisecond per tick.
const TICKS_PER_SECOND: u64 = 1000;
/// A 4×2 PNG, the synthetic notebook page.
const PAGE_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAACCAIAAADwyuo0AAAAE0lEQVR4nGP4z8AARGDiPwMyBwBnsgf5Q2OaZwAAAABJRU5ErkJggg==";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TranscriptCase {
    title: String,
    transcript: String,
    /// `[span start, span end, start tick, end tick]`.
    segments: Vec<[u64; 4]>,
    query: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PageCase {
    title: String,
    transcript: String,
    query: String,
    /// `[x, y, width, height]` in the page's pixels.
    region: [f64; 4],
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CorrectionCase {
    title: String,
    transcript: String,
    replacement: String,
    old_word: String,
    new_word: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LateCase {
    title: String,
    transcript: String,
    replacement: String,
    late_transcript: String,
    late_word: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ScopeCase {
    title: String,
    transcript: String,
    query: String,
    partial_transcript: String,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "a-transcript-phrase-is-found-by-search-and-recall-at-one-interval" => {
            transcript_case(case)
        }
        "a-handwritten-page-phrase-locates-its-page-region" => page_case(case),
        "a-correction-becomes-the-searched-text-and-old-citations-stay-pinned" => {
            correction_case(case)
        }
        "a-late-result-never-replaces-a-correction-until-chosen" => late_case(case),
        "invalidated-alignment-and-unavailable-originals-are-reported-truthfully" => {
            truthful_case(case)
        }
        "machine-text-is-searched-without-accepting-claims" => claims_case(case),
        "scope-denial-forgetting-and-partial-recognition-are-explicit" => scope_case(case),
        other => Err(format!("unknown recognized text acceptance case {other}")),
    }
}

/// Run recognized text review cases over the desktop vault, the engine and the
/// agent API.
pub fn execute(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(
        fixtures,
        "ui/recognized-text",
        "recognized-text-review",
        run_case,
    )
}

fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// A record or revision identity for one fixture role.
fn identity(byte: u8, role: u8) -> [u8; 16] {
    let mut bytes = [0x5a; 16];
    bytes[0] = byte;
    bytes[1] = role;
    bytes
}

fn audio(start_tick: u64, end_tick: u64) -> Result<mneme_core::MediaLocation, String> {
    Ok(mneme_core::MediaLocation::Audio {
        start_tick,
        end_tick,
        time_base: mneme_core::TimeBase::new(1, TICKS_PER_SECOND).map_err(err)?,
        channel: 0,
    })
}

/// One recognition run over a capture.
struct RunSpec<'a> {
    byte: u8,
    text: &'a str,
    segments: Vec<(mneme_core::SourceSpan, mneme_core::MediaLocation)>,
    status: mneme_core::RecognitionStatus,
    coverage: (u64, u64),
}

/// A fresh vault with its workspace root.
struct Space {
    _temp: tempfile::TempDir,
    root: std::path::PathBuf,
    vault: mneme_desktop::notes::Vault,
}

impl Space {
    fn new() -> Result<Self, String> {
        let (temp, root, vault) = super::ui::fresh_vault()?;
        Ok(Space {
            _temp: temp,
            root,
            vault,
        })
    }

    fn scope(&self) -> mneme_core::ScopeId {
        self.vault.scope().clone()
    }

    fn workspace(&self) -> Result<mneme_store::Workspace, String> {
        self.vault.open_workspace_handle().map_err(err)
    }

    fn commit(
        &self,
        scope: &mneme_core::ScopeId,
        key: &str,
        (records, blobs): (
            Vec<mneme_store::RecordDraft>,
            Vec<mneme_store::SourceBlobDraft>,
        ),
    ) -> Result<(), String> {
        let mut workspace = self.workspace()?;
        mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
            .commit(mneme_memory::Batch {
                actor: ACTOR.to_owned(),
                scope: scope.clone(),
                idempotency_key: key.to_owned(),
                records,
                source_blobs: blobs,
                publications: Vec::new(),
            })
            .map(|_| ())
            .map_err(err)
    }

    /// Commit a synthetic ten-second audio capture in `scope`.
    fn capture_audio(
        &self,
        byte: u8,
        scope: &mneme_core::ScopeId,
    ) -> Result<(mneme_core::SourcePin, mneme_core::ContentDigest), String> {
        let bytes = format!("synthetic audio capture {byte}").into_bytes();
        let pin = mneme_core::SourcePin::new(
            mneme_core::RecordId::from_bytes(identity(byte, 1)),
            mneme_core::RevisionId::from_bytes(identity(byte, 1)),
        );
        let (record, blob) = mneme_memory::build_captured_source(
            pin.source(),
            pin.revision(),
            scope,
            mneme_memory::SourceOptions {
                bytes: &bytes,
                media_type: "audio/wav",
                entity: None,
                path_hint: None,
            },
            mneme_core::MediaExtent::Audio {
                duration_ticks: 10 * TICKS_PER_SECOND,
                time_base: mneme_core::TimeBase::new(1, TICKS_PER_SECOND).map_err(err)?,
                channels: 1,
            },
        )
        .map_err(err)?;
        self.commit(
            scope,
            &format!("capture-{byte}"),
            (vec![record], vec![blob]),
        )?;
        Ok((pin, mneme_core::ContentDigest::of_source_bytes(&bytes)))
    }

    /// Import the synthetic notebook page as an image attachment.
    fn capture_page(&self) -> Result<(mneme_core::SourcePin, mneme_core::ContentDigest), String> {
        let bytes = mneme_core::base64::decode(PAGE_PNG).map_err(err)?;
        let mut workspace = self.workspace()?;
        let base = workspace.current_revision().map_err(err)?;
        let imported = mneme_doc::images::import(
            &mut workspace,
            mneme_doc::images::ImportRequest {
                actor: ACTOR.to_owned(),
                scope: self.scope(),
                base,
                key: "notebook-page".to_owned(),
            },
            &bytes,
        )
        .map_err(err)?;
        let pin = mneme_core::SourcePin::new(imported.pin.source, imported.pin.revision);
        Ok((pin, mneme_core::ContentDigest::of_source_bytes(&bytes)))
    }

    /// Commit a recognition run over `capture` in `scope`.
    fn recognize(
        &self,
        scope: &mneme_core::ScopeId,
        (capture, digest): (mneme_core::SourcePin, mneme_core::ContentDigest),
        spec: &RunSpec<'_>,
    ) -> Result<mneme_core::SourcePin, String> {
        let text = mneme_core::SourcePin::new(
            mneme_core::RecordId::from_bytes(identity(spec.byte, 2)),
            mneme_core::RevisionId::from_bytes(identity(spec.byte, 2)),
        );
        let run = mneme_core::RecordId::from_bytes(identity(spec.byte, 3));
        let (text_record, text_blob) = mneme_memory::build_recognized_source(
            text.source(),
            text.revision(),
            scope,
            mneme_memory::SourceOptions {
                bytes: spec.text.as_bytes(),
                media_type: "text/plain; charset=utf-8",
                entity: None,
                path_hint: None,
            },
            capture,
        )
        .map_err(err)?;
        let segment_ids = (0..spec.segments.len())
            .map(|ordinal| {
                let mut bytes = identity(spec.byte, 4);
                bytes[2] = u8::try_from(ordinal).map_err(err)?;
                Ok(mneme_core::RecordId::from_bytes(bytes))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut records = Vec::with_capacity(segment_ids.len().saturating_add(2));
        records.push(text_record);
        records.push(run_record(
            scope,
            (capture, digest),
            (text, run),
            &segment_ids,
            spec,
        )?);
        for (id, (span, location)) in segment_ids.iter().zip(&spec.segments) {
            records.push(
                mneme_memory::build_recognition_segment(
                    *id,
                    mneme_core::RevisionId::from_bytes(*id.as_bytes()),
                    scope,
                    mneme_memory::RecognitionSegmentOptions {
                        block: None,
                        run: Some(run),
                        text_source: text,
                        span: *span,
                        media_source: capture,
                        media_digest: digest,
                        location,
                    },
                )
                .map_err(err)?,
            );
        }
        self.commit(
            scope,
            &format!("recognize-{}", spec.byte),
            (records, vec![text_blob]),
        )?;
        Ok(text)
    }

    /// A note that embeds `capture`.
    fn note(
        &self,
        title: &str,
        medium: mneme_notes::linking::media::Medium,
        capture: mneme_core::SourcePin,
    ) -> Result<mneme_core::RecordId, String> {
        let target = mneme_notes::linking::media::target(medium, capture);
        self.vault
            .create_note_from_source(mneme_desktop::notes::creation::AuthoredNote {
                title,
                format: mneme_notes::Format::Markdown,
                source: &format!("# {title}\n\n![{title}]({target})\n"),
            })
            .map_err(err)
    }

    fn search(&self, query: &str) -> Result<mneme_notes::search::Report, String> {
        let index = self.vault.index().map_err(err)?;
        mneme_notes::search::run(&index, query, 50).map_err(mneme_notes::search::Refusal::reason)
    }

    /// The media locations the agent API's recall cites for `capture`.
    fn agent_citations(
        &self,
        query: &str,
        capture: mneme_core::SourcePin,
    ) -> Result<Vec<mneme_core::MediaLocation>, String> {
        let session_path = self.root.join("agent-session.json");
        let session = serde_json::json!({
            "principal": ACTOR,
            "workspace_root": self.root,
            "scopes": [self.scope().to_string()],
        });
        std::fs::write(&session_path, session.to_string()).map_err(err)?;
        let session = mneme_api::LocalSession::load(&session_path).map_err(err)?;
        let response =
            mneme_api::ApiService::new(session).execute(&mneme_api::ApiCommand::Recall {
                request_id: "recognized-text".to_owned(),
                scope: self.scope(),
                revision: None,
                query: query.to_owned(),
                at: mneme_core::Timestamp::from_nanos(4_000_000_000_000_000_000),
                temporal: mneme_recall::TemporalMode::Current,
                modes: std::collections::BTreeSet::from([mneme_recall::Mode::Lexical]),
                structured: None,
                allow_stale: false,
                allow_fallback: false,
                allow_partial: true,
                include_disputed: false,
                include_hypothetical: false,
                max_items: 8,
                max_context_bytes: 4096,
                max_quote_bytes: 1024,
                max_time_ms: 2_000,
                options: None,
            });
        if !response.ok {
            return Err(format!("agent recall failed: {:?}", response.value));
        }
        Ok(cited_locations(&response.value, capture))
    }
}

/// Every location a recall response cites on `capture`.
fn cited_locations(
    response: &mneme_core::Value,
    capture: mneme_core::SourcePin,
) -> Vec<mneme_core::MediaLocation> {
    let source = capture.to_value();
    let mut pending: Vec<&mneme_core::Value> = Vec::with_capacity(64);
    pending.push(response);
    let mut found = Vec::with_capacity(8);
    while let Some(value) = pending.pop() {
        if let Some(entries) = value.as_dictionary() {
            let is_cited = entries.get(&mneme_core::Value::symbol("media-source")) == Some(&source);
            if let Some(location) = entries
                .get(&mneme_core::Value::symbol("location"))
                .filter(|_| is_cited)
                .and_then(|location| {
                    mneme_core::MediaLocation::from_value(location, &mneme_core::Path::root()).ok()
                })
            {
                found.push(location);
            }
            pending.extend(entries.values());
        } else if let Some(items) = value.as_sequence() {
            pending.extend(items);
        }
    }
    found
}

fn span(start: u64, end: u64) -> Result<mneme_core::SourceSpan, String> {
    mneme_core::SourceSpan::new(start, end).map_err(err)
}

/// Segments `[span start, span end, start tick, end tick]` as typed values.
fn segments(
    raw: &[[u64; 4]],
) -> Result<Vec<(mneme_core::SourceSpan, mneme_core::MediaLocation)>, String> {
    raw.iter()
        .map(|[start, end, from, to]| Ok((span(*start, *end)?, audio(*from, *to)?)))
        .collect()
}

fn complete<'a>(
    byte: u8,
    text: &'a str,
    segments: Vec<(mneme_core::SourceSpan, mneme_core::MediaLocation)>,
) -> RunSpec<'a> {
    RunSpec {
        byte,
        text,
        segments,
        status: mneme_core::RecognitionStatus::Complete,
        coverage: (1, 1),
    }
}

/// One recognized passage of one search hit.
fn only_passage(
    report: &mneme_notes::search::Report,
) -> Result<&mneme_notes::search::PassageMatch, String> {
    let [hit] = report.hits.as_slice() else {
        return Err(format!("expected one hit, found {}", report.hits.len()));
    };
    hit.passages
        .first()
        .ok_or_else(|| "the hit has no recognized passage".to_owned())
}

fn transcript_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: TranscriptCase = super::ui::decode(case)?;
    let space = Space::new()?;
    let scope = space.scope();
    let capture = space.capture_audio(1, &scope)?;
    space.note(
        &expectation.title,
        mneme_notes::linking::media::Medium::Audio,
        capture.0,
    )?;
    let parts = segments(&expectation.segments)?;
    let expected = parts
        .first()
        .map(|(_, location)| location.clone())
        .ok_or("the fixture names no segment")?;
    space.recognize(
        &scope,
        capture,
        &complete(10, &expectation.transcript, parts),
    )?;
    let report = space.search(&expectation.query)?;
    let passage = only_passage(&report)?;
    if report.hits[0].kind != mneme_notes::search::MatchKind::Recognized {
        return Err("the note matched for something other than its recognized text".to_owned());
    }
    let searched = passage
        .location
        .as_ref()
        .and_then(mneme_notes::ports::Location::media);
    if searched.as_ref() != Some(&expected) || passage.media != capture.0 {
        return Err(format!("vault search located the phrase at {searched:?}"));
    }
    let cited = space.agent_citations(&expectation.query, capture.0)?;
    if !cited.contains(&expected) {
        return Err(format!("agent recall cited {cited:?}, not {expected:?}"));
    }
    let interval = mneme_desktop::model::audio::Interval::of_location(capture.0, &expected)
        .ok_or("the interval has no usable time base")?;
    if (interval.start_seconds, interval.end_seconds) != (1.0, 4.0) {
        return Err(format!("the interval opens at {interval:?}"));
    }
    Ok(())
}

fn page_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: PageCase = super::ui::decode(case)?;
    let space = Space::new()?;
    let scope = space.scope();
    let capture = space.capture_page()?;
    let document = space.note(
        &expectation.title,
        mneme_notes::linking::media::Medium::Image,
        capture.0,
    )?;
    let [x, y, width, height] = expectation.region;
    let region = mneme_core::MediaLocation::PageRegion {
        page: 0,
        frame: mneme_core::CoordinateFrame::Pixels {
            width: 4,
            height: 2,
        },
        x,
        y,
        width,
        height,
    };
    let last = u64::try_from(expectation.transcript.len())
        .map_err(err)?
        .saturating_sub(1);
    space.recognize(
        &scope,
        capture,
        &complete(
            11,
            &expectation.transcript,
            vec![(span(0, last)?, region.clone())],
        ),
    )?;
    let report = space.search(&expectation.query)?;
    let located = only_passage(&report)?
        .location
        .as_ref()
        .and_then(mneme_notes::ports::Location::media);
    if located.as_ref() != Some(&region) {
        return Err(format!("the phrase was located at {located:?}"));
    }
    let review = space.vault.media_review(document).map_err(err)?;
    let medium = review
        .medium(capture.0)
        .ok_or("the page is not in the note's media")?;
    let shown = medium
        .selected
        .first()
        .and_then(|text| text.segments.first())
        .and_then(|segment| segment.location.clone());
    if shown.as_ref() != Some(&region) || medium.frame.is_none() {
        return Err(format!(
            "the media review shows {shown:?} in {:?}",
            medium.frame
        ));
    }
    Ok(())
}

/// The run record of `spec` over `capture`, producing `text`.
fn run_record(
    scope: &mneme_core::ScopeId,
    (capture, digest): (mneme_core::SourcePin, mneme_core::ContentDigest),
    (text, run): (mneme_core::SourcePin, mneme_core::RecordId),
    segments: &[mneme_core::RecordId],
    spec: &RunSpec<'_>,
) -> Result<mneme_store::RecordDraft, String> {
    mneme_memory::build_recognition_run(
        run,
        mneme_core::RevisionId::from_bytes(identity(spec.byte, 3)),
        scope,
        mneme_memory::RecognitionRunOptions {
            page: None,
            input: capture,
            input_digest: digest,
            output: text,
            output_digest: mneme_core::ContentDigest::of_source_bytes(spec.text.as_bytes()),
            model: "fixture-recognizer@sha256:01",
            runtime: "fixture-runtime",
            adapter: "fixture-adapter",
            preprocessing: "none",
            configuration: "fixture",
            segments,
            coverage: mneme_core::RecognitionCoverage::new(spec.coverage.0, spec.coverage.1)
                .map_err(err)?,
            status: spec.status,
            scores: &[],
            alternatives: &[],
            covers: mneme_core::CapturePart::Whole,
        },
    )
    .map_err(err)
}

fn correction_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: CorrectionCase = super::ui::decode(case)?;
    let space = Space::new()?;
    let scope = space.scope();
    let capture = space.capture_audio(1, &scope)?;
    let document = space.note(
        &expectation.title,
        mneme_notes::linking::media::Medium::Audio,
        capture.0,
    )?;
    let last = u64::try_from(expectation.transcript.len())
        .map_err(err)?
        .saturating_sub(1);
    let machine = space.recognize(
        &scope,
        capture,
        &complete(
            12,
            &expectation.transcript,
            vec![(span(0, last)?, audio(0, 2000)?)],
        ),
    )?;
    let shown = span(0, last)?;
    // A correction naming a passage other than the one shown is a conflict.
    stale_correction_is_refused(&space, capture.0, machine, span(0, last.saturating_sub(1))?)?;
    space
        .vault
        .correct_recognized_segment(&mneme_desktop::model::media::SegmentEdit {
            capture: capture.0,
            text: machine,
            segment: 0,
            span: shown,
            replacement: expectation.replacement.clone(),
        })
        .map_err(err)?;
    stale_correction_is_refused(&space, capture.0, machine, shown)?;
    if !space.search(&expectation.old_word)?.hits.is_empty() {
        return Err("the replaced machine wording is still searched".to_owned());
    }
    let report = space.search(&expectation.new_word)?;
    let passage = only_passage(&report)?;
    if !passage.is_corrected || passage.location.is_none() {
        return Err("the corrected passage lost its label or its location".to_owned());
    }
    if space
        .agent_citations(&expectation.new_word, capture.0)?
        .is_empty()
    {
        return Err("agent recall does not cite the corrected text".to_owned());
    }
    let review = space.vault.media_review(document).map_err(err)?;
    let selected = review
        .medium(capture.0)
        .and_then(|medium| medium.selected.first())
        .ok_or("the corrected text is not selected")?;
    if !selected.is_corrected || selected.content.as_deref() != Ok(expectation.replacement.as_str())
    {
        return Err("the media review does not show the correction".to_owned());
    }
    if selected
        .machine_output
        .as_ref()
        .is_none_or(|output| output.as_deref() != Ok(expectation.transcript.as_str()))
    {
        return Err("the media review does not keep the machine output it replaced".to_owned());
    }
    machine_output_is_pinned(&space, machine, &expectation.transcript)
}

/// Correcting a passage or text that changed since it was shown is a
/// conflict, not a correction of something else.
fn stale_correction_is_refused(
    space: &Space,
    capture: mneme_core::SourcePin,
    replaced: mneme_core::SourcePin,
    shown: mneme_core::SourceSpan,
) -> Result<(), String> {
    let stale = space
        .vault
        .correct_recognized_segment(&mneme_desktop::model::media::SegmentEdit {
            capture,
            text: replaced,
            segment: 0,
            span: shown,
            replacement: "a second correction".to_owned(),
        });
    if matches!(stale, Err(mneme_desktop::model::UiError::Conflict(_))) {
        Ok(())
    } else {
        Err(format!(
            "a correction of a changed passage or text was not refused as a conflict: {stale:?}"
        ))
    }
}

/// The machine output stays readable at its pin for every citation that
/// named it.
fn machine_output_is_pinned(
    space: &Space,
    machine: mneme_core::SourcePin,
    transcript: &str,
) -> Result<(), String> {
    let mut workspace = space.workspace()?;
    let view = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .view()
        .map_err(err)?;
    let original = view
        .source_at(machine.source(), machine.revision())
        .and_then(|source| view.source_status_for(&source))
        .map_err(err)?;
    if original != mneme_memory::SourceStatus::Retained(transcript.as_bytes().to_vec()) {
        return Err("the machine output is no longer readable at its pin".to_owned());
    }
    Ok(())
}

fn late_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: LateCase = super::ui::decode(case)?;
    let space = Space::new()?;
    let scope = space.scope();
    let capture = space.capture_audio(1, &scope)?;
    let document = space.note(
        &expectation.title,
        mneme_notes::linking::media::Medium::Audio,
        capture.0,
    )?;
    let last = u64::try_from(expectation.transcript.len())
        .map_err(err)?
        .saturating_sub(1);
    let machine = space.recognize(
        &scope,
        capture,
        &complete(
            13,
            &expectation.transcript,
            vec![(span(0, last)?, audio(0, 3000)?)],
        ),
    )?;
    space
        .vault
        .correct_recognized_segment(&mneme_desktop::model::media::SegmentEdit {
            capture: capture.0,
            text: machine,
            segment: 0,
            span: span(0, last)?,
            replacement: expectation.replacement.clone(),
        })
        .map_err(err)?;
    // A newer machine result arrives after the correction.
    let late = space.recognize(
        &scope,
        capture,
        &complete(14, &expectation.late_transcript, Vec::new()),
    )?;
    let review = space.vault.media_review(document).map_err(err)?;
    let medium = review.medium(capture.0).ok_or("the memo lost its medium")?;
    let is_correction_kept = medium.selected.len() == 1 && medium.selected[0].is_corrected;
    let is_late_alternative = medium.alternatives.iter().any(|text| text.pin == late);
    if !is_correction_kept || !is_late_alternative {
        return Err("the late result replaced the correction or vanished".to_owned());
    }
    if !space.search(&expectation.late_word)?.hits.is_empty() {
        return Err("the late result is searched as the memo's text".to_owned());
    }
    let selected: Vec<mneme_core::SourcePin> =
        medium.selected.iter().map(|text| text.pin).collect();
    choosing_makes_it_the_text(
        &space,
        document,
        (capture.0, late),
        (&selected, &expectation),
    )
}

/// Choosing the late result deliberately makes it the corrected, searched
/// text.
fn choosing_makes_it_the_text(
    space: &Space,
    document: mneme_core::RecordId,
    (capture, late): (mneme_core::SourcePin, mneme_core::SourcePin),
    (selected, expectation): (&[mneme_core::SourcePin], &LateCase),
) -> Result<(), String> {
    // A choice made against a selection that is no longer current is refused.
    let stale = space.vault.choose_recognized_text(capture, late, &[late]);
    if !matches!(stale, Err(mneme_desktop::model::UiError::Conflict(_))) {
        return Err(format!(
            "a choice against a stale selection was not a conflict: {stale:?}"
        ));
    }
    space
        .vault
        .choose_recognized_text(capture, late, selected)
        .map_err(err)?;
    let review = space.vault.media_review(document).map_err(err)?;
    let medium = review.medium(capture).ok_or("the memo lost its medium")?;
    let is_chosen = medium.selected.len() == 1
        && medium.selected[0].is_corrected
        && medium.selected[0].content.as_deref() == Ok(expectation.late_transcript.as_str());
    if !is_chosen || space.search(&expectation.late_word)?.hits.is_empty() {
        return Err("the chosen result is not the memo's searched text".to_owned());
    }
    Ok(())
}

fn truthful_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: TranscriptCase = super::ui::decode(case)?;
    let space = Space::new()?;
    let scope = space.scope();
    let capture = space.capture_audio(1, &scope)?;
    let document = space.note(
        &expectation.title,
        mneme_notes::linking::media::Medium::Audio,
        capture.0,
    )?;
    let machine = space.recognize(
        &scope,
        capture,
        &complete(
            15,
            &expectation.transcript,
            segments(&expectation.segments)?,
        ),
    )?;
    // A free edit of the whole text declares its alignment invalidated.
    let correction = mneme_core::CorrectionProvenance::new(
        ACTOR,
        "rewrote the transcript",
        mneme_core::AlignmentDisposition::Invalidated,
    )
    .map_err(err)?;
    let (record, blob) = mneme_memory::build_corrected_source(
        machine,
        mneme_core::RevisionId::from_bytes(identity(15, 9)),
        &scope,
        mneme_memory::SourceOptions {
            bytes: expectation.transcript.to_uppercase().as_bytes(),
            media_type: "text/plain; charset=utf-8",
            entity: None,
            path_hint: None,
        },
        &correction,
    )
    .map_err(err)?;
    space.commit(&scope, "free-edit", (vec![record], vec![blob]))?;
    let passage = only_passage(&space.search(&expectation.query)?)?.clone();
    if passage.location.is_some() || !passage.is_alignment_invalidated {
        return Err("an unaligned passage claimed a location".to_owned());
    }
    // Pruning the original leaves the text, and says the original is gone.
    let mut workspace = space.workspace()?;
    prune(&mut workspace, &scope, capture.0)?;
    let review = space.vault.media_review(document).map_err(err)?;
    let medium = review.medium(capture.0).ok_or("the memo lost its medium")?;
    let is_pruned_shown = matches!(&medium.original, mneme_desktop::model::media::Original::Unavailable(reason) if reason.contains("pruned"));
    let selected = medium
        .selected
        .first()
        .ok_or("the edited text is not selected")?;
    if !is_pruned_shown || !selected.is_alignment_invalidated || !selected.segments.is_empty() {
        return Err("the review misstates the original or the alignment".to_owned());
    }
    match space.vault.medium_bytes(capture.0) {
        Err(error) if error.to_string().contains("pruned") => Ok(()),
        other => Err(format!("playback of a pruned original returned {other:?}")),
    }
}

fn prune(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    capture: mneme_core::SourcePin,
) -> Result<(), String> {
    retain(
        workspace,
        scope,
        capture,
        mneme_retention::OperationKind::SourcePruning,
    )
}

pub(super) fn retain(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    capture: mneme_core::SourcePin,
    operation: mneme_retention::OperationKind,
) -> Result<(), String> {
    let request = mneme_retention::Request {
        actor: ACTOR.to_owned(),
        scope: scope.clone(),
        base_revision: workspace.current_revision().map_err(err)?,
        idempotency_key: format!("{operation:?}-{}", capture.source().to_hex()),
        operation,
        selector: mneme_retention::Selector::Source(capture.source()),
        effective: None,
        policy: mneme_retention::Policy {
            version: mneme_retention::POLICY_VERSION.to_owned(),
            retain_assertion_after_prune: true,
            block_content_replay: true,
            retain_withdrawn_evidence_metadata: true,
        },
    };
    mneme_retention::Engine::new(workspace)
        .execute(request)
        .map(|_| ())
        .map_err(err)
}

fn claims_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: TranscriptCase = super::ui::decode(case)?;
    let space = Space::new()?;
    let scope = space.scope();
    let capture = space.capture_audio(1, &scope)?;
    space.note(
        &expectation.title,
        mneme_notes::linking::media::Medium::Audio,
        capture.0,
    )?;
    space.recognize(
        &scope,
        capture,
        &complete(
            16,
            &expectation.transcript,
            segments(&expectation.segments)?,
        ),
    )?;
    if only_passage(&space.search(&expectation.query)?)?.is_corrected {
        return Err("machine text is labelled as a person's correction".to_owned());
    }
    if space
        .agent_citations(&expectation.query, capture.0)?
        .is_empty()
    {
        return Err("agent recall does not find the machine text".to_owned());
    }
    let workspace = space.workspace()?;
    let snapshot = workspace.snapshot().map_err(err)?;
    let has_assertion = snapshot
        .records
        .iter()
        .any(|record| record.kind == mneme_core::RecordKind::Assertion);
    if has_assertion {
        return Err("searching machine text created or accepted a claim".to_owned());
    }
    Ok(())
}

fn scope_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ScopeCase = super::ui::decode(case)?;
    let space = Space::new()?;
    let scope = space.scope();
    other_scope_is_denied(&space, &expectation)?;
    // Partial recognition is labelled as partial.
    let capture = space.capture_audio(3, &scope)?;
    let document = space.note(
        &expectation.title,
        mneme_notes::linking::media::Medium::Audio,
        capture.0,
    )?;
    space.recognize(
        &scope,
        capture,
        &RunSpec {
            byte: 18,
            text: &expectation.partial_transcript,
            segments: Vec::new(),
            status: mneme_core::RecognitionStatus::Partial,
            coverage: (1, 2),
        },
    )?;
    let review = space.vault.media_review(document).map_err(err)?;
    let coverage = review
        .medium(capture.0)
        .and_then(|medium| medium.selected.first())
        .map(|text| text.coverage);
    if coverage != Some((1, 2)) {
        return Err(format!(
            "partial recognition reported coverage {coverage:?}"
        ));
    }
    // Forgetting the capture forgets its text.
    let partial_word = expectation
        .partial_transcript
        .split_whitespace()
        .last()
        .ok_or("the partial transcript is empty")?;
    if space.search(partial_word)?.hits.is_empty() {
        return Err("the partial text was not searched before forgetting".to_owned());
    }
    let mut workspace = space.workspace()?;
    retain(
        &mut workspace,
        &scope,
        capture.0,
        mneme_retention::OperationKind::Forget,
    )?;
    if !space.search(partial_word)?.hits.is_empty() {
        return Err("a forgotten capture's text is still searched".to_owned());
    }
    let review = space.vault.media_review(document).map_err(err)?;
    let is_gone = review.medium(capture.0).is_some_and(|medium| {
        medium.selected.is_empty()
            && matches!(
                medium.original,
                mneme_desktop::model::media::Original::Unavailable(_)
            )
    });
    if !is_gone {
        return Err("a forgotten capture is still shown".to_owned());
    }
    Ok(())
}

/// A note embedding a capture from another scope shows none of its text.
fn other_scope_is_denied(space: &Space, expectation: &ScopeCase) -> Result<(), String> {
    let elsewhere =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "elsewhere").map_err(err)?;
    let foreign = space.capture_audio(2, &elsewhere)?;
    let foreign_note = space.note(
        "Foreign memo",
        mneme_notes::linking::media::Medium::Audio,
        foreign.0,
    )?;
    space.recognize(
        &elsewhere,
        foreign,
        &complete(17, &expectation.transcript, Vec::new()),
    )?;
    if !space.search(&expectation.query)?.hits.is_empty() {
        return Err("text recognized in another scope was searched".to_owned());
    }
    let review = space.vault.media_review(foreign_note).map_err(err)?;
    let medium = review
        .medium(foreign.0)
        .ok_or("the foreign medium is not listed")?;
    let is_denied = matches!(
        medium.original,
        mneme_desktop::model::media::Original::Unavailable(_)
    ) && medium.selected.is_empty();
    if !is_denied {
        return Err("another scope's capture was shown".to_owned());
    }
    Ok(())
}
