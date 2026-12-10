//! Block-level code, diagram, math, quote, list, heading, and inline span parsers.

use super::*;

pub(super) fn code_block(language: Option<String>, lines: Vec<String>, steps: &mut usize) -> Block {
    if language
        .as_deref()
        .is_some_and(|name| name.eq_ignore_ascii_case("mermaid"))
    {
        return diagram_block(lines, steps);
    }
    let (highlighted, highlight_error) = match language.as_deref() {
        Some(name) => {
            let work = lines.iter().fold(0usize, |total, line| {
                total.saturating_add(line.len()).saturating_add(1)
            });
            *steps = steps.saturating_add(work);
            match rich::code::highlight(name, &lines) {
                Ok(Some(report)) => (Some(report.lines), None),
                Ok(None) => (None, None),
                Err(reason) => (None, Some(reason.to_owned())),
            }
        }
        None => (None, None),
    };
    Block::Code {
        language,
        lines,
        highlighted,
        highlight_error,
    }
}

pub(super) fn diagram_block(lines: Vec<String>, steps: &mut usize) -> Block {
    let source = lines.join("\n");
    let outcome = rich::diagram::parse(&source);
    *steps = steps.saturating_add(outcome.steps);
    let drawing = outcome.result.and_then(|model| {
        let layout_steps = match &model {
            rich::diagram::Model::Flowchart { nodes, edges, .. } => {
                nodes.len().saturating_add(edges.len())
            }
            rich::diagram::Model::Sequence {
                participants,
                events,
            } => participants.len().saturating_add(events.len()),
        };
        *steps = steps.saturating_add(layout_steps);
        rich::diagram::layout(&model)
    });
    Block::Diagram { source, drawing }
}

pub(super) fn math_block(
    kind: &str,
    lines: &[String],
    steps: &mut usize,
    is_unclosed: bool,
) -> Block {
    let body = lines.join("\n");
    *steps = steps.saturating_add(body.len());
    let source = format!("[{kind}]\n++++\n{body}\n++++");
    let layout = if is_unclosed {
        Err("malformed formula: unclosed AsciiDoc math block".to_owned())
    } else {
        let outcome = rich::math::layout(&body);
        *steps = steps.saturating_add(outcome.steps);
        outcome.result
    };
    Block::Math {
        source,
        layout,
        is_display: true,
    }
}

/// `|===` or a longer run of `=` after the `|`.
pub(super) fn is_table_delimiter(trimmed: &str) -> bool {
    trimmed
        .strip_prefix('|')
        .is_some_and(|rest| rest.len() >= 3 && rest.bytes().all(|byte| byte == b'='))
}

/// A checklist box at the start of a list item's text and the text after it.
pub(super) fn task_box(text: &str) -> Option<(bool, &str)> {
    let is_done = match text.get(..4)? {
        "[ ] " => false,
        "[x] " | "[X] " | "[*] " => true,
        _ => return None,
    };
    Some((is_done, text[4..].trim_start()))
}

pub(super) fn quote_lines(lines: &[String], steps: &mut usize) -> Vec<Vec<Span>> {
    lines
        .iter()
        .map(|line| parse_inline_counted(line, steps))
        .filter(|spans| !spans.is_empty())
        .collect()
}

pub(super) fn flush_paragraph(
    paragraph: &mut Vec<String>,
    blocks: &mut Vec<Block>,
    steps: &mut usize,
) {
    if paragraph.is_empty() {
        return;
    }
    let lines = std::mem::take(paragraph);
    let mut spans = Vec::with_capacity(lines.len());
    let mut buffer = String::new();
    for line in &lines {
        let is_hard_break = line.ends_with(" +");
        let text = if is_hard_break {
            line.trim_end_matches(" +")
        } else {
            line.as_str()
        };
        if !buffer.is_empty() {
            buffer.push(' ');
        }
        buffer.push_str(text);
        if is_hard_break {
            spans.extend(parse_inline_counted(&buffer, steps));
            spans.push(Span::LineBreak);
            buffer.clear();
        }
    }
    if !buffer.is_empty() {
        spans.extend(parse_inline_counted(&buffer, steps));
    }
    if !spans.is_empty() {
        blocks.push(Block::Paragraph(spans));
    }
}

pub(super) fn flush_list(list: &mut Option<(ListKind, Vec<ListItem>)>, blocks: &mut Vec<Block>) {
    if let Some((kind, items)) = list.take()
        && !items.is_empty()
    {
        blocks.push(Block::List { kind, items });
    }
}

