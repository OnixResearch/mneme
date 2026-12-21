//! OOXML content extractors for `.docx`, `.pptx`, and `.xlsx` archives.

use std::collections::BTreeMap;

use super::xml::{self, Event, find_attr};
use super::zip::ZipArchive;

const MAX_SHEET_COLUMNS: usize = 256;
const MAX_SHEET_ROWS: usize = 10_000;

/// Supported Office Open XML document formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum OfficeFormat {
    Docx,
    Pptx,
    Xlsx,
}

impl OfficeFormat {
    /// Detect an Office format from a logical path string's extension.
    pub(crate) fn from_path(path: &str) -> Option<Self> {
        let (_, ext) = path.rsplit_once('.')?;
        if ext.contains('/') || ext.contains('\\') {
            return None;
        }
        Self::from_extension(ext)
    }

    /// Detect an Office format from an OS path's extension.
    pub(crate) fn from_os_path(path: &std::path::Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?;
        Self::from_extension(ext)
    }

    fn from_extension(ext: &str) -> Option<Self> {
        if ext.eq_ignore_ascii_case("docx") {
            Some(Self::Docx)
        } else if ext.eq_ignore_ascii_case("pptx") {
            Some(Self::Pptx)
        } else if ext.eq_ignore_ascii_case("xlsx") {
            Some(Self::Xlsx)
        } else {
            None
        }
    }

    /// Short lowercase format label.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Docx => "docx",
            Self::Pptx => "pptx",
            Self::Xlsx => "xlsx",
        }
    }

    /// Canonical IANA media type for the retained binary original.
    pub(crate) const fn media_type(self) -> &'static str {
        match self {
            Self::Docx => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            Self::Pptx => {
                "application/vnd.openxmlformats-officedocument.presentationml.presentation"
            }
            Self::Xlsx => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        }
    }
}

/// Extracted title and searchable Markdown body from one Office document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExtractedOffice {
    pub(crate) title: String,
    pub(crate) markdown: String,
}

/// Extract structured searchable Markdown from an Office Open XML archive.
pub(crate) fn extract_office(
    format: OfficeFormat,
    bytes: &[u8],
    fallback_title: &str,
) -> Result<ExtractedOffice, String> {
    let archive = ZipArchive::parse(bytes)?;
    let core_title = extract_core_title(&archive)?;
    let title = core_title
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| fallback_title.trim().to_owned());
    let title = if title.is_empty() {
        format!("Untitled {}", format.as_str().to_uppercase())
    } else {
        title
    };

    let body = match format {
        OfficeFormat::Docx => extract_docx(&archive)?,
        OfficeFormat::Pptx => extract_pptx(&archive)?,
        OfficeFormat::Xlsx => extract_xlsx(&archive)?,
    };

    let mut markdown = format!("# {}\n\n", sanitize_inline(&title));
    if !body.trim().is_empty() {
        markdown.push_str(body.trim_end());
        markdown.push('\n');
    }
    Ok(ExtractedOffice { title, markdown })
}

fn extract_core_title(archive: &ZipArchive) -> Result<Option<String>, String> {
    let Some(core_bytes) = archive.get("docProps/core.xml") else {
        return Ok(None);
    };
    let events = xml::parse(core_bytes)?;
    let mut in_title = false;
    let mut title = String::new();
    for event in &events {
        match event {
            Event::Start { local, .. } if local == "title" => {
                in_title = true;
            }
            Event::End { local } if local == "title" => {
                in_title = false;
            }
            Event::Text(text) if in_title => {
                title.push_str(text);
            }
            _ => {}
        }
    }
    let trimmed = title.trim().to_owned();
    if trimmed.is_empty() {
        Ok(None)
    } else {
        Ok(Some(trimmed))
    }
}

fn extract_docx(archive: &ZipArchive) -> Result<String, String> {
    let doc_bytes = archive
        .get("word/document.xml")
        .ok_or_else(|| "DOCX archive is missing word/document.xml".to_owned())?;
    let events = xml::parse(doc_bytes)?;
    let mut state = DocxExtractor::default();
    for event in &events {
        state.handle(event);
    }
    Ok(state.out)
}

