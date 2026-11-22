//! Synthetic surface-contract acceptance. These cases publish explicitly synthetic
//! recognition records, not pretend OCR. Real Paddle photo/PDF qualification is separate.

use serde::Deserialize;

const ACTOR: &str = "handwriting-surface-eval";
const PAGE_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAACCAIAAADwyuo0AAAAE0lEQVR4nGP4z8AARGDiPwMyBwBnsgf5Q2OaZwAAAABJRU5ErkJggg==";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Sample {
    title: String,
    blocks: Vec<Block>,
    query: String,
    replacement: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Block {
    text: String,
    identity: String,
    label: String,
    reading: String,
    order: u32,
    region: [f64; 4],
}

/// Declared coverage and telemetry of one synthetic publication.
#[derive(Clone, Copy)]
struct Publication {
    is_partial: bool,
    has_scores: bool,
}

impl Publication {
    const fn complete() -> Self {
        Self {
            is_partial: false,
            has_scores: false,
        }
    }

    const fn scored() -> Self {
        Self {
            is_partial: false,
            has_scores: true,
        }
    }

    const fn partial() -> Self {
        Self {
            is_partial: true,
            has_scores: false,
        }
    }
}

/// Identity shared by every record published for one synthetic recognition run.
struct RunIdentity {
    ordinal: u8,
    pin: mneme_core::SourcePin,
    run: mneme_core::RecordId,
    digest: mneme_core::ContentDigest,
}

struct Space {
    _temp: tempfile::TempDir,
    root: std::path::PathBuf,
    vault: mneme_desktop::notes::Vault,
    imported: mneme_desktop::model::media::pages::Imported,
    original: Vec<u8>,
}

impl Space {
    fn new(sample: &Sample) -> Result<Self, String> {
        let (temp, root, vault) = super::ui::fresh_vault()?;
        let original = mneme_core::base64::decode(PAGE_PNG).map_err(err)?;
        let imported = vault
            .import_pages(&original, &sample.title, "synthetic-grid.png", None)
            .map_err(err)?;
        Ok(Space {
            _temp: temp,
            root,
            vault,
            imported,
            original,
        })
    }

    fn review(&self) -> Result<mneme_desktop::model::media::Review, String> {
        self.vault.media_review(self.imported.document).map_err(err)
    }

    fn search(&self, query: &str) -> Result<mneme_notes::search::Report, String> {
        let index = self.vault.index().map_err(err)?;
        mneme_notes::search::run(&index, query, 10).map_err(mneme_notes::search::Refusal::reason)
    }

    /// Publish an attributed synthetic contract record. No executable/model stands in for Paddle.
    fn publish(
        &self,
        sample: &Sample,
        ordinal: u8,
        publication: Publication,
    ) -> Result<mneme_core::SourcePin, String> {
        let identity = RunIdentity {
            ordinal,
            pin: mneme_core::SourcePin::new(id(ordinal), revision(ordinal)),
            run: id(ordinal.saturating_add(1)),
            digest: mneme_core::ContentDigest::of_source_bytes(&self.original),
        };
        let text = assembled_text(sample);
        let (source, blob) = self.recognized_source(identity.pin, &text)?;
        let (segments, segment_ids) = self.segment_records(sample, &identity)?;
        let mut records = Vec::with_capacity(sample.blocks.len() + 2);
        records.push(source);
        records.extend(segments);
        records.push(self.recognized_run(&identity, publication, &segment_ids, &text)?);
        let mut workspace = self.vault.open_workspace_handle().map_err(err)?;
        mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
            .commit(mneme_memory::Batch {
                actor: ACTOR.to_owned(),
                scope: self.vault.scope().clone(),
                idempotency_key: format!("handwriting-fixture-{ordinal}"),
                records,
                source_blobs: vec![blob],
                publications: Vec::new(),
            })
            .map_err(err)?;
        Ok(identity.pin)
    }

