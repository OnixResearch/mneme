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
//! A raw-text name opens no block of the last kind, though its closing tag,
//! such as a `</pre>` alone on its line, starts one.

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
    /// Whether `text`, part of one line, holds this end, and the bytes
    /// examined to decide.
    pub(super) fn is_in(self, text: &str) -> (bool, usize) {
        let is_in = if let End::Marker(marker) = self {
            text.contains(marker)
        } else {
            holds_raw_close(text)
        };
        (is_in, text.len())
    }

    /// The end of the comment, processing instruction, declaration or CDATA
    /// section that `rest`, the text after a `<`, starts.
    fn of_special(rest: &str) -> Option<End> {
        let marker = if rest.starts_with("!--") {
            "-->"
        } else if rest.starts_with('?') {
            "?>"
        } else if rest.starts_with("![CDATA[") {
            "]]>"
        } else if rest
            .strip_prefix('!')
            .is_some_and(|after| after.starts_with(|first: char| first.is_ascii_alphabetic()))
        {
            ">"
        } else {
            return None;
        };
        Some(End::Marker(marker))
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
    /// starts. Also the bytes examined to decide.
    pub(super) fn start(text: &str, is_in_paragraph: bool) -> (Option<Block>, usize) {
        let Some(rest) = text.strip_prefix('<') else {
            return (None, 0);
        };
        let block = End::of_special(rest)
            .map(Block::Until)
            .or_else(|| Block::tagged(text, is_in_paragraph));
        (block, text.len())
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
        // Only an open tag with a raw-text name is kept from starting a
        // block that a blank line ends; its closing tag starts one.
        if is_in_paragraph || (is_raw && !is_closing) {
            return None;
        }
        let bytes = text.as_bytes();
        let end = tag_end(Slice(bytes), 0).1?;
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
/// Each read hands the text back as it is after the read.
pub(crate) trait Lookahead: Sized {
    /// The byte at `at`, or `None` past the end.
    fn byte(self, at: usize) -> (Self, Option<u8>);

    /// The start of the first `needle` at or after `from`.
    fn find(self, from: usize, needle: Needle) -> (Self, Option<usize>);
}

/// A whole byte string read as [`Lookahead`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct Slice<'a>(pub(crate) &'a [u8]);

impl Lookahead for Slice<'_> {
    fn byte(self, at: usize) -> (Self, Option<u8>) {
        (self, self.0.get(at).copied())
    }

    fn find(self, from: usize, needle: Needle) -> (Self, Option<usize>) {
        let wanted = needle.bytes();
        let found = self.0.get(from..).and_then(|unread| {
            unread
                .windows(wanted.len())
                .position(|window| window == wanted)
        });
        (
            self,
            found.map(|ahead_bytes| from.saturating_add(ahead_bytes)),
        )
    }
}

/// The first byte at or after `from` that `text` does not hold or that
/// `keep` refuses.
fn run_while<L: Lookahead>(text: L, from: usize, keep: impl Fn(u8) -> bool) -> (L, usize) {
    let mut text = text;
    let mut at = from;
    loop {
        let (read, byte) = text.byte(at);
        text = read;
        if !byte.is_some_and(&keep) {
            return (text, at);
        }
        at = at.saturating_add(1);
    }
}

/// Whether `text` holds `wanted` at `at`.
fn holds<L: Lookahead>(text: L, at: usize, wanted: &[u8]) -> (L, bool) {
    let mut text = text;
    for (index, expected) in wanted.iter().enumerate() {
        let (read, byte) = text.byte(at.saturating_add(index));
        text = read;
        if byte != Some(*expected) {
            return (text, false);
        }
    }
    (text, true)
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
pub(crate) fn skip_space<L: Lookahead>(text: L, at: usize) -> (L, usize) {
    run_while(text, at, is_space)
}

/// The byte after the open or closing tag whose `<` is at `start`: `<`, a
/// tag name, attributes each after whitespace, optional whitespace and `>`
/// or `/>`; or `</`, a tag name, optional whitespace and `>`.
pub(crate) fn tag_end<L: Lookahead>(text: L, start: usize) -> (L, Option<usize>) {
    let after = start.saturating_add(1);
    let (text, is_closing) = holds(text, after, b"/");
    let name = if is_closing {
        after.saturating_add(1)
    } else {
        after
    };
    let (text, first) = text.byte(name);
    if !first.is_some_and(|byte| byte.is_ascii_alphabetic()) {
        return (text, None);
    }
    let (mut text, mut at) = run_while(text, name, |byte| {
        byte.is_ascii_alphanumeric() || byte == b'-'
    });
    debug_assert!(at > name, "a tag name follows the `<`");
    if is_closing {
        let (text, spaced) = skip_space(text, at);
        let (text, is_closed) = holds(text, spaced, b">");
        return (text, is_closed.then_some(spaced.saturating_add(1)));
    }
    loop {
        let (read, spaced) = skip_space(text, at);
        debug_assert!(spaced >= at, "whitespace is skipped forward");
        let (read, byte) = read.byte(spaced);
        text = read;
        match byte {
            Some(b'>') => return (text, Some(spaced.saturating_add(1))),
            Some(b'/') => {
                let (text, is_closed) = holds(text, spaced.saturating_add(1), b">");
                return (text, is_closed.then_some(spaced.saturating_add(2)));
            }
            Some(first)
                if spaced > at && (first.is_ascii_alphabetic() || matches!(first, b'_' | b':')) =>
            {
                let (read, end) = attribute_end(text, spaced);
                text = read;
                let Some(end) = end else {
                    return (text, None);
                };
                at = end;
            }
            Some(_) | None => return (text, None),
        }
    }
}

/// The byte after the attribute whose name starts at `start`: the name,
/// then optionally `=` between optional whitespace and a value, unquoted or
/// in single or double quotes.
fn attribute_end<L: Lookahead>(text: L, start: usize) -> (L, Option<usize>) {
    let (text, at) = run_while(text, start.saturating_add(1), |byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b':' | b'-')
    });
    debug_assert!(at > start, "an attribute name is at least one byte");
    let (text, spaced) = skip_space(text, at);
    let (text, is_assigned) = holds(text, spaced, b"=");
    if !is_assigned {
        return (text, Some(at));
    }
    let (text, value) = skip_space(text, spaced.saturating_add(1));
    debug_assert!(value > spaced, "the value follows the `=`");
    let (text, first) = text.byte(value);
    let Some(first) = first else {
        return (text, None);
    };
    if let Some(needle) = Needle::closing(first).filter(|_| matches!(first, b'"' | b'\'')) {
        let (text, close) = text.find(value.saturating_add(1), needle);
        return (text, close.map(|close| close.saturating_add(1)));
    }
    let (text, end) = run_while(text, value, |byte| {
        !is_space(byte) && !matches!(byte, b'"' | b'\'' | b'=' | b'<' | b'>' | b'`')
    });
    (text, (end > value).then_some(end))
}

