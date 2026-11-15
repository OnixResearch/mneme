//! Bounded HTML article extraction for explicitly imported web pages.
//!
//! This is a small tokenizer, not a browser parser. It prefers `article`,
//! `main` and content-labelled regions, falls back to `body`, and drops
//! navigation and executable or decorative content before writing Markdown.

const HTML_LIMIT: usize = 512 * 1_024;
const URL_LIMIT: usize = 8 * 1_024;
const MARKDOWN_LIMIT: usize = 1_024 * 1_024;
const TAG_LIMIT: usize = 100_000;
const DEPTH_LIMIT: usize = 128;
const CANDIDATE_LIMIT: usize = 256;

/// A page's title and extracted readable Markdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Article {
    pub title: String,
    pub markdown: String,
}

/// Extract one bounded HTML page using `page_url` to resolve relative links.
pub fn extract(html: &str, page_url: &str) -> Result<Article, String> {
    if html.len() > HTML_LIMIT {
        return Err(format!(
            "HTML body exceeds the {HTML_LIMIT}-byte clip limit"
        ));
    }
    let base = parse_base(page_url)
        .ok_or_else(|| "page URL must be an absolute HTTP or HTTPS URL".to_owned())?;
    let title = element_text(html, "title").or_else(|| element_text(html, "h1"));
    let range = readable_range(html)?;
    let markdown = render(&html[range], base)?;
    let title = title
        .map(|text| collapse_space(&text).trim().to_owned())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "Web clip".to_owned());
    Ok(Article { title, markdown })
}

/// Whether `value` is an absolute HTTP(S) address suitable for a web request.
pub fn is_http_url(value: &str) -> bool {
    parse_base(value).is_some()
}

#[derive(Clone, Copy)]
struct Span {
    start: usize,
    end: usize,
}

struct Candidate {
    span: Span,
    priority: u8,
}

struct CandidateFrame {
    name: String,
    candidate: Option<usize>,
}

/// Choose the best semantic content region, or the entire document.
fn readable_range(html: &str) -> Result<std::ops::Range<usize>, String> {
    let mut candidates = Vec::new();
    let mut frames: Vec<CandidateFrame> = Vec::new();
    let mut position = 0;
    let mut tags = 0;
    while position < html.len() && tags < TAG_LIMIT {
        let raw = frames.iter().rev().find(|frame| is_raw_tag(&frame.name));
        let (markup, next) = next_markup(html, position, raw.map(|frame| frame.name.as_str()));
        if next <= position {
            break;
        }
        position = next;
        let Some(Markup::Tag(tag)) = markup else {
            continue;
        };
        tags += 1;
        if tag.is_closing {
            (frames, candidates) = close_candidate_frames(frames, candidates, &tag);
        } else {
            let priority = candidate_priority(&tag);
            if priority.is_some() && candidates.len() >= CANDIDATE_LIMIT {
                return Err("HTML has too many readable-content regions".to_owned());
            }
            let candidate = priority.map(|priority| {
                let index = candidates.len();
                candidates.push(Candidate {
                    span: Span {
                        start: tag.end,
                        end: html.len(),
                    },
                    priority,
                });
                index
            });
            if !tag.is_self_closing && !is_void_tag(&tag.name) {
                if frames.len() >= DEPTH_LIMIT {
                    return Err("HTML nesting exceeds the clip limit".to_owned());
                }
                frames.push(CandidateFrame {
                    name: tag.name,
                    candidate,
                });
            } else if let Some(index) = candidate {
                candidates[index].span.end = tag.end;
            }
        }
    }
    if position < html.len() && tags >= TAG_LIMIT {
        return Err("HTML contains too many tags for the clip limit".to_owned());
    }
    let best = candidates.iter().max_by_key(|candidate| {
        (
            candidate.priority,
            candidate.span.end.saturating_sub(candidate.span.start),
        )
    });
    match best {
        Some(candidate) => Ok(candidate.span.start..candidate.span.end),
        None => Ok(0..html.len()),
    }
}

