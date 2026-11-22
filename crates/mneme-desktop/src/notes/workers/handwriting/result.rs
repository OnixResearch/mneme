//! Read the official pipeline's page JSON, not its filtered Markdown export.
//! Geometry is the preprocessing output frame; only inverse quarter turns are
//! admitted. Crop/resize within a model block never changes the page box.

const MAX_BLOCKS: usize = 128;
const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;

#[derive(serde::Deserialize)]
struct Page {
    width: u32,
    height: u32,
    page_index: Option<u32>,
    page_count: Option<u32>,
    model_settings: ModelSettings,
    doc_preprocessor_res: Preprocessor,
    parsing_res_list: Vec<Block>,
    layout_det_res: Layout,
    #[serde(default = "no_alternatives")]
    alternatives: Vec<Alternative>,
}

const fn no_alternatives() -> Vec<Alternative> {
    Vec::new()
}

#[derive(serde::Deserialize)]
struct ModelSettings {
    use_doc_preprocessor: bool,
    use_layout_detection: bool,
    merge_layout_blocks: bool,
    format_block_content: bool,
}

#[derive(serde::Deserialize)]
struct Preprocessor {
    angle: i32,
    model_settings: PreprocessingSettings,
}
#[derive(serde::Deserialize)]
struct PreprocessingSettings {
    use_doc_orientation_classify: bool,
    use_doc_unwarping: bool,
}
#[derive(serde::Deserialize)]
struct Layout {
    boxes: Vec<Detection>,
}
#[derive(serde::Deserialize)]
struct Detection {
    label: String,
    score: Option<f64>,
    coordinate: [f64; 4],
}
#[derive(serde::Deserialize)]
struct Block {
    block_label: String,
    block_content: String,
    block_bbox: [f64; 4],
    block_id: u32,
    block_order: Option<u32>,
}
#[derive(serde::Deserialize, serde::Serialize)]
struct Alternative {
    text: String,
    score: Option<f64>,
}

pub(super) fn parse(
    bytes: &[u8],
    original: (u32, u32),
    page_index: u32,
) -> Result<serde_json::Value, String> {
    let mut page = admit(bytes)?;
    let angle = page.doc_preprocessor_res.angle;
    let expected = match angle {
        0 | 180 => original,
        90 | 270 => (original.1, original.0),
        _ => return Err("a non-quarter-turn orientation has no admitted inverse map".to_owned()),
    };
    if (page.width, page.height) != expected || original.0 == 0 || original.1 == 0 {
        return Err("pipeline output dimensions do not match its declared orientation".to_owned());
    }
    order_blocks(&mut page)?;
    let mut read = read_blocks(&page, page_index, angle)?;
    let (scores, detections) = read_detections(&page, page_index, angle, &mut read.missing)?;
    check_alternatives(&page.alternatives)?;
    let completed = read.segments.len();
    if read.missing.len() > MAX_BLOCKS {
        return Err(
            "official page exceeds 128 unread regions after matching blocks and detections"
                .to_owned(),
        );
    }
    let total = completed
        .checked_add(read.missing.len())
        .ok_or("block coverage overflow")?;
    let is_partial = !read.missing.is_empty();
    let mut answer = serde_json::json!({"status":if is_partial {"partial"} else {"complete"},"text":read.text,"segments":read.segments,"scores":scores,"alternatives":page.alternatives});
    if total != 0 {
        answer["coverage"] = serde_json::json!({"completed":completed,"total":total});
    }
    // This metadata is required for a durable record of the actual page map,
    // including empty detected regions. Parent owns the engine schema seam.
    answer["page"] = serde_json::json!({
        "index":page_index,"source-width":original.0,"source-height":original.1,
        "processed-width":page.width,"processed-height":page.height,
        "orientation-ccw-degrees":angle,"nonlinear-unwarping":false,
        "coverage-basis":"detected-blocks-not-exhaustive-page","missing":read.missing,"detections":detections,
    });
    if serde_json::to_vec(&answer)
        .map_err(|error| error.to_string())?
        .len()
        >= 4 * 1024 * 1024
    {
        return Err("structured page output exceeds 4 MiB".to_owned());
    }
    Ok(answer)
}

