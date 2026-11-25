//! Minimal deterministic PDF 1.4 writer over the bounded preview blocks.

const PAGE_WIDTH: usize = 612;
const PAGE_HEIGHT: usize = 792;
const MARGIN: usize = 48;
const PAGE_LINES: usize = 46;
const MAX_TEXT_LINES: usize = 50_000;
const MAX_PDF_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy)]
enum Font {
    Regular,
    Bold,
    Courier,
}

#[derive(Clone, Copy)]
struct LineStyle {
    font: Font,
    size: u8,
    indent: usize,
    capacity: usize,
}

impl LineStyle {
    fn new(font: Font, size: u8, indent: usize) -> Self {
        Self {
            font,
            size,
            indent,
            capacity: line_capacity(font, size, indent),
        }
    }
}

#[derive(Clone, Copy)]
struct ObjectLayout {
    page_count: usize,
    font_regular: usize,
    font_bold: usize,
    font_courier: usize,
    content_start: usize,
}

struct TextLine {
    text: String,
    font: Font,
    size: u8,
    indent: usize,
}

enum Object {
    Plain(Vec<u8>),
    Stream(Vec<u8>),
}

/// Render the supported note blocks as a portable PDF 1.4 file.
pub(super) fn render(
    title: &str,
    format: mneme_notes::Format,
    source: &str,
) -> Result<super::PdfDocument, String> {
    let mut lines = Vec::with_capacity(source.lines().count().min(MAX_TEXT_LINES));
    let mut omitted = Omitted {
        images: 0,
        audio: 0,
        pages: 0,
        ink: 0,
        views: 0,
    };
    append_wrapped(&mut lines, title, LineStyle::new(Font::Bold, 20, 0))?;
    blank(&mut lines)?;
    for block in crate::preview::parse_in(format, source) {
        append_block(&mut lines, &block, &mut omitted)?;
    }
    let page_count = lines.len().saturating_add(PAGE_LINES - 1) / PAGE_LINES;
    let first_font = page_count.saturating_add(3);
    let font_regular = first_font;
    let font_bold = first_font.saturating_add(1);
    let font_courier = first_font.saturating_add(2);
    let content_start = font_courier.saturating_add(1);
    let layout = ObjectLayout {
        page_count,
        font_regular,
        font_bold,
        font_courier,
        content_start,
    };
    let mut objects = build_objects(layout)?;
    let mut replacements = std::collections::BTreeMap::new();
    fill_streams(&mut objects, &lines, &layout, &mut replacements)?;
    let bytes = serialize_document(&objects)?;
    Ok(super::PdfDocument {
        bytes,
        replacements: replacements.into_iter().collect(),
        omitted_images: omitted.images,
        omitted_audio: omitted.audio,
        omitted_pages: omitted.pages,
        omitted_ink: omitted.ink,
        omitted_views: omitted.views,
    })
}

/// Embedded content a PDF cannot carry, counted by kind.
struct Omitted {
    images: usize,
    audio: usize,
    pages: usize,
    ink: usize,
    views: usize,
}