/// The byte after the raw HTML or autolink whose `<` is at `start`, as
/// CommonMark §6.5 and §6.6 read them inline: an absolute URI or email
/// address in angle brackets, an open or closing tag, a comment, a
/// processing instruction, a declaration or a CDATA section.
pub(crate) fn inline_end<L: Lookahead>(text: L, start: usize) -> (L, Option<usize>) {
    let (text, autolink) = autolink_end(text, start);
    if autolink.is_some() {
        return (text, autolink);
    }
    let after = start.saturating_add(1);
    let (text, byte) = text.byte(after);
    match byte {
        Some(b'!') => special_end(text, after.saturating_add(1)),
        Some(b'?') => {
            let (text, end) = text.find(after.saturating_add(1), Needle::INSTRUCTION_END);
            (text, end.map(|end| end.saturating_add(2)))
        }
        Some(_) => tag_end(text, start),
        None => (text, None),
    }
}

/// The byte after the comment, declaration or CDATA section whose `<!` ends
/// right before `at`.
fn special_end<L: Lookahead>(text: L, at: usize) -> (L, Option<usize>) {
    debug_assert!(at >= 2, "`<!` comes before `at`");
    let (text, is_comment) = holds(text, at, b"--");
    if is_comment {
        return comment_end(text, at.saturating_add(2));
    }
    let (text, is_data) = holds(text, at, b"[CDATA[");
    if is_data {
        let body = at.saturating_add(b"[CDATA[".len());
        debug_assert!(body > at, "the section's text follows `[CDATA[`");
        let (text, end) = text.find(body, Needle::DATA_END);
        return (text, end.map(|end| end.saturating_add(3)));
    }
    let (text, first) = text.byte(at);
    if !first.is_some_and(|byte| byte.is_ascii_alphabetic()) {
        return (text, None);
    }
    let (text, end) = text.find(at, Needle::CLOSE);
    (text, end.map(|end| end.saturating_add(1)))
}

