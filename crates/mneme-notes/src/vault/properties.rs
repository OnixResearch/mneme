//! A note's properties: the fields of Markdown front matter and the attribute
//! entries of an AsciiDoc header, read for the property panel and the table
//! and board views, and written back as source edits.
//!
//! Markdown front matter is the `---` block at the very start of a note, read
//! as `name: value` lines; `name:` followed by `- item` lines is a list. It is
//! not YAML: quotes around a simple value are dropped, escaped characters in
//! double-quoted values are decoded, and unknown lines stay byte for byte when
//! a property is written.
//! AsciiDoc properties are `:name: value` attribute entries in the document
//! header, which ends at the first blank line.

/// Properties one note reports at most.
pub const NOTE_PROPERTY_LIMIT: usize = 64;

/// What a property's value looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Number,
    /// `YYYY-MM-DD`, optionally followed by a time.
    Date,
    /// `true` or `false`.
    Checkbox,
    List,
    /// One or more wiki links to notes in the same vault.
    Link,
}

/// Related notes accepted by one relation property at most.
pub const RELATION_LIMIT: usize = 100;

/// Whether `value` satisfies the property's declared kind.
pub fn validate(value: &str, kind: Kind) -> Result<(), String> {
    if value.contains(['\n', '\r']) {
        return Err("value must be one line".to_owned());
    }
    let value = value.trim();
    match kind {
        Kind::Text => Ok(()),
        Kind::Number => value
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .map(|_| ())
            .ok_or_else(|| "expected a finite number".to_owned()),
        Kind::Date => is_valid_date(value)
            .then_some(())
            .ok_or_else(|| "expected a real date in YYYY-MM-DD form".to_owned()),
        Kind::Checkbox => matches!(value, "true" | "false")
            .then_some(())
            .ok_or_else(|| "expected true or false".to_owned()),
        Kind::List => list_items(value)
            .map(|_| ())
            .ok_or_else(|| "expected a comma-separated list of nonempty values".to_owned()),
        Kind::Link => links(value).map(|_| ()),
    }
}

/// Parse one or more wiki links from a comma-separated relation property.
///
/// Link titles are kept exactly as authored; the resolver applies vault link
/// normalization. This parser never accepts arbitrary paths or URLs.
pub fn links(value: &str) -> Result<Vec<String>, String> {
    let mut rest = value.trim();
    if rest.is_empty() {
        return Err("expected at least one wiki link".to_owned());
    }
    let capacity = value
        .bytes()
        .filter(|byte| *byte == b',')
        .count()
        .saturating_add(1)
        .min(RELATION_LIMIT);
    let mut targets = Vec::with_capacity(capacity);
    loop {
        let Some(after_open) = rest.strip_prefix("[[") else {
            return Err("expected wiki links such as [[Project]]".to_owned());
        };
        let Some(end) = after_open.find("]]") else {
            return Err("a wiki link is missing its closing ]]".to_owned());
        };
        let target = &after_open[..end];
        let target = target.trim();
        if target.is_empty() || target.contains(['[', ']']) {
            return Err("a wiki link needs one plain note title".to_owned());
        }
        targets.push(target.to_owned());
        if targets.len() > RELATION_LIMIT {
            return Err(format!(
                "a relation can hold at most {RELATION_LIMIT} links"
            ));
        }
        rest = after_open[end.saturating_add(2)..].trim_start();
        if rest.is_empty() {
            break;
        }
        let Some(after_separator) = rest.strip_prefix(',') else {
            return Err("expected wiki links separated by commas".to_owned());
        };
        rest = after_separator.trim_start();
        if rest.is_empty() {
            return Err("expected a wiki link after the comma".to_owned());
        }
    }
    Ok(targets)
}

fn list_items(value: &str) -> Option<Vec<&str>> {
    let value = value
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(value)
        .trim();
    if value.is_empty() {
        return Some(Vec::new());
    }
    let items: Vec<&str> = value.split(',').map(str::trim).collect();
    items.iter().all(|item| !item.is_empty()).then_some(items)
}