    fn recognized_source(
        &self,
        pin: mneme_core::SourcePin,
        text: &str,
    ) -> Result<(mneme_store::RecordDraft, mneme_store::SourceBlobDraft), String> {
        mneme_memory::build_recognized_source(
            pin.source(),
            pin.revision(),
            self.vault.scope(),
            mneme_memory::SourceOptions {
                bytes: text.as_bytes(),
                media_type: "text/plain; charset=utf-8",
                entity: None,
                path_hint: None,
            },
            self.imported.capture,
        )
        .map_err(err)
    }

    fn segment_records(
        &self,
        sample: &Sample,
        identity: &RunIdentity,
    ) -> Result<(Vec<mneme_store::RecordDraft>, Vec<mneme_core::RecordId>), String> {
        let mut records = Vec::with_capacity(sample.blocks.len());
        let mut segment_ids = Vec::with_capacity(sample.blocks.len());
        let mut offset = 0_u64;
        for (index, block) in sample.blocks.iter().enumerate() {
            let segment_byte = identity
                .ordinal
                .saturating_add(2)
                .saturating_add(u8::try_from(index).map_err(err)?);
            let segment = id(segment_byte);
            segment_ids.push(segment);
            let bytes = u64::try_from(block.text.len()).map_err(err)?;
            let span =
                mneme_core::SourceSpan::new(offset, offset.saturating_add(bytes).saturating_sub(1))
                    .map_err(err)?;
            let [x, y, width, height] = block.region;
            let location = mneme_core::MediaLocation::PageRegion {
                page: 0,
                frame: mneme_core::CoordinateFrame::Normalized,
                x,
                y,
                width,
                height,
            };
            let metadata = reading_block(block)?;
            records.push(
                mneme_memory::build_recognition_segment(
                    segment,
                    revision(segment_byte),
                    self.vault.scope(),
                    mneme_memory::RecognitionSegmentOptions {
                        run: Some(identity.run),
                        text_source: identity.pin,
                        span,
                        media_source: self.imported.capture,
                        media_digest: identity.digest,
                        location: &location,
                        block: Some(&metadata),
                    },
                )
                .map_err(err)?,
            );
            offset = offset.saturating_add(bytes).saturating_add(1);
        }
        Ok((records, segment_ids))
    }

    fn recognized_run(
        &self,
        identity: &RunIdentity,
        publication: Publication,
        segments: &[mneme_core::RecordId],
        text: &str,
    ) -> Result<mneme_store::RecordDraft, String> {
        let (scores, alternatives) = telemetry(publication)?;
        mneme_memory::build_recognition_run(
            identity.run,
            revision(identity.ordinal.saturating_add(1)),
            self.vault.scope(),
            mneme_memory::RecognitionRunOptions {
                page: None,
                input: self.imported.capture,
                input_digest: identity.digest,
                output: identity.pin,
                output_digest: mneme_core::ContentDigest::of_source_bytes(text.as_bytes()),
                model: "synthetic-surface-contract (NOT a recognizer)",
                runtime: "fixture-publication",
                adapter: "surface-contract-v1",
                preprocessing: "original-normalized-coordinates",
                configuration: "synthetic-three-readings",
                segments,
                coverage: mneme_core::RecognitionCoverage::new(
                    1,
                    if publication.is_partial { 2 } else { 1 },
                )
                .map_err(err)?,
                status: if publication.is_partial {
                    mneme_core::RecognitionStatus::Partial
                } else {
                    mneme_core::RecognitionStatus::Complete
                },
                scores: &scores,
                alternatives: &alternatives,
                covers: mneme_core::CapturePart::Whole,
            },
        )
        .map_err(err)
    }

    fn correct(&self, sample: &Sample, pin: mneme_core::SourcePin) -> Result<(), String> {
        let first = sample.blocks.first().ok_or("fixture has no blocks")?;
        self.vault
            .correct_recognized_segment(&mneme_desktop::model::media::SegmentEdit {
                capture: self.imported.capture,
                text: pin,
                segment: 0,
                span: mneme_core::SourceSpan::new(
                    0,
                    u64::try_from(first.text.len())
                        .map_err(err)?
                        .saturating_sub(1),
                )
                .map_err(err)?,
                replacement: sample.replacement.clone(),
            })
            .map(|_| ())
            .map_err(err)
    }
}

