const MAX_EDIT_WORK: usize = 32 * 1024 * 1024;

/// Edge punctuation trimmed from the start of a word: ASCII punctuation
/// except `_`, `-` and `.`, so names such as `.env` and `-v` keep their mark.
fn leading_edge(c: char) -> bool {
    c.is_ascii_punctuation() && !matches!(c, '_' | '-' | '.')
}

/// Edge punctuation trimmed from the end of a word: ASCII punctuation except
/// `_` and `-`. A trailing period ends a sentence or an abbreviation; it is
/// not part of `2015.` or `complaint.`.
fn trailing_edge(c: char) -> bool {
    c.is_ascii_punctuation() && !matches!(c, '_' | '-')
}

pub(super) fn words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|word| {
            word.trim_start_matches(leading_edge)
                .trim_end_matches(trailing_edge)
        })
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn distance<T: Eq>(reference: &[T], observed: &[T]) -> Result<u64, String> {
    if reference
        .len()
        .checked_mul(observed.len())
        .is_none_or(|work| work > MAX_EDIT_WORK)
    {
        return Err("scorer Levenshtein work bound exceeded; result remains unscored".to_owned());
    }
    // One row, with the shorter sequence as the allocation dimension.
    let (long, short) = if reference.len() < observed.len() {
        (observed, reference)
    } else {
        (reference, observed)
    };
    let mut row: Vec<usize> = (0..=short.len()).collect();
    for (i, a) in long.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, b) in short.iter().enumerate() {
            let prior = row[j + 1];
            row[j + 1] = (diagonal + usize::from(a != b))
                .min(row[j] + 1)
                .min(prior + 1);
            diagonal = prior;
        }
    }
    u64::try_from(row[short.len()]).map_err(super::err)
}

/// The fewest edits that turn `reference` into some contiguous part of
/// `observed`: a formula or word transcribed inside a larger recognized unit
/// pays nothing for the unit's other text.
fn substring_distance<T: Eq>(reference: &[T], observed: &[T]) -> Result<u64, String> {
    if reference
        .len()
        .checked_mul(observed.len())
        .is_none_or(|work| work > MAX_EDIT_WORK)
    {
        return Err("scorer Levenshtein work bound exceeded; result remains unscored".to_owned());
    }
    // Rows run over the reference; a free start and end in `observed` are the
    // zero first row and the minimum over the last row.
    let mut row = vec![0_usize; observed.len() + 1];
    for (i, a) in reference.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, b) in observed.iter().enumerate() {
            let prior = row[j + 1];
            row[j + 1] = (diagonal + usize::from(a != b))
                .min(row[j] + 1)
                .min(prior + 1);
            diagonal = prior;
        }
    }
    let best = row.iter().copied().min().unwrap_or(reference.len());
    u64::try_from(best).map_err(super::err)
}

fn rate(
    errors: u64,
    reference: usize,
    observed: usize,
) -> Result<crate::capture::ErrorRate, String> {
    let reference = u64::try_from(reference).map_err(super::err)?;
    Ok(crate::capture::ErrorRate {
        errors,
        reference,
        observed: u64::try_from(observed).map_err(super::err)?,
        rate: (reference != 0).then(|| errors as f64 / reference as f64),
    })
}

fn named(expected: &[String], observed: &[String]) -> Result<crate::capture::ErrorRate, String> {
    let mut used = vec![false; observed.len()];
    let mut errors = 0;
    let mut count = 0;
    for expected in expected {
        let tokens = words(expected);
        count += tokens.len();
        // Technical phrases must remain contiguous, not merely have their words somewhere.
        let at = observed
            .windows(tokens.len().max(1))
            .enumerate()
            .find(|(at, window)| {
                !tokens.is_empty()
                    && *window == tokens.as_slice()
                    && used[*at..*at + tokens.len()].iter().all(|used| !used)
            })
            .map(|(at, _)| at);
        if let Some(at) = at {
            used[at..at + tokens.len()].fill(true);
        } else {
            errors += u64::try_from(tokens.len()).map_err(super::err)?;
        }
    }
    rate(
        errors,
        count,
        count.saturating_sub(usize::try_from(errors).map_err(super::err)?),
    )
}

