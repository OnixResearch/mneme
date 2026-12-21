//! Bounded, deterministic conversion of Logseq graphs and Notion exports.
//!
//! The shell supplies UTF-8 files in stable path order; this module performs no
//! filesystem or clock access. Logseq namespaces become folders, and block
//! properties are retained in the `logseq_block_properties` front-matter list.

const IMPORT_FILE_LIMIT: usize = 10_000;
const IMPORT_CONSTRUCT_LIMIT: usize = 10_000;
const SOURCE_BYTE_LIMIT: usize = 64 * 1024 * 1024;
const CSV_BYTE_LIMIT: usize = 8 * 1024 * 1024;
const CSV_ROW_LIMIT: usize = 5_000;
const CSV_COLUMN_LIMIT: usize = crate::vault::properties::NOTE_PROPERTY_LIMIT;
const CSV_FIELD_LIMIT: usize = 64 * 1024;
const CSV_FIELD_INITIAL_CAPACITY: usize = 256;
type PageConversion = (Vec<ConvertedNote>, Vec<Conversion>, Vec<Preserved>);

struct LogseqParts {
    page: Vec<(String, Vec<String>)>,
    blocks: Vec<String>,
    body: String,
    property_count: usize,
}

struct LogseqProperties {
    page: Vec<(String, Vec<String>)>,
    blocks: Vec<String>,
    count: usize,
}

struct LogseqPropertyInput<'a> {
    line: &'a str,
    key: &'a str,
    value: &'a str,
    line_index: usize,
    is_first_block: bool,
}

struct DatabaseContext<'a> {
    source_path: &'a str,
    path: &'a str,
    header: &'a [String],
    columns: &'a [String],
    title_column: usize,
}

/// The source format being converted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Logseq,
    Notion,
}

impl SourceKind {
    /// A short user-facing name.
    pub fn label(self) -> &'static str {
        match self {
            SourceKind::Logseq => "Logseq graph",
            SourceKind::Notion => "Notion export",
        }
    }
}

/// One UTF-8 input file, with a slash-separated path relative to its export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceFile {
    pub path: String,
    pub text: String,
}

/// One note produced by a converter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConvertedNote {
    pub source_path: String,
    pub path: String,
    pub title: String,
    pub source: String,
}

/// A conversion that the report will account for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conversion {
    pub source_path: String,
    pub path: String,
    pub title: String,
    pub detail: String,
    pub is_imported: bool,
}

/// One source construct retained verbatim instead of interpreted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preserved {
    pub source_path: String,
    pub text: String,
    pub reason: String,
}

/// One file or note which could not be imported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Omitted {
    pub source_path: String,
    pub reason: String,
}

/// One import failure, recorded after conversion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub source_path: String,
    pub reason: String,
}

/// The complete conversion plan and every retained or omitted construct.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub source: SourceKind,
    pub converted: Vec<Conversion>,
    pub preserved: Vec<Preserved>,
    pub omitted: Vec<Omitted>,
    pub failures: Vec<Failure>,
}

impl Report {
    /// Add the result of the effectful import without changing the conversion plan.
    pub fn with_results(
        &self,
        imported_paths: &[String],
        failures: Vec<Failure>,
        omitted: Vec<Omitted>,
    ) -> Report {
        let converted = self
            .converted
            .iter()
            .map(|entry| Conversion {
                source_path: entry.source_path.clone(),
                path: entry.path.clone(),
                title: entry.title.clone(),
                detail: entry.detail.clone(),
                is_imported: imported_paths.iter().any(|path| path == &entry.path),
            })
            .collect();
        let mut all_omitted = self.omitted.clone();
        all_omitted.extend(omitted);
        Report {
            source: self.source,
            converted,
            preserved: self.preserved.clone(),
            omitted: all_omitted,
            failures,
        }
    }

    /// Render the report as a Markdown note suitable for the vault.
    pub fn to_markdown(&self) -> String {
        let mut text = format!("# {} import report\n\n", self.source.label());
        text.push_str(&format!(
            "Converted: {} · imported: {} · preserved as written: {} · not imported: {}\n\n",
            self.converted.len(),
            self.converted
                .iter()
                .filter(|entry| entry.is_imported)
                .count(),
            self.preserved.len(),
            self.omitted.len().saturating_add(self.failures.len()),
        ));
        text.push_str("## Converted\n\n");
        if self.converted.is_empty() {
            text.push_str("No notes were converted.\n\n");
        }
        for entry in &self.converted {
            let status = if entry.is_imported {
                "imported"
            } else {
                "not committed"
            };
            text.push_str(&format!(
                "- `{}` → `{}` — {} ({status}; {})\n",
                entry.source_path, entry.path, entry.title, entry.detail
            ));
        }
        text.push_str("\n## Preserved as written\n\n");
        if self.preserved.is_empty() {
            text.push_str("None.\n\n");
        }
        for entry in &self.preserved {
            text.push_str(&format!(
                "- `{}`: `{}` — {}\n",
                entry.source_path,
                inline_code(&entry.text),
                entry.reason
            ));
        }
        text.push_str("\n## Not imported\n\n");
        if self.omitted.is_empty() && self.failures.is_empty() {
            text.push_str("None.\n\n");
        }
        for entry in &self.omitted {
            text.push_str(&format!("- `{}` — {}\n", entry.source_path, entry.reason));
        }
        for entry in &self.failures {
            text.push_str(&format!("- `{}` — {}\n", entry.source_path, entry.reason));
        }
        text.push_str("\n## Conversion decisions\n\n");
        match self.source {
            SourceKind::Logseq => text.push_str(
                "Page namespaces such as `a/b` become folder paths such as `a/b.md`. Page-level properties become Markdown front matter. Block properties are collected in the `logseq_block_properties` list with their source line number; block references and macros stay verbatim.\n",
            ),
            SourceKind::Notion => text.push_str(
                "Trailing space plus 32-hex page IDs are removed from note names. Resolved local Markdown page links become Mneme wiki links; other Markdown links and images stay verbatim and are listed above. CSV rows become notes under `databases/`; each CSV gets a table view, bounded by Mneme's 500-row view limit.\n",
            ),
        }
        text
    }
}

