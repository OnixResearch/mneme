//! Ink is a portable input adapter to the shared official page pipeline, not
//! another recognizer. Jobs read exact original JSON and return stroke IDs.

pub const ACTOR: &str = "mneme-handwriting";
const CONFIG_BYTES: u64 = 64 * 1024;
pub const RASTER_RULES: &str = "mneme-ink-raster/1; selected layer and whole intersecting strokes; page-unit crop plus authored-width padding; white RGBA; longest side 2048, at most 2 pixels/page-unit; authored widths/colors, no inferred pressure; 64Mi pixel-work bound; normalized regions inverse-mapped to retained stroke paths";

#[derive(Clone, Debug)]
pub struct Artifacts {
    pub image: mneme_core::SourcePin,
    pub mapping: mneme_core::SourcePin,
    pub image_digest: mneme_core::ContentDigest,
}

fn configuration(
    path: &std::path::Path,
) -> Result<(String, crate::notes::workers::handwriting::Settings), String> {
    let file = std::fs::File::open(path)
        .map_err(|error| format!("cannot open handwriting configuration: {error}"))?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(file, CONFIG_BYTES + 1), &mut bytes)
        .map_err(|error| error.to_string())?;
    if u64::try_from(bytes.len()).map_or(true, |length| length > CONFIG_BYTES) {
        return Err("handwriting configuration exceeds 64 KiB".to_owned());
    }
    let json = String::from_utf8(bytes).map_err(|error| error.to_string())?;
    let settings = crate::notes::workers::handwriting::Settings::from_json(&json)?;
    Ok((json, settings))
}

/// Retain the exact noncanonical image and its declared map as derivatives
/// of the exact original. Core forgetting and exchange follow this ancestry.
pub fn retain_raster(
    vault: &crate::notes::Vault,
    capture: mneme_core::SourcePin,
    selection: &crate::model::media::ink::raster::Selection,
) -> Result<(crate::model::media::ink::raster::Image, Artifacts), crate::model::UiError> {
    let mut workspace = vault.open_workspace_handle()?;
    let generation = workspace.eligibility_generation()?;
    let drawing = vault.ink_document(capture)?;
    let raster =
        super::raster::render(&drawing, selection).map_err(crate::model::UiError::State)?;
    let mapping = serde_json::to_vec(&raster.mapping)?;
    let identity = identify_raster(capture, &raster, &mapping)?;
    let mut engine = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
    let view = engine.view_at(Some(generation))?;
    let (artifacts, batch) = derivative_batch(vault, &view, identity, &raster, &mapping)?;
    if let Some(batch) = batch {
        engine.commit_at_base(batch, view.revision())?;
    }
    let _guard = workspace.eligibility_guard(generation)?;
    Ok((raster, artifacts))
}

/// The original and both exact derivatives, bound before reading custody.
struct RasterIdentity {
    capture: mneme_core::SourcePin,
    seed: String,
    artifacts: Artifacts,
    map_digest: mneme_core::ContentDigest,
}

fn identify_raster(
    capture: mneme_core::SourcePin,
    raster: &super::raster::Image,
    mapping: &[u8],
) -> Result<RasterIdentity, crate::model::UiError> {
    let image_digest = mneme_core::ContentDigest::of_source_bytes(&raster.bytes);
    let map_digest = mneme_core::ContentDigest::of_source_bytes(mapping);
    let seed = derivative_key(capture, image_digest, map_digest);
    let image = derivative_pin(&seed)?;
    let mapping = derivative_pin(&format!("{seed}:mapping"))?;
    Ok(RasterIdentity {
        capture,
        seed,
        artifacts: Artifacts {
            image,
            mapping,
            image_digest,
        },
        map_digest,
    })
}

fn derivative_key(
    capture: mneme_core::SourcePin,
    image_digest: mneme_core::ContentDigest,
    map_digest: mneme_core::ContentDigest,
) -> String {
    format!(
        "ink-raster:{}:{}:{}:{}",
        capture.source().to_hex(),
        capture.revision().to_hex(),
        image_digest.to_hex(),
        map_digest.to_hex()
    )
}

fn derivative_pin(seed: &str) -> Result<mneme_core::SourcePin, crate::model::UiError> {
    Ok(mneme_core::SourcePin::new(
        crate::model::derived_record_id(seed)?,
        crate::model::derived_revision_id(seed)?,
    ))
}

