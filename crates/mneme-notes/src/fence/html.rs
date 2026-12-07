//! HTML in Markdown: where an HTML block starts and ends, as CommonMark §4.6
//! reads them, and the open and closing tags that §6.6 reads as raw HTML
//! inline and that a block of the seventh kind starts with.
//!
//! An HTML block is no paragraph and holds no fenced code: a fence delimiter
//! inside one opens nothing. A block that starts with `<script`, `<pre`,
//! `<style` or `<textarea` runs to the line holding its closing tag, one that
//! starts with `<!--`, `<?`, `<!` and a letter, or `<![CDATA[` to the line
//! holding `-->`, `?>`, `>` or `]]>`, and one that starts with a block-level
//! tag such as `<div`, or with a whole open or closing tag alone on its line,
//! to the next blank line. Only the last kind cannot interrupt a paragraph.

#![allow(unknown_lints, mutating_input_in_pure)] // readers count the bytes they examine, and a growing paragraph takes in lines as they are read; each `&mut` is that bookkeeping

/// Tag names whose block runs to the line holding their closing tag.
const RAW: [&str; 4] = ["pre", "script", "style", "textarea"];

/// Tag names that start a block a blank line ends, and that may interrupt a
/// paragraph.
const BLOCK: [&str; 62] = [
    "address",
    "article",
    "aside",
    "base",
    "basefont",
    "blockquote",
    "body",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "frame",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hr",
    "html",
    "iframe",
    "legend",
    "li",
    "link",
    "main",
    "menu",
    "menuitem",
    "nav",
    "noframes",
    "ol",
    "optgroup",
    "option",
    "p",
    "param",
    "search",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "track",
    "ul",
];

/// What ends an open HTML block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Block {
    /// The line that holds this end, which may be the block's first.
    Until(End),
    /// The next blank line, which is not the block's.
    Blank,
}

/// What a line must hold to end an HTML block of one of the first five kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum End {
    /// `</script>`, `</pre>`, `</style>` or `</textarea>`, in any case.
    Raw,
    /// This text: `-->`, `?>`, `>` or `]]>`.
    Marker(&'static str),
}

impl End {
    /// Whether `text`, part of one line, holds this end; the bytes examined
    /// are added to `work`.
    pub(super) fn is_in(self, text: &str, work: &mut usize) -> bool {
        *work = work.saturating_add(text.len());
        if let End::Marker(marker) = self {
            text.contains(marker)
        } else {
            holds_raw_close(text)
        }
    }
}

/// Whether `text` holds the closing tag of a block of raw text.
fn holds_raw_close(text: &str) -> bool {
    text.match_indices("</").any(|(at, _)| {
        let after = text.get(at.saturating_add(2)..).unwrap_or_default();
        RAW.iter().any(|name| {
            let is_named = after
                .get(..name.len())
                .is_some_and(|written| written.eq_ignore_ascii_case(name));
            is_named && after.as_bytes().get(name.len()) == Some(&b'>')
        })
    })
}

impl Block {
    /// The HTML block the line `text`, from its first non-blank on, starts,
    /// and what ends it; `None` when it starts none. While
    /// `is_in_paragraph`, only a block that may interrupt a paragraph
    /// starts. The bytes examined are added to `work`.
    pub(super) fn start(text: &str, is_in_paragraph: bool, work: &mut usize) -> Option<Block> {
        let rest = text.strip_prefix('<')?;
        *work = work.saturating_add(text.len());
        let end = if rest.starts_with("!--") {
            End::Marker("-->")
        } else if rest.starts_with('?') {
            End::Marker("?>")
        } else if rest.starts_with("![CDATA[") {
            End::Marker("]]>")
        } else if rest
            .strip_prefix('!')
            .is_some_and(|after| after.starts_with(|first: char| first.is_ascii_alphabetic()))
        {
            End::Marker(">")
        } else {
            return Block::tagged(text, is_in_paragraph);
        };
        Some(Block::Until(end))
    }

