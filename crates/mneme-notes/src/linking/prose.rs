//! The text of a note that links, tags, mentions, block references and ink
//! embeds come from, and the inline code inside that text.
//!
//! [`classify`] walks a note's lines, as [`crate::lines`] splits them, and
//! says which are code: Markdown fenced code, as [`crate::fence::Scanner`]
//! finds it in the body after any [`crate::frontmatter`], and AsciiDoc
//! listing, literal and comment blocks and single-line comments.
//! [`stretches`] groups the text lines into the paragraphs an inline code
//! span may cross, and [`CodeSpans`] finds the spans of one paragraph as a
//! reader walks it, looking ahead only as far as an opening run's closer. A
//! reader that may stop early walks a paragraph with [`CodeSpans::growing`],
//! which finds the paragraph's later lines only as it or its inline code
//! reaches them.
//!
//! In Markdown, constructs that come before a backtick run as a reader walks
//! left to right hold their backticks, which open no span: an inline link's
//! or image's destination and title, an autolink and raw HTML.

#![allow(unknown_lints, mutating_input_in_pure)] // readers stream a note's lines and inline syntax through state they own; each `&mut` call is one step of that walk

/// What one line of a source is to the readers of its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    /// A line of Markdown front matter: text, but never one paragraph with
    /// another line, never prose for tags and never a block reference.
    Header,
    /// Text outside code.
    Text,
    /// Fenced code, an AsciiDoc listing, literal or comment block, a comment
    /// line, or one of their delimiters.
    Code,
}

/// Which lines of a source are text rather than code.
///
/// Markdown fenced code opens and closes as [`crate::fence::Scanner`] decides,
/// on the line as written. AsciiDoc listing (`----`), literal (`....`) and
/// comment (`////`) blocks run from a line of four or more of one delimiter
/// character, without trailing blanks, to the next line of exactly the same
/// delimiter, so another block's delimiter inside one is its content; a line
/// that starts with `//` and is no delimiter, such as `//// note`, is a
/// single-line comment and opens nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Blocks {
    Markdown(crate::fence::Scanner),
    /// The character and length of the open AsciiDoc block's delimiter.
    AsciiDoc(Option<(u8, usize)>),
}

impl Blocks {
    /// Outside every block of a source in `format`.
    pub(crate) fn new(format: crate::Format) -> Blocks {
        if format == crate::Format::Markdown {
            Blocks::Markdown(crate::fence::Scanner::default())
        } else {
            Blocks::AsciiDoc(None)
        }
    }

    /// Whether the next `line` of the source is text rather than code, a
    /// comment or one of their delimiters.
    pub(crate) fn is_text(&mut self, line: &str) -> bool {
        self.read(line).is_some()
    }

    /// The shape of the next `line` of the source among the paragraphs
    /// around it when it is text, or `None` when it is code, a comment or one
    /// of their delimiters.
    #[allow(unknown_lints, fragile_exhaustive_enum_match)] // each format reads its own blocks, so a new one must be read here
    fn read(&mut self, line: &str) -> Option<Shape> {
        match self {
            Blocks::Markdown(scanner) => {
                let (kind, continues) = scanner.line_in_paragraph(line);
                (!kind.is_code()).then(|| {
                    if continues {
                        Shape::Continues
                    } else if scanner.is_in_paragraph() {
                        Shape::Starts
                    } else {
                        Shape::Alone
                    }
                })
            }
            Blocks::AsciiDoc(open) => {
                let delimiter = asciidoc_delimiter(line.trim_end());
                match *open {
                    Some(opening) => {
                        if delimiter == Some(opening) {
                            *open = None;
                        }
                        None
                    }
                    None => {
                        *open = delimiter;
                        (delimiter.is_none() && !line.starts_with("//"))
                            .then(|| asciidoc_shape(crate::lines::without_ending(line)))
                    }
                }
            }
        }
    }
}