fn append_block(
    lines: &mut Vec<TextLine>,
    block: &crate::preview::Block,
    omitted: &mut Omitted,
) -> Result<(), String> {
    match block {
        crate::preview::Block::Heading { level, text } => append_heading(lines, *level, text),
        crate::preview::Block::Paragraph(spans) => append_paragraph(lines, spans),
        crate::preview::Block::List { kind, items } => append_list(lines, *kind, items),
        crate::preview::Block::Code { lines: code, .. } => append_code(lines, code),
        crate::preview::Block::Math { source, .. }
        | crate::preview::Block::Diagram { source, .. } => append_source(lines, source),
        crate::preview::Block::Footnotes { entries } => append_footnotes(lines, entries),
        crate::preview::Block::Fallback { source, reason } => {
            append_source(lines, source)?;
            append_text_block(lines, reason, LineStyle::new(Font::Regular, 10, 0))
        }
        crate::preview::Block::Quote(quote) => append_quote(lines, quote),
        crate::preview::Block::Admonition { kind, spans } => {
            append_admonition(lines, kind.label(), spans)
        }
        crate::preview::Block::Image {
            target, caption, ..
        } => {
            if crate::model::media::ink::parse_target(target).is_ok() {
                omitted.ink = omitted.ink.saturating_add(1);
                append_text_block(
                    lines,
                    &format!("[Editable ink not exported: {caption}. Exact original: {target}]"),
                    LineStyle::new(Font::Regular, 10, 0),
                )
            } else if mneme_notes::linking::media::is_audio_target(target) {
                append_audio(lines, caption, &mut omitted.audio)
            } else if mneme_notes::linking::media::is_pages_target(target) {
                omitted.pages = omitted.pages.saturating_add(1);
                append_text_block(
                    lines,
                    &format!(
                        "[Retained pages omitted: export the exact original from Media. {caption}]"
                    ),
                    LineStyle::new(Font::Regular, 10, 0),
                )
            } else {
                append_image(lines, caption, &mut omitted.images)
            }
        }
        crate::preview::Block::Rule => append_text_block(
            lines,
            "--------------------------------",
            LineStyle::new(Font::Regular, 10, 0),
        ),
        crate::preview::Block::Embed { target } => append_text_block(
            lines,
            &format!("[[{target}]]"),
            LineStyle::new(Font::Regular, 11, 0),
        ),
        crate::preview::Block::View { .. } | crate::preview::Block::Query { .. } => {
            append_view(lines, &mut omitted.views)
        }
        crate::preview::Block::Table { header, rows, .. } => {
            append_table(lines, header.as_deref(), rows)
        }
    }
}

fn append_heading(lines: &mut Vec<TextLine>, level: u8, text: &str) -> Result<(), String> {
    let size = match level {
        1 => 18,
        2 => 16,
        3 => 14,
        _ => 12,
    };
    append_text_block(lines, text, LineStyle::new(Font::Bold, size, 0))
}

fn append_paragraph(
    lines: &mut Vec<TextLine>,
    spans: &[crate::preview::Span],
) -> Result<(), String> {
    append_text_block(
        lines,
        &plain_spans(spans),
        LineStyle::new(Font::Regular, 11, 0),
    )
}

fn append_code(lines: &mut Vec<TextLine>, code: &[String]) -> Result<(), String> {
    let style = LineStyle::new(Font::Courier, 10, 8);
    for line in code {
        append_preformatted(lines, line, style)?;
    }
    blank(lines)
}

/// Math and diagrams are written as their source: the PDF writer draws text
/// only.
fn append_source(lines: &mut Vec<TextLine>, source: &str) -> Result<(), String> {
    let style = LineStyle::new(Font::Courier, 10, 8);
    for line in source.lines() {
        append_preformatted(lines, line, style)?;
    }
    blank(lines)
}

fn append_footnotes(
    lines: &mut Vec<TextLine>,
    entries: &[crate::preview::FootnoteEntry],
) -> Result<(), String> {
    let style = LineStyle::new(Font::Regular, 10, 0);
    for entry in entries {
        append_wrapped(lines, &format!("{}. {}", entry.number, entry.text), style)?;
    }
    blank(lines)
}

fn append_quote(
    lines: &mut Vec<TextLine>,
    quote: &[Vec<crate::preview::Span>],
) -> Result<(), String> {
    let style = LineStyle::new(Font::Regular, 11, 16);
    for spans in quote {
        append_wrapped(lines, &plain_spans(spans), style)?;
    }
    blank(lines)
}

fn append_admonition(
    lines: &mut Vec<TextLine>,
    label: &str,
    spans: &[crate::preview::Span],
) -> Result<(), String> {
    let text = format!("{label}: {}", plain_spans(spans));
    append_text_block(lines, &text, LineStyle::new(Font::Bold, 11, 8))
}

fn append_image(
    lines: &mut Vec<TextLine>,
    caption: &str,
    omitted_images: &mut usize,
) -> Result<(), String> {
    *omitted_images = omitted_images.saturating_add(1);
    let notice = format!("[Image omitted: PDF writer does not embed raster images. {caption}]");
    append_text_block(lines, &notice, LineStyle::new(Font::Regular, 10, 0))
}

fn append_audio(
    lines: &mut Vec<TextLine>,
    caption: &str,
    omitted_audio: &mut usize,
) -> Result<(), String> {
    *omitted_audio = omitted_audio.saturating_add(1);
    let notice = format!("[Audio omitted: a PDF does not carry audio. {caption}]");
    append_text_block(lines, &notice, LineStyle::new(Font::Regular, 10, 0))
}