/// Converted notes together with their report before filesystem import.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Batch {
    pub notes: Vec<ConvertedNote>,
    pub report: Report,
}

/// Convert Logseq `pages/` and `journals/` Markdown files.
pub fn logseq(files: Vec<SourceFile>) -> Result<Batch, String> {
    check_input_bounds(&files, "Logseq")?;
    let mut notes = Vec::with_capacity(files.len());
    let mut conversions = Vec::with_capacity(files.len());
    let mut preserved = Vec::with_capacity(IMPORT_CONSTRUCT_LIMIT);
    let mut omitted = Vec::with_capacity(files.len());
    for file in files {
        let path = relative_path(&file.path)?;
        let Some((logical_path, title)) = logseq_destination(&path) else {
            omitted.push(Omitted {
                source_path: path,
                reason: "not a Markdown page under pages/ or a YYYY_MM_DD.md journal".to_owned(),
            });
            continue;
        };
        let (source, properties) = match logseq_source(&file.text) {
            Ok(converted) => converted,
            Err(reason) => {
                omitted.push(Omitted {
                    source_path: path,
                    reason,
                });
                continue;
            }
        };
        let details = format!("{} property line(s) converted", properties);
        let kept = kept_constructs(&path, &file.text, SourceKind::Logseq)?;
        if preserved.len().saturating_add(kept.len()) > IMPORT_CONSTRUCT_LIMIT {
            return Err(format!(
                "more than {IMPORT_CONSTRUCT_LIMIT} retained constructs"
            ));
        }
        preserved.extend(kept);
        conversions.push(Conversion {
            source_path: path.clone(),
            path: logical_path.clone(),
            title: title.clone(),
            detail: details,
            is_imported: false,
        });
        notes.push(ConvertedNote {
            source_path: path,
            path: logical_path,
            title,
            source,
        });
    }
    ensure_unique_paths(&notes)?;
    Ok(Batch {
        notes,
        report: Report {
            source: SourceKind::Logseq,
            converted: conversions,
            preserved,
            omitted,
            failures: Vec::new(),
        },
    })
}

/// Convert Notion Markdown pages and RFC 4180 database exports.
pub fn notion(files: Vec<SourceFile>) -> Result<Batch, String> {
    check_input_bounds(&files, "Notion")?;
    let mut pages = Vec::with_capacity(files.len());
    let mut databases = Vec::with_capacity(files.len());
    let mut omitted = Vec::with_capacity(files.len());
    for file in files {
        let path = relative_path(&file.path)?;
        if has_extension(&path, "md") || has_extension(&path, "markdown") {
            pages.push((path.clone(), file.text));
        } else if has_extension(&path, "csv") {
            databases.push((path, file.text));
        } else {
            omitted.push(Omitted {
                source_path: path,
                reason: "only Markdown pages and CSV databases are converted".to_owned(),
            });
        }
    }
    pages.sort_by(|left, right| left.0.cmp(&right.0));
    databases.sort_by(|left, right| left.0.cmp(&right.0));
    let page_map = notion_page_map(&pages)?;
    let (mut notes, mut conversions, preserved) = notion_pages(pages, &page_map)?;
    let all_preserved = preserved;
    for (path, text) in databases {
        let (rows, view, entries) = match notion_database(&path, &text) {
            Ok(converted) => converted,
            Err(reason) => {
                omitted.push(Omitted {
                    source_path: path,
                    reason,
                });
                continue;
            }
        };
        if notes.len().saturating_add(rows.len()).saturating_add(1) > IMPORT_FILE_LIMIT {
            return Err(format!("Notion output exceeds {IMPORT_FILE_LIMIT} notes"));
        }
        notes.extend(rows);
        notes.push(view);
        conversions.extend(entries);
    }
    ensure_unique_paths(&notes)?;
    Ok(Batch {
        notes,
        report: Report {
            source: SourceKind::Notion,
            converted: conversions,
            preserved: all_preserved,
            omitted,
            failures: Vec::new(),
        },
    })
}

fn check_input_bounds(files: &[SourceFile], kind: &str) -> Result<(), String> {
    if files.len() > IMPORT_FILE_LIMIT {
        return Err(format!("{kind} input exceeds {IMPORT_FILE_LIMIT} files"));
    }
    let bytes = files
        .iter()
        .fold(0usize, |total, file| total.saturating_add(file.text.len()));
    if bytes > SOURCE_BYTE_LIMIT {
        return Err(format!("{kind} input exceeds the 64 MiB source limit"));
    }
    Ok(())
}

fn relative_path(path: &str) -> Result<String, String> {
    let path = path.replace('\\', "/");
    if path.is_empty() || path.starts_with('/') || path.as_bytes().get(1) == Some(&b':') {
        return Err(format!("input path is not relative: {path:?}"));
    }
    if path
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(format!("input path has an unsafe component: {path:?}"));
    }
    Ok(path)
}

fn has_extension(path: &str, wanted: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case(wanted))
}

fn logseq_destination(path: &str) -> Option<(String, String)> {
    if let Some(rest) = path.strip_prefix("pages/") {
        if !has_extension(rest, "md") {
            return None;
        }
        let path = rest
            .split('/')
            .map(|part| part.replace('_', " "))
            .collect::<Vec<_>>()
            .join("/");
        let path = path.rsplit_once('.').map(|(stem, _)| stem)?;
        let title = path.rsplit('/').next()?.to_owned();
        return Some((format!("{path}.md"), title));
    }
    let rest = path.strip_prefix("journals/")?;
    if !has_extension(rest, "md") || rest.contains('/') {
        return None;
    }
    let stem = rest.rsplit_once('.').map(|(stem, _)| stem)?;
    let date = journal_date(stem)?;
    Some((format!("journal/{date}.md"), date))
}