/// The character and length of an AsciiDoc listing, literal or comment block
/// delimiter: a whole line of four or more `-`, `.` or `/`.
fn asciidoc_delimiter(line: &str) -> Option<(u8, usize)> {
    let character = *line
        .as_bytes()
        .first()
        .filter(|byte| matches!(byte, b'-' | b'.' | b'/'))?;
    (line.len() >= 4 && line.bytes().all(|byte| byte == character))
        .then_some((character, line.len()))
}

/// One line of a source: the byte it starts at, the line with its ending,
/// its role, and, when it is text, its shape among the paragraphs around it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Classified<'a> {
    pub(crate) start: usize,
    pub(crate) line: &'a str,
    pub(crate) role: Role,
    shape: Shape,
}

/// The lines of a whole source in `format` and their roles, Markdown front
/// matter included.
pub(crate) fn classify(source: &str, format: crate::Format) -> Classify<'_> {
    let header_end = if format == crate::Format::Markdown {
        crate::frontmatter::end(source).unwrap_or(0)
    } else {
        0
    };
    Classify {
        lines: crate::lines::of(source),
        blocks: Blocks::new(format),
        header_end,
        next_start: 0,
    }
}

/// The lines of a body in `format` that front matter, if any, was already
/// cut from, and their roles.
pub(crate) fn classify_body(body: &str, format: crate::Format) -> Classify<'_> {
    Classify {
        lines: crate::lines::of(body),
        blocks: Blocks::new(format),
        header_end: 0,
        next_start: 0,
    }
}

/// The lines of a source and their roles; see [`classify`].
#[derive(Clone, Debug)]
pub(crate) struct Classify<'a> {
    lines: crate::lines::Split<'a>,
    blocks: Blocks,
    /// The byte the body starts at after front matter; the body's fenced
    /// code state starts there.
    header_end: usize,
    /// The byte the next line starts at.
    next_start: usize,
}

impl<'a> Iterator for Classify<'a> {
    type Item = Classified<'a>;

    fn next(&mut self) -> Option<Classified<'a>> {
        let line = self.lines.next()?;
        let start = self.next_start;
        self.next_start = self.next_start.saturating_add(line.len());
        let (role, shape) = if start < self.header_end {
            (Role::Header, Shape::Alone)
        } else {
            self.blocks
                .read(line)
                .map_or((Role::Code, Shape::Alone), |shape| (Role::Text, shape))
        };
        Some(Classified {
            start,
            line,
            role,
            shape,
        })
    }
}

/// A run of whole lines of a source: one paragraph of text lines that an
/// inline code span may cross, or a single line that is code, front matter,
/// blank or a block of its own.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stretch<'a> {
    /// The byte of the source the stretch starts at.
    pub(crate) start: usize,
    /// The stretch's lines, with their endings.
    pub(crate) text: &'a str,
    pub(crate) role: Role,
    /// The format of the source, whose inline syntax the stretch is in.
    pub(crate) format: crate::Format,
}

/// The stretches of a whole source in `format`.
pub(crate) fn stretches(source: &str, format: crate::Format) -> Stretches<'_> {
    Stretches::new(source, format, classify(source, format))
}

/// The stretches of a body in `format` that front matter was cut from.
pub(crate) fn body_stretches(body: &str, format: crate::Format) -> Stretches<'_> {
    Stretches::new(body, format, classify_body(body, format))
}

/// The stretches of a source; see [`stretches`].
pub(crate) struct Stretches<'a> {
    source: &'a str,
    format: crate::Format,
    lines: std::iter::Peekable<Classify<'a>>,
    /// Whether a later text line may still join the open stretch.
    joins: bool,
}