impl RasterIdentity {
    fn members(
        &self,
    ) -> (
        mneme_core::SourcePin,
        [(mneme_core::SourcePin, mneme_core::ContentDigest); 2],
    ) {
        (
            self.capture,
            [
                (self.artifacts.image, self.artifacts.image_digest),
                (self.artifacts.mapping, self.map_digest),
            ],
        )
    }
}

fn derivative_batch(
    vault: &crate::notes::Vault,
    view: &mneme_memory::View,
    identity: RasterIdentity,
    raster: &super::raster::Image,
    mapping: &[u8],
) -> Result<(Artifacts, Option<mneme_memory::Batch>), crate::model::UiError> {
    let (records, source_blobs) =
        raster_sources(view, vault.scope(), raster, mapping, identity.members())?;
    if records.is_empty() {
        return Ok((identity.artifacts, None));
    }
    let batch = mneme_memory::Batch {
        actor: vault.actor().to_owned(),
        scope: vault.scope().clone(),
        idempotency_key: identity.seed,
        records,
        source_blobs,
        publications: Vec::new(),
    };
    Ok((identity.artifacts, Some(batch)))
}

/// Stage only missing derivatives: idempotency keys are actor-scoped, but
/// the raster and map identify the same bytes for the CLI and desktop.
fn raster_sources(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    raster: &super::raster::Image,
    mapping: &[u8],
    ids: (
        mneme_core::SourcePin,
        [(mneme_core::SourcePin, mneme_core::ContentDigest); 2],
    ),
) -> Result<
    (
        Vec<mneme_store::RecordDraft>,
        Vec<mneme_store::SourceBlobDraft>,
    ),
    crate::model::UiError,
> {
    let members = raster_members(raster, mapping, ids);
    let mut drafts = [None, None];
    for (slot, member) in drafts.iter_mut().zip(members) {
        *slot = raster_derivative(view, scope, member)?;
    }
    Ok(staged_raster_drafts(drafts))
}

/// One derivative of a selected ink raster: its identity, exact bytes and
/// provenance within the retained original.
struct RasterMember<'a> {
    pin: mneme_core::SourcePin,
    digest: mneme_core::ContentDigest,
    bytes: &'a [u8],
    media_type: &'a str,
    parent: mneme_core::SourcePin,
    extent: Option<mneme_core::MediaExtent>,
    frame: Option<mneme_core::CoordinateFrame>,
}

/// A retained record and blob staged for one derivative.
type DerivativeDraft = (mneme_store::RecordDraft, mneme_store::SourceBlobDraft);

/// The image and its declared map, in the order they are staged.
fn raster_members<'a>(
    raster: &'a super::raster::Image,
    mapping: &'a [u8],
    (capture, [(image, image_digest), (map, map_digest)]): (
        mneme_core::SourcePin,
        [(mneme_core::SourcePin, mneme_core::ContentDigest); 2],
    ),
) -> [RasterMember<'a>; 2] {
    [
        RasterMember {
            pin: image,
            digest: image_digest,
            bytes: raster.bytes.as_slice(),
            media_type: "image/png",
            parent: capture,
            extent: Some(mneme_core::MediaExtent::Pages { page_count: 1 }),
            frame: Some(mneme_core::CoordinateFrame::Pixels {
                width: raster.width,
                height: raster.height,
            }),
        },
        RasterMember {
            pin: map,
            digest: map_digest,
            bytes: mapping,
            media_type: "application/vnd.mneme.ink-raster-map+json",
            parent: image,
            extent: None,
            frame: None,
        },
    ]
}

/// Stage one derivative unless the exact bytes are already retained.
fn raster_derivative(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    member: RasterMember<'_>,
) -> Result<Option<DerivativeDraft>, crate::model::UiError> {
    if has_derivative(
        view,
        scope,
        (member.pin, member.parent),
        (member.digest, member.media_type),
        (member.extent, member.frame),
    )? {
        return Ok(None);
    }
    let draft = build_raster(scope, member)?;
    Ok(Some(draft))
}