fn close_candidate_frames(
    mut frames: Vec<CandidateFrame>,
    mut candidates: Vec<Candidate>,
    tag: &Tag<'_>,
) -> (Vec<CandidateFrame>, Vec<Candidate>) {
    let Some(index) = frames.iter().rposition(|frame| frame.name == tag.name) else {
        return (frames, candidates);
    };
    while frames.len() > index {
        if let Some(frame) = frames.pop()
            && let Some(candidate) = frame.candidate
        {
            candidates[candidate].span.end = tag.start;
        }
    }
    (frames, candidates)
}

fn candidate_priority(tag: &Tag<'_>) -> Option<u8> {
    if tag.name == "article" {
        return Some(5);
    }
    if tag.name == "main" || attribute(tag.raw, "role").is_some_and(|role| role == "main") {
        return Some(4);
    }
    if tag.name == "body" {
        return Some(1);
    }
    let labels = [attribute(tag.raw, "id"), attribute(tag.raw, "class")];
    labels
        .into_iter()
        .flatten()
        .any(|label| {
            let label = label.to_ascii_lowercase();
            ["article", "content", "entry", "post", "story"]
                .iter()
                .any(|word| label.contains(word))
        })
        .then_some(3)
}

fn is_raw_tag(name: &str) -> bool {
    matches!(name, "script" | "style" | "textarea" | "title" | "pre")
}

fn is_hidden_tag(name: &str) -> bool {
    matches!(
        name,
        "script"
            | "style"
            | "nav"
            | "aside"
            | "footer"
            | "noscript"
            | "template"
            | "form"
            | "iframe"
            | "object"
            | "svg"
    )
}

fn is_void_tag(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

enum Markup<'a> {
    Text(&'a str),
    Tag(Tag<'a>),
    Skip,
}

struct Tag<'a> {
    name: String,
    raw: &'a str,
    start: usize,
    end: usize,
    is_closing: bool,
    is_self_closing: bool,
}

/// Return the next text or tag token; raw-text elements only end at their own close tag.
fn next_markup<'a>(
    html: &'a str,
    position: usize,
    raw_tag: Option<&str>,
) -> (Option<Markup<'a>>, usize) {
    if position >= html.len() {
        return (None, html.len());
    }
    if let Some(name) = raw_tag
        && let Some(close) = closing_tag_position(html, position, name)
    {
        if close > position {
            return (Some(Markup::Text(&html[position..close])), close);
        }
    } else if raw_tag.is_some() {
        return (Some(Markup::Text(&html[position..])), html.len());
    }
    if html[position..].starts_with("<!--") {
        let end = html[position + 4..]
            .find("-->")
            .map(|offset| position + 4 + offset + 3)
            .unwrap_or(html.len());
        return (Some(Markup::Skip), end);
    }
    let Some(relative) = html[position..].find('<') else {
        return (Some(Markup::Text(&html[position..])), html.len());
    };
    let start = position + relative;
    if start > position {
        return (Some(Markup::Text(&html[position..start])), start);
    }
    let Some(end) = tag_end(html, start) else {
        return (Some(Markup::Text(&html[start..])), html.len());
    };
    let raw = &html[start + 1..end];
    let trimmed = raw.trim();
    if trimmed.starts_with('!') || trimmed.starts_with('?') || trimmed.is_empty() {
        return (Some(Markup::Skip), end + 1);
    }
    let (is_closing, name) = tag_name(trimmed);
    if name.is_empty() {
        return (Some(Markup::Text(&html[start..start + 1])), start + 1);
    }
    let is_self_closing = trimmed.trim_end().ends_with('/');
    (
        Some(Markup::Tag(Tag {
            name,
            raw,
            start,
            end: end + 1,
            is_closing,
            is_self_closing,
        })),
        end + 1,
    )
}