    /// The block a tag at the start of `text` starts.
    fn tagged(text: &str, is_in_paragraph: bool) -> Option<Block> {
        debug_assert!(text.starts_with('<'), "a tag starts at its `<`");
        let rest = text.get(1..).unwrap_or_default();
        let (is_closing, named) = rest
            .strip_prefix('/')
            .map_or((false, rest), |named| (true, named));
        let name = named.get(..name_length(named.as_bytes()))?;
        if name.is_empty() {
            return None;
        }
        let after = named.get(name.len()..).unwrap_or_default();
        let is_name_whole = matches!(after.as_bytes().first(), None | Some(b' ' | b'\t' | b'>'));
        let is_raw = RAW.iter().any(|raw| name.eq_ignore_ascii_case(raw));
        if is_raw && !is_closing && is_name_whole {
            return Some(Block::Until(End::Raw));
        }
        let is_block = BLOCK.iter().any(|block| name.eq_ignore_ascii_case(block));
        if is_block && (is_name_whole || after.starts_with("/>")) {
            return Some(Block::Blank);
        }
        if is_in_paragraph || is_raw {
            return None;
        }
        let bytes = text.as_bytes();
        let end = tag_end(&mut Slice(bytes), 0)?;
        debug_assert!(end <= bytes.len(), "the tag ends in its line");
        let is_alone = bytes
            .get(end..)
            .unwrap_or_default()
            .iter()
            .all(|byte| matches!(byte, b' ' | b'\t'));
        is_alone.then_some(Block::Blank)
    }
}

/// A byte string to search for ahead of a position, one of
/// [`Needle::COUNT`], each with its own place among them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Needle {
    bytes: &'static [u8],
    index: usize,
}

impl Needle {
    /// How many needles there are.
    pub(crate) const COUNT: usize = 7;
    /// `"`.
    const DOUBLE: Needle = Needle {
        bytes: b"\"",
        index: 0,
    };
    /// `'`.
    const SINGLE: Needle = Needle {
        bytes: b"'",
        index: 1,
    };
    /// `)`.
    const PAREN: Needle = Needle {
        bytes: b")",
        index: 2,
    };
    /// `>`.
    const CLOSE: Needle = Needle {
        bytes: b">",
        index: 3,
    };
    /// `-->`.
    const COMMENT_END: Needle = Needle {
        bytes: b"-->",
        index: 4,
    };
    /// `?>`.
    const INSTRUCTION_END: Needle = Needle {
        bytes: b"?>",
        index: 5,
    };
    /// `]]>`.
    const DATA_END: Needle = Needle {
        bytes: b"]]>",
        index: 6,
    };

    /// The bytes searched for, never empty.
    pub(crate) fn bytes(self) -> &'static [u8] {
        self.bytes
    }

    /// The place of this needle among all of them, below [`Needle::COUNT`].
    pub(crate) fn index(self) -> usize {
        self.index
    }

    /// The needle that ends a quoted value or title opened with `quote`.
    pub(crate) fn closing(quote: u8) -> Option<Needle> {
        match quote {
            b'"' => Some(Needle::DOUBLE),
            b'\'' => Some(Needle::SINGLE),
            b'(' => Some(Needle::PAREN),
            _ => None,
        }
    }
}

/// Text read a byte at a time from a start, which may find more of itself
/// as it is read, as a paragraph takes in its later lines.
pub(crate) trait Lookahead {
    /// The byte at `at`, or `None` past the end.
    fn byte(&mut self, at: usize) -> Option<u8>;

    /// The start of the first `needle` at or after `from`.
    fn find(&mut self, from: usize, needle: Needle) -> Option<usize>;
}

/// A whole byte string read as [`Lookahead`].
pub(crate) struct Slice<'a>(pub(crate) &'a [u8]);

impl Lookahead for Slice<'_> {
    fn byte(&mut self, at: usize) -> Option<u8> {
        self.0.get(at).copied()
    }

    fn find(&mut self, from: usize, needle: Needle) -> Option<usize> {
        let wanted = needle.bytes();
        let ahead_bytes = self
            .0
            .get(from..)?
            .windows(wanted.len())
            .position(|window| window == wanted)?;
        Some(from.saturating_add(ahead_bytes))
    }
}

