//! Deterministic EPUB 3 archive builder from structured conversion IR.

use std::io::Write as _;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IrDocument {
    pub title: String,
    pub authors: Vec<String>,
    pub abstract_text: Option<String>,
    pub sections: Vec<IrSection>,
    pub source_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IrSection {
    pub id: String,
    pub heading: String,
    pub level: u8,
    pub blocks: Vec<IrBlock>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum IrBlock {
    Paragraph(String),
    MathBlock(String),
    CodeBlock(String),
    ListItem(String),
}

/// Build a deterministic, EPUB 3.0-compliant `.epub` archive in memory.
pub(crate) fn build_epub3(doc: &IrDocument, identifier: &str) -> Result<Vec<u8>, String> {
    let mut entries: Vec<(String, Vec<u8>, bool)> = Vec::new();
    // 1. `mimetype` MUST be the first entry and stored uncompressed.
    entries.push((
        "mimetype".to_owned(),
        b"application/epub+zip".to_vec(),
        false,
    ));

    // 2. META-INF/container.xml
    entries.push((
        "META-INF/container.xml".to_owned(),
        CONTAINER_XML.as_bytes().to_vec(),
        true,
    ));

    // 3. OEBPS/style.css
    entries.push((
        "OEBPS/style.css".to_owned(),
        STYLE_CSS.as_bytes().to_vec(),
        true,
    ));

    // 4. Chapters (one per section, or a single body chapter when no sections exist).
    let chapters = build_chapters(doc);
    let mut manifest_items = vec![
        r#"    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>"#
            .to_owned(),
        r#"    <item id="css" href="style.css" media-type="text/css"/>"#.to_owned(),
    ];
    let mut spine_items = Vec::with_capacity(chapters.len());
    let mut nav_links = Vec::with_capacity(chapters.len());

    for (index, chapter) in chapters.iter().enumerate() {
        let num = index.saturating_add(1);
        let filename = format!("chapter-{num:03}.xhtml");
        let item_id = format!("chap-{num:03}");
        manifest_items.push(format!(
            r#"    <item id="{item_id}" href="{filename}" media-type="application/xhtml+xml"/>"#
        ));
        spine_items.push(format!(r#"    <itemref idref="{item_id}"/>"#));
        nav_links.push(format!(
            r#"        <li><a href="{filename}">{}</a></li>"#,
            escape_xml(&chapter.title)
        ));
        push_chapter_entry(&mut entries, &filename, chapter);
    }

    // 5. OEBPS/nav.xhtml
    let nav_xhtml = format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
            "<!DOCTYPE html>\n",
            "<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"en\">\n",
            "<head>\n",
            "  <meta charset=\"UTF-8\"/>\n",
            "  <title>{title}</title>\n",
            "  <link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/>\n",
            "</head>\n",
            "<body>\n",
            "  <nav epub:type=\"toc\" id=\"toc\">\n",
            "    <h1>Table of Contents</h1>\n",
            "    <ol>\n",
            "{links}\n",
            "    </ol>\n",
            "  </nav>\n",
            "</body>\n",
            "</html>\n"
        ),
        title = escape_xml(&doc.title),
        links = nav_links.join("\n"),
    );
    entries.push(("OEBPS/nav.xhtml".to_owned(), nav_xhtml.into_bytes(), true));

    // 6. OEBPS/content.opf
    let creators = doc
        .authors
        .iter()
        .map(|author| format!("    <dc:creator>{}</dc:creator>\n", escape_xml(author)))
        .collect::<String>();
    let opf = format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
            "<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"bookid\">\n",
            "  <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n",
            "    <dc:identifier id=\"bookid\">{identifier}</dc:identifier>\n",
            "    <dc:title>{title}</dc:title>\n",
            "    <dc:language>en</dc:language>\n",
            "{creators}",
            "    <meta property=\"dcterms:modified\">2026-01-01T00:00:00Z</meta>\n",
            "  </metadata>\n",
            "  <manifest>\n",
            "{manifest}\n",
            "  </manifest>\n",
            "  <spine>\n",
            "{spine}\n",
            "  </spine>\n",
            "</package>\n"
        ),
        identifier = escape_xml(identifier),
        title = escape_xml(&doc.title),
        creators = creators,
        manifest = manifest_items.join("\n"),
        spine = spine_items.join("\n"),
    );
    entries.push(("OEBPS/content.opf".to_owned(), opf.into_bytes(), true));

    write_deterministic_zip(&entries)
}