impl<'a> Stretches<'a> {
    fn new(source: &'a str, format: crate::Format, lines: Classify<'a>) -> Stretches<'a> {
        Stretches {
            source,
            format,
            lines: lines.peekable(),
            joins: false,
        }
    }

    /// The first line of the next stretch, which later lines may join only
    /// when it is text that starts or continues a paragraph.
    pub(crate) fn open(&mut self) -> Option<Classified<'a>> {
        let first = self.lines.next()?;
        self.joins =
            first.role == Role::Text && matches!(first.shape, Shape::Starts | Shape::Continues);
        Some(first)
    }

    /// The next line of the open stretch, when it continues its paragraph;
    /// a line that does not is left to open the next stretch.
    fn extend(&mut self) -> Option<Classified<'a>> {
        let next = self.lines.peek().copied().filter(|_| self.joins)?;
        if next.role != Role::Text || next.shape != Shape::Continues {
            // The line is the first of the next stretch.
            self.joins = false;
            return None;
        }
        self.lines.next()
    }
}

impl<'a> Iterator for Stretches<'a> {
    type Item = Stretch<'a>;

    fn next(&mut self) -> Option<Stretch<'a>> {
        let first = self.open()?;
        let mut end = first.start.saturating_add(first.line.len());
        while let Some(next) = self.extend() {
            end = next.start.saturating_add(next.line.len());
        }
        Some(Stretch {
            start: first.start,
            text: self.source.get(first.start..end).unwrap_or_default(),
            role: first.role,
            format: self.format,
        })
    }
}

/// How a text line sits among the paragraphs around it.
///
/// A Markdown line's shape is what [`crate::fence::Scanner`] makes of it in
/// its containers, as CommonMark reads it: a line continues the paragraph
/// above unless it starts a block that may interrupt one, so a `2.` item, a
/// heading or rule indented four or more columns past its container, or a
/// lazy line after a quote all continue it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    /// An AsciiDoc line of only blanks.
    Blank,
    /// No paragraph: a blank Markdown line, a heading, a thematic break or
    /// setext underline, an AsciiDoc block delimiter, attribute line or block
    /// title.
    Alone,
    /// The first line of a paragraph, such as one in a new list item or quote.
    Starts,
    /// A line a paragraph above may continue into.
    Continues,
}

/// The shape of text `line` of an AsciiDoc source, without its line ending.
fn asciidoc_shape(line: &str) -> Shape {
    if crate::editing::outline::is_blank(line) {
        Shape::Blank
    } else if crate::editing::outline::is_asciidoc_title(line)
        || crate::editing::outline::is_asciidoc_lead(line)
        || crate::editing::outline::is_asciidoc_delimiter(line)
    {
        Shape::Alone
    } else if crate::editing::outline::is_asciidoc_list_item(line) {
        Shape::Starts
    } else {
        Shape::Continues
    }
}

/// The inline code spans of one paragraph, found as a reader walks it.
///
/// As in CommonMark, a run of backticks that no backslash escapes opens a
/// span that the next run of exactly as many backticks closes, across line
/// breaks; inside a span a backslash is literal, so a run after one still
/// closes it. A run no later run matches is literal text. A reader asks about
/// positions in increasing order, and the spans are found only as far as it
/// asks: an opening run looks ahead for its closer, and the runs that lookahead
/// passes are remembered by length, and a lookahead that finds no closer
/// leaves the whole paragraph behind it, so the whole walk is linear in the
/// bytes it reaches however many unmatched runs it meets.
///
/// In Markdown the reader also walks the paragraph's other inline syntax
/// that may hold a backtick: an autolink or raw HTML from its `<`, and an
/// inline link or image whose text closes with `](`, from its destination
/// to its closing `)`. Their backticks open no span, though a lookahead for
/// a closer still finds them, as CommonMark reads them. A `]` closes the
/// nearest `[` or `![` still open, and once a link forms no `[` before it
/// starts another. A search for a closing quote, parenthesis or marker that
/// finds none to the paragraph's end is remembered, so no later search from
/// past where it began reads that tail again.
pub(crate) struct CodeSpans<'a> {
    /// The paragraph, or for a growing one the source from its first line on.
    text: &'a str,
    /// Whether the paragraph's inline syntax is Markdown's.
    is_markdown: bool,
    /// The bytes of `text` known to be the paragraph's.
    end: usize,
    /// The stretches of the source after the lines known so far, which
    /// extend a growing paragraph one line at a time.
    rest: Option<Stretches<'a>>,
    /// The byte of the stretches' source that `text` starts at.
    base: usize,
    /// Every byte before this one is classified.
    position: usize,
    /// The latest span found.
    span: Option<std::ops::Range<usize>>,
    /// The starts of the runs a lookahead passed, by run length, in order.
    ahead: std::collections::BTreeMap<usize, std::collections::VecDeque<usize>>,
    /// Every run before this byte is in `ahead` or was passed by the reader.
    frontier: usize,
    /// Whether each `[` or `![` still open is an image's, innermost last.
    openers: Vec<bool>,
    /// The open `[` before this place in `openers` start no link.
    active_from: usize,
    /// For each [`crate::fence::html::Needle`], the byte from which a search
    /// found none to the paragraph's end.
    absent: [usize; crate::fence::html::Needle::COUNT],
    /// Bytes the closer lookahead examined.
    #[cfg(test)]
    looked: usize,
}

