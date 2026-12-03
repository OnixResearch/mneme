//! Acceptance suite for link hover cards: what a card shows for a link, a
//! section link and a note, that it holds committed text and is bounded, why
//! a card shows no note, and which links have cards.
//!
//! The cases build real notes in a workspace and run the desktop library's
//! card lookups over the vault's note index.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NoteSource {
    title: String,
    source: String,
    /// A title and path the note is renamed to after it is saved.
    renamed: Option<(String, String)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SectionExpectation {
    notes: Vec<NoteSource>,
    target: String,
    title: String,
    /// Text the card shows.
    shown: Vec<String>,
    /// Text of the note outside the linked section, which the card leaves out.
    hidden: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BoundExpectation {
    title: String,
    paragraphs: usize,
    /// A change left as an unsaved draft, which the card does not show.
    draft: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GapExpectation {
    notes: Vec<NoteSource>,
    /// Each target and the reason its card gives.
    targets: Vec<(String, String)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LinkExpectation {
    paragraph: String,
    /// Targets with a card.
    carded: Vec<String>,
    /// Link targets without one.
    plain: Vec<String>,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "a-link-card-shows-the-linked-section" => section_case(case),
        "a-card-shows-the-committed-start-of-the-note" => bound_case(case),
        "a-card-without-a-note-says-why" => gap_case(case),
        "only-wiki-links-have-cards" => link_case(case),
        other => Err(format!("unknown hover card acceptance case {other}")),
    }
}

/// Hover cards over the desktop library and a real vault.
pub fn cards(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/glance", "hover-preview", run_case)
}

/// Commit each note and return the vault's note index.
fn indexed(
    vault: &mneme_desktop::notes::Vault,
    notes: &[NoteSource],
) -> Result<(Vec<mneme_core::RecordId>, mneme_notes::vault::NoteIndex), String> {
    let mut documents = Vec::with_capacity(notes.len());
    for note in notes {
        documents.push(seed_note(vault, note)?);
    }
    let index = vault.index().map_err(|error| error.to_string())?;
    Ok((documents, index))
}

fn seed_note(
    vault: &mneme_desktop::notes::Vault,
    note: &NoteSource,
) -> Result<mneme_core::RecordId, String> {
    let document = vault
        .create_note(&note.title, mneme_notes::Format::Markdown)
        .map_err(|error| error.to_string())?;
    let _controller = commit_source(vault, document, &note.source)?;
    if let Some((title, path)) = &note.renamed {
        vault
            .rename_note(
                document,
                mneme_desktop::notes::creation::RenameRequest { title, path },
            )
            .map_err(|error| error.to_string())?;
    }
    Ok(document)
}

fn commit_source(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    source: &str,
) -> Result<mneme_desktop::model::WorkspaceController, String> {
    let mut controller = vault
        .open_note(document)
        .map_err(|error| error.to_string())?;
    controller
        .set_draft(source)
        .map_err(|error| error.to_string())?;
    controller.save_draft().map_err(|error| error.to_string())?;
    Ok(controller)
}

/// The card's title and its blocks written out, or why it shows no note.
fn card_text(
    card: &mneme_desktop::preview::transclusion::Embedded,
) -> Result<(String, String), String> {
    match card {
        mneme_desktop::preview::transclusion::Embedded::Note { title, blocks } => {
            Ok((title.clone(), format!("{blocks:?}")))
        }
        mneme_desktop::preview::transclusion::Embedded::Missing(reason) => {
            Err(format!("the card shows no note: {reason}"))
        }
    }
}

fn section_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: SectionExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let (_, index) = indexed(&vault, &expectation.notes)?;
    let card = mneme_desktop::preview::transclusion::glimpse(&index, &expectation.target);
    let (title, blocks) = card_text(&card)?;
    if title != expectation.title {
        return Err(format!("the card is titled {title:?}"));
    }
    if let Some(missing) = expectation
        .shown
        .iter()
        .find(|text| !blocks.contains(text.as_str()))
    {
        return Err(format!("the card leaves out {missing:?}: {blocks}"));
    }
    if let Some(extra) = expectation
        .hidden
        .iter()
        .find(|text| blocks.contains(text.as_str()))
    {
        return Err(format!(
            "the card shows {extra:?} from outside the section: {blocks}"
        ));
    }
    Ok(())
}

fn bound_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: BoundExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let source: String = (1..=expectation.paragraphs)
        .map(|number| format!("Paragraph {number}.\n\n"))
        .collect();
    let (documents, _) = indexed(
        &vault,
        &[NoteSource {
            title: expectation.title.clone(),
            source,
            renamed: None,
        }],
    )?;
    let document = *documents.first().ok_or("no note was made")?;
    let mut controller = vault
        .open_note(document)
        .map_err(|error| error.to_string())?;
    controller
        .set_draft(&expectation.draft)
        .map_err(|error| error.to_string())?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let card = mneme_desktop::preview::transclusion::glimpse_note(&index, document);
    let (_, blocks) = card_text(&card)?;
    let shown = match &card {
        mneme_desktop::preview::transclusion::Embedded::Note { blocks, .. } => blocks.len(),
        mneme_desktop::preview::transclusion::Embedded::Missing(_) => 0,
    };
    if shown != mneme_desktop::preview::transclusion::CARD_BLOCK_LIMIT {
        return Err(format!("the card shows {shown} blocks"));
    }
    if blocks.contains(&expectation.draft) || !blocks.contains("Paragraph 1.") {
        return Err(format!(
            "the card does not show the committed text: {blocks}"
        ));
    }
    Ok(())
}

fn gap_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: GapExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let (_, index) = indexed(&vault, &expectation.notes)?;
    for (target, reason) in &expectation.targets {
        match mneme_desktop::preview::transclusion::glimpse(&index, target) {
            mneme_desktop::preview::transclusion::Embedded::Missing(found) if found == *reason => {}
            other => return Err(format!("the card for {target:?} is {other:?}")),
        }
    }
    Ok(())
}

fn link_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: LinkExpectation = super::ui::decode(case)?;
    let blocks = mneme_desktop::preview::parse(&expectation.paragraph);
    let block = blocks.first().ok_or("the paragraph parsed to no block")?;
    if !block.has_wiki_link() {
        return Err("the paragraph's wiki links have no card".to_owned());
    }
    if let Some(target) = expectation
        .carded
        .iter()
        .find(|target| !block.links_to(target))
    {
        return Err(format!("the link to {target:?} has no card"));
    }
    if let Some(target) = expectation
        .plain
        .iter()
        .find(|target| block.links_to(target))
    {
        return Err(format!("the link to {target:?} has a card"));
    }
    Ok(())
}
