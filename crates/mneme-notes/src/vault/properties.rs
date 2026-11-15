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
    let lines: Vec<&str> = source.split_inclusive('\n').collect();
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
fn is_writable_name(name: &str) -> bool {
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
    let bytes = value.as_bytes();
    let is_digit = |position: usize| bytes.get(position).is_some_and(u8::is_ascii_digit);
    bytes.len() >= 10
        && (0..4).all(is_digit)
        && bytes.get(4) == Some(&b'-')
        && (5..7).all(is_digit)
        && bytes.get(7) == Some(&b'-')
        && (8..10).all(is_digit)
        && bytes
            .get(10)
            .is_none_or(|separator| matches!(separator, b'T' | b' '))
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
/// starts with one that closes.
fn front_matter_range(lines: &[&str]) -> Option<std::ops::Range<usize>> {
    if lines.first().map(|line| line.trim_end()) != Some("---") {
        return None;
    }
    let close = lines
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, line)| matches!(line.trim_end(), "---" | "..."))
        .map(|(index, _)| index)?;
    Some(1..close)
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
    let lines: Vec<&str> = source.split_inclusive('\n').collect();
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
    let lines: Vec<&str> = source.split_inclusive('\n').collect();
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
/// newline).
fn splice(lines: &[&str], range: std::ops::Range<usize>, replacement: &str) -> String {
    let mut text = String::with_capacity(
        lines
            .iter()
            .map(|line| line.len())
            .sum::<usize>()
            .saturating_add(replacement.len())
            .saturating_add(1),
    );
    for (index, line) in lines.iter().enumerate() {
        if index == range.start {
            text.push_str(replacement);
            text.push('\n');
        }
        if !range.contains(&index) {
            text.push_str(line);
        }
    }
    if range.start >= lines.len() {
        text.push_str(replacement);
        text.push('\n');
    }
    text
}

fn set_markdown(source: &str, name: &str, value: &str) -> String {
    let lines: Vec<&str> = source.split_inclusive('\n').collect();
    let line = format!("{name}: {value}");
    if let Some(existing) = markdown_entry(&lines, name) {
        return splice(&lines, existing, &line);
    }
    match front_matter_range(&lines) {
        Some(range) => splice(&lines, range.end..range.end, &line),
        None => format!("---\n{line}\n---\n{source}"),
    }
}

fn set_asciidoc(source: &str, name: &str, value: &str) -> String {
    let lines: Vec<&str> = source.split_inclusive('\n').collect();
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
}
