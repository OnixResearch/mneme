//! Pure PDF-text extraction: paragraph scanning, metadata, and structural page counts.

/// Decode captured text once, refusing a scan that produced no extractable text.
pub(super) fn decode_text(bytes: &[u8]) -> Result<std::borrow::Cow<'_, str>, crate::CliError> {
    let text = String::from_utf8_lossy(bytes);
    if text.trim().is_empty() {
        return Err(crate::CliError::Message(
            "pdftotext extracted no text (empty or scanned PDF); use --backend ocria-nano, --backend unlimited-ocr, or 'mneme pages recognize'"
                .to_owned(),
        ));
    }
    Ok(text)
}

pub(super) fn parse_text_to_ir(
    raw_text: &str,
    title_override: Option<&str>,
    meta_title: Option<&str>,
    authors: Vec<String>,
    source_url: Option<&str>,
) -> crate::pagescmd::epub::IrDocument {
    let normalized = normalize_hyphenation_and_whitespace(raw_text);
    let title = choose_title(&normalized, title_override, meta_title);
    let sections = sections_from_text(&normalized);
    debug_assert!(
        !sections.is_empty(),
        "every PDF yields at least one section"
    );
    crate::pagescmd::epub::IrDocument {
        title,
        authors,
        abstract_text: None,
        sections,
        source_url: source_url.map(str::to_owned),
    }
}

/// Prefer an explicit override, then PDF `/Title` metadata, then the first body line.
fn choose_title(
    normalized: &str,
    title_override: Option<&str>,
    meta_title: Option<&str>,
) -> String {
    let first_line = normalized
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("Untitled PDF");
    title_override
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| meta_title.map(str::trim).filter(|value| !value.is_empty()))
        .unwrap_or(first_line)
        .to_owned()
}

fn sections_from_text(normalized: &str) -> Vec<crate::pagescmd::epub::IrSection> {
    let mut builder = SectionBuilder::new();
    for line in normalized.lines() {
        builder.consume(line);
    }
    builder.finish()
}

struct SectionBuilder {
    sections: Vec<crate::pagescmd::epub::IrSection>,
    heading: String,
    blocks: Vec<crate::pagescmd::epub::IrBlock>,
    paragraph: String,
}

impl SectionBuilder {
    fn new() -> Self {
        Self {
            sections: Vec::new(),
            heading: "Document".to_owned(),
            blocks: Vec::new(),
            paragraph: String::new(),
        }
    }

    fn consume(&mut self, line: &str) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush_paragraph(&mut self.paragraph, &mut self.blocks);
            return;
        }
        if is_heading_candidate(trimmed) {
            self.start_section(trimmed);
        } else {
            if !self.paragraph.is_empty() {
                self.paragraph.push(' ');
            }
            self.paragraph.push_str(trimmed);
        }
    }

    fn start_section(&mut self, heading: &str) {
        flush_paragraph(&mut self.paragraph, &mut self.blocks);
        if !self.blocks.is_empty() {
            super::identity::push_section(
                &mut self.sections,
                std::mem::take(&mut self.heading),
                2,
                std::mem::take(&mut self.blocks),
            );
        }
        self.heading.clear();
        self.heading.push_str(heading);
    }

    fn finish(mut self) -> Vec<crate::pagescmd::epub::IrSection> {
        flush_paragraph(&mut self.paragraph, &mut self.blocks);
        if !self.blocks.is_empty() || self.sections.is_empty() {
            super::identity::push_section(&mut self.sections, self.heading, 2, self.blocks);
        }
        debug_assert!(!self.sections.is_empty());
        self.sections
    }
}

fn flush_paragraph(buf: &mut String, blocks: &mut Vec<crate::pagescmd::epub::IrBlock>) {
    let trimmed = buf.trim();
    if !trimmed.is_empty() {
        blocks.push(crate::pagescmd::epub::IrBlock {
            kind: crate::pagescmd::epub::IrBlockKind::Paragraph,
            text: trimmed.to_owned(),
        });
    }
    buf.clear();
}