#[derive(Default)]
struct DocxExtractor {
    in_body: bool,
    table_depth: usize,
    current_table: Vec<Vec<String>>,
    current_row: Vec<String>,
    current_cell_parts: Vec<String>,
    in_paragraph: bool,
    in_ppr: bool,
    in_text: bool,
    heading_level: Option<u8>,
    is_list_item: bool,
    para_text: String,
    out: String,
}

impl DocxExtractor {
    fn handle(&mut self, event: &Event) {
        match event {
            Event::Start { local, attrs } => self.on_start(local, attrs),
            Event::End { local } => self.on_end(local),
            Event::Text(text) => {
                if self.in_body && self.in_paragraph && self.in_text {
                    self.para_text.push_str(text);
                }
            }
        }
    }

    fn on_start(&mut self, local: &str, attrs: &[(String, String)]) {
        if local == "body" {
            self.in_body = true;
            return;
        }
        if !self.in_body {
            return;
        }
        match local {
            "tbl" => {
                self.table_depth = self.table_depth.saturating_add(1);
                if self.table_depth == 1 {
                    self.current_table.clear();
                }
            }
            "tr" if self.table_depth == 1 => {
                self.current_row.clear();
            }
            "tc" if self.table_depth == 1 => {
                self.current_cell_parts.clear();
            }
            "p" => {
                self.in_paragraph = true;
                self.in_ppr = false;
                self.in_text = false;
                self.heading_level = None;
                self.is_list_item = false;
                self.para_text.clear();
            }
            "pPr" if self.in_paragraph => {
                self.in_ppr = true;
            }
            "pStyle" if self.in_ppr => {
                if let Some(style) = find_attr(attrs, "val") {
                    self.heading_level = parse_docx_heading_level(style);
                }
            }
            "numPr" if self.in_ppr => {
                self.is_list_item = true;
            }
            "t" if self.in_paragraph => {
                self.in_text = true;
            }
            "tab" if self.in_paragraph => {
                self.para_text.push(' ');
            }
            "br" | "cr" if self.in_paragraph => {
                self.para_text.push('\n');
            }
            _ => {}
        }
    }

    fn on_end(&mut self, local: &str) {
        if local == "body" {
            self.in_body = false;
            return;
        }
        if !self.in_body {
            return;
        }
        match local {
            "t" => {
                self.in_text = false;
            }
            "pPr" => {
                self.in_ppr = false;
            }
            "p" if self.in_paragraph => {
                self.finish_paragraph();
            }
            "tc" if self.table_depth == 1 => {
                let cell = self.current_cell_parts.join(" ");
                self.current_row.push(cell);
                self.current_cell_parts.clear();
            }
            "tr" if self.table_depth == 1 => {
                if !self.current_row.is_empty() {
                    let row = std::mem::take(&mut self.current_row);
                    self.current_table.push(row);
                }
            }
            "tbl" if self.table_depth > 0 => {
                if self.table_depth == 1 {
                    let table = std::mem::take(&mut self.current_table);
                    render_markdown_table(&table, &mut self.out);
                }
                self.table_depth = self.table_depth.saturating_sub(1);
            }
            _ => {}
        }
    }

    fn finish_paragraph(&mut self) {
        self.in_paragraph = false;
        self.in_ppr = false;
        self.in_text = false;
        let text = self.para_text.trim().to_owned();
        self.para_text.clear();
        if text.is_empty() {
            return;
        }
        if self.table_depth > 0 {
            self.current_cell_parts.push(text);
            return;
        }
        if let Some(level) = self.heading_level {
            let hashes = "#".repeat(usize::from(level.clamp(2, 6)));
            self.out
                .push_str(&format!("{hashes} {}\n\n", sanitize_inline(&text)));
        } else if self.is_list_item {
            self.out
                .push_str(&format!("- {}\n", sanitize_inline(&text)));
        } else {
            self.out.push_str(&text);
            self.out.push_str("\n\n");
        }
    }
}

