//! Desktop visual-system and headless three-pane shell render suites.
//!
//! Gated behind the `desktop-ui` feature so headless `mneme-eval` and
//! `mneme-cli` builds never pull `mneme-desktop`, `iced`, or `vendor/rats`.

use serde::Deserialize;

/// The four panes the shell frame places, in render order.
const SHELL_REGION_COUNT: usize = 4;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ShellExpectation {
    regions: Vec<String>,
    min_region_ink: usize,
    expect_distinct_themes: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TokenExpectation {
    themes: Vec<String>,
    min_text_contrast: f32,
    min_muted_contrast: f32,
    expect_disabled_styles: bool,
}

fn shell_region(name: &str) -> Result<mneme_desktop::design::ShellRegion, String> {
    match name {
        "header" => Ok(mneme_desktop::design::ShellRegion::Header),
        "sidebar" => Ok(mneme_desktop::design::ShellRegion::Sidebar),
        "main" => Ok(mneme_desktop::design::ShellRegion::Main),
        "context" => Ok(mneme_desktop::design::ShellRegion::Context),
        other => Err(format!("fixture names the unknown shell region {other:?}")),
    }
}

fn check_shell(
    shell: &mneme_desktop::design::ShellRender,
    expectation: &ShellExpectation,
) -> Result<(), String> {
    let mut declared = Vec::with_capacity(expectation.regions.len());
    for name in &expectation.regions {
        let region = shell_region(name)?;
        if declared.contains(&region) {
            return Err(format!("the fixture declares the {name} pane twice"));
        }
        for (mode, ink) in [("dark", shell.dark_ink), ("light", shell.light_ink)] {
            let count = ink.get(region);
            if count < expectation.min_region_ink {
                return Err(format!(
                    "the {mode} {} pane holds {count} ink pixels, below the declared floor of {}",
                    region.label(),
                    expectation.min_region_ink
                ));
            }
        }
        declared.push(region);
    }
    if declared.len() != SHELL_REGION_COUNT {
        return Err(format!(
            "the fixture verifies {} panes but the shell places {SHELL_REGION_COUNT}",
            declared.len()
        ));
    }
    if shell.dark_digest.is_empty() || shell.light_digest.is_empty() {
        return Err("the shell rendered an empty content digest".to_owned());
    }
    if expectation.expect_distinct_themes && shell.dark_digest == shell.light_digest {
        return Err("the dark and light shell captures are identical".to_owned());
    }
    Ok(())
}

fn shell_render_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ShellExpectation = super::ui::decode(case)?;
    let shell = mneme_desktop::shell_render_smoke()?;
    check_shell(&shell, &expectation)
}

fn render_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "shell-render-three-panes" => shell_render_case(case),
        other => Err(format!("unknown desktop render acceptance case {other}")),
    }
}

fn theme_mode(name: &str) -> Result<mneme_desktop::design::ThemeMode, String> {
    match name {
        "dark" => Ok(mneme_desktop::design::ThemeMode::Dark),
        "light" => Ok(mneme_desktop::design::ThemeMode::Light),
        other => Err(format!("fixture names the unknown theme {other:?}")),
    }
}

fn token_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: TokenExpectation = super::ui::decode(case)?;
    if expectation.themes.len() != 2 {
        return Err(format!(
            "the fixture declares {} themes but the desktop has dark and light",
            expectation.themes.len()
        ));
    }
    for name in &expectation.themes {
        let mode = theme_mode(name)?;
        let theme = mneme_desktop::design::theme(mode);
        let palette = theme.palette();
        let text = palette.text.relative_contrast(palette.background);
        if text < expectation.min_text_contrast {
            return Err(format!(
                "the {name} primary text contrast is {text}, below the declared floor of {}",
                expectation.min_text_contrast
            ));
        }
        let muted = mneme_desktop::design::muted(&theme).relative_contrast(palette.background);
        if muted < expectation.min_muted_contrast {
            return Err(format!(
                "the {name} muted text contrast is {muted}, below the declared floor of {}",
                expectation.min_muted_contrast
            ));
        }
    }
    if expectation.expect_disabled_styles {
        mneme_desktop::design::token_self_check()?;
    }
    Ok(())
}

fn themed_shell_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ShellExpectation = super::ui::decode(case)?;
    let shell = mneme_desktop::shell_render_smoke()?;
    check_shell(&shell, &expectation)
}

fn visual_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "theme-tokens" => token_case(case),
        "shell-render-both-themes" => themed_shell_case(case),
        other => Err(format!("unknown visual acceptance case {other}")),
    }
}

/// The real three-pane shell rendered headlessly, priced per pane.
pub fn render(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/render", "workspace-interface", render_case)
}

/// The desktop visual system tokens and the themed shell rendering.
pub fn visual(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/visual", "desktop-visual-system", visual_case)
}