fn journal_date(stem: &str) -> Option<String> {
    let bytes = stem.as_bytes();
    if bytes.len() != 10
        || bytes.get(4) != Some(&b'_')
        || bytes.get(7) != Some(&b'_')
        || !(0..4).all(|index| bytes.get(index).is_some_and(u8::is_ascii_digit))
        || !(5..7).all(|index| bytes.get(index).is_some_and(u8::is_ascii_digit))
        || !(8..10).all(|index| bytes.get(index).is_some_and(u8::is_ascii_digit))
    {
        return None;
    }
    let month = stem.get(5..7)?.parse::<u8>().ok()?;
    let day = stem.get(8..10)?.parse::<u8>().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(stem.replace('_', "-"))
}

fn logseq_source(source: &str) -> Result<(String, usize), String> {
    let parts = collect_logseq_parts(source)?;
    let indexed_properties =
        parts
            .page
            .len()
            .saturating_add(if parts.blocks.is_empty() { 0 } else { 1 });
    if indexed_properties > crate::vault::properties::NOTE_PROPERTY_LIMIT {
        return Err(format!(
            "Logseq page exceeds Mneme's {} indexed-property limit",
            crate::vault::properties::NOTE_PROPERTY_LIMIT
        ));
    }
    let property_count = parts.property_count;
    Ok((render_logseq_source(parts), property_count))
}

fn collect_logseq_parts(source: &str) -> Result<LogseqParts, String> {
    let mut properties = LogseqProperties {
        page: Vec::with_capacity(crate::vault::properties::NOTE_PROPERTY_LIMIT),
        blocks: Vec::with_capacity(IMPORT_CONSTRUCT_LIMIT),
        count: 0,
    };
    let mut body = String::with_capacity(source.len());
    let mut has_body_line = false;
    let mut is_first_block = true;
    for (line_index, raw_line) in source.split_inclusive('\n').enumerate() {
        let line = raw_line
            .strip_suffix("\r\n")
            .or_else(|| raw_line.strip_suffix('\n'))
            .unwrap_or(raw_line);
        if line.trim().is_empty() {
            if is_first_block {
                is_first_block = false;
            }
            let (next_body, next_has_body_line) = append_logseq_body(body, line, has_body_line);
            body = next_body;
            has_body_line = next_has_body_line;
            continue;
        }
        let Some((key, value)) = property(line) else {
            let (next_body, next_has_body_line) = append_logseq_body(body, line, has_body_line);
            body = next_body;
            has_body_line = next_has_body_line;
            continue;
        };
        properties = append_logseq_property(
            properties,
            LogseqPropertyInput {
                line,
                key,
                value,
                line_index,
                is_first_block,
            },
        )?;
    }
    if has_body_line && source.ends_with('\n') {
        body.push('\n');
    }
    Ok(LogseqParts {
        page: properties.page,
        blocks: properties.blocks,
        body,
        property_count: properties.count,
    })
}

fn append_logseq_property(
    mut properties: LogseqProperties,
    input: LogseqPropertyInput<'_>,
) -> Result<LogseqProperties, String> {
    let LogseqPropertyInput {
        line,
        key,
        value,
        line_index,
        is_first_block,
    } = input;
    properties.count = properties.count.saturating_add(1);
    if properties.count > IMPORT_CONSTRUCT_LIMIT {
        return Err(format!(
            "more than {IMPORT_CONSTRUCT_LIMIT} Logseq properties"
        ));
    }
    let trimmed = line.trim();
    let is_bullet_property = trimmed.starts_with("- ") || trimmed.starts_with("* ");
    if is_first_block && !is_bullet_property {
        match properties
            .page
            .iter_mut()
            .find(|(existing, _)| existing.eq_ignore_ascii_case(key))
        {
            Some((_, values)) => values.push(value.to_owned()),
            None => {
                if properties.page.len() >= crate::vault::properties::NOTE_PROPERTY_LIMIT {
                    return Err(format!(
                        "Logseq page exceeds Mneme's {} indexed-property limit",
                        crate::vault::properties::NOTE_PROPERTY_LIMIT
                    ));
                }
                properties
                    .page
                    .push((key.to_owned(), vec![value.to_owned()]));
            }
        }
    } else {
        if properties.page.len() >= crate::vault::properties::NOTE_PROPERTY_LIMIT {
            return Err(format!(
                "Logseq page exceeds Mneme's {} indexed-property limit",
                crate::vault::properties::NOTE_PROPERTY_LIMIT
            ));
        }
        properties.blocks.push(format!(
            "line {}: {key}:: {value}",
            line_index.saturating_add(1)
        ));
    }
    Ok(properties)
}

fn append_logseq_body(mut body: String, line: &str, has_previous: bool) -> (String, bool) {
    if has_previous {
        body.push('\n');
    }
    body.push_str(line);
    (body, true)
}

fn render_logseq_source(parts: LogseqParts) -> String {
    let mut output = String::new();
    let has_properties = !parts.page.is_empty() || !parts.blocks.is_empty();
    if has_properties {
        output.push_str("---\n");
        for (key, values) in parts.page {
            if values.len() == 1 {
                if let Some(value) = values.first() {
                    output.push_str(&key);
                    output.push_str(": ");
                    output.push_str(&front_value(value));
                    output.push('\n');
                }
            } else {
                output.push_str(&key);
                output.push_str(":\n");
                for value in values {
                    output.push_str("  - ");
                    output.push_str(&front_value(&value));
                    output.push('\n');
                }
            }
        }
        if !parts.blocks.is_empty() {
            output.push_str("logseq_block_properties:\n");
            for value in parts.blocks {
                output.push_str("  - ");
                output.push_str(&front_value(&value));
                output.push('\n');
            }
        }
        output.push_str("---\n");
    }
    output.push_str(&parts.body);
    output
}

