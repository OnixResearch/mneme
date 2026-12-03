use super::*;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Article {
    html: String,
    url: String,
    captured: String,
    quote: String,
}

pub(super) fn select(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    view: &str,
    generation: u64,
    range: std::ops::Range<usize>,
) -> Result<mneme_desktop::model::research::passage::Selection, String> {
    let workspace = vault.open_workspace_handle().map_err(text)?;
    vault
        .select_passage(&mneme_desktop::model::research::Select {
            document: document.to_hex(),
            view: view.to_owned(),
            view_generation: generation,
            workspace_revision: workspace.current_revision().map_err(text)?.to_hex(),
            generation: workspace.eligibility_generation().map_err(text)?,
            start: range.start as u64,
            end: range.end as u64,
        })
        .map_err(text)
}

fn article(
    vault: &mneme_desktop::notes::Vault,
    data: &Article,
) -> Result<(mneme_core::RecordId, String), String> {
    let imported =
        mneme_desktop::notes::workers::clip::import_html(&data.html, &data.url, &data.captured)?;
    let document = vault
        .create_note_from_source(mneme_desktop::notes::creation::AuthoredNote {
            title: &imported.title,
            format: mneme_notes::Format::Markdown,
            source: &imported.source,
        })
        .map_err(text)?;
    Ok((document, imported.source))
}

pub(super) fn restart(case: &crate::cases::Case) -> Result<(), String> {
    let data: Article = super::super::ui::decode(case)?;
    let (_temp, root, vault) = super::super::ui::fresh_vault()?;
    let (doc, source) = article(&vault, &data)?;
    let saved = save(&vault, investigation())?;
    let (selection, start) = second_selection(&vault, doc, &source, &data)?;
    let citation = attach_twice(&vault, &saved.id, &selection)?;
    replace_and_rename(&vault, doc)?;
    drop(vault);
    let reopened_vault =
        mneme_desktop::notes::Vault::open(&root, "ui-eval", super::super::ui::scope()?);
    verify_reopened_passage(&reopened_vault, &citation, &data, &source, start)?;
    verify_investigation_citation(&reopened_vault, &saved.id, citation)
}

fn second_selection(
    vault: &mneme_desktop::notes::Vault,
    doc: mneme_core::RecordId,
    source: &str,
    data: &Article,
) -> Result<(mneme_desktop::model::research::passage::Selection, usize), String> {
    let start = source
        .match_indices(&data.quote)
        .nth(1)
        .ok_or("fixture must select a repeated second quotation")?
        .0;
    let end = start
        .checked_add(data.quote.len())
        .ok_or("quotation range overflowed")?;
    let selection = select(vault, doc, "source-view", 7, start..end)?;
    Ok((selection, start))
}

fn attach_twice(
    vault: &mneme_desktop::notes::Vault,
    investigation: &str,
    selection: &mneme_desktop::model::research::passage::Selection,
) -> Result<mneme_desktop::model::research::passage::Citation, String> {
    let edit = vault
        .prepare_research(Some(investigation), None)
        .map_err(text)?;
    let quotation = support_quotation();
    let attached = vault
        .attach_passage(&edit, selection, ("source-view", 7), quotation)
        .map_err(text)?;
    let replay = vault
        .attach_passage(&edit, selection, ("source-view", 7), quotation)
        .map_err(text)?;
    if attached.workspace_revision != replay.workspace_revision {
        return Err("attachment replay duplicated a commit".to_owned());
    }
    mneme_desktop::model::research::passage::Citation::from_uri(&selection.citation.uri())
}

const fn support_quotation() -> mneme_desktop::model::research::PassageUse<'static> {
    mneme_desktop::model::research::PassageUse {
        target: "keep",
        interpretation: "A quotation, not accepted empirical support",
        relation: mneme_desktop::model::research::Relation::Support,
    }
}

fn replace_and_rename(
    vault: &mneme_desktop::notes::Vault,
    doc: mneme_core::RecordId,
) -> Result<(), String> {
    let mut controller = vault.open_note(doc).map_err(text)?;
    controller
        .set_draft("# Changed current note\n\nDifferent newest bytes.\n")
        .map_err(text)?;
    controller.save_draft().map_err(text)?;
    vault
        .rename_note(
            doc,
            mneme_desktop::notes::creation::RenameRequest {
                title: "Renamed capture",
                path: "renamed-capture.md",
            },
        )
        .map_err(text)?;
    drop(controller);
    Ok(())
}

fn verify_reopened_passage(
    vault: &mneme_desktop::notes::Vault,
    citation: &mneme_desktop::model::research::passage::Citation,
    data: &Article,
    source: &str,
    start: usize,
) -> Result<(), String> {
    let opened = vault.open_passage(citation).map_err(text)?;
    let is_original = opened.source == source
        && opened.quote == data.quote
        && opened.source_url.as_deref() == Some(data.url.as_str())
        && opened.captured.as_deref() == Some(data.captured.as_str())
        && opened.citation.start == u64::try_from(start).map_err(text)?;
    if !is_original {
        return Err(
            "restart/edit/rename redirected the citation or lost capture metadata".to_owned(),
        );
    }
    Ok(())
}