pub(super) fn is_delimiter(line: &str, character: char, steps: &mut usize) -> bool {
    if line.len() < 4 {
        return false;
    }
    for candidate in line.chars() {
        *steps = steps.saturating_add(1);
        if candidate != character {
            return false;
        }
    }
    true
}

pub(super) fn parse_heading(line: &str, steps: &mut usize) -> Option<(u8, String)> {
    let mut level = 0;
    for character in line.chars() {
        *steps = steps.saturating_add(1);
        if character != '=' {
            break;
        }
        level += 1;
    }
    if level == 0 || level > 6 {
        return None;
    }
    let rest = line.get(level..)?;
    let text = rest.trim();
    if text.is_empty() || !rest.starts_with(' ') {
        return None;
    }
    Some((u8::try_from(level).ok()?, text.to_owned()))
}

pub(super) fn parse_list_item<'line>(
    line: &'line str,
    steps: &mut usize,
) -> Option<(ListKind, usize, &'line str)> {
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    let depth = (indent / 2).min(4);
    let marker = trimmed.chars().next()?;
    let mut count = 0;
    for character in trimmed.chars() {
        *steps = steps.saturating_add(1);
        if character != marker {
            break;
        }
        count += 1;
    }
    let rest = trimmed.get(count..)?;
    if !rest.starts_with(' ') {
        return None;
    }
    let text = rest.trim_start();
    if text.is_empty() {
        return None;
    }
    match marker {
        '*' if count <= 5 => Some((ListKind::Bullets, depth + count - 1, text)),
        '.' if count <= 5 => Some((ListKind::Ordered, depth + count - 1, text)),
        _ => None,
    }
}

pub(super) fn parse_admonition(line: &str) -> Option<(AdmonitionKind, &str)> {
    for (prefix, kind) in [
        ("NOTE:", AdmonitionKind::Note),
        ("TIP:", AdmonitionKind::Tip),
        ("IMPORTANT:", AdmonitionKind::Important),
        ("WARNING:", AdmonitionKind::Warning),
        ("CAUTION:", AdmonitionKind::Caution),
    ] {
        if let Some(text) = line.strip_prefix(prefix) {
            let text = text.trim();
            if !text.is_empty() {
                return Some((kind, text));
            }
        }
    }
    None
}

pub(super) fn parse_attribute_line(line: &str) -> Option<Pending> {
    if !line.starts_with('[') || !line.ends_with(']') {
        return None;
    }
    let inner = line.get(1..line.len() - 1)?.trim();
    if inner.eq_ignore_ascii_case("stem") || inner.eq_ignore_ascii_case("latexmath") {
        return Some(Pending::Math(inner.to_owned()));
    }
    if inner.eq_ignore_ascii_case("mermaid") {
        return Some(Pending::Source(Some("mermaid".to_owned())));
    }
    if inner.eq_ignore_ascii_case("quote") {
        return Some(Pending::Quote);
    }
    if inner.eq_ignore_ascii_case("note") {
        return Some(Pending::Admonition(AdmonitionKind::Note));
    }
    if inner.eq_ignore_ascii_case("tip") {
        return Some(Pending::Admonition(AdmonitionKind::Tip));
    }
    if inner.eq_ignore_ascii_case("important") {
        return Some(Pending::Admonition(AdmonitionKind::Important));
    }
    if inner.eq_ignore_ascii_case("warning") {
        return Some(Pending::Admonition(AdmonitionKind::Warning));
    }
    if inner.eq_ignore_ascii_case("caution") {
        return Some(Pending::Admonition(AdmonitionKind::Caution));
    }
    if let Some(rest) = inner.strip_prefix("source") {
        let language = rest
            .split(',')
            .nth(1)
            .map(str::trim)
            .filter(|language| !language.is_empty())
            .map(str::to_owned);
        return Some(Pending::Source(language));
    }
    let has_header_option = inner.contains("%header")
        || inner.contains("options=\"header\"")
        || inner.contains("options=header");
    if has_header_option {
        return Some(Pending::TableHeader);
    }
    Some(Pending::None)
}

pub(super) fn is_document_attribute(line: &str) -> bool {
    line.starts_with(':') && (line.ends_with(':') || line.contains(": "))
}

pub(super) fn is_block_macro(line: &str) -> bool {
    ["include::", "image::", "ifdef::", "ifndef::", "endif::"]
        .iter()
        .any(|prefix| line.starts_with(prefix))
}

/// Parse a single-line `image::TARGET[caption]` block without resolving any
/// filesystem path or URL. The pinned target grammar is owned by mneme-doc.
pub(super) fn parse_image_macro(
    line: &str,
) -> Option<(String, Option<mneme_doc::SourcePin>, String)> {
    let (target, caption) = mneme_doc::images::parse_block(line)?;
    let target = if target.len() <= 128 {
        target.to_owned()
    } else {
        String::new()
    };
    let pin = mneme_doc::images::parse_target(&target).ok();
    Some((target, pin, caption.into_owned()))
}