fn parse_docx_heading_level(style: &str) -> Option<u8> {
    let lower = style.trim().to_ascii_lowercase();
    if lower == "title" || lower == "heading1" || lower == "heading 1" {
        return Some(2);
    }
    if lower == "subtitle" || lower == "heading2" || lower == "heading 2" {
        return Some(3);
    }
    if let Some(rest) = lower
        .strip_prefix("heading ")
        .or_else(|| lower.strip_prefix("heading"))
        && let Ok(level) = rest.trim().parse::<u8>()
        && (1..=6).contains(&level)
    {
        return Some(level.saturating_add(1).min(6));
    }
    None
}

fn extract_pptx(archive: &ZipArchive) -> Result<String, String> {
    let mut slides: Vec<(u32, &[u8])> = Vec::new();
    for (path, bytes) in archive.iter() {
        if let Some(slide_num) = parse_numbered_xml_path(path, "ppt/slides/slide") {
            slides.push((slide_num, bytes));
        }
    }
    if slides.is_empty() {
        return Err("PPTX archive contains no ppt/slides/slide*.xml entries".to_owned());
    }
    slides.sort_by_key(|(num, _)| *num);

    let mut out = String::new();
    for (slide_num, slide_bytes) in slides {
        let events = xml::parse(slide_bytes)?;
        let slide = extract_single_slide(&events);
        if let Some(title) = slide.title {
            out.push_str(&format!(
                "## Slide {slide_num}: {}\n\n",
                sanitize_inline(&title)
            ));
        } else {
            out.push_str(&format!("## Slide {slide_num}\n\n"));
        }
        for block in slide.blocks {
            match block {
                SlideBlock::Paragraph(text) => {
                    out.push_str(&text);
                    out.push_str("\n\n");
                }
                SlideBlock::Table(rows) => {
                    render_markdown_table(&rows, &mut out);
                }
            }
        }
    }
    Ok(out)
}

enum SlideBlock {
    Paragraph(String),
    Table(Vec<Vec<String>>),
}

struct ExtractedSlide {
    title: Option<String>,
    blocks: Vec<SlideBlock>,
}

#[derive(Default)]
struct SlideExtractor {
    title: Option<String>,
    blocks: Vec<SlideBlock>,
    in_shape: bool,
    shape_is_title: bool,
    table_depth: usize,
    current_table: Vec<Vec<String>>,
    current_row: Vec<String>,
    current_cell_parts: Vec<String>,
    in_paragraph: bool,
    in_text: bool,
    para_text: String,
}

fn extract_single_slide(events: &[Event]) -> ExtractedSlide {
    let mut state = SlideExtractor::default();
    for event in events {
        match event {
            Event::Start { local, attrs } => state.on_start(local, attrs),
            Event::End { local } => state.on_end(local),
            Event::Text(text) => {
                if state.in_paragraph && state.in_text {
                    state.para_text.push_str(text);
                }
            }
        }
    }
    ExtractedSlide {
        title: state.title,
        blocks: state.blocks,
    }
}

impl SlideExtractor {
    fn on_start(&mut self, local: &str, attrs: &[(String, String)]) {
        match local {
            "sp" => {
                self.in_shape = true;
                self.shape_is_title = false;
            }
            "ph" if self.in_shape => {
                if let Some(kind) = find_attr(attrs, "type")
                    && matches!(kind, "title" | "ctrTitle")
                {
                    self.shape_is_title = true;
                }
            }
            "tbl" => {
                self.table_depth = self.table_depth.saturating_add(1);
                if self.table_depth == 1 {
                    self.current_table.clear();
                }
            }
            "tr" if self.table_depth == 1 => {
                self.current_row.clear();
            }
            "tc" if self.table_depth == 1 => {
                self.current_cell_parts.clear();
            }
            "p" => {
                self.in_paragraph = true;
                self.in_text = false;
                self.para_text.clear();
            }
            "t" if self.in_paragraph => {
                self.in_text = true;
            }
            "br" if self.in_paragraph => {
                self.para_text.push('\n');
            }
            _ => {}
        }
    }