fn verify_investigation_citation(
    vault: &mneme_desktop::notes::Vault,
    id: &str,
    citation: mneme_desktop::model::research::passage::Citation,
) -> Result<(), String> {
    let current = projection(vault, id, 32)?;
    if current
        .data
        .passages
        .first()
        .is_none_or(|passage| passage.citation != citation)
    {
        return Err("investigation lost its exact passage identity".to_owned());
    }
    verify_changed_range_is_refused(vault, citation)
}

fn verify_changed_range_is_refused(
    vault: &mneme_desktop::notes::Vault,
    mut mismatched: mneme_desktop::model::research::passage::Citation,
) -> Result<(), String> {
    mismatched.start = mismatched
        .start
        .checked_sub(1)
        .ok_or("repeated passage starts at zero")?;
    if vault.open_passage(&mismatched).is_ok() {
        return Err("changed range retained a mismatched quote digest".to_owned());
    }
    Ok(())
}

pub(super) fn fences(case: &crate::cases::Case) -> Result<(), String> {
    let data: Article = super::super::ui::decode(case)?;
    let (_temp, root, vault) = super::super::ui::fresh_vault()?;
    let (doc, source) = article(&vault, &data)?;
    let saved = save(&vault, investigation())?;
    let first = source.find(&data.quote).ok_or("quotation absent")?;
    let second = source
        .match_indices(&data.quote)
        .nth(1)
        .ok_or("second quotation absent")?
        .0;
    let left = select(&vault, doc, "left", 2, first..first + data.quote.len())?;
    let right = select(&vault, doc, "right", 9, second..second + data.quote.len())?;
    if left.citation.start == right.citation.start {
        return Err("two views lost their independent source selections".to_owned());
    }
    require_refusal(vault.copy_passage(&left, "right", 9), "stale view")?;
    require_refusal(vault.copy_passage(&left, "left", 3), "stale view")?;
    let edit = vault
        .prepare_research(Some(&saved.id), None)
        .map_err(text)?;
    let organization = mneme_desktop::model::research::PassageUse {
        target: "investigation",
        interpretation: "",
        relation: mneme_desktop::model::research::Relation::Organization,
    };
    let attached = vault
        .attach_passage(&edit, &right, ("right", 9), organization)
        .map_err(text)?;
    require_refusal(vault.copy_passage(&left, "left", 2), "projection changed")?;
    let denied =
        mneme_desktop::notes::Vault::open(&root, "ui-eval", super::super::ui::other_scope()?);
    if denied.open_passage(&right.citation).is_ok()
        || denied.export_citation(&right.citation).is_ok()
    {
        return Err("citation export bypassed current scope".to_owned());
    }
    let captured_revision =
        mneme_core::WorkspaceRevisionId::from_hex(&attached.workspace_revision).map_err(text)?;
    vault.delete_note(doc).map_err(text)?;
    if vault.open_passage(&right.citation).is_ok()
        || vault.export_citation(&right.citation).is_ok()
        || vault
            .research_projection(
                mneme_core::RecordId::from_hex(&saved.id).map_err(text)?,
                Some(captured_revision),
                32,
            )
            .is_ok()
    {
        return Err("historical/cached navigation resurrected forgotten material".to_owned());
    }
    Ok(())
}

pub(super) fn maps(case: &crate::cases::Case) -> Result<(), String> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        source: String,
        quote: String,
    }
    let input: Input = super::super::ui::decode(case)?;
    let second = input
        .source
        .match_indices(&input.quote)
        .nth(1)
        .ok_or("second UTF-8 quotation absent")?
        .0;
    let map = mneme_desktop::model::research::passage::SourceMap::identity(&input.source)?;
    if map.source_range(&input.source, second..second + input.quote.len())?
        != (second..second + input.quote.len())
    {
        return Err("repeated quotation was found by text instead of coordinates".to_owned());
    }
    if map
        .source_range(&input.source, second + 1..second + 2)
        .is_ok()
    {
        return Err("non-UTF-8 byte selection was accepted".to_owned());
    }
    let code_start = input.source.find("```rust").ok_or("fixture lacks code")?;
    let code = &input.source[code_start..];
    let part = mneme_desktop::model::research::passage::SourceMap::part(
        &input.source,
        code_start..input.source.len(),
        code,
    )?;
    if part.source_range(&input.source, 0..code.len())? != (code_start..input.source.len()) {
        return Err("code/line wrapping changed exact source coordinates".to_owned());
    }
    let markdown = "**é** and é";
    let rendered = "é and é";
    let checked = mneme_desktop::model::research::passage::SourceMap::checked(
        markdown,
        rendered.to_owned(),
        vec![
            mneme_desktop::model::research::passage::Run {
                displayed: 0..2,
                source: 2..4,
            },
            mneme_desktop::model::research::passage::Run {
                displayed: 2..9,
                source: 6..13,
            },
        ],
    )?;
    if checked.source_range(markdown, 0..2)? != (2..4)
        || checked.source_range(markdown, 7..9)? != (11..13)
    {
        return Err("rendered repeated Unicode spans mapped ambiguously".to_owned());
    }
    if checked.source_range(markdown, 0..9).is_ok() {
        return Err("noncontiguous markup mapping guessed a passage".to_owned());
    }
    if map.source_range("changed", 0..2).is_ok()
        || mneme_desktop::model::research::passage::SourceMap::part(markdown, 0..2, "é").is_ok()
    {
        return Err("stale or unavailable map passed byte checks".to_owned());
    }
    Ok(())
}