fn is_valid_date(value: &str) -> bool {
    let Some(date) = value.get(..10) else {
        return false;
    };
    let bytes = date.as_bytes();
    let is_digit = |position: usize| bytes.get(position).is_some_and(u8::is_ascii_digit);
    if bytes.len() != 10
        || !(0..4).all(is_digit)
        || bytes.get(4) != Some(&b'-')
        || !(5..7).all(is_digit)
        || bytes.get(7) != Some(&b'-')
        || !(8..10).all(is_digit)
    {
        return false;
    }
    if value.len() > 10
        && (!matches!(value.as_bytes().get(10), Some(&b'T' | &b' '))
            || !is_valid_time(value.get(11..).unwrap_or_default()))
    {
        return false;
    }
    let year = date.get(..4).and_then(|part| part.parse::<u32>().ok());
    let month = date.get(5..7).and_then(|part| part.parse::<u32>().ok());
    let day = date.get(8..10).and_then(|part| part.parse::<u32>().ok());
    let (Some(year), Some(month), Some(day)) = (year, month, day) else {
        return false;
    };
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 400 == 0 || year % 4 == 0 && year % 100 != 0 => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

fn is_valid_time(value: &str) -> bool {
    let bytes = value.as_bytes();
    let is_digit = |position: usize| bytes.get(position).is_some_and(u8::is_ascii_digit);
    let has_minutes = bytes.len() == 5 || bytes.len() == 8;
    let has_seconds = bytes.len() == 8;
    bytes.len() >= 5
        && has_minutes
        && is_digit(0)
        && is_digit(1)
        && bytes.get(2) == Some(&b':')
        && is_digit(3)
        && is_digit(4)
        && (!has_seconds || bytes.get(5) == Some(&b':') && is_digit(6) && is_digit(7))
        && bytes
            .get(..2)
            .and_then(|part| std::str::from_utf8(part).ok())
            .and_then(|hour| hour.parse::<u8>().ok())
            .is_some_and(|hour| hour < 24)
        && bytes
            .get(3..5)
            .and_then(|part| std::str::from_utf8(part).ok())
            .and_then(|minute| minute.parse::<u8>().ok())
            .is_some_and(|minute| minute < 60)
        && (!has_seconds
            || bytes
                .get(6..8)
                .and_then(|part| std::str::from_utf8(part).ok())
                .and_then(|second| second.parse::<u8>().ok())
                .is_some_and(|second| second < 60))
}

/// One property of a note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Property {
    pub name: String,
    /// The value as written, without quotes; a list's items joined by ", ".
    pub value: String,
    pub kind: Kind,
}

/// The properties of `source`, in source order; a repeated name keeps its
/// first value.
pub fn of_source(source: &str, format: crate::Format) -> Vec<Property> {
    let found = match format {
        crate::Format::Markdown => markdown(source),
        crate::Format::AsciiDoc => asciidoc(source),
    };
    let mut seen = std::collections::BTreeSet::new();
    found
        .into_iter()
        .filter(|property| seen.insert(property.name.clone()))
        .take(NOTE_PROPERTY_LIMIT)
        .collect()
}

/// The value of property `name` in `properties`, compared without letter case.
pub fn value_of<'a>(properties: &'a [Property], name: &str) -> Option<&'a Property> {
    properties
        .iter()
        .find(|property| property.name.eq_ignore_ascii_case(name))
}

/// `source` with property `name` set to `value`: an existing entry is
/// replaced, otherwise one is added (with front matter or a header when the
/// note has none). `None` when the name or value cannot be written as one
/// line.
pub fn set(source: &str, format: crate::Format, name: &str, value: &str) -> Option<String> {
    let name = name.trim();
    let value = value.trim();
    if !is_writable_name(name) || value.contains(['\n', '\r']) {
        return None;
    }
    Some(match format {
        crate::Format::Markdown => set_markdown(source, name, value),
        crate::Format::AsciiDoc => set_asciidoc(source, name, value),
    })
}

/// `source` without property `name`; `None` when the note has no such
/// property.
pub fn remove(source: &str, format: crate::Format, name: &str) -> Option<String> {
    let lines: Vec<&str> = crate::lines::of(source).collect();
    let range = match format {
        crate::Format::Markdown => markdown_entry(&lines, name)?,
        crate::Format::AsciiDoc => asciidoc_entry(&lines, name)?,
    };
    let mut kept = String::with_capacity(source.len());
    for (index, line) in lines.iter().enumerate() {
        if !range.contains(&index) {
            kept.push_str(line);
        }
    }
    Some(kept)
}

/// Whether `name` can be a property name: letters, digits, `-`, `_` and
/// spaces, starting with a letter or digit.
pub(crate) fn is_writable_name(name: &str) -> bool {
    name.chars().next().is_some_and(char::is_alphanumeric)
        && name
            .chars()
            .all(|character| character.is_alphanumeric() || matches!(character, '-' | '_' | ' '))
}

/// The kind a written value looks like.
fn kind_of(value: &str, is_list: bool) -> Kind {
    if is_list {
        return Kind::List;
    }
    if value == "true" || value == "false" {
        return Kind::Checkbox;
    }
    if is_number(value) {
        return Kind::Number;
    }
    if is_date(value) {
        return Kind::Date;
    }
    if links(value).is_ok() {
        return Kind::Link;
    }
    Kind::Text
}