fn closing_tag_position(html: &str, position: usize, name: &str) -> Option<usize> {
    let bytes = html.as_bytes();
    let name_bytes = name.as_bytes();
    let mut index = position;
    while index.checked_add(name_bytes.len() + 2)? <= bytes.len() {
        if bytes[index] == b'<'
            && bytes.get(index + 1) == Some(&b'/')
            && bytes[index + 2..index + 2 + name_bytes.len()].eq_ignore_ascii_case(name_bytes)
            && bytes
                .get(index + 2 + name_bytes.len())
                .is_some_and(|byte| byte.is_ascii_whitespace() || *byte == b'>' || *byte == b'/')
        {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn tag_end(html: &str, start: usize) -> Option<usize> {
    let bytes = html.as_bytes();
    let mut quote = None;
    for (offset, byte) in bytes.iter().enumerate().skip(start + 1) {
        match (*byte, quote) {
            (b'\'', None) | (b'"', None) => quote = Some(*byte),
            (b'\'', Some(b'\'')) | (b'"', Some(b'"')) => quote = None,
            (b'>', None) => return Some(offset),
            _ => {}
        }
    }
    None
}

fn tag_name(raw: &str) -> (bool, String) {
    let (is_closing, content) = match raw.strip_prefix('/') {
        Some(content) => (true, content.trim_start()),
        None => (false, raw),
    };
    let end = content
        .bytes()
        .position(|byte| !byte.is_ascii_alphanumeric() && byte != b'-' && byte != b':')
        .unwrap_or(content.len());
    (is_closing, content[..end].to_ascii_lowercase())
}

fn attribute(raw: &str, wanted: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut position = 0;
    while bytes
        .get(position)
        .is_some_and(|byte| !byte.is_ascii_whitespace())
    {
        position += 1;
    }
    while position < bytes.len() {
        while bytes
            .get(position)
            .is_some_and(|byte| byte.is_ascii_whitespace() || *byte == b'/')
        {
            position += 1;
        }
        let start = position;
        while bytes
            .get(position)
            .is_some_and(|byte| !byte.is_ascii_whitespace() && *byte != b'=' && *byte != b'/')
        {
            position += 1;
        }
        if start == position {
            break;
        }
        let name = &raw[start..position];
        while bytes.get(position).is_some_and(u8::is_ascii_whitespace) {
            position += 1;
        }
        if bytes.get(position) != Some(&b'=') {
            continue;
        }
        position += 1;
        while bytes.get(position).is_some_and(u8::is_ascii_whitespace) {
            position += 1;
        }
        let (value_start, value_end) = match bytes.get(position) {
            Some(b'\'') | Some(b'"') => {
                let quote = bytes[position];
                position += 1;
                let start = position;
                while bytes.get(position).is_some_and(|byte| *byte != quote) {
                    position += 1;
                }
                let end = position;
                position = position.saturating_add(1);
                (start, end)
            }
            Some(_) => {
                let start = position;
                while bytes
                    .get(position)
                    .is_some_and(|byte| !byte.is_ascii_whitespace() && *byte != b'>')
                {
                    position += 1;
                }
                (start, position)
            }
            None => break,
        };
        if name.eq_ignore_ascii_case(wanted) {
            return Some(decode_entities(&raw[value_start..value_end]));
        }
    }
    None
}

/// Read a title or heading's text without interpreting its nested markup.
fn element_text(html: &str, wanted: &str) -> Option<String> {
    let mut position = 0;
    while position < html.len() {
        let (markup, next) = next_markup(html, position, None);
        if next <= position {
            return None;
        }
        position = next;
        if let Some(Markup::Tag(tag)) = markup
            && !tag.is_closing
            && tag.name == wanted
        {
            let mut text = String::new();
            let mut cursor = tag.end;
            while cursor < html.len() {
                let (inner, after) = next_markup(html, cursor, Some(wanted));
                if after <= cursor {
                    break;
                }
                cursor = after;
                match inner {
                    Some(Markup::Text(part)) => text.push_str(&decode_entities(part)),
                    Some(Markup::Tag(close)) if close.is_closing && close.name == wanted => {
                        return Some(text);
                    }
                    Some(Markup::Tag(_)) | Some(Markup::Skip) | None => {}
                }
            }
            return Some(text);
        }
    }
    None
}

fn decode_entities(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut position = 0;
    while let Some(relative) = text[position..].find('&') {
        let ampersand = position + relative;
        output.push_str(&text[position..ampersand]);
        let Some(semicolon_relative) = text[ampersand + 1..].find(';') else {
            output.push_str(&text[ampersand..]);
            return output;
        };
        let semicolon = ampersand + 1 + semicolon_relative;
        if semicolon.saturating_sub(ampersand) > 32 {
            output.push('&');
            position = ampersand + 1;
            continue;
        }
        let entity = &text[ampersand + 1..semicolon];
        if let Some(character) = entity_character(entity) {
            output.push(character);
        } else {
            output.push_str(&text[ampersand..=semicolon]);
        }
        position = semicolon + 1;
    }
    output.push_str(&text[position..]);
    output
}

fn entity_character(entity: &str) -> Option<char> {
    match entity {
        "amp" => Some('&'),
        "apos" => Some('\''),
        "gt" => Some('>'),
        "lt" => Some('<'),
        "quot" => Some('"'),
        "nbsp" => Some('\u{00a0}'),
        "copy" => Some('©'),
        "mdash" => Some('—'),
        "ndash" => Some('–'),
        "hellip" => Some('…'),
        "lsquo" => Some('‘'),
        "rsquo" => Some('’'),
        "ldquo" => Some('“'),
        "rdquo" => Some('”'),
        "raquo" => Some('»'),
        "laquo" => Some('«'),
        "reg" => Some('®'),
        "trade" => Some('™'),
        _ => numeric_entity(entity),
    }
}

fn numeric_entity(entity: &str) -> Option<char> {
    let numeric = entity.strip_prefix('#')?;
    let value = if let Some(hex) = numeric.strip_prefix(['x', 'X']) {
        u32::from_str_radix(hex, 16).ok()?
    } else {
        numeric.parse::<u32>().ok()?
    };
    char::from_u32(value).or(Some('\u{fffd}'))
}

fn collapse_space(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut is_space = false;
    for character in text.chars() {
        if character.is_whitespace() {
            is_space = true;
        } else {
            if is_space && !output.is_empty() {
                output.push(' ');
            }
            output.push(character);
            is_space = false;
        }
    }
    if is_space && !output.is_empty() {
        output.push(' ');
    }
    output
}

#[derive(Clone)]
struct BaseUrl {
    scheme: String,
    origin: String,
    path: String,
    without_fragment: String,
}

fn parse_base(url: &str) -> Option<BaseUrl> {
    if url.len() > URL_LIMIT
        || url.chars().any(|character| {
            character.is_ascii_control()
                || character.is_whitespace()
                || matches!(character, '\\' | '"' | '\'')
        })
    {
        return None;
    }
    let (scheme, remainder) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority_end = remainder.find(['/', '?', '#']).unwrap_or(remainder.len());
    let authority = &remainder[..authority_end];
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let origin = format!("{scheme}://{authority}");
    let address = &remainder[authority_end..];
    let without_fragment = url.split('#').next()?.to_owned();
    let path_end = address.find(['?', '#']).unwrap_or(address.len());
    let path = match &address[..path_end] {
        "" => "/".to_owned(),
        found if found.starts_with('/') => found.to_owned(),
        _ => return None,
    };
    Some(BaseUrl {
        scheme,
        origin,
        path,
        without_fragment,
    })
}

fn resolve_url(base: &BaseUrl, reference: &str) -> Option<String> {
    let reference = reference.trim();
    if reference.len() > URL_LIMIT {
        return None;
    }
    if reference.is_empty() {
        return Some(base.without_fragment.clone());
    }
    if reference.starts_with("//") {
        return parse_base(&format!("{}:{reference}", base.scheme))
            .map(|_| format!("{}:{reference}", base.scheme));
    }
    if reference.contains("://") {
        return parse_base(reference).map(|_| reference.to_owned());
    }
    if reference
        .find(':')
        .is_some_and(|colon| reference[..colon].find(['/', '?', '#']).is_none())
    {
        return None;
    }
    if reference.starts_with('#') {
        return Some(format!("{}{reference}", base.without_fragment));
    }
    let (path, suffix) = split_suffix(reference);
    if path.is_empty() {
        return Some(format!("{}{}{}", base.origin, base.path, suffix));
    }
    let joined = if path.starts_with('/') {
        path.to_owned()
    } else {
        let directory_end = base.path.rfind('/').unwrap_or(0) + 1;
        format!("{}{}", &base.path[..directory_end], path)
    };
    Some(format!(
        "{}{}{}",
        base.origin,
        normalize_path(&joined),
        suffix
    ))
}

fn split_suffix(reference: &str) -> (&str, &str) {
    let end = reference.find(['?', '#']).unwrap_or(reference.len());
    (&reference[..end], &reference[end..])
}

fn normalize_path(path: &str) -> String {
    let has_trailing_slash = path.ends_with('/');
    let mut parts: Vec<&str> = Vec::with_capacity(path.split('/').count());
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            value => parts.push(value),
        }
    }
    let mut normalized = format!("/{}", parts.join("/"));
    if has_trailing_slash && !normalized.ends_with('/') {
        normalized.push('/');
    }
    normalized
}

fn markdown_url(url: &str) -> String {
    let mut result = String::with_capacity(url.len());
    for character in url.chars() {
        match character {
            ' ' => result.push_str("%20"),
            '(' => result.push_str("%28"),
            ')' => result.push_str("%29"),
            '<' => result.push_str("%3C"),
            '>' => result.push_str("%3E"),
            '\\' => result.push_str("%5C"),
            '"' => result.push_str("%22"),
            other => result.push(other),
        }
    }
    result
}

fn heading_level(name: &str) -> Option<u8> {
    match name.as_bytes() {
        [b'h', level @ b'1'..=b'6'] => Some(level - b'0'),
        _ => None,
    }
}

#[derive(Clone)]
enum FrameAction {
    Plain,
    Hidden,
    Block,
    Paragraph,
    Heading,
    Emphasis,
    Strong,
    Code,
    Link(Option<String>),
    Quote,
    Pre,
    List,
    Item,
}

struct RenderFrame {
    name: String,
    action: FrameAction,
    is_suppressed: bool,
    is_raw: bool,
}

struct ListFrame {
    is_ordered: bool,
    next: u64,
}

struct Renderer {
    base: BaseUrl,
    output: String,
    frames: Vec<RenderFrame>,
    lists: Vec<ListFrame>,
    suppressed: usize,
    quote_depth: usize,
    error: Option<String>,
}

impl Renderer {
    fn empty(base: BaseUrl) -> Self {
        Renderer {
            base,
            output: String::new(),
            frames: Vec::new(),
            lists: Vec::new(),
            suppressed: 0,
            quote_depth: 0,
            error: None,
        }
    }

    fn raw_tag(&self) -> Option<&str> {
        self.frames
            .iter()
            .rev()
            .find(|frame| frame.is_raw)
            .map(|frame| frame.name.as_str())
    }

    fn write(mut self, text: &str) -> Self {
        if self.error.is_some() {
            return self;
        }
        if text.len() > MARKDOWN_LIMIT.saturating_sub(self.output.len()) {
            self.error = Some("extracted Markdown exceeds the clip limit".to_owned());
        } else {
            self.output.push_str(text);
        }
        self
    }

    fn break_block(self) -> Self {
        let output = self
            .output
            .trim_end_matches([' ', '\t', '\r', '\n'])
            .to_owned();
        let mut next = Renderer { output, ..self };
        if !next.output.is_empty() {
            next = next.write("\n\n");
        }
        next
    }

    fn text(mut self, raw: &str) -> Self {
        if self.suppressed > 0 {
            return self;
        }
        let decoded = decode_entities(raw);
        if self.raw_tag() == Some("pre") {
            return self.write(&decoded);
        }
        let collapsed = collapse_space(&decoded);
        let is_code = self.frames.iter().any(|frame| frame.name == "code");
        let escaped = if is_code {
            collapsed
        } else {
            escape_markdown(&collapsed)
        };
        self = self.write(&escaped);
        self
    }

    fn open(mut self, tag: &Tag<'_>) -> Self {
        let is_hidden = is_hidden_tag(&tag.name);
        if self.suppressed > 0 || is_hidden {
            if is_hidden && (tag.is_self_closing || is_void_tag(&tag.name)) {
                return self;
            }
            if is_hidden {
                self.suppressed = self.suppressed.saturating_add(1);
            }
            return self.push_frame(tag, FrameAction::Hidden, is_hidden);
        }
        if tag.name == "img" {
            return self.image(tag);
        }
        if tag.name == "br" {
            return self.write("\n");
        }
        if tag.name == "hr" {
            return self.break_block().write("---\n\n");
        }
        self = self.open_semantic(tag);
        if !tag.is_self_closing && !is_void_tag(&tag.name) {
            let frame = RenderFrame {
                name: tag.name.clone(),
                action: self.open_action(tag),
                is_suppressed: false,
                is_raw: is_raw_tag(&tag.name),
            };
            self.frames.push(frame);
        }
        self
    }

    fn push_frame(mut self, tag: &Tag<'_>, action: FrameAction, is_suppressed: bool) -> Self {
        if !tag.is_self_closing && !is_void_tag(&tag.name) {
            self.frames.push(RenderFrame {
                name: tag.name.clone(),
                action,
                is_suppressed,
                is_raw: is_raw_tag(&tag.name),
            });
        }
        self
    }

    fn open_semantic(mut self, tag: &Tag<'_>) -> Self {
        match tag.name.as_str() {
            "p" => {
                if self.quote_depth == 0 {
                    self = self.break_block();
                } else if self.output.ends_with('\n') {
                    self = self.write("> ");
                }
            }
            "div" | "section" | "article" | "main" | "body" => {
                self = self.break_block();
            }
            "em" | "i" => self = self.write("*"),
            "strong" | "b" => self = self.write("**"),
            "code" => self = self.write("`"),
            "a" => {
                let href = attribute(tag.raw, "href")
                    .and_then(|href| resolve_url(&self.base, &href))
                    .map(|url| markdown_url(&url));
                if href.is_some() {
                    self = self.write("[");
                }
            }
            "blockquote" => {
                self = self.break_block().write("> ");
                self.quote_depth = self.quote_depth.saturating_add(1);
            }
            "pre" => {
                self = self.break_block().write("```\n");
            }
            "ul" | "ol" => {
                self = self.break_block();
                let next = attribute(tag.raw, "start")
                    .and_then(|value| value.parse::<u64>().ok())
                    .filter(|value| *value > 0)
                    .unwrap_or(1);
                self.lists.push(ListFrame {
                    is_ordered: tag.name == "ol",
                    next,
                });
            }
            "li" => self = self.list_item(),
            name => {
                if let Some(level) = heading_level(name) {
                    self = self
                        .break_block()
                        .write(&format!("{} ", "#".repeat(usize::from(level))));
                }
            }
        }
        self
    }

    fn open_action(&self, tag: &Tag<'_>) -> FrameAction {
        match tag.name.as_str() {
            "p" => FrameAction::Paragraph,
            "div" | "section" | "article" | "main" | "body" => FrameAction::Block,
            "em" | "i" => FrameAction::Emphasis,
            "strong" | "b" => FrameAction::Strong,
            "code" => FrameAction::Code,
            "a" => FrameAction::Link(
                attribute(tag.raw, "href")
                    .and_then(|href| resolve_url(&self.base, &href))
                    .map(|url| markdown_url(&url)),
            ),
            "blockquote" => FrameAction::Quote,
            "pre" => FrameAction::Pre,
            "ul" | "ol" => FrameAction::List,
            "li" => FrameAction::Item,
            name => match heading_level(name) {
                Some(_) => FrameAction::Heading,
                None => FrameAction::Plain,
            },
        }
    }

    fn list_item(mut self) -> Self {
        self = self.break_block();
        let depth = self.lists.len().saturating_sub(1);
        self = self.write(&"  ".repeat(depth));
        let marker = match self.lists.last_mut() {
            Some(list) if list.is_ordered => {
                let label = format!("{}. ", list.next);
                list.next = list.next.saturating_add(1);
                label
            }
            Some(_) => "- ".to_owned(),
            None => "- ".to_owned(),
        };
        self.write(&marker)
    }

    fn image(self, tag: &Tag<'_>) -> Self {
        let Some(url) = attribute(tag.raw, "src")
            .and_then(|source| resolve_url(&self.base, &source))
            .map(|url| markdown_url(&url))
        else {
            return self;
        };
        let alt = attribute(tag.raw, "alt")
            .map(|text| escape_markdown(text.trim()))
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| "Image".to_owned());
        self.write(&format!("[{alt}]({url})"))
    }

    fn close(mut self, name: &str) -> Self {
        let Some(index) = self.frames.iter().rposition(|frame| frame.name == name) else {
            return self;
        };
        while self.frames.len() > index {
            if let Some(frame) = self.frames.pop() {
                self = self.close_frame(frame);
            }
        }
        self
    }

    fn close_frame(mut self, frame: RenderFrame) -> Self {
        if frame.is_suppressed {
            self.suppressed = self.suppressed.saturating_sub(1);
            return self;
        }
        if self.suppressed > 0 {
            return self;
        }
        match frame.action {
            FrameAction::Plain | FrameAction::Hidden | FrameAction::Item => {}
            FrameAction::Block | FrameAction::Heading => {
                self = self.break_block();
            }
            FrameAction::Paragraph => {
                self = if self.quote_depth == 0 {
                    self.break_block()
                } else {
                    self.write("\n")
                };
            }
            FrameAction::Quote => {
                self.quote_depth = self.quote_depth.saturating_sub(1);
                self = self.break_block();
            }
            FrameAction::Emphasis => self = self.write("*"),
            FrameAction::Strong => self = self.write("**"),
            FrameAction::Code => self = self.write("`"),
            FrameAction::Link(Some(url)) => self = self.write(&format!("]({url})")),
            FrameAction::Link(None) => {}
            FrameAction::Pre => self = self.write("\n```\n\n"),
            FrameAction::List => {
                self.lists.pop();
                self = self.break_block();
            }
        }
        self
    }

    fn finish(mut self) -> Result<String, String> {
        if let Some(error) = self.error {
            return Err(error);
        }
        self.output = self.output.trim().to_owned();
        if self.output.is_empty() {
            Err("page has no readable article text".to_owned())
        } else {
            Ok(self.output)
        }
    }
}