/// The length of the tag name `bytes` starts with: an ASCII letter, then
/// ASCII letters, digits and `-`.
fn name_length(bytes: &[u8]) -> usize {
    if !bytes.first().is_some_and(u8::is_ascii_alphabetic) {
        return 0;
    }
    bytes
        .iter()
        .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'-')
        .count()
}

/// Whether `byte` is whitespace inside a tag: a space, a tab or a line
/// ending.
fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r')
}

/// The first byte at or after `at` that is not whitespace inside a tag.
pub(crate) fn skip_space(text: &mut impl Lookahead, at: usize) -> usize {
    let mut next = at;
    while text.byte(next).is_some_and(is_space) {
        next = next.saturating_add(1);
    }
    next
}

/// The byte after the open or closing tag whose `<` is at `start`: `<`, a
/// tag name, attributes each after whitespace, optional whitespace and `>`
/// or `/>`; or `</`, a tag name, optional whitespace and `>`.
pub(crate) fn tag_end(text: &mut impl Lookahead, start: usize) -> Option<usize> {
    let mut at = start.saturating_add(1);
    let is_closing = text.byte(at) == Some(b'/');
    if is_closing {
        at = at.saturating_add(1);
    }
    if !text.byte(at).is_some_and(|byte| byte.is_ascii_alphabetic()) {
        return None;
    }
    while text
        .byte(at)
        .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        at = at.saturating_add(1);
    }
    debug_assert!(at > start.saturating_add(1), "a tag name follows the `<`");
    if is_closing {
        let spaced = skip_space(text, at);
        return (text.byte(spaced) == Some(b'>')).then_some(spaced.saturating_add(1));
    }
    loop {
        let spaced = skip_space(text, at);
        debug_assert!(spaced >= at, "whitespace is skipped forward");
        match text.byte(spaced)? {
            b'>' => return Some(spaced.saturating_add(1)),
            b'/' => {
                return (text.byte(spaced.saturating_add(1)) == Some(b'>'))
                    .then_some(spaced.saturating_add(2));
            }
            first
                if spaced > at && (first.is_ascii_alphabetic() || matches!(first, b'_' | b':')) =>
            {
                at = attribute_end(text, spaced)?;
            }
            _ => return None,
        }
    }
}

/// The byte after the attribute whose name starts at `start`: the name,
/// then optionally `=` between optional whitespace and a value, unquoted or
/// in single or double quotes.
fn attribute_end(text: &mut impl Lookahead, start: usize) -> Option<usize> {
    let mut at = start.saturating_add(1);
    while text.byte(at).is_some_and(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b':' | b'-')
    }) {
        at = at.saturating_add(1);
    }
    debug_assert!(at > start, "an attribute name is at least one byte");
    let spaced = skip_space(text, at);
    if text.byte(spaced) != Some(b'=') {
        return Some(at);
    }
    let value = skip_space(text, spaced.saturating_add(1));
    debug_assert!(value > spaced, "the value follows the `=`");
    let first = text.byte(value)?;
    if matches!(first, b'"' | b'\'') {
        let close = text.find(value.saturating_add(1), Needle::closing(first)?)?;
        return Some(close.saturating_add(1));
    }
    let mut end = value;
    while text.byte(end).is_some_and(|byte| {
        !is_space(byte) && !matches!(byte, b'"' | b'\'' | b'=' | b'<' | b'>' | b'`')
    }) {
        end = end.saturating_add(1);
    }
    (end > value).then_some(end)
}

/// The byte after the raw HTML or autolink whose `<` is at `start`, as
/// CommonMark §6.5 and §6.6 read them inline: an absolute URI or email
/// address in angle brackets, an open or closing tag, a comment, a
/// processing instruction, a declaration or a CDATA section.
pub(crate) fn inline_end(text: &mut impl Lookahead, start: usize) -> Option<usize> {
    if let Some(end) = autolink_end(text, start) {
        return Some(end);
    }
    let after = start.saturating_add(1);
    match text.byte(after)? {
        b'!' => special_end(text, after.saturating_add(1)),
        b'?' => text
            .find(after.saturating_add(1), Needle::INSTRUCTION_END)
            .map(|end| end.saturating_add(2)),
        _ => tag_end(text, start),
    }
}