/// Field names production search reads before a colon.
const SEARCH_FIELDS: [&str; 5] = ["tag", "path", "file", "line", "task"];

/// Whether `query` is plain search words: no quoted phrase, negation, regular
/// expression, `OR` or field, so that production search matches each word as
/// a lowercase substring and [`holds_query`] says exactly what it must find.
pub(super) fn is_plain_query(query: &str) -> bool {
    !query.contains('"')
        && query.split_whitespace().all(|term| {
            !term.starts_with(['-', '/'])
                && term != "OR"
                && term
                    .split_once(':')
                    .is_none_or(|(field, _)| !SEARCH_FIELDS.contains(&field))
        })
}

/// Whether `text` holds every word of a plain query as production search
/// matches it: each lowercase word a substring of the lowercase text.
pub(super) fn holds_query(text: &str, query: &str) -> bool {
    let lowercase = text.to_lowercase();
    query
        .split_whitespace()
        .all(|term| lowercase.contains(&term.to_lowercase()))
}

/// Truth search queries the recognized text does not hold. A miss is
/// recognition quality: search cannot find words the recognizer never wrote.
fn query_misses(queries: &[String], text: &str) -> Result<crate::capture::ErrorRate, String> {
    let held = queries
        .iter()
        .filter(|query| holds_query(text, query))
        .count();
    let missed = queries.len().saturating_sub(held);
    rate(
        u64::try_from(missed).map_err(super::err)?,
        queries.len(),
        held,
    )
}

pub(super) fn overlap(a: &crate::capture::Location, b: &crate::capture::Location) -> f64 {
    match (a, b) {
        (
            crate::capture::Location::Audio {
                start_ms: a0,
                end_ms: a1,
                channel: ac,
            },
            crate::capture::Location::Audio {
                start_ms: b0,
                end_ms: b1,
                channel: bc,
            },
        ) if ac == bc => {
            let intersection = a1.min(*b1) - a0.max(*b0);
            intersection.max(0.0) / (a1.max(*b1) - a0.min(*b0))
        }
        (
            crate::capture::Location::Region {
                page: ap,
                x: ax,
                y: ay,
                width: aw,
                height: ah,
            },
            crate::capture::Location::Region {
                page: bp,
                x: bx,
                y: by,
                width: bw,
                height: bh,
            },
        ) if ap == bp => {
            let width = (ax + aw).min(bx + bw) - ax.max(*bx);
            let height = (ay + ah).min(by + bh) - ay.max(*by);
            let intersection = width.max(0.0) * height.max(0.0);
            intersection / (aw * ah + bw * bh - intersection)
        }
        (
            crate::capture::Location::Strokes {
                page: ap,
                layer: al,
                strokes: as_,
            },
            crate::capture::Location::Strokes {
                page: bp,
                layer: bl,
                strokes: bs,
            },
        ) if ap == bp && al == bl => {
            let a = as_.iter().collect::<std::collections::BTreeSet<_>>();
            let b = bs.iter().collect::<std::collections::BTreeSet<_>>();
            let union = a.union(&b).count();
            if union == 0 {
                0.0
            } else {
                a.intersection(&b).count() as f64 / union as f64
            }
        }
        _ => 0.0,
    }
}

/// How an expected source unit was located among the recognized ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Located {
    /// One recognized unit at the expected unit's own granularity.
    Unit(usize),
    /// A larger recognized unit that contains a finer expected unit, such as
    /// a word or line inside a recognized paragraph.
    Within(usize),
}

impl Located {
    pub(super) fn index(self) -> usize {
        match self {
            Self::Unit(index) | Self::Within(index) => index,
        }
    }
}

