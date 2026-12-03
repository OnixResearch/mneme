//! Pure arXiv HTML5 extraction: headings, paragraphs, entities, and TeX math.

struct TagPair<'a> {
    open: &'a str,
    close: &'a str,
}

struct ClassSelector<'a>(&'a str);

struct SectionScan {
    heading: String,
    level: u8,
    body_start: usize,
    next_pos: usize,
}

/// Parse arXiv HTML5 into the shared IR, preserving `<math alttext="...">` and
/// `<annotation encoding="application/x-tex">` as AsciiDoc/TeX math rather than
/// stripping `<math>`.
pub(super) fn parse_arxiv_to_ir(
    html: &str,
    source: super::identity::ArxivSource<'_>,
) -> crate::pagescmd::epub::IrDocument {
    let title = extract_title(html).unwrap_or_else(|| format!("arXiv:{}", source.id));
    let abstract_text = extract_abstract(html);
    let sections = extract_sections(html);
    debug_assert!(
        !sections.is_empty(),
        "every arXiv HTML document yields at least one section"
    );
    crate::pagescmd::epub::IrDocument {
        title,
        authors: Vec::new(),
        abstract_text,
        sections,
        source_url: Some(source.url.to_owned()),
    }
}

fn extract_title(html: &str) -> Option<String> {
    extract_tag_text(
        html,
        TagPair {
            open: "<h1",
            close: "</h1>",
        },
    )
    .or_else(|| {
        extract_tag_text(
            html,
            TagPair {
                open: "<title",
                close: "</title>",
            },
        )
    })
    .map(|text| collapse_ws(&text))
    .filter(|text| !text.is_empty())
}

fn extract_abstract(html: &str) -> Option<String> {
    let section = extract_class_section(html, ClassSelector("ltx_abstract"))?;
    let text = collapse_ws(&strip_tags_preserving_math(section));
    if text.is_empty() {
        return None;
    }
    Some(text)
}

fn extract_sections(html: &str) -> Vec<crate::pagescmd::epub::IrSection> {
    let mut sections = Vec::new();
    let mut pos = 0;
    while let Some(next) = extract_section_at(html, pos, &mut sections) {
        pos = next;
    }
    if sections.is_empty() {
        sections.push(fallback_section(html));
    }
    debug_assert!(!sections.is_empty());
    sections
}

fn extract_section_at(
    html: &str,
    from: usize,
    sections: &mut Vec<crate::pagescmd::epub::IrSection>,
) -> Option<usize> {
    let scan = scan_section(html, from)?;
    if !scan.heading.is_empty() {
        let blocks = extract_blocks(&html[scan.body_start..scan.next_pos]);
        super::identity::push_section(sections, scan.heading, scan.level, blocks);
    }
    Some(scan.next_pos)
}

fn scan_section(html: &str, from: usize) -> Option<SectionScan> {
    let tag = find_next_heading(html, from)?;
    let (content_start, heading_end) = tag.content_bounds(html)?;
    let heading = collapse_ws(&strip_tags_preserving_math(
        &html[content_start..heading_end],
    ));
    let body_start = heading_end.saturating_add(tag.close.len());
    Some(SectionScan {
        heading,
        level: tag.level,
        body_start,
        next_pos: section_end(html, body_start),
    })
}

struct HeadingTag {
    start: usize,
    level: u8,
    close: &'static str,
}

impl HeadingTag {
    fn content_bounds(&self, html: &str) -> Option<(usize, usize)> {
        let content_start = self
            .start
            .saturating_add(html[self.start..].find('>')?)
            .saturating_add(1);
        let close_rel = html[content_start..].find(self.close)?;
        Some((content_start, content_start.saturating_add(close_rel)))
    }
}

/// The first byte of the next heading, or the end of the document.
fn section_end(html: &str, body_start: usize) -> usize {
    find_next_heading(html, body_start)
        .map(|tag| tag.start)
        .unwrap_or(html.len())
}

fn fallback_section(html: &str) -> crate::pagescmd::epub::IrSection {
    crate::pagescmd::epub::IrSection {
        id: "document".to_owned(),
        heading: "Document".to_owned(),
        level: 2,
        blocks: extract_blocks(html),
    }
}

fn find_next_heading(html: &str, from: usize) -> Option<HeadingTag> {
    let slice = &html[from..];
    let h2 = slice.find("<h2").map(|index| HeadingTag {
        start: from.saturating_add(index),
        level: 2,
        close: "</h2>",
    });
    let h3 = slice.find("<h3").map(|index| HeadingTag {
        start: from.saturating_add(index),
        level: 3,
        close: "</h3>",
    });
    [h2, h3].into_iter().flatten().min_by_key(|tag| tag.start)
}

fn extract_tag_text(html: &str, tags: TagPair<'_>) -> Option<String> {
    let start = html.find(tags.open)?;
    let open_end = html[start..]
        .find('>')?
        .saturating_add(start)
        .saturating_add(1);
    let close = html[open_end..].find(tags.close)?.saturating_add(open_end);
    Some(strip_tags_preserving_math(&html[open_end..close]))
}

