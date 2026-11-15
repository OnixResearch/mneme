//! Acceptance for scoped HTML sites, pinned images, PDFs, and forget barriers.

use serde::Deserialize;

const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAACCAIAAADwyuo0AAAAE0lEQVR4nGP4z8AARGDiPwMyBwBnsgf5Q2OaZwAAAABJRU5ErkJggg==";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NoteFile {
    path: String,
    source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SiteInput {
    notes: Vec<NoteFile>,
    folder: String,
    tag: String,
    outside_label: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ImageInput {
    path: String,
    caption: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PdfInput {
    path: String,
    has_text: String,
    unsupported_character: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ForgottenInput {
    notes: Vec<NoteFile>,
    forgotten_path: String,
    forgotten_text: String,
    kept_text: String,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "offline-folder-pages-link-relatively" => offline_site(case),
        "tag-site-contains-only-tagged-notes" => tagged_site(case),
        "outside-wiki-links-are-plain-text" => outside_link(case),
        "pinned-images-are-copied" => image_site(case),
        "pdf-is-valid-and-reports-limits" => pdf_export(case),
        "forgotten-notes-are-absent" => forgotten_note(case),
        other => Err(format!("unknown export acceptance case {other}")),
    }
}

/// Export and publication behavior over a real folder vault.
pub fn exports(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/export", "export-publish", run_case)
}

fn offline_site(case: &crate::cases::Case) -> Result<(), String> {
    let input: SiteInput = super::ui::decode(case)?;
    let (_temp, _root, vault) = opened(&input.notes)?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let selected = mneme_desktop::preview::export::select(
        &index,
        &mneme_desktop::preview::export::Selection::Folder(input.folder),
    )?;
    let files = mneme_desktop::preview::export::site(&index, &selected, &[])?;
    let output = tempfile::tempdir().map_err(|error| error.to_string())?;
    write_site(output.path(), &files)?;
    let pages = html_pages(output.path(), &files)?;
    if pages.len() != selected.len().saturating_add(1) {
        return Err(
            "the offline site did not write an index and every selected note page".to_owned(),
        );
    }
    for page in pages {
        let html = std::fs::read_to_string(&page).map_err(|error| error.to_string())?;
        for target in local_pages(&html) {
            if !output.path().join(&target).is_file() {
                return Err(format!(
                    "offline page link {target:?} has no exported target"
                ));
            }
        }
        if html.contains("<link rel=\"stylesheet\"") {
            return Err("an HTML page depends on an external stylesheet".to_owned());
        }
    }
    Ok(())
}

fn tagged_site(case: &crate::cases::Case) -> Result<(), String> {
    let input: SiteInput = super::ui::decode(case)?;
    let (_temp, _root, vault) = opened(&input.notes)?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let selected = mneme_desktop::preview::export::select(
        &index,
        &mneme_desktop::preview::export::Selection::Tag(input.tag),
    )?;
    let files = mneme_desktop::preview::export::site(&index, &selected, &[])?;
    let pages = files
        .iter()
        .filter(|file| file.path.ends_with(".html") && file.path != "index.html")
        .count();
    if pages != selected.len() || pages != 2 {
        return Err(format!(
            "tag export contains {pages} note pages, selected {selected:?}"
        ));
    }
    if files
        .iter()
        .any(|file| String::from_utf8_lossy(&file.bytes).contains("Secret note body"))
    {
        return Err("the tag site contains an untagged note".to_owned());
    }
    Ok(())
}

fn outside_link(case: &crate::cases::Case) -> Result<(), String> {
    let input: SiteInput = super::ui::decode(case)?;
    let (_temp, _root, vault) = opened(&input.notes)?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let selected = mneme_desktop::preview::export::select(
        &index,
        &mneme_desktop::preview::export::Selection::Folder(input.folder),
    )?;
    let files = mneme_desktop::preview::export::site(&index, &selected, &[])?;
    let pages = files
        .iter()
        .filter(|file| file.path.ends_with(".html") && file.path != "index.html")
        .collect::<Vec<_>>();
    let outside = input.outside_label;
    if !pages
        .iter()
        .any(|file| String::from_utf8_lossy(&file.bytes).contains(&outside))
    {
        return Err("the outside link's visible label is missing".to_owned());
    }
    if pages.iter().any(|file| {
        let html = String::from_utf8_lossy(&file.bytes);
        html.contains(&format!(">{outside}</a>"))
    }) {
        return Err(
            "a wiki link outside the exported set was not reduced to plain text".to_owned(),
        );
    }
    Ok(())
}

fn image_site(case: &crate::cases::Case) -> Result<(), String> {
    let input: ImageInput = super::ui::decode(case)?;
    let (_temp, root, vault) = opened(&[])?;
    let bytes = mneme_core::base64::decode(PNG).map_err(|error| error.to_string())?;
    let mut workspace = vault
        .open_workspace_handle()
        .map_err(|error| error.to_string())?;
    let scope = super::ui::scope()?;
    let pin = import_pinned_image(&mut workspace, &scope, &bytes)?;
    commit_image_note(&vault, &root, &input, pin)?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let documents = mneme_desktop::preview::export::select(
        &index,
        &mneme_desktop::preview::export::Selection::Folder(String::new()),
    )?;
    let pins = mneme_desktop::preview::export::image_pins(&index, &documents)?;
    if !pins.contains(&pin) {
        return Err("the committed note did not retain its pinned image".to_owned());
    }
    let loaded = mneme_doc::images::load(&mut workspace, &scope, pin, Some(index.key().revision))
        .map_err(|error| error.to_string())?;
    let files = mneme_desktop::preview::export::site(
        &index,
        &documents,
        &[mneme_desktop::preview::export::ImageAsset {
            pin: loaded.pin,
            media_type: loaded.media_type,
            bytes: loaded.bytes,
        }],
    )?;
    verify_exported_image(&files, &bytes)
}

fn import_pinned_image(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    bytes: &[u8],
) -> Result<mneme_doc::SourcePin, String> {
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let imported = mneme_doc::images::import(
        workspace,
        mneme_doc::images::ImportRequest {
            actor: "ui-export".to_owned(),
            scope: scope.clone(),
            base,
            key: "ui-export-image".to_owned(),
        },
        bytes,
    )
    .map_err(|error| error.to_string())?;
    Ok(imported.pin)
}

fn commit_image_note(
    vault: &mneme_desktop::notes::Vault,
    root: &std::path::Path,
    input: &ImageInput,
    pin: mneme_doc::SourcePin,
) -> Result<(), String> {
    let source = format!(
        "= Image export\n\nimage::{}[{}]\n",
        mneme_doc::images::target(pin),
        input.caption
    );
    let note_path = root.join(&input.path);
    if let Some(parent) = note_path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::write(&note_path, source).map_err(|error| error.to_string())?;
    vault
        .sync_folder(&mneme_desktop::notes::folder::Scan::empty())
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn verify_exported_image(
    files: &[mneme_desktop::preview::export::SiteFile],
    expected: &[u8],
) -> Result<(), String> {
    let image = files
        .iter()
        .find(|file| file.path.starts_with("images/"))
        .ok_or_else(|| "the site omitted its retained image".to_owned())?;
    let output = tempfile::tempdir().map_err(|error| error.to_string())?;
    write_site(output.path(), files)?;
    let copied =
        std::fs::read(output.path().join(&image.path)).map_err(|error| error.to_string())?;
    if copied != expected {
        return Err("the exported image file differs from the pinned source bytes".to_owned());
    }
    if image.bytes != expected {
        return Err("the copied image differs from the pinned source bytes".to_owned());
    }
    let page = files
        .iter()
        .find(|file| file.path.ends_with(".html") && file.path != "index.html")
        .ok_or_else(|| "the image note page is missing".to_owned())?;
    if !String::from_utf8_lossy(&page.bytes).contains(&image.path) {
        return Err("the note page does not link to its copied image".to_owned());
    }
    Ok(())
}

fn pdf_export(case: &crate::cases::Case) -> Result<(), String> {
    let input: PdfInput = super::ui::decode(case)?;
    let (_temp, _root, vault) = opened(&[NoteFile {
        path: input.path,
        source: format!(
            "# Manual\n\n{} € {}.\n\n- one\n\n```rust\nlet x = 1;\n```\n",
            input.has_text, input.unsupported_character
        ),
    }])?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let note = index
        .notes()
        .next()
        .ok_or_else(|| "the committed PDF note is missing".to_owned())?;
    let pdf = mneme_desktop::preview::export::pdf(&index, note.document)?;
    validate_pdf(&pdf.bytes)?;
    let text = String::from_utf8_lossy(&pdf.bytes);
    if !text.contains(&input.has_text) || !text.contains("let x = 1;") || !text.contains("- one") {
        return Err("the PDF is missing note text, list content, or code".to_owned());
    }
    if !pdf.replacements.iter().any(|(character, count)| {
        *character == input.unsupported_character.chars().next().unwrap_or('\0') && *count > 0
    }) {
        return Err("the unsupported WinAnsi character replacement was not reported".to_owned());
    }
    Ok(())
}

fn forgotten_note(case: &crate::cases::Case) -> Result<(), String> {
    let input: ForgottenInput = super::ui::decode(case)?;
    let (_temp, _root, vault) = opened(&input.notes)?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let forgotten = index
        .notes()
        .find(|note| note.path == input.forgotten_path)
        .map(|note| note.document)
        .ok_or_else(|| "the note to forget was not committed".to_owned())?;
    vault
        .delete_note(forgotten)
        .map_err(|error| error.to_string())?;
    let after = vault.index().map_err(|error| error.to_string())?;
    let documents = mneme_desktop::preview::export::select(
        &after,
        &mneme_desktop::preview::export::Selection::Folder(String::new()),
    )?;
    let files = mneme_desktop::preview::export::site(&after, &documents, &[])?;
    let site = files
        .iter()
        .map(|file| String::from_utf8_lossy(&file.bytes).into_owned())
        .collect::<Vec<_>>()
        .join("\n");
    if site.contains(&input.forgotten_text) || !site.contains(&input.kept_text) {
        return Err("the export included forgotten text or lost the remaining note".to_owned());
    }
    Ok(())
}

fn opened(
    files: &[NoteFile],
) -> Result<
    (
        tempfile::TempDir,
        std::path::PathBuf,
        mneme_desktop::notes::Vault,
    ),
    String,
> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let root = temp.path().join("vault");
    std::fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    for file in files {
        let path = root.join(&file.path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::write(path, &file.source).map_err(|error| error.to_string())?;
    }
    let vault = mneme_desktop::notes::Vault::ensure_folder(&root, "ui-export", super::ui::scope()?)
        .map_err(|error| error.to_string())?;
    let report = vault
        .sync_folder(&mneme_desktop::notes::folder::Scan::empty())
        .map_err(|error| error.to_string())?;
    if !report.failed.is_empty() {
        return Err(format!("folder sync failed: {:?}", report.failed));
    }
    Ok((temp, root, vault))
}

fn write_site(
    output: &std::path::Path,
    files: &[mneme_desktop::preview::export::SiteFile],
) -> Result<(), String> {
    for file in files {
        let path = output.join(&file.path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::write(path, &file.bytes).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn html_pages(
    output: &std::path::Path,
    files: &[mneme_desktop::preview::export::SiteFile],
) -> Result<Vec<std::path::PathBuf>, String> {
    let mut pages = Vec::with_capacity(files.len());
    for file in files.iter().filter(|file| file.path.ends_with(".html")) {
        let path = output.join(&file.path);
        if !path.is_file() {
            return Err(format!("HTML page {} was not written", file.path));
        }
        pages.push(path);
    }
    Ok(pages)
}

fn local_pages(html: &str) -> Vec<String> {
    let mut paths = Vec::with_capacity(html.matches("href=\"").count());
    let mut rest = html;
    while let Some((_, after)) = rest.split_once("href=\"") {
        let Some((href, tail)) = after.split_once('"') else {
            break;
        };
        let path = href.split('#').next().unwrap_or(href);
        if path.ends_with(".html") && !path.contains("://") {
            paths.push(path.to_owned());
        }
        rest = tail;
    }
    paths
}

fn validate_pdf(bytes: &[u8]) -> Result<(), String> {
    if !bytes.starts_with(b"%PDF-1.4\n") {
        return Err("output does not start with the PDF 1.4 header".to_owned());
    }
    let text = String::from_utf8_lossy(bytes);
    let xref = text
        .rsplit_once("startxref\n")
        .and_then(|(_, suffix)| suffix.lines().next())
        .and_then(|offset| offset.parse::<usize>().ok())
        .ok_or_else(|| "PDF startxref is missing or malformed".to_owned())?;
    if !bytes
        .get(xref..)
        .is_some_and(|tail| tail.starts_with(b"xref\n"))
    {
        return Err("PDF startxref does not point to its xref table".to_owned());
    }
    let table_bytes = bytes
        .get(xref..)
        .ok_or_else(|| "PDF xref offset is outside the file".to_owned())?;
    let table = std::str::from_utf8(table_bytes)
        .map_err(|error| format!("PDF xref table is not ASCII: {error}"))?;
    let mut lines = table.lines();
    if lines.next() != Some("xref") {
        return Err("PDF xref table has no header".to_owned());
    }
    let count = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|count| count.parse::<usize>().ok())
        .ok_or_else(|| "PDF xref table has no object count".to_owned())?;
    if lines.next() != Some("0000000000 65535 f ") {
        return Err("PDF xref table has no free object entry".to_owned());
    }
    for id in 1..count {
        let entry = lines
            .next()
            .ok_or_else(|| format!("PDF xref entry {id} is missing"))?;
        let offset = entry
            .split_whitespace()
            .next()
            .and_then(|offset| offset.parse::<usize>().ok())
            .ok_or_else(|| format!("PDF xref entry {id} has no offset"))?;
        let marker = format!("{id} 0 obj\n");
        if !bytes
            .get(offset..offset.saturating_add(marker.len()))
            .is_some_and(|actual| actual == marker.as_bytes())
        {
            return Err(format!(
                "PDF xref entry {id} points to {:?}, expected {marker:?}",
                bytes.get(offset..offset.saturating_add(marker.len()))
            ));
        }
    }
    Ok(())
}