fn is_heading_candidate(line: &str) -> bool {
    if line.len() > 90 || line.ends_with('.') || line.ends_with(',') {
        return false;
    }
    let lower = line.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "abstract" | "introduction" | "conclusion" | "conclusions" | "references" | "appendix"
    ) {
        return true;
    }
    // Numbered section heading like "1. Introduction" or "2 Methods"
    is_numbered_heading(line)
}

fn is_numbered_heading(line: &str) -> bool {
    let Some((prefix, rest)) = line.split_once(' ') else {
        return false;
    };
    !rest.is_empty()
        && prefix
            .trim_end_matches('.')
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
}

fn normalize_hyphenation_and_whitespace(input: &str) -> String {
    let cleaned = input.replace('\r', "");
    let lines: Vec<&str> = cleaned.split('\n').collect();
    let mut out = String::with_capacity(cleaned.len());
    let mut index = 0;
    while index < lines.len() {
        index = append_line(&lines, index, &mut out);
    }
    debug_assert_eq!(index, lines.len());
    out
}

fn append_line(lines: &[&str], index: usize, out: &mut String) -> usize {
    let line = lines[index].trim_end();
    if let Some((stem, next)) = hyphenated_pair(lines, line, index) {
        out.push_str(stem);
        out.push_str(next);
        out.push('\n');
        return index.saturating_add(2);
    }
    out.push_str(line);
    out.push('\n');
    index.saturating_add(1)
}

fn hyphenated_pair<'a>(
    lines: &[&'a str],
    line: &'a str,
    index: usize,
) -> Option<(&'a str, &'a str)> {
    let stem = line.strip_suffix('-')?;
    if !is_hyphenated_continuation(stem, lines, index) {
        return None;
    }
    let next = lines[index.saturating_add(1)].trim_start();
    next.chars()
        .next()
        .is_some_and(char::is_lowercase)
        .then_some((stem, next))
}

fn is_hyphenated_continuation(stem: &str, lines: &[&str], index: usize) -> bool {
    !stem.is_empty()
        && stem.chars().last().is_some_and(char::is_alphabetic)
        && index.saturating_add(1) < lines.len()
}

pub(super) fn parse_page_count(info: &str) -> Result<Option<u32>, String> {
    let mut count = None;
    for line in info.lines() {
        if let Some(encryption) = line.strip_prefix("Encrypted:")
            && !encryption.trim_start().starts_with("no")
        {
            return Err("encrypted PDFs are not admitted".to_owned());
        }
        if let Some(pages) = line.strip_prefix("Pages:")
            && let Ok(parsed) = pages.trim().parse::<u32>()
            && parsed >= 1
        {
            count = Some(parsed);
        }
    }
    Ok(count)
}

pub(super) fn parse_metadata(info: &str) -> (Option<String>, Vec<String>) {
    let title = info
        .lines()
        .filter_map(|line| line.strip_prefix("Title:"))
        .map(str::trim)
        .rfind(|value| !value.is_empty())
        .map(str::to_owned);
    let authors = info
        .lines()
        .filter_map(|line| line.strip_prefix("Author:"))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect();
    (title, authors)
}

pub(super) fn estimate_page_count(pdf_bytes: &[u8]) -> u32 {
    let text = String::from_utf8_lossy(pdf_bytes);
    count_page_objects(text.as_ref()).max(1)
}

fn count_page_objects(text: &str) -> u32 {
    let mut page_objects = 0_u32;
    let mut rest = text;
    while let Some(pos) = rest.find("/Type") {
        let after_type = rest[pos.saturating_add("/Type".len())..].trim_start();
        if let Some(after_page) = after_type.strip_prefix("/Page") {
            let is_pages_node = after_page
                .as_bytes()
                .first()
                .is_some_and(|b| b.is_ascii_alphanumeric());
            if !is_pages_node {
                page_objects = page_objects.saturating_add(1);
            }
        }
        rest = &rest[pos.saturating_add("/Type".len())..];
    }
    page_objects
}
