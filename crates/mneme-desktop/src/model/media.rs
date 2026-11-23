//! The media a note references and their recognized text, for review.
//!
//! A note references retained media through pinned targets. Each medium's
//! recognized text is read with the engine's selection: one selected text for
//! each part of the capture, a corrected text before machine output, and the
//! rest as alternatives. A correction is a new revision of the text shown,
//! committed only while that revision is still current, so neither a
//! background result nor another writer is ever overwritten. Choosing an
//! alternative is a correction of it.

/// Bytes of one medium read for playback or display.
pub const MAX_MEDIA_BYTES: usize = 64 * 1024 * 1024;
const TEXT_MEDIA_TYPE: &str = "text/plain; charset=utf-8";

pub mod ink;
pub mod intake;
pub mod pages;

/// One aligned segment of a recognized text.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    /// Inclusive byte span in the text revision.
    pub span: mneme_core::SourceSpan,
    pub text: String,
    /// Where the segment lies on the capture, when it can be mapped there.
    pub location: Option<mneme_core::MediaLocation>,
    /// The pipeline's block identity, reading class and order, not a truth claim.
    pub block: Option<mneme_core::RecognitionBlock>,
}

/// One recognized text of a medium at its current revision.
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    pub pin: mneme_core::SourcePin,
    /// The text, or why it cannot be shown.
    pub content: Result<String, String>,
    pub is_corrected: bool,
    pub is_alignment_invalidated: bool,
    /// Aligned segments in text order.
    pub segments: Vec<Segment>,
    /// The recognizer's model identity.
    pub model: String,
    /// The part of the capture the text covers.
    pub covers: mneme_core::CapturePart,
    /// Units recognized of the units the run attempted.
    pub coverage: (u64, u64),
    /// Exact model/runtime/preprocessing/configuration identities for inspection.
    pub provenance: String,
    /// Provider scores and alternate readings as telemetry, never confidence in truth.
    pub telemetry: Vec<String>,
    /// The recognizer's page report: raster frames, the turn it undid, and
    /// the regions it detected but could not read. Its detected regions are
    /// not exhaustive coverage of the page.
    pub page: Option<mneme_core::RecognitionPage>,
    /// For a corrected text, the recognizer's output the correction replaced:
    /// an earlier revision, shown on request and never searched.
    pub machine_output: Option<Result<String, String>>,
}

/// Whether a medium's original bytes can be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Original {
    Retained,
    /// The original's bytes are arriving from another device: chunks held of
    /// the chunks it has. Its texts arrive with it.
    Arriving {
        received: u32,
        total: u32,
    },
    /// The original is pruned, erased, outside the vault's scope or missing.
    Unavailable(String),
}

/// The originals of a scope whose bytes are arriving from another device,
/// with the chunks held of the chunks each has.
type Arrivals = std::collections::BTreeMap<mneme_core::SourcePin, (u32, u32)>;

/// One medium a note references.
#[derive(Clone, Debug, PartialEq)]
pub struct Medium {
    pub kind: mneme_notes::linking::media::Medium,
    /// The referenced capture revision.
    pub pin: mneme_core::SourcePin,
    pub original: Original,
    pub media_type: Option<String>,
    pub extent: Option<mneme_core::MediaExtent>,
    /// The pixel frame of a page original, which page regions may use.
    pub frame: Option<mneme_core::CoordinateFrame>,
    /// The selected text for each recognized part, in capture order.
    pub selected: Vec<Text>,
    /// Other texts of the same parts, most preferred first.
    pub alternatives: Vec<Text>,
}

/// The media of one note at one committed revision.
#[derive(Clone, Debug, PartialEq)]
pub struct Review {
    pub document: mneme_core::RecordId,
    pub revision: mneme_core::WorkspaceRevisionId,
    pub media: Vec<Medium>,
}

impl Review {
    /// The medium with this capture pin.
    pub fn medium(&self, capture: mneme_core::SourcePin) -> Option<&Medium> {
        self.media.iter().find(|medium| medium.pin == capture)
    }
}