/// Locate every expected unit. Units at the recognizer's granularity match
/// one-to-one by overlap, so duplicate output cannot cover two truths. An
/// expected region or stroke set still unmatched is located by the smallest
/// strictly larger recognized unit covering at least `threshold` of it; one
/// paragraph may locate many words. Time intervals have no containment rule,
/// so seek accuracy stays measured against the recognizer's own boundaries.
/// Text never decides whether a source unit was located.
pub(super) fn matches(
    truth: &crate::capture::TruthCase,
    observed: &[crate::capture::ObservedSegment],
    threshold: f64,
) -> Vec<Option<Located>> {
    let candidates = candidates(truth, observed, threshold);
    let units = assign_all(&candidates, observed.len(), truth.segments.len());
    truth
        .segments
        .iter()
        .zip(units)
        .map(|(expected, unit)| match unit {
            Some(index) => Some(Located::Unit(index)),
            None => containing(&expected.location, observed, threshold).map(Located::Within),
        })
        .collect()
}

/// The smallest recognized unit strictly larger than `expected` that covers
/// at least `threshold` of it.
fn containing(
    expected: &crate::capture::Location,
    observed: &[crate::capture::ObservedSegment],
    threshold: f64,
) -> Option<usize> {
    observed
        .iter()
        .enumerate()
        .filter_map(|(index, actual)| {
            let (covered, size) = coverage(expected, actual.location.as_ref()?)?;
            (covered > 0.0 && covered >= threshold).then_some((index, size))
        })
        .min_by(|(ai, a), (bi, b)| a.total_cmp(b).then(ai.cmp(bi)))
        .map(|(index, _)| index)
}

/// The share of `expected` that a strictly larger `actual` covers, with the
/// size of `actual`; `None` when `actual` is not a larger spatial unit.
fn coverage(
    expected: &crate::capture::Location,
    actual: &crate::capture::Location,
) -> Option<(f64, f64)> {
    match (expected, actual) {
        (
            crate::capture::Location::Region {
                page: ap,
                x: ax,
                y: ay,
                width: aw,
                height: ah,
            },
            crate::capture::Location::Region {
                page: bp,
                x: bx,
                y: by,
                width: bw,
                height: bh,
            },
        ) if ap == bp => {
            let area = aw * ah;
            let size = bw * bh;
            if area <= 0.0 || size <= area {
                return None;
            }
            let width = (ax + aw).min(bx + bw) - ax.max(*bx);
            let height = (ay + ah).min(by + bh) - ay.max(*by);
            Some((width.max(0.0) * height.max(0.0) / area, size))
        }
        (
            crate::capture::Location::Strokes {
                page: ap,
                layer: al,
                strokes: as_,
            },
            crate::capture::Location::Strokes {
                page: bp,
                layer: bl,
                strokes: bs,
            },
        ) if ap == bp && al == bl => {
            let a = as_.iter().collect::<std::collections::BTreeSet<_>>();
            let b = bs.iter().collect::<std::collections::BTreeSet<_>>();
            if a.is_empty() || b.len() <= a.len() {
                return None;
            }
            let shared = a.intersection(&b).count();
            Some((shared as f64 / a.len() as f64, b.len() as f64))
        }
        _ => None,
    }
}

/// The text a finer expected unit is corrected to inside the recognized unit
/// that contains it, as a reader would edit it: the run of as many tokens as
/// the expected text has words that reads closest to it is replaced, keeping
/// the unit's other text and the run's outer edge punctuation. `None` when
/// the recognized unit has no token to correct.
pub(super) fn corrected_within(
    text: &str,
    expected: &str,
    replacement: &str,
) -> Result<Option<String>, String> {
    let target: Vec<char> = words(expected).join(" ").chars().collect();
    let tokens = token_cores(text);
    let length = words(expected).len().clamp(1, tokens.len().max(1));
    let mut best: Option<(u64, std::ops::Range<usize>)> = None;
    for run in tokens.windows(length) {
        let (Some(first), Some(last)) = (run.first(), run.last()) else {
            continue;
        };
        let candidate: Vec<char> = run
            .iter()
            .map(|core| text[core.clone()].to_lowercase())
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .collect();
        let errors = distance(&target, &candidate)?;
        if best.as_ref().is_none_or(|(fewest, _)| errors < *fewest) {
            best = Some((errors, first.start..last.end));
        }
    }
    Ok(best.map(|(_, span)| format!("{}{replacement}{}", &text[..span.start], &text[span.end..])))
}