fn append_view(lines: &mut Vec<TextLine>, omitted_views: &mut usize) -> Result<(), String> {
    *omitted_views = omitted_views.saturating_add(1);
    append_text_block(
        lines,
        "[Vault view omitted: dynamic vault views are not expanded by the PDF writer.]",
        LineStyle::new(Font::Regular, 10, 0),
    )
}

fn append_text_block(
    lines: &mut Vec<TextLine>,
    text: &str,
    style: LineStyle,
) -> Result<(), String> {
    append_wrapped(lines, text, style)?;
    blank(lines)
}

fn append_list(
    lines: &mut Vec<TextLine>,
    kind: crate::preview::ListKind,
    items: &[crate::preview::ListItem],
) -> Result<(), String> {
    for (position, item) in items.iter().enumerate() {
        let marker = match kind {
            crate::preview::ListKind::Bullets => "-".to_owned(),
            crate::preview::ListKind::Ordered => format!("{}.", position.saturating_add(1)),
        };
        let text = format!("{marker} {}", plain_spans(&item.spans));
        append_wrapped(
            lines,
            &text,
            LineStyle::new(Font::Regular, 11, item.depth.saturating_mul(12)),
        )?;
    }
    blank(lines)
}

fn append_table(
    lines: &mut Vec<TextLine>,
    header: Option<&[Vec<crate::preview::Span>]>,
    rows: &[Vec<Vec<crate::preview::Span>>],
) -> Result<(), String> {
    if let Some(header) = header {
        append_wrapped(lines, &table_row(header), LineStyle::new(Font::Bold, 10, 0))?;
    }
    for row in rows {
        append_wrapped(lines, &table_row(row), LineStyle::new(Font::Regular, 10, 0))?;
    }
    blank(lines)
}

fn table_row(cells: &[Vec<crate::preview::Span>]) -> String {
    cells
        .iter()
        .map(|cell| plain_spans(cell))
        .collect::<Vec<_>>()
        .join(" | ")
}

fn plain_spans(spans: &[crate::preview::Span]) -> String {
    let mut text = String::new();
    for span in spans {
        match span {
            crate::preview::Span::Text(value)
            | crate::preview::Span::Strong(value)
            | crate::preview::Span::Emphasis(value)
            | crate::preview::Span::Code(value) => text.push_str(value),
            crate::preview::Span::Math { source, .. } => text.push_str(source),
            crate::preview::Span::FootnoteReference { number, source, .. } => match number {
                Some(number) => text.push_str(&format!("[{number}]")),
                None => text.push_str(source),
            },
            crate::preview::Span::Link { label, .. } => text.push_str(label),
            crate::preview::Span::LineBreak => text.push('\n'),
        }
    }
    text
}

fn append_wrapped(lines: &mut Vec<TextLine>, text: &str, style: LineStyle) -> Result<(), String> {
    let capacity = style.capacity;
    for paragraph in text.split('\n') {
        let mut line = String::new();
        let mut line_chars = 0usize;
        for word in paragraph.split_whitespace() {
            let word_chars = word.chars().count();
            if line.is_empty() {
                line_chars = append_long_word(lines, &mut line, word, style)?;
            } else if line_chars.saturating_add(word_chars).saturating_add(1) <= capacity {
                line.push(' ');
                line.push_str(word);
                line_chars = line_chars.saturating_add(word_chars).saturating_add(1);
            } else {
                push_line(lines, std::mem::take(&mut line), style)?;
                line_chars = append_long_word(lines, &mut line, word, style)?;
            }
        }
        push_line(lines, line, style)?;
    }
    Ok(())
}

fn append_long_word(
    lines: &mut Vec<TextLine>,
    current: &mut String,
    word: &str,
    style: LineStyle,
) -> Result<usize, String> {
    let mut current_chars = 0usize;
    for character in word.chars() {
        if current_chars >= style.capacity {
            push_line(lines, std::mem::take(current), style)?;
            current_chars = 0;
        }
        current.push(character);
        current_chars = current_chars.saturating_add(1);
    }
    Ok(current_chars)
}