/// Decode one bounded page from the official pipeline, which must describe
/// the single supplied raster under the admitted preprocessing settings.
fn admit(bytes: &[u8]) -> Result<Page, String> {
    if bytes.len() > 4 * 1024 * 1024 {
        return Err("official page JSON exceeds 4 MiB".to_owned());
    }
    let page: Page = serde_json::from_slice(bytes)
        .map_err(|error| format!("invalid official PaddleOCR page JSON: {error}"))?;
    if page.parsing_res_list.len() > MAX_BLOCKS
        || page.layout_det_res.boxes.len() > MAX_BLOCKS
        || page.alternatives.len() > MAX_BLOCKS
    {
        return Err("official page exceeds 128 blocks/provider values".to_owned());
    }
    if page.page_index.is_some_and(|index| index != 0)
        || page.page_count.is_some_and(|count| count != 1)
    {
        return Err(
            "the official pipeline returned another page instead of the single supplied raster"
                .to_owned(),
        );
    }
    if !page.model_settings.use_doc_preprocessor
        || !page.model_settings.use_layout_detection
        || page.model_settings.merge_layout_blocks
        || page.model_settings.format_block_content
        || !page
            .doc_preprocessor_res
            .model_settings
            .use_doc_orientation_classify
        || page.doc_preprocessor_res.model_settings.use_doc_unwarping
    {
        return Err("pipeline preprocessing/layout settings differ from the admitted mapping (no unwarping/merge/reformat)".to_owned());
    }
    Ok(page)
}

/// Block identities and reading orders are unique and labels known; blocks
/// are put in reading order.
fn order_blocks(page: &mut Page) -> Result<(), String> {
    let mut identities = std::collections::BTreeSet::new();
    let mut orders = std::collections::BTreeSet::new();
    for block in &page.parsing_res_list {
        if !identities.insert(block.block_id)
            || block.block_order.is_some_and(|order| !orders.insert(order))
        {
            return Err(
                "official page has duplicate block identities or reading orders".to_owned(),
            );
        }
        check_label(&block.block_label)?;
    }
    // Keep unknown order unknown, and retain provider list order between equal
    // keys. No fabricated order is assigned to a margin or a diagram.
    page.parsing_res_list
        .sort_by_key(|block| (block.block_order.is_none(), block.block_order));
    Ok(())
}

/// The page's recognized text, its segments, and the blocks that yielded no
/// text, which stay unread regions.
struct BlockText {
    text: String,
    segments: Vec<serde_json::Value>,
    missing: Vec<serde_json::Value>,
}

fn read_blocks(page: &Page, page_index: u32, angle: i32) -> Result<BlockText, String> {
    let mut text = String::new();
    // Sized from the parsed provider lists, already bounded by the output read.
    let blocks = page.parsing_res_list.len();
    let boxes = page.layout_det_res.boxes.len();
    let mut segments = Vec::with_capacity(blocks);
    let mut missing = Vec::with_capacity(blocks + boxes);
    for block in &page.parsing_res_list {
        let region = inverse_region(block.block_bbox, (page.width, page.height), angle)?;
        let identity = format!("page-{page_index}/block-{}", block.block_id);
        if block.block_content.trim().is_empty() {
            missing.push(serde_json::json!({"identity":identity,"label":block.block_label,"order":block.block_order,"region":region}));
            continue;
        }
        if !text.is_empty() {
            text.push('\n');
        }
        let start = text.len();
        let end_length = start
            .checked_add(block.block_content.len())
            .ok_or("recognized text size overflow")?;
        if end_length > MAX_TEXT_BYTES {
            return Err("recognized page text exceeds 2 MiB".to_owned());
        }
        text.push_str(&block.block_content);
        segments.push(serde_json::json!({
            "start":start,"end":end_length.checked_sub(1).ok_or("empty segment")?,
            "location":region,
            "block":{"reading":reading(&block.block_label, &block.block_content),"identity":identity,"label":block.block_label,"order":block.block_order},
        }));
    }
    Ok(BlockText {
        text,
        segments,
        missing,
    })
}

