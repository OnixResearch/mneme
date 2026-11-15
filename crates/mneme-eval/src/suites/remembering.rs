//! Acceptance suite for remembered window settings: the window's settings
//! file survives a restart without touching a workspace, a damaged file is
//! refused and left in place, and the zoom is remembered by its percent.
//!
//! The cases run the desktop library's settings store and zoom levels.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RestartExpectation {
    section: String,
    value: serde_json::Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DamageExpectation {
    /// Damaged file contents, each refused.
    contents: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ZoomExpectation {
    /// Percents that are zoom levels.
    levels: Vec<u16>,
    /// Percents that are not.
    refused: Vec<u16>,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "window-settings-survive-a-restart" => restart_case(case),
        "a-damaged-settings-file-is-refused-and-kept" => damage_case(case),
        "the-zoom-is-remembered-by-percent" => zoom_case(case),
        other => Err(format!("unknown window settings acceptance case {other}")),
    }
}

/// Window settings over the desktop library's store.
pub fn window(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/remember", "keyboard-access", run_case)
}

fn restart_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: RestartExpectation = super::ui::decode(case)?;
    let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut store = mneme_desktop::notes::prefs::Store::window(directory.path())?;
    store.put(&expectation.section, &expectation.value)?;
    let reopened = mneme_desktop::notes::prefs::Store::window(directory.path())?;
    let found: Option<serde_json::Value> = reopened.section(&expectation.section);
    if found.as_ref() != Some(&expectation.value) {
        return Err(format!("the reopened settings hold {found:?}"));
    }
    if !reopened.file().starts_with(directory.path()) {
        return Err(format!(
            "the settings were written to {}",
            reopened.file().display()
        ));
    }
    Ok(())
}

fn damage_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: DamageExpectation = super::ui::decode(case)?;
    for contents in &expectation.contents {
        let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
        let file = directory.path().join("window.json");
        std::fs::write(&file, contents).map_err(|error| error.to_string())?;
        if mneme_desktop::notes::prefs::Store::window(directory.path()).is_ok() {
            return Err(format!("{contents:?} was read as settings"));
        }
        let kept = std::fs::read_to_string(&file).map_err(|error| error.to_string())?;
        if kept != *contents {
            return Err(format!("the damaged file {contents:?} was changed"));
        }
    }
    Ok(())
}

fn zoom_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ZoomExpectation = super::ui::decode(case)?;
    for percent in &expectation.levels {
        let level = mneme_desktop::design::Zoom::of_percent(*percent)
            .ok_or_else(|| format!("{percent}% is not a zoom level"))?;
        if level.percent() != *percent {
            return Err(format!("{percent}% reads back as {}%", level.percent()));
        }
    }
    if let Some(percent) = expectation
        .refused
        .iter()
        .find(|percent| mneme_desktop::design::Zoom::of_percent(**percent).is_some())
    {
        return Err(format!("{percent}% was taken as a zoom level"));
    }
    Ok(())
}