    fn on_end(&mut self, local: &str) {
        match local {
            "sp" => {
                self.in_shape = false;
                self.shape_is_title = false;
            }
            "t" => {
                self.in_text = false;
            }
            "p" if self.in_paragraph => {
                self.in_paragraph = false;
                self.in_text = false;
                let text = self.para_text.trim().to_owned();
                self.para_text.clear();
                if text.is_empty() {
                    return;
                }
                if self.table_depth > 0 {
                    self.current_cell_parts.push(text);
                } else if self.shape_is_title && self.title.is_none() {
                    self.title = Some(text);
                } else {
                    self.blocks.push(SlideBlock::Paragraph(text));
                }
            }
            "tc" if self.table_depth == 1 => {
                let cell = self.current_cell_parts.join(" ");
                self.current_row.push(cell);
                self.current_cell_parts.clear();
            }
            "tr" if self.table_depth == 1 => {
                if !self.current_row.is_empty() {
                    let row = std::mem::take(&mut self.current_row);
                    self.current_table.push(row);
                }
            }
            "tbl" if self.table_depth > 0 => {
                if self.table_depth == 1 {
                    let table = std::mem::take(&mut self.current_table);
                    if !table.is_empty() {
                        self.blocks.push(SlideBlock::Table(table));
                    }
                }
                self.table_depth = self.table_depth.saturating_sub(1);
            }
            _ => {}
        }
    }
}

fn extract_xlsx(archive: &ZipArchive) -> Result<String, String> {
    let shared_strings = parse_shared_strings(archive)?;
    let sheets = resolve_xlsx_sheets(archive)?;
    if sheets.is_empty() {
        return Err("XLSX archive contains no xl/worksheets/sheet*.xml entries".to_owned());
    }

    let mut out = String::new();
    for (sheet_name, sheet_bytes) in sheets {
        let rows = parse_worksheet(sheet_bytes, &shared_strings)?;
        out.push_str(&format!("## {}\n\n", sanitize_inline(&sheet_name)));
        render_markdown_table(&rows, &mut out);
    }
    Ok(out)
}

fn parse_shared_strings(archive: &ZipArchive) -> Result<Vec<String>, String> {
    let Some(bytes) = archive.get("xl/sharedStrings.xml") else {
        return Ok(Vec::new());
    };
    let events = xml::parse(bytes)?;
    let mut strings = Vec::new();
    let mut in_si = false;
    let mut phonetic_depth: usize = 0;
    let mut in_t = false;
    let mut current = String::new();

    for event in &events {
        match event {
            Event::Start { local, .. } => match local.as_str() {
                "si" => {
                    in_si = true;
                    current.clear();
                }
                "rPh" if in_si => {
                    phonetic_depth = phonetic_depth.saturating_add(1);
                }
                "t" if in_si && phonetic_depth == 0 => {
                    in_t = true;
                }
                _ => {}
            },
            Event::End { local } => match local.as_str() {
                "t" => {
                    in_t = false;
                }
                "rPh" if phonetic_depth > 0 => {
                    phonetic_depth = phonetic_depth.saturating_sub(1);
                }
                "si" if in_si => {
                    in_si = false;
                    in_t = false;
                    strings.push(std::mem::take(&mut current));
                }
                _ => {}
            },
            Event::Text(text) => {
                if in_si && in_t && phonetic_depth == 0 {
                    current.push_str(text);
                }
            }
        }
    }
    Ok(strings)
}

fn resolve_xlsx_sheets(archive: &ZipArchive) -> Result<Vec<(String, &[u8])>, String> {
    let rels = parse_workbook_rels(archive)?;
    if let Some(workbook_bytes) = archive.get("xl/workbook.xml") {
        let events = xml::parse(workbook_bytes)?;
        let mut resolved = Vec::new();
        for event in &events {
            if let Event::Start { local, attrs } = event
                && local == "sheet"
            {
                let name = find_attr(attrs, "name").unwrap_or("Sheet").to_owned();
                if let Some(rel_id) = find_attr(attrs, "id")
                    && let Some(target) = rels.get(rel_id)
                    && let Some(bytes) = archive.get(target)
                {
                    resolved.push((name, bytes));
                }
            }
        }
        if !resolved.is_empty() {
            return Ok(resolved);
        }
    }

    let mut fallback: Vec<(u32, &[u8])> = Vec::new();
    for (path, bytes) in archive.iter() {
        if let Some(num) = parse_numbered_xml_path(path, "xl/worksheets/sheet") {
            fallback.push((num, bytes));
        }
    }
    fallback.sort_by_key(|(num, _)| *num);
    Ok(fallback
        .into_iter()
        .map(|(num, bytes)| (format!("Sheet {num}"), bytes))
        .collect())
}

