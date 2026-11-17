//! Media a note references, and corrections of recognized media text.
//!
//! A note references a retained medium through a pinned target,
//! `mneme-image:<source>/<revision>` or `mneme-audio:<source>/<revision>`, in
//! an image or audio macro or a Markdown embed. Recognized text of that medium
//! is shown and searched with the note.
//!
//! A correction replaces the text of one aligned segment. Every other segment
//! keeps its text, so its span moves by the length the edit added or removed;
//! the corrected segment spans its replacement, or loses its alignment when
//! the replacement is empty.

/// Most media one note references.
pub const MAX_MEDIA_REFERENCES: usize = 64;
/// Hexadecimal characters of a record or revision identity.
const IDENTITY_HEX_CHARS: usize = 32;

/// The kind of medium a reference names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medium {
    Image,
    Audio,
}

impl Medium {
    /// The target prefix naming this kind of medium.
    pub const fn prefix(self) -> &'static str {
        match self {
            Medium::Image => "mneme-image:",
            Medium::Audio => "mneme-audio:",
        }
    }
}

/// One medium a note references.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reference {
    pub medium: Medium,
    pub pin: mneme_core::SourcePin,
}

/// The pinned target of a medium.
pub fn target(medium: Medium, pin: mneme_core::SourcePin) -> String {
    format!(
        "{}{}/{}",
        medium.prefix(),
        pin.source().to_hex(),
        pin.revision().to_hex()
    )
}

/// The medium a whole embed target names, when the target is exactly a
/// pinned media target.
pub fn parse_target(text: &str) -> Option<Reference> {
    [Medium::Image, Medium::Audio]
        .into_iter()
        .find_map(|medium| {
            let pin = parse_pin(text.strip_prefix(medium.prefix())?)?;
            (target(medium, pin) == text).then_some(Reference { medium, pin })
        })
}

/// Whether an embed target is exactly a pinned audio target.
pub fn is_audio_target(text: &str) -> bool {
    parse_target(text).is_some_and(|reference| reference.medium == Medium::Audio)
}

/// The media a note's source references, in source order, each at most once
/// and at most [`MAX_MEDIA_REFERENCES`] of them.
pub fn references(source: &str) -> Vec<Reference> {
    let mut found: Vec<(usize, Reference)> = [Medium::Image, Medium::Audio]
        .into_iter()
        .flat_map(|medium| {
            source
                .match_indices(medium.prefix())
                .filter_map(move |(at, prefix)| {
                    let rest = source.get(at.saturating_add(prefix.len())..)?;
                    parse_pin(rest).map(|pin| (at, Reference { medium, pin }))
                })
        })
        .collect();
    found.sort_by_key(|(at, _)| *at);
    let mut references: Vec<Reference> = Vec::with_capacity(found.len().min(MAX_MEDIA_REFERENCES));
    for (_, reference) in found {
        if references.len() == MAX_MEDIA_REFERENCES {
            break;
        }
        if !references.iter().any(|known| known.pin == reference.pin) {
            references.push(reference);
        }
    }
    references
}

/// `<source-hex>/<revision-hex>` at the start of `text`, followed by a
/// character that cannot continue an identity.
fn parse_pin(text: &str) -> Option<mneme_core::SourcePin> {
    let source = text.get(..IDENTITY_HEX_CHARS)?;
    let rest = text.get(IDENTITY_HEX_CHARS..)?.strip_prefix('/')?;
    let revision = rest.get(..IDENTITY_HEX_CHARS)?;
    let is_terminated = rest
        .get(IDENTITY_HEX_CHARS..)?
        .chars()
        .next()
        .is_none_or(|next| !next.is_ascii_hexdigit());
    if !is_terminated {
        return None;
    }
    Some(mneme_core::SourcePin::new(
        mneme_core::RecordId::from_hex(source).ok()?,
        mneme_core::RevisionId::from_hex(revision).ok()?,
    ))
}

/// A recognized text with one segment's text replaced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Correction {
    /// The corrected text.
    pub text: String,
    /// Each segment's span in the corrected text, in the order given. The
    /// corrected segment has none when its replacement is empty.
    pub spans: Vec<Option<mneme_core::SourceSpan>>,
}

/// Why a correction cannot keep the text's alignment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// No segment has the given position.
    NoSuchSegment,
    /// A span lies outside the text or splits a character.
    SpanOutsideText,
    /// Two segments share text, so editing one would move the other's
    /// boundary into the edit.
    OverlappingSegments,
}

