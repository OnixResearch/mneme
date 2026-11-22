const WIDTH: u32 = 1000;
const HEIGHT: u32 = 1400;
type Stroke = Vec<(f64, f64)>;

/// Directories and manifests owned while writing one control corpus.
struct Controls<'a> {
    directory: &'a std::path::Path,
    corpus: &'a mut crate::capture::Corpus,
    truth: &'a mut crate::capture::Truth,
}

/// One original file to write and register in the manifest.
struct Original<'a> {
    id: &'a str,
    split: crate::capture::Split,
    modality: crate::capture::Modality,
    extension: &'a str,
    bytes: &'a [u8],
}

/// An encoded page image and the extension it is stored under.
struct EncodedPage {
    extension: &'static str,
    bytes: Vec<u8>,
}

/// Generate original assets and a separate private truth file in a new
/// directory. These are synthetic controls, never human speech/handwriting.
pub fn write_controls(directory: &std::path::Path) -> Result<crate::capture::Corpus, String> {
    std::fs::create_dir(directory).map_err(crate::capture::err)?;
    std::fs::create_dir(directory.join("originals")).map_err(crate::capture::err)?;
    let mut corpus = control_corpus();
    let mut truth = control_truth(&corpus.identity);
    {
        let mut controls = Controls {
            directory,
            corpus: &mut corpus,
            truth: &mut truth,
        };
        for (split, suffix, number) in [
            (crate::capture::Split::Development, "d", 42),
            (crate::capture::Split::HeldOut, "h", 73),
        ] {
            write_split(&mut controls, split, suffix, number)?;
        }
    }
    crate::capture::corpus::validate(&corpus)?;
    crate::capture::corpus::validate_truth(&truth, &corpus)?;
    crate::capture::corpus::create_json(&directory.join("corpus.json"), &corpus)?;
    crate::capture::corpus::create_json(&directory.join("truth.private.json"), &truth)?;
    let configuration = directory
        .canonicalize()
        .map_err(crate::capture::err)?
        .join("control-configuration");
    std::fs::create_dir(&configuration).map_err(crate::capture::err)?;
    let profile = control_profile(configuration);
    crate::capture::corpus::create_json(&directory.join("profile.control.json"), &profile)?;
    Ok(corpus)
}

fn control_corpus() -> crate::capture::Corpus {
    crate::capture::Corpus {
        version: super::VERSION,
        identity: "mneme-capture-controls-v1".to_owned(),
        license: "CC0-1.0; original synthetic geometry and PCM; no third-party font or recording"
            .to_owned(),
        generator: Some(
            "mneme eval capture generate /1; integer bitmap strokes, LCG PCM noise, deterministic JPEG/PDF/ink"
                .to_owned(),
        ),
        assets: Vec::new(),
    }
}

fn control_truth(identity: &str) -> crate::capture::Truth {
    crate::capture::Truth {
        version: super::VERSION,
        corpus: identity.to_owned(),
        author: "independent authored control transcript/layout, not recognizer output".to_owned(),
        method: "fixed layout text/regions and non-speech PCM specifications; generated connected print is not human cursive; natural private examples required for quality qualification".to_owned(),
        cases: Vec::new(),
    }
}

fn control_profile(configuration: std::path::PathBuf) -> super::Profile {
    super::Profile {
        version: super::VERSION,
        arm: "generated-protocol-controls".to_owned(),
        lane: super::Lane::DeterministicLifecycle,
        split: crate::capture::Split::Development,
        repetitions: 1,
        configuration: configuration.clone(),
        reprocess_configuration: configuration,
        allowed_vocabulary: vec![],
        hardware_note:
            "synthetic protocol controls only; no inference, microphone or stylus evidence"
                .to_owned(),
        thresholds: super::Thresholds {
            max_audio_wer: 0.2,
            max_page_cer: 0.15,
            max_page_wer: 0.25,
            max_technical_error: 0.1,
            max_number_error: 0.1,
            max_silence_words: 0,
            min_coverage: 0.9,
            min_region_iou: 0.5,
            max_seek_error_ms: 250.0,
            max_reading_order_error: 0.05,
            max_formula_cer: 0.2,
            min_product_success: 1.0,
            max_real_time_factor: None,
            max_stable_text_ms: None,
            max_peak_worker_bytes: None,
            max_human_correction_ms: None,
        },
    }
}