fn append_preformatted(
    lines: &mut Vec<TextLine>,
    text: &str,
    style: LineStyle,
) -> Result<(), String> {
    let mut line = String::new();
    let mut line_chars = 0usize;
    for character in text.chars() {
        if line_chars >= style.capacity {
            push_line(lines, std::mem::take(&mut line), style)?;
            line_chars = 0;
        }
        line.push(character);
        line_chars = line_chars.saturating_add(1);
    }
    push_line(lines, line, style)
}

fn line_capacity(font: Font, size: u8, indent: usize) -> usize {
    let cells = match font {
        Font::Courier => 77usize,
        Font::Regular | Font::Bold => 92usize,
    };
    cells
        .saturating_mul(11)
        .checked_div(usize::from(size).max(1))
        .unwrap_or(1)
        .saturating_sub(indent / 6)
        .max(1)
}

fn push_line(lines: &mut Vec<TextLine>, text: String, style: LineStyle) -> Result<(), String> {
    if lines.len() >= MAX_TEXT_LINES {
        return Err(format!("PDF output exceeds {MAX_TEXT_LINES} text lines"));
    }
    lines.push(TextLine {
        text,
        font: style.font,
        size: style.size,
        indent: style.indent,
    });
    Ok(())
}

fn blank(lines: &mut Vec<TextLine>) -> Result<(), String> {
    if lines.last().is_some_and(|line| line.text.is_empty()) {
        return Ok(());
    }
    push_line(lines, String::new(), LineStyle::new(Font::Regular, 11, 0))
}

fn build_objects(layout: ObjectLayout) -> Result<Vec<Option<Object>>, String> {
    let object_count = layout
        .content_start
        .saturating_add(layout.page_count)
        .saturating_sub(1);
    let mut objects: Vec<Option<Object>> = std::iter::repeat_with(|| None)
        .take(object_count.saturating_add(1))
        .collect();
    objects[1] = Some(Object::Plain(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()));
    let mut kids = String::with_capacity(layout.page_count.saturating_mul(12));
    for page in 0..layout.page_count {
        kids.push_str(&format!("{} 0 R ", page.saturating_add(3)));
    }
    objects[2] = Some(Object::Plain(
        format!(
            "<< /Type /Pages /Kids [{kids}] /Count {} >>",
            layout.page_count
        )
        .into_bytes(),
    ));
    set_font(&mut objects, layout.font_regular, "Helvetica")?;
    set_font(&mut objects, layout.font_bold, "Helvetica-Bold")?;
    set_font(&mut objects, layout.font_courier, "Courier")?;
    build_pages(&mut objects, layout)?;
    Ok(objects)
}

fn set_font(objects: &mut [Option<Object>], id: usize, name: &str) -> Result<(), String> {
    let slot = objects
        .get_mut(id)
        .ok_or_else(|| "PDF font object number overflowed".to_owned())?;
    *slot = Some(Object::Plain(
        format!("<< /Type /Font /Subtype /Type1 /BaseFont /{name} /Encoding /WinAnsiEncoding >>")
            .into_bytes(),
    ));
    Ok(())
}

fn build_pages(objects: &mut [Option<Object>], layout: ObjectLayout) -> Result<(), String> {
    for page in 0..layout.page_count {
        let page_id = page.saturating_add(3);
        let content_id = layout.content_start.saturating_add(page);
        let page_object = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_WIDTH} {PAGE_HEIGHT}] /Resources << /Font << /F1 {} 0 R /F2 {} 0 R /F3 {} 0 R >> >> /Contents {content_id} 0 R >>",
            layout.font_regular, layout.font_bold, layout.font_courier
        );
        let slot = objects
            .get_mut(page_id)
            .ok_or_else(|| "PDF page object number overflowed".to_owned())?;
        *slot = Some(Object::Plain(page_object.into_bytes()));
    }
    Ok(())
}