/// The byte ranges of every whitespace-separated token's core, without the
/// edge punctuation `words` trims; tokens with no core are skipped.
fn token_cores(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut cores = Vec::with_capacity(text.len() / 4);
    let mut start = None;
    for (at, c) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')))
    {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(at),
            (true, Some(from)) => {
                start = None;
                if let Some(core) = core_span(&text[from..at]) {
                    cores.push(from + core.start..from + core.end);
                }
            }
            (true, None) | (false, Some(_)) => {}
        }
    }
    cores
}

/// The byte range of a token without the edge punctuation `words` trims.
fn core_span(token: &str) -> Option<std::ops::Range<usize>> {
    let trimmed = token.trim_start_matches(leading_edge);
    let start = token.len() - trimmed.len();
    let end = start + trimmed.trim_end_matches(trailing_edge).len();
    (end > start).then_some(start..end)
}

/// Whether `text` shows `phrase`: equal for a whole recognized unit, and as
/// a contiguous run of `words` for a finer unit corrected inside a larger one.
pub(super) fn shows(text: &str, phrase: &str, located: Located) -> bool {
    match located {
        Located::Unit(_) => text == phrase,
        Located::Within(_) => {
            let needle = words(phrase);
            !needle.is_empty()
                && words(text)
                    .windows(needle.len())
                    .any(|window| window == needle.as_slice())
        }
    }
}

/// Overlapping observed segments per expected region, best overlap first.
fn candidates(
    truth: &crate::capture::TruthCase,
    observed: &[crate::capture::ObservedSegment],
    threshold: f64,
) -> Vec<Vec<usize>> {
    truth
        .segments
        .iter()
        .map(|expected| {
            let mut candidates: Vec<_> = observed
                .iter()
                .enumerate()
                .filter_map(|(i, observed)| {
                    let score = overlap(&expected.location, observed.location.as_ref()?);
                    (score > 0.0 && score >= threshold).then_some((i, score))
                })
                .collect();
            candidates.sort_by(|(ai, a), (bi, b)| b.total_cmp(a).then(ai.cmp(bi)));
            candidates.into_iter().map(|(i, _)| i).collect()
        })
        .collect()
}

/// Maximum-cardinality assignment of expected regions to observed segments.
fn assign_all(
    candidates: &[Vec<usize>],
    observed_len: usize,
    expected_len: usize,
) -> Vec<Option<usize>> {
    let mut owners = vec![None; observed_len];
    for expected in 0..expected_len {
        assign(
            expected,
            candidates,
            &mut owners,
            &mut vec![false; observed_len],
        );
    }
    let mut result = vec![None; expected_len];
    for (actual, expected) in owners.into_iter().enumerate() {
        if let Some(expected) = expected {
            result[expected] = Some(actual);
        }
    }
    result
}

fn assign(
    expected: usize,
    candidates: &[Vec<usize>],
    owners: &mut [Option<usize>],
    seen: &mut [bool],
) -> bool {
    // Explicit depth-first augmenting search. A frame is one expected region,
    // the next candidate index to try and the candidate whose current owner
    // sent us down a frame.
    let mut stack: Vec<(usize, usize, Option<usize>)> = Vec::with_capacity(candidates.len());
    stack.push((expected, 0, None));
    while let Some(&(expected, cursor, _)) = stack.last() {
        let Some(&actual) = candidates[expected].get(cursor) else {
            stack.pop();
            continue;
        };
        if let Some(frame) = stack.last_mut() {
            *frame = (expected, cursor + 1, Some(actual));
        }
        if seen[actual] {
            continue;
        }
        seen[actual] = true;
        match owners[actual] {
            Some(prior) => stack.push((prior, 0, None)),
            None => {
                owners[actual] = Some(expected);
                claim_unwound(&stack, owners);
                return true;
            }
        }
    }
    false
}

