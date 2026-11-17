//! Matching passages of the recognized text a note's media carry.
//!
//! A recognized text is searched in units: each aligned segment, which knows
//! where it lies in its media, and the unaligned stretches between segments,
//! line by line, which do not. A text whose alignment was invalidated has no
//! segments, so every passage it yields says that it has no location.

/// One searchable stretch of a recognized text, as a byte range.
struct Unit<'a> {
    start: usize,
    /// Exclusive.
    end: usize,
    location: Option<&'a crate::ports::Location>,
}

/// Matching passages of every searchable recognized text of a note, one page
/// of them, with the total that later pages use.
pub(super) fn hits(
    entry: &crate::vault::Entry,
    parsed: &super::query::Parsed,
    (offset, limit): (usize, usize),
    mut work: usize,
) -> Result<(Vec<super::PassageMatch>, usize, usize), (super::query::MatchError, usize)> {
    let eligible = super::query::line_filters(entry, parsed);
    let end = offset.saturating_add(limit);
    let mut passages = Vec::with_capacity(limit.min(super::SEARCH_LINE_PAGE_SIZE));
    let mut total = 0_usize;
    for recognized in &entry.recognized {
        let (Ok(_), crate::ports::NoteText::Text(content)) =
            (&recognized.lower, &recognized.text.content)
        else {
            continue;
        };
        let units = units(content, &recognized.text.segments);
        let mut matched: Vec<(usize, usize)> = Vec::with_capacity(units.len());
        for unit in &units {
            let Some(text) = content.get(unit.start..unit.end) else {
                continue;
            };
            let lowercase = text.to_lowercase();
            let (is_relevant, next_work) =
                super::query::relevant_line(&lowercase, text, parsed, &eligible, work)?;
            work = next_work;
            if !is_relevant {
                continue;
            }
            matched.push((unit.start, unit.end));
            if offset <= total && total < end {
                passages.extend(passage(&recognized.text, unit, text));
            }
            total = total.saturating_add(1);
        }
        // A line no matching unit lies in may still match as a whole.
        for line in uncovered_lines(content, &units, &matched) {
            let Some(text) = content.get(line.start..line.end) else {
                continue;
            };
            let (is_relevant, next_work) =
                super::query::relevant_line(&text.to_lowercase(), text, parsed, &eligible, work)?;
            work = next_work;
            if is_relevant {
                if offset <= total && total < end {
                    passages.extend(passage(&recognized.text, &line, text));
                }
                total = total.saturating_add(1);
            }
        }
    }
    Ok((passages, total, work))
}

fn passage(
    recognized: &crate::ports::RecognizedText,
    unit: &Unit<'_>,
    text: &str,
) -> Option<super::PassageMatch> {
    Some(super::PassageMatch {
        media: recognized.media,
        text: recognized.text,
        location: unit.location.cloned(),
        is_corrected: recognized.is_corrected,
        is_alignment_invalidated: recognized.is_alignment_invalidated,
        excerpt: super::line_excerpt(text.trim()),
    })
}

/// The units of one text: its aligned segments in text order, and its
/// unaligned stretches line by line. A segment that overlaps an earlier one,
/// lies outside the text or splits a character is left out.
fn units<'a>(content: &str, segments: &'a [crate::ports::Segment]) -> Vec<Unit<'a>> {
    let mut ordered: Vec<&crate::ports::Segment> = segments.iter().collect();
    ordered.sort_by_key(|segment| (segment.span.start(), segment.span.end()));
    let mut units = Vec::with_capacity(ordered.len().saturating_mul(2).saturating_add(1));
    let mut cursor = 0_usize;
    for segment in ordered {
        let Some((start, end)) = byte_range(content, segment.span) else {
            continue;
        };
        if start < cursor {
            continue;
        }
        units.extend(lines(content, cursor, start));
        units.push(Unit {
            start,
            end,
            location: Some(&segment.location),
        });
        cursor = end;
    }
    units.extend(lines(content, cursor, content.len()));
    units
}

/// The exclusive byte range of an inclusive span, when it lies on character
/// boundaries within the text.
fn byte_range(content: &str, span: mneme_core::SourceSpan) -> Option<(usize, usize)> {
    let start = usize::try_from(span.start()).ok()?;
    let end = usize::try_from(span.end()).ok()?.checked_add(1)?;
    let is_inside =
        end <= content.len() && content.is_char_boundary(start) && content.is_char_boundary(end);
    is_inside.then_some((start, end))
}

/// The non-blank lines of `content[start..end]`, as unaligned units.
fn lines<'a>(content: &str, start: usize, end: usize) -> Vec<Unit<'a>> {
    let Some(stretch) = content.get(start..end) else {
        return Vec::new();
    };
    let mut units = Vec::with_capacity(stretch.lines().count());
    let mut offset = start;
    for line in stretch.split_inclusive('\n') {
        let line_end = offset.saturating_add(line.len());
        // A unit ends before its line break, as a line of `str::lines` does.
        let content_end = offset.saturating_add(line.trim_end_matches(['\n', '\r']).len());
        if !line.trim().is_empty() {
            units.push(Unit {
                start: offset,
                end: content_end,
                location: None,
            });
        }
        offset = line_end;
    }
    units
}

/// The lines of a text no matching unit lies in, as units located where
/// exactly one aligned segment overlaps them: for a match no single segment
/// or stretch holds, such as two terms of one line in neighbouring segments.
///
/// Lines, units and matches are all in text order, so one walk over the
/// three finds every line's overlaps.
fn uncovered_lines<'a>(
    content: &str,
    units: &[Unit<'a>],
    matched: &[(usize, usize)],
) -> Vec<Unit<'a>> {
    let lines = lines(content, 0, content.len());
    let mut uncovered = Vec::with_capacity(lines.len());
    let (mut next_unit, mut next_match) = (0_usize, 0_usize);
    for line in lines {
        while units
            .get(next_unit)
            .is_some_and(|unit| unit.end <= line.start)
        {
            next_unit = next_unit.saturating_add(1);
        }
        while matched
            .get(next_match)
            .is_some_and(|(_, stop)| *stop <= line.start)
        {
            next_match = next_match.saturating_add(1);
        }
        let is_covered = matched
            .get(next_match)
            .is_some_and(|(start, _)| *start < line.end);
        if is_covered {
            continue;
        }
        let mut overlapping = units
            .get(next_unit..)
            .unwrap_or_default()
            .iter()
            .take_while(|unit| unit.start < line.end)
            .filter(|unit| unit.location.is_some());
        let location = match (overlapping.next(), overlapping.next()) {
            (Some(only), None) => only.location,
            (Some(_), Some(_)) | (None, _) => None,
        };
        uncovered.push(Unit { location, ..line });
    }
    uncovered
}