fn write_split(
    controls: &mut Controls<'_>,
    split: crate::capture::Split,
    suffix: &str,
    number: u32,
) -> Result<(), String> {
    audio_controls(controls, split, suffix)?;
    page_controls(controls, split, suffix, number)?;
    pdf_control(controls, split, suffix, number)?;
    ink_control(controls, split, suffix, number)?;
    Ok(())
}

fn control_lines(number: u32) -> [String; 4] {
    [
        format!("MNEME CAPTURE {number}"),
        "RUST TASK_17".to_owned(),
        "X = 3 + 4".to_owned(),
        "CACHE 128 MS".to_owned(),
    ]
}

fn second_control_lines(number: u32) -> [String; 4] {
    [
        "SECOND PAGE".to_owned(),
        format!("BATCH {number}"),
        "Y = 8 - 2".to_owned(),
        "END 256".to_owned(),
    ]
}

fn audio_controls(
    controls: &mut Controls<'_>,
    split: crate::capture::Split,
    suffix: &str,
) -> Result<(), String> {
    let seconds = match split {
        crate::capture::Split::Development => 4,
        crate::capture::Split::HeldOut => 5,
    };
    for (index, mode) in ["silence", "noise", "fragmented-tones", "overlap"]
        .iter()
        .enumerate()
    {
        let id = format!("a{suffix}{index}");
        let bytes = wav(seconds, mode)?;
        add(
            controls,
            Original {
                id: &id,
                split,
                modality: crate::capture::Modality::Audio,
                extension: "wav",
                bytes: &bytes,
            },
        )?;
        controls.truth.cases.push(audio_truth(&id, mode));
    }
    Ok(())
}

fn audio_truth(id: &str, mode: &str) -> crate::capture::TruthCase {
    crate::capture::TruthCase {
        asset: id.to_owned(),
        transcript: String::new(),
        labels: vec![
            if mode == "silence" {
                "silence".to_owned()
            } else {
                "noise".to_owned()
            },
            format!("{mode}-control"),
            "not-natural-speech".to_owned(),
            if mode == "overlap" {
                "overlapping-speech-is-an-unqualified-labelled-limit".to_owned()
            } else {
                "synthetic-nonspeech".to_owned()
            },
        ],
        technical: vec![],
        numbers: vec![],
        segments: vec![],
        queries: vec![],
        corrections: vec![],
    }
}

fn page_controls(
    controls: &mut Controls<'_>,
    split: crate::capture::Split,
    suffix: &str,
    number: u32,
) -> Result<(), String> {
    let lines = control_lines(number);
    for (index, style) in ["print", "connected", "rotated", "poor"].iter().enumerate() {
        let id = format!("p{suffix}{index}");
        let (strokes, mut expected) = layout(&lines, *style == "connected")?;
        let page = page_asset(&strokes, &mut expected, style)?;
        add(
            controls,
            Original {
                id: &id,
                split,
                modality: crate::capture::Modality::Page,
                extension: page.extension,
                bytes: &page.bytes,
            },
        )?;
        controls
            .truth
            .cases
            .push(page_truth(&id, &lines, expected, page_labels(style)));
    }
    Ok(())
}

fn page_labels(style: &str) -> Vec<String> {
    vec![
        style.to_string(),
        "code".to_owned(),
        "equation".to_owned(),
        "strikeout".to_owned(),
        "margin".to_owned(),
        "synthetic-not-human-handwriting".to_owned(),
    ]
}

fn page_asset(
    strokes: &[Stroke],
    expected: &mut [crate::capture::ExpectedSegment],
    style: &str,
) -> Result<EncodedPage, String> {
    let mut image = raster(strokes);
    if style == "rotated" {
        image = image::imageops::rotate90(&image);
        rotate_regions(expected);
    }
    if style == "poor" {
        shade_pixels(&mut image)?;
    }
    let mut encoded = std::io::Cursor::new(Vec::new());
    let extension = if style == "poor" {
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut encoded, 55)
            .encode_image(&image)
            .map_err(crate::capture::err)?;
        "jpg"
    } else {
        image::DynamicImage::ImageRgb8(image)
            .write_to(&mut encoded, image::ImageFormat::Png)
            .map_err(crate::capture::err)?;
        "png"
    };
    Ok(EncodedPage {
        extension,
        bytes: encoded.into_inner(),
    })
}