fn property(line: &str) -> Option<(&str, &str)> {
    let line = line
        .trim()
        .strip_prefix("- ")
        .or_else(|| line.trim().strip_prefix("* "))
        .unwrap_or_else(|| line.trim());
    let (key, value) = line.split_once("::")?;
    let key = key.trim();
    (!key.is_empty()).then_some((key, value.trim()))
}

fn kept_constructs(
    path: &str,
    source: &str,
    source_kind: SourceKind,
) -> Result<Vec<Preserved>, String> {
    let mut kept = Vec::with_capacity(IMPORT_CONSTRUCT_LIMIT.saturating_mul(2));
    let reference_reason = match source_kind {
        SourceKind::Logseq => "Logseq block reference is kept as written",
        SourceKind::Notion => "block reference in Markdown is kept as written",
    };
    let macro_reason = match source_kind {
        SourceKind::Logseq => "Logseq macro is kept as written",
        SourceKind::Notion => "macro in Markdown is kept as written",
    };
    for (open, close, reason) in [("((", "))", reference_reason), ("{{", "}}", macro_reason)] {
        kept.extend(find_constructs(path, source, open, close, reason)?);
    }
    Ok(kept)
}

fn find_constructs(
    path: &str,
    source: &str,
    opening: &str,
    closing: &str,
    reason: &str,
) -> Result<Vec<Preserved>, String> {
    let mut entries = Vec::with_capacity(IMPORT_CONSTRUCT_LIMIT);
    let mut rest = source;
    while let Some((_, candidate)) = rest.split_once(opening) {
        let Some((construct, after)) = candidate.split_once(closing) else {
            break;
        };
        if entries.len() >= IMPORT_CONSTRUCT_LIMIT {
            return Err(format!(
                "more than {IMPORT_CONSTRUCT_LIMIT} retained constructs"
            ));
        }
        entries.push(Preserved {
            source_path: path.to_owned(),
            text: format!("{opening}{construct}{closing}"),
            reason: reason.to_owned(),
        });
        rest = after;
    }
    Ok(entries)
}

fn notion_page_map(
    pages: &[(String, String)],
) -> Result<std::collections::BTreeMap<String, (String, String)>, String> {
    let mut map = std::collections::BTreeMap::new();
    for (source_path, _) in pages {
        let (path, title) = notion_destination(source_path)?;
        let key = normalize_path(source_path);
        if map.insert(key.clone(), (path, title)).is_some() {
            return Err(format!("Notion pages collide after removing IDs: {key}"));
        }
    }
    Ok(map)
}

fn notion_destination(source_path: &str) -> Result<(String, String), String> {
    let (parent, name) = source_path.rsplit_once('/').unwrap_or(("", source_path));
    let stem = name.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(name);
    let title = without_notion_id(stem);
    if title.is_empty() {
        return Err(format!("Notion page has an empty title: {source_path}"));
    }
    let cleaned_parent = parent
        .split('/')
        .filter(|part| !part.is_empty())
        .map(without_notion_id)
        .collect::<Vec<_>>()
        .join("/");
    let path = if cleaned_parent.is_empty() {
        format!("{title}.md")
    } else {
        format!("{cleaned_parent}/{title}.md")
    };
    Ok((path, title))
}

fn without_notion_id(name: &str) -> String {
    let Some((prefix, suffix)) = name.rsplit_once(' ') else {
        return name.to_owned();
    };
    if suffix.len() == 32 && suffix.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        prefix.to_owned()
    } else {
        name.to_owned()
    }
}

fn normalize_path(path: &str) -> String {
    let decoded = percent_decode(path).unwrap_or_else(|| path.to_owned());
    decoded
        .split('/')
        .map(without_notion_id)
        .collect::<Vec<_>>()
        .join("/")
        .to_lowercase()
}

fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes.get(index) == Some(&b'%') {
            let high = hex_digit(*bytes.get(index.saturating_add(1))?)?;
            let low = hex_digit(*bytes.get(index.saturating_add(2))?)?;
            decoded.push(high.saturating_mul(16).saturating_add(low));
            index = index.saturating_add(3);
        } else {
            decoded.push(bytes[index]);
            index = index.saturating_add(1);
        }
    }
    String::from_utf8(decoded).ok()
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn notion_pages(
    pages: Vec<(String, String)>,
    page_map: &std::collections::BTreeMap<String, (String, String)>,
) -> Result<PageConversion, String> {
    let mut notes = Vec::with_capacity(IMPORT_FILE_LIMIT);
    let mut conversions = Vec::with_capacity(IMPORT_FILE_LIMIT);
    let mut preserved = Vec::with_capacity(IMPORT_CONSTRUCT_LIMIT);
    for (source_path, source) in pages {
        let (path, title) = notion_destination(&source_path)?;
        let (source, links, rewritten_links) =
            rewrite_notion_links(&source_path, &source, page_map)?;
        let kept = kept_constructs(&source_path, &source, SourceKind::Notion)?;
        let total = preserved
            .len()
            .saturating_add(links.len())
            .saturating_add(kept.len());
        if total > IMPORT_CONSTRUCT_LIMIT {
            return Err(format!(
                "more than {IMPORT_CONSTRUCT_LIMIT} retained constructs"
            ));
        }
        preserved.extend(links);
        preserved.extend(kept);
        conversions.push(Conversion {
            source_path: source_path.clone(),
            path: path.clone(),
            title: title.clone(),
            detail: format!("Markdown page; {rewritten_links} local link(s) rewritten"),
            is_imported: false,
        });
        notes.push(ConvertedNote {
            source_path,
            path,
            title,
            source,
        });
    }
    Ok((notes, conversions, preserved))
}