fn fill_streams(
    objects: &mut [Option<Object>],
    lines: &[TextLine],
    layout: &ObjectLayout,
    replacements: &mut std::collections::BTreeMap<char, usize>,
) -> Result<(), String> {
    for page in 0..layout.page_count {
        let start = page.saturating_mul(PAGE_LINES);
        let end = start.saturating_add(PAGE_LINES).min(lines.len());
        let mut content = String::with_capacity(end.saturating_sub(start).saturating_mul(96));
        for (position, line) in lines[start..end].iter().enumerate() {
            append_line_content(&mut content, line, position, replacements);
        }
        let object_id = layout.content_start.saturating_add(page);
        let slot = objects
            .get_mut(object_id)
            .ok_or_else(|| "PDF stream object number overflowed".to_owned())?;
        *slot = Some(Object::Stream(content.into_bytes()));
    }
    Ok(())
}

fn append_line_content(
    content: &mut String,
    line: &TextLine,
    position: usize,
    replacements: &mut std::collections::BTreeMap<char, usize>,
) {
    if line.text.is_empty() {
        return;
    }
    let font = match line.font {
        Font::Regular => "F1",
        Font::Bold => "F2",
        Font::Courier => "F3",
    };
    let y = PAGE_HEIGHT
        .saturating_sub(MARGIN)
        .saturating_sub(position.saturating_mul(15));
    content.push_str(&format!(
        "BT /{font} {} Tf 1 0 0 1 {} {y} Tm (",
        line.size,
        MARGIN.saturating_add(line.indent)
    ));
    escape_text_bytes(&line.text, content, replacements);
    content.push_str(") Tj ET\n");
}

fn escape_text_bytes(
    text: &str,
    output: &mut String,
    replacements: &mut std::collections::BTreeMap<char, usize>,
) {
    for character in text.chars() {
        let byte = match winansi(character) {
            Some(byte) => byte,
            None => {
                let count = replacements.entry(character).or_insert(0);
                *count = count.saturating_add(1);
                b'?'
            }
        };
        match byte {
            b'(' | b')' | b'\\' => {
                output.push('\\');
                output.push(char::from(byte));
            }
            0x20..=0x7e => output.push(char::from(byte)),
            other => output.push_str(&format!("\\{other:03o}")),
        }
    }
}

fn winansi(character: char) -> Option<u8> {
    if character.is_ascii() && !character.is_control() {
        return u8::try_from(u32::from(character)).ok();
    }
    let value = u32::from(character);
    if (0xa0..=0xff).contains(&value) {
        return u8::try_from(value).ok();
    }
    let special = match character {
        '€' => 0x80,
        '‚' => 0x82,
        'ƒ' => 0x83,
        '„' => 0x84,
        '…' => 0x85,
        '†' => 0x86,
        '‡' => 0x87,
        'ˆ' => 0x88,
        '‰' => 0x89,
        'Š' => 0x8a,
        '‹' => 0x8b,
        'Œ' => 0x8c,
        'Ž' => 0x8e,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        '˜' => 0x98,
        '™' => 0x99,
        'š' => 0x9a,
        '›' => 0x9b,
        'œ' => 0x9c,
        'ž' => 0x9e,
        'Ÿ' => 0x9f,
        _ => return None,
    };
    Some(special)
}

fn serialize_document(objects: &[Option<Object>]) -> Result<Vec<u8>, String> {
    let mut output = Vec::with_capacity(32 * 1024);
    output.extend_from_slice(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n");
    let mut offsets = Vec::with_capacity(objects.len());
    offsets.push(0usize);
    for (id, object) in objects.iter().enumerate().skip(1) {
        offsets.push(output.len());
        let object = object
            .as_ref()
            .ok_or_else(|| format!("PDF object {id} is missing"))?;
        output.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
        match object {
            Object::Plain(body) => output.extend_from_slice(body),
            Object::Stream(stream) => {
                output.extend_from_slice(
                    format!("<< /Length {} >>\nstream\n", stream.len()).as_bytes(),
                );
                output.extend_from_slice(stream);
                output.extend_from_slice(b"\nendstream");
            }
        }
        output.extend_from_slice(b"\nendobj\n");
        if output.len() > MAX_PDF_BYTES {
            return Err(format!("PDF output exceeds {MAX_PDF_BYTES} bytes"));
        }
    }
    let xref = output.len();
    output
        .extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len()).as_bytes());
    for offset in offsets.iter().skip(1) {
        output.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    output.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len()
        )
        .as_bytes(),
    );
    if output.len() > MAX_PDF_BYTES {
        return Err(format!("PDF output exceeds {MAX_PDF_BYTES} bytes"));
    }
    Ok(output)
}