fn parse_workbook_rels(archive: &ZipArchive) -> Result<BTreeMap<String, String>, String> {
    let Some(bytes) = archive.get("xl/_rels/workbook.xml.rels") else {
        return Ok(BTreeMap::new());
    };
    let events = xml::parse(bytes)?;
    let mut map = BTreeMap::new();
    for event in &events {
        if let Event::Start { local, attrs } = event
            && local == "Relationship"
            && let Some(id) = find_attr(attrs, "Id")
            && let Some(target) = find_attr(attrs, "Target")
        {
            let normalized = normalize_xl_target(target);
            map.insert(id.to_owned(), normalized);
        }
    }
    Ok(map)
}

fn normalize_xl_target(target: &str) -> String {
    let trimmed = target.trim_start_matches('/');
    if trimmed.starts_with("xl/") {
        trimmed.to_owned()
    } else {
        format!("xl/{trimmed}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CellKind {
    NumericOrString,
    SharedString,
    InlineString,
    Boolean,
}

fn parse_worksheet(bytes: &[u8], shared_strings: &[String]) -> Result<Vec<Vec<String>>, String> {
    let events = xml::parse(bytes)?;
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut in_row = false;
    let mut row_cells: BTreeMap<usize, String> = BTreeMap::new();
    let mut next_col: usize = 0;

    let mut in_cell = false;
    let mut cell_col: usize = 0;
    let mut cell_kind = CellKind::NumericOrString;
    let mut in_value = false;
    let mut in_inline = false;
    let mut in_inline_text = false;
    let mut cell_buf = String::new();

    for event in &events {
        match event {
            Event::Start { local, attrs } => match local.as_str() {
                "row" => {
                    if rows.len() >= MAX_SHEET_ROWS {
                        return Err(format!(
                            "XLSX worksheet exceeds maximum of {MAX_SHEET_ROWS} rows"
                        ));
                    }
                    in_row = true;
                    row_cells.clear();
                    next_col = 0;
                }
                "c" if in_row => {
                    in_cell = true;
                    cell_buf.clear();
                    in_value = false;
                    in_inline = false;
                    in_inline_text = false;
                    cell_col = match find_attr(attrs, "r") {
                        Some(cell_ref) => parse_cell_column(cell_ref)?,
                        None => next_col,
                    };
                    if cell_col >= MAX_SHEET_COLUMNS {
                        return Err(format!(
                            "XLSX cell column index {cell_col} exceeds maximum of {MAX_SHEET_COLUMNS}"
                        ));
                    }
                    next_col = cell_col.saturating_add(1);
                    cell_kind = match find_attr(attrs, "t") {
                        Some("s") => CellKind::SharedString,
                        Some("inlineStr") => CellKind::InlineString,
                        Some("b") => CellKind::Boolean,
                        _ => CellKind::NumericOrString,
                    };
                }
                "v" if in_cell => {
                    in_value = true;
                }
                "is" if in_cell => {
                    in_inline = true;
                }
                "t" if in_cell && in_inline => {
                    in_inline_text = true;
                }
                _ => {}
            },
            Event::End { local } => match local.as_str() {
                "v" => {
                    in_value = false;
                }
                "t" => {
                    in_inline_text = false;
                }
                "is" => {
                    in_inline = false;
                }
                "c" if in_cell => {
                    in_cell = false;
                    let resolved = resolve_cell_value(cell_kind, &cell_buf, shared_strings)?;
                    if !resolved.is_empty() {
                        row_cells.insert(cell_col, resolved);
                    }
                    cell_buf.clear();
                }
                "row" if in_row => {
                    in_row = false;
                    if let Some(dense) = finalize_dense_row(&mut row_cells) {
                        rows.push(dense);
                    }
                }
                _ => {}
            },
            Event::Text(text) => {
                if in_cell
                    && ((cell_kind == CellKind::InlineString && in_inline_text)
                        || (cell_kind != CellKind::InlineString && in_value))
                {
                    cell_buf.push_str(text);
                }
            }
        }
    }
    Ok(rows)
}

fn finalize_dense_row(row_cells: &mut BTreeMap<usize, String>) -> Option<Vec<String>> {
    let &max_col = row_cells.keys().next_back()?;
    let mut dense = vec![String::new(); max_col.saturating_add(1)];
    for (col, val) in std::mem::take(row_cells) {
        if let Some(slot) = dense.get_mut(col) {
            *slot = val;
        }
    }
    Some(dense)
}

fn resolve_cell_value(
    kind: CellKind,
    raw: &str,
    shared_strings: &[String],
) -> Result<String, String> {
    match kind {
        CellKind::SharedString => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Ok(String::new());
            }
            let index = trimmed.parse::<usize>().map_err(|_| {
                format!("XLSX shared string cell contains non-integer index {trimmed:?}")
            })?;
            shared_strings.get(index).cloned().ok_or_else(|| {
                format!(
                    "XLSX shared string index {index} out of bounds (table length {})",
                    shared_strings.len()
                )
            })
        }
        CellKind::Boolean => match raw.trim() {
            "1" | "true" | "TRUE" => Ok("true".to_owned()),
            "0" | "false" | "FALSE" => Ok("false".to_owned()),
            other => Ok(other.to_owned()),
        },
        CellKind::InlineString | CellKind::NumericOrString => Ok(raw.trim().to_owned()),
    }
}