fn push_chapter_entry(
    entries: &mut Vec<(String, Vec<u8>, bool)>,
    filename: &str,
    chapter: &Chapter,
) {
    entries.push((
        format!("OEBPS/{filename}"),
        chapter.xhtml.as_bytes().to_vec(),
        true,
    ));
}

struct Chapter {
    title: String,
    xhtml: String,
}

fn build_chapters(doc: &IrDocument) -> Vec<Chapter> {
    if doc.sections.is_empty() {
        let mut body = format!("  <h1>{}</h1>\n", escape_xml(&doc.title));
        if let Some(abs) = &doc.abstract_text {
            body.push_str(&format!(
                "  <section class=\"abstract\">\n    <h2>Abstract</h2>\n    <p>{}</p>\n  </section>\n",
                escape_xml(abs)
            ));
        }
        return vec![Chapter {
            title: doc.title.clone(),
            xhtml: wrap_xhtml(&doc.title, &body),
        }];
    }

    let mut chapters = Vec::with_capacity(doc.sections.len());
    for (idx, section) in doc.sections.iter().enumerate() {
        let mut body = String::new();
        if idx == 0 {
            body.push_str(&format!("  <h1>{}</h1>\n", escape_xml(&doc.title)));
            if let Some(abs) = &doc.abstract_text {
                body.push_str(&format!(
                    "  <section class=\"abstract\">\n    <h2>Abstract</h2>\n    <p>{}</p>\n  </section>\n",
                    escape_xml(abs)
                ));
            }
        }
        let heading_tag = match section.level {
            1 => "h1",
            2 => "h2",
            3 => "h3",
            _ => "h4",
        };
        body.push_str(&format!(
            "  <{tag} id=\"{id}\">{heading}</{tag}>\n",
            tag = heading_tag,
            id = escape_xml(&section.id),
            heading = escape_xml(&section.heading),
        ));
        render_blocks(&section.blocks, &mut body);
        chapters.push(Chapter {
            title: section.heading.clone(),
            xhtml: wrap_xhtml(&section.heading, &body),
        });
    }
    chapters
}

fn render_blocks(blocks: &[IrBlock], out: &mut String) {
    let mut is_in_list = false;
    for block in blocks {
        match block {
            IrBlock::ListItem(text) => {
                if !is_in_list {
                    out.push_str("  <ul>\n");
                    is_in_list = true;
                }
                out.push_str(&format!("    <li>{}</li>\n", escape_xml(text)));
            }
            other => {
                if is_in_list {
                    out.push_str("  </ul>\n");
                    is_in_list = false;
                }
                match other {
                    IrBlock::Paragraph(text) => {
                        out.push_str(&format!("  <p>{}</p>\n", escape_xml(text)));
                    }
                    IrBlock::MathBlock(tex) => {
                        out.push_str(&format!(
                            "  <pre class=\"math\"><code>{}</code></pre>\n",
                            escape_xml(tex)
                        ));
                    }
                    IrBlock::CodeBlock(code) => {
                        out.push_str(&format!("  <pre><code>{}</code></pre>\n", escape_xml(code)));
                    }
                    IrBlock::ListItem(_) => {}
                }
            }
        }
    }
    if is_in_list {
        out.push_str("  </ul>\n");
    }
}

fn wrap_xhtml(title: &str, body: &str) -> String {
    format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
            "<!DOCTYPE html>\n",
            "<html xmlns=\"http://www.w3.org/1999/xhtml\" xml:lang=\"en\">\n",
            "<head>\n",
            "  <meta charset=\"UTF-8\"/>\n",
            "  <title>{title}</title>\n",
            "  <link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/>\n",
            "</head>\n",
            "<body>\n",
            "{body}",
            "</body>\n",
            "</html>\n"
        ),
        title = escape_xml(title),
        body = body,
    )
}

fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c == '\n' || c == '\r' || c == '\t' || !c.is_control() => out.push(c),
            _ => {}
        }
    }
    out
}

const CONTAINER_XML: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
    "<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">\n",
    "  <rootfiles>\n",
    "    <rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/>\n",
    "  </rootfiles>\n",
    "</container>\n"
);

