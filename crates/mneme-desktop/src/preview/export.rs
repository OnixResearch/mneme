//! Static export from one committed, scope-bound note index.
//!
//! This module has no filesystem effects. Its inputs are the same bounded
//! parsed note subset as the reading view, plus image bytes already loaded
//! under the index's scope and revision.
#![forbid(unsafe_code)]

mod html;
mod pdf;

/// Which committed notes a static site contains.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    Note(mneme_core::RecordId),
    /// Empty means the whole vault; otherwise include descendants of this path.
    Folder(String),
    /// A tag name, optionally with its leading `#`.
    Tag(String),
}

/// A retained image loaded for one exact source pin and vault scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageAsset {
    pub pin: mneme_doc::SourcePin,
    pub media_type: &'static str,
    pub bytes: Vec<u8>,
}

/// One relative path and its complete file bytes in an exported site.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// A PDF plus truthful notices about content the minimal writer cannot encode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfDocument {
    pub bytes: Vec<u8>,
    /// Distinct source characters outside WinAnsi, with their replacement count.
    #[allow(unknown_lints, usize_in_public_api)] // bounded replacement counts
    pub replacements: Vec<(char, usize)>,
    /// Number of parsed pinned image blocks represented by omission notices.
    #[allow(unknown_lints, usize_in_public_api)] // bounded parsed image blocks
    pub omitted_images: usize,
    /// Number of pinned audio references represented by omission notices.
    #[allow(unknown_lints, usize_in_public_api)] // bounded parsed audio blocks
    pub omitted_audio: usize,
    /// Number of retained page originals represented by omission notices.
    #[allow(unknown_lints, usize_in_public_api)] // bounded parsed page blocks
    pub omitted_pages: usize,
    /// Editable ink is not replaced by a raster in a document export.
    #[allow(unknown_lints, usize_in_public_api)] // bounded parsed ink blocks
    pub omitted_ink: usize,
    /// Number of dynamic vault-view blocks represented by omission notices.
    #[allow(unknown_lints, usize_in_public_api)] // bounded parsed view blocks
    pub omitted_views: usize,
}

/// Return selected note IDs in the index's stable listing order.
pub fn select(
    index: &mneme_notes::vault::NoteIndex,
    selection: &Selection,
) -> Result<Vec<mneme_core::RecordId>, String> {
    let notes: Vec<&mneme_notes::vault::NoteSummary> = match selection {
        Selection::Note(document) => vec![
            index
                .note(*document)
                .ok_or_else(|| "the note is unavailable in this vault scope".to_owned())?,
        ],
        Selection::Folder(folder) => {
            let folder = folder.trim().trim_matches('/');
            let prefix = if folder.is_empty() {
                String::new()
            } else {
                format!("{folder}/")
            };
            index
                .notes()
                .filter(|note| folder.is_empty() || note.path.starts_with(&prefix))
                .collect()
        }
        Selection::Tag(tag) => index.tagged(tag),
    };
    let mut documents = Vec::with_capacity(notes.len());
    for note in notes {
        committed_source(index, note.document)?;
        documents.push(note.document);
    }
    Ok(documents)
}

/// Collect the exact pinned images used by selected committed sources.
pub fn image_pins(
    index: &mneme_notes::vault::NoteIndex,
    documents: &[mneme_core::RecordId],
) -> Result<std::collections::BTreeSet<mneme_doc::SourcePin>, String> {
    let mut pins = std::collections::BTreeSet::new();
    for document in documents {
        let (note, source) = committed_source(index, *document)?;
        let format = mneme_notes::Format::of_path(&note.path);
        for block in crate::preview::parse_in(format, source) {
            if let crate::preview::Block::Image { pin: Some(pin), .. } = block {
                pins.insert(pin);
            }
        }
    }
    Ok(pins)
}

/// Render a self-contained HTML site for the selected notes.
pub fn site(
    index: &mneme_notes::vault::NoteIndex,
    documents: &[mneme_core::RecordId],
    images: &[ImageAsset],
) -> Result<Vec<SiteFile>, String> {
    html::render(index, documents, images)
}

/// Render one committed note as a bounded PDF 1.4 document.
pub fn pdf(
    index: &mneme_notes::vault::NoteIndex,
    document: mneme_core::RecordId,
) -> Result<PdfDocument, String> {
    let (note, source) = committed_source(index, document)?;
    let format = mneme_notes::Format::of_path(&note.path);
    pdf::render(&note.title, format, source)
}

/// Require a readable source that belongs to this exact authorized index.
fn committed_source(
    index: &mneme_notes::vault::NoteIndex,
    document: mneme_core::RecordId,
) -> Result<(&mneme_notes::vault::NoteSummary, &str), String> {
    let note = index
        .note(document)
        .ok_or_else(|| "the note is unavailable in this vault scope".to_owned())?;
    let source = index.source(document).ok_or_else(|| {
        format!(
            "committed source for {} is unavailable or exceeds the index bound",
            note.title
        )
    })?;
    if source.len() > crate::preview::PREVIEW_SOURCE_LIMIT {
        return Err(format!(
            "committed source for {} exceeds the export bound",
            note.title
        ));
    }
    Ok((note, source))
}