/// Give every frame above the deepest one the candidate it displaced.
fn claim_unwound(stack: &[(usize, usize, Option<usize>)], owners: &mut [Option<usize>]) {
    for (expected, _, taken) in stack.iter().rev().skip(1) {
        if let Some(actual) = taken {
            owners[*actual] = Some(*expected);
        }
    }
}

/// Overlaps, seek errors and reading-order observations for one scoring pass.
struct Overlaps {
    ious: Vec<f64>,
    seek: Vec<f64>,
    order: Vec<((u32, u64), u32)>,
}

pub(super) fn score(
    truth: &crate::capture::TruthCase,
    text: &str,
    observed: &[crate::capture::ObservedSegment],
    min_iou: f64,
) -> Result<crate::capture::Quality, String> {
    let reference = words(&truth.transcript);
    let actual = words(text);
    // Characters are compared under the same normalization as words, so a
    // reference written in capitals is not an error on every letter.
    let reference_chars: Vec<_> = reference.join(" ").chars().collect();
    let actual_chars: Vec<_> = actual.join(" ").chars().collect();
    let word_distance = distance(&reference, &actual)?;
    let character_distance = distance(&reference_chars, &actual_chars)?;
    let matched = matches(truth, observed, min_iou);
    let overlaps = overlaps(truth, observed, &matched);
    let (formula_errors, formula_reference_count, formula_observed_count) =
        formula_metrics(truth, observed, &matched)?;
    let (pairs, inversions) = order_metrics(overlaps.order);
    let expected_regions = truth.segments.len() as u64;
    let found = matched.iter().flatten().count() as u64;
    let located_outputs = matched
        .iter()
        .flatten()
        .map(|located| located.index())
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    let source_accuracy = (expected_regions > 0).then(|| {
        if observed.is_empty() {
            0.0
        } else {
            located_outputs as f64 / observed.len() as f64
        }
    });
    Ok(crate::capture::Quality {
        word_error: rate(word_distance, reference.len(), actual.len())?,
        character_error: rate(
            character_distance,
            reference_chars.len(),
            actual_chars.len(),
        )?,
        technical_error: named(&truth.technical, &actual)?,
        number_error: named(&truth.numbers, &actual)?,
        query_misses: query_misses(&truth.queries, text)?,
        silence_words: truth
            .labels
            .iter()
            .any(|label| label == "silence" || label == "noise")
            .then_some(actual.len() as u64),
        expected_regions,
        missed_regions: expected_regions - found,
        source_accuracy,
        mean_region_iou: (!overlaps.ious.is_empty())
            .then(|| overlaps.ious.iter().sum::<f64>() / overlaps.ious.len() as f64),
        reading_order_error: (pairs > 0).then(|| inversions as f64 / pairs as f64),
        formula_error: rate(
            formula_errors,
            formula_reference_count,
            formula_observed_count,
        )?,
        max_seek_error_ms: overlaps.seek.into_iter().reduce(f64::max),
        coverage: (expected_regions > 0).then(|| found as f64 / expected_regions as f64),
        correction_edit_operations: character_distance,
    })
}