/// A correction of one segment of a recognized text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SegmentEdit {
    pub capture: mneme_core::SourcePin,
    /// The text revision the editor showed.
    pub text: mneme_core::SourcePin,
    /// The segment's position in that revision, in text order.
    pub segment: usize,
    /// The segment's span as the editor showed it; a different segment at
    /// that position is a conflict.
    pub span: mneme_core::SourceSpan,
    pub replacement: String,
}

/// A memory view with the retained history recognized text needs, at the
/// revision `reads` describes. A correction's bytes are read through its
/// predecessors, which a document session's view does not hold.
pub(crate) fn recognition_view(
    workspace: &mut mneme_store::Workspace,
    reads: &mneme_doc::DocumentReads,
) -> Result<mneme_memory::View, super::UiError> {
    let view = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator)
        .view_at(Some(reads.eligibility_generation()))?;
    if view.revision() == reads.revision() {
        Ok(view)
    } else {
        Err(super::UiError::Conflict(
            "the workspace changed while the note was read; read it again".to_owned(),
        ))
    }
}

impl crate::notes::Vault {
    /// The media `document` references, with their recognized text.
    pub fn media_review(&self, document: mneme_core::RecordId) -> Result<Review, super::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let reads = mneme_doc::Documents::new(&mut workspace).current_reads()?;
        let is_in_scope = reads
            .list_sources_in(self.scope())
            .iter()
            .any(|source| source.document_id == document);
        if !is_in_scope {
            return Err(super::UiError::Denied);
        }
        let bytes = reads.source_bytes(document)?;
        let source = String::from_utf8(bytes)
            .map_err(|_| super::UiError::State("the note source is not UTF-8".to_owned()))?;
        let references = mneme_notes::linking::media::references(&source);
        // A note without media needs no history view.
        let media = if references.is_empty() {
            Vec::new()
        } else {
            let arrivals = arrivals(&workspace, self.scope())?;
            let view = recognition_view(&mut workspace, &reads)?;
            references
                .into_iter()
                .map(|reference| medium(&view, self.scope(), &arrivals, reference))
                .collect()
        };
        Ok(Review {
            document,
            revision: reads.revision(),
            media,
        })
    }

    /// One audio original as the Media tab shows it, whatever note embeds
    /// it: its availability, selected texts and their located passages. An
    /// original outside the vault's scope is unavailable, with no text.
    pub fn capture_review(&self, capture: mneme_core::SourcePin) -> Result<Medium, super::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let reads = mneme_doc::Documents::new(&mut workspace).current_reads()?;
        let arrivals = arrivals(&workspace, self.scope())?;
        let view = recognition_view(&mut workspace, &reads)?;
        let kind = view
            .source_at(capture.source(), capture.revision())
            .ok()
            .filter(|source| source.record.scope == *self.scope())
            .map_or(
                mneme_notes::linking::media::Medium::Audio,
                |source| match source.media_extent {
                    Some(mneme_core::MediaExtent::InkPages { .. }) => {
                        mneme_notes::linking::media::Medium::Ink
                    }
                    Some(mneme_core::MediaExtent::Pages { .. }) => {
                        mneme_notes::linking::media::Medium::Image
                    }
                    _ => mneme_notes::linking::media::Medium::Audio,
                },
            );
        Ok(medium(
            &view,
            self.scope(),
            &arrivals,
            mneme_notes::linking::media::Reference {
                medium: kind,
                source: capture.source(),
                revision: capture.revision(),
            },
        ))
    }

    /// Where a recall citation lies on one of `captures`, the captures notes
    /// reference: a citation names the media its passage was aligned to,
    /// which may be a processed copy of the capture.
    pub fn citation_on_capture(
        &self,
        captures: &[mneme_core::SourcePin],
        media: mneme_core::SourcePin,
        location: &mneme_core::MediaLocation,
    ) -> Result<Option<(mneme_core::SourcePin, mneme_core::MediaLocation)>, super::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let view =
            mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
        Ok(captures.iter().find_map(|capture| {
            view.location_on_capture(*capture, media, location)
                .map(|mapped| (*capture, mapped))
        }))
    }

    /// The original bytes of a retained medium in the vault's scope, within
    /// the bound for displaying one.
    pub fn medium_bytes(&self, capture: mneme_core::SourcePin) -> Result<Vec<u8>, super::UiError> {
        self.original_bytes(capture, MAX_MEDIA_BYTES)
    }

    /// The original bytes of a retained audio original in the vault's scope,
    /// within the bound an audio import admits, for planning its
    /// transcription and playing it.
    pub fn audio_bytes(&self, capture: mneme_core::SourcePin) -> Result<Vec<u8>, super::UiError> {
        self.original_bytes(capture, super::audio::MAX_AUDIO_BYTES)
    }

    fn original_bytes(
        &self,
        capture: mneme_core::SourcePin,
        bound: usize,
    ) -> Result<Vec<u8>, super::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let view =
            mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
        let source = view.source_at(capture.source(), capture.revision())?;
        if source.record.scope != *self.scope() {
            return Err(super::UiError::Denied);
        }
        match view.source_status_for(&source)? {
            mneme_memory::SourceStatus::Retained(bytes) if bytes.len() <= bound => Ok(bytes),
            mneme_memory::SourceStatus::Retained(_) => Err(super::UiError::State(format!(
                "the original exceeds the {bound}-byte bound for reading it"
            ))),
            status @ (mneme_memory::SourceStatus::Pruned
            | mneme_memory::SourceStatus::Erased
            | mneme_memory::SourceStatus::Inaccessible(_)
            | mneme_memory::SourceStatus::Corrupt(_)) => Err(super::UiError::State(format!(
                "the original is {}",
                unavailable_reason(&status)
            ))),
        }
    }

    /// Replace the text of one segment of the text the editor showed, as a
    /// correction that keeps every segment's alignment.
    pub fn correct_recognized_segment(&self, edit: &SegmentEdit) -> Result<String, super::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let base = workspace.current_revision()?;
        let view =
            mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
        let shown = shown_text(&view, self.scope(), edit.capture, edit.text)?;
        let is_same_passage = shown
            .segments
            .get(edit.segment)
            .is_some_and(|segment| segment.text_span == edit.span);
        if !is_same_passage {
            return Err(super::UiError::Conflict(
                "the passage changed since it was shown; read it again".to_owned(),
            ));
        }
        let spans: Vec<mneme_core::SourceSpan> = shown
            .segments
            .iter()
            .map(|segment| segment.text_span)
            .collect();
        let corrected = mneme_notes::linking::media::correct_segment(
            &shown.content,
            &spans,
            edit.segment,
            &edit.replacement,
        )
        .map_err(|refusal| super::UiError::State(refusal_message(&refusal).to_owned()))?;
        let seed = format!(
            "recognition-correction:{}:{}:{}:{}",
            edit.text.source().to_hex(),
            edit.text.revision().to_hex(),
            edit.segment,
            mneme_core::ContentDigest::of_source_bytes(edit.replacement.as_bytes()).to_hex()
        );
        let aligned = shown
            .segments
            .iter()
            .zip(corrected.spans)
            .filter_map(|(segment, span)| span.map(|span| (segment, span)))
            .map(|(segment, span)| {
                mneme_core::SourceSpan::new(span.start, span.end).map(|span| (segment, span))
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| super::UiError::State(error.to_string()))?;
        let correction = Correction {
            seed,
            predecessor: edit.text,
            bytes: corrected.text.into_bytes(),
            edit: format!("corrected segment {}", edit.segment.saturating_add(1)),
            aligned,
        };
        self.commit_correction(&mut workspace, &correction, base)?;
        Ok("corrected the recognized text".to_owned())
    }

    /// Make an alternative the selected text of its part: a correction of it
    /// with the same text and alignment. `selected` is the selection the
    /// reviewer saw; a different selection now is a conflict.
    pub fn choose_recognized_text(
        &self,
        capture: mneme_core::SourcePin,
        alternative: mneme_core::SourcePin,
        selected: &[mneme_core::SourcePin],
    ) -> Result<String, super::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let base = workspace.current_revision()?;
        let view =
            mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
        let current = view.capture_texts(capture, self.scope()).selected;
        let is_same_selection = current.len() == selected.len()
            && current.iter().all(|text| selected.contains(&text.pin));
        if !is_same_selection {
            return Err(super::UiError::Conflict(
                "the selected text changed since it was shown; read it again".to_owned(),
            ));
        }
        let shown = shown_text(&view, self.scope(), capture, alternative)?;
        let correction = Correction {
            seed: format!(
                "recognition-choice:{}:{}",
                alternative.source().to_hex(),
                alternative.revision().to_hex()
            ),
            predecessor: alternative,
            bytes: shown.content.into_bytes(),
            edit: "chosen over the selected text".to_owned(),
            aligned: shown
                .segments
                .iter()
                .map(|segment| (segment, segment.text_span))
                .collect(),
        };
        self.commit_correction(&mut workspace, &correction, base)?;
        Ok("chose the recognized text".to_owned())
    }

    fn commit_correction(
        &self,
        workspace: &mut mneme_store::Workspace,
        correction: &Correction<'_>,
        base: mneme_core::WorkspaceRevisionId,
    ) -> Result<(), super::UiError> {
        let revision = super::derived_revision_id(&correction.seed)?;
        let pin = mneme_core::SourcePin::new(correction.predecessor.source(), revision);
        let alignment = if correction.aligned.is_empty() {
            mneme_core::AlignmentDisposition::Invalidated
        } else {
            mneme_core::AlignmentDisposition::Updated
        };
        let provenance =
            mneme_core::CorrectionProvenance::new(self.actor(), correction.edit.clone(), alignment)
                .map_err(|message| super::UiError::State(message.to_owned()))?;
        let (record, blob) = mneme_memory::build_corrected_source(
            correction.predecessor,
            revision,
            self.scope(),
            mneme_memory::SourceOptions {
                bytes: &correction.bytes,
                media_type: TEXT_MEDIA_TYPE,
                entity: None,
                path_hint: None,
            },
            &provenance,
        )?;
        let mut records = Vec::with_capacity(correction.aligned.len().saturating_add(1));
        records.push(record);
        for (ordinal, (segment, span)) in correction.aligned.iter().enumerate() {
            let seed = format!("{}:segment:{ordinal}", correction.seed);
            records.push(mneme_memory::build_recognition_segment(
                super::derived_record_id(&seed)?,
                super::derived_revision_id(&seed)?,
                self.scope(),
                mneme_memory::RecognitionSegmentOptions {
                    run: None,
                    text_source: pin,
                    span: *span,
                    media_source: segment.media_source,
                    media_digest: segment.media_digest,
                    location: &segment.location,
                    block: segment.block.as_ref(),
                },
            )?);
        }
        mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator)
            .commit_at_base(
                mneme_memory::Batch {
                    actor: self.actor().to_owned(),
                    scope: self.scope().clone(),
                    idempotency_key: correction.seed.clone(),
                    records,
                    source_blobs: vec![blob],
                    publications: Vec::new(),
                },
                base,
            )
            .map(|_| ())
            .map_err(stale_as_conflict)
    }
}

