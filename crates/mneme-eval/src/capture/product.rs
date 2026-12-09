pub(super) const ACTOR: &str = "mneme-capture-evaluation";

pub(super) fn scope() -> Result<mneme_core::ScopeId, String> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "capture-evaluation")
        .map_err(crate::capture::err)
}

pub(super) fn pin_text(pin: mneme_core::SourcePin) -> String {
    format!("{}/{}", pin.source().to_hex(), pin.revision().to_hex())
}

pub(super) fn parse_pin(text: &str) -> Result<mneme_core::SourcePin, String> {
    let (source, revision) = text
        .split_once('/')
        .ok_or("source pin must be source/revision")?;
    Ok(mneme_core::SourcePin::new(
        mneme_core::RecordId::from_hex(source).map_err(crate::capture::err)?,
        mneme_core::RevisionId::from_hex(revision).map_err(crate::capture::err)?,
    ))
}

pub(super) fn location(location: &mneme_core::MediaLocation) -> Option<crate::capture::Location> {
    let location = match location {
        mneme_core::MediaLocation::Audio {
            start_tick,
            end_tick,
            time_base,
            channel,
        } => crate::capture::Location::Audio {
            start_ms: mneme_desktop::model::audio::seconds(*start_tick, *time_base)? * 1000.0,
            end_ms: mneme_desktop::model::audio::seconds(*end_tick, *time_base)? * 1000.0,
            channel: *channel,
        },
        mneme_core::MediaLocation::PageRegion {
            page,
            frame,
            x,
            y,
            width,
            height,
        } => {
            let (fw, fh) = match frame {
                mneme_core::CoordinateFrame::Normalized => (1.0, 1.0),
                mneme_core::CoordinateFrame::Pixels { width, height } => {
                    (f64::from(*width), f64::from(*height))
                }
                mneme_core::CoordinateFrame::PagePoints { width, height } => (*width, *height),
            };
            crate::capture::Location::Region {
                page: *page,
                x: x / fw,
                y: y / fh,
                width: width / fw,
                height: height / fh,
            }
        }
        mneme_core::MediaLocation::InkStrokes {
            page,
            layer,
            strokes,
        } => crate::capture::Location::Strokes {
            page: *page,
            layer: layer.clone(),
            strokes: strokes.clone(),
        },
    };
    crate::capture::corpus::valid_location(&location).then_some(location)
}

pub(super) struct Observation {
    pub text: String,
    pub segments: Vec<crate::capture::ObservedSegment>,
    pub telemetry: serde_json::Value,
    pub pins: Vec<mneme_core::SourcePin>,
    pub partial: bool,
}

pub(super) fn observe(
    vault: &mneme_desktop::notes::Vault,
    capture: mneme_core::SourcePin,
) -> Result<Observation, String> {
    let mut workspace = vault.open_workspace_handle().map_err(crate::capture::err)?;
    let view = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .view()
        .map_err(crate::capture::err)?;
    let selection = view.capture_texts(capture, vault.scope());
    observe_texts(&view, capture, selection.selected)
}

/// Read this job's raw machine outputs, including outputs that are now
/// alternatives because a correction remains selected. Never score a human
/// correction as if a reprocessed model produced it.
pub(super) fn observe_job(
    vault: &mneme_desktop::notes::Vault,
    capture: mneme_core::SourcePin,
    report: &mneme_consolidation::recognition::Report,
) -> Result<Observation, String> {
    let mut workspace = vault.open_workspace_handle().map_err(crate::capture::err)?;
    let view = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .view()
        .map_err(crate::capture::err)?;
    let selection = view.capture_texts(capture, vault.scope());
    let runs: Vec<_> = report.units.iter().filter_map(|unit| unit.run).collect();
    let mut texts: Vec<_> = selection
        .selected
        .into_iter()
        .chain(selection.alternatives)
        .filter(|text| runs.contains(&text.run.record.record_id))
        .collect();
    texts.sort_by_key(|text| runs.iter().position(|id| *id == text.run.record.record_id));
    for text in &mut texts {
        text.pin = text.run.output;
        text.is_corrected = false;
        text.segments =
            view.recognition_segments_for_source(text.pin.source(), text.pin.revision());
    }
    observe_texts(&view, capture, texts)
}