/// The byte after the comment, declaration or CDATA section whose `<!` ends
/// right before `at`.
fn special_end(text: &mut impl Lookahead, at: usize) -> Option<usize> {
    debug_assert!(at >= 2, "`<!` comes before `at`");
    if text.byte(at) == Some(b'-') && text.byte(at.saturating_add(1)) == Some(b'-') {
        return comment_end(text, at.saturating_add(2));
    }
    let is_data = b"[CDATA["
        .iter()
        .enumerate()
        .all(|(index, byte)| text.byte(at.saturating_add(index)) == Some(*byte));
    if is_data {
        let body = at.saturating_add(b"[CDATA[".len());
        debug_assert!(body > at, "the section's text follows `[CDATA[`");
        return text
            .find(body, Needle::DATA_END)
            .map(|end| end.saturating_add(3));
    }
    if !text.byte(at)?.is_ascii_alphabetic() {
        return None;
    }
    text.find(at, Needle::CLOSE)
        .map(|end| end.saturating_add(1))
}

/// The byte after the comment whose `<!--` ends right before `body`:
/// `<!-->` and `<!--->` are whole comments, and any other runs to `-->`.
fn comment_end(text: &mut impl Lookahead, body: usize) -> Option<usize> {
    if text.byte(body) == Some(b'>') {
        return Some(body.saturating_add(1));
    }
    if text.byte(body) == Some(b'-') && text.byte(body.saturating_add(1)) == Some(b'>') {
        return Some(body.saturating_add(2));
    }
    text.find(body, Needle::COMMENT_END)
        .map(|end| end.saturating_add(3))
}

/// The byte after the autolink whose `<` is at `start`: a scheme of two to
/// 32 characters and `:`, then no space, `<`, `>` or control character up to
/// `>`; or an email address, then `>`.
fn autolink_end(text: &mut impl Lookahead, start: usize) -> Option<usize> {
    let first = start.saturating_add(1);
    let mut at = first;
    while text
        .byte(at)
        .is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'.' | b'-'))
    {
        at = at.saturating_add(1);
    }
    let scheme = at.saturating_sub(first);
    debug_assert!(at >= first, "the scheme is read forward");
    let is_scheme = (2..=32).contains(&scheme)
        && text
            .byte(first)
            .is_some_and(|byte| byte.is_ascii_alphabetic())
        && text.byte(at) == Some(b':');
    if is_scheme {
        let mut end = at.saturating_add(1);
        debug_assert!(end > first, "the address follows the scheme's `:`");
        loop {
            match text.byte(end)? {
                b'>' => return Some(end.saturating_add(1)),
                b' ' | b'<' => return None,
                byte if byte.is_ascii_control() => return None,
                _ => end = end.saturating_add(1),
            }
        }
    }
    email_end(text, first)
}

/// The byte after the email address starting at `start` and the `>` after
/// it: characters of a local part, `@`, then labels of letters, digits and
/// inner `-`, at most 63 bytes each, joined by `.`.
fn email_end(text: &mut impl Lookahead, start: usize) -> Option<usize> {
    let mut at = start;
    while text
        .byte(at)
        .is_some_and(|byte| byte.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&byte))
    {
        at = at.saturating_add(1);
    }
    if at == start || text.byte(at) != Some(b'@') {
        return None;
    }
    debug_assert!(at > start, "the local part is at least one byte");
    let mut label = at.saturating_add(1);
    loop {
        let mut end = label;
        while text
            .byte(end)
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            end = end.saturating_add(1);
        }
        debug_assert!(end >= label, "a label is read forward");
        let label_bytes = end.saturating_sub(label);
        let is_label = (1..=63).contains(&label_bytes)
            && text.byte(label) != Some(b'-')
            && text.byte(end.saturating_sub(1)) != Some(b'-');
        if !is_label {
            return None;
        }
        match text.byte(end)? {
            b'>' => return Some(end.saturating_add(1)),
            b'.' => label = end.saturating_add(1),
            _ => return None,
        }
    }
}