/// Build the retained record and blob for one raster derivative.
fn build_raster(
    scope: &mneme_core::ScopeId,
    member: RasterMember<'_>,
) -> mneme_memory::Result<DerivativeDraft> {
    mneme_memory::build_source_with_provenance(
        member.pin.source(),
        member.pin.revision(),
        scope,
        mneme_memory::SourceOptions {
            bytes: member.bytes,
            media_type: member.media_type,
            entity: None,
            path_hint: None,
        },
        mneme_memory::SourceProvenance {
            derivation: None,
            acquisition: mneme_core::Acquisition::Authored,
            derived_from: Some(member.parent),
            media_extent: member.extent,
            media_transform: None,
            media_frame: member.frame,
            ink_inventory: None,
            correction: None,
        },
    )
}

/// Split staged derivatives into the commit's record and blob vectors.
fn staged_raster_drafts(
    drafts: [Option<DerivativeDraft>; 2],
) -> (
    Vec<mneme_store::RecordDraft>,
    Vec<mneme_store::SourceBlobDraft>,
) {
    let count = drafts.iter().filter(|draft| draft.is_some()).count();
    let mut records = Vec::with_capacity(count);
    let mut blobs = Vec::with_capacity(count);
    for (record, blob) in drafts.into_iter().flatten() {
        records.push(record);
        blobs.push(blob);
    }
    (records, blobs)
}

fn has_derivative(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    (pin, parent): (mneme_core::SourcePin, mneme_core::SourcePin),
    (digest, media_type): (mneme_core::ContentDigest, &str),
    (extent, frame): (
        Option<mneme_core::MediaExtent>,
        Option<mneme_core::CoordinateFrame>,
    ),
) -> Result<bool, crate::model::UiError> {
    let source = match view.source_at(pin.source(), pin.revision()) {
        Ok(source) => source,
        Err(mneme_memory::EvidenceError::Missing { .. }) => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    if source.record.scope != *scope {
        return Err(crate::model::UiError::Denied);
    }
    if source.derived_from != Some(parent)
        || source.digest() != Some(digest)
        || source.media_type.as_ref().map(mneme_core::Symbol::as_str) != Some(media_type)
        || source.media_extent != extent
        || source.media_frame != frame
        || view.suppression_for(&source.record).is_some()
    {
        return Err(crate::model::UiError::State(
            "the retained ink derivative does not match the requested raster or map".to_owned(),
        ));
    }
    match view.source_status_for(&source)? {
        mneme_memory::SourceStatus::Retained(_) => Ok(true),
        mneme_memory::SourceStatus::Pruned
        | mneme_memory::SourceStatus::Erased
        | mneme_memory::SourceStatus::Inaccessible(_)
        | mneme_memory::SourceStatus::Corrupt(_) => Err(crate::model::UiError::State(
            "the matching ink derivative is no longer readable".to_owned(),
        )),
    }
}

/// Bytes in the engine's key for one selected ink region.
const SELECTION_KEY_BYTES: usize = 16;
/// Domain separation for selection keys.
const SELECTION_KEY_DOMAIN: &str = "mneme.ink-selection.v1\0";

/// The engine's identity of one selected ink region: its layer and the exact
/// set of selected stroke IDs. Reprocessing the same strokes replaces only
/// that region's earlier reading; other regions of the page stay searched.
pub fn selection_key<'a>(
    layer: &str,
    strokes: impl IntoIterator<Item = &'a str>,
) -> Result<[u8; SELECTION_KEY_BYTES], String> {
    let mut ids: Vec<&str> = strokes.into_iter().collect();
    ids.sort_unstable();
    ids.dedup();
    let capacity = ids.iter().map(|id| id.len().saturating_add(1)).fold(
        SELECTION_KEY_DOMAIN.len().saturating_add(layer.len()),
        usize::saturating_add,
    );
    let mut encoded = String::with_capacity(capacity);
    encoded.push_str(SELECTION_KEY_DOMAIN);
    encoded.push_str(layer);
    for id in ids {
        encoded.push('\0');
        encoded.push_str(id);
    }
    mneme_core::ContentDigest::of_source_bytes(encoded.as_bytes())
        .as_bytes()
        .first_chunk::<SELECTION_KEY_BYTES>()
        .copied()
        .ok_or_else(|| "a selection key needs a full digest".to_owned())
}