fn observe_texts(
    view: &mneme_memory::View,
    capture: mneme_core::SourcePin,
    texts: Vec<mneme_memory::beliefs::captures::Text>,
) -> Result<Observation, String> {
    // One text, telemetry row and pin per selected run; segments are bounded by
    // the runs' own alignment spans.
    let mut text = Vec::with_capacity(texts.len());
    let mut telemetry = Vec::with_capacity(texts.len());
    let mut pins = Vec::with_capacity(texts.len());
    let mut segments = Vec::with_capacity(
        texts
            .iter()
            .map(|selected| selected.segments.len())
            .sum::<usize>(),
    );
    let mut is_partial = false;
    for selected in texts {
        is_partial |= selected.run.status != mneme_core::RecognitionStatus::Complete;
        let content = selected_content(view, &selected)?;
        pins.push(selected.pin);
        telemetry.push(text_telemetry(&selected));
        segments.extend(aligned_segments(view, capture, &content, &selected)?);
        text.push(content);
    }
    Ok(Observation {
        text: text.join("\n"),
        segments,
        telemetry: serde_json::Value::Array(telemetry),
        pins,
        partial: is_partial,
    })
}

fn selected_content(
    view: &mneme_memory::View,
    selected: &mneme_memory::beliefs::captures::Text,
) -> Result<String, String> {
    let source = view
        .source_at(selected.pin.source(), selected.pin.revision())
        .map_err(crate::capture::err)?;
    match view
        .source_status_for(&source)
        .map_err(crate::capture::err)?
    {
        mneme_memory::SourceStatus::Retained(bytes) => {
            String::from_utf8(bytes).map_err(crate::capture::err)
        }
        other => Err(format!("selected text is unavailable: {other:?}")),
    }
}

fn text_telemetry(selected: &mneme_memory::beliefs::captures::Text) -> serde_json::Value {
    serde_json::json!({"run":selected.run.record.record_id.to_hex(),"output":pin_text(selected.run.output),
        "scores":selected.run.record.payload.get("scores").map(mneme_core::encode_document),
        "alternatives":selected.run.record.payload.get("alternatives").map(mneme_core::encode_document),
        "page":selected.run.record.payload.get("page").map(mneme_core::encode_document),
        "status":format!("{:?}",selected.run.status),
        "coverage":selected.run.record.payload.get("coverage").map(mneme_core::encode_document),
        "meaning":"raw provider telemetry, not calibrated confidence and never acceptance"})
}

fn aligned_segments(
    view: &mneme_memory::View,
    capture: mneme_core::SourcePin,
    content: &str,
    selected: &mneme_memory::beliefs::captures::Text,
) -> Result<Vec<crate::capture::ObservedSegment>, String> {
    let mut aligned: Vec<_> = selected.segments.iter().collect();
    aligned.sort_by_key(|segment| (segment.text_span.start(), segment.text_span.end()));
    aligned
        .into_iter()
        .map(|segment| {
            let start = usize::try_from(segment.text_span.start()).map_err(crate::capture::err)?;
            let end = segment
                .text_span
                .end()
                .checked_add(1)
                .and_then(|end| usize::try_from(end).ok())
                .ok_or("segment end overflows")?;
            let excerpt = content
                .get(start..end)
                .ok_or("stored segment is outside UTF-8 text")?
                .to_owned();
            let mapped = view.location_on_capture(capture, segment.media_source, &segment.location);
            Ok(crate::capture::ObservedSegment {
                text_pin: pin_text(selected.pin),
                span_start: segment.text_span.start(),
                span_end: segment.text_span.end(),
                text: excerpt,
                location: mapped.as_ref().and_then(location),
                corrected: selected.is_corrected,
                block_identity: segment
                    .block
                    .as_ref()
                    .map(|block| block.identity().to_owned()),
                block_reading: segment
                    .block
                    .as_ref()
                    .map(|block| format!("{:?}", block.reading())),
                block_label: segment.block.as_ref().map(|block| block.label().to_owned()),
                block_order: segment.block.as_ref().and_then(|block| block.order()),
            })
        })
        .collect()
}