/// One correction to commit: the new text and the segments it keeps aligned.
struct Correction<'a> {
    seed: String,
    predecessor: mneme_core::SourcePin,
    bytes: Vec<u8>,
    edit: String,
    aligned: Vec<(
        &'a mneme_memory::RecognitionSegmentView,
        mneme_core::SourceSpan,
    )>,
}

/// A text the reviewer saw, still current and in the vault's scope.
struct Shown {
    content: String,
    segments: Vec<mneme_memory::RecognitionSegmentView>,
}

/// Why a correction cannot keep the text's alignment, for the reader.
const fn refusal_message(refusal: &mneme_notes::linking::media::Refusal) -> &'static str {
    match refusal {
        mneme_notes::linking::media::Refusal::NoSuchSegment => {
            "the passage is no longer in the text"
        }
        mneme_notes::linking::media::Refusal::SpanOutsideText => {
            "a passage lies outside the text or splits a character"
        }
        mneme_notes::linking::media::Refusal::OverlappingSegments => {
            "two passages share text, so one cannot be corrected without moving the other"
        }
    }
}

fn shown_text(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    capture: mneme_core::SourcePin,
    text: mneme_core::SourcePin,
) -> Result<Shown, super::UiError> {
    let selection = view.capture_texts(capture, scope);
    let is_known = selection
        .selected
        .iter()
        .chain(&selection.alternatives)
        .any(|known| known.pin == text && known.run.record.scope == *scope);
    if !is_known {
        return Err(super::UiError::Conflict(
            "the recognized text changed since it was shown".to_owned(),
        ));
    }
    let source = view.source_at(text.source(), text.revision())?;
    let content = match view.source_status_for(&source)? {
        mneme_memory::SourceStatus::Retained(bytes) => String::from_utf8(bytes)
            .map_err(|_| super::UiError::State("the recognized text is not UTF-8".to_owned()))?,
        status @ (mneme_memory::SourceStatus::Pruned
        | mneme_memory::SourceStatus::Erased
        | mneme_memory::SourceStatus::Inaccessible(_)
        | mneme_memory::SourceStatus::Corrupt(_)) => {
            return Err(super::UiError::State(format!(
                "the recognized text is {}",
                unavailable_reason(&status)
            )));
        }
    };
    let mut segments = view.recognition_segments_for_source(text.source(), text.revision());
    segments.sort_by_key(|segment| (segment.text_span.start(), segment.text_span.end()));
    Ok(Shown { content, segments })
}