/// Parse inline spans. Unknown or unterminated markup stays literal text.
#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
pub fn parse_inline(text: &str) -> Vec<Span> {
    let mut steps = 0;
    parse_inline_counted(text, &mut steps)
}

pub(super) fn parse_inline_counted(text: &str, steps: &mut usize) -> Vec<Span> {
    let initial_steps = *steps;
    let character_count = text.chars().count();
    *steps = steps.saturating_add(character_count);
    let mut characters = Vec::with_capacity(character_count);
    characters.extend(text.chars());
    let mut spans = Vec::with_capacity(characters.len());
    let mut text_run = String::with_capacity(text.len());
    let mut index = 0;
    while index < characters.len() {
        let budget = character_count.saturating_mul(10).saturating_add(1);
        if steps.saturating_sub(initial_steps) > budget {
            text_run.extend(characters[index..].iter());
            *steps = steps.saturating_add(characters.len().saturating_sub(index));
            break;
        }
        *steps = steps.saturating_add(1);
        if characters[index] == '\\'
            && let Some(next) = characters.get(index + 1)
        {
            text_run.push(*next);
            index += 2;
            continue;
        }
        if let Some(next) =
            parse_inline_markup(&characters, index, &mut text_run, &mut spans, steps)
        {
            index = next;
            continue;
        }
        if let Some((target, next)) = parse_url(&characters, index, steps) {
            flush_text(&mut text_run, &mut spans);
            spans.push(Span::Link {
                label: target.clone(),
                target,
                wiki: false,
            });
            index = next;
            continue;
        }
        text_run.push(characters[index]);
        index += 1;
    }
    flush_text(&mut text_run, &mut spans);
    spans
}

pub(super) fn parse_inline_markup(
    characters: &[char],
    index: usize,
    text_run: &mut String,
    spans: &mut Vec<Span>,
    steps: &mut usize,
) -> Option<usize> {
    if let Some(next) = parse_inline_special(characters, index, text_run, spans, steps) {
        return Some(next);
    }
    let character = characters[index];
    if character == '`'
        && let Some(end) = find_unescaped(characters, index + 1, '`', steps)
    {
        flush_text(text_run, spans);
        spans.push(Span::Code(characters[index + 1..end].iter().collect()));
        return Some(end + 1);
    }
    if character == '*'
        && characters.get(index + 1) != Some(&'*')
        && let Some(end) = find_unescaped(characters, index + 1, '*', steps)
    {
        flush_text(text_run, spans);
        spans.push(Span::Strong(characters[index + 1..end].iter().collect()));
        return Some(end + 1);
    }
    if character == '_'
        && let Some(end) = find_unescaped(characters, index + 1, '_', steps)
    {
        flush_text(text_run, spans);
        spans.push(Span::Emphasis(characters[index + 1..end].iter().collect()));
        return Some(end + 1);
    }
    parse_inline_link(characters, index, text_run, spans, steps)
}

pub(super) fn parse_inline_special(
    characters: &[char],
    index: usize,
    text_run: &mut String,
    spans: &mut Vec<Span>,
    steps: &mut usize,
) -> Option<usize> {
    if characters[index] == '$' {
        return parse_dollar_math(characters, index, text_run, spans, steps);
    }
    let macros = ["footnote:[", "stem:[", "latexmath:["];
    let prefix = macros
        .iter()
        .find(|prefix| starts_with(characters, index, prefix, steps))?;
    parse_asciidoc_macro(AsciidocMacro {
        characters,
        index,
        prefix,
        text_run,
        spans,
        steps,
    })
}

pub(super) fn parse_dollar_math(
    characters: &[char],
    index: usize,
    text_run: &mut String,
    spans: &mut Vec<Span>,
    steps: &mut usize,
) -> Option<usize> {
    if characters.get(index + 1) == Some(&'$') {
        return None;
    }
    let close = bounded_delimiter(characters, index + 1, '$', rich::math::SOURCE_LIMIT, steps);
    let inner_end = close.unwrap_or(characters.len());
    let raw_end = close.map_or(characters.len(), |end| end + 1);
    let raw: String = characters[index..raw_end].iter().collect();
    let inner: String = characters[index + 1..inner_end].iter().collect();
    flush_text(text_run, spans);
    if let Some(close) = close {
        let outcome = rich::math::layout(&inner);
        *steps = steps.saturating_add(outcome.steps);
        spans.push(Span::Math {
            source: raw,
            layout: outcome.result,
        });
        Some(close + 1)
    } else {
        spans.push(Span::Math {
            source: raw,
            layout: Err("malformed formula: missing closing dollar delimiter".to_owned()),
        });
        Some(characters.len())
    }
}