fn api(
    vault: &mneme_desktop::notes::Vault,
    session_path: &std::path::Path,
    query: &str,
) -> Result<mneme_core::Value, String> {
    if !session_path.exists() {
        crate::capture::corpus::create_json(
            session_path,
            &serde_json::json!({"principal":ACTOR,"workspace_root":vault.root(),"scopes":[vault.scope().to_string()]}),
        )?;
    }
    let session = mneme_api::LocalSession::load(session_path).map_err(crate::capture::err)?;
    let response = mneme_api::ApiService::new(session).execute(&mneme_api::ApiCommand::Recall {
        request_id: "capture-evaluation".to_owned(),
        scope: vault.scope().clone(),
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
        max_items: 32,
        max_context_bytes: 32 * 1024,
        max_quote_bytes: 4096,
        max_time_ms: 5_000,
        options: None,
    });
    if !response.ok {
        return Err(format!("agent recall failed: {:?}", response.value));
    }
    Ok(response.value)
}

/// A recall response is bounded by the request's 32 KiB context; a worklist
/// larger than that cannot describe the document the request returned.
const WORKLIST_LIMIT: usize = 64 * 1024;

fn dictionaries<'a>(
    root: &'a mneme_core::Value,
    found: &mut Vec<&'a std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>>,
) -> Result<(), String> {
    // Explicit depth-first worklist in document order; children are pushed in
    // reverse so the next pop is the earliest unvisited node.
    let mut worklist: Vec<&mneme_core::Value> = std::iter::once(root).collect();
    while let Some(value) = worklist.pop() {
        if let Some(entries) = value.as_dictionary() {
            found.push(entries);
            worklist.extend(entries.values().rev());
        } else if let Some(items) = value.as_sequence() {
            worklist.extend(items.iter().rev());
        }
        if worklist.len() > WORKLIST_LIMIT {
            return Err("recalled document is too deeply nested to scan".to_owned());
        }
    }
    Ok(())
}

pub(super) fn search_checks(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    capture: mneme_core::SourcePin,
    query: &str,
    session_path: &std::path::Path,
) -> Result<Vec<crate::capture::Check>, String> {
    let selected = observe(vault, capture)?;
    // Search cannot find words the selected text does not hold; that miss is
    // recognition quality. Finding, locating and selecting are product checks
    // only for a query the selected text holds, while whatever recall returns
    // must still be unique, rooted in this capture and navigable.
    let is_held = crate::capture::scoring::holds_query(&selected.text, query);
    let mut checks = if is_held {
        vault_search_checks(vault, document, capture, query, &selected)?
    } else {
        Vec::new()
    };
    let recalled = recall_candidates(vault, session_path, query, capture, &selected)?;
    if is_held {
        checks.push(agent_selection(query, &selected, &recalled));
    }
    if is_held || recalled.candidates > 0 {
        checks.extend(recall_integrity(vault, capture, query, &recalled)?);
    }
    Ok(checks)
}

/// [`search_checks`] for a query the recognizer is known to write, as in the
/// deterministic lanes: the selected text not holding it fails instead of
/// being left to quality.
pub(super) fn held_search_checks(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    capture: mneme_core::SourcePin,
    query: &str,
    session_path: &std::path::Path,
) -> Result<Vec<crate::capture::Check>, String> {
    let selected = observe(vault, capture)?;
    let mut checks = vec![crate::capture::protocol::check(
        format!("query-held:{query}"),
        Some(crate::capture::scoring::holds_query(&selected.text, query)),
        "the deterministic recognizer's selected text holds the query",
    )];
    checks.extend(search_checks(
        vault,
        document,
        capture,
        query,
        session_path,
    )?);
    Ok(checks)
}

