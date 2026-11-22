//! Refuse malformed or over-budget ink before the editor or store mutates.

pub(super) fn is_identity(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= super::ID_BYTES && !id.chars().any(char::is_control)
}

/// Admit one more identity into the set seen so far.
fn identity<'a>(
    id: &'a str,
    mut known: std::collections::BTreeSet<&'a str>,
) -> Result<std::collections::BTreeSet<&'a str>, String> {
    if !is_identity(id) || !known.insert(id) {
        return Err("ink identities must be nonempty, bounded and unique".to_owned());
    }
    Ok(known)
}

pub(super) fn document(document: &super::Document) -> Result<(), String> {
    if document.version != 1 || document.pages.is_empty() || document.pages.len() > super::MAX_PAGES
    {
        return Err("unsupported ink version or page count".to_owned());
    }
    if (document.capabilities.has_pressure || document.capabilities.has_tilt)
        && !document.capabilities.has_stylus
    {
        return Err("pen pressure/tilt requires declared stylus capability".to_owned());
    }
    let mut known = identity(&document.id, std::collections::BTreeSet::new())?;
    let mut samples = 0_usize;
    for page in &document.pages {
        known = identity(&page.id, known)?;
        frame(page.frame)?;
        if page.layers.is_empty() || page.layers.len() > super::MAX_LAYERS {
            return Err("ink layer count is outside its bound".to_owned());
        }
        for layer in &page.layers {
            known = identity(&layer.id, known)?;
            if layer.strokes.len() > super::MAX_STROKES {
                return Err("ink stroke count is outside its bound".to_owned());
            }
            for stroke in &layer.strokes {
                known = identity(&stroke.id, known)?;
                check_stroke(stroke, page.frame, document.capabilities)?;
                samples = samples
                    .checked_add(stroke.samples.len())
                    .filter(|total| *total <= super::MAX_TOTAL_SAMPLES)
                    .ok_or("ink sample budget exceeded")?;
            }
        }
    }
    Ok(())
}

fn frame(frame: super::Frame) -> Result<(), String> {
    if ![frame.width, frame.height]
        .into_iter()
        .all(|size| size.is_finite() && size > 0.0 && size <= super::MAX_PAGE_UNITS)
    {
        return Err("ink page dimensions are invalid or oversized".to_owned());
    }
    Ok(())
}

pub(super) fn check_stroke(
    stroke: &super::Stroke,
    frame: super::Frame,
    capabilities: super::Capabilities,
) -> Result<(), String> {
    if stroke.samples.is_empty()
        || stroke.samples.len() > super::MAX_SAMPLES
        || !stroke.width.is_finite()
        || stroke.width <= 0.0
        || stroke.width > super::MAX_PEN_UNITS
        || !stroke.offset.x.is_finite()
        || !stroke.offset.y.is_finite()
    {
        return Err("ink stroke geometry is invalid or oversized".to_owned());
    }
    let is_stylus = stroke.input == super::Input::Stylus;
    if is_stylus && !capabilities.has_stylus {
        return Err("stylus input was not declared available".to_owned());
    }
    let mut previous = None;
    for sample in &stroke.samples {
        let point = super::Point {
            x: sample.point.x + stroke.offset.x,
            y: sample.point.y + stroke.offset.y,
        };
        if !frame.contains(sample.point)
            || !frame.contains(point)
            || previous.is_some_and(|time| sample.time_ms < time)
        {
            return Err("ink sample is outside the page or goes backwards in time".to_owned());
        }
        sample_data(sample, capabilities, is_stylus)?;
        previous = Some(sample.time_ms);
    }
    Ok(())
}

fn sample_data(
    sample: &super::Sample,
    capabilities: super::Capabilities,
    is_stylus: bool,
) -> Result<(), String> {
    if let Some(pressure) = sample.pressure
        && (!is_stylus
            || !capabilities.has_pressure
            || !pressure.is_finite()
            || !(0.0..=1.0).contains(&pressure))
    {
        return Err("ink pressure is invalid or unavailable on the declared input".to_owned());
    }
    for tilt in [sample.tilt_x, sample.tilt_y].into_iter().flatten() {
        if !is_stylus
            || !capabilities.has_tilt
            || !tilt.is_finite()
            || !(-90.0..=90.0).contains(&tilt)
        {
            return Err("ink tilt is invalid or unavailable on the declared input".to_owned());
        }
    }
    Ok(())
}