const STYLE_CSS: &str = concat!(
    "body { font-family: serif; line-height: 1.5; margin: 1.5em; }\n",
    "h1, h2, h3, h4 { font-family: sans-serif; }\n",
    "pre { background: #f4f4f4; padding: 0.75em; overflow-x: auto; }\n"
);

struct ZipRecord {
    name: Vec<u8>,
    name_len: u16,
    crc: u32,
    compressed_size_bytes: u32,
    uncompressed_size_bytes: u32,
    method: u16,
    local_offset_bytes: u32,
}

struct ZipDirectorySummary {
    entry_count: u16,
    cd_size_bytes: u32,
    cd_offset_bytes: u32,
}

fn write_deterministic_zip(entries: &[(String, Vec<u8>, bool)]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut records = Vec::with_capacity(entries.len());

    for (name, data, compress) in entries {
        write_zip_entry(&mut out, &mut records, name, data, *compress)?;
    }

    write_zip_central_directory(&mut out, &records)?;
    Ok(out)
}

fn write_zip_entry(
    out: &mut Vec<u8>,
    records: &mut Vec<ZipRecord>,
    name: &str,
    data: &[u8],
    compress: bool,
) -> Result<(), String> {
    let (record, payload) = zip_entry_record(name, data, compress, out.len())?;
    write_zip_local_header(out, &record, &payload);
    records.push(record);
    Ok(())
}

fn zip_entry_record(
    name: &str,
    data: &[u8],
    compress: bool,
    out_len: usize,
) -> Result<(ZipRecord, Vec<u8>), String> {
    let name_len = zip_u16(name.len(), "EPUB entry path exceeds u16 length")?;
    let uncompressed_size_bytes = zip_u32(data.len(), "EPUB entry exceeds 4 GiB ZIP limit")?;
    let crc = zip_crc(data);
    let (method, payload) = zip_payload(data, compress)?;
    let compressed_size_bytes = zip_u32(
        payload.len(),
        "EPUB compressed entry exceeds 4 GiB ZIP limit",
    )?;
    let local_offset_bytes = zip_u32(out_len, "EPUB archive exceeds 4 GiB ZIP limit")?;
    let record = ZipRecord {
        name: name.as_bytes().to_vec(),
        name_len,
        crc,
        compressed_size_bytes,
        uncompressed_size_bytes,
        method,
        local_offset_bytes,
    };
    Ok((record, payload))
}

