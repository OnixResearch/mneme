//! Acceptance suite for pasting and dropping into notes: how a dropped or
//! copied file is sorted, how a clipboard image is encoded within its bound,
//! where attached images go in a note, and how a note file from outside the
//! vault becomes a note.
//!
//! The cases run the production desktop adapter, the notes core's part
//! insertion and the desktop vault over a real workspace.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct KindExpectation {
    /// Each file name and what it is: `image`, `note` or `other`.
    files: Vec<(String, String)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PixelExpectation {
    width: usize,
    height: usize,
    /// One RGBA pixel repeated over the image.
    pixel: [u8; 4],
    /// Sizes refused before encoding, as width and height.
    refused: Vec<(usize, usize)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Insertion {
    source: String,
    line: usize,
    expected: String,
    start: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PlacementExpectation {
    format: String,
    text: String,
    insertions: Vec<Insertion>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ImportExpectation {
    name: String,
    source: String,
    title: String,
    /// A file name holding bytes that are not UTF-8, which is refused.
    refused: String,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "files-are-sorted-by-kind" => kind_case(case),
        "clipboard-pixels-encode-as-png-within-the-bound" => pixel_case(case),
        "images-go-after-the-part-holding-the-caret" => placement_case(case),
        "a-note-file-from-elsewhere-becomes-a-note" => import_case(case),
        other => Err(format!("unknown paste and drop acceptance case {other}")),
    }
}

/// Pasting and dropping over the production adapter, core and vault.
pub fn files(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/attach", "paste-and-drop", run_case)
}

fn kind_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: KindExpectation = super::ui::decode(case)?;
    for (name, expected) in &expectation.files {
        let found =
            match mneme_desktop::notes::intake::transfer::classify(std::path::Path::new(name)) {
                mneme_desktop::notes::intake::transfer::Dropped::Image => "image",
                mneme_desktop::notes::intake::transfer::Dropped::Note => "note",
                mneme_desktop::notes::intake::transfer::Dropped::Other => "other",
            };
        if found != expected {
            return Err(format!("{name} was sorted as {found}"));
        }
    }
    Ok(())
}

fn pixel_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: PixelExpectation = super::ui::decode(case)?;
    let pixels = expectation.width * expectation.height;
    let rgba: Vec<u8> = expectation.pixel.repeat(pixels);
    let png =
        mneme_desktop::notes::intake::transfer::png(expectation.width, expectation.height, &rgba)?;
    let decoded = mneme_doc::images::decode(&png).map_err(|error| error.to_string())?;
    let expected = (
        u32::try_from(expectation.width).map_err(|error| error.to_string())?,
        u32::try_from(expectation.height).map_err(|error| error.to_string())?,
    );
    if (decoded.width, decoded.height) != expected || decoded.media_type != "image/png" {
        return Err(format!(
            "the encoded image reads as {} {}x{}",
            decoded.media_type, decoded.width, decoded.height
        ));
    }
    for (width, height) in &expectation.refused {
        if mneme_desktop::notes::intake::transfer::png(*width, *height, &[]).is_ok() {
            return Err(format!("a {width}x{height} image was encoded"));
        }
    }
    Ok(())
}

fn placement_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: PlacementExpectation = super::ui::decode(case)?;
    let format = match expectation.format.as_str() {
        "markdown" => mneme_notes::Format::Markdown,
        "asciidoc" => mneme_notes::Format::AsciiDoc,
        other => return Err(format!("unknown note format {other}")),
    };
    for insertion in &expectation.insertions {
        let (source, start) = mneme_notes::editing::outline::insert_part(
            &insertion.source,
            format,
            insertion.line,
            &expectation.text,
        );
        if source != insertion.expected || start != insertion.start {
            return Err(format!(
                "inserting at line {} of {:?} gave {source:?} at line {start}",
                insertion.line, insertion.source
            ));
        }
    }
    Ok(())
}

fn import_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ImportExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let outside = tempfile::tempdir().map_err(|error| error.to_string())?;
    let path = outside.path().join(&expectation.name);
    std::fs::write(&path, &expectation.source).map_err(|error| error.to_string())?;
    let document = vault
        .import_note(&path)
        .map_err(|error| error.to_string())?;
    let controller = vault
        .open_note(document)
        .map_err(|error| error.to_string())?;
    let state = controller.state();
    if state.title != expectation.title || state.source != expectation.source {
        return Err(format!(
            "the note is titled {:?} and holds {:?}",
            state.title, state.source
        ));
    }
    let refused = outside.path().join(&expectation.refused);
    std::fs::write(&refused, [0xff, 0xfe, 0x00]).map_err(|error| error.to_string())?;
    if vault.import_note(&refused).is_ok() {
        return Err("a file that is not UTF-8 text was imported".to_owned());
    }
    Ok(())
}
