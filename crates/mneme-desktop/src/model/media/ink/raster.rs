//! Deterministic rasterization of retained strokes, with a reversible spatial
//! map. Raster pixels are derivatives; stroke JSON is always the original.

const LONG_SIDE: f64 = 2048.0;
const PIXEL_WORK: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn bounds(self) -> mneme_notes::ink::Bounds {
        mneme_notes::ink::Bounds {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub page: u32,
    pub layer: String,
    /// Page-unit rectangle; intersecting strokes are retained whole.
    pub region: Rect,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappedStroke {
    pub id: String,
    pub bounds: Rect,
    pub radius: f64,
    pub path: Vec<[f64; 2]>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    pub version: u32,
    pub selection: Selection,
    pub page_width: f64,
    pub page_height: f64,
    pub width: u32,
    pub height: u32,
    /// Crop in original page units, including pen-width padding.
    pub crop: Rect,
    pub strokes: Vec<MappedStroke>,
}

impl Mapping {
    /// A normalized result rectangle on the raster, mapped only to the exact
    /// selected retained IDs whose painted paths overlap it. Never nearest-ID.
    pub fn locate(&self, rect: Rect) -> Result<Vec<String>, String> {
        let original = self.original_bounds(rect)?;
        Ok(self
            .strokes
            .iter()
            .filter(|stroke| {
                stroke.bounds.bounds().intersects(original)
                    && stroke.path.first().is_some_and(|first| {
                        let mut previous = *first;
                        stroke.path.iter().any(|next| {
                            let is_hit =
                                capsule_intersects(previous, *next, stroke.radius, original);
                            previous = *next;
                            is_hit
                        })
                    })
            })
            .map(|stroke| stroke.id.clone())
            .collect())
    }

    /// Layout telemetry has a page rectangle, not a text-to-stroke citation.
    /// Move it out of crop coordinates without changing its detection meaning.
    pub(super) fn on_page(&self, rect: Rect) -> Result<Rect, String> {
        let bounds = self.original_bounds(rect)?;
        let (width, height) = (self.page_width, self.page_height);
        if !(width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0) {
            return Err("ink map has no valid original page frame".to_owned());
        }
        let x = bounds.x / width;
        let y = bounds.y / height;
        // The crop was clipped to the page. Clamp roundoff at the far edge.
        Ok(Rect {
            x,
            y,
            width: (bounds.width / width).min(1.0 - x),
            height: (bounds.height / height).min(1.0 - y),
        })
    }

    fn original_bounds(&self, rect: Rect) -> Result<mneme_notes::ink::Bounds, String> {
        let location = mneme_core::MediaLocation::PageRegion {
            page: self.selection.page,
            frame: mneme_core::CoordinateFrame::Normalized,
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
        };
        location.validate().map_err(str::to_owned)?;
        Ok(mneme_notes::ink::Bounds {
            x: self.crop.x + rect.x * self.crop.width,
            y: self.crop.y + rect.y * self.crop.height,
            width: rect.width * self.crop.width,
            height: rect.height * self.crop.height,
        })
    }
}

pub struct Image {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub mapping: Mapping,
}

/// Finite, clipped, deterministic raster. Missing pressure/tilt is not filled
/// in; the portable image uses the authored width and color, not guessed force.
pub fn render(
    document: &mneme_notes::ink::Document,
    selection: &Selection,
) -> Result<Image, String> {
    let (page, selected) = selected_strokes(document, selection)?;
    let (crop, mapped) = map_strokes(page, &selected)?;
    let scale = (LONG_SIDE / crop.width.max(crop.height)).min(2.0);
    let width = (crop.width * scale).ceil().max(1.0) as u32;
    let height = (crop.height * scale).ceil().max(1.0) as u32;
    let image = draw(&selected, crop, (width, height), scale)?;
    let mut bytes = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut bytes),
        image.as_raw(),
        width,
        height,
        image::ExtendedColorType::Rgba8,
    )
    .map_err(|error| error.to_string())?;
    if bytes.len() > mneme_notes::ink::MAX_DOCUMENT_BYTES {
        return Err("derived raster exceeds 8 MiB".to_owned());
    }
    Ok(Image {
        bytes,
        width,
        height,
        mapping: Mapping {
            version: 1,
            selection: selection.clone(),
            page_width: page.frame.width,
            page_height: page.frame.height,
            width,
            height,
            crop,
            strokes: mapped,
        },
    })
}