fn next_markdown_link(source: &str, mut search: usize) -> Option<(usize, usize, usize)> {
    while let Some(open_rel) = source.get(search..).and_then(|tail| tail.find('[')) {
        let open = search.saturating_add(open_rel);
        let close_rel = source
            .get(open.saturating_add(1)..)
            .and_then(|tail| tail.find(']'))?;
        let close = open.saturating_add(1).saturating_add(close_rel);
        if source.as_bytes().get(close.saturating_add(1)) != Some(&b'(') {
            search = close.saturating_add(1);
            continue;
        }
        let end_rel = source
            .get(close.saturating_add(2)..)
            .and_then(|tail| tail.find(')'))?;
        let end = close.saturating_add(2).saturating_add(end_rel);
        return Some((open, close, end));
    }
    None
}

fn rewrite_notion_links(
    source_path: &str,
    source: &str,
    pages: &std::collections::BTreeMap<String, (String, String)>,
) -> Result<(String, Vec<Preserved>, usize), String> {
    let mut output = String::with_capacity(source.len());
    let mut preserved = Vec::with_capacity(IMPORT_CONSTRUCT_LIMIT);
    let mut emitted = 0usize;
    let mut rewritten_links = 0usize;
    while let Some((open, close, end)) = next_markdown_link(source, emitted) {
        let is_image = open > 0 && source.as_bytes().get(open.saturating_sub(1)) == Some(&b'!');
        let label = source
            .get(open.saturating_add(1)..close)
            .unwrap_or_default();
        let destination = source.get(close.saturating_add(2)..end).unwrap_or_default();
        let cleaned = rewrite_target(source_path, destination, pages);
        let preserved_start = if is_image {
            open.saturating_sub(1)
        } else {
            open
        };
        match (is_image, cleaned) {
            (false, Some((target, anchor))) if !label.contains(['[', ']']) => {
                output.push_str(source.get(emitted..open).unwrap_or_default());
                output.push_str(&format!("[[{target}{anchor}|{label}]]"));
                rewritten_links = rewritten_links.saturating_add(1);
            }
            _ => {
                if preserved.len() >= IMPORT_CONSTRUCT_LIMIT {
                    return Err(format!(
                        "more than {IMPORT_CONSTRUCT_LIMIT} retained constructs"
                    ));
                }
                output.push_str(source.get(emitted..open).unwrap_or_default());
                output.push_str(source.get(open..end.saturating_add(1)).unwrap_or_default());
                preserved.push(Preserved {
                    source_path: source_path.to_owned(),
                    text: source
                        .get(preserved_start..end.saturating_add(1))
                        .unwrap_or_default()
                        .to_owned(),
                    reason: if is_image {
                        "Notion image or attachment link is kept as written"
                    } else {
                        "Markdown link has no imported local page target and is kept as written"
                    }
                    .to_owned(),
                });
            }
        }
        emitted = end.saturating_add(1);
    }
    output.push_str(source.get(emitted..).unwrap_or_default());
    Ok((output, preserved, rewritten_links))
}

fn rewrite_target(
    source_path: &str,
    destination: &str,
    pages: &std::collections::BTreeMap<String, (String, String)>,
) -> Option<(String, String)> {
    let destination = destination
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>');
    if destination.starts_with('#') || destination.starts_with("//") || destination.contains("://")
    {
        return None;
    }
    let (path, anchor) = destination
        .split_once('#')
        .map_or((destination, ""), |(path, anchor)| (path, anchor));
    if path.is_empty() || path.contains('?') {
        return None;
    }
    let decoded = percent_decode(path)?;
    let clean = resolve_relative_path(source_path, &decoded)?;
    let with_extension = if clean.rsplit('/').next()?.contains('.') {
        clean
    } else {
        format!("{clean}.md")
    };
    let target_entry = pages.get(&normalize_path(&with_extension))?;
    let target_path = &target_entry.0;
    let target = target_path.strip_suffix(".md").unwrap_or(target_path);
    let anchor = if anchor.is_empty() {
        String::new()
    } else {
        format!("#{anchor}")
    };
    Some((target.to_owned(), anchor))
}

fn resolve_relative_path(source_path: &str, target: &str) -> Option<String> {
    let (parent, _) = source_path.rsplit_once('/').unwrap_or(("", source_path));
    let mut parts = if target.starts_with('/') {
        Vec::new()
    } else {
        parent
            .split('/')
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect()
    };
    for part in target.trim_start_matches('/').split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other.to_owned()),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn notion_database(
    source_path: &str,
    text: &str,
) -> Result<(Vec<ConvertedNote>, ConvertedNote, Vec<Conversion>), String> {
    let records = csv(text)?;
    let Some(header) = records.first() else {
        return Err(format!("CSV database has no header: {source_path}"));
    };
    if header.is_empty() || header.iter().all(|value| value.trim().is_empty()) {
        return Err(format!("CSV database has an empty header: {source_path}"));
    }
    let columns = column_names(header);
    let changed_columns = column_name_changes(header, &columns);
    let database_path = database_path(source_path);
    let database_title = database_title(source_path)?;
    let title_column = header
        .iter()
        .position(|name| name.eq_ignore_ascii_case("name") || name.eq_ignore_ascii_case("title"))
        .unwrap_or(0);
    let (notes, mut conversions) = database_row_items(
        &records,
        DatabaseContext {
            source_path,
            path: &database_path,
            header,
            columns: &columns,
            title_column,
        },
    )?;
    let view_path = format!("{database_path}/Database view.md");
    let view_title = format!("{database_title} database view");
    let view_source = database_view(&database_title, &database_path, &columns);
    conversions.push(Conversion {
        source_path: source_path.to_owned(),
        path: view_path.clone(),
        title: view_title.clone(),
        detail: format!(
            "table view over {} CSV row(s){}",
            records.len().saturating_sub(1),
            if changed_columns.is_empty() {
                String::new()
            } else {
                format!("; column names: {}", changed_columns.join(", "))
            }
        ),
        is_imported: false,
    });
    Ok((
        notes,
        ConvertedNote {
            source_path: source_path.to_owned(),
            path: view_path,
            title: view_title,
            source: view_source,
        },
        conversions,
    ))
}