fn is_number(value: &str) -> bool {
    let digits = value.strip_prefix('-').unwrap_or(value);
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, "0"));
    !whole.is_empty()
        && !fraction.is_empty()
        && whole.chars().all(|character| character.is_ascii_digit())
        && fraction.chars().all(|character| character.is_ascii_digit())
}

fn is_date(value: &str) -> bool {
    is_valid_date(value)
}

/// A scalar without surrounding quotes; decode the common double-quoted escapes.
fn unquote(value: &str) -> String {
    let value = value.trim();
    if let Some(inner) = value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        let mut decoded = String::with_capacity(inner.len());
        let mut is_escaped = false;
        for character in inner.chars() {
            if !is_escaped && character != '\\' {
                decoded.push(character);
                continue;
            }
            if is_escaped {
                match character {
                    '"' => decoded.push('"'),
                    '\\' => decoded.push('\\'),
                    'n' => decoded.push('\n'),
                    'r' => decoded.push('\r'),
                    't' => decoded.push('\t'),
                    other => {
                        decoded.push('\\');
                        decoded.push(other);
                    }
                }
                is_escaped = false;
            } else {
                is_escaped = true;
            }
        }
        if is_escaped {
            decoded.push('\\');
        }
        return decoded;
    }
    value
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
        .unwrap_or(value)
        .to_owned()
}
/// The lines of the front matter block, without its fences, when the note
/// starts with one that closes, as [`crate::frontmatter`] finds it.
fn front_matter_range(lines: &[&str]) -> Option<std::ops::Range<usize>> {
    let count = crate::frontmatter::line_count(lines)?;
    Some(1..count.saturating_sub(1))
}

/// The `name: value` split of a front matter line that starts a field.
fn field(line: &str) -> Option<(&str, &str)> {
    if line.starts_with([' ', '\t', '-', '#']) {
        return None;
    }
    let (name, value) = line.trim_end().split_once(':')?;
    let name = name.trim();
    (!name.is_empty()).then_some((name, value.trim()))
}

fn markdown(source: &str) -> Vec<Property> {
    let lines: Vec<&str> = crate::lines::of(source).collect();
    let Some(range) = front_matter_range(&lines) else {
        return Vec::new();
    };
    let block = lines.get(range).unwrap_or_default();
    let mut found = Vec::with_capacity(block.len().min(NOTE_PROPERTY_LIMIT));
    for (index, line) in block.iter().enumerate() {
        let Some((name, value)) = field(line) else {
            continue;
        };
        let items: Vec<String> = block
            .iter()
            .skip(index.saturating_add(1))
            .map_while(|next| next.trim_start().strip_prefix("- "))
            .map(unquote)
            .collect();
        let (value, is_list) = if value.is_empty() && !items.is_empty() {
            (items.join(", "), true)
        } else if value.starts_with("[[") && value.ends_with("]]") {
            (value.to_owned(), false)
        } else if let Some(inner) = value
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            let items: Vec<String> = inner
                .split(',')
                .map(unquote)
                .filter(|item| !item.is_empty())
                .collect();
            (items.join(", "), true)
        } else {
            (unquote(value), false)
        };
        found.push(Property {
            name: name.to_owned(),
            kind: kind_of(&value, is_list),
            value,
        });
    }
    found
}

/// The header lines of an AsciiDoc note: its title line, if any, and the
/// lines after it up to the first blank line.
fn asciidoc_header(lines: &[&str]) -> std::ops::Range<usize> {
    let end = lines
        .iter()
        .position(|line| line.trim().is_empty())
        .unwrap_or(lines.len());
    0..end
}

fn attribute(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim_end().strip_prefix(':')?;
    let (name, value) = rest.split_once(':')?;
    let is_name = !name.is_empty()
        && name
            .chars()
            .all(|character| character.is_alphanumeric() || matches!(character, '-' | '_'));
    is_name.then_some((name, value.trim()))
}

fn asciidoc(source: &str) -> Vec<Property> {
    let lines: Vec<&str> = crate::lines::of(source).collect();
    lines
        .get(asciidoc_header(&lines))
        .unwrap_or_default()
        .iter()
        .filter_map(|line| attribute(line))
        .map(|(name, value)| Property {
            name: name.to_owned(),
            value: value.to_owned(),
            kind: kind_of(value, false),
        })
        .collect()
}

