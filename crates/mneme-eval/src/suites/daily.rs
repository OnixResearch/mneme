//! Acceptance cases for daily-note creation, date navigation and paths.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Moment {
    year: i64,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Creation {
    date: String,
    folder: String,
    date_format: String,
    title: String,
    source: String,
    expected_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TemplateCreation {
    date: String,
    folder: String,
    date_format: String,
    template: String,
    moment: Moment,
    expected_source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Adjacent {
    anchor: String,
    folder: String,
    date_format: String,
    dates: Vec<String>,
    expected_previous: String,
    expected_next: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Link {
    date: String,
    source: String,
    expected_target_title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SettingsExpectation {
    folder: String,
    date_format: String,
    date: String,
    expected_path: String,
    unsafe_folder: String,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "open-today-twice-opens-one-daily-note" => creation_case(case),
        "daily-notes-fill-the-daily-template" => template_case(case),
        "previous-and-next-skip-missing-days" => adjacent_case(case),
        "date-only-links-resolve-to-journal-notes" => link_case(case),
        "daily-settings-name-safe-vault-relative-paths" => settings_case(case),
        other => Err(format!("unknown daily note acceptance case {other}")),
    }
}

/// Daily-note behavior over the production calendar, vault and link index.
pub fn notes(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/daily", "daily-notes", run_case)
}

fn parse_date(text: &str) -> Result<mneme_notes::vault::calendar::Date, String> {
    mneme_notes::vault::templates::parse_date("YYYY-MM-DD", text)
        .ok_or_else(|| format!("fixture date {text:?} is invalid"))
}

fn make_settings(folder: String, date_format: String) -> mneme_desktop::notes::daily::Settings {
    mneme_desktop::notes::daily::Settings {
        folder,
        date_format,
    }
}

fn creation_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: Creation = super::ui::decode(case)?;
    let settings = make_settings(expectation.folder, expectation.date_format);
    let date = parse_date(&expectation.date)?;
    let path = settings
        .date_path(date)
        .ok_or_else(|| "daily settings refused the fixture path".to_owned())?;
    if path != expectation.expected_path {
        return Err(format!("daily path was {path}"));
    }
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let (first, is_created) = vault
        .open_or_create_daily(&expectation.title, &path, &expectation.source)
        .map_err(|error| error.to_string())?;
    let (second, was_created) = vault
        .open_or_create_daily(
            &expectation.title,
            &path,
            "must not replace the first source",
        )
        .map_err(|error| error.to_string())?;
    let index = vault.index().map_err(|error| error.to_string())?;
    if !is_created
        || was_created
        || first != second
        || index.total() != 1
        || index.source(first) != Some(expectation.source.as_str())
    {
        return Err("opening one daily path twice did not preserve its first note".to_owned());
    }
    Ok(())
}

fn template_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: TemplateCreation = super::ui::decode(case)?;
    let date = parse_date(&expectation.date)?;
    let date_time = mneme_notes::vault::calendar::DateTime {
        date,
        hour: expectation.moment.hour,
        minute: expectation.moment.minute,
    };
    if expectation.moment.year != date.year
        || expectation.moment.month != date.month
        || expectation.moment.day != date.day
        || date_time.hour > 23
        || date_time.minute > 59
    {
        return Err("template fixture time does not match its date".to_owned());
    }
    let settings = make_settings(expectation.folder, expectation.date_format);
    let path = settings
        .date_path(date)
        .ok_or_else(|| "daily settings refused the fixture path".to_owned())?;
    let filled = mneme_notes::vault::templates::fill(&expectation.template, &date.iso(), date_time);
    if !filled.unknown.is_empty() {
        return Err(format!(
            "daily template has unknown variables {:?}",
            filled.unknown
        ));
    }
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let (document, is_created) = vault
        .open_or_create_daily(&date.iso(), &path, &filled.text)
        .map_err(|error| error.to_string())?;
    let index = vault.index().map_err(|error| error.to_string())?;
    if !is_created || index.source(document) != Some(expectation.expected_source.as_str()) {
        return Err(format!(
            "daily template created {:?}",
            index.source(document)
        ));
    }
    Ok(())
}

fn adjacent_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: Adjacent = super::ui::decode(case)?;
    let settings = make_settings(expectation.folder, expectation.date_format);
    let anchor = parse_date(&expectation.anchor)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    for date_text in &expectation.dates {
        let date = parse_date(date_text)?;
        let path = settings
            .date_path(date)
            .ok_or_else(|| "daily settings refused a listed date".to_owned())?;
        vault
            .create_note_at_path(
                &path,
                mneme_desktop::notes::AuthoredNote {
                    title: &date.iso(),
                    format: mneme_notes::Format::Markdown,
                    source: &date.iso(),
                },
            )
            .map_err(|error| error.to_string())?;
    }
    let index = vault.index().map_err(|error| error.to_string())?;
    let previous = mneme_desktop::notes::daily::adjacent(
        &index,
        &settings,
        anchor,
        mneme_desktop::notes::daily::Direction::Previous,
    )
    .and_then(|document| index.note(document))
    .map(|note| note.title.as_str());
    let next = mneme_desktop::notes::daily::adjacent(
        &index,
        &settings,
        anchor,
        mneme_desktop::notes::daily::Direction::Next,
    )
    .and_then(|document| index.note(document))
    .map(|note| note.title.as_str());
    if previous != Some(expectation.expected_previous.as_str())
        || next != Some(expectation.expected_next.as_str())
    {
        return Err(format!(
            "adjacent daily notes were {previous:?} and {next:?}"
        ));
    }
    Ok(())
}

fn link_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: Link = super::ui::decode(case)?;
    let date = parse_date(&expectation.date)?;
    let path = format!("journal/{}.md", date.iso());
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let source = vault
        .create_note_at_path(
            "source.md",
            mneme_desktop::notes::AuthoredNote {
                title: "Source",
                format: mneme_notes::Format::Markdown,
                source: &expectation.source,
            },
        )
        .map_err(|error| error.to_string())?;
    let daily = vault
        .create_note_at_path(
            &path,
            mneme_desktop::notes::AuthoredNote {
                title: &date.iso(),
                format: mneme_notes::Format::Markdown,
                source: &date.iso(),
            },
        )
        .map_err(|error| error.to_string())?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let resolved = index
        .links(source)
        .and_then(|report| report.outgoing.first().and_then(|link| link.resolved))
        .and_then(|document| index.note(document))
        .map(|note| note.title.as_str());
    if resolved != Some(expectation.expected_target_title.as_str()) || index.note(daily).is_none() {
        return Err(format!("date-only link resolved to {resolved:?}"));
    }
    Ok(())
}

fn settings_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: SettingsExpectation = super::ui::decode(case)?;
    let settings = make_settings(expectation.folder, expectation.date_format);
    let path = settings
        .date_path(parse_date(&expectation.date)?)
        .ok_or_else(|| "daily settings refused a safe path".to_owned())?;
    if path != expectation.expected_path
        || !settings.is_valid()
        || make_settings(expectation.unsafe_folder, "YYYY-MM-DD".to_owned()).is_valid()
    {
        return Err(format!("daily settings produced or accepted {path}"));
    }
    Ok(())
}