fn parse_cell_column(cell_ref: &str) -> Result<usize, String> {
    let mut col: usize = 0;
    let mut seen_letter = false;
    for byte in cell_ref.bytes() {
        if byte.is_ascii_alphabetic() {
            seen_letter = true;
            let digit =
                usize::from(byte.to_ascii_uppercase().saturating_sub(b'A')).saturating_add(1);
            col = col
                .checked_mul(26)
                .and_then(|value| value.checked_add(digit))
                .ok_or_else(|| format!("XLSX cell reference {cell_ref:?} column overflow"))?;
        } else {
            break;
        }
    }
    if !seen_letter || col == 0 {
        return Err(format!("invalid XLSX cell reference {cell_ref:?}"));
    }
    Ok(col.saturating_sub(1))
}

fn parse_numbered_xml_path(path: &str, prefix: &str) -> Option<u32> {
    let rest = path.strip_prefix(prefix)?;
    let digits = rest.strip_suffix(".xml")?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let number = digits.parse::<u32>().ok()?;
    (number > 0).then_some(number)
}

fn render_markdown_table(rows: &[Vec<String>], out: &mut String) {
    let col_count = rows.iter().map(Vec::len).max().unwrap_or(0);
    if rows.is_empty() || col_count == 0 {
        return;
    }
    write_markdown_row(&rows[0], col_count, out);
    out.push('|');
    for _ in 0..col_count {
        out.push_str(" --- |");
    }
    out.push('\n');
    for row in rows.iter().skip(1) {
        write_markdown_row(row, col_count, out);
    }
    out.push('\n');
}

fn write_markdown_row(row: &[String], col_count: usize, out: &mut String) {
    out.push('|');
    for col in 0..col_count {
        let value = row.get(col).map_or("", String::as_str);
        out.push(' ');
        out.push_str(&escape_table_cell(value));
        out.push_str(" |");
    }
    out.push('\n');
}

fn escape_table_cell(text: &str) -> String {
    sanitize_inline(text).replace('|', "\\|")
}

fn sanitize_inline(text: &str) -> String {
    text.replace("\r\n", " ")
        .replace(['\r', '\n'], " ")
        .trim()
        .to_owned()
}
