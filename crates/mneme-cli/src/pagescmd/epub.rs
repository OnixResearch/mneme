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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// Each IR block kind has an explicit versioned EPUB spelling.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum IrBlockKind {
    Paragraph,
    // Synthetic rendering fixture; current converters do not emit math blocks.
    #[cfg(test)]
    MathBlock,
    ListItem,
}

struct Markup {
    asciidoc_prefix: &'static str,
    asciidoc_suffix: &'static str,
    xhtml_prefix: &'static str,
    xhtml_suffix: &'static str,
}

impl IrBlockKind {
    const fn markup(self) -> &'static Markup {
        match self {
            Self::Paragraph => &Markup {
                asciidoc_prefix: "",
                asciidoc_suffix: "\n\n",
                xhtml_prefix: "  <p>",
                xhtml_suffix: "</p>\n",
            },
            #[cfg(test)]
            Self::MathBlock => &Markup {
                asciidoc_prefix: "[latexmath]\n++++\n",
                asciidoc_suffix: "\n++++\n\n",
                xhtml_prefix: "  <pre class=\"math\"><code>",
                xhtml_suffix: "</code></pre>\n",
            },
            Self::ListItem => &Markup {
                asciidoc_prefix: "* ",
                asciidoc_suffix: "\n",
                xhtml_prefix: "    <li>",
                xhtml_suffix: "</li>\n",
            },
        }
    }

    pub(crate) const fn asciidoc_prefix(self) -> &'static str {
        self.markup().asciidoc_prefix
    }

    pub(crate) const fn asciidoc_suffix(self) -> &'static str {
        self.markup().asciidoc_suffix
    }

    fn is_list_item(self) -> bool {
        self == Self::ListItem
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IrBlock {
    pub(crate) kind: IrBlockKind,
    pub(crate) text: String,
}

/// Build a deterministic, EPUB 3.0-compliant `.epub` archive in memory.
pub(crate) fn build_epub3(doc: &IrDocument, identifier: &str) -> Result<Vec<u8>, String> {
    let entries = layout_entries(doc, identifier);
    write_deterministic_zip(&entries)
}

struct ArchiveEntry {
    name: String,
    data: Vec<u8>,
    compress: bool,
}

impl ArchiveEntry {
    fn new(name: &str, data: Vec<u8>, compress: bool) -> Self {
        Self {
            name: name.to_owned(),
            data,
            compress,
        }
    }

    fn compressed(name: &str, data: Vec<u8>) -> Self {
        Self::new(name, data, true)
    }
}

const FIXED_ENTRIES: [(&str, &[u8], bool); 3] = [
    ("mimetype", b"application/epub+zip", false),
    ("META-INF/container.xml", CONTAINER_XML.as_bytes(), true),
    ("OEBPS/style.css", STYLE_CSS.as_bytes(), true),
];

fn fixed_entries() -> Vec<ArchiveEntry> {
    FIXED_ENTRIES
        .iter()
        .map(|&(name, data, compress)| ArchiveEntry::new(name, data.to_vec(), compress))
        .collect()
}

fn layout_entries(doc: &IrDocument, identifier: &str) -> Vec<ArchiveEntry> {
    let mut entries = fixed_entries();
    let (chapters, manifest) = layout_chapters(doc);
    entries.extend(chapters);
    entries.push(nav_entry(doc, &manifest.nav_links));
    entries.push(content_opf_entry(
        doc,
        identifier,
        &manifest.items,
        &manifest.spine,
    ));
    entries
}

struct ChapterManifest {
    items: Vec<String>,
    spine: Vec<String>,
    nav_links: Vec<String>,
}

impl ChapterManifest {
    fn new(chapter_count: usize) -> Self {
        Self {
            items: vec![
                r#"    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>"#
                    .to_owned(),
                r#"    <item id="css" href="style.css" media-type="text/css"/>"#.to_owned(),
            ],
            spine: Vec::with_capacity(chapter_count),
            nav_links: Vec::with_capacity(chapter_count),
        }
    }

    fn admit(&mut self, index: usize, chapter: Chapter) -> ArchiveEntry {
        let num = index.saturating_add(1);
        let filename = format!("chapter-{num:03}.xhtml");
        let item_id = format!("chap-{num:03}");
        self.items.push(format!(
            r#"    <item id="{item_id}" href="{filename}" media-type="application/xhtml+xml"/>"#
        ));
        self.spine
            .push(format!(r#"    <itemref idref="{item_id}"/>"#));
        self.nav_links.push(format!(
            r#"        <li><a href="{filename}">{}</a></li>"#,
            escape_xml(&chapter.title)
        ));
        ArchiveEntry::compressed(&format!("OEBPS/{filename}"), chapter.xhtml.into_bytes())
    }
}

fn layout_chapters(doc: &IrDocument) -> (Vec<ArchiveEntry>, ChapterManifest) {
    let chapters = build_chapters(doc);
    let mut manifest = ChapterManifest::new(chapters.len());
    let entries = chapters
        .into_iter()
        .enumerate()
        .map(|(index, chapter)| manifest.admit(index, chapter))
        .collect();
    (entries, manifest)
}

fn nav_entry(doc: &IrDocument, nav_links: &[String]) -> ArchiveEntry {
    let mut xhtml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"en\">\n<head>\n  <meta charset=\"UTF-8\"/>\n",
    );
    xhtml.push_str(&format!("  <title>{}</title>\n", escape_xml(&doc.title)));
    xhtml.push_str("  <link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/>\n</head>\n<body>\n  <nav epub:type=\"toc\" id=\"toc\">\n    <h1>Table of Contents</h1>\n    <ol>\n");
    xhtml.push_str(&nav_links.join("\n"));
    xhtml.push_str("\n    </ol>\n  </nav>\n</body>\n</html>\n");
    ArchiveEntry::compressed("OEBPS/nav.xhtml", xhtml.into_bytes())
}

fn content_opf_entry(
    doc: &IrDocument,
    identifier: &str,
    manifest: &[String],
    spine: &[String],
) -> ArchiveEntry {
    let mut opf = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"bookid\">\n",
    );
    push_opf_metadata(&mut opf, doc, identifier);
    opf.push_str("  <manifest>\n");
    opf.push_str(&manifest.join("\n"));
    opf.push_str("\n  </manifest>\n  <spine>\n");
    opf.push_str(&spine.join("\n"));
    opf.push_str("\n  </spine>\n</package>\n");
    ArchiveEntry::compressed("OEBPS/content.opf", opf.into_bytes())
}

fn push_opf_metadata(opf: &mut String, doc: &IrDocument, identifier: &str) {
    opf.push_str("  <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n");
    opf.push_str(&format!(
        "    <dc:identifier id=\"bookid\">{}</dc:identifier>\n",
        escape_xml(identifier)
    ));
    opf.push_str(&format!(
        "    <dc:title>{}</dc:title>\n",
        escape_xml(&doc.title)
    ));
    opf.push_str("    <dc:language>en</dc:language>\n");
    push_opf_creators(opf, &doc.authors);
    opf.push_str(
        "    <meta property=\"dcterms:modified\">2026-01-01T00:00:00Z</meta>\n  </metadata>\n",
    );
}

fn push_opf_creators(opf: &mut String, authors: &[String]) {
    for author in authors {
        opf.push_str(&format!(
            "    <dc:creator>{}</dc:creator>\n",
            escape_xml(author)
        ));
    }
}

struct Chapter {
    title: String,
    xhtml: String,
}

fn build_chapters(doc: &IrDocument) -> Vec<Chapter> {
    if doc.sections.is_empty() {
        return vec![front_matter_chapter(doc)];
    }
    doc.sections
        .iter()
        .enumerate()
        .map(|(index, section)| section_chapter(doc, index, section))
        .collect()
}

fn front_matter_chapter(doc: &IrDocument) -> Chapter {
    let body = front_matter_body(doc);
    Chapter {
        title: doc.title.clone(),
        xhtml: wrap_xhtml(XhtmlPage {
            title: doc.title.as_str(),
            body: &body,
        }),
    }
}

fn front_matter_body(doc: &IrDocument) -> String {
    let mut body = format!("  <h1>{}</h1>\n", escape_xml(&doc.title));
    if let Some(abs) = &doc.abstract_text {
        body.push_str(&format!(
            "  <section class=\"abstract\">\n    <h2>Abstract</h2>\n    <p>{}</p>\n  </section>\n",
            escape_xml(abs)
        ));
    }
    body
}

fn section_chapter(doc: &IrDocument, index: usize, section: &IrSection) -> Chapter {
    let mut body = if index == 0 {
        front_matter_body(doc)
    } else {
        String::new()
    };
    body.push_str(&section_heading(section));
    render_blocks(&section.blocks, &mut body);
    Chapter {
        title: section.heading.clone(),
        xhtml: wrap_xhtml(XhtmlPage {
            title: section.heading.as_str(),
            body: &body,
        }),
    }
}

/// The XHTML heading line, including the escaped section anchor.
fn section_heading(section: &IrSection) -> String {
    let tag = heading_tag(section.level);
    format!(
        "  <{tag} id=\"{id}\">{heading}</{tag}>\n",
        id = escape_xml(&section.id),
        heading = escape_xml(&section.heading),
    )
}

fn heading_tag(level: u8) -> &'static str {
    match level {
        1 => "h1",
        2 => "h2",
        3 => "h3",
        _ => "h4",
    }
}