pub(super) struct AsciidocMacro<'a> {
    characters: &'a [char],
    index: usize,
    prefix: &'a str,
    text_run: &'a mut String,
    spans: &'a mut Vec<Span>,
    steps: &'a mut usize,
}

pub(super) fn parse_asciidoc_macro(input: AsciidocMacro<'_>) -> Option<usize> {
    let AsciidocMacro {
        characters,
        index,
        prefix,
        text_run,
        spans,
        steps,
    } = input;
    let body_start = index.saturating_add(prefix.chars().count());
    let Some(close) =
        bounded_delimiter(characters, body_start, ']', rich::math::SOURCE_LIMIT, steps)
    else {
        let raw: String = characters[index..].iter().collect();
        flush_text(text_run, spans);
        if prefix == "footnote:[" {
            spans.push(Span::FootnoteReference {
                label: String::new(),
                source: raw,
                body: None,
                number: None,
                reason: Some("malformed AsciiDoc footnote: missing closing bracket".to_owned()),
            });
        } else {
            spans.push(Span::Math {
                source: raw,
                layout: Err("malformed AsciiDoc formula: missing closing bracket".to_owned()),
            });
        }
        return Some(characters.len());
    };
    if close <= body_start {
        return None;
    }
    let raw: String = characters[index..=close].iter().collect();
    let body: String = characters[body_start..close].iter().collect();
    flush_text(text_run, spans);
    if prefix == "footnote:[" {
        spans.push(Span::FootnoteReference {
            label: String::new(),
            source: raw,
            body: Some(body),
            number: None,
            reason: None,
        });
    } else {
        let outcome = rich::math::layout(&body);
        *steps = steps.saturating_add(outcome.steps);
        spans.push(Span::Math {
            source: raw,
            layout: outcome.result,
        });
    }
    Some(close + 1)
}

pub(super) fn bounded_delimiter(
    characters: &[char],
    start: usize,
    delimiter: char,
    limit: usize,
    steps: &mut usize,
) -> Option<usize> {
    let end = start.saturating_add(limit).min(characters.len());
    let mut index = start;
    while index < end {
        *steps = steps.saturating_add(1);
        if characters[index] == '\\' {
            index = index.saturating_add(2);
            continue;
        }
        if characters[index] == delimiter {
            return Some(index);
        }
        index = index.saturating_add(1);
    }
    None
}

pub fn markdown_math(rest: &str, steps: &mut usize) -> Option<(usize, Span)> {
    if !rest.starts_with('$') || rest.starts_with("$$") {
        return None;
    }
    let mut close = None;
    let mut is_escaped = false;
    for (index, character) in rest.char_indices().skip(1) {
        *steps = steps.saturating_add(1);
        if index > rich::math::SOURCE_LIMIT {
            break;
        }
        if !is_escaped && character == '$' {
            close = Some(index);
            break;
        }
        is_escaped = character == '\\' && !is_escaped;
    }
    let (consumed, source, inner, error) = match close {
        Some(end) => (end + 1, rest[..=end].to_owned(), &rest[1..end], None),
        None => (
            rest.len(),
            rest.to_owned(),
            &rest[1..],
            Some("malformed formula: missing closing dollar delimiter"),
        ),
    };
    let layout = match error {
        Some(reason) => Err(reason.to_owned()),
        None => {
            let outcome = rich::math::layout(inner);
            *steps = steps.saturating_add(outcome.steps);
            outcome.result
        }
    };
    Some((consumed, Span::Math { source, layout }))
}

pub(super) fn parse_inline_link(
    characters: &[char],
    index: usize,
    text_run: &mut String,
    spans: &mut Vec<Span>,
    steps: &mut usize,
) -> Option<usize> {
    if characters[index] == '['
        && characters.get(index + 1) == Some(&'[')
        && let Some(end) = find_wiki_end(characters, index + 2, steps)
    {
        let raw: String = characters[index + 2..end].iter().collect();
        if let Some((target, label)) = split_wiki_target(&raw) {
            flush_text(text_run, spans);
            spans.push(Span::Link {
                label,
                target,
                wiki: true,
            });
            return Some(end + 2);
        }
    }
    if characters[index] == 'l' && starts_with(characters, index, "link:", steps) {
        let rest_index = index + "link:".chars().count();
        if let Some((target, label, next)) = parse_link_macro(characters, rest_index, steps) {
            flush_text(text_run, spans);
            spans.push(Span::Link {
                label,
                target,
                wiki: false,
            });
            return Some(next);
        }
    }
    None
}