/// The lines of front matter field `name`, its list items included.
fn markdown_entry(lines: &[&str], name: &str) -> Option<std::ops::Range<usize>> {
    let range = front_matter_range(lines)?;
    let start = range.clone().find(|index| {
        lines
            .get(*index)
            .and_then(|line| field(line))
            .is_some_and(|(field_name, _)| field_name.eq_ignore_ascii_case(name))
    })?;
    let items = lines
        .get(start.saturating_add(1)..range.end)
        .unwrap_or_default()
        .iter()
        .take_while(|line| line.trim_start().starts_with("- "))
        .count();
    Some(start..start.saturating_add(1).saturating_add(items))
}

fn asciidoc_entry(lines: &[&str], name: &str) -> Option<std::ops::Range<usize>> {
    let start = asciidoc_header(lines).find(|index| {
        lines
            .get(*index)
            .and_then(|line| attribute(line))
            .is_some_and(|(attribute_name, _)| attribute_name.eq_ignore_ascii_case(name))
    })?;
    Some(start..start.saturating_add(1))
}

/// `lines` with `range` replaced by `replacement` (one line, without its
/// newline), which ends as the line it replaces or comes before does, or
/// else as the line before it: `\n`, `\r\n` or a bare `\r`.
fn splice(lines: &[&str], range: std::ops::Range<usize>, replacement: &str) -> String {
    let ending = lines
        .get(range.start)
        .or_else(|| {
            range
                .start
                .checked_sub(1)
                .and_then(|before| lines.get(before))
        })
        .map(|line| crate::lines::ending(line))
        .filter(|ending| !ending.is_empty())
        .unwrap_or("\n");
    let mut text = String::with_capacity(
        lines
            .iter()
            .map(|line| line.len())
            .sum::<usize>()
            .saturating_add(replacement.len())
            .saturating_add(ending.len()),
    );
    for (index, line) in lines.iter().enumerate() {
        if index == range.start {
            text.push_str(replacement);
            text.push_str(ending);
        }
        if !range.contains(&index) {
            text.push_str(line);
        }
    }
    if range.start >= lines.len() {
        text.push_str(replacement);
        text.push_str(ending);
    }
    text
}

fn set_markdown(source: &str, name: &str, value: &str) -> String {
    let lines: Vec<&str> = crate::lines::of(source).collect();
    let line = format!("{name}: {value}");
    if let Some(existing) = markdown_entry(&lines, name) {
        return splice(&lines, existing, &line);
    }
    match front_matter_range(&lines) {
        Some(range) => splice(&lines, range.end..range.end, &line),
        None => {
            // The new header ends its lines as the note ends its first.
            let ending = lines
                .first()
                .map(|first| crate::lines::ending(first))
                .filter(|ending| !ending.is_empty())
                .unwrap_or("\n");
            format!("---{ending}{line}{ending}---{ending}{source}")
        }
    }
}