/// The originals of `scope` arriving from other devices. Another scope's
/// transfers are never named.
fn arrivals(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<Arrivals, super::UiError> {
    let pending = mneme_memory::exchange::pending_assets(workspace).map_err(|error| {
        super::UiError::State(format!("the arriving originals cannot be read: {error}"))
    })?;
    Ok(pending
        .into_iter()
        .filter(|asset| asset.scope == *scope)
        .map(|asset| {
            (
                mneme_core::SourcePin::new(asset.source, asset.revision),
                (asset.received, asset.total),
            )
        })
        .collect())
}

fn medium(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    arrivals: &Arrivals,
    reference: mneme_notes::linking::media::Reference,
) -> Medium {
    let pin = mneme_core::SourcePin::new(reference.source, reference.revision);
    let source = view
        .source_at(reference.source, reference.revision)
        .ok()
        .filter(|source| source.record.scope == *scope);
    let Some(source) = source else {
        let original = arrivals.get(&pin).map_or_else(
            || {
                Original::Unavailable(
                    "the original is not in this vault's scope or no longer exists".to_owned(),
                )
            },
            |(received, total)| Original::Arriving {
                received: *received,
                total: *total,
            },
        );
        return Medium {
            kind: reference.medium,
            pin,
            original,
            media_type: None,
            extent: None,
            frame: None,
            selected: Vec::new(),
            alternatives: Vec::new(),
        };
    };
    let selection = view.capture_texts(pin, scope);
    let texts = |texts: &[mneme_memory::beliefs::captures::Text]| -> Vec<Text> {
        texts.iter().map(|text| shown(view, pin, text)).collect()
    };
    Medium {
        kind: reference.medium,
        pin,
        original: match source.availability {
            mneme_memory::SourceAvailability::Retained => Original::Retained,
            mneme_memory::SourceAvailability::Pruned => {
                Original::Unavailable("the original was pruned".to_owned())
            }
            mneme_memory::SourceAvailability::Erased => {
                Original::Unavailable("the original was erased".to_owned())
            }
            mneme_memory::SourceAvailability::Inaccessible => {
                Original::Unavailable("the original is inaccessible".to_owned())
            }
            mneme_memory::SourceAvailability::Corrupt { reason }
            | mneme_memory::SourceAvailability::Unavailable { reason } => {
                Original::Unavailable(format!("the original is unavailable: {reason}"))
            }
        },
        media_type: source.media_type.map(|symbol| symbol.as_str().to_owned()),
        extent: source.media_extent,
        frame: source.media_frame,
        selected: texts(&selection.selected),
        alternatives: texts(&selection.alternatives),
    }
}

fn shown(
    view: &mneme_memory::View,
    capture: mneme_core::SourcePin,
    text: &mneme_memory::beliefs::captures::Text,
) -> Text {
    let content = read_text(view, text.pin);
    let mut segments: Vec<Segment> = text
        .segments
        .iter()
        .map(|segment| Segment {
            span: segment.text_span,
            text: content
                .as_deref()
                .ok()
                .and_then(|content| span_text(content, segment.text_span))
                .unwrap_or_default()
                .to_owned(),
            location: view.location_on_capture(capture, segment.media_source, &segment.location),
            block: segment.block.clone(),
        })
        .collect();
    segments.sort_by_key(|segment| (segment.span.start(), segment.span.end()));
    Text {
        pin: text.pin,
        content,
        is_corrected: text.is_corrected,
        is_alignment_invalidated: text.is_alignment_invalidated,
        segments,
        model: text.run.model.clone(),
        covers: text.run.covers,
        coverage: (text.run.coverage.completed(), text.run.coverage.total()),
        provenance: format!(
            "model: {}\nruntime: {}\nadapter: {}\npreprocessing: {}\nconfiguration: {}",
            text.run.model,
            text.run.runtime,
            text.run.adapter,
            text.run.preprocessing,
            text.run.configuration,
        ),
        telemetry: text
            .run
            .scores
            .iter()
            .map(|score| {
                format!(
                    "provider telemetry · {} · {} = {}",
                    score.provider(),
                    score.metric(),
                    score.value()
                )
            })
            .chain(text.run.alternatives.iter().map(|alternative| {
                let score = alternative
                    .score()
                    .map_or_else(String::new, |score| format!(" · provider score {score}"));
                format!("alternate reading: {}{score}", alternative.text())
            }))
            .collect(),
        page: text.run.page.clone(),
        machine_output: (text.is_corrected && text.run.output != text.pin)
            .then(|| read_text(view, text.run.output)),
    }
}

/// A recognizer's page report as plain lines: raster frames, the turn it
/// undid, its block coverage, and each region it detected but could not
/// read. Detection is not exhaustive coverage, and no detection is not a
/// blank page.
pub fn page_report(page: &mneme_core::RecognitionPage) -> Vec<String> {
    report_lines(page, "input", "outlined on the original")
}

pub(crate) const NO_READABLE_INK: &str =
    "No readable text in this selection; this is not evidence that the ink page is blank.";

/// An ink report measures the selection's derivative, not the whole original.
pub(crate) fn ink_page_report(page: &mneme_core::RecognitionPage) -> Vec<String> {
    report_lines(
        page,
        "selected-stroke raster",
        "region mapped to the original page",
    )
}

fn report_lines(page: &mneme_core::RecognitionPage, input: &str, placement: &str) -> Vec<String> {
    let (source_width, source_height) = page.source_dimensions();
    let (processed_width, processed_height) = page.processed_dimensions();
    let coverage = page.reported_coverage().map_or_else(
        || "unknown: no block was detected, which does not show the page is blank".to_owned(),
        |coverage| {
            format!(
                "{} of {} detected blocks read",
                coverage.completed(),
                coverage.total()
            )
        },
    );
    let mut lines = Vec::with_capacity(page.missing().len().saturating_add(2));
    lines.push(format!(
        "Page {} report: {input} {source_width}×{source_height} px, read as {processed_width}×{processed_height} px after a {}° counter-clockwise turn, mapped back to the original",
        page.index().saturating_add(1),
        page.orientation_ccw_degrees()
    ));
    lines.push(format!(
        "Block coverage: {coverage}; {} detected regions, not exhaustive coverage of the page",
        page.detections().len()
    ));
    for region in page.missing() {
        let order = region.order().map_or_else(
            || "order unknown".to_owned(),
            |order| format!("order {order}"),
        );
        lines.push(format!(
            "Unread {} block {} ({order}); {placement}",
            region.label(),
            region.identity()
        ));
    }
    lines
}

/// The bytes of one recognized text revision, or why they cannot be shown.
fn read_text(view: &mneme_memory::View, pin: mneme_core::SourcePin) -> Result<String, String> {
    view.source_at(pin.source(), pin.revision())
        .map_err(|error| error.to_string())
        .and_then(|source| {
            view.source_status_for(&source)
                .map_err(|error| error.to_string())
        })
        .and_then(|status| match status {
            mneme_memory::SourceStatus::Retained(bytes) => {
                String::from_utf8(bytes).map_err(|_| "the recognized text is not UTF-8".to_owned())
            }
            status @ (mneme_memory::SourceStatus::Pruned
            | mneme_memory::SourceStatus::Erased
            | mneme_memory::SourceStatus::Inaccessible(_)
            | mneme_memory::SourceStatus::Corrupt(_)) => Err(format!(
                "the recognized text is {}",
                unavailable_reason(&status)
            )),
        })
}

fn span_text(content: &str, span: mneme_core::SourceSpan) -> Option<&str> {
    let start = usize::try_from(span.start()).ok()?;
    let end = usize::try_from(span.end()).ok()?.checked_add(1)?;
    content.get(start..end)
}

const fn unavailable_reason(status: &mneme_memory::SourceStatus) -> &'static str {
    match status {
        mneme_memory::SourceStatus::Retained(_) => "retained",
        mneme_memory::SourceStatus::Pruned => "pruned",
        mneme_memory::SourceStatus::Erased => "erased",
        mneme_memory::SourceStatus::Inaccessible(_) => "inaccessible",
        mneme_memory::SourceStatus::Corrupt(_) => "corrupt",
    }
}