fn database_row_items(
    records: &[Vec<String>],
    context: DatabaseContext<'_>,
) -> Result<(Vec<ConvertedNote>, Vec<Conversion>), String> {
    let mut notes = Vec::with_capacity(records.len().saturating_sub(1));
    let mut conversions = Vec::with_capacity(records.len().saturating_sub(1));
    for (index, row) in records.iter().enumerate().skip(1) {
        if row.len() != context.header.len() {
            return Err(format!(
                "CSV row {} in {} has {} fields; expected {}",
                index + 1,
                context.source_path,
                row.len(),
                context.header.len()
            ));
        }
        let title = row
            .get(context.title_column)
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .map_or_else(|| format!("Row {index}"), str::to_owned);
        let path = format!(
            "{}/rows/{index:04}-{}.md",
            context.path,
            crate::linking::slug(&title)
        );
        let source = row_source(context.columns, row);
        conversions.push(Conversion {
            source_path: context.source_path.to_owned(),
            path: path.clone(),
            title: title.clone(),
            detail: format!(
                "CSV row {index}; {} properties from columns",
                context.header.len()
            ),
            is_imported: false,
        });
        notes.push(ConvertedNote {
            source_path: format!("{} row {index}", context.source_path),
            path,
            title,
            source,
        });
    }
    Ok((notes, conversions))
}

fn database_path(source_path: &str) -> String {
    let (parent, filename) = source_path.rsplit_once('/').unwrap_or(("", source_path));
    let stem = filename
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(filename);
    let database = without_notion_id(stem);
    if parent.is_empty() {
        format!("databases/{}", crate::linking::slug(&database))
    } else {
        format!("databases/{}/{}", parent, crate::linking::slug(&database))
    }
}

fn database_title(source_path: &str) -> Result<String, String> {
    let filename = source_path.rsplit('/').next().unwrap_or(source_path);
    let stem = filename
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(filename);
    let title = without_notion_id(stem);
    (!title.is_empty())
        .then_some(title)
        .ok_or_else(|| format!("CSV database has an empty title: {source_path}"))
}

fn column_names(header: &[String]) -> Vec<String> {
    let mut names: Vec<String> = Vec::with_capacity(header.len());
    for (index, original) in header.iter().enumerate() {
        let normalized = original
            .trim()
            .chars()
            .map(|character| {
                if character.is_alphanumeric() || matches!(character, '-' | '_' | ' ') {
                    character
                } else {
                    '-'
                }
            })
            .collect::<String>();
        let base = normalized.trim().trim_matches('-');
        let base = if base.is_empty() {
            format!("column-{}", index.saturating_add(1))
        } else {
            base.to_owned()
        };
        let mut name = base.clone();
        let mut suffix = 2usize;
        while names
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&name))
        {
            name = format!("{base}-{suffix}");
            suffix = suffix.saturating_add(1);
        }
        names.push(name);
    }
    names
}

fn column_name_changes(header: &[String], names: &[String]) -> Vec<String> {
    header
        .iter()
        .zip(names)
        .filter(|(original, normalized)| *original != *normalized)
        .map(|(original, normalized)| {
            format!("{} → {}", inline_code(original), inline_code(normalized))
        })
        .collect()
}

fn row_source(columns: &[String], row: &[String]) -> String {
    let mut source = String::from("---\n");
    for (column, value) in columns.iter().zip(row) {
        source.push_str(column);
        source.push_str(": ");
        source.push_str(&front_value(value));
        source.push('\n');
    }
    source.push_str("---\n");
    source
}

fn front_value(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len().saturating_add(2));
    encoded.push('"');
    for character in value.chars() {
        match character {
            '"' => encoded.push_str("\\\""),
            '\\' => encoded.push_str("\\\\"),
            '\n' => encoded.push_str("\\n"),
            '\r' => encoded.push_str("\\r"),
            '\t' => encoded.push_str("\\t"),
            other => encoded.push(other),
        }
    }
    encoded.push('"');
    encoded
}