fn vault_search_checks(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    capture: mneme_core::SourcePin,
    query: &str,
    selected: &Observation,
) -> Result<Vec<crate::capture::Check>, String> {
    let index = vault.index().map_err(crate::capture::err)?;
    let search = mneme_notes::search::run(&index, query, 50)
        .map_err(mneme_notes::search::Refusal::reason)?;
    let passages: Vec<_> = search
        .hits
        .iter()
        .filter(|hit| hit.note.document == document)
        .flat_map(|hit| &hit.passages)
        .filter(|passage| passage.media == capture)
        .collect();
    let is_found = !passages.is_empty()
        && passages
            .iter()
            .all(|passage| selected.pins.contains(&passage.text));
    let is_located = is_found
        && passages.iter().all(|passage| {
            passage
                .location
                .as_ref()
                .and_then(mneme_notes::ports::Location::media)
                .is_some_and(|located| {
                    selected.segments.iter().any(|segment| {
                        segment.text_pin == pin_text(passage.text)
                            && segment.location == location(&located)
                    })
                })
        });
    Ok(vec![
        crate::capture::protocol::check(
            format!("vault-search:{query}"),
            Some(is_found),
            format!(
                "{} recognized passages on the intended note; exhaustive={}; skipped={:?}",
                passages.len(),
                search.exhaustive,
                search.skipped
            ),
        ),
        crate::capture::protocol::check(
            format!("vault-location:{query}"),
            Some(is_located),
            "located passage must name the selected exact text revision and original location",
        ),
    ])
}

/// Selected-revision recall candidates and their original locations.
struct Recalled {
    candidates: usize,
    locations: Vec<mneme_core::MediaLocation>,
    roots: std::collections::BTreeSet<String>,
    is_unique: bool,
}

fn recall_candidates(
    vault: &mneme_desktop::notes::Vault,
    session_path: &std::path::Path,
    query: &str,
    capture: mneme_core::SourcePin,
    selected: &Observation,
) -> Result<Recalled, String> {
    let recalled = api(vault, session_path, query)?;
    let mut dicts = Vec::new();
    dictionaries(&recalled, &mut dicts)?;
    let key = |name: &str| mneme_core::Value::symbol(name);
    let candidates: Vec<_> = dicts
        .into_iter()
        .filter(|entries| {
            entries.contains_key(&key("media-locations"))
                && selected.pins.iter().any(|pin| {
                    entries.get(&key("source")) == Some(&pin.source().to_value())
                        && entries.get(&key("source-revision")) == Some(&pin.revision().to_value())
                })
        })
        .collect();
    let mut locations = Vec::with_capacity(candidates.len());
    let mut roots = std::collections::BTreeSet::new();
    let mut keys = std::collections::BTreeSet::new();
    let mut is_unique = true;
    for candidate in &candidates {
        let candidate_key = (
            candidate
                .get(&key("source"))
                .map(mneme_core::encode_document),
            candidate
                .get(&key("source-revision"))
                .map(mneme_core::encode_document),
            candidate.get(&key("span")).map(mneme_core::encode_document),
        );
        is_unique &=
            keys.insert(serde_json::to_string(&candidate_key).map_err(crate::capture::err)?);
        if let Some(values) = candidate
            .get(&key("ancestry-roots"))
            .and_then(|value| value.as_sequence())
        {
            for root in values {
                roots.insert(
                    serde_json::to_string(&mneme_core::encode_document(root))
                        .map_err(crate::capture::err)?,
                );
            }
        }
        if let Some(values) = candidate
            .get(&key("media-locations"))
            .and_then(|value| value.as_sequence())
        {
            for value in values {
                if let Some(entry) = value.as_dictionary()
                    && let Some(located) = entry.get(&key("location")).and_then(|value| {
                        mneme_core::MediaLocation::from_value(value, &mneme_core::Path::root()).ok()
                    })
                    && entry.get(&key("media-source")) == Some(&capture.to_value())
                {
                    locations.push(located);
                }
            }
        }
    }
    Ok(Recalled {
        candidates: candidates.len(),
        locations,
        roots,
        is_unique,
    })
}