impl<'a> CodeSpans<'a> {
    /// The spans of the paragraph `text` in `format`.
    pub(crate) fn new(text: &'a str, format: crate::Format) -> CodeSpans<'a> {
        CodeSpans {
            text,
            is_markdown: format == crate::Format::Markdown,
            end: text.len(),
            rest: None,
            base: 0,
            position: 0,
            span: None,
            ahead: std::collections::BTreeMap::new(),
            frontier: 0,
            openers: Vec::new(),
            active_from: 0,
            absent: [usize::MAX; crate::fence::html::Needle::COUNT],
            #[cfg(test)]
            looked: 0,
        }
    }

    /// The spans of the paragraph that `first`, the line [`Stretches::open`]
    /// just returned from `rest` over `source`, opens. Its later lines are
    /// found only as [`CodeSpans::line`] or a lookahead for a closer reaches
    /// them; [`CodeSpans::into_rest`] hands the stretches back after it.
    pub(crate) fn growing(
        source: &'a str,
        first: Classified<'a>,
        rest: Stretches<'a>,
    ) -> CodeSpans<'a> {
        let format = rest.format;
        CodeSpans {
            end: first.line.len(),
            rest: Some(rest),
            base: first.start,
            ..CodeSpans::new(source.get(first.start..).unwrap_or_default(), format)
        }
    }