#[cfg(test)]
mod tests {
    fn catalog(notes: &[(&str, &str, &str, u8)]) -> mneme_notes::vault::NoteIndex {
        mneme_notes::vault::NoteIndex::build(mneme_notes::ports::Catalog {
            key: mneme_notes::ports::CatalogKey {
                revision: mneme_core::WorkspaceRevisionId::from_bytes([9; 16]),
                generation: 1,
                scope: mneme_core::ScopeId::new(mneme_core::ScopeClass::User, "default")
                    .expect("scope"),
            },
            notes: notes
                .iter()
                .map(
                    |(title, path, source, id)| mneme_notes::ports::CatalogNote {
                        document: mneme_core::RecordId::from_bytes([*id; 16]),
                        title: (*title).to_owned(),
                        path: Some((*path).to_owned()),
                        text: mneme_notes::ports::NoteText::Text((*source).to_owned()),
                        has_draft: false,
                        recognized: Vec::new(),
                    },
                )
                .collect(),
        })
    }

    #[test]
    fn site_rewrites_inside_links_and_leaves_outside_links_as_text() {
        let index = catalog(&[
            (
                "Alpha",
                "public/alpha.md",
                "Next [[Beta|next]]. Private [[Secret|secret]].",
                1,
            ),
            ("Beta", "public/beta.md", "Back [[Alpha]].", 2),
            ("Secret", "private/secret.md", "Do not publish.", 3),
        ]);
        let selected = super::select(&index, &super::Selection::Folder("public".to_owned()))
            .expect("folder selection");
        let files = super::site(&index, &selected, &[]).expect("site");
        let paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths.len(), 3, "index and the two selected notes only");
        let beta_id = mneme_core::RecordId::from_bytes([2; 16]);
        let alpha_file = files
            .iter()
            .find(|file| file.path.starts_with("alpha-"))
            .expect("alpha page");
        let beta_page = format!("beta-{}.html", beta_id.to_hex());
        let alpha = String::from_utf8(alpha_file.bytes.clone()).expect("HTML text");
        assert!(alpha.contains(&format!("href=\"{beta_page}\"")));
        assert!(alpha.contains(">next</a>"));
        assert!(alpha.contains("Private secret."));
        assert!(!alpha.contains(">secret</a>"));
        assert!(
            !paths
                .iter()
                .any(|path| path.contains(&mneme_core::RecordId::from_bytes([3; 16]).to_hex()))
        );
        assert!(alpha.contains("<style>"), "each note page has embedded CSS");
        assert!(
            alpha.contains("href=\"beta-"),
            "links are relative to this page"
        );
    }

    #[test]
    fn site_copies_pinned_images_beside_its_pages() {
        let pin = mneme_doc::SourcePin {
            source: mneme_core::RecordId::from_bytes([4; 16]),
            revision: mneme_core::RevisionId::from_bytes([5; 16]),
        };
        let target = mneme_doc::images::target(pin);
        let index = catalog(&[("Chart", "chart.adoc", &format!("image::{target}[chart]"), 4)]);
        let selected = super::select(&index, &super::Selection::Folder(String::new()))
            .expect("folder selection");
        let bytes = b"pinned image bytes".to_vec();
        let files = super::site(
            &index,
            &selected,
            &[super::ImageAsset {
                pin,
                media_type: "image/png",
                bytes: bytes.clone(),
            }],
        )
        .expect("site");
        let image = files
            .iter()
            .find(|file| file.path.starts_with("images/"))
            .expect("copied image");
        assert_eq!(image.bytes, bytes);
        let page = files
            .iter()
            .find(|file| file.path.ends_with(".html") && file.path != "index.html")
            .expect("note page");
        let html = String::from_utf8(page.bytes.clone()).expect("HTML text");
        assert!(html.contains(&image.path));
    }

    #[test]
    fn an_audio_memo_is_named_as_not_exported_rather_than_a_missing_image() {
        let target = mneme_notes::linking::media::target(
            mneme_notes::linking::media::Medium::Audio,
            mneme_core::SourcePin::new(
                mneme_core::RecordId::from_bytes([6; 16]),
                mneme_core::RevisionId::from_bytes([7; 16]),
            ),
        );
        let source = format!("# Standup\n\n![Standup memo]({target})\n");
        let index = catalog(&[("Standup", "standup.md", &source, 6)]);
        let selected = super::select(&index, &super::Selection::Folder(String::new()))
            .expect("folder selection");
        let files = super::site(&index, &selected, &[]).expect("site");
        let page = files
            .iter()
            .find(|file| file.path.ends_with(".html") && file.path != "index.html")
            .expect("note page");
        let html = String::from_utf8(page.bytes.clone()).expect("HTML text");
        assert!(html.contains("Audio not exported: Standup memo"), "{html}");
        assert!(!html.contains("Image unavailable"), "{html}");
        assert!(!files.iter().any(|file| file.path.starts_with("images/")));
        let pdf = super::pdf(&index, mneme_core::RecordId::from_bytes([6; 16])).expect("pdf");
        assert_eq!((pdf.omitted_audio, pdf.omitted_images), (1, 0));
    }

    #[test]
    fn retained_pages_are_named_as_not_exported_and_point_to_their_original() {
        let target = mneme_notes::linking::media::target(
            mneme_notes::linking::media::Medium::Pages,
            mneme_core::SourcePin::new(
                mneme_core::RecordId::from_bytes([8; 16]),
                mneme_core::RevisionId::from_bytes([9; 16]),
            ),
        );
        let source = format!("# Field notes\n\n![Field notebook]({target})\n");
        let index = catalog(&[("Field notes", "field.md", &source, 8)]);
        let selected = super::select(&index, &super::Selection::Folder(String::new()))
            .expect("folder selection");
        let files = super::site(&index, &selected, &[]).expect("site");
        let page = files
            .iter()
            .find(|file| file.path.ends_with(".html") && file.path != "index.html")
            .expect("note page");
        let html = String::from_utf8(page.bytes.clone()).expect("HTML text");
        assert!(
            html.contains(
                "Retained pages not exported: Field notebook. Export the exact original from Media."
            ),
            "{html}"
        );
        assert!(!html.contains("Image unavailable"), "{html}");
        assert!(!files.iter().any(|file| file.path.starts_with("images/")));
        let pdf = super::pdf(&index, mneme_core::RecordId::from_bytes([8; 16])).expect("pdf");
        assert_eq!(
            (pdf.omitted_pages, pdf.omitted_images, pdf.omitted_audio),
            (1, 0, 0)
        );
    }

    #[test]
    fn site_keeps_math_diagrams_and_footnotes_readable() {
        let index = catalog(&[(
            "Paper",
            "paper.md",
            "Claim [^one] with $x^2$.\n\n[^one]: The source.\n\n```mermaid\nflowchart TD\nA --> B\n```\n",
            7,
        )]);
        let selected = super::select(&index, &super::Selection::Folder(String::new()))
            .expect("folder selection");
        let files = super::site(&index, &selected, &[]).expect("site");
        let page = files
            .iter()
            .find(|file| file.path.starts_with("paper-"))
            .expect("note page");
        let html = String::from_utf8(page.bytes.clone()).expect("HTML text");
        assert!(
            html.contains("<sup><a href=\"#fn-1\">1</a></sup>"),
            "{html}"
        );
        assert!(html.contains("<li id=\"fn-1\" value=\"1\">The source.</li>"));
        assert!(html.contains("<code class=\"math\">$x^2$</code>"));
        assert!(html.contains("<pre class=\"diagram\">flowchart TD\nA --&gt; B</pre>"));
        let document = mneme_core::RecordId::from_bytes([7; 16]);
        let pdf = super::pdf(&index, document).expect("PDF");
        let text = String::from_utf8_lossy(&pdf.bytes);
        assert!(text.contains("Claim [1] with $x^2$."));
        assert!(text.contains("1. The source."));
        assert!(text.contains("flowchart TD"));
    }

    #[test]
    fn pdf_is_valid_pdf_14_with_text_fonts_and_reported_substitutions() {
        let index = catalog(&[(
            "Manual",
            "manual.md",
            "# Heading\n\nText € and 🚀.\n\n- one\n\n```rust\nlet x = 1;\n```",
            6,
        )]);
        let document = mneme_core::RecordId::from_bytes([6; 16]);
        let pdf = super::pdf(&index, document).expect("PDF");
        assert!(pdf.bytes.starts_with(b"%PDF-1.4\n"));
        assert_eq!(
            pdf.replacements,
            vec![("🚀".chars().next().expect("rocket"), 1)]
        );
        let text = String::from_utf8_lossy(&pdf.bytes);
        assert!(text.contains("/BaseFont /Helvetica "));
        assert!(text.contains("/BaseFont /Helvetica-Bold "));
        assert!(text.contains("/BaseFont /Courier "));
        assert!(text.contains("Heading"));
        assert!(text.contains("Text \\200 and ?."));
        assert!(text.contains("- one"));
        assert!(text.contains("let x = 1;"));
        let xref = text
            .rsplit_once("startxref\n")
            .and_then(|(_, value)| value.lines().next())
            .and_then(|value| value.parse::<usize>().ok())
            .expect("xref offset");
        assert_eq!(&pdf.bytes[xref..xref.saturating_add(4)], b"xref");
        assert!(text.contains("/WinAnsiEncoding"));
    }
}