/// The byte after the comment whose `<!--` ends right before `body`:
/// `<!-->` and `<!--->` are whole comments, and any other runs to `-->`.
fn comment_end<L: Lookahead>(text: L, body: usize) -> (L, Option<usize>) {
    let (text, is_empty) = holds(text, body, b">");
    if is_empty {
        return (text, Some(body.saturating_add(1)));
    }
    let (text, is_dash) = holds(text, body, b"->");
    if is_dash {
        return (text, Some(body.saturating_add(2)));
    }
    let (text, end) = text.find(body, Needle::COMMENT_END);
    (text, end.map(|end| end.saturating_add(3)))
}

/// The byte after the autolink whose `<` is at `start`: a scheme of two to
/// 32 characters and `:`, then no space, `<`, `>` or control character up to
/// `>`; or an email address, then `>`.
fn autolink_end<L: Lookahead>(text: L, start: usize) -> (L, Option<usize>) {
    let first = start.saturating_add(1);
    let (text, at) = run_while(text, first, |byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'.' | b'-')
    });
    let scheme = at.saturating_sub(first);
    debug_assert!(at >= first, "the scheme is read forward");
    let (text, initial) = text.byte(first);
    let (text, is_colon) = holds(text, at, b":");
    let is_scheme = (2..=32).contains(&scheme)
        && initial.is_some_and(|byte| byte.is_ascii_alphabetic())
        && is_colon;
    if is_scheme {
        let address = at.saturating_add(1);
        debug_assert!(address > first, "the address follows the scheme's `:`");
        let (text, end) = run_while(text, address, |byte| {
            !matches!(byte, b'>' | b' ' | b'<') && !byte.is_ascii_control()
        });
        let (text, is_closed) = holds(text, end, b">");
        return (text, is_closed.then_some(end.saturating_add(1)));
    }
    email_end(text, first)
}

/// The byte after the email address starting at `start` and the `>` after
/// it: characters of a local part, `@`, then labels of letters, digits and
/// inner `-`, at most 63 bytes each, joined by `.`.
fn email_end<L: Lookahead>(text: L, start: usize) -> (L, Option<usize>) {
    let (text, at) = run_while(text, start, |byte| {
        byte.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&byte)
    });
    let (mut text, is_at_sign) = holds(text, at, b"@");
    if at == start || !is_at_sign {
        return (text, None);
    }
    debug_assert!(at > start, "the local part is at least one byte");
    let mut label = at.saturating_add(1);
    loop {
        let (read, end) = run_while(text, label, |byte| {
            byte.is_ascii_alphanumeric() || byte == b'-'
        });
        debug_assert!(end >= label, "a label is read forward");
        let (read, first) = read.byte(label);
        let (read, last) = read.byte(end.saturating_sub(1));
        let (read, after) = read.byte(end);
        text = read;
        let label_bytes = end.saturating_sub(label);
        let is_label = (1..=63).contains(&label_bytes) && first != Some(b'-') && last != Some(b'-');
        match after.filter(|_| is_label) {
            Some(b'>') => return (text, Some(end.saturating_add(1))),
            Some(b'.') => label = end.saturating_add(1),
            Some(_) | None => return (text, None),
        }
    }
}
