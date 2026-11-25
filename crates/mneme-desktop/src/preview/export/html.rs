//! HTML rendering for the export core.

const STYLE: &str = "body{max-width:52rem;margin:3rem auto;padding:0 1.5rem;color:#20242b;background:#fff;font:17px/1.65 system-ui,sans-serif}h1,h2,h3,h4,h5,h6{line-height:1.25;margin:2em 0 .65em}p{margin:1em 0}a{color:#2454a6}pre,code{font-family:ui-monospace,SFMono-Regular,Consolas,monospace}pre{overflow:auto;padding:1rem;background:#f2f4f7;border-radius:.35rem}blockquote,aside{margin:1rem 0;padding:.25rem 1rem;border-left:3px solid #91a4bf;background:#f7f8fa}aside{border-color:#bf9c53}table{border-collapse:collapse;width:100%}th,td{border:1px solid #d5d9df;padding:.4rem .6rem;text-align:left}img{max-width:100%;height:auto}li{padding-left:.2rem}.site-path{color:#687386;font-size:.85em}.image-missing,.audio-missing{color:#687386;font-style:italic}hr{border:0;border-top:1px solid #d5d9df;margin:2rem 0}";

struct Page<'a> {
    document: mneme_core::RecordId,
    title: &'a str,
    format: mneme_notes::Format,
    source: &'a str,
}

struct RenderContext<'context, 'image> {
    index: &'context mneme_notes::vault::NoteIndex,
    current: mneme_core::RecordId,
    filenames: &'context std::collections::BTreeMap<mneme_core::RecordId, String>,
    included: &'context std::collections::BTreeSet<mneme_core::RecordId>,
    images: &'context std::collections::BTreeMap<mneme_doc::SourcePin, &'image super::ImageAsset>,
    used_images: &'context mut std::collections::BTreeSet<mneme_doc::SourcePin>,
}