/// All selection and raster facts are part of the recognizer/job identity.
/// Changing a setting is a new run, never a replacement of corrected text.
/// The job reads only the selected region of its page, never another page.
pub fn job(
    vault: &crate::notes::Vault,
    capture: mneme_core::SourcePin,
    selection: &crate::model::media::ink::raster::Selection,
    config: &std::path::Path,
) -> Result<mneme_consolidation::recognition::Job, String> {
    let config = config.canonicalize().map_err(|error| error.to_string())?;
    let (json, settings) = configuration(&config)?;
    let config_digest = mneme_core::ContentDigest::of_source_bytes(json.as_bytes()).to_hex();
    let mut recognizer = settings.recognizer()?;
    let (raster, artifacts) =
        retain_raster(vault, capture, selection).map_err(|error| error.to_string())?;
    let plan = region_plan(selection, &raster)?;
    let selection_json = serde_json::to_string(selection).map_err(|error| error.to_string())?;
    bind_worker(
        &mut recognizer,
        config,
        config_digest,
        &selection_json,
        &artifacts,
    );
    Ok(recognition_request(vault, capture, recognizer, plan))
}

fn region_plan(
    selection: &super::raster::Selection,
    raster: &super::raster::Image,
) -> Result<mneme_consolidation::recognition::UnitPlan, String> {
    let key = selection_key(
        &selection.layer,
        raster
            .mapping
            .strokes
            .iter()
            .map(|stroke| stroke.id.as_str()),
    )?;
    Ok(mneme_consolidation::recognition::UnitPlan::Region {
        page: selection.page,
        key,
    })
}

fn bind_worker(
    recognizer: &mut mneme_consolidation::recognition::Recognizer,
    config: std::path::PathBuf,
    config_digest: String,
    selection_json: &str,
    artifacts: &Artifacts,
) {
    // Keep the configured, digest-pinned mneme executable from the shared
    // recognizer, but route it through this image-to-stroke protocol adapter.
    recognizer.worker.args = vec![
        "ink".into(),
        "worker".into(),
        "--handwriting-config".into(),
        config.into_os_string(),
        "--config-digest".into(),
        config_digest.into(),
        "--selection".into(),
        selection_json.into(),
        "--raster-digest".into(),
        artifacts.image_digest.to_hex().into(),
    ];
    describe_adapter(recognizer, artifacts);
    recognizer
        .configuration
        .push_str(&format!("; ink-selection={selection_json}"));
}

fn describe_adapter(
    recognizer: &mut mneme_consolidation::recognition::Recognizer,
    artifacts: &Artifacts,
) {
    recognizer.adapter.push_str("; mneme ink worker/2; same official handwriting pipeline; readable regions mapped to exact selected stroke IDs, layout reports mapped to the original page");
    recognizer.preprocessing.push_str(&format!("; {RASTER_RULES}; report dimensions describe the derived raster, not original ink units; raster={}/{}; mapping={}/{}", artifacts.image.source().to_hex(), artifacts.image.revision().to_hex(), artifacts.mapping.source().to_hex(), artifacts.mapping.revision().to_hex()));
}

fn recognition_request(
    vault: &crate::notes::Vault,
    capture: mneme_core::SourcePin,
    recognizer: mneme_consolidation::recognition::Recognizer,
    plan: mneme_consolidation::recognition::UnitPlan,
) -> mneme_consolidation::recognition::Job {
    let identity = format!("{capture:?}\n{recognizer:?}\n{plan:?}");
    let digest = mneme_core::ContentDigest::of_source_bytes(identity.as_bytes()).to_hex();
    mneme_consolidation::recognition::Job {
        job_id: format!(
            "ink:{}:{}:{digest}",
            capture.source().to_hex(),
            capture.revision().to_hex()
        ),
        actor: ACTOR.to_owned(),
        scope: vault.scope().clone(),
        access: mneme_memory::Access::Operator,
        media: capture,
        recognizer,
        plan,
        limits: region_limits(),
    }
}

fn region_limits() -> mneme_consolidation::recognition::Limits {
    mneme_consolidation::recognition::Limits {
        max_units: 1,
        max_attempts_per_unit: 3,
        unit: mneme_recall::inference::MediaInvocationLimits {
            max_media_bytes: mneme_notes::ink::MAX_DOCUMENT_BYTES,
            max_output_bytes: 4 * 1024 * 1024,
            max_wall_time: std::time::Duration::from_secs(900),
        },
        max_run_time: mneme_consolidation::recognition::MAX_RUN_TIME,
    }
}