/// Replace the text of segment `index` with `replacement`, moving every other
/// segment's span to the corrected text.
pub fn correct_segment(
    content: &str,
    spans: &[mneme_core::SourceSpan],
    index: usize,
    replacement: &str,
) -> Result<Correction, Refusal> {
    let ranges = spans
        .iter()
        .map(|span| byte_range(content, *span))
        .collect::<Option<Vec<_>>>()
        .ok_or(Refusal::SpanOutsideText)?;
    let (start, end) = *ranges.get(index).ok_or(Refusal::NoSuchSegment)?;
    let is_overlapping = ranges
        .iter()
        .enumerate()
        .any(|(position, (other_start, other_end))| {
            position != index && *other_start < end && start < *other_end
        });
    if is_overlapping {
        return Err(Refusal::OverlappingSegments);
    }
    let mut text = String::with_capacity(
        content
            .len()
            .saturating_sub(end.saturating_sub(start))
            .saturating_add(replacement.len()),
    );
    text.push_str(content.get(..start).ok_or(Refusal::SpanOutsideText)?);
    text.push_str(replacement);
    text.push_str(content.get(end..).ok_or(Refusal::SpanOutsideText)?);
    let spans = ranges
        .iter()
        .enumerate()
        .map(|(position, range)| {
            moved_span(*range, (position == index, start, end), replacement.len())
        })
        .collect();
    Ok(Correction { text, spans })
}

/// Where a segment's exclusive byte range lies after the edit of
/// `[start, end)`, as an inclusive span.
fn moved_span(
    (segment_start, segment_end): (usize, usize),
    (is_edited, start, end): (bool, usize, usize),
    replacement_bytes: usize,
) -> Option<mneme_core::SourceSpan> {
    let (new_start, new_end) = if is_edited {
        (start, start.checked_add(replacement_bytes)?)
    } else if segment_start >= end {
        let shift = |offset: usize| {
            offset
                .checked_sub(end)?
                .checked_add(start)?
                .checked_add(replacement_bytes)
        };
        (shift(segment_start)?, shift(segment_end)?)
    } else {
        (segment_start, segment_end)
    };
    let last = new_end.checked_sub(1)?;
    if last < new_start {
        return None;
    }
    mneme_core::SourceSpan::new(u64::try_from(new_start).ok()?, u64::try_from(last).ok()?).ok()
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

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(byte: u8) -> mneme_core::SourcePin {
        mneme_core::SourcePin::new(
            mneme_core::RecordId::from_bytes([byte; 16]),
            mneme_core::RevisionId::from_bytes([byte.wrapping_add(1); 16]),
        )
    }

    fn span(start: u64, end: u64) -> mneme_core::SourceSpan {
        mneme_core::SourceSpan::new(start, end).expect("span")
    }

    #[test]
    fn only_a_whole_canonical_target_names_a_medium() {
        let audio = target(Medium::Audio, pin(3));
        assert_eq!(
            parse_target(&audio),
            Some(Reference {
                medium: Medium::Audio,
                pin: pin(3)
            })
        );
        assert!(is_audio_target(&audio));
        assert!(!is_audio_target(&target(Medium::Image, pin(3))));
        assert_eq!(parse_target(&format!("{audio} memo")), None);
        assert_eq!(parse_target(&format!("see {audio}")), None);
        assert_eq!(
            parse_target(&audio.replace("mneme-audio:", "mneme-video:")),
            None
        );
    }

    #[test]
    fn references_are_found_in_source_order_once_each() {
        let audio = target(Medium::Audio, pin(2));
        let image = target(Medium::Image, pin(4));
        let source = format!(
            "audio::{audio}[Memo]\n![Page]({image})\n![Again]({audio})\nmneme-audio:{}/short\n",
            "a".repeat(32)
        );
        assert_eq!(
            references(&source),
            vec![
                Reference {
                    medium: Medium::Audio,
                    pin: pin(2)
                },
                Reference {
                    medium: Medium::Image,
                    pin: pin(4)
                },
            ]
        );
    }

    #[test]
    fn a_target_continued_by_another_hex_digit_is_not_a_reference() {
        let source = format!("![x]({}0)", target(Medium::Image, pin(6)));
        assert!(references(&source).is_empty());
    }

    #[test]
    fn a_correction_moves_later_segments_by_the_edit_length() {
        let content = "one two three";
        let spans = [span(0, 2), span(4, 6), span(8, 12)];
        let corrected = correct_segment(content, &spans, 1, "seventy").expect("correction");
        assert_eq!(corrected.text, "one seventy three");
        assert_eq!(
            corrected.spans,
            vec![Some(span(0, 2)), Some(span(4, 10)), Some(span(12, 16))]
        );
        let removed = correct_segment(content, &spans, 0, "").expect("removal");
        assert_eq!(removed.text, " two three");
        assert_eq!(
            removed.spans,
            vec![None, Some(span(1, 3)), Some(span(5, 9))]
        );
    }

    #[test]
    fn a_correction_refuses_spans_it_cannot_move_faithfully() {
        let content = "naïve text";
        assert_eq!(
            correct_segment(content, &[span(0, 2)], 0, "x"),
            Err(Refusal::SpanOutsideText),
            "byte 3 is inside ï"
        );
        assert_eq!(
            correct_segment(content, &[span(0, 3)], 1, "x"),
            Err(Refusal::NoSuchSegment)
        );
        assert_eq!(
            correct_segment(content, &[span(0, 5), span(4, 9)], 0, "x"),
            Err(Refusal::OverlappingSegments)
        );
    }
}