/// Every layout detection's original region and optional telemetry score; a
/// detection no block reads adds an unread region.
fn read_detections(
    page: &Page,
    page_index: u32,
    angle: i32,
    missing: &mut Vec<serde_json::Value>,
) -> Result<(Vec<serde_json::Value>, Vec<serde_json::Value>), String> {
    let boxes = page.layout_det_res.boxes.len();
    let mut scores = Vec::with_capacity(boxes);
    let mut detections = Vec::with_capacity(boxes);
    missing.reserve(boxes);
    for (index, detection) in page.layout_det_res.boxes.iter().enumerate() {
        check_label(&detection.label)?;
        let region = inverse_region(detection.coordinate, (page.width, page.height), angle)?;
        detections.push(serde_json::json!({"identity":format!("page-{page_index}/detection-{index}"),"label":detection.label,"region":region}));
        if !page.parsing_res_list.iter().any(|block| {
            block.block_label == detection.label && block.block_bbox == detection.coordinate
        }) {
            missing.push(serde_json::json!({"identity":format!("page-{page_index}/detection-{index}"),"label":detection.label,"order":null,"region":region}));
        }
        if let Some(score) = detection.score {
            if !score.is_finite() {
                return Err("provider detection score is not finite".to_owned());
            }
            scores.push(serde_json::json!({"provider":"PaddleOCR-VL-1.6/layout","metric":format!("detection-{index}"),"value":score}));
        }
    }
    Ok((scores, detections))
}

/// Optional alternative readings stay within their finite byte bound.
fn check_alternatives(alternatives: &[Alternative]) -> Result<(), String> {
    let mut alternative_bytes = 0_usize;
    for alternative in alternatives {
        alternative_bytes = alternative_bytes
            .checked_add(alternative.text.len())
            .ok_or("alternative size overflow")?;
        if alternative_bytes > 1024 * 1024
            || alternative.score.is_some_and(|score| !score.is_finite())
        {
            return Err("provider alternative exceeds its finite bounds".to_owned());
        }
    }
    Ok(())
}

fn check_label(label: &str) -> Result<(), String> {
    if label.is_empty()
        || label.len() > 128
        || !label
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return Err("provider layout label is not a bounded identifier".to_owned());
    }
    Ok(())
}

fn reading(label: &str, content: &str) -> &'static str {
    match label {
        "table" | "formula" | "display_formula" | "inline_formula" | "equation"
        | "formula_number" => "structure",
        "image" | "header_image" | "footer_image" | "chart" | "diagram" | "figure" => {
            "interpretation"
        }
        "text" | "paragraph_title" | "doc_title" | "title" | "aside_text" | "header" | "footer"
        | "number" | "footnote" | "reference" | "reference_content" | "content" | "abstract"
        | "code" | "algorithm" | "caption" | "figure_title" | "vision_footnote" | "seal" => {
            if content.matches('$').take(2).count() == 2
                || content.contains("\\[")
                || content.contains("\\(")
            {
                "structure"
            } else {
                "literal"
            }
        }
        // An unknown future label is not silently promoted to literal text.
        _ => "interpretation",
    }
}