fn overlaps(
    truth: &crate::capture::TruthCase,
    observed: &[crate::capture::ObservedSegment],
    matched: &[Option<Located>],
) -> Overlaps {
    let mut ious = Vec::with_capacity(matched.len());
    let mut seek = Vec::with_capacity(matched.len());
    let mut order = Vec::with_capacity(matched.len());
    for (expected, located) in truth.segments.iter().zip(matched) {
        let Some((located, actual)) = located.and_then(|located| {
            observed
                .get(located.index())
                .map(|actual| (located, actual))
        }) else {
            continue;
        };
        let index = located.index();
        let page = match &actual.location {
            Some(
                crate::capture::Location::Region { page, .. }
                | crate::capture::Location::Strokes { page, .. },
            ) => *page,
            _ => 0,
        };
        // Truth without an authored reading order has no order to compare.
        if let Some(expected_order) = expected.order {
            order.push((
                (page, actual.block_order.map_or(index as u64, u64::from)),
                expected_order,
            ));
        }
        // Overlap measures tightness only between units of one granularity.
        if let (Located::Unit(_), Some(location)) = (located, &actual.location) {
            ious.push(overlap(&expected.location, location));
            if let (
                crate::capture::Location::Audio {
                    start_ms: a0,
                    end_ms: a1,
                    ..
                },
                crate::capture::Location::Audio {
                    start_ms: b0,
                    end_ms: b1,
                    ..
                },
            ) = (&expected.location, location)
            {
                seek.push((a0 - b0).abs().max((a1 - b1).abs()));
            }
        }
    }
    Overlaps { ious, seek, order }
}

/// Formula character errors and reference/observed character lengths.
fn formula_metrics(
    truth: &crate::capture::TruthCase,
    observed: &[crate::capture::ObservedSegment],
    matched: &[Option<Located>],
) -> Result<(u64, usize, usize), String> {
    let mut formula_reference = String::new();
    let mut formula_observed = String::new();
    let mut formula_errors = 0;
    let mut formula_reference_count = 0;
    let mut formula_observed_count = 0;
    for (expected, located) in truth.segments.iter().zip(matched) {
        if !expected.formula {
            continue;
        }
        formula_reference.clear();
        formula_observed.clear();
        formula_reference.extend(expected.text.chars().filter(|c| !c.is_whitespace()));
        if let Some(actual) = located.and_then(|located| observed.get(located.index())) {
            formula_observed.extend(actual.text.chars().filter(|c| !c.is_whitespace()));
        }
        let a: Vec<_> = formula_reference.chars().collect();
        let b: Vec<_> = formula_observed.chars().collect();
        // A formula inside a larger recognized unit is scored against its
        // closest part of that unit, not the whole unit's text.
        formula_errors += match located {
            Some(Located::Within(_)) => substring_distance(&a, &b)?,
            Some(Located::Unit(_)) | None => distance(&a, &b)?,
        };
        formula_reference_count += a.len();
        formula_observed_count += b.len();
    }
    Ok((
        formula_errors,
        formula_reference_count,
        formula_observed_count,
    ))
}