pub(super) fn parse_url(
    characters: &[char],
    start: usize,
    steps: &mut usize,
) -> Option<(String, usize)> {
    if characters[start] != 'h'
        || !(starts_with(characters, start, "http://", steps)
            || starts_with(characters, start, "https://", steps))
    {
        return None;
    }
    let mut end = start;
    while end < characters.len()
        && !characters[end].is_whitespace()
        && characters[end] != ']'
        && characters[end] != ')'
    {
        *steps = steps.saturating_add(1);
        end += 1;
    }
    let target: String = characters[start..end].iter().collect();
    (!target.is_empty()).then_some((target, end))
}

pub(super) fn starts_with(
    characters: &[char],
    start: usize,
    prefix: &str,
    steps: &mut usize,
) -> bool {
    for (index, expected) in (start..).zip(prefix.chars()) {
        *steps = steps.saturating_add(1);
        if characters.get(index) != Some(&expected) {
            return false;
        }
    }
    true
}

pub(super) fn flush_text(text: &mut String, spans: &mut Vec<Span>) {
    if !text.is_empty() {
        spans.push(Span::Text(std::mem::take(text)));
    }
}

pub(super) fn find_unescaped(
    characters: &[char],
    start: usize,
    needle: char,
    steps: &mut usize,
) -> Option<usize> {
    let mut index = start;
    while index < characters.len() {
        *steps = steps.saturating_add(1);
        if characters[index] == '\\' {
            index += 2;
            continue;
        }
        if characters[index] == needle {
            return if index == start { None } else { Some(index) };
        }
        index += 1;
    }
    None
}

pub(super) fn find_wiki_end(characters: &[char], start: usize, steps: &mut usize) -> Option<usize> {
    let mut index = start;
    while index + 1 < characters.len() {
        *steps = steps.saturating_add(1);
        if characters[index] == ']' && characters[index + 1] == ']' {
            return if index == start { None } else { Some(index) };
        }
        if characters[index] == '[' {
            return None;
        }
        index += 1;
    }
    None
}

pub(super) fn split_wiki_target(raw: &str) -> Option<(String, String)> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    // An AsciiDoc inline anchor is `[[id,text]]`; only a pipe introduces an
    // alias in this subset, so a comma without an alias stays an anchor.
    if raw.contains(',') && !raw.contains('|') {
        return None;
    }
    let (target, label) = match raw.split_once('|') {
        Some((target, label)) => (target.trim(), label.trim()),
        None => (raw, raw),
    };
    // The heading after `#` stays in the target, as in Markdown notes, so the
    // link opens at that heading and its hover card shows that section.
    let (note, heading) = target
        .split_once('#')
        .map_or((target, ""), |(note, heading)| {
            (note.trim(), heading.trim())
        });
    if note.is_empty() {
        return None;
    }
    let target = if heading.is_empty() {
        note.to_owned()
    } else {
        format!("{note}#{heading}")
    };
    let label = if label.is_empty() {
        target.clone()
    } else {
        label.to_owned()
    };
    Some((target, label))
}

/// Parse `link:TARGET[LABEL]`.
///
/// The label scan stops at the next `[`, at a line break, and at
/// [`LINK_LABEL_LIMIT`] characters. Without that bound a source made of
/// unclosed `link:a[` runs made each attempt scan to the end of the text,
/// which is quadratic in the input length (DesktopAudit-6).
pub(super) fn parse_link_macro(
    characters: &[char],
    start: usize,
    steps: &mut usize,
) -> Option<(String, String, usize)> {
    let mut index = start;
    while index < characters.len() && characters[index] != '[' {
        *steps = steps.saturating_add(1);
        if characters[index].is_whitespace() {
            return None;
        }
        index += 1;
    }
    if index >= characters.len() {
        return None;
    }
    let target: String = characters[start..index].iter().collect();
    let label_start = index + 1;
    let mut end = label_start;
    while end < characters.len() && end - label_start <= LINK_LABEL_LIMIT {
        *steps = steps.saturating_add(1);
        if characters[end] == ']' {
            break;
        }
        if characters[end] == '[' || characters[end] == '\n' {
            return None;
        }
        end += 1;
    }
    if end >= characters.len() || end - label_start > LINK_LABEL_LIMIT {
        return None;
    }
    let label: String = characters[label_start..end].iter().collect();
    let label = if label.trim().is_empty() {
        target.clone()
    } else {
        label
    };
    Some((target, label, end + 1))
}