fn inverse_region(
    bbox: [f64; 4],
    dimensions: (u32, u32),
    angle: i32,
) -> Result<serde_json::Value, String> {
    let [x0, y0, x1, y1] = bbox;
    let (width, height) = (f64::from(dimensions.0), f64::from(dimensions.1));
    if !bbox.iter().all(|value| value.is_finite())
        || x0 < 0.0
        || y0 < 0.0
        || x1 > width
        || y1 > height
        || x0 >= x1
        || y0 >= y1
    {
        return Err("a provider region lies outside its declared page frame".to_owned());
    }
    let (x, y, w, h) = (
        x0 / width,
        y0 / height,
        (x1 - x0) / width,
        (y1 - y0) / height,
    );
    let (x, y, w, h) = match angle {
        0 => (x, y, w, h),
        90 => (1.0 - (y + h), x, h, w),
        180 => (1.0 - (x + w), 1.0 - (y + h), w, h),
        270 => (y, 1.0 - (x + w), h, w),
        _ => return Err("a non-quarter-turn region cannot be inverse-mapped".to_owned()),
    };
    // Only floating-point edge roundoff is clipped; invalid provider boxes
    // were refused before any normalization or inverse mapping.
    let (x, y) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
    Ok(
        serde_json::json!({"kind":"region","frame":"normalized","x":x,"y":y,"width":w.min(1.0-x),"height":h.min(1.0-y)}),
    )
}

#[cfg(test)]
mod tests {
    fn page() -> serde_json::Value {
        serde_json::json!({"width":200,"height":100,"page_index":null,"page_count":null,
            "model_settings":{"use_doc_preprocessor":true,"use_layout_detection":true,"merge_layout_blocks":false,"format_block_content":false},
            "doc_preprocessor_res":{"angle":90,"model_settings":{"use_doc_orientation_classify":true,"use_doc_unwarping":false}},
            "parsing_res_list":[
                {"block_label":"text","block_content":"café λ","block_bbox":[20,10,60,30],"block_id":7,"block_order":1},
                {"block_label":"formula","block_content":"","block_bbox":[80,30,140,60],"block_id":9,"block_order":2}],
            "layout_det_res":{"boxes":[{"label":"text","score":0.7,"coordinate":[20,10,60,30]},{"label":"formula","coordinate":[80,30,140,60]}]}})
    }

    #[test]
    fn inverse_orientation_utf8_offsets_and_missing_blocks_remain_explicit() {
        let answer =
            super::parse(page().to_string().as_bytes(), (100, 200), 3).expect("page result");
        assert_eq!(answer["status"], "partial");
        assert_eq!(answer["text"], "café λ");
        assert_eq!(answer["segments"][0]["end"], "café λ".len() - 1);
        assert_eq!(answer["segments"][0]["block"]["identity"], "page-3/block-7");
        let region = &answer["segments"][0]["location"];
        assert!((region["x"].as_f64().expect("x") - 0.7).abs() < 1e-12);
        assert!((region["y"].as_f64().expect("y") - 0.1).abs() < 1e-12);
        assert_eq!(answer["coverage"]["completed"], 1);
        assert_eq!(answer["coverage"]["total"], 2);
        assert_eq!(answer["page"]["missing"][0]["identity"], "page-3/block-9");
        assert_eq!(
            answer["scores"].as_array().expect("scores").len(),
            1,
            "missing scores stay absent"
        );
    }

    #[test]
    fn unwarping_bad_dimensions_and_invalid_provider_boxes_refuse_alignment() {
        let mut changed = page();
        changed["doc_preprocessor_res"]["model_settings"]["use_doc_unwarping"] = true.into();
        assert!(super::parse(changed.to_string().as_bytes(), (100, 200), 0).is_err());
        assert!(super::parse(page().to_string().as_bytes(), (200, 100), 0).is_err());
        changed = page();
        changed["parsing_res_list"][0]["block_bbox"] = serde_json::json!([-1, 0, 10, 10]);
        assert!(super::parse(changed.to_string().as_bytes(), (100, 200), 0).is_err());
    }