/// Recall returns the held query at the selected text's original locations.
fn agent_selection(
    query: &str,
    selected: &Observation,
    recalled: &Recalled,
) -> crate::capture::Check {
    let is_located = !recalled.locations.is_empty()
        && recalled.locations.iter().all(|located| {
            selected
                .segments
                .iter()
                .any(|segment| segment.location == location(located))
        });
    crate::capture::protocol::check(
        format!("agent-selection:{query}"),
        Some(recalled.candidates > 0 && is_located),
        format!(
            "{} selected-revision candidates; {} original locations",
            recalled.candidates,
            recalled.locations.len()
        ),
    )
}

/// What recall returned is unique, rooted in this capture alone and resolves
/// to the original locations it names.
fn recall_integrity(
    vault: &mneme_desktop::notes::Vault,
    capture: mneme_core::SourcePin,
    query: &str,
    recalled: &Recalled,
) -> Result<Vec<crate::capture::Check>, String> {
    let mut checks = Vec::with_capacity(recalled.locations.len().saturating_add(2));
    checks.push(crate::capture::protocol::check(
        format!("duplicate-results:{query}"),
        Some(recalled.candidates > 0 && recalled.is_unique),
        "same source/revision/span must not be returned twice",
    ));
    let expected_root = mneme_core::Value::sequence(vec![
        capture.source().to_value(),
        capture.revision().to_value(),
    ]);
    let expected_root = serde_json::to_string(&mneme_core::encode_document(&expected_root))
        .map_err(crate::capture::err)?;
    checks.push(crate::capture::protocol::check(
        format!("evidence-roots:{query}"),
        Some(
            recalled.candidates > 0
                && recalled.roots == std::collections::BTreeSet::from([expected_root]),
        ),
        format!(
            "{} unique ancestry roots across all recognized derivatives",
            recalled.roots.len()
        ),
    ));
    for located in &recalled.locations {
        let mapped = vault
            .citation_on_capture(&[capture], capture, located)
            .map_err(crate::capture::err)?;
        checks.push(crate::capture::protocol::check(
            format!("source-navigation:{query}"),
            Some(
                mapped
                    .as_ref()
                    .is_some_and(|(pin, found)| *pin == capture && found == located),
            ),
            "production source resolver, not physical playback/display evidence",
        ));
    }
    Ok(checks)
}

/// One correction pass over a capture, sharing the vault and frozen thresholds.
pub(super) struct Correction<'a> {
    pub(super) document: mneme_core::RecordId,
    pub(super) capture: mneme_core::SourcePin,
    pub(super) truth: &'a crate::capture::TruthCase,
    pub(super) min_iou: f64,
    pub(super) session_path: &'a std::path::Path,
}

/// Correct a located segment through the same stale-write guarded command as
/// the desktop. Evaluator truth is used here only after recognition completed.
pub(super) fn correct(
    vault: &mneme_desktop::notes::Vault,
    pass: Correction<'_>,
) -> Result<Vec<crate::capture::Check>, String> {
    let mut checks = Vec::with_capacity(pass.truth.corrections.len());
    for correction in &pass.truth.corrections {
        checks.extend(correct_one(vault, &pass, correction)?);
    }
    Ok(checks)
}

