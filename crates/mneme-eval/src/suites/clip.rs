//! Acceptance coverage for explicit, bounded web-page imports.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Expectation {
    url: Option<String>,
    final_url: Option<String>,
    captured: Option<String>,
    html: Option<String>,
    title: Option<String>,
    content_type: Option<String>,
    status: Option<u16>,
    body_bytes: Option<usize>,
    contains: Vec<String>,
    absent: Vec<String>,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    crate::suites::declared_expectation(case, &case.id)?;
    let expectation: Expectation = super::ui::decode(case)?;
    match case.id.as_str() {
        "article-keeps-headings-links-and-images" => article_case(&expectation),
        "navigation-and-script-are-dropped" => chrome_case(&expectation),
        "source-and-capture-time-are-recorded" => source_case(&expectation),
        "oversized-and-non-html-responses-are-refused" => refusal_case(&expectation),
        "unconfigured-fetcher-does-nothing" => absent_case(),
        other => Err(format!("unknown web clip acceptance case {other}")),
    }
}

/// Bounded web fetching and the reusable pure HTML import path.
pub fn pages(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/clip", "web-clipper", run_case)
}

fn fetch_case(
    expectation: &Expectation,
) -> Result<mneme_desktop::notes::workers::clip::Page, String> {
    let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
    let response = response_json(expectation)?;
    let settings = fake_settings(directory.path(), &response)?;
    let url = expectation
        .url
        .as_deref()
        .ok_or_else(|| "fixture has no request URL".to_owned())?;
    let page = mneme_desktop::notes::workers::clip::fetch(&settings, url)?;
    let request_path = directory.path().join("request.json");
    let request: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&request_path).map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())?;
    if request["url"] != url || request["maxBytes"] != 512 * 1_024 || request["timeoutMs"] != 30_000
    {
        return Err(format!(
            "fetch request omitted URL or fixed limits: {request}"
        ));
    }
    Ok(page)
}

fn response_json(expectation: &Expectation) -> Result<Vec<u8>, String> {
    let final_url = expectation
        .final_url
        .as_deref()
        .ok_or_else(|| "fixture has no final URL".to_owned())?;
    let content_type = expectation
        .content_type
        .as_deref()
        .ok_or_else(|| "fixture has no content type".to_owned())?;
    let body = match expectation.body_bytes {
        Some(length) => "x".repeat(length),
        None => expectation.html.clone().unwrap_or_default(),
    };
    let response = serde_json::json!({
        "status": expectation.status.unwrap_or(200),
        "finalUrl": final_url,
        "contentType": content_type,
        "body": body,
    });
    serde_json::to_vec(&response).map_err(|error| error.to_string())
}

fn fake_settings(
    directory: &std::path::Path,
    response: &[u8],
) -> Result<mneme_desktop::notes::workers::clip::Settings, String> {
    let script = directory.join("fetcher.sh");
    let request = directory.join("request.json");
    let response = std::str::from_utf8(response)
        .map_err(|error| format!("fake response is not UTF-8: {error}"))?
        .replace('\'', "'\\''");
    let script_body = format!(
        "#!/bin/sh\nrequest=\nwhile IFS= read -r line || [ -n \"$line\" ]; do request=$request$line; done\nprintf '%s' \"$request\" > \"$1\"\nprintf '%s' '{response}'\n"
    );
    std::fs::write(&script, script_body).map_err(|error| error.to_string())?;
    let mut permissions = std::fs::metadata(&script)
        .map_err(|error| error.to_string())?
        .permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o700);
    std::fs::set_permissions(&script, permissions).map_err(|error| error.to_string())?;
    let configuration = serde_json::json!({
        "executable": script,
        "args": [request],
    });
    std::fs::write(
        directory.join("web-clipper.json"),
        serde_json::to_vec(&configuration).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    mneme_desktop::notes::workers::clip::Settings::read(directory)?
        .ok_or_else(|| "fake fetcher configuration was not loaded".to_owned())
}

fn article_case(expectation: &Expectation) -> Result<(), String> {
    let page = fetch_case(expectation)?;
    let captured = expectation
        .captured
        .as_deref()
        .ok_or_else(|| "fixture has no capture time".to_owned())?;
    let imported =
        mneme_desktop::notes::workers::clip::import_html(&page.html, &page.final_url, captured)?;
    if imported.title != expectation.title.as_deref().unwrap_or_default() {
        return Err(format!("page title was {:?}", imported.title));
    }
    require_fragments(&imported.source, &expectation.contains, &expectation.absent)
}