fn assembled_text(sample: &Sample) -> String {
    sample
        .blocks
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn reading_block(block: &Block) -> Result<mneme_core::RecognitionBlock, String> {
    let reading = match block.reading.as_str() {
        "literal" => mneme_core::RecognitionReading::Literal,
        "structure" => mneme_core::RecognitionReading::Structure,
        "interpretation" => mneme_core::RecognitionReading::Interpretation,
        other => return Err(format!("unknown fixture reading {other}")),
    };
    mneme_core::RecognitionBlock::new(
        reading,
        block.identity.clone(),
        block.label.clone(),
        Some(block.order),
    )
    .map_err(err)
}

fn telemetry(
    publication: Publication,
) -> Result<
    (
        Vec<mneme_core::RecognitionScore>,
        Vec<mneme_core::RecognitionAlternative>,
    ),
    String,
> {
    if !publication.has_scores {
        return Ok((Vec::new(), Vec::new()));
    }
    Ok((
        vec![
            mneme_core::RecognitionScore::new("synthetic-detector", "detection-score", 0.73)
                .map_err(err)?,
        ],
        vec![mneme_core::RecognitionAlternative::new("ambiguous 7 or 1", None).map_err(err)?],
    ))
}

fn id(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}
fn revision(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}
fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

pub fn execute(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(
        fixtures,
        "ui/handwriting-pages",
        "handwriting-pages",
        run_case,
    )
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    let sample: Sample = super::ui::decode(case)?;
    super::declared_expectation(case, &case.id)?;
    match case.id.as_str() {
        "an-original-is-retained-before-recognition-and-refusals-do-not-commit" => {
            retained(&sample)
        }
        "search-opens-the-exact-pinned-page-region" => located(&sample),
        "corrections-preserve-readings-order-telemetry-and-old-citations" => corrected(&sample),
        "removing-a-block-keeps-later-utf8-regions-and-readings" => removed(&sample),
        "reprocessing-and-restart-do-not-overwrite-corrections" => reprocessed(&sample),
        "partial-coverage-absent-scores-scope-and-forgetting-stay-explicit" => unavailable(&sample),
        other => Err(format!("unknown handwriting acceptance case {other}")),
    }
}

fn retained(sample: &Sample) -> Result<(), String> {
    let space = Space::new(sample)?;
    let review = space.review()?;
    let medium = review
        .medium(space.imported.capture)
        .ok_or("no imported capture")?;
    if !medium.selected.is_empty()
        || space
            .vault
            .page_original(space.imported.capture)
            .map_err(err)?
            != space.original
    {
        return Err("admission recognized text or changed original bytes".to_owned());
    }
    let page = space
        .vault
        .page_bytes(space.imported.capture, 0, None)
        .map_err(err)?;
    if page.is_rendered || (page.width, page.height) != (4, 2) || page.bytes != space.original {
        return Err("an image original was replaced by a rendered derivative".to_owned());
    }
    let before = space
        .vault
        .open_workspace_handle()
        .map_err(err)?
        .current_revision()
        .map_err(err)?;
    for bytes in [b"not a PNG".as_slice(), b"%PDF-1.7\nmalformed".as_slice()] {
        if space
            .vault
            .import_pages(bytes, "Refused", "bad.png", None)
            .is_ok()
        {
            return Err("malformed or unrenderable input was admitted".to_owned());
        }
    }
    let mut oversized = space.original.clone();
    oversized.resize(mneme_doc::images::MAX_ENCODED_BYTES.saturating_add(1), 0);
    if space
        .vault
        .import_pages(&oversized, "Oversized", "oversized.png", None)
        .is_ok()
    {
        return Err("an oversized original was accepted or silently reduced".to_owned());
    }
    if space
        .vault
        .page_bytes(space.imported.capture, 1, None)
        .is_ok()
    {
        return Err("a nonexistent image page was displayed".to_owned());
    }
    let after = space
        .vault
        .open_workspace_handle()
        .map_err(err)?
        .current_revision()
        .map_err(err)?;
    if before != after {
        return Err("a refused admission changed the committed workspace".to_owned());
    }
    Ok(())
}

fn located(sample: &Sample) -> Result<(), String> {
    let space = Space::new(sample)?;
    space.publish(sample, 32, Publication::complete())?;
    let report = space.search(&sample.query)?;
    let [hit] = report.hits.as_slice() else {
        return Err("expected one recognized-text note hit".to_owned());
    };
    let passage = hit.passages.first().ok_or("no located passage")?;
    let [x, y, width, height] = sample
        .blocks
        .first()
        .ok_or("no first fixture block")?
        .region;
    let expected = mneme_core::MediaLocation::PageRegion {
        page: 0,
        frame: mneme_core::CoordinateFrame::Normalized,
        x,
        y,
        width,
        height,
    };
    let searched = passage
        .location
        .as_ref()
        .and_then(mneme_notes::ports::Location::media);
    if passage.media != space.imported.capture || searched.as_ref() != Some(&expected) {
        return Err(format!(
            "search drifted to {:?} at {searched:?}",
            passage.media
        ));
    }
    let review = space.review()?;
    let segment = review
        .medium(passage.media)
        .and_then(|medium| medium.selected.first())
        .and_then(|text| text.segments.first())
        .ok_or("review has no matching segment")?;
    if segment.location.as_ref() != Some(&expected) {
        return Err("review changed the search region".to_owned());
    }
    Ok(())
}

fn corrected(sample: &Sample) -> Result<(), String> {
    let space = Space::new(sample)?;
    let pin = space.publish(sample, 48, Publication::scored())?;
    let before = space.review()?;
    let original = before
        .medium(space.imported.capture)
        .and_then(|medium| medium.selected.first())
        .ok_or("no machine text")?;
    space.correct(sample, pin)?;
    let after = space.review()?;
    let correction = after
        .medium(space.imported.capture)
        .and_then(|medium| medium.selected.first())
        .ok_or("no corrected text")?;
    if !correction.is_corrected
        || correction.segments.len() != original.segments.len()
        || correction.telemetry != original.telemetry
        || correction.provenance != original.provenance
    {
        return Err(
            "correction changed provenance, telemetry or the number of aligned blocks".to_owned(),
        );
    }
    for (before, after) in original.segments.iter().zip(&correction.segments) {
        if before.block != after.block || before.location != after.location {
            return Err(
                "correction lost a reading class, block identity/order or original region"
                    .to_owned(),
            );
        }
    }
    if correction
        .segments
        .first()
        .map(|segment| segment.text.as_str())
        != Some(sample.replacement.as_str())
        || correction
            .segments
            .get(1)
            .map(|segment| segment.text.as_str())
            != sample.blocks.get(1).map(|block| block.text.as_str())
    {
        return Err(
            "UTF-8 correction changed an unrelated block or did not update its span".to_owned(),
        );
    }
    let old = original.content.as_deref().map_err(String::clone)?;
    let mut workspace = space.vault.open_workspace_handle().map_err(err)?;
    let view = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .view()
        .map_err(err)?;
    let source = view.source_at(pin.source(), pin.revision()).map_err(err)?;
    match view.source_status_for(&source).map_err(err)? {
        mneme_memory::SourceStatus::Retained(bytes) if bytes == old.as_bytes() => {}
        _ => {
            return Err(
                "an old citation no longer resolves to its exact machine output".to_owned(),
            );
        }
    }
    // A stale save must not turn the already-corrected text into another edit.
    if space.correct(sample, pin).is_ok() {
        return Err("a stale correction overwrote a newer revision".to_owned());
    }
    Ok(())
}

fn reprocessed(sample: &Sample) -> Result<(), String> {
    let mut space = Space::new(sample)?;
    let first = space.publish(sample, 64, Publication::complete())?;
    space.correct(sample, first)?;
    let later = space.publish(sample, 80, Publication::complete())?;
    space.vault =
        mneme_desktop::notes::Vault::open(&space.root, ACTOR, space.vault.scope().clone());
    let review = space.review()?;
    let medium = review
        .medium(space.imported.capture)
        .ok_or("capture disappeared after restart")?;
    if medium
        .selected
        .first()
        .is_none_or(|text| !text.is_corrected)
        || !medium.alternatives.iter().any(|text| text.pin == later)
        || space.search(&sample.replacement)?.hits.is_empty()
    {
        return Err("late machine output displaced a retained correction after restart".to_owned());
    }
    let selected: Vec<_> = medium.selected.iter().map(|text| text.pin).collect();
    let offered = medium
        .alternatives
        .iter()
        .find(|text| text.pin == later)
        .ok_or("no offered alternative")?;
    space
        .vault
        .choose_recognized_text(space.imported.capture, later, &selected)
        .map_err(err)?;
    let chosen = space.review()?;
    let chosen = chosen
        .medium(space.imported.capture)
        .and_then(|medium| medium.selected.first())
        .ok_or("choice disappeared")?;
    if !chosen.is_corrected
        || chosen.segments != offered.segments
        || chosen.provenance != offered.provenance
        || chosen.telemetry != offered.telemetry
    {
        return Err("choosing an alternative lost structured block metadata".to_owned());
    }
    Ok(())
}

fn removed(sample: &Sample) -> Result<(), String> {
    let space = Space::new(sample)?;
    let pin = space.publish(sample, 112, Publication::scored())?;
    let before = space.review()?;
    let original = before
        .medium(space.imported.capture)
        .and_then(|medium| medium.selected.first())
        .ok_or("no machine text")?;
    space.correct(sample, pin)?;
    let after = space.review()?;
    let correction = after
        .medium(space.imported.capture)
        .and_then(|medium| medium.selected.first())
        .ok_or("no correction")?;
    let remaining = sample
        .blocks
        .iter()
        .skip(1)
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let expected = format!("\n{remaining}");
    if !correction.is_corrected
        || correction.content.as_deref() != Ok(expected.as_str())
        || !space.search(&sample.query)?.hits.is_empty()
    {
        return Err(
            "removing a block left its wording searchable or changed unrelated text".to_owned(),
        );
    }
    if correction.segments.len() != sample.blocks.len().saturating_sub(1) {
        return Err("removing a block lost or invented another aligned region".to_owned());
    }
    for (before, after) in original.segments.iter().skip(1).zip(&correction.segments) {
        if before.text != after.text
            || before.block != after.block
            || before.location != after.location
        {
            return Err(
                "removing an earlier block moved a later reading onto another original region"
                    .to_owned(),
            );
        }
    }
    if correction.provenance != original.provenance || correction.telemetry != original.telemetry {
        return Err("removing a block changed provider provenance or telemetry".to_owned());
    }
    Ok(())
}

fn unavailable(sample: &Sample) -> Result<(), String> {
    let space = Space::new(sample)?;
    space.publish(sample, 96, Publication::partial())?;
    let review = space.review()?;
    let text = review
        .medium(space.imported.capture)
        .and_then(|medium| medium.selected.first())
        .ok_or("partial text disappeared")?;
    if text.coverage != (1, 2) || !text.telemetry.is_empty() {
        return Err(
            "partial coverage or absent telemetry was replaced by invented completion/scores"
                .to_owned(),
        );
    }
    let elsewhere =
        mneme_desktop::notes::Vault::open(&space.root, ACTOR, super::ui::other_scope()?);
    if elsewhere.page_original(space.imported.capture).is_ok()
        || elsewhere
            .page_bytes(space.imported.capture, 0, None)
            .is_ok()
    {
        return Err("another scope read original bytes or page pixels".to_owned());
    }
    let mut workspace = space.vault.open_workspace_handle().map_err(err)?;
    super::recognition::retain(
        &mut workspace,
        space.vault.scope(),
        space.imported.capture,
        mneme_retention::OperationKind::Forget,
    )?;
    if space.vault.page_original(space.imported.capture).is_ok()
        || space
            .vault
            .page_bytes(space.imported.capture, 0, None)
            .is_ok()
        || !space.search(&sample.query)?.hits.is_empty()
    {
        return Err("a forgotten original or its recognized text was resurrected".to_owned());
    }
    Ok(())
}