fn database_view(title: &str, path: &str, columns: &[String]) -> String {
    let columns = columns.join(", ");
    format!(
        "# {title}\n\nRows from `{path}` are individual notes.\n\n```mneme-view\nlayout: table\nfrom: {path}/rows\ncolumns: title, {columns}\nlimit: 500\n```\n"
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CsvState {
    FieldStart,
    Unquoted,
    Quoted,
    AfterQuote,
}

struct CsvReader {
    records: Vec<Vec<String>>,
    record: Vec<String>,
    field: Vec<u8>,
    state: CsvState,
    is_record_started: bool,
}

impl CsvReader {
    fn empty() -> CsvReader {
        CsvReader {
            records: Vec::with_capacity(CSV_ROW_LIMIT.saturating_add(1)),
            record: Vec::with_capacity(CSV_COLUMN_LIMIT),
            field: Vec::with_capacity(CSV_FIELD_INITIAL_CAPACITY),
            state: CsvState::FieldStart,
            is_record_started: false,
        }
    }

    fn field_complete(self) -> Result<CsvReader, String> {
        let record = finish_csv_field(self.record, self.field)?;
        Ok(CsvReader {
            records: self.records,
            record,
            field: Vec::with_capacity(CSV_FIELD_INITIAL_CAPACITY),
            state: self.state,
            is_record_started: self.is_record_started,
        })
    }

    fn row_complete(self) -> Result<CsvReader, String> {
        let records = finish_csv_row(self.record, self.field, self.records)?;
        Ok(CsvReader {
            records,
            record: Vec::with_capacity(CSV_COLUMN_LIMIT),
            field: Vec::with_capacity(CSV_FIELD_INITIAL_CAPACITY),
            state: CsvState::FieldStart,
            is_record_started: false,
        })
    }

    fn step(mut self, bytes: &[u8], index: usize) -> Result<(CsvReader, usize), String> {
        let byte = bytes
            .get(index)
            .copied()
            .ok_or_else(|| "CSV cursor is outside the input".to_owned())?;
        let next_index = match (self.state, byte) {
            (CsvState::FieldStart, b'"') => {
                self.state = CsvState::Quoted;
                self.is_record_started = true;
                index
            }
            (CsvState::FieldStart, b',') => {
                self = self.field_complete()?;
                self.is_record_started = true;
                index
            }
            (CsvState::Unquoted | CsvState::AfterQuote, b',') => {
                self = self.field_complete()?;
                self.state = CsvState::FieldStart;
                index
            }
            (CsvState::FieldStart | CsvState::Unquoted | CsvState::AfterQuote, b'\n' | b'\r') => {
                let next = consume_record_end(bytes, index, byte)?;
                self = self.row_complete()?;
                next
            }
            (CsvState::Unquoted, b'"') => {
                return Err(format!("quote inside unquoted CSV field at byte {index}"));
            }
            (CsvState::Quoted, b'\r') if bytes.get(index.saturating_add(1)) != Some(&b'\n') => {
                return Err(format!("bare carriage return in CSV field at byte {index}"));
            }
            (CsvState::Quoted, b'"') if bytes.get(index.saturating_add(1)) == Some(&b'"') => {
                self.field.push(b'"');
                index.saturating_add(1)
            }
            (CsvState::Quoted, b'"') => {
                self.state = CsvState::AfterQuote;
                index
            }
            (CsvState::AfterQuote, _) => {
                return Err(format!("unexpected byte after CSV quote at byte {index}"));
            }
            (CsvState::FieldStart, other) => {
                self.field.push(other);
                self.state = CsvState::Unquoted;
                self.is_record_started = true;
                index
            }
            (CsvState::Unquoted | CsvState::Quoted, other) => {
                self.field.push(other);
                index
            }
        };
        if self.field.len() > CSV_FIELD_LIMIT {
            return Err(format!(
                "CSV field exceeds the {CSV_FIELD_LIMIT}-byte limit"
            ));
        }
        if self.record.len() > CSV_COLUMN_LIMIT {
            return Err(format!("CSV exceeds the {CSV_COLUMN_LIMIT}-column limit"));
        }
        Ok((self, next_index))
    }

    fn finish(self) -> Result<Vec<Vec<String>>, String> {
        if self.state == CsvState::Quoted {
            return Err("CSV ends inside a quoted field".to_owned());
        }
        if self.is_record_started || !self.record.is_empty() || !self.field.is_empty() {
            return Ok(self.row_complete()?.records);
        }
        Ok(self.records)
    }
}

fn csv(text: &str) -> Result<Vec<Vec<String>>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let bytes = text.as_bytes();
    if bytes.len() > CSV_BYTE_LIMIT {
        return Err(format!("CSV exceeds the {CSV_BYTE_LIMIT}-byte limit"));
    }
    let mut reader = CsvReader::empty();
    let mut index = 0usize;
    while index < bytes.len() {
        let (next, consumed) = reader.step(bytes, index)?;
        reader = next;
        index = consumed.saturating_add(1);
    }
    reader.finish()
}

fn finish_csv_field(mut record: Vec<String>, field: Vec<u8>) -> Result<Vec<String>, String> {
    if record.len() >= CSV_COLUMN_LIMIT {
        return Err(format!("CSV exceeds the {CSV_COLUMN_LIMIT}-column limit"));
    }
    let value = String::from_utf8(field).map_err(|_| "CSV contains invalid UTF-8".to_owned())?;
    record.push(value);
    Ok(record)
}

fn finish_csv_row(
    record: Vec<String>,
    field: Vec<u8>,
    mut records: Vec<Vec<String>>,
) -> Result<Vec<Vec<String>>, String> {
    let record = finish_csv_field(record, field)?;
    if records.len() >= CSV_ROW_LIMIT.saturating_add(1) {
        return Err(format!("CSV exceeds the {CSV_ROW_LIMIT}-row limit"));
    }
    records.push(record);
    Ok(records)
}

fn consume_record_end(bytes: &[u8], index: usize, byte: u8) -> Result<usize, String> {
    if byte == b'\r' {
        if bytes.get(index.saturating_add(1)) != Some(&b'\n') {
            return Err(format!("bare carriage return at byte {index}"));
        }
        Ok(index.saturating_add(1))
    } else {
        Ok(index)
    }
}

fn ensure_unique_paths(notes: &[ConvertedNote]) -> Result<(), String> {
    let mut paths = std::collections::BTreeSet::new();
    for note in notes {
        if !paths.insert(note.path.to_lowercase()) {
            return Err(format!("multiple imported items map to `{}`", note.path));
        }
    }
    Ok(())
}

fn inline_code(text: &str) -> String {
    text.replace('`', "\\`")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, text: &str) -> SourceFile {
        SourceFile {
            path: path.to_owned(),
            text: text.to_owned(),
        }
    }

    #[test]
    fn logseq_converts_page_and_block_properties_and_keeps_constructs() {
        let batch = logseq(vec![file(
            "pages/a/b.md",
            "status:: active\ntags:: #work\n\n- item ((block-1))\n  owner:: Lee\n{{embed ((block-2))}}\n",
        )])
        .expect("conversion");
        assert_eq!(batch.notes[0].path, "a/b.md");
        assert_eq!(batch.notes[0].title, "b");
        assert!(batch.notes[0].source.contains("status: \"active\""));
        assert!(batch.notes[0].source.contains("logseq_block_properties:"));
        assert!(batch.notes[0].source.contains("line 5: owner:: Lee"));
        assert!(!batch.notes[0].source.contains("[["));
        assert!(
            crate::linking::tags::of_source(&batch.notes[0].source, crate::Format::Markdown)
                .contains(&"work".to_owned())
        );
        assert!(batch.notes[0].source.contains("((block-1))"));
        assert_eq!(batch.report.preserved.len(), 3);
        assert_eq!(batch.report.preserved[0].text, "((block-1))");
        assert_eq!(batch.report.preserved[1].text, "((block-2))");
        assert_eq!(batch.report.preserved[2].text, "{{embed ((block-2))}}");
    }

    #[test]
    fn logseq_bullet_properties_are_kept_as_block_properties() {
        let batch = logseq(vec![file("pages/Plan.md", "title:: Plan\n- owner:: Lee\n")])
            .expect("conversion");
        assert!(batch.notes[0].source.contains("logseq_block_properties:"));
        assert!(batch.notes[0].source.contains("line 2: owner:: Lee"));
        assert!(!batch.notes[0].source.contains("- owner:: Lee"));
    }

    #[test]
    fn logseq_removes_property_lines_without_adding_a_trailing_body_newline() {
        let batch =
            logseq(vec![file("pages/Plan.md", "body text\nstatus:: active")]).expect("conversion");
        assert_eq!(
            batch.notes[0].source,
            "---\nstatus: \"active\"\n---\nbody text"
        );
    }

    #[test]
    fn logseq_pages_over_the_indexed_property_limit_are_reported_not_imported() {
        let source = (0..=crate::vault::properties::NOTE_PROPERTY_LIMIT)
            .map(|index| format!("field-{index}:: value\n"))
            .collect::<String>();
        let batch = logseq(vec![file("pages/Too many.md", &source)]).expect("batch report");
        assert!(batch.notes.is_empty());
        assert!(
            batch.report.omitted[0]
                .reason
                .contains("indexed-property limit")
        );
    }

    #[test]
    fn logseq_journals_use_daily_note_paths_and_invalid_dates_are_ignored() {
        let batch = logseq(vec![
            file("journals/2026_11_15.md", "Today\n"),
            file("journals/2026_13_15.md", "bad\n"),
        ])
        .expect("conversion");
        assert_eq!(batch.notes.len(), 1);
        assert_eq!(batch.notes[0].path, "journal/2026-11-15.md");
    }

    #[test]
    fn notion_removes_ids_rewrites_local_links_and_builds_csv_rows_and_view() {
        let page_id = "0123456789abcdef0123456789abcdef";
        let target_id = "abcdef0123456789abcdef0123456789";
        let batch = notion(vec![
            file(
                &format!("Home {page_id}.md"),
                &format!(
                    "[Target](Target%20{target_id}.md) and [web](https://example.test) and ![diagram](chart.svg)"
                ),
            ),
            file(&format!("Target {target_id}.md"), "# target\n"),
            file("Tasks.csv", "Name,Status\r\nWrite parser,Doing\r\n"),
        ])
        .expect("conversion");
        assert_eq!(batch.notes[0].path, "Home.md");
        assert!(batch.notes[0].source.contains("[[Target|Target]]"));
        assert_eq!(batch.report.preserved.len(), 2);
        assert_eq!(batch.report.preserved[1].text, "![diagram](chart.svg)");
        assert_eq!(
            batch.notes[2].path,
            "databases/tasks/rows/0001-write-parser.md"
        );
        assert!(batch.notes[2].source.contains("Status: \"Doing\""));
        assert!(batch.notes[3].source.contains("```mneme-view"));
        assert!(batch.notes[3].source.contains("from: databases/tasks/rows"));
    }

    #[test]
    fn invalid_notion_csv_is_reported_without_discarding_valid_pages() {
        let batch = notion(vec![
            file("Home.md", "# Home\n"),
            file("Tasks.csv", "Name,Status\r\nWrite notes,\"unclosed\r\n"),
        ])
        .expect("valid page and report");
        assert_eq!(batch.notes.len(), 1);
        assert_eq!(batch.notes[0].path, "Home.md");
        assert_eq!(batch.report.omitted[0].source_path, "Tasks.csv");
        assert!(batch.report.omitted[0].reason.contains("quoted field"));
    }

    #[test]
    fn notion_reports_csv_property_name_normalization() {
        let batch = notion(vec![file(
            "Tasks.csv",
            "Name,Status/State,Status/State\nTask,Doing,Blocked\n",
        )])
        .expect("conversion");
        let view = batch
            .report
            .converted
            .iter()
            .find(|entry| entry.path == "databases/tasks/Database view.md")
            .expect("database view conversion");
        assert!(view.detail.contains("Status/State → Status-State"));
        assert!(view.detail.contains("Status/State → Status-State-2"));
        assert!(batch.notes[0].source.contains("Status-State: \"Doing\""));
        assert!(
            batch.notes[0]
                .source
                .contains("Status-State-2: \"Blocked\"")
        );
    }

    #[test]
    fn csv_supports_quotes_commas_embedded_newlines_and_rejects_malformed_input() {
        assert_eq!(
            csv("Name,Text\r\nA,\"one, two\"\r\nB,\"line 1\r\nline 2\"\r\n").expect("CSV"),
            vec![
                vec!["Name".to_owned(), "Text".to_owned()],
                vec!["A".to_owned(), "one, two".to_owned()],
                vec!["B".to_owned(), "line 1\r\nline 2".to_owned()],
            ]
        );
        assert!(csv("a,b\r\nx,\"broken\n").is_err());
        assert!(csv("a\rbroken").is_err());
        let value = "one, \"two\"\nthree\\four\r\nfive\t";
        let source = row_source(&["Text".to_owned()], &[value.to_owned()]);
        let properties = crate::vault::properties::of_source(&source, crate::Format::Markdown);
        let text = crate::vault::properties::value_of(&properties, "Text")
            .expect("the imported cell is a property");
        assert_eq!(text.value, value);
    }

    #[test]
    fn csv_enforces_field_and_row_bounds() {
        let long_field = "x".repeat(CSV_FIELD_LIMIT.saturating_add(1));
        assert!(csv(&long_field).is_err());

        let mut many_rows = String::with_capacity(CSV_ROW_LIMIT.saturating_add(2) * 2);
        for _ in 0..CSV_ROW_LIMIT.saturating_add(2) {
            many_rows.push_str("x\n");
        }
        assert!(csv(&many_rows).is_err());
    }
}