fn set_asciidoc(source: &str, name: &str, value: &str) -> String {
    let lines: Vec<&str> = crate::lines::of(source).collect();
    let line = format!(":{name}: {value}");
    if let Some(existing) = asciidoc_entry(&lines, name) {
        return splice(&lines, existing, &line);
    }
    let header = asciidoc_header(&lines);
    splice(&lines, header.end..header.end, &line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(properties: &[Property]) -> Vec<(&str, &str, Kind)> {
        properties
            .iter()
            .map(|property| {
                (
                    property.name.as_str(),
                    property.value.as_str(),
                    property.kind,
                )
            })
            .collect()
    }

    #[test]
    fn front_matter_fields_lists_and_kinds_are_read() {
        let source = "---\ntitle: Plan\nstatus: \"doing\"\ndue: 2026-05-01\nestimate: 3.5\ndone: false\ntags: [garden, 'spring']\nowners:\n  - Ann\n  - Bo\n# a comment\nstatus: again\n---\n# Plan\nlate: not a property\n";
        assert_eq!(
            shown(&of_source(source, crate::Format::Markdown)),
            vec![
                ("title", "Plan", Kind::Text),
                ("status", "doing", Kind::Text),
                ("due", "2026-05-01", Kind::Date),
                ("estimate", "3.5", Kind::Number),
                ("done", "false", Kind::Checkbox),
                ("tags", "garden, spring", Kind::List),
                ("owners", "Ann, Bo", Kind::List),
            ]
        );
        assert!(of_source("# No front matter\n", crate::Format::Markdown).is_empty());
        assert!(
            of_source("---\nopen: true\n", crate::Format::Markdown).is_empty(),
            "an unclosed block is not front matter"
        );
    }

    #[test]
    fn asciidoc_header_attributes_end_at_the_first_blank_line() {
        let source = "= Plan\n:status: doing\n:due: 2026-05-01\n\n:late: body text\n";
        assert_eq!(
            shown(&of_source(source, crate::Format::AsciiDoc)),
            vec![
                ("status", "doing", Kind::Text),
                ("due", "2026-05-01", Kind::Date)
            ]
        );
    }

    #[test]
    fn writing_replaces_adds_creates_and_removes_entries() {
        let source = "---\nstatus: todo\nowners:\n  - Ann\n---\nBody\n";
        let markdown = crate::Format::Markdown;
        let bare = "---\rstatus: todo\rowners:\r  - Ann\r---\r# Real\r";
        assert_eq!(
            shown(&of_source(bare, markdown)),
            vec![
                ("status", "todo", Kind::Text),
                ("owners", "Ann", Kind::List)
            ]
        );
        assert_eq!(
            set(bare, markdown, "due", "2026-06-01").as_deref(),
            Some("---\rstatus: todo\rowners:\r  - Ann\rdue: 2026-06-01\r---\r# Real\r"),
            "a bare-CR header gains the entry instead of a second header"
        );
        assert_eq!(
            set(bare, markdown, "status", "done").as_deref(),
            Some("---\rstatus: done\rowners:\r  - Ann\r---\r# Real\r")
        );
        assert_eq!(
            remove(bare, markdown, "owners").as_deref(),
            Some("---\rstatus: todo\r---\r# Real\r")
        );
        assert_eq!(
            set("Body\r\n", markdown, "status", "todo").as_deref(),
            Some("---\r\nstatus: todo\r\n---\r\nBody\r\n")
        );
        assert_eq!(
            set(source, markdown, "status", "done").as_deref(),
            Some("---\nstatus: done\nowners:\n  - Ann\n---\nBody\n")
        );
        assert_eq!(
            set(source, markdown, "Owners", "Bo").as_deref(),
            Some("---\nstatus: todo\nOwners: Bo\n---\nBody\n"),
            "a list is replaced as a whole, matched without letter case"
        );
        assert_eq!(
            set(source, markdown, "due", "2026-06-01").as_deref(),
            Some("---\nstatus: todo\nowners:\n  - Ann\ndue: 2026-06-01\n---\nBody\n")
        );
        assert_eq!(
            set("Body\n", markdown, "status", "todo").as_deref(),
            Some("---\nstatus: todo\n---\nBody\n")
        );
        assert_eq!(
            remove(source, markdown, "owners").as_deref(),
            Some("---\nstatus: todo\n---\nBody\n")
        );
        assert_eq!(remove(source, markdown, "missing"), None);
        assert_eq!(set(source, markdown, "a:b", "x"), None);
        assert_eq!(set(source, markdown, "status", "two\nlines"), None);
        let asciidoc = crate::Format::AsciiDoc;
        assert_eq!(
            set("= Plan\n:status: todo\n\nBody\n", asciidoc, "due", "soon").as_deref(),
            Some("= Plan\n:status: todo\n:due: soon\n\nBody\n")
        );
        assert_eq!(
            set(
                "= Plan\n:status: todo\n\nBody\n",
                asciidoc,
                "status",
                "done"
            )
            .as_deref(),
            Some("= Plan\n:status: done\n\nBody\n")
        );
    }

    #[test]
    fn declared_kinds_refuse_values_with_specific_reasons() {
        assert!(validate("12.5", Kind::Number).is_ok());
        assert_eq!(
            validate("NaN", Kind::Number),
            Err("expected a finite number".to_owned())
        );
        assert!(validate("2024-02-29", Kind::Date).is_ok());
        assert!(validate("2025-02-29", Kind::Date).is_err());
        assert!(validate("2024-02-29T23:59:59", Kind::Date).is_ok());
        assert!(validate("2024-02-29T24:00", Kind::Date).is_err());
        assert!(validate("2024-02-29T12:60", Kind::Date).is_err());
        assert!(validate("false", Kind::Checkbox).is_ok());
        assert!(validate("maybe", Kind::Checkbox).is_err());
        assert!(validate("one, two", Kind::List).is_ok());
        assert!(validate("one,,two", Kind::List).is_err());
        assert_eq!(links("[[A]], [[B]]").expect("links"), vec!["A", "B"]);
        assert!(links("[[A]],").is_err());
        assert!(validate("/tmp/a.png", Kind::Link).is_err());
        assert!(validate("[[A]]", Kind::Link).is_ok());
        assert_eq!(
            shown(&of_source(
                "---\nchildren: [[A]], [[B]]\n---\n",
                crate::Format::Markdown
            )),
            vec![("children", "[[A]], [[B]]", Kind::Link)]
        );
    }
}