/// Render the selected notes, index page, and only referenced pinned images.
pub(super) fn render(
    index: &mneme_notes::vault::NoteIndex,
    documents: &[mneme_core::RecordId],
    images: &[super::ImageAsset],
) -> Result<Vec<super::SiteFile>, String> {
    let included: std::collections::BTreeSet<mneme_core::RecordId> =
        documents.iter().copied().collect();
    let pages: Vec<Page<'_>> = index
        .notes()
        .filter(|note| included.contains(&note.document))
        .map(|note| {
            let source = index
                .source(note.document)
                .ok_or_else(|| format!("committed source for {} is unavailable", note.title))?;
            Ok(Page {
                document: note.document,
                title: &note.title,
                format: mneme_notes::Format::of_path(&note.path),
                source,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    if pages.len() != included.len() {
        return Err("a selected note is unavailable in this vault scope".to_owned());
    }
    let filenames: std::collections::BTreeMap<mneme_core::RecordId, String> = pages
        .iter()
        .map(|page| (page.document, page_filename(page.title, page.document)))
        .collect();
    let image_map: std::collections::BTreeMap<mneme_doc::SourcePin, &super::ImageAsset> =
        images.iter().map(|image| (image.pin, image)).collect();
    let mut files = Vec::with_capacity(pages.len().saturating_add(images.len()).saturating_add(1));
    files.push(super::SiteFile {
        path: "index.html".to_owned(),
        bytes: index_page(index, &pages, &filenames).into_bytes(),
    });
    let mut used_images = std::collections::BTreeSet::new();
    for page in &pages {
        let filename = filenames
            .get(&page.document)
            .ok_or_else(|| "a selected note has no page filename".to_owned())?;
        let mut context = RenderContext {
            index,
            current: page.document,
            filenames: &filenames,
            included: &included,
            images: &image_map,
            used_images: &mut used_images,
        };
        let html = note_page(page, &mut context);
        files.push(super::SiteFile {
            path: filename.clone(),
            bytes: html.into_bytes(),
        });
    }
    for pin in used_images {
        let Some(image) = image_map.get(&pin) else {
            continue;
        };
        files.push(super::SiteFile {
            path: image_path(pin, image.media_type)?,
            bytes: image.bytes.clone(),
        });
    }
    Ok(files)
}

fn page_filename(title: &str, document: mneme_core::RecordId) -> String {
    format!(
        "{}-{}.html",
        mneme_notes::linking::slug(title),
        document.to_hex()
    )
}

fn image_path(pin: mneme_doc::SourcePin, media_type: &str) -> Result<String, String> {
    let extension = match media_type {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        _ => return Err("the pinned image has an unsupported media type".to_owned()),
    };
    Ok(format!(
        "images/{}-{}.{}",
        pin.source.to_hex(),
        pin.revision.to_hex(),
        extension
    ))
}

fn index_page(
    index: &mneme_notes::vault::NoteIndex,
    pages: &[Page<'_>],
    filenames: &std::collections::BTreeMap<mneme_core::RecordId, String>,
) -> String {
    let mut html = document_start("Notes");
    html.push_str("<main><h1>Notes</h1><ul>");
    for page in pages {
        let filename = filenames
            .get(&page.document)
            .map_or("", std::string::String::as_str);
        let path = index
            .note(page.document)
            .map_or("", |note| note.path.as_str());
        html.push_str("<li><a href=\"");
        html.push_str(filename);
        html.push_str("\">");
        escape(page.title, &mut html);
        html.push_str("</a>");
        if !path.is_empty() {
            html.push_str(" <span class=\"site-path\">");
            escape(path, &mut html);
            html.push_str("</span>");
        }
        html.push_str("</li>");
    }
    html.push_str("</ul></main></body></html>");
    html
}

fn note_page(page: &Page<'_>, context: &mut RenderContext<'_, '_>) -> String {
    let mut html = document_start(page.title);
    html.push_str("<main><h1>");
    escape(page.title, &mut html);
    html.push_str("</h1>");
    for block in crate::preview::parse_in(page.format, page.source) {
        render_block(&block, context, &mut html);
    }
    html.push_str("</main></body></html>");
    html
}

fn document_start(title: &str) -> String {
    let mut html =
        String::with_capacity(title.len().saturating_add(STYLE.len()).saturating_add(180));
    html.push_str("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>");
    escape(title, &mut html);
    html.push_str("</title><style>");
    html.push_str(STYLE);
    html.push_str("</style></head><body>");
    html
}

fn render_block(
    block: &crate::preview::Block,
    context: &mut RenderContext<'_, '_>,
    html: &mut String,
) {
    match block {
        crate::preview::Block::Heading { level, text } => render_heading(*level, text, html),
        crate::preview::Block::Paragraph(spans) => {
            html.push_str("<p>");
            render_spans(spans, context, html);
            html.push_str("</p>");
        }
        crate::preview::Block::List { kind, items } => {
            render_list(*kind, items, context, html);
        }
        crate::preview::Block::Code {
            language, lines, ..
        } => render_code(language.as_deref(), lines, html),
        crate::preview::Block::Math {
            source, is_display, ..
        } => render_math(source, *is_display, html),
        crate::preview::Block::Diagram { source, .. } => {
            render_source("diagram", source, html);
        }
        crate::preview::Block::Footnotes { entries } => render_footnotes(entries, html),
        crate::preview::Block::Fallback { source, reason } => {
            render_source("fallback", source, html);
            html.push_str("<p class=\"fallback\">");
            escape(reason, html);
            html.push_str("</p>");
        }
        crate::preview::Block::Quote(lines) => render_quote(lines, context, html),
        crate::preview::Block::Admonition { kind, spans } => {
            render_admonition(*kind, spans, context, html);
        }
        crate::preview::Block::Image {
            target,
            pin,
            caption,
        } => {
            if crate::model::media::ink::parse_target(target).is_ok() {
                html.push_str("<p class=\"ink-omitted\">Editable ink not exported: ");
                escape(caption, html);
                html.push_str(". Exact original: ");
                escape(target, html);
                html.push_str("</p>");
            } else if mneme_notes::linking::media::is_audio_target(target) {
                render_audio(caption, html);
            } else if mneme_notes::linking::media::is_pages_target(target) {
                html.push_str("<p class=\"pages-omitted\">Retained pages not exported: ");
                escape(caption, html);
                html.push_str(". Export the exact original from Media.</p>");
            } else {
                render_image(*pin, caption, context, html);
            }
        }
        crate::preview::Block::Rule => html.push_str("<hr>"),
        crate::preview::Block::Embed { target } => render_embed(target, context, html),
        crate::preview::Block::View { .. } => html.push_str(
            "<p class=\"view-omitted\">Vault view not expanded in this static export.</p>",
        ),
        crate::preview::Block::Query { .. } => html.push_str(
            "<p class=\"view-omitted\">Datalog query not expanded in this static export.</p>",
        ),
        crate::preview::Block::Table { header, rows, .. } => {
            render_table(header.as_deref(), rows, context, html);
        }
    }
}

fn render_heading(level: u8, text: &str, html: &mut String) {
    let level = level.clamp(1, 6);
    html.push_str(&format!(
        "<h{level} id=\"{}\">",
        mneme_notes::linking::slug(text)
    ));
    escape(text, html);
    html.push_str(&format!("</h{level}>"));
}

fn render_code(language: Option<&str>, lines: &[String], html: &mut String) {
    html.push_str("<pre><code");
    if let Some(language) = language {
        html.push_str(" class=\"language-");
        escape(language, html);
        html.push('"');
    }
    html.push('>');
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            html.push('\n');
        }
        escape(line, html);
    }
    html.push_str("</code></pre>");
}

/// TeX is exported as its source: the static page carries no math renderer.
fn render_math(source: &str, is_display: bool, html: &mut String) {
    if is_display {
        render_source("math", source, html);
    } else {
        html.push_str("<p><code class=\"math\">");
        escape(source, html);
        html.push_str("</code></p>");
    }
}

/// A block whose source is kept as written, such as a diagram.
fn render_source(class: &str, source: &str, html: &mut String) {
    html.push_str("<pre class=\"");
    html.push_str(class);
    html.push_str("\">");
    escape(source, html);
    html.push_str("</pre>");
}

fn render_footnotes(entries: &[crate::preview::FootnoteEntry], html: &mut String) {
    html.push_str("<section class=\"footnotes\"><ol>");
    for entry in entries {
        html.push_str(&format!(
            "<li id=\"fn-{}\" value=\"{}\">",
            entry.number, entry.number
        ));
        escape(&entry.text, html);
        html.push_str("</li>");
    }
    html.push_str("</ol></section>");
}

fn render_admonition(
    kind: crate::preview::AdmonitionKind,
    spans: &[crate::preview::Span],
    context: &mut RenderContext<'_, '_>,
    html: &mut String,
) {
    html.push_str("<aside><strong>");
    html.push_str(kind.label());
    html.push_str("</strong> ");
    render_spans(spans, context, html);
    html.push_str("</aside>");
}

fn render_list(
    kind: crate::preview::ListKind,
    items: &[crate::preview::ListItem],
    context: &mut RenderContext<'_, '_>,
    html: &mut String,
) {
    let tag = match kind {
        crate::preview::ListKind::Bullets => "ul",
        crate::preview::ListKind::Ordered => "ol",
    };
    html.push('<');
    html.push_str(tag);
    html.push('>');
    for item in items {
        html.push_str("<li style=\"margin-left:");
        html.push_str(&item.depth.to_string());
        html.push_str("em\">");
        if let Some(task) = item.task {
            html.push_str(if task.is_done {
                "<input type=\"checkbox\" disabled checked> "
            } else {
                "<input type=\"checkbox\" disabled> "
            });
        }
        render_spans(&item.spans, context, html);
        html.push_str("</li>");
    }
    html.push_str("</");
    html.push_str(tag);
    html.push('>');
}

fn render_quote(
    lines: &[Vec<crate::preview::Span>],
    context: &mut RenderContext<'_, '_>,
    html: &mut String,
) {
    html.push_str("<blockquote>");
    for spans in lines {
        html.push_str("<p>");
        render_spans(spans, context, html);
        html.push_str("</p>");
    }
    html.push_str("</blockquote>");
}

fn render_table(
    header: Option<&[Vec<crate::preview::Span>]>,
    rows: &[Vec<Vec<crate::preview::Span>>],
    context: &mut RenderContext<'_, '_>,
    html: &mut String,
) {
    html.push_str("<table>");
    if let Some(header) = header {
        html.push_str("<thead><tr>");
        for cell in header {
            html.push_str("<th>");
            render_spans(cell, context, html);
            html.push_str("</th>");
        }
        html.push_str("</tr></thead>");
    }
    html.push_str("<tbody>");
    for row in rows {
        html.push_str("<tr>");
        for cell in row {
            html.push_str("<td>");
            render_spans(cell, context, html);
            html.push_str("</td>");
        }
        html.push_str("</tr>");
    }
    html.push_str("</tbody></table>");
}

fn render_spans(
    spans: &[crate::preview::Span],
    context: &RenderContext<'_, '_>,
    html: &mut String,
) {
    for span in spans {
        match span {
            crate::preview::Span::Text(text) => escape(text, html),
            crate::preview::Span::Strong(text) => wrapped("strong", text, html),
            crate::preview::Span::Emphasis(text) => wrapped("em", text, html),
            crate::preview::Span::Code(text) => wrapped("code", text, html),
            crate::preview::Span::Math { source, .. } => {
                html.push_str("<code class=\"math\">");
                escape(source, html);
                html.push_str("</code>");
            }
            crate::preview::Span::FootnoteReference { number, source, .. } => match number {
                Some(number) => {
                    html.push_str(&format!("<sup><a href=\"#fn-{number}\">{number}</a></sup>"))
                }
                None => escape(source, html),
            },
            crate::preview::Span::Link {
                label,
                target,
                wiki,
            } => {
                render_link(label, target, *wiki, context, html);
            }
            crate::preview::Span::LineBreak => html.push_str("<br>"),
        }
    }
}

fn render_link(
    label: &str,
    target: &str,
    is_wiki: bool,
    context: &RenderContext<'_, '_>,
    html: &mut String,
) {
    if is_wiki {
        render_wiki_link(label, target, context, html);
    } else if is_web_target(target) {
        html.push_str("<a href=\"");
        escape(target, html);
        html.push_str("\">");
        escape(label, html);
        html.push_str("</a>");
    } else {
        escape(label, html);
    }
}

fn render_wiki_link(label: &str, target: &str, context: &RenderContext<'_, '_>, html: &mut String) {
    let Some((filename, anchor)) = wiki_target(context, target) else {
        escape(label, html);
        return;
    };
    html.push_str("<a href=\"");
    write_wiki_href(filename, anchor.as_deref(), html);
    html.push_str("\">");
    escape(label, html);
    html.push_str("</a>");
}

fn wiki_target<'context>(
    context: &'context RenderContext<'_, '_>,
    target: &str,
) -> Option<(&'context str, Option<String>)> {
    let (name, heading) = target.split_once('#').unwrap_or((target, ""));
    let document = if name.trim().is_empty() {
        context.current
    } else {
        context.index.resolve(name).document()?
    };
    if !context.included.contains(&document) {
        return None;
    }
    let filename = context
        .filenames
        .get(&document)
        .map(std::string::String::as_str)?;
    let anchor = (!heading.trim().is_empty()).then(|| mneme_notes::linking::slug(heading));
    Some((filename, anchor))
}

fn write_wiki_href(filename: &str, anchor: Option<&str>, html: &mut String) {
    escape(filename, html);
    if let Some(anchor) = anchor {
        html.push('#');
        escape(anchor, html);
    }
}

fn render_embed(target: &str, context: &RenderContext<'_, '_>, html: &mut String) {
    html.push_str("<p class=\"embed\">");
    if let Some((filename, anchor)) = wiki_target(context, target) {
        html.push_str("<a href=\"");
        write_wiki_href(filename, anchor.as_deref(), html);
        html.push_str("\">");
        html.push_str("[[");
        escape(target, html);
        html.push_str("]]");
        html.push_str("</a>");
    } else {
        html.push_str("[[");
        escape(target, html);
        html.push_str("]]");
    }
    html.push_str("</p>");
}

fn render_image(
    pin: Option<mneme_doc::SourcePin>,
    caption: &str,
    context: &mut RenderContext<'_, '_>,
    html: &mut String,
) {
    let Some(pin) = pin else {
        missing_image(caption, html);
        return;
    };
    let Some(image) = context.images.get(&pin) else {
        missing_image(caption, html);
        return;
    };
    let Ok(path) = image_path(pin, image.media_type) else {
        missing_image(caption, html);
        return;
    };
    context.used_images.insert(pin);
    html.push_str("<figure><img src=\"");
    escape(&path, html);
    html.push_str("\" alt=\"");
    escape(caption, html);
    html.push_str("\">");
    if !caption.is_empty() {
        html.push_str("<figcaption>");
        escape(caption, html);
        html.push_str("</figcaption>");
    }
    html.push_str("</figure>");
}

/// An audio memo: the export carries its caption, never the recording.
fn render_audio(caption: &str, html: &mut String) {
    html.push_str("<p class=\"audio-missing\">Audio not exported");
    if !caption.is_empty() {
        html.push_str(": ");
        escape(caption, html);
    }
    html.push_str("</p>");
}

fn missing_image(caption: &str, html: &mut String) {
    html.push_str("<p class=\"image-missing\">Image unavailable");
    if !caption.is_empty() {
        html.push_str(": ");
        escape(caption, html);
    }
    html.push_str("</p>");
}

fn wrapped(tag: &str, text: &str, html: &mut String) {
    html.push('<');
    html.push_str(tag);
    html.push('>');
    escape(text, html);
    html.push_str("</");
    html.push_str(tag);
    html.push('>');
}

fn is_web_target(target: &str) -> bool {
    target
        .get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://"))
        || target
            .get(..7)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("http://"))
        || target
            .get(..7)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("mailto:"))
}

fn escape(text: &str, output: &mut String) {
    for character in text.chars() {
        match character {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&#39;"),
            other => output.push(other),
        }
    }
}