    /// The stretches of the source after the paragraph's lines found so far.
    pub(crate) fn into_rest(self) -> Option<Stretches<'a>> {
        self.rest
    }

    /// The line of the paragraph that starts at byte `from`, with its
    /// ending, once the paragraph is known to reach it.
    pub(crate) fn line(&mut self, from: usize) -> Option<&'a str> {
        while from >= self.end {
            if !self.grow() {
                return None;
            }
        }
        crate::lines::of(self.text.get(from..self.end)?).next()
    }

    /// Take the paragraph's next line into it; whether there was one.
    fn grow(&mut self) -> bool {
        let Some(line) = self.rest.as_mut().and_then(Stretches::extend) else {
            return false;
        };
        self.end = line
            .start
            .saturating_sub(self.base)
            .saturating_add(line.line.len());
        true
    }

    /// The bytes known to be the paragraph's.
    fn known(&self) -> &'a [u8] {
        self.text.as_bytes().get(..self.end).unwrap_or_default()
    }

    /// The code span, backticks included, that holds byte `at`; `at` never
    /// decreases from one call to the next.
    pub(crate) fn at(&mut self, at: usize) -> Option<std::ops::Range<usize>> {
        loop {
            if let Some(span) = self.span.clone().filter(|span| span.contains(&at)) {
                return Some(span);
            }
            if at < self.position {
                return None;
            }
            self.next_span(at.saturating_add(1))?;
        }
    }

    /// The parts of the code spans inside `range`, in order; `range` never
    /// starts before the end of an earlier call's.
    pub(crate) fn within(&mut self, range: std::ops::Range<usize>) -> Vec<std::ops::Range<usize>> {
        let mut found = Vec::new();
        let mut keep = |span: std::ops::Range<usize>| {
            let clipped = span.start.max(range.start)..span.end.min(range.end);
            if !clipped.is_empty() {
                found.push(clipped);
            }
        };
        if let Some(span) = self.span.clone() {
            keep(span);
        }
        while let Some(span) = self.next_span(range.end) {
            keep(span);
        }
        found
    }

    /// The next span whose opening run starts before `until`.
    fn next_span(&mut self, until: usize) -> Option<std::ops::Range<usize>> {
        debug_assert!(
            self.position <= self.text.len(),
            "the reader is in the text"
        );
        debug_assert!(
            self.active_from <= self.openers.len(),
            "only open brackets are inactive"
        );
        while self.position < until {
            let byte = *self.known().get(self.position)?;
            match byte {
                b'\\' => {
                    let is_escape = self
                        .known()
                        .get(self.position.saturating_add(1))
                        .is_some_and(u8::is_ascii_punctuation);
                    self.position = self.position.saturating_add(if is_escape { 2 } else { 1 });
                }
                b'`' => {
                    let start = self.position;
                    let end = self.run_end(start);
                    match self.closer(start..end) {
                        Some(close) => {
                            let span = start..close.saturating_add(end.saturating_sub(start));
                            self.position = span.end;
                            self.span = Some(span.clone());
                            return Some(span);
                        }
                        None => self.position = end,
                    }
                }
                b'!' | b'[' | b']' | b'<' if self.is_markdown => self.inline(byte),
                _ => self.position = self.position.saturating_add(1),
            }
        }
        None
    }

    /// Read the Markdown inline syntax that `byte`, at the reader's place,
    /// may start, moving the place past it: an autolink or raw HTML at `<`,
    /// a link or image opener at `[` or `![`, and at `]` the destination and
    /// title of the inline link or image it closes.
    fn inline(&mut self, byte: u8) {
        let at = self.position;
        let next = at.saturating_add(1);
        self.position = match byte {
            b'<' => crate::fence::html::inline_end(self, at).unwrap_or(next),
            b'[' => {
                self.openers.push(false);
                next
            }
            b'!' if self.known().get(next) == Some(&b'[') => {
                self.openers.push(true);
                next.saturating_add(1)
            }
            b']' => self.close_bracket(next),
            _ => next,
        };
    }

    /// The place after a `]` that ends right before `after`: past the
    /// destination and title of the inline link or image it closes, or
    /// `after` when it closes none.
    fn close_bracket(&mut self, after: usize) -> usize {
        let Some(is_image) = self.openers.pop() else {
            return after;
        };
        let remaining = self.openers.len();
        let is_active = is_image || remaining >= self.active_from;
        self.active_from = self.active_from.min(remaining);
        if !is_active || self.known().get(after) != Some(&b'(') {
            return after;
        }
        let Some(end) = self.link_end(after) else {
            return after;
        };
        if !is_image {
            // No link holds another, so no `[` before this one opens one.
            self.active_from = remaining;
        }
        end
    }

    /// The byte after the `)` that closes the inline link tail whose `(` is
    /// at `open`: optional whitespace, a destination on one line, and
    /// optionally whitespace and a title, then optional whitespace and `)`.
    fn link_end(&mut self, open: usize) -> Option<usize> {
        use crate::fence::html::Lookahead as _;
        let start = crate::fence::html::skip_space(self, open.saturating_add(1));
        debug_assert!(start > open, "the destination follows the `(`");
        if self.byte(start)? == b')' {
            return Some(start.saturating_add(1));
        }
        // A destination holds no line ending, so it lies inside the line
        // `start` is on, which reading `start` made known.
        let line = self.text.get(start..self.end)?;
        let rest = crate::fence::destination(line)?;
        let after = self.end.saturating_sub(rest.len());
        debug_assert!(after > start, "a destination is at least one byte");
        let spaced = crate::fence::html::skip_space(self, after);
        if self.byte(spaced)? == b')' {
            return Some(spaced.saturating_add(1));
        }
        if spaced == after {
            // A title is set off from the destination by whitespace.
            return None;
        }
        let title = self.title_end(spaced)?;
        let close = crate::fence::html::skip_space(self, title);
        (self.byte(close)? == b')').then_some(close.saturating_add(1))
    }

    /// The byte after the link title whose opening `"`, `'` or `(` is at
    /// `open`: up to the first closing character no backslash escapes, with
    /// no unescaped `(` inside parentheses.
    fn title_end(&mut self, open: usize) -> Option<usize> {
        use crate::fence::html::Lookahead as _;
        let quote = self.byte(open)?;
        let needle = crate::fence::html::Needle::closing(quote)?;
        let mut at = open.saturating_add(1);
        debug_assert!(at > open, "the title follows its opener");
        loop {
            let close = self.find(at, needle)?;
            debug_assert!(close >= at, "a closer is found ahead");
            while at < close {
                match self.byte(at)? {
                    b'\\'
                        if self
                            .byte(at.saturating_add(1))
                            .is_some_and(|next| next.is_ascii_punctuation()) =>
                    {
                        at = at.saturating_add(2);
                    }
                    b'(' if quote == b'(' => return None,
                    _ => at = at.saturating_add(1),
                }
            }
            if at == close {
                return Some(close.saturating_add(1));
            }
            // A backslash escaped that closer; look for the next.
        }
    }

    /// The byte after the run of backticks at `start`. A run never crosses
    /// a line ending, so it ends inside the lines known.
    fn run_end(&self, start: usize) -> usize {
        let run_bytes = self
            .known()
            .get(start..)
            .unwrap_or_default()
            .iter()
            .take_while(|byte| **byte == b'`')
            .count();
        start.saturating_add(run_bytes)
    }

    /// The start of the first run as long as the opening `run` at or after
    /// its end, which never decreases from one call to the next. A growing
    /// paragraph takes in its later lines as the search reaches them, and a
    /// search that finds no closer moves the frontier to the paragraph's
    /// end, so no later search reads the same bytes again.
    fn closer(&mut self, run: std::ops::Range<usize>) -> Option<usize> {
        debug_assert!(!run.is_empty(), "an opening run holds a backtick");
        let run_bytes = run.len();
        let after = run.end;
        debug_assert!(after <= self.end, "a run ends inside the lines known");
        self.frontier = self.frontier.max(after);
        if let Some(starts) = self.ahead.get_mut(&run_bytes) {
            while starts.front().is_some_and(|start| *start < after) {
                starts.pop_front();
            }
            if let Some(start) = starts.front() {
                return Some(*start);
            }
        }
        loop {
            let unread = self.known().get(self.frontier..).unwrap_or_default();
            let found = unread.iter().position(|byte| *byte == b'`');
            #[cfg(test)]
            {
                self.looked = self.looked.saturating_add(
                    found.map_or(unread.len(), |ahead_bytes| ahead_bytes.saturating_add(1)),
                );
            }
            let Some(ahead_bytes) = found else {
                self.frontier = self.end;
                if self.grow() {
                    continue;
                }
                return None;
            };
            let start = self.frontier.saturating_add(ahead_bytes);
            let end = self.run_end(start);
            self.frontier = end;
            let found = end.saturating_sub(start);
            if found == run_bytes {
                return Some(start);
            }
            self.ahead.entry(found).or_default().push_back(start);
        }
    }
}