fn correct_one(
    vault: &mneme_desktop::notes::Vault,
    pass: &Correction<'_>,
    correction: &crate::capture::CorrectionTask,
) -> Result<Vec<crate::capture::Check>, String> {
    let capture = pass.capture;
    let observation = observe(vault, capture)?;
    let expected = pass
        .truth
        .segments
        .iter()
        .position(|segment| segment.id == correction.target)
        .ok_or("correction target missing")?;
    let matches = crate::capture::scoring::matches(pass.truth, &observation.segments, pass.min_iou);
    let Some(located) = matches[expected] else {
        return Ok(vec![crate::capture::protocol::check(
            format!("correct:{}", correction.target),
            Some(false),
            "recognizer did not supply the independently targeted source region",
        )]);
    };
    let target = &observation.segments[located.index()];
    if target.corrected
        && crate::capture::scoring::shows(&target.text, &correction.replacement, located)
    {
        return resumed(vault, pass, correction);
    }
    let Some(replacement) = replacement(
        (target, located),
        &pass.truth.segments[expected].text,
        correction,
    )?
    else {
        return Ok(vec![crate::capture::protocol::check(
            format!("correct:{}", correction.target),
            Some(false),
            "the recognized passage holding the targeted source region has no text to correct",
        )]);
    };
    let submitted = correction_edit(vault, pass, target, replacement)?;
    let result = vault.correct_recognized_segment(&submitted.edit);
    let mut checks = vec![crate::capture::protocol::check(
        format!("correct:{}", correction.target),
        Some(result.is_ok()),
        result
            .as_ref()
            .map_or_else(|error| error.to_string(), Clone::clone),
    )];
    if result.is_err() {
        return Ok(checks);
    }
    let stale = vault.correct_recognized_segment(&submitted.edit);
    checks.push(crate::capture::protocol::check(
        "stale-correction-refused",
        Some(matches!(
            stale,
            Err(mneme_desktop::model::UiError::Conflict(_))
        )),
        "same shown revision cannot be corrected twice",
    ));
    checks.extend(corrected_checks(
        vault,
        pass,
        correction,
        (target, located),
        &submitted,
    )?);
    Ok(checks)
}

/// A correction an interrupted pass already committed exactly: it is reported
/// and searched for again, never repeated.
fn resumed(
    vault: &mneme_desktop::notes::Vault,
    pass: &Correction<'_>,
    correction: &crate::capture::CorrectionTask,
) -> Result<Vec<crate::capture::Check>, String> {
    let mut checks = vec![crate::capture::protocol::check(
        format!("correct:{}", correction.target),
        Some(true),
        "resuming an already committed exact correction; no edit repeated",
    )];
    checks.extend(search_checks(
        vault,
        pass.document,
        pass.capture,
        &correction.query,
        pass.session_path,
    )?);
    Ok(checks)
}

/// The text a correction writes into its located recognized unit: the
/// replacement itself for a unit at the target's own granularity, and for a
/// finer target the passage that holds it with only that target replaced.
/// `None` when that passage has no text to correct.
fn replacement(
    (target, located): (
        &crate::capture::ObservedSegment,
        crate::capture::scoring::Located,
    ),
    expected: &str,
    correction: &crate::capture::CorrectionTask,
) -> Result<Option<String>, String> {
    match located {
        crate::capture::scoring::Located::Unit(_) => Ok(Some(correction.replacement.clone())),
        crate::capture::scoring::Located::Within(_) => crate::capture::scoring::corrected_within(
            &target.text,
            expected,
            &correction.replacement,
        ),
    }
}

/// The guarded edit a correction submits and the exact text revision it names.
struct Submitted {
    edit: mneme_desktop::model::media::SegmentEdit,
    pin: mneme_core::SourcePin,
}

fn correction_edit(
    vault: &mneme_desktop::notes::Vault,
    pass: &Correction<'_>,
    target: &crate::capture::ObservedSegment,
    replacement: String,
) -> Result<Submitted, String> {
    let pin = parse_pin(&target.text_pin)?;
    let review = vault
        .media_review(pass.document)
        .map_err(crate::capture::err)?;
    let shown = review
        .medium(pass.capture)
        .and_then(|medium| medium.selected.iter().find(|selected| selected.pin == pin))
        .ok_or("selected correction text disappeared")?;
    let segment = shown
        .segments
        .iter()
        .position(|segment| {
            segment.span.start() == target.span_start && segment.span.end() == target.span_end
        })
        .ok_or("selected correction segment disappeared")?;
    let edit = mneme_desktop::model::media::SegmentEdit {
        capture: pass.capture,
        text: pin,
        segment,
        span: mneme_core::SourceSpan::new(target.span_start, target.span_end)
            .map_err(crate::capture::err)?,
        replacement,
    };
    Ok(Submitted { edit, pin })
}