fn rotate_regions(expected: &mut [crate::capture::ExpectedSegment]) {
    for segment in expected {
        if let crate::capture::Location::Region {
            x,
            y,
            width,
            height,
            ..
        } = &mut segment.location
        {
            let prior = (*x, *y, *width, *height);
            (*x, *y, *width, *height) = (1.0 - prior.1 - prior.3, prior.0, prior.3, prior.2);
        }
    }
}

fn shade_pixels(image: &mut image::RgbImage) -> Result<(), String> {
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let shading = u8::try_from((x * 7 + y * 3) % 47).map_err(crate::capture::err)?;
        for channel in &mut pixel.0 {
            *channel = channel.saturating_sub(shading);
        }
    }
    Ok(())
}

fn pdf_control(
    controls: &mut Controls<'_>,
    split: crate::capture::Split,
    suffix: &str,
    number: u32,
) -> Result<(), String> {
    let id = format!("f{suffix}0");
    let lines = control_lines(number);
    let (strokes, mut expected) = layout(&lines, false)?;
    let second_lines = second_control_lines(number);
    let (second, second_expected) = layout(&second_lines, false)?;
    let offset = u32::try_from(expected.len()).map_err(crate::capture::err)?;
    expected.extend(shift_second_page(second_expected, offset));
    add(
        controls,
        Original {
            id: &id,
            split,
            modality: crate::capture::Modality::Pdf,
            extension: "pdf",
            bytes: &pdf(&[strokes, second]),
        },
    )?;
    let mut all = lines.to_vec();
    all.extend(second_lines);
    controls.truth.cases.push(page_truth(
        &id,
        &all,
        expected,
        vec![
            "page-order".to_owned(),
            "two-pages".to_owned(),
            "vector-print-control".to_owned(),
        ],
    ));
    Ok(())
}

fn shift_second_page(
    mut segments: Vec<crate::capture::ExpectedSegment>,
    offset: u32,
) -> Vec<crate::capture::ExpectedSegment> {
    for segment in &mut segments {
        segment.id = format!("second-{}", segment.id);
        segment.order = segment.order.map(|order| order.saturating_add(offset));
        if let crate::capture::Location::Region { page, .. } = &mut segment.location {
            *page = 1;
        }
    }
    segments
}

fn ink_control(
    controls: &mut Controls<'_>,
    split: crate::capture::Split,
    suffix: &str,
    number: u32,
) -> Result<(), String> {
    let id = format!("i{suffix}0");
    let lines = control_lines(number);
    let (strokes, expected) = layout(&lines, false)?;
    let document = ink_json(&id, &strokes);
    add(
        controls,
        Original {
            id: &id,
            split,
            modality: crate::capture::Modality::Ink,
            extension: "json",
            bytes: &serde_json::to_vec_pretty(&document).map_err(crate::capture::err)?,
        },
    )?;
    let mut ink_truth = page_truth(
        &id,
        &lines,
        expected,
        vec![
            "editable-ink".to_owned(),
            "move-erase-undo-control".to_owned(),
            "mouse-no-pressure-or-tilt".to_owned(),
        ],
    );
    for segment in &mut ink_truth.segments {
        align_ink_segment(&strokes, segment);
    }
    controls.truth.cases.push(ink_truth);
    Ok(())
}

fn align_ink_segment(strokes: &[Stroke], segment: &mut crate::capture::ExpectedSegment) {
    // Retain exact stroke IDs in the independent alignment, not just the
    // flattened raster region; erasure/move can invalidate it.
    let crate::capture::Location::Region {
        x,
        y,
        width,
        height,
        ..
    } = segment.location
    else {
        return;
    };
    let ids = strokes
        .iter()
        .enumerate()
        .filter(|(_, stroke)| {
            stroke.iter().any(|(sx, sy)| {
                *sx >= x * f64::from(WIDTH)
                    && *sx <= (x + width) * f64::from(WIDTH)
                    && *sy >= y * f64::from(HEIGHT)
                    && *sy <= (y + height) * f64::from(HEIGHT)
            })
        })
        .map(|(index, _)| format!("s{index}"))
        .collect();
    segment.location = crate::capture::Location::Strokes {
        page: 0,
        layer: "layer-1".to_owned(),
        strokes: ids,
    };
}