impl crate::fence::html::Lookahead for CodeSpans<'_> {
    /// The byte at `at` of the paragraph, taking in its later lines as far
    /// as `at`.
    fn byte(&mut self, at: usize) -> Option<u8> {
        while at >= self.end {
            if !self.grow() {
                return None;
            }
        }
        self.known().get(at).copied()
    }

    /// The first `needle` at or after `from` in the paragraph, taking in its
    /// later lines until one holds it. A search that finds none is
    /// remembered, so a later one from past where it began reads nothing.
    fn find(&mut self, from: usize, needle: crate::fence::html::Needle) -> Option<usize> {
        let index = needle.index();
        debug_assert!(
            index < crate::fence::html::Needle::COUNT,
            "every needle has a place"
        );
        if self.absent.get(index).is_some_and(|absent| from >= *absent) {
            return None;
        }
        let wanted = needle.bytes();
        debug_assert!(!wanted.is_empty(), "a needle holds bytes to find");
        let mut start = from;
        loop {
            let found = self.known().get(start..).and_then(|unread| {
                unread
                    .windows(wanted.len())
                    .position(|window| window == wanted)
            });
            if let Some(ahead_bytes) = found {
                return Some(start.saturating_add(ahead_bytes));
            }
            // A needle may straddle the end of the lines known.
            let resume = self
                .end
                .saturating_sub(wanted.len().saturating_sub(1))
                .max(from);
            if !self.grow() {
                if let Some(absent) = self.absent.get_mut(index) {
                    *absent = (*absent).min(from);
                }
                return None;
            }
            start = resume;
        }
    }
}