/// The selected page and the visible strokes of the selected layer that
/// intersect the selected region, which must lie inside the page frame.
fn selected_strokes<'d>(
    document: &'d mneme_notes::ink::Document,
    selection: &Selection,
) -> Result<
    (
        &'d mneme_notes::ink::Page,
        Vec<&'d mneme_notes::ink::Stroke>,
    ),
    String,
> {
    document.validate()?;
    let page = document
        .pages
        .get(usize::try_from(selection.page).map_err(|error| error.to_string())?)
        .ok_or("ink page does not exist")?;
    let layer = page
        .layers
        .iter()
        .find(|layer| layer.id == selection.layer)
        .ok_or("ink layer does not exist")?;
    let r = selection.region;
    if ![r.x, r.y, r.width, r.height, r.x + r.width, r.y + r.height]
        .into_iter()
        .all(f64::is_finite)
        || r.x < 0.0
        || r.y < 0.0
        || r.width <= 0.0
        || r.height <= 0.0
        || r.x + r.width > page.frame.width
        || r.y + r.height > page.frame.height
    {
        return Err("recognition region must lie inside the retained page frame".to_owned());
    }
    let selected: Vec<_> = layer
        .strokes
        .iter()
        .filter(|stroke| {
            stroke.color[3] > 0
                && stroke
                    .bounds()
                    .is_some_and(|bounds| bounds.intersects(r.bounds()))
        })
        .collect();
    if selected.is_empty() {
        return Err("the selected region contains no strokes".to_owned());
    }
    Ok((page, selected))
}

/// The crop around the selected strokes, padded by their pen and clipped to
/// the page, and each stroke's mapping in page units.
fn map_strokes(
    page: &mneme_notes::ink::Page,
    selected: &[&mneme_notes::ink::Stroke],
) -> Result<(Rect, Vec<MappedStroke>), String> {
    let mut low_x = page.frame.width;
    let mut low_y = page.frame.height;
    let mut high_x: f64 = 0.0;
    let mut high_y: f64 = 0.0;
    let mut mapped = Vec::with_capacity(selected.len());
    for stroke in selected {
        let bounds = stroke.bounds().ok_or("stroke bounds unavailable")?;
        let padding = stroke.width / 2.0 + 2.0;
        let x = (bounds.x - padding).max(0.0);
        let y = (bounds.y - padding).max(0.0);
        let right = (bounds.x + bounds.width + padding).min(page.frame.width);
        let bottom = (bounds.y + bounds.height + padding).min(page.frame.height);
        low_x = low_x.min(x);
        low_y = low_y.min(y);
        high_x = high_x.max(right);
        high_y = high_y.max(bottom);
        mapped.push(MappedStroke {
            id: stroke.id.clone(),
            bounds: Rect {
                x,
                y,
                width: right - x,
                height: bottom - y,
            },
            radius: stroke.width / 2.0,
            path: stroke
                .samples
                .iter()
                .map(|sample| {
                    [
                        sample.point.x + stroke.offset.x,
                        sample.point.y + stroke.offset.y,
                    ]
                })
                .collect(),
        });
    }
    let crop = Rect {
        x: low_x,
        y: low_y,
        width: high_x - low_x,
        height: high_y - low_y,
    };
    Ok((crop, mapped))
}

/// Draw the selected strokes, cropped and scaled, on a white raster.
fn draw(
    selected: &[&mneme_notes::ink::Stroke],
    crop: Rect,
    (width, height): (u32, u32),
    scale: f64,
) -> Result<image::RgbaImage, String> {
    let mut image = image::RgbaImage::from_pixel(width, height, image::Rgba([255, 255, 255, 255]));
    let mut work = 0_u64;
    for stroke in selected {
        let point = |sample: &mneme_notes::ink::Sample| {
            (
                (sample.point.x + stroke.offset.x - crop.x) * f64::from(width) / crop.width,
                (sample.point.y + stroke.offset.y - crop.y) * f64::from(height) / crop.height,
            )
        };
        let radius = (stroke.width * scale / 2.0).max(0.5);
        let brush = Brush {
            radius,
            color: stroke.color,
        };
        let mut previous = point(stroke.samples.first().ok_or("empty stroke")?);
        for sample in &stroke.samples {
            let current = point(sample);
            line(&mut image, (previous, current), brush, &mut work)?;
            previous = current;
        }
    }
    Ok(image)
}