fn add(controls: &mut Controls<'_>, original: Original<'_>) -> Result<(), String> {
    let path = format!("originals/{}.{}", original.id, original.extension);
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(controls.directory.join(&path))
        .map_err(crate::capture::err)?;
    std::io::Write::write_all(&mut file, original.bytes).map_err(crate::capture::err)?;
    file.sync_all().map_err(crate::capture::err)?;
    controls.corpus.assets.push(crate::capture::Asset {
        id: original.id.to_owned(),
        path,
        sha256: crate::capture::corpus::digest(original.bytes),
        modality: original.modality,
        split: original.split,
    });
    Ok(())
}

fn page_truth(
    id: &str,
    lines: &[String],
    segments: Vec<crate::capture::ExpectedSegment>,
    labels: Vec<String>,
) -> crate::capture::TruthCase {
    crate::capture::TruthCase {
        asset: id.to_owned(),
        transcript: lines.join("\n"),
        labels,
        technical: vec!["MNEME".to_owned(), "TASK_17".to_owned()],
        numbers: vec!["128".to_owned()],
        segments,
        queries: vec!["TASK_17".to_owned()],
        corrections: vec![crate::capture::CorrectionTask {
            target: "line-1".to_owned(),
            replacement: "RUST TASK_19 reviewed".to_owned(),
            query: "TASK_19".to_owned(),
        }],
    }
}

fn layout(
    lines: &[String],
    connected: bool,
) -> Result<(Vec<Stroke>, Vec<crate::capture::ExpectedSegment>), String> {
    // Each glyph draws at most five rows of five dots plus one connector.
    let letters: usize = lines.iter().map(|text| text.chars().count()).sum();
    let mut strokes = Vec::with_capacity(letters * 36 + 3);
    let mut expected = Vec::with_capacity(lines.len());
    for (line, text) in lines.iter().enumerate() {
        let order = u32::try_from(line).map_err(crate::capture::err)?;
        let y = 100.0 + f64::from(order) * 210.0;
        let mut x = 100.0;
        for c in text.chars() {
            for (row, bits) in glyph(c).iter().enumerate() {
                for column in 0..5 {
                    if bits & (1 << (4 - column)) == 0 {
                        continue;
                    }
                    let slant = if connected {
                        (6 - row) as f64 * 0.65
                    } else {
                        0.0
                    };
                    let from = (x + column as f64 * 5.0 + slant, y + row as f64 * 5.0);
                    strokes.push(vec![
                        from,
                        (from.0 + 4.0, from.1 + if connected { 0.8 } else { 0.0 }),
                    ]);
                }
            }
            if connected && c != ' ' {
                strokes.push(vec![(x + 22.0, y + 30.0), (x + 32.0, y + 27.0)]);
            }
            x += 32.0;
        }
        expected.push(crate::capture::ExpectedSegment {
            id: format!("line-{line}"),
            text: text.clone(),
            order: Some(order),
            formula: text.contains('='),
            location: crate::capture::Location::Region {
                page: 0,
                x: 0.095,
                y: (y - 5.0) / f64::from(HEIGHT),
                width: (x - 90.0) / f64::from(WIDTH),
                height: 45.0 / f64::from(HEIGHT),
            },
        });
    }
    // Visible crossed-out marks and a margin tick, not an extra transcript.
    strokes.push(vec![(110.0, 920.0), (310.0, 930.0)]);
    strokes.push(vec![(110.0, 930.0), (310.0, 920.0)]);
    strokes.push(vec![(45.0, 150.0), (65.0, 170.0), (85.0, 125.0)]);
    Ok((strokes, expected))
}

fn glyph(c: char) -> [u8; 7] {
    match c {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [14, 17, 16, 23, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [14, 4, 4, 4, 4, 4, 14],
        'J' => [7, 2, 2, 2, 18, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 21, 19, 17, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 21, 10],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 2, 4, 8, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 16, 30, 1, 1, 30],
        '6' => [14, 16, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 1, 14],
        '=' => [0, 0, 31, 0, 31, 0, 0],
        '+' => [0, 4, 4, 31, 4, 4, 0],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        '_' => [0, 0, 0, 0, 0, 0, 31],
        _ => [0; 7],
    }
}

