//! Bounded lexical highlighting for rendered code blocks.

/// The largest source run the tokenizer accepts.
#[allow(unknown_lints, usize_in_public_api)] // bounded byte input size
pub const SOURCE_LIMIT: usize = 512 * 1024;
/// The largest line inventory the tokenizer accepts.
#[allow(unknown_lints, usize_in_public_api)] // bounded line count
pub const LINE_LIMIT: usize = 16_384;

/// A token class used by the rendered code view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Keyword,
    String,
    Comment,
    Number,
}

/// A byte range within one source line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub kind: Kind,
}

/// Highlight ranges and the scanner work used to produce them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub lines: Vec<Vec<Span>>,
    pub steps: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    Rust,
    Python,
    JavaScript,
    Json,
    Toml,
    Yaml,
    Shell,
    Markdown,
    C,
    Go,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct State {
    is_block_comment: bool,
    is_html_comment: bool,
}

/// Highlight a supported language; unknown language names return `Ok(None)`.
pub fn highlight(language: &str, lines: &[String]) -> Result<Option<Report>, &'static str> {
    if lines.len() > LINE_LIMIT {
        return Err("code line limit reached");
    }
    let Some(family) = family(language) else {
        return Ok(None);
    };
    let size = lines.iter().fold(0usize, |total, line| {
        total.saturating_add(line.len()).saturating_add(1)
    });
    if size > SOURCE_LIMIT {
        return Err("code source limit reached");
    }
    let mut state = State {
        is_block_comment: false,
        is_html_comment: false,
    };
    let mut report = Report {
        lines: Vec::with_capacity(lines.len().min(LINE_LIMIT)),
        steps: 0,
    };
    for line in lines {
        let Ok(line_bytes) = u32::try_from(line.len()) else {
            return Err("code source limit reached");
        };
        report.steps = report.steps.saturating_add(line_bytes).saturating_add(1);
        report.lines.push(scan_line(family, line, &mut state));
    }
    Ok(Some(report))
}

fn family(language: &str) -> Option<Family> {
    match language
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase()
        .as_str()
    {
        "rs" | "rust" => Some(Family::Rust),
        "py" | "python" | "python3" => Some(Family::Python),
        "js" | "jsx" | "javascript" | "ts" | "tsx" | "typescript" => Some(Family::JavaScript),
        "json" | "jsonc" => Some(Family::Json),
        "toml" => Some(Family::Toml),
        "yaml" | "yml" => Some(Family::Yaml),
        "sh" | "bash" | "shell" | "zsh" => Some(Family::Shell),
        "md" | "markdown" => Some(Family::Markdown),
        "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" => Some(Family::C),
        "go" | "golang" => Some(Family::Go),
        _ => None,
    }
}

fn scan_line(family: Family, line: &str, state: &mut State) -> Vec<Span> {
    let bytes = line.as_bytes();
    let first_content = bytes
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(bytes.len());
    let mut spans = Vec::with_capacity(line.len().min(128) / 4);
    let mut index = 0usize;
    while index < bytes.len() {
        if scan_open_comment(bytes, &mut index, state, &mut spans) {
            continue;
        }
        if family == Family::Markdown
            && index == first_content
            && let Some(end) = markdown_marker_end(bytes, index)
        {
            push_span(&mut spans, index, end, Kind::Keyword);
            index = end;
            continue;
        }
        if is_line_comment(family, bytes, index) {
            push_span(&mut spans, index, bytes.len(), Kind::Comment);
            break;
        }
        if scan_comment_start(family, bytes, &mut index, state, &mut spans) {
            continue;
        }
        if is_quote(family, bytes[index]) {
            let stop = quoted_end(bytes, index, bytes[index]);
            push_span(&mut spans, index, stop, Kind::String);
            index = stop;
            continue;
        }
        if bytes[index].is_ascii_digit() && boundary_before(bytes, index) {
            let stop = number_end(bytes, index);
            push_span(&mut spans, index, stop, Kind::Number);
            index = stop;
            continue;
        }
        if is_ident_start(bytes[index]) {
            let stop = ident_end(bytes, index);
            if keyword(family, &line[index..stop]) {
                push_span(&mut spans, index, stop, Kind::Keyword);
            }
            index = stop;
            continue;
        }
        index = next_char(line, index);
    }
    spans
}

fn scan_open_comment(
    bytes: &[u8],
    index: &mut usize,
    state: &mut State,
    spans: &mut Vec<Span>,
) -> bool {
    if state.is_block_comment {
        *index = append_until(bytes, *index, b"*/", Kind::Comment, spans);
        state.is_block_comment = *index == bytes.len() || !ends_comment(bytes, *index);
        if !state.is_block_comment {
            *index = index.saturating_add(2);
        }
        return true;
    }
    if state.is_html_comment {
        *index = append_until(bytes, *index, b"-->", Kind::Comment, spans);
        state.is_html_comment = *index == bytes.len() || !ends_html_comment(bytes, *index);
        if !state.is_html_comment {
            *index = index.saturating_add(3);
        }
        return true;
    }
    false
}