fn chrome_case(expectation: &Expectation) -> Result<(), String> {
    let page = fetch_case(expectation)?;
    let article = mneme_notes::linking::web::extract(&page.html, &page.final_url)?;
    require_fragments(
        &article.markdown,
        &expectation.contains,
        &expectation.absent,
    )
}

fn source_case(expectation: &Expectation) -> Result<(), String> {
    let page = fetch_case(expectation)?;
    let captured = expectation
        .captured
        .as_deref()
        .ok_or_else(|| "fixture has no capture time".to_owned())?;
    let imported =
        mneme_desktop::notes::workers::clip::import_html(&page.html, &page.final_url, captured)?;
    let (_temporary, _root, vault) = super::ui::fresh_vault()?;
    let document = commit_import(&vault, &imported)?;
    let notes = vault.notes().map_err(|error| error.to_string())?;
    let controller = opened_controller(&vault, document)?;
    require_imported_note(notes.total, &controller, &imported)?;
    require_source_properties(&controller, &page, captured)?;
    require_fragments(&imported.source, &expectation.contains, &expectation.absent)
}

/// Commit one clipped page as the note its metadata describes.
fn commit_import(
    vault: &mneme_desktop::notes::Vault,
    imported: &mneme_desktop::notes::workers::clip::ImportedSource,
) -> Result<mneme_core::RecordId, String> {
    vault
        .create_note_from_source(mneme_desktop::notes::creation::AuthoredNote {
            title: &imported.title,
            format: mneme_notes::Format::Markdown,
            source: &imported.source,
        })
        .map_err(|error| error.to_string())
}

fn require_imported_note(
    total: usize,
    controller: &mneme_desktop::model::WorkspaceController,
    imported: &mneme_desktop::notes::workers::clip::ImportedSource,
) -> Result<(), String> {
    if total != 1
        || controller.state().title != imported.title
        || controller.draft_source() != imported.source
    {
        return Err("the clipped page was not committed as exactly one titled note".to_owned());
    }
    Ok(())
}

fn require_source_properties(
    controller: &mneme_desktop::model::WorkspaceController,
    page: &mneme_desktop::notes::workers::clip::Page,
    expected_captured: &str,
) -> Result<(), String> {
    let properties = mneme_notes::vault::properties::of_source(
        controller.draft_source(),
        mneme_notes::Format::Markdown,
    );
    let source = mneme_notes::vault::properties::value_of(&properties, "source")
        .map(|property| property.value.as_str());
    let date = mneme_notes::vault::properties::value_of(&properties, "captured")
        .map(|property| property.value.as_str());
    if source != Some(page.final_url.as_str()) || date != Some(expected_captured) {
        return Err(format!(
            "front matter properties are source={source:?}, captured={date:?}"
        ));
    }
    Ok(())
}

fn opened_controller(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
) -> Result<mneme_desktop::model::WorkspaceController, String> {
    vault.open_note(document).map_err(|error| error.to_string())
}

fn refusal_case(expectation: &Expectation) -> Result<(), String> {
    let oversized = fetch_case(expectation).err();
    if !oversized
        .as_deref()
        .is_some_and(|reason| reason.contains("512 KiB"))
    {
        return Err(format!(
            "oversized HTML was not refused with its bound: {oversized:?}"
        ));
    }
    let non_html = Expectation {
        url: expectation.url.clone(),
        final_url: expectation.final_url.clone(),
        captured: None,
        html: Some(String::new()),
        title: None,
        content_type: Some("image/png".to_owned()),
        status: Some(200),
        body_bytes: None,
        contains: Vec::new(),
        absent: Vec::new(),
    };
    let reason = fetch_case(&non_html).err();
    if !reason
        .as_deref()
        .is_some_and(|reason| reason.contains("non-HTML") && reason.contains("image/png"))
    {
        return Err(format!(
            "non-HTML response was not refused with a reason: {reason:?}"
        ));
    }
    Ok(())
}

fn absent_case() -> Result<(), String> {
    let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
    let settings = mneme_desktop::notes::workers::clip::Settings::read(directory.path())?;
    if settings.is_some() || directory.path().join("web-clipper.json").exists() {
        return Err("an absent fetcher was created or treated as configured".to_owned());
    }
    Ok(())
}

fn require_fragments(source: &str, contains: &[String], absent: &[String]) -> Result<(), String> {
    for expected in contains {
        if !source.contains(expected) {
            return Err(format!("expected {expected:?} in extracted source"));
        }
    }
    for unwanted in absent {
        if source.contains(unwanted) {
            return Err(format!("unexpected {unwanted:?} in extracted source"));
        }
    }
    Ok(())
}