fn write_zip_local_header(out: &mut Vec<u8>, record: &ZipRecord, payload: &[u8]) {
    // Local file header (30 bytes + name)
    out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
    out.extend_from_slice(&20_u16.to_le_bytes()); // version needed: 2.0
    out.extend_from_slice(&0x0800_u16.to_le_bytes()); // UTF-8 filename flag
    out.extend_from_slice(&record.method.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // fixed DOS time
    out.extend_from_slice(&0x0021_u16.to_le_bytes()); // fixed DOS date (1980-01-01)
    out.extend_from_slice(&record.crc.to_le_bytes());
    out.extend_from_slice(&record.compressed_size_bytes.to_le_bytes());
    out.extend_from_slice(&record.uncompressed_size_bytes.to_le_bytes());
    out.extend_from_slice(&record.name_len.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // extra len
    out.extend_from_slice(&record.name);
    out.extend_from_slice(payload);
}

fn write_zip_central_directory(out: &mut Vec<u8>, records: &[ZipRecord]) -> Result<(), String> {
    let cd_offset_bytes = zip_u32(out.len(), "EPUB central directory offset exceeds u32")?;
    for record in records {
        write_zip_central_header(out, record);
    }
    let cd_size_bytes = u32::try_from(out.len())
        .map_err(|_| "EPUB archive exceeds u32".to_owned())?
        .saturating_sub(cd_offset_bytes);
    let summary = ZipDirectorySummary {
        entry_count: zip_u16(records.len(), "EPUB entry count exceeds u16")?,
        cd_size_bytes,
        cd_offset_bytes,
    };
    write_zip_end_of_central_directory(out, &summary);
    Ok(())
}

fn write_zip_central_header(out: &mut Vec<u8>, record: &ZipRecord) {
    out.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
    out.extend_from_slice(&20_u16.to_le_bytes()); // version made by
    out.extend_from_slice(&20_u16.to_le_bytes()); // version needed
    out.extend_from_slice(&0x0800_u16.to_le_bytes()); // UTF-8 flag
    out.extend_from_slice(&record.method.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // fixed DOS time
    out.extend_from_slice(&0x0021_u16.to_le_bytes()); // fixed DOS date
    out.extend_from_slice(&record.crc.to_le_bytes());
    out.extend_from_slice(&record.compressed_size_bytes.to_le_bytes());
    out.extend_from_slice(&record.uncompressed_size_bytes.to_le_bytes());
    out.extend_from_slice(&record.name_len.to_le_bytes());
    out.extend_from_slice(&0_u64.to_le_bytes()); // extra len, comment len, disk number, internal attrs
    out.extend_from_slice(&0_u32.to_le_bytes()); // external attrs
    out.extend_from_slice(&record.local_offset_bytes.to_le_bytes());
    out.extend_from_slice(&record.name);
}

fn write_zip_end_of_central_directory(out: &mut Vec<u8>, summary: &ZipDirectorySummary) {
    out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0_u16.to_le_bytes()); // cd start disk
    out.extend_from_slice(&summary.entry_count.to_le_bytes());
    out.extend_from_slice(&summary.entry_count.to_le_bytes());
    out.extend_from_slice(&summary.cd_size_bytes.to_le_bytes());
    out.extend_from_slice(&summary.cd_offset_bytes.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // comment len
}

fn zip_u16(value: usize, message: &'static str) -> Result<u16, String> {
    u16::try_from(value).map_err(|_| message.to_owned())
}

fn zip_u32(value: usize, message: &'static str) -> Result<u32, String> {
    u32::try_from(value).map_err(|_| message.to_owned())
}

fn zip_crc(data: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(data);
    crc.sum()
}

fn zip_payload(data: &[u8], compress: bool) -> Result<(u16, Vec<u8>), String> {
    if compress {
        let mut encoder =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        encoder
            .write_all(data)
            .map_err(|error| format!("EPUB deflate error: {error}"))?;
        let compressed = encoder
            .finish()
            .map_err(|error| format!("EPUB deflate finish error: {error}"))?;
        if compressed.len() < data.len() {
            Ok((8, compressed))
        } else {
            Ok((0, data.to_vec()))
        }
    } else {
        Ok((0, data.to_vec()))
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        unknown_lints,
        no_unwrap,
        no_expect,
        clippy::unwrap_used,
        clippy::expect_used
    )]

    use super::*;

    #[test]
    fn epub3_archive_is_deterministic_and_starts_with_stored_mimetype() {
        let doc = IrDocument {
            title: "Paper <Alpha> & Beta".to_owned(),
            authors: vec!["Ada Lovelace".to_owned()],
            abstract_text: Some("A short abstract.".to_owned()),
            sections: vec![IrSection {
                id: "intro".to_owned(),
                heading: "Introduction".to_owned(),
                level: 2,
                blocks: vec![
                    IrBlock::Paragraph("First paragraph with x < y.".to_owned()),
                    IrBlock::MathBlock("E = mc^2".to_owned()),
                    IrBlock::ListItem("Item one".to_owned()),
                ],
            }],
            source_url: None,
        };
        let first = build_epub3(&doc, "urn:mneme:test-1").expect("epub 1");
        let second = build_epub3(&doc, "urn:mneme:test-1").expect("epub 2");
        assert_eq!(
            first, second,
            "EPUB 3 output must be bit-for-bit deterministic"
        );
        // Local file header starts with PK\x03\x04, method 0 (stored), filename "mimetype", data "application/epub+zip"
        assert_eq!(&first[0..4], b"PK\x03\x04");
        let method = u16::from_le_bytes([first[8], first[9]]);
        assert_eq!(method, 0, "mimetype must be stored uncompressed");
        let name_len = u16::from_le_bytes([first[26], first[27]]) as usize;
        assert_eq!(&first[30..30 + name_len], b"mimetype");
        let data_start = 30 + name_len;
        assert_eq!(
            &first[data_start..data_start + b"application/epub+zip".len()],
            b"application/epub+zip"
        );
    }
}