fn raster(strokes: &[Stroke]) -> image::RgbImage {
    let mut image = image::RgbImage::from_pixel(WIDTH, HEIGHT, image::Rgb([255; 3]));
    for stroke in strokes {
        for pair in stroke.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let steps = (a.0 - b.0).abs().max((a.1 - b.1).abs()).ceil() as u32 + 1;
            for step in 0..=steps {
                let t = f64::from(step) / f64::from(steps);
                let x = (a.0 + (b.0 - a.0) * t).round() as i32;
                let y = (a.1 + (b.1 - a.1) * t).round() as i32;
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        if let (Ok(x), Ok(y)) = (u32::try_from(x + dx), u32::try_from(y + dy))
                            && x < WIDTH
                            && y < HEIGHT
                        {
                            image.put_pixel(x, y, image::Rgb([20, 25, 35]));
                        }
                    }
                }
            }
        }
    }
    image
}

fn ink_json(id: &str, strokes: &[Stroke]) -> serde_json::Value {
    let strokes:Vec<_> = strokes.iter().enumerate().map(|(i,stroke)| serde_json::json!({
        "id":format!("s{i}"),"pen":"pen","input":"mouse","color":[20,25,35,255],"width":3.0,
        "offset":{"x":0.0,"y":0.0},"samples":stroke.iter().enumerate().map(|(t,(x,y))|serde_json::json!({
            "point":{"x":x,"y":y},"time_ms":t,"pressure":null,"tilt_x":null,"tilt_y":null
        })).collect::<Vec<_>>() })).collect();
    serde_json::json!({"version":1,"id":id,"capabilities":{"has_stylus":false,"has_pressure":false,"has_tilt":false},
        "pages":[{"id":"page-1","frame":{"width":WIDTH,"height":HEIGHT},"layers":[{"id":"layer-1","strokes":strokes}]}]})
}

fn pdf(pages: &[Vec<Stroke>]) -> Vec<u8> {
    let page_refs = (0..pages.len())
        .map(|i| format!("{} 0 R", 3 + i * 2))
        .collect::<Vec<_>>()
        .join(" ");
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!(
            "<< /Type /Pages /Count {} /Kids [{page_refs}] >>",
            pages.len()
        ),
    ];
    for (i, strokes) in pages.iter().enumerate() {
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {WIDTH} {HEIGHT}] /Contents {} 0 R >>",
            4 + i * 2
        ));
        let mut drawing = "0.08 0.1 0.14 RG 3 w 1 J\n".to_owned();
        for stroke in strokes {
            for pair in stroke.windows(2) {
                drawing.push_str(&format!(
                    "{} {} m {} {} l S\n",
                    pair[0].0,
                    f64::from(HEIGHT) - pair[0].1,
                    pair[1].0,
                    f64::from(HEIGHT) - pair[1].1
                ));
            }
        }
        objects.push(format!(
            "<< /Length {} >>\nstream\n{drawing}endstream",
            drawing.len()
        ));
    }
    let mut bytes = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::with_capacity(objects.len());
    for (i, object) in objects.iter().enumerate() {
        offsets.push(bytes.len());
        bytes.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", i + 1).as_bytes());
    }
    let xref = bytes.len();
    bytes.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        bytes.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    bytes.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    bytes
}

pub(super) fn wav(seconds: u32, mode: &str) -> Result<Vec<u8>, String> {
    let rate = 16_000_u32;
    let samples = rate * seconds;
    let length = samples * 2;
    let capacity = usize::try_from(samples)
        .map_err(crate::capture::err)?
        .checked_mul(2)
        .and_then(|bytes| bytes.checked_add(44))
        .ok_or_else(|| "wav byte length exceeds usize".to_owned())?;
    let mut bytes = Vec::with_capacity(capacity);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(length + 36).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * 2).to_le_bytes());
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&length.to_le_bytes());
    let mut rng = 0x3129_4731_u32;
    for i in 0..samples {
        rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
        let sample: i16 = match mode {
            "noise" => i16::try_from(rng >> 18).map_err(crate::capture::err)? - 8192,
            "fragmented-tones" if i % 9600 < 4800 => {
                if i % 40 < 20 {
                    6000
                } else {
                    -6000
                }
            }
            "overlap" => {
                (if i % 40 < 20 { 3000 } else { -3000 }) + (if i % 52 < 26 { 3000 } else { -3000 })
            }
            _ => 0,
        };
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    Ok(bytes)
}