#[cfg(test)]
mod tests {
    /// Every code span of `text`.
    fn spans(text: &str) -> Vec<std::ops::Range<usize>> {
        super::CodeSpans::new(text, crate::Format::Markdown).within(0..text.len())
    }

    #[test]
    fn runs_pair_with_the_next_run_of_equal_length() {
        assert_eq!(spans("a `b` c"), vec![2..5]);
        assert_eq!(spans("``a ` b`` c"), vec![0..9]);
        assert_eq!(spans("```x`` y```"), vec![0..11]);
        assert_eq!(spans("`` a ` b"), Vec::<std::ops::Range<usize>>::new());
        assert_eq!(spans("`a` ``b`` `c"), vec![0..3, 4..9]);
    }

    #[test]
    fn an_escaped_backtick_opens_nothing_but_closes_inside_code() {
        // The escaped backtick is literal, so the span is the one after it.
        assert_eq!(spans("\\` a `b` c"), vec![5..8]);
        assert_eq!(spans("\\``b`"), vec![2..5]);
        // Inside code a backslash is literal and the run after it closes.
        assert_eq!(spans("`a\\` b`"), vec![0..4]);
        // An escaped backslash leaves the backtick after it unescaped.
        assert_eq!(spans("\\\\`a`"), vec![2..5]);
    }

    #[test]
    fn a_span_crosses_the_lines_of_its_paragraph() {
        let text = "a ``x\n[[Old]]\ny`` b\n";
        let mut code = super::CodeSpans::new(text, crate::Format::Markdown);
        assert_eq!(code.at(0), None);
        assert_eq!(code.at(8), Some(2..17));
        assert_eq!(code.within(14..20), vec![14..17]);
    }

    #[test]
    fn paragraphs_end_at_blank_lines_blocks_and_code() {
        let source = "a ``\nb\n\n# h ``\n- c\n  d\n```\ncode\n```\n> e\n> > f\n";
        let found: Vec<(&str, super::Role)> = super::stretches(source, crate::Format::Markdown)
            .map(|stretch| (stretch.text, stretch.role))
            .collect();
        let text = super::Role::Text;
        let code = super::Role::Code;
        assert_eq!(
            found,
            vec![
                ("a ``\nb\n", text),
                ("\n", text),
                ("# h ``\n", text),
                ("- c\n  d\n", text),
                ("```\n", code),
                ("code\n", code),
                ("```\n", code),
                ("> e\n", text),
                ("> > f\n", text),
            ]
        );
        let header: Vec<super::Role> =
            super::stretches("---\na: b\n---\nx\n", crate::Format::Markdown)
                .map(|stretch| stretch.role)
                .collect();
        let front = super::Role::Header;
        assert_eq!(header, vec![front, front, front, text]);
    }