/// A commit whose base moved means the text changed since it was shown.
fn stale_as_conflict(error: mneme_memory::EvidenceError) -> super::UiError {
    match error {
        mneme_memory::EvidenceError::Store(
            mneme_store::Failure::StaleBase { .. } | mneme_store::Failure::BarrierAdvanced { .. },
        ) => super::UiError::Conflict(
            "the workspace changed while the correction was saved; review it again".to_owned(),
        ),
        other => super::UiError::from(other),
    }
}

/// Which durable recognition request a command addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// The newest existing request, so a retry resumes it after a restart.
    Newest,
    /// A new request, so completed work runs again as another result.
    Reprocess,
}

/// The most deliberate reprocess requests one recognizer configuration keeps.
pub const MAX_REPROCESS_REQUESTS: u32 = 128;

/// Address a recognition job's durable request. The base job is the shared
/// initial request and each deliberate reprocess takes the next suffix, so
/// after a restart a retry finds the newest request instead of continuing an
/// already complete one.
pub fn requested_job(
    vault: &crate::notes::Vault,
    mut job: mneme_consolidation::recognition::Job,
    request: Request,
) -> Result<mneme_consolidation::recognition::Job, String> {
    let workspace = vault
        .open_workspace_handle()
        .map_err(|error| error.to_string())?;
    let base = std::mem::take(&mut job.job_id);
    job.job_id = String::with_capacity(base.len().saturating_add(24));
    for index in 1..=MAX_REPROCESS_REQUESTS {
        set_request(&mut job.job_id, &base, index)?;
        let found = mneme_consolidation::recognition::status(&workspace, &job)
            .map_err(|error| error.to_string())?;
        if found.is_none() {
            if request == Request::Newest {
                set_request(&mut job.job_id, &base, index.saturating_sub(1))?;
            }
            return Ok(job);
        }
    }
    match request {
        Request::Reprocess => Err("this pinned recognizer already has 128 retained reprocess requests; choose a new recognizer configuration for another result".to_owned()),
        Request::Newest => Ok(job),
    }
}

fn set_request(identity: &mut String, base: &str, index: u32) -> Result<(), String> {
    use std::fmt::Write as _;
    identity.clear();
    identity.push_str(base);
    if index > 0 {
        write!(identity, "-reprocess-{index}").map_err(|error| error.to_string())?;
    }
    Ok(())
}
