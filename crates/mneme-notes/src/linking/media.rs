//! Media a note references, and corrections of recognized media text.
//!
//! A note references a retained medium through a pinned target,
//! `mneme-image:<source>/<revision>`, `mneme-pages:<source>/<revision>` or
//! `mneme-audio:<source>/<revision>`, in an image or audio macro or a Markdown
//! embed. Recognized text of that medium is shown and searched with the note.
//!
//! A correction replaces the text of one aligned segment. Every other segment
//! keeps its text, so its span moves by the length the edit added or removed;
//! the corrected segment spans its replacement, or loses its alignment when
//! the replacement is empty.

/// Most media one note references.
pub const MAX_MEDIA_REFERENCES: usize = 64;
/// Hexadecimal characters of a record or revision identity.
const IDENTITY_HEX_CHARS: usize = 32;
/// Characters that may come right before a target: a link's or macro's
/// opening, a quote or whitespace.
const BEFORE_TARGET: &[char] = &['(', ':', '<', '[', '"', '\'', ' ', '\t', '\n', '\r'];
/// Characters that may come right after a target: a link's or macro's
/// closing, a quote or whitespace.
const AFTER_TARGET: &[char] = &[')', '[', ']', '>', '"', '\'', ' ', '\t', '\n', '\r'];

/// The kind of medium a reference names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medium {
    Image,
    Pages,
    Audio,
    Ink,
}

impl Medium {
    /// The target prefix naming this kind of medium.
    pub const fn prefix(self) -> &'static str {
        match self {
            Medium::Image => "mneme-image:",
            Medium::Pages => "mneme-pages:",
            Medium::Audio => "mneme-audio:",
            Medium::Ink => "mneme-ink:",
        }
    }
}

/// One medium a note references: a capture record at a pinned revision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reference {
    pub medium: Medium,
    pub source: mneme_core::RecordId,
    pub revision: mneme_core::RevisionId,
}

impl Reference {
    /// Whether this reference names the capture revision `pin`.
    pub fn names(&self, pin: mneme_core::SourcePin) -> bool {
        self.source == pin.source() && self.revision == pin.revision()
    }
}

/// The pinned target of a medium.
pub fn target(medium: Medium, pin: mneme_core::SourcePin) -> String {
    target_of(medium, pin.source(), pin.revision())
}

fn target_of(
    medium: Medium,
    source: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
) -> String {
    format!(
        "{}{}/{}",
        medium.prefix(),
        source.to_hex(),
        revision.to_hex()
    )
}

/// The medium a whole embed target names, when the target is exactly a
/// pinned media target.
pub fn parse_target(text: &str) -> Option<Reference> {
    [Medium::Image, Medium::Pages, Medium::Audio, Medium::Ink]
        .into_iter()
        .find_map(|medium| {
            let (source, revision) = parse_pin(text.strip_prefix(medium.prefix())?)?;
            (target_of(medium, source, revision) == text).then_some(Reference {
                medium,
                source,
                revision,
            })
        })
}

/// Whether an embed target is exactly a pinned audio target.
pub fn is_audio_target(text: &str) -> bool {
    parse_target(text).is_some_and(|reference| reference.medium == Medium::Audio)
}

/// Whether an embed target is exactly a pinned multi-page original target.
pub fn is_pages_target(text: &str) -> bool {
    parse_target(text).is_some_and(|reference| reference.medium == Medium::Pages)
}

/// The media a note's source references, in source order, each at most once
/// and at most [`MAX_MEDIA_REFERENCES`] of them.
pub fn references(source: &str) -> Vec<Reference> {
    let mut found: Vec<(usize, Reference)> =
        [Medium::Image, Medium::Pages, Medium::Audio, Medium::Ink]
            .into_iter()
            .flat_map(|medium| {
                source
                    .match_indices(medium.prefix())
                    .filter_map(move |(at, prefix)| {
                        let is_bounded = source
                            .get(..at)?
                            .chars()
                            .next_back()
                            .is_none_or(|before| BEFORE_TARGET.contains(&before));
                        if !is_bounded {
                            return None;
                        }
                        let rest = source.get(at.saturating_add(prefix.len())..)?;
                        parse_pin(rest).map(|(source, revision)| {
                            (
                                at,
                                Reference {
                                    medium,
                                    source,
                                    revision,
                                },
                            )
                        })
                    })
            })
            .collect();
    found.sort_by_key(|(at, _)| *at);
    let mut references: Vec<Reference> = Vec::with_capacity(found.len().min(MAX_MEDIA_REFERENCES));
    for (_, reference) in found {
        if references.len() == MAX_MEDIA_REFERENCES {
            break;
        }
        let is_known = references
            .iter()
            .any(|known| known.source == reference.source && known.revision == reference.revision);
        if !is_known {
            references.push(reference);
        }
    }
    references
}

