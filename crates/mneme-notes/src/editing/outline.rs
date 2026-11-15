//! The headings of a note, for its outline and for heading links.
//!
//! Markdown headings are ATX headings outside front matter and fenced code;
//! AsciiDoc headings are `=` titles outside listing, literal and comment
//! blocks. A heading's text is trimmed and, in Markdown, loses closing `#`s.

/// Headings one outline lists at most.
pub const HEADING_LIMIT: usize = 1_000;

/// One heading of a note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    /// One for a title, up to six.
    pub level: u8,
    pub text: String,
    /// The zero-based source line of the heading.
    pub line: usize,
}

/// The headings of a source in `format`, in source order.
pub fn headings(source: &str, format: crate::Format) -> Vec<Heading> {
    let mut found = Vec::with_capacity(source.matches('\n').count().min(HEADING_LIMIT));
    let mut state = crate::editing::highlight::LineState::start(format);
    for (line, text) in source.lines().enumerate() {
        let (spans, next) = crate::editing::highlight::scan(state, text);
        state = next;
        let is_heading = spans.first().is_some_and(|span| {
            span.start == 0
                && span.end == text.len()
                && matches!(
                    span.category,
                    crate::editing::highlight::Category::Title
                        | crate::editing::highlight::Category::Heading
                )
        });
        if !is_heading {
            continue;
        }
        if let Some(heading) = heading_of(text, line, format) {
            found.push(heading);
            if found.len() >= HEADING_LIMIT {
                break;
            }
        }
    }
    found
}

/// The heading a highlighted heading line holds.
fn heading_of(text: &str, line: usize, format: crate::Format) -> Option<Heading> {
    let marker = match format {
        crate::Format::Markdown => '#',
        crate::Format::AsciiDoc => '=',
    };
    let trimmed = text.trim_start();
    let count = trimmed
        .chars()
        .take_while(|character| *character == marker)
        .count();
    let rest = trimmed[count..].trim();
    let rest = match format {
        crate::Format::Markdown => rest.trim_end_matches('#').trim_end(),
        crate::Format::AsciiDoc => rest,
    };
    let level = u8::try_from(count)
        .ok()
        .filter(|level| (1..=6).contains(level))?;
    (!rest.is_empty()).then(|| Heading {
        level,
        text: rest.to_owned(),
        line,
    })
}

/// The first heading whose text matches `wanted` after
/// [`normalize`](crate::linking::normalize), as a `[[note#heading]]` link
/// names it.
pub fn find(source: &str, format: crate::Format, wanted: &str) -> Option<Heading> {
    let wanted = crate::linking::normalize(wanted);
    headings(source, format)
        .into_iter()
        .find(|heading| crate::linking::normalize(&heading.text) == wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(found: &[Heading]) -> Vec<(u8, &str, usize)> {
        found
            .iter()
            .map(|heading| (heading.level, heading.text.as_str(), heading.line))
            .collect()
    }

    #[test]
    fn markdown_headings_skip_front_matter_and_code() {
        let source = "---\ntitle: T\n---\n# Plan\ntext\n## Beds ##\n```\n# not a heading\n```\n#tag\n### Late\n";
        assert_eq!(
            named(&headings(source, crate::Format::Markdown)),
            vec![(1, "Plan", 3), (2, "Beds", 5), (3, "Late", 10)]
        );
        let line = |wanted: &str| {
            find(source, crate::Format::Markdown, wanted).map(|heading| heading.line)
        };
        assert_eq!(line("  beds "), Some(5));
        assert_eq!(line("Missing"), None);
    }

    #[test]
    fn asciidoc_headings_skip_listing_blocks() {
        let source = "= Title\n\n== Section\n----\n== not a heading\n----\n=== Sub\n====\n";
        assert_eq!(
            named(&headings(source, crate::Format::AsciiDoc)),
            vec![(1, "Title", 0), (2, "Section", 2), (3, "Sub", 6)]
        );
    }
}