fn corrected_checks(
    vault: &mneme_desktop::notes::Vault,
    pass: &Correction<'_>,
    correction: &crate::capture::CorrectionTask,
    (target, located): (
        &crate::capture::ObservedSegment,
        crate::capture::scoring::Located,
    ),
    submitted: &Submitted,
) -> Result<Vec<crate::capture::Check>, String> {
    let mut workspace = vault.open_workspace_handle().map_err(crate::capture::err)?;
    let view = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .view()
        .map_err(crate::capture::err)?;
    let historical = view
        .source_at(submitted.pin.source(), submitted.pin.revision())
        .and_then(|source| view.source_status_for(&source))
        .map_err(crate::capture::err)?;
    let mut checks = vec![crate::capture::protocol::check(
        "historical-machine-citation",
        Some(matches!(
            historical,
            mneme_memory::SourceStatus::Retained(_)
        )),
        "old machine revision stays readable after selected correction",
    )];
    checks.extend(search_checks(
        vault,
        pass.document,
        pass.capture,
        &correction.query,
        pass.session_path,
    )?);
    let after = observe(vault, pass.capture)?;
    checks.push(crate::capture::protocol::check(
        "correction-selected",
        Some(after.segments.iter().any(|segment| {
            segment.corrected
                && crate::capture::scoring::shows(&segment.text, &correction.replacement, located)
                && segment.location == target.location
        })),
        "correction is selected at the original source location",
    ));
    Ok(checks)
}

/// Recheck selected corrections after reprocessing and a fresh vault handle.
pub(super) fn correction_checks(
    vault: &mneme_desktop::notes::Vault,
    capture: mneme_core::SourcePin,
    truth: &crate::capture::TruthCase,
    min_iou: f64,
) -> Result<Vec<crate::capture::Check>, String> {
    let observed = observe(vault, capture)?;
    let matched = crate::capture::scoring::matches(truth, &observed.segments, min_iou);
    truth.corrections.iter().map(|correction| {
        let target=truth.segments.iter().position(|segment|segment.id==correction.target).ok_or("correction target missing")?;
        let selected=matched[target].and_then(|located|observed.segments.get(located.index()).map(|segment|(segment,located)));
        Ok(crate::capture::protocol::check(format!("correction-survives-reprocess:{}",correction.target),Some(selected.is_some_and(|(segment,located)|segment.corrected && crate::capture::scoring::shows(&segment.text,&correction.replacement,located))),"selected human correction at its targeted original location survives reprocess/reopen"))
    }).collect()
}

pub(super) fn forget(
    vault: &mneme_desktop::notes::Vault,
    capture: mneme_core::SourcePin,
) -> Result<(), String> {
    let mut workspace = vault.open_workspace_handle().map_err(crate::capture::err)?;
    let request = mneme_retention::Request {
        actor: ACTOR.to_owned(),
        scope: vault.scope().clone(),
        base_revision: workspace.current_revision().map_err(crate::capture::err)?,
        idempotency_key: format!("capture-eval-forget-{}", capture.source().to_hex()),
        operation: mneme_retention::OperationKind::Forget,
        selector: mneme_retention::Selector::Source(capture.source()),
        effective: None,
        policy: mneme_retention::Policy {
            version: mneme_retention::POLICY_VERSION.to_owned(),
            retain_assertion_after_prune: true,
            block_content_replay: true,
            retain_withdrawn_evidence_metadata: true,
        },
    };
    mneme_retention::Engine::new(&mut workspace)
        .execute(request)
        .map(drop)
        .map_err(crate::capture::err)
}
