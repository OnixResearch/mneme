//! Acceptance suite for theme files: a file restyles the mode it gives and
//! leaves the other mode as Mneme draws it, and a file that breaks a contrast
//! rule, writes a color wrongly or is not a theme file is refused with the
//! reason.
//!
//! The cases run the desktop library's theme file reader and its contrast
//! rules, the same ones the built-in themes are held to.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RestyleExpectation {
    theme: serde_json::Value,
    /// The mode the file gives, `dark` or `light`.
    mode: String,
    /// The background that mode draws with, `#rrggbb`.
    background: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RefusalExpectation {
    /// Each file and a part of the reason it is refused with.
    files: Vec<(serde_json::Value, String)>,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "a-theme-file-restyles-its-mode-only" => restyle_case(case),
        "a-broken-theme-file-is-refused-with-the-reason" => refusal_case(case),
        other => Err(format!("unknown theme file acceptance case {other}")),
    }
}

/// Theme files over the desktop library.
pub fn files(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/themes", "theme-files", run_case)
}

fn restyle_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: RestyleExpectation = super::ui::decode(case)?;
    let palettes = mneme_desktop::design::Palettes::parse(&expectation.theme.to_string())?;
    let (given, other) = match expectation.mode.as_str() {
        "dark" => (
            mneme_desktop::design::ThemeMode::Dark,
            mneme_desktop::design::ThemeMode::Light,
        ),
        "light" => (
            mneme_desktop::design::ThemeMode::Light,
            mneme_desktop::design::ThemeMode::Dark,
        ),
        mode => return Err(format!("unknown mode {mode}")),
    };
    let background = palettes.theme(given).palette().background;
    let [red, green, blue, _] = background.into_rgba8();
    let found = format!("#{red:02x}{green:02x}{blue:02x}");
    if found != expectation.background {
        return Err(format!("the {} mode draws on {found}", expectation.mode));
    }
    if palettes.theme(other).palette() != mneme_desktop::design::theme(other).palette() {
        return Err("the mode the file leaves out changed".to_owned());
    }
    Ok(())
}

fn refusal_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: RefusalExpectation = super::ui::decode(case)?;
    for (theme, reason) in &expectation.files {
        match mneme_desktop::design::Palettes::parse(&theme.to_string()) {
            Ok(_) => return Err(format!("{theme} was accepted")),
            Err(error) if error.contains(reason.as_str()) => {}
            Err(error) => return Err(format!("{theme} was refused for {error:?}")),
        }
    }
    Ok(())
}