fn extract_class_section<'a>(html: &'a str, selector: ClassSelector<'_>) -> Option<&'a str> {
    let index = html.find(selector.0)?;
    let start = html[index..]
        .find('>')?
        .saturating_add(index)
        .saturating_add(1);
    let end = html[start..]
        .find("</div")
        .or_else(|| html[start..].find("</section"))
        .map(|offset| start.saturating_add(offset))
        .unwrap_or(html.len());
    Some(&html[start..end])
}

fn extract_blocks(html: &str) -> Vec<crate::pagescmd::epub::IrBlock> {
    let mut blocks = Vec::new();
    let mut pos = 0;
    while let Some((next_pos, text)) = next_paragraph(html, pos) {
        push_paragraph(&mut blocks, text);
        pos = next_pos;
    }
    blocks
}

fn next_paragraph(html: &str, from: usize) -> Option<(usize, String)> {
    let p_start = from.saturating_add(html[from..].find("<p")?);
    let content_start = p_start
        .saturating_add(html[p_start..].find('>')?)
        .saturating_add(1);
    let close_rel = html[content_start..]
        .find("</p>")
        .unwrap_or(html.len().saturating_sub(content_start));
    let text = collapse_ws(&strip_tags_preserving_math(
        &html[content_start..content_start.saturating_add(close_rel)],
    ));
    Some((content_start.saturating_add(close_rel), text))
}

fn push_paragraph(blocks: &mut Vec<crate::pagescmd::epub::IrBlock>, text: String) {
    if !text.is_empty() {
        blocks.push(crate::pagescmd::epub::IrBlock {
            kind: crate::pagescmd::epub::IrBlockKind::Paragraph,
            text,
        });
    }
}

fn strip_tags_preserving_math(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut pos = 0;
    while pos < html.len() {
        match append_markup_segment(html, pos, &mut out) {
            Some(next) => pos = next,
            None => break,
        }
    }
    out
}

fn append_markup_segment(html: &str, pos: usize, out: &mut String) -> Option<usize> {
    let Some(lt_rel) = html[pos..].find('<') else {
        out.push_str(&decode_entities(&html[pos..]));
        return None;
    };
    out.push_str(&decode_entities(&html[pos..pos.saturating_add(lt_rel)]));
    let tag_start = pos.saturating_add(lt_rel);
    if let Some(math_end) = math_fragment_end(html, tag_start) {
        push_math(&html[tag_start..math_end], out);
        return Some(math_end);
    }
    let gt_rel = html[tag_start..].find('>')?;
    Some(tag_start.saturating_add(gt_rel).saturating_add(1))
}

fn math_fragment_end(html: &str, tag_start: usize) -> Option<usize> {
    if !html[tag_start..].starts_with("<math") {
        return None;
    }
    let close_rel = html[tag_start..].find("</math>")?;
    Some(
        tag_start
            .saturating_add(close_rel)
            .saturating_add("</math>".len()),
    )
}

fn push_math(fragment: &str, out: &mut String) {
    if let Some(tex) = extract_math_tex(fragment) {
        out.push_str("stem:[");
        out.push_str(&tex);
        out.push(']');
    }
}

fn extract_math_tex(math_fragment: &str) -> Option<String> {
    extract_alttext_tex(math_fragment).or_else(|| extract_annotation_tex(math_fragment))
}

fn extract_alttext_tex(math_fragment: &str) -> Option<String> {
    let open_tag = &math_fragment[..math_fragment.find('>')?];
    let needle = "alttext=\"";
    let start = open_tag.find(needle)?.saturating_add(needle.len());
    let end = open_tag[start..].find('"')?;
    let trimmed = decode_entities(open_tag[start..start.saturating_add(end)].trim());
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed)
}

fn extract_annotation_tex(math_fragment: &str) -> Option<String> {
    let annotation = math_fragment.find("application/x-tex")?;
    let gt = math_fragment[annotation..].find('>')?;
    let content_start = annotation.saturating_add(gt).saturating_add(1);
    let end = math_fragment[content_start..].find("</annotation>")?;
    let tex =
        decode_entities(math_fragment[content_start..content_start.saturating_add(end)].trim());
    if tex.is_empty() {
        return None;
    }
    Some(tex)
}

pub(super) fn extract_arxiv_id(input: &str) -> Option<String> {
    for marker in [
        "arxiv.org/html/",
        "arxiv.org/abs/",
        "arxiv.org/pdf/",
        "arXiv:",
    ] {
        if let Some(pos) = input.find(marker)
            && let Some(id) = arxiv_id_from(input, pos.saturating_add(marker.len()))
        {
            return Some(id);
        }
    }
    None
}

fn arxiv_id_from(input: &str, start: usize) -> Option<String> {
    let rest = &input[start..];
    let id: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-' || *c == '/')
        .collect();
    let id = id.trim_end_matches(".pdf");
    if id.is_empty() {
        None
    } else {
        Some(id.to_owned())
    }
}

fn decode_entities(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
}

fn collapse_ws(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}