/// Reading-order pairs and inversions over the observed segment order.
fn order_metrics(mut order: Vec<((u32, u64), u32)>) -> (u64, u64) {
    order.sort_by_key(|(actual, _)| *actual);
    let mut inversions = 0_u64;
    let mut pairs = 0_u64;
    for (i, (_, a)) in order.iter().enumerate() {
        for (_, b) in order.iter().skip(i + 1) {
            pairs += 1;
            inversions += u64::from(a > b);
        }
    }
    (pairs, inversions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omission_and_silence_do_not_get_zero_error_rates() {
        assert_eq!(distance(&['é', 'λ'], &['é']).unwrap(), 1);
        let empty = rate(3, 0, 3).unwrap();
        assert_eq!(empty.errors, 3);
        assert_eq!(empty.rate, None);
        assert_eq!(
            named(
                &["PaddleOCR-VL".to_owned(), "PaddleOCR-VL".to_owned()],
                &words("PaddleOCR-VL")
            )
            .unwrap()
            .errors,
            1
        );
        assert_eq!(
            named(&["x".to_owned(), "a b".to_owned()], &words("a x b"))
                .unwrap()
                .errors,
            2
        );
    }

    #[test]
    fn source_matching_cannot_reuse_one_result_for_two_regions() {
        let location = crate::capture::Location::Region {
            page: 0,
            x: 0.1,
            y: 0.2,
            width: 0.2,
            height: 0.1,
        };
        let truth = crate::capture::TruthCase {
            asset: "p01".to_owned(),
            transcript: "a b".to_owned(),
            labels: vec![],
            technical: vec![],
            numbers: vec![],
            segments: (0..2)
                .map(|order| super::super::ExpectedSegment {
                    id: order.to_string(),
                    text: "a".to_owned(),
                    location: location.clone(),
                    order: Some(order),
                    formula: false,
                })
                .collect(),
            queries: vec![],
            corrections: vec![],
        };
        let observed = crate::capture::ObservedSegment {
            text_pin: String::new(),
            span_start: 0,
            span_end: 0,
            text: "a".to_owned(),
            location: Some(location),
            corrected: false,
            block_identity: None,
            block_reading: None,
            block_label: None,
            block_order: None,
        };
        let quality = score(&truth, "a", &[observed], 0.5).unwrap();
        assert_eq!(quality.missed_regions, 1);
        assert_eq!(quality.coverage, Some(0.5));
        assert_eq!(
            overlap(
                &truth.segments[0].location,
                &crate::capture::Location::Region {
                    page: 1,
                    x: 0.1,
                    y: 0.2,
                    width: 0.2,
                    height: 0.1
                }
            ),
            0.0
        );
    }

    fn region(x: f64, y: f64, width: f64, height: f64) -> crate::capture::Location {
        crate::capture::Location::Region {
            page: 0,
            x,
            y,
            width,
            height,
        }
    }

    fn word(
        id: &str,
        text: &str,
        location: crate::capture::Location,
    ) -> super::super::ExpectedSegment {
        super::super::ExpectedSegment {
            id: id.to_owned(),
            text: text.to_owned(),
            location,
            order: None,
            formula: false,
        }
    }

    fn passage(text: &str, location: crate::capture::Location) -> crate::capture::ObservedSegment {
        crate::capture::ObservedSegment {
            text_pin: String::new(),
            span_start: 0,
            span_end: 0,
            text: text.to_owned(),
            location: Some(location),
            corrected: false,
            block_identity: None,
            block_reading: None,
            block_label: None,
            block_order: Some(0),
        }
    }

    #[test]
    fn words_inside_a_recognized_paragraph_are_located_by_it() {
        let truth = crate::capture::TruthCase {
            asset: "page".to_owned(),
            transcript: String::new(),
            labels: vec![],
            technical: vec![],
            numbers: vec![],
            segments: vec![
                word("w0", "absolutly", region(0.12, 0.21, 0.1, 0.03)),
                word("w1", "correct", region(0.3, 0.25, 0.1, 0.03)),
                // Outside the paragraph: still missed.
                word("w2", "margin", region(0.8, 0.8, 0.1, 0.03)),
            ],
            queries: vec![],
            corrections: vec![],
        };
        let observed = [passage(
            "an absolutely correct idea",
            region(0.1, 0.2, 0.5, 0.1),
        )];
        let matched = matches(&truth, &observed, 0.5);
        assert_eq!(
            matched,
            vec![Some(Located::Within(0)), Some(Located::Within(0)), None]
        );
        let quality = score(&truth, "an absolutely correct idea", &observed, 0.5).unwrap();
        assert_eq!(quality.missed_regions, 1);
        assert_eq!(
            quality.source_accuracy,
            Some(1.0),
            "one located paragraph of one"
        );
        assert_eq!(
            quality.mean_region_iou, None,
            "words and a paragraph have no comparable overlap"
        );
        assert_eq!(
            quality.reading_order_error, None,
            "no authored reading order"
        );
        // A word half outside the paragraph is still covered enough; one
        // barely inside it is not.
        let barely = word("w3", "x", region(0.58, 0.29, 0.1, 0.03));
        assert_eq!(containing(&barely.location, &observed, 0.5), None);
    }

    #[test]
    fn a_word_is_corrected_inside_its_paragraph_and_a_line_as_a_run() {
        assert_eq!(
            corrected_within("an (absolutely) correct idea", "absolutly", "absolutly").unwrap(),
            Some("an (absolutly) correct idea".to_owned())
        );
        assert_eq!(
            corrected_within(
                "Toroids: 31.9 toroids fit here",
                "319 toroids",
                "319 toroids"
            )
            .unwrap(),
            Some("Toroids: 319 toroids fit here".to_owned())
        );
        assert_eq!(corrected_within("  ", "word", "word").unwrap(), None);
        let within = Located::Within(0);
        assert!(shows("an (absolutly) correct idea", "absolutly", within));
        assert!(!shows("an absolutely correct idea", "absolutly", within));
        assert!(!shows("absolutly", "absolutly ", Located::Unit(0)));
    }

    #[test]
    fn capitals_in_a_reference_are_not_character_errors() {
        let truth = crate::capture::TruthCase {
            asset: "speech".to_owned(),
            transcript: "HE BEGAN A CONFUSED COMPLAINT".to_owned(),
            labels: vec![],
            technical: vec![],
            numbers: vec![],
            segments: vec![],
            queries: vec![],
            corrections: vec![],
        };
        let quality = score(&truth, "He began a confused complaint.", &[], 0.5).unwrap();
        assert_eq!(quality.character_error.rate, Some(0.0));
        assert_eq!(quality.word_error.rate, Some(0.0));
        let quality = score(&truth, "He began a confused complain.", &[], 0.5).unwrap();
        assert_eq!(quality.character_error.errors, 1);
    }

    #[test]
    fn only_plain_words_are_truth_queries() {
        for plain in ["absolutly", "CONFUSED COMPLAINT", "4:30 x-ray", "Note: or"] {
            assert!(is_plain_query(plain), "{plain}");
        }
        for syntax in [
            "\"a phrase\"",
            "-absent",
            "/regex/",
            "a OR b",
            "tag:x",
            "words path:notes",
        ] {
            assert!(!is_plain_query(syntax), "{syntax}");
        }
    }

    #[test]
    fn a_query_the_recognizer_never_wrote_is_a_quality_miss() {
        // The writer misspelled a word the recognizer wrote correctly: search
        // for the writer's spelling cannot find it, and that is not a search defect.
        let text = "I find this idea absolutely correct.\nMusicians lose money.";
        assert!(holds_query(text, "musicians LOSE"));
        assert!(holds_query(text, "correct"));
        assert!(!holds_query(text, "absolutly"));
        assert!(!holds_query(text, "musicians earn"));
        let truth = crate::capture::TruthCase {
            asset: "page".to_owned(),
            transcript: String::new(),
            labels: vec![],
            technical: vec![],
            numbers: vec![],
            segments: vec![],
            queries: vec!["absolutly".to_owned(), "Musicians".to_owned()],
            corrections: vec![],
        };
        let misses = score(&truth, text, &[], 0.5).unwrap().query_misses;
        assert_eq!(
            (misses.errors, misses.reference, misses.observed),
            (1, 2, 1)
        );
        assert_eq!(misses.rate, Some(0.5));
    }

    #[test]
    fn a_formula_inside_a_larger_unit_is_scored_against_its_closest_part() {
        assert_eq!(
            substring_distance(&['a', '=', 'b'], &['x', 'a', '=', 'b', 'y']).unwrap(),
            0
        );
        assert_eq!(
            substring_distance(&['a', '=', 'b'], &['a', '+', 'b']).unwrap(),
            1
        );
        assert_eq!(substring_distance(&['a', 'b'], &[]).unwrap(), 2);
    }
}