/// `<source-hex>/<revision-hex>` at the start of `text`, followed by the end
/// of the text or a character that closes a target.
fn parse_pin(text: &str) -> Option<(mneme_core::RecordId, mneme_core::RevisionId)> {
    let source = text.get(..IDENTITY_HEX_CHARS)?;
    let rest = text.get(IDENTITY_HEX_CHARS..)?.strip_prefix('/')?;
    let revision = rest.get(..IDENTITY_HEX_CHARS)?;
    let is_terminated = rest
        .get(IDENTITY_HEX_CHARS..)?
        .chars()
        .next()
        .is_none_or(|next| AFTER_TARGET.contains(&next));
    if !is_terminated {
        return None;
    }
    Some((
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
    pub spans: Vec<Option<Span>>,
}

/// An inclusive byte span of a corrected text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: u64,
    pub end: u64,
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
#[allow(unknown_lints, usize_in_public_api)] // the segment's position in `spans`, as `enumerate` gives it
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
) -> Option<Span> {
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
    Some(Span {
        start: u64::try_from(new_start).ok()?,
        end: u64::try_from(last).ok()?,
    })
}

/// The exclusive byte range of an inclusive span, when it lies on character
/// boundaries within the text.
pub(crate) fn byte_range(content: &str, span: mneme_core::SourceSpan) -> Option<(usize, usize)> {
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

    fn moved(start: u64, end: u64) -> Option<Span> {
        Some(Span { start, end })
    }

    fn reference(medium: Medium, byte: u8) -> Reference {
        Reference {
            medium,
            source: pin(byte).source(),
            revision: pin(byte).revision(),
        }
    }

    #[test]
    fn only_a_whole_canonical_target_names_a_medium() {
        let audio = target(Medium::Audio, pin(3));
        let pages = target(Medium::Pages, pin(4));
        assert_eq!(parse_target(&audio), Some(reference(Medium::Audio, 3)));
        assert_eq!(parse_target(&pages), Some(reference(Medium::Pages, 4)));
        assert!(reference(Medium::Audio, 3).names(pin(3)));
        assert!(!reference(Medium::Audio, 3).names(pin(4)));
        assert!(is_audio_target(&audio));
        assert!(is_pages_target(&pages));
        assert!(!is_pages_target(&target(Medium::Image, pin(3))));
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
        let pages = target(Medium::Pages, pin(5));
        let source = format!(
            "audio::{audio}[Memo]\n![Page]({image})\n![Scan]({pages})\n![Again]({audio})\nmneme-audio:{}/short\n",
            "a".repeat(32),
        );
        assert_eq!(
            references(&source),
            vec![
                reference(Medium::Audio, 2),
                reference(Medium::Image, 4),
                reference(Medium::Pages, 5),
            ]
        );
    }

    #[test]
    fn a_target_continued_by_another_hex_digit_is_not_a_reference() {
        let source = format!("![x]({}0)", target(Medium::Image, pin(6)));
        assert!(references(&source).is_empty());
    }

    #[test]
    fn a_reference_is_bounded_by_link_or_macro_syntax() {
        let audio = target(Medium::Audio, pin(7));
        for unbounded in [
            format!("![Memo]({audio}zz)"),
            format!("see x{audio} here"),
            format!("https://example.org/{audio}"),
        ] {
            assert!(references(&unbounded).is_empty(), "{unbounded}");
        }
        for bounded in [
            format!("![Memo]({audio})"),
            format!("![Memo]({audio} \"title\")"),
            format!("audio::{audio}[Memo]"),
            format!("<{audio}>"),
            audio.clone(),
        ] {
            assert_eq!(references(&bounded).len(), 1, "{bounded}");
        }
    }

    #[test]
    fn one_capture_counts_once_whatever_it_is_embedded_as() {
        let source = format!(
            "![Memo]({})\n![Again]({})",
            target(Medium::Audio, pin(8)),
            target(Medium::Image, pin(8))
        );
        assert_eq!(references(&source), vec![reference(Medium::Audio, 8)]);
    }

    #[test]
    fn a_correction_moves_later_segments_by_the_edit_length() {
        let content = "one two three";
        let spans = [span(0, 2), span(4, 6), span(8, 12)];
        let corrected = correct_segment(content, &spans, 1, "seventy").expect("correction");
        assert_eq!(corrected.text, "one seventy three");
        assert_eq!(
            corrected.spans,
            vec![moved(0, 2), moved(4, 10), moved(12, 16)]
        );
        let removed = correct_segment(content, &spans, 0, "").expect("removal");
        assert_eq!(removed.text, " two three");
        assert_eq!(removed.spans, vec![None, moved(1, 3), moved(5, 9)]);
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