fn render_blocks(blocks: &[IrBlock], out: &mut String) {
    let mut is_in_list = false;
    for block in blocks {
        if block.kind.is_list_item() {
            open_list(out, &mut is_in_list);
        } else {
            close_list(out, &mut is_in_list);
        }
        render_block(block, out);
    }
    close_list(out, &mut is_in_list);
}

fn open_list(out: &mut String, is_in_list: &mut bool) {
    if !*is_in_list {
        out.push_str("  <ul>\n");
        *is_in_list = true;
    }
}

fn close_list(out: &mut String, is_in_list: &mut bool) {
    if *is_in_list {
        out.push_str("  </ul>\n");
        *is_in_list = false;
    }
}

fn render_block(block: &IrBlock, out: &mut String) {
    let markup = block.kind.markup();
    out.push_str(markup.xhtml_prefix);
    out.push_str(&escape_xml(&block.text));
    out.push_str(markup.xhtml_suffix);
}

struct XhtmlPage<'a> {
    title: &'a str,
    body: &'a str,
}

fn wrap_xhtml(page: XhtmlPage<'_>) -> String {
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
        title = escape_xml(page.title),
        body = page.body,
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

/// A compressed entry payload: stored bytes borrow the caller's buffer, while
/// deflated bytes own the encoder output.
struct ZipPayload<'a> {
    method: u16,
    data: std::borrow::Cow<'a, [u8]>,
}