/// Worker implementation shared by CLI dispatch and edge fixtures. Provider
/// classes/scores/alternatives pass through; an unplaceable block refuses the
/// answer rather than fabricating a stroke link. No local ink files are written.
pub fn recognize(
    config: &std::path::Path,
    config_digest: &str,
    selection: &crate::model::media::ink::raster::Selection,
    raster_digest: &str,
    original: &[u8],
) -> Result<serde_json::Value, String> {
    let (json, settings) = configuration(config)?;
    if mneme_core::ContentDigest::of_source_bytes(json.as_bytes()).to_hex() != config_digest {
        return Err("handwriting settings changed after this ink job was prepared".to_owned());
    }
    let document = super::decode(original)?;
    let raster = super::raster::render(&document, selection)?;
    if mneme_core::ContentDigest::of_source_bytes(&raster.bytes).to_hex() != raster_digest {
        return Err("ink raster differs from the retained derivative".to_owned());
    }
    let answer = crate::notes::workers::handwriting::recognize_png(&settings, &raster.bytes)?;
    map_answer(answer, &raster.mapping)
}

pub fn map_answer(
    mut answer: serde_json::Value,
    mapping: &crate::model::media::ink::raster::Mapping,
) -> Result<serde_json::Value, String> {
    let object = answer
        .as_object_mut()
        .ok_or("handwriting answer is not an object")?;
    if object.get("status").and_then(serde_json::Value::as_str) == Some("unsupported") {
        return Ok(answer);
    }
    let segments = object
        .get_mut("segments")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or("handwriting answer has no segments")?;
    for segment in segments {
        let location = segment
            .get_mut("location")
            .ok_or("handwriting segment has no location")?;
        let ids = mapping.locate(raster_rect(location)?)?;
        if ids.is_empty() {
            return Err("a recognized block does not intersect any retained selected stroke; no fabricated stroke citation was published".to_owned());
        }
        *location =
            serde_json::json!({"kind":"strokes", "layer":mapping.selection.layer, "strokes":ids});
        if let Some(block) = segment.get_mut("block") {
            rebase_identity(block, mapping.selection.page);
        }
    }
    if let Some(report) = object.get_mut("page").filter(|report| !report.is_null()) {
        map_report(report, mapping)?;
    }
    Ok(answer)
}

fn raster_rect(location: &serde_json::Value) -> Result<super::raster::Rect, String> {
    if location.get("kind").and_then(serde_json::Value::as_str) != Some("region")
        || location.get("frame").and_then(serde_json::Value::as_str) != Some("normalized")
    {
        return Err(
            "handwriting must return inverse-oriented normalized raster regions".to_owned(),
        );
    }
    let number = |field: &str| {
        location
            .get(field)
            .and_then(serde_json::Value::as_f64)
            .ok_or_else(|| format!("region has no finite {field}"))
    };
    Ok(super::raster::Rect {
        x: number("x")?,
        y: number("y")?,
        width: number("width")?,
        height: number("height")?,
    })
}

fn rebase_identity(block: &mut serde_json::Value, page: u32) {
    if page != 0
        && let Some(identity) = block.get_mut("identity")
        && let Some(text) = identity.as_str()
        && let Some(suffix) = text.strip_prefix("page-0/")
    {
        *identity = format!("page-{page}/{suffix}").into();
    }
}

/// Keep pixel frames/orientation as raster telemetry, but bind all layout
/// regions and block identities to the retained original page of this unit.
fn map_report(
    report: &mut serde_json::Value,
    mapping: &super::raster::Mapping,
) -> Result<(), String> {
    let number = |field: &str| report.get(field).and_then(serde_json::Value::as_u64);
    if number("index") != Some(0)
        || number("source-width") != Some(u64::from(mapping.width))
        || number("source-height") != Some(u64::from(mapping.height))
    {
        return Err("handwriting report does not describe the selected ink raster".to_owned());
    }
    report["index"] = mapping.selection.page.into();
    for role in ["detections", "missing"] {
        let regions = report
            .get_mut(role)
            .and_then(serde_json::Value::as_array_mut)
            .ok_or_else(|| format!("handwriting report has no {role} regions"))?;
        for region in regions {
            let location = region
                .get_mut("region")
                .ok_or("report region has no geometry")?;
            let rect = mapping.on_page(raster_rect(location)?)?;
            location["x"] = rect.x.into();
            location["y"] = rect.y.into();
            location["width"] = rect.width.into();
            location["height"] = rect.height.into();
            rebase_identity(region, mapping.selection.page);
        }
    }
    Ok(())
}