fn render(html: &str, base: BaseUrl) -> Result<String, String> {
    let mut renderer = Renderer::empty(base);
    let mut position = 0;
    let mut tags = 0;
    while position < html.len() && tags < TAG_LIMIT {
        let (markup, next) = next_markup(html, position, renderer.raw_tag());
        if next <= position {
            break;
        }
        position = next;
        match markup {
            Some(Markup::Text(text)) => renderer = renderer.text(text),
            Some(Markup::Tag(tag)) => {
                tags += 1;
                renderer = if tag.is_closing {
                    renderer.close(&tag.name)
                } else {
                    renderer.open(&tag)
                };
            }
            Some(Markup::Skip) | None => {}
        }
    }
    if tags >= TAG_LIMIT && position < html.len() {
        return Err("HTML contains too many tags for the clip limit".to_owned());
    }
    renderer.finish()
}

fn escape_markdown(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for character in text.chars() {
        if matches!(character, '\\' | '*' | '_' | '[' | ']' | '#' | '>' | '|') {
            output.push('\\');
        }
        output.push(character);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_article_markup_and_drops_chrome() {
        let html = "<html><head><title>Feed &amp; Field</title><script>discard</script></head><body><nav>menu</nav><article><h1>Field notes</h1><p>Read <a href='../guide'>the guide</a>.</p><p><img src='/cover.png' alt='Cover'></p><aside>recommendations</aside><footer>legal</footer></article></body></html>";
        let article = extract(html, "https://example.test/story/page").expect("article extraction");
        assert_eq!(article.title, "Feed & Field");
        assert!(article.markdown.contains("# Field notes"));
        assert!(
            article
                .markdown
                .contains("[the guide](https://example.test/guide)")
        );
        assert!(
            article
                .markdown
                .contains("[Cover](https://example.test/cover.png)")
        );
        for hidden in ["menu", "discard", "recommendations", "legal"] {
            assert!(!article.markdown.contains(hidden));
        }
    }

    #[test]
    fn handles_markdown_structures_and_entity_forms() {
        let html = "<main><h2>One &mdash; Two</h2><p><strong>Bold</strong> and <em>slanted</em> with <code>x &lt; y</code>.</p><ol><li>First</li><li>Second</li></ol><blockquote><p>Quoted</p></blockquote><pre><code>a &amp; b</code></pre></main>";
        let article = extract(html, "https://example.test/a/b").expect("article extraction");
        for text in [
            "## One — Two",
            "**Bold**",
            "*slanted*",
            "`x < y`",
            "1. First",
            "2. Second",
            "> Quoted",
            "a & b",
        ] {
            assert!(
                article.markdown.contains(text),
                "{} missing from {}",
                text,
                article.markdown
            );
        }
    }

    #[test]
    fn refuses_oversized_html_and_non_http_page_urls() {
        assert!(extract(&"x".repeat(HTML_LIMIT + 1), "https://example.test").is_err());
        assert!(!is_http_url("file:///tmp/page.html"));
        assert!(!is_http_url("https://example.test/a\nb"));
    }
}