/// Header fields computed before compression, preserving ZIP failure order.
struct ZipEntryPlan {
    name_len: u16,
    uncompressed_size_bytes: u32,
    crc: u32,
}

fn write_deterministic_zip(entries: &[ArchiveEntry]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut records = Vec::with_capacity(entries.len());

    for entry in entries {
        write_zip_entry(&mut out, &mut records, entry)?;
    }

    write_zip_central_directory(&mut out, &records)?;
    Ok(out)
}

fn write_zip_entry(
    out: &mut Vec<u8>,
    records: &mut Vec<ZipRecord>,
    entry: &ArchiveEntry,
) -> Result<(), String> {
    let (record, payload) =
        zip_entry_record(entry.name.as_str(), &entry.data, entry.compress, out.len())?;
    write_zip_local_header(out, &record, &payload);
    records.push(record);
    Ok(())
}

fn zip_entry_record<'a>(
    name: &str,
    data: &'a [u8],
    compress: bool,
    out_len: usize,
) -> Result<(ZipRecord, ZipPayload<'a>), String> {
    let plan = zip_entry_plan(name, data)?;
    let payload = zip_payload(data, compress)?;
    let record = zip_record(name, plan, &payload, out_len)?;
    Ok((record, payload))
}

fn zip_entry_plan(name: &str, data: &[u8]) -> Result<ZipEntryPlan, String> {
    let name_len = zip_u16(name.len(), "EPUB entry path exceeds u16 length")?;
    let uncompressed_size_bytes = zip_u32(data.len(), "EPUB entry exceeds 4 GiB ZIP limit")?;
    let crc = zip_crc(data);
    Ok(ZipEntryPlan {
        name_len,
        uncompressed_size_bytes,
        crc,
    })
}

fn zip_record(
    name: &str,
    plan: ZipEntryPlan,
    payload: &ZipPayload<'_>,
    out_len: usize,
) -> Result<ZipRecord, String> {
    let compressed_size_bytes = zip_u32(
        payload.data.len(),
        "EPUB compressed entry exceeds 4 GiB ZIP limit",
    )?;
    let local_offset_bytes = zip_u32(out_len, "EPUB archive exceeds 4 GiB ZIP limit")?;
    Ok(ZipRecord {
        name: name.as_bytes().to_vec(),
        name_len: plan.name_len,
        crc: plan.crc,
        compressed_size_bytes,
        uncompressed_size_bytes: plan.uncompressed_size_bytes,
        method: payload.method,
        local_offset_bytes,
    })
}

fn write_zip_local_header(out: &mut Vec<u8>, record: &ZipRecord, payload: &ZipPayload<'_>) {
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
    out.extend_from_slice(payload.data.as_ref());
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

fn stored_payload(data: &[u8]) -> ZipPayload<'_> {
    ZipPayload {
        method: 0,
        data: std::borrow::Cow::Borrowed(data),
    }
}

fn zip_payload(data: &[u8], compress: bool) -> Result<ZipPayload<'_>, String> {
    if !compress {
        return Ok(stored_payload(data));
    }
    let compressed = deflate(data)?;
    if compressed.len() < data.len() {
        Ok(ZipPayload {
            method: 8,
            data: std::borrow::Cow::Owned(compressed),
        })
    } else {
        Ok(stored_payload(data))
    }
}

fn deflate(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::new(6));
    encoder
        .write_all(data)
        .map_err(|error| format!("EPUB deflate error: {error}"))?;
    encoder
        .finish()
        .map_err(|error| format!("EPUB deflate finish error: {error}"))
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
                    IrBlock {
                        kind: IrBlockKind::Paragraph,
                        text: "First paragraph with x < y.".to_owned(),
                    },
                    IrBlock {
                        kind: IrBlockKind::MathBlock,
                        text: "E = mc^2".to_owned(),
                    },
                    IrBlock {
                        kind: IrBlockKind::ListItem,
                        text: "Item one".to_owned(),
                    },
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
        let name_len = usize::from(u16::from_le_bytes([first[26], first[27]]));
        assert_eq!(&first[30..30 + name_len], b"mimetype");
        let data_start = 30 + name_len;
        assert_eq!(
            &first[data_start..data_start + b"application/epub+zip".len()],
            b"application/epub+zip"
        );
    }
}