    #[test]
    fn runs_of_distinct_lengths_stay_literal() {
        let text: String = (1..=200).map(|length| "`".repeat(length) + " ").collect();
        assert_eq!(spans(&text), Vec::<std::ops::Range<usize>>::new());
    }

    #[test]
    fn a_reader_that_stops_early_looks_no_further_than_its_closer() {
        let text = format!("#tag `code` then {}", "` `` ".repeat(10_000));
        let mut code = super::CodeSpans::new(&text, crate::Format::Markdown);
        assert_eq!(code.at(6), Some(5..11));
        assert!(code.ahead.is_empty(), "no run past the closer was recorded");
        assert_eq!(code.frontier, 11);
    }

    #[test]
    fn unmatched_openers_read_the_tail_after_them_once() {
        let runs: String = (1..=200).map(|length| "`".repeat(length) + " ").collect();
        let text = format!("{runs}{}", "x".repeat(200_000));
        let mut code = super::CodeSpans::new(&text, crate::Format::Markdown);
        assert_eq!(code.within(0..text.len()), Vec::new());
        assert!(
            code.looked <= text.len(),
            "{} bytes looked at for a {}-byte paragraph",
            code.looked,
            text.len()
        );
    }

    #[test]
    fn only_three_or_more_marks_are_a_thematic_break() {
        let source = "start ``open\n_\n[[Old]]\nend``\n";
        let found: Vec<&str> = super::stretches(source, crate::Format::Markdown)
            .map(|stretch| stretch.text)
            .collect();
        assert_eq!(found, vec![source]);
        assert_eq!(spans(source), vec![6..source.len().saturating_sub(1)]);
        for (line, is_break) in [
            ("_", false),
            ("*", false),
            ("__", false),
            ("___", true),
            ("* * *", true),
            ("-\t-  -", true),
            ("-", true),
            ("===", true),
            ("= =", false),
            ("_ _ x", false),
            ("   ___", true),
            ("    ___", false),
            ("\t___", false),
            ("    # x", false),
            ("2. item", false),
            ("1. item", true),
        ] {
            let source = format!("a\n{line}\nb\n");
            let count = super::stretches(&source, crate::Format::Markdown).count();
            assert_eq!(count > 1, is_break, "{line:?}");
        }
    }

    #[test]
    fn a_line_indented_four_columns_continues_the_paragraph_above() {
        let source = "start ``open\n    ___\n[[Old]]\nend``\n";
        let found: Vec<&str> = super::stretches(source, crate::Format::Markdown)
            .map(|stretch| stretch.text)
            .collect();
        assert_eq!(found, vec![source]);
        let quoted = "> start ``open\n>     ___\n> [[Old]]\n> end``\n";
        assert_eq!(super::stretches(quoted, crate::Format::Markdown).count(), 1);
        let listed = "- start\n\n     ___\n  after\n";
        let found: Vec<&str> = super::stretches(listed, crate::Format::Markdown)
            .map(|stretch| stretch.text)
            .collect();
        assert_eq!(
            found,
            vec!["- start\n", "\n", "     ___\n", "  after\n"],
            "three columns past the item's content is still a break"
        );
    }

    #[test]
    fn a_growing_paragraph_reads_only_the_lines_asked_for() {
        let source = format!("#a `b\n{}", "more ` text\n".repeat(1_000));
        let mut lines = super::body_stretches(&source, crate::Format::Markdown);
        let first = lines.open().expect("a first line");
        let mut code = super::CodeSpans::growing(&source, first, lines);
        assert_eq!(code.line(0), Some("#a `b\n"));
        assert_eq!(code.end, 6, "no later line of the paragraph was read");
        // The single backtick pairs with the one on the next line, which the
        // lookahead takes in, and no further.
        assert_eq!(code.at(3), Some(3..12));
        assert_eq!(code.end, 18);
        assert_eq!(code.line(6), Some("more ` text\n"));
    }
}