fn scan_comment_start(
    family: Family,
    bytes: &[u8],
    index: &mut usize,
    state: &mut State,
    spans: &mut Vec<Span>,
) -> bool {
    let (marker, closing) = if family == Family::Markdown && bytes[*index..].starts_with(b"<!--") {
        (4, b"-->".as_slice())
    } else if has_block_comment(family) && bytes[*index..].starts_with(b"/*") {
        (2, b"*/".as_slice())
    } else {
        return false;
    };
    let end = find_bytes(bytes, *index + marker, closing);
    let stop = end.map_or(bytes.len(), |close| close + closing.len());
    push_span(spans, *index, stop, Kind::Comment);
    state.is_html_comment = marker == 4 && end.is_none();
    state.is_block_comment = marker == 2 && end.is_none();
    *index = stop;
    true
}

fn markdown_marker_end(bytes: &[u8], start: usize) -> Option<usize> {
    let marker = *bytes.get(start)?;
    if marker == b'#' {
        let mut end = start;
        while bytes.get(end) == Some(&b'#') {
            end = end.saturating_add(1);
        }
        if end == bytes.len() || bytes.get(end).is_some_and(u8::is_ascii_whitespace) {
            return Some(end);
        }
    }
    if matches!(marker, b'>' | b'-' | b'+' | b'*')
        && (start.saturating_add(1) == bytes.len()
            || bytes
                .get(start.saturating_add(1))
                .is_some_and(u8::is_ascii_whitespace))
    {
        return Some(start.saturating_add(1));
    }
    None
}

fn is_line_comment(family: Family, bytes: &[u8], index: usize) -> bool {
    match family {
        Family::Python | Family::Toml | Family::Yaml | Family::Shell => bytes[index] == b'#',
        Family::Markdown => false,
        Family::Rust | Family::JavaScript | Family::C | Family::Go => {
            bytes[index..].starts_with(b"//")
        }
        Family::Json => false,
    }
}

fn has_block_comment(family: Family) -> bool {
    matches!(
        family,
        Family::Rust | Family::JavaScript | Family::C | Family::Go
    )
}

fn is_quote(family: Family, byte: u8) -> bool {
    match family {
        Family::JavaScript | Family::Shell | Family::Markdown => {
            matches!(byte, b'\'' | b'"' | b'`')
        }
        Family::Python | Family::Rust | Family::C | Family::Go => matches!(byte, b'\'' | b'"'),
        Family::Json | Family::Toml | Family::Yaml => matches!(byte, b'\'' | b'"'),
    }
}

fn quoted_end(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut index = start.saturating_add(1);
    let mut is_escaped = false;
    while index < bytes.len() {
        if !is_escaped && bytes[index] == quote {
            return index.saturating_add(1);
        }
        is_escaped = bytes[index] == b'\\' && !is_escaped;
        index = index.saturating_add(1);
    }
    bytes.len()
}

fn number_end(bytes: &[u8], start: usize) -> usize {
    let mut index = start;
    while bytes
        .get(index)
        .is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_'))
    {
        index = index.saturating_add(1);
    }
    index
}

fn ident_end(bytes: &[u8], start: usize) -> usize {
    let mut index = start.saturating_add(1);
    while bytes
        .get(index)
        .is_some_and(|byte| is_ident_continue(*byte))
    {
        index = index.saturating_add(1);
    }
    index
}

fn is_ident_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_'
}

