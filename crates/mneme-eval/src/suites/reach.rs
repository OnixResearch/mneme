//! Acceptance suite for the desktop's reach: interface zoom levels and the
//! window sizes that hold them, readable contrast for every text color in both
//! themes, and the macOS application bundle's link to the installed binary.
//!
//! The zoom and contrast cases run the production design tokens; the bundle
//! case reads the property list and the desktop crate's manifest the Nix
//! package builds from, at paths relative to the fixtures root.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ZoomExpectation {
    /// Levels from the default, zooming in once more than there are levels.
    larger: Vec<u16>,
    smallest: u16,
    /// Window width and height at 100%, and the largest level that fits.
    windows: Vec<(f32, f32, u16)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ContrastExpectation {
    /// The least contrast every text color reaches on the canvas.
    minimum: f32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BundleExpectation {
    plist: String,
    manifest: String,
    identifier: String,
}

fn run_case(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "zoom-steps-within-the-window" => zoom_case(case),
        "every-text-color-is-readable-in-both-themes" => contrast_case(case),
        "the-macos-bundle-runs-the-installed-binary" => bundle_case(root, case),
        other => Err(format!("unknown desktop reach acceptance case {other}")),
    }
}

/// Zoom, contrast and the macOS bundle.
pub fn desktop(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/reach", "desktop-reach", |case| {
        run_case(root, case)
    })
}

fn zoom_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ZoomExpectation = super::ui::decode(case)?;
    let larger: Vec<u16> =
        std::iter::successors(Some(mneme_desktop::design::Zoom::unscaled()), |zoom| {
            Some(zoom.larger())
        })
        .take(expectation.larger.len())
        .map(mneme_desktop::design::Zoom::percent)
        .collect();
    if larger != expectation.larger {
        return Err(format!("zooming in gave {larger:?}"));
    }
    let smallest = mneme_desktop::design::ZOOM_PERCENTS
        .iter()
        .fold(mneme_desktop::design::Zoom::unscaled(), |zoom, _| {
            zoom.smaller()
        });
    if smallest.percent() != expectation.smallest {
        return Err(format!("zooming out stops at {}%", smallest.percent()));
    }
    for (width, height, largest) in &expectation.windows {
        let fitting =
            std::iter::successors(Some(mneme_desktop::design::Zoom::unscaled()), |zoom| {
                Some(zoom.larger()).filter(|larger| larger != zoom)
            })
            .take_while(|zoom| zoom.fits(*width, *height))
            .last()
            .map(mneme_desktop::design::Zoom::percent);
        if fitting != Some(*largest) {
            return Err(format!(
                "a {width} by {height} window holds {fitting:?}, not {largest}%"
            ));
        }
    }
    Ok(())
}

fn contrast_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ContrastExpectation = super::ui::decode(case)?;
    mneme_desktop::design::token_self_check()?;
    for mode in [
        mneme_desktop::design::ThemeMode::Dark,
        mneme_desktop::design::ThemeMode::Light,
    ] {
        let theme = mneme_desktop::design::theme(mode);
        let palette = theme.palette();
        for (name, color) in [
            ("text", palette.text),
            ("muted", mneme_desktop::design::muted(&theme)),
            ("faint", mneme_desktop::design::faint(&theme)),
            ("accent", palette.primary),
            ("success", palette.success),
            ("warning", palette.warning),
            ("danger", palette.danger),
        ] {
            let contrast = color.relative_contrast(palette.background);
            if contrast < expectation.minimum {
                return Err(format!(
                    "{mode:?} {name} text reaches {contrast:.2}:1 on the canvas"
                ));
            }
        }
    }
    Ok(())
}

/// The string value that follows `key` in a property list.
fn plist_value<'a>(plist: &'a str, key: &str) -> Option<&'a str> {
    let after = plist.split_once(&format!("<key>{key}</key>"))?.1;
    let value = after.trim_start().strip_prefix("<string>")?;
    value.split_once("</string>").map(|(value, _)| value)
}

fn bundle_case(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expectation: BundleExpectation = super::ui::decode(case)?;
    let read = |path: &str| {
        std::fs::read_to_string(root.join(path)).map_err(|error| format!("{path}: {error}"))
    };
    let plist = read(&expectation.plist)?;
    let manifest = read(&expectation.manifest)?;
    let executable =
        plist_value(&plist, "CFBundleExecutable").ok_or("the property list names no executable")?;
    let binary = manifest
        .split("[[bin]]")
        .nth(1)
        .and_then(|section| {
            section
                .lines()
                .find_map(|line| line.trim().strip_prefix("name = "))
        })
        .map(|name| name.trim_matches('"'))
        .ok_or("the desktop crate declares no binary")?;
    if executable != binary {
        return Err(format!(
            "the bundle starts {executable}, but the crate installs {binary}"
        ));
    }
    if plist_value(&plist, "CFBundleIdentifier") != Some(expectation.identifier.as_str())
        || plist_value(&plist, "CFBundlePackageType") != Some("APPL")
    {
        return Err("the bundle is not an application with the expected identifier".to_owned());
    }
    Ok(())
}