/// The pen one stroke is drawn with, in raster pixels.
#[derive(Clone, Copy)]
struct Brush {
    radius: f64,
    color: [u8; 4],
}

/// Draw one stroke segment, charging the pixels it covers to `work`.
fn line(
    image: &mut image::RgbaImage,
    (from, to): ((f64, f64), (f64, f64)),
    Brush { radius, color }: Brush,
    work: &mut u64,
) -> Result<(), String> {
    let left = (from.0.min(to.0) - radius).floor().max(0.0) as u32;
    let top = (from.1.min(to.1) - radius).floor().max(0.0) as u32;
    let right = ((from.0.max(to.0) + radius).ceil() as u32).min(image.width());
    let bottom = ((from.1.max(to.1) + radius).ceil() as u32).min(image.height());
    let area =
        u64::from(right.saturating_sub(left)).saturating_mul(u64::from(bottom.saturating_sub(top)));
    *work = work.saturating_add(area);
    if *work > PIXEL_WORK {
        return Err(
            "stroke raster exceeds its finite pixel-work bound; select a smaller region".to_owned(),
        );
    }
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let length = dx * dx + dy * dy;
    for y in top..bottom {
        for x in left..right {
            let px = f64::from(x) + 0.5;
            let py = f64::from(y) + 0.5;
            let t = if length == 0.0 {
                0.0
            } else {
                ((px - from.0) * dx + (py - from.1) * dy) / length
            }
            .clamp(0.0, 1.0);
            if (px - from.0 - t * dx).hypot(py - from.1 - t * dy) > radius {
                continue;
            }
            let pixel = image.get_pixel_mut(x, y);
            let alpha = u32::from(color[3]);
            for (component, ink) in pixel.0.iter_mut().take(3).zip(color) {
                let blended =
                    (u32::from(*component) * (255 - alpha) + u32::from(ink) * alpha + 127) / 255;
                *component = u8::try_from(blended).map_err(|error| error.to_string())?;
            }
        }
    }
    Ok(())
}

fn capsule_intersects(
    from: [f64; 2],
    to: [f64; 2],
    radius: f64,
    rect: mneme_notes::ink::Bounds,
) -> bool {
    let right = rect.x + rect.width;
    let bottom = rect.y + rect.height;
    let mut low: f64 = 0.0;
    let mut high: f64 = 1.0;
    let mut is_crossing = true;
    for (start, end, min, max) in [
        (from[0], to[0], rect.x, right),
        (from[1], to[1], rect.y, bottom),
    ] {
        let delta = end - start;
        if delta == 0.0 {
            if start < min || start > max {
                is_crossing = false;
            }
        } else {
            let a = (min - start) / delta;
            let b = (max - start) / delta;
            low = low.max(a.min(b));
            high = high.min(a.max(b));
        }
    }
    if is_crossing && low <= high {
        return true;
    }
    for point in [from, to] {
        if (point[0] - point[0].clamp(rect.x, right))
            .hypot(point[1] - point[1].clamp(rect.y, bottom))
            <= radius
        {
            return true;
        }
    }
    let dx = to[0] - from[0];
    let dy = to[1] - from[1];
    let length = dx * dx + dy * dy;
    [
        (rect.x, rect.y),
        (right, rect.y),
        (rect.x, bottom),
        (right, bottom),
    ]
    .into_iter()
    .any(|(x, y)| {
        let t = if length == 0.0 {
            0.0
        } else {
            ((x - from[0]) * dx + (y - from[1]) * dy) / length
        }
        .clamp(0.0, 1.0);
        (x - from[0] - t * dx).hypot(y - from[1] - t * dy) <= radius
    })
}
