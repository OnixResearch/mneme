//! Template path classification, variable filling and Markdown body extraction.

/// Whether a logical path is below the vault's `templates/` folder.
pub fn is_path(path: &str) -> bool {
    path.strip_prefix("templates/")
        .is_some_and(|remainder| !remainder.is_empty())
}

/// Filled source and variable names left unchanged because they were unknown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filled {
    pub text: String,
    pub unknown: Vec<String>,
}

/// Fill supported variables in `source`; unknown variables keep their braces.
pub fn fill(source: &str, title: &str, date_time: crate::vault::calendar::DateTime) -> Filled {
    let mut text = String::with_capacity(source.len());
    let mut unknown = Vec::with_capacity(source.len() / 4);
    let mut rest = source;
    while let Some(start) = rest.find("{{") {
        text.push_str(rest.get(..start).unwrap_or_default());
        let after_open = rest.get(start.saturating_add(2)..).unwrap_or_default();
        let Some(end) = after_open.find("}}") else {
            text.push_str(rest.get(start..).unwrap_or_default());
            rest = "";
            break;
        };
        let variable = after_open.get(..end).unwrap_or_default();
        match value(variable, title, date_time) {
            Some(replacement) => text.push_str(&replacement),
            None => {
                text.push_str("{{");
                text.push_str(variable);
                text.push_str("}}");
                if !unknown.iter().any(|name| name == variable) {
                    unknown.push(variable.to_owned());
                }
            }
        }
        rest = after_open.get(end.saturating_add(2)..).unwrap_or_default();
    }
    text.push_str(rest);
    Filled { text, unknown }
}

fn value(
    variable: &str,
    title: &str,
    date_time: crate::vault::calendar::DateTime,
) -> Option<String> {
    match variable {
        "title" => Some(title.to_owned()),
        "date" => Some(date_time.date_text()),
        "time" => Some(date_time.time_text()),
        _ => variable
            .strip_prefix("date:")
            .and_then(|format| format_date(date_time, format)),
    }
}

/// Format a date using `YYYY`, `MM`, `DD`, `HH` and `mm` fields.
pub fn format_date(date_time: crate::vault::calendar::DateTime, format: &str) -> Option<String> {
    let mut output = String::with_capacity(format.len().max(10));
    let mut rest = format;
    while !rest.is_empty() {
        if let Some((field, width)) = field(rest) {
            output.push_str(&field_text(field, date_time)?);
            rest = rest.get(width..)?;
            continue;
        }
        let character = rest.chars().next()?;
        if character.is_ascii_alphabetic() {
            return None;
        }
        output.push(character);
        rest = rest.get(character.len_utf8()..)?;
    }
    Some(output)
}

fn field(input: &str) -> Option<(&'static str, usize)> {
    ["YYYY", "MM", "DD", "HH", "mm"]
        .into_iter()
        .find(|field| input.starts_with(field))
        .map(|field| (field, field.len()))
}

fn field_text(field: &str, date_time: crate::vault::calendar::DateTime) -> Option<String> {
    match field {
        "YYYY" => Some(format!("{:04}", date_time.date.year)),
        "MM" => Some(format!("{:02}", date_time.date.month)),
        "DD" => Some(format!("{:02}", date_time.date.day)),
        "HH" => Some(format!("{:02}", date_time.hour)),
        "mm" => Some(format!("{:02}", date_time.minute)),
        _ => None,
    }
}

/// Parse a rendered daily-note date; all three date fields must occur once.
pub fn parse_date(format: &str, text: &str) -> Option<crate::vault::calendar::Date> {
    let mut format_rest = format;
    let mut text_rest = text;
    let mut year = None;
    let mut month = None;
    let mut day = None;
    while !format_rest.is_empty() {
        if let Some((field, width)) = field(format_rest) {
            if field == "HH" || field == "mm" {
                return None;
            }
            let (value, rest) = decimal(text_rest, width)?;
            match field {
                "YYYY" if year.is_none() => year = Some(i64::from(value)),
                "MM" if month.is_none() => month = u8::try_from(value).ok(),
                "DD" if day.is_none() => day = u8::try_from(value).ok(),
                "YYYY" | "MM" | "DD" => return None,
                "HH" | "mm" => return None,
                _ => return None,
            }
            format_rest = format_rest.get(width..)?;
            text_rest = rest;
            continue;
        }
        let character = format_rest.chars().next()?;
        if character.is_ascii_alphabetic() || !text_rest.starts_with(character) {
            return None;
        }
        format_rest = format_rest.get(character.len_utf8()..)?;
        text_rest = text_rest.get(character.len_utf8()..)?;
    }
    if !text_rest.is_empty() {
        return None;
    }
    crate::vault::calendar::Date::new(year?, month?, day?)
}

fn decimal(input: &str, width: usize) -> Option<(u32, &str)> {
    let digits = input.get(..width)?;
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some((digits.parse().ok()?, input.get(width..)?))
}

/// The Markdown body after valid front matter, or the full source otherwise.
pub fn body(source: &str, format: crate::Format) -> &str {
    if format != crate::Format::Markdown {
        return source;
    }
    let mut lines = source.split_inclusive('\n');
    let Some(first) = lines.next() else {
        return source;
    };
    if first.trim_end() != "---" {
        return source;
    }
    let mut offset = first.len();
    for line in lines {
        if matches!(line.trim_end(), "---" | "...") {
            return source
                .get(offset.saturating_add(line.len())..)
                .unwrap_or_default();
        }
        offset = offset.saturating_add(line.len());
    }
    source
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moment() -> crate::vault::calendar::DateTime {
        crate::vault::calendar::DateTime {
            date: crate::vault::calendar::Date::new(2026, 11, 15).expect("date"),
            hour: 9,
            minute: 7,
        }
    }

    #[test]
    fn variables_fill_fields_and_custom_date_formats() {
        let filled = fill(
            "{{title}} {{date}} {{time}} {{date:DD/MM/YYYY HH:mm}}",
            "Daily note",
            moment(),
        );
        assert_eq!(filled.text, "Daily note 2026-11-15 09:07 15/11/2026 09:07");
        assert!(filled.unknown.is_empty());
        assert_eq!(
            format_date(moment(), "YYYY/MM/DD"),
            Some("2026/11/15".to_owned())
        );
    }

    #[test]
    fn unknown_variables_and_formats_are_left_as_written() {
        let filled = fill("{{owner}} {{date:YY-MM-DD}} {{owner}}", "A", moment());
        assert_eq!(filled.text, "{{owner}} {{date:YY-MM-DD}} {{owner}}");
        assert_eq!(filled.unknown, vec!["owner", "date:YY-MM-DD"]);
    }

    #[test]
    fn paths_dates_and_front_matter_are_classified_without_rewriting_source() {
        assert!(is_path("templates/Daily.md"));
        assert!(!is_path("template/Daily.md"));
        assert!(!is_path("templates.md"));
        assert_eq!(
            parse_date("YYYY/MM/DD", "2026/11/15"),
            crate::vault::calendar::Date::new(2026, 11, 15)
        );
        assert_eq!(parse_date("YYYY-MM-DD", "2026-02-30"), None);
        let source = "---\ntags: [daily]\n---\n# {{date}}\n";
        assert_eq!(body(source, crate::Format::Markdown), "# {{date}}\n");
        assert_eq!(body(source, crate::Format::AsciiDoc), source);
        assert_eq!(
            body("---\nopen: true\n", crate::Format::Markdown),
            "---\nopen: true\n"
        );
    }
}