    #[test]
    fn each_quarter_turn_maps_a_nonsquare_region_back_to_the_original() {
        for (angle, expected) in [
            (0, [0.1, 0.1, 0.3, 0.2]),
            (90, [0.7, 0.1, 0.2, 0.3]),
            (180, [0.6, 0.7, 0.3, 0.2]),
            (270, [0.1, 0.6, 0.2, 0.3]),
        ] {
            let mapped = super::inverse_region([20.0, 10.0, 80.0, 30.0], (200, 100), angle)
                .expect("quarter turn");
            for (key, expected) in ["x", "y", "width", "height"].into_iter().zip(expected) {
                assert!(
                    (mapped[key].as_f64().expect("coordinate") - expected).abs() < 1e-12,
                    "angle {angle}: {key}"
                );
            }
        }
    }

    #[test]
    fn reading_order_does_not_erase_margin_text_and_formula_is_not_literal() {
        let mut raw = page();
        raw["parsing_res_list"][1]["block_content"] = "E=mc^2".into();
        raw["parsing_res_list"][0]["block_order"] = serde_json::Value::Null;
        raw["parsing_res_list"][0]["block_label"] = "aside_text".into();
        raw["layout_det_res"]["boxes"][0]["label"] = "aside_text".into();
        let answer = super::parse(raw.to_string().as_bytes(), (100, 200), 0).expect("readings");
        assert_eq!(answer["text"], "E=mc^2\ncafé λ");
        assert_eq!(answer["segments"][0]["block"]["reading"], "structure");
        assert!(answer["segments"][1]["block"]["order"].is_null());
        assert_eq!(
            super::reading("diagram", "a suggested flow"),
            "interpretation"
        );
        assert_eq!(
            answer["coverage"],
            serde_json::json!({"completed":2,"total":2})
        );
        assert_eq!(super::reading("text", "Budget: $12,906.50"), "literal");
    }

    #[test]
    fn unread_and_undetected_pages_do_not_invent_text_or_exhaustive_coverage() {
        let mut raw = page();
        raw["parsing_res_list"][0]["block_content"] = "".into();
        let unread =
            super::parse(raw.to_string().as_bytes(), (100, 200), 0).expect("unread page map");
        assert_eq!(unread["status"], "partial");
        assert_eq!(
            unread["coverage"],
            serde_json::json!({"completed":0,"total":2})
        );
        assert_eq!(unread["text"], "");
        assert!(unread["segments"].as_array().expect("segments").is_empty());
        assert_eq!(unread["page"]["missing"][1]["identity"], "page-0/block-9");
        raw["parsing_res_list"] = serde_json::json!([]);
        let missing =
            super::parse(raw.to_string().as_bytes(), (100, 200), 0).expect("unreturned detections");
        assert_eq!(missing["status"], "partial");
        assert_eq!(
            missing["page"]["missing"][0]["identity"],
            "page-0/detection-0"
        );
        raw["layout_det_res"]["boxes"] = serde_json::json!([]);
        let empty = super::parse(raw.to_string().as_bytes(), (100, 200), 0).expect("no detections");
        assert_eq!(empty["status"], "complete");
        assert_eq!(empty["text"], "");
        assert!(empty.get("coverage").is_none());
        assert_eq!(
            empty["page"]["coverage-basis"],
            "detected-blocks-not-exhaustive-page"
        );
        assert!(empty["scores"].as_array().expect("scores").is_empty());
    }

    #[test]
    fn duplicate_blocks_and_orders_cannot_publish_ambiguous_region_citations() {
        let mut raw = page();
        raw["parsing_res_list"][1]["block_id"] = 7.into();
        assert!(super::parse(raw.to_string().as_bytes(), (100, 200), 0).is_err());
        raw = page();
        raw["parsing_res_list"][1]["block_order"] = 1.into();
        assert!(super::parse(raw.to_string().as_bytes(), (100, 200), 0).is_err());
    }
}