fn is_ident_continue(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn boundary_before(bytes: &[u8], index: usize) -> bool {
    index == 0 || !is_ident_continue(bytes[index - 1])
}

fn next_char(line: &str, index: usize) -> usize {
    index.saturating_add(line[index..].chars().next().map_or(1, char::len_utf8))
}

fn push_span(spans: &mut Vec<Span>, start: usize, end: usize, kind: Kind) {
    if let (Ok(start), Ok(end)) = (u32::try_from(start), u32::try_from(end))
        && start < end
    {
        spans.push(Span { start, end, kind });
    }
}

fn append_until(
    bytes: &[u8],
    start: usize,
    closing: &[u8],
    kind: Kind,
    spans: &mut Vec<Span>,
) -> usize {
    let close = find_bytes(bytes, start, closing);
    let stop = close.unwrap_or(bytes.len());
    push_span(
        spans,
        start,
        if close.is_some() {
            stop + closing.len()
        } else {
            stop
        },
        kind,
    );
    stop
}

fn find_bytes(bytes: &[u8], from: usize, target: &[u8]) -> Option<usize> {
    bytes
        .get(from..)?
        .windows(target.len())
        .position(|part| part == target)
        .map(|offset| from + offset)
}

fn ends_comment(bytes: &[u8], index: usize) -> bool {
    bytes
        .get(index..)
        .is_some_and(|tail| tail.starts_with(b"*/"))
}

fn ends_html_comment(bytes: &[u8], index: usize) -> bool {
    bytes
        .get(index..)
        .is_some_and(|tail| tail.starts_with(b"-->"))
}

const JAVASCRIPT_KEYWORDS: &[&str] = &[
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "default",
    "delete",
    "do",
    "else",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "from",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "let",
    "new",
    "null",
    "of",
    "return",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "yield",
    "interface",
    "type",
    "implements",
    "public",
    "private",
    "protected",
    "readonly",
];

const C_KEYWORDS: &[&str] = &[
    "auto",
    "bool",
    "break",
    "case",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extern",
    "false",
    "float",
    "for",
    "if",
    "inline",
    "int",
    "long",
    "namespace",
    "new",
    "nullptr",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "signed",
    "sizeof",
    "static",
    "struct",
    "switch",
    "template",
    "this",
    "throw",
    "true",
    "typedef",
    "typename",
    "union",
    "unsigned",
    "using",
    "void",
    "volatile",
    "while",
];

const GO_KEYWORDS: &[&str] = &[
    "break",
    "case",
    "chan",
    "const",
    "continue",
    "default",
    "defer",
    "else",
    "fallthrough",
    "false",
    "for",
    "func",
    "go",
    "goto",
    "if",
    "import",
    "interface",
    "map",
    "package",
    "range",
    "return",
    "select",
    "struct",
    "switch",
    "true",
    "type",
    "var",
    "nil",
];

fn keyword(family: Family, word: &str) -> bool {
    let words: &[&str] = match family {
        Family::Rust => &[
            "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
            "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod",
            "move", "mut", "pub", "ref", "return", "self", "static", "struct", "super", "trait",
            "true", "type", "unsafe", "use", "where", "while",
        ],
        Family::Python => &[
            "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
            "elif", "else", "except", "False", "finally", "for", "from", "global", "if", "import",
            "in", "is", "lambda", "None", "nonlocal", "not", "or", "pass", "raise", "return",
            "True", "try", "while", "with", "yield",
        ],
        Family::JavaScript => JAVASCRIPT_KEYWORDS,
        Family::Json => &["false", "null", "true"],
        Family::Toml => &["false", "true"],
        Family::Yaml => &[
            "false", "null", "true", "False", "Null", "True", "yes", "no", "on", "off",
        ],
        Family::Shell => &[
            "case", "do", "done", "elif", "else", "esac", "fi", "for", "function", "if", "in",
            "local", "return", "then", "until", "while",
        ],
        Family::Markdown => &["#", "-", "*", ">", "[x]", "[ ]"],
        Family::C => C_KEYWORDS,
        Family::Go => GO_KEYWORDS,
    };
    words.contains(&word)
}

#[cfg(test)]
mod tests {
    #[test]
    fn highlights_common_lexical_families_and_leaves_unknown_plain() {
        let lines = vec!["fn main() { let n = 42; // note".to_owned()];
        let report = super::highlight("rust", &lines)
            .expect("bounded")
            .expect("known");
        assert!(
            report.lines[0]
                .iter()
                .any(|span| span.kind == super::Kind::Keyword)
        );
        assert!(
            report.lines[0]
                .iter()
                .any(|span| span.kind == super::Kind::Number)
        );
        assert!(
            report.lines[0]
                .iter()
                .any(|span| span.kind == super::Kind::Comment)
        );
        assert!(
            super::highlight("brainfuck", &lines)
                .expect("bounded")
                .is_none()
        );
    }

    #[test]
    fn multiline_comments_keep_their_state_and_limits_refuse() {
        let lines = vec!["/* open".to_owned(), "close */ int x = 1".to_owned()];
        let report = super::highlight("c", &lines)
            .expect("bounded")
            .expect("known");
        assert!(
            report.lines[0]
                .iter()
                .any(|span| span.kind == super::Kind::Comment)
        );
        assert!(
            report.lines[1]
                .iter()
                .any(|span| span.kind == super::Kind::Keyword)
        );
        let large = vec!["x".repeat(super::SOURCE_LIMIT + 1)];
        assert_eq!(
            super::highlight("rust", &large),
            Err("code source limit reached")
        );
    }

    #[test]
    fn recognizes_common_language_families() {
        let samples = [
            ("rust", "let x = 1;"),
            ("python", "def work(): pass"),
            ("typescript", "const value = 1;"),
            ("json", "true"),
            ("toml", "enabled = true"),
            ("yaml", "enabled: true"),
            ("shell", "if true; then"),
            ("markdown", "# Heading"),
            ("c", "int main() {}"),
            ("cpp", "class Widget {}"),
            ("go", "func main() {}"),
        ];
        for (language, source) in samples {
            let lines = vec![source.to_owned()];
            let report = super::highlight(language, &lines)
                .expect("bounded source")
                .expect("supported language");
            assert!(
                !report.lines[0].is_empty(),
                "{language} did not classify any token"
            );
        }
    }
}
