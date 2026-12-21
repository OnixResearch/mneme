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
//! Those constructs may cross the line breaks of their paragraph, and the
//! block quote markers that start a later line of it are no part of them:
//! they read as the whitespace they stand in for, at their own offsets.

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
pub(crate) struct Blocks {
    /// The fenced code scanner of a Markdown source; `None` in AsciiDoc.
    markdown: Option<crate::fence::Scanner>,
    /// The character and length of the open AsciiDoc block's delimiter.
    asciidoc: Option<(u8, usize)>,
}

impl Blocks {
    /// Outside every block of a source in `format`.
    pub(crate) fn new(format: crate::Format) -> Blocks {
        Blocks {
            markdown: (format == crate::Format::Markdown).then(crate::fence::Scanner::default),
            asciidoc: None,
        }
    }

    /// Whether the next `line` of the source is text rather than code, a
    /// comment or one of their delimiters, and the state after it.
    pub(crate) fn reads_text(self, line: &str) -> (Blocks, bool) {
        let (blocks, shape, _) = self.read(line);
        (blocks, shape.is_some())
    }

    /// The state after the next `line` of the source; the shape of that
    /// line among the paragraphs around it when it is text, or `None` when
    /// it is code, a comment or one of their delimiters; and the bytes of
    /// the container markers it starts with.
    fn read(self, line: &str) -> (Blocks, Option<Shape>, usize) {
        let Some(scanner) = self.markdown else {
            let (open, shape) = asciidoc_line(self.asciidoc, line);
            return (
                Blocks {
                    asciidoc: open,
                    ..self
                },
                shape,
                0,
            );
        };
        let (scanner, shape, prefix_bytes) = markdown_line(scanner, line);
        let blocks = Blocks {
            markdown: Some(scanner),
            ..self
        };
        (blocks, shape, prefix_bytes)
    }
}

/// The Markdown scanner after `line`; the line's shape when it is text; and
/// the bytes of the container markers it starts with.
fn markdown_line(
    scanner: crate::fence::Scanner,
    line: &str,
) -> (crate::fence::Scanner, Option<Shape>, usize) {
    let (scanner, kind, continues, prefix_bytes) = scanner.line_in_paragraph(line);
    let shape = (!kind.is_code()).then(|| {
        if continues {
            Shape::Continues
        } else if scanner.is_in_paragraph() {
            Shape::Starts
        } else {
            Shape::Alone
        }
    });
    (scanner, shape, prefix_bytes)
}

/// The AsciiDoc block `open` after `line`, from the delimiter of the one
/// open before it, and the line's shape when it is text.
fn asciidoc_line(open: Option<(u8, usize)>, line: &str) -> (Option<(u8, usize)>, Option<Shape>) {
    let delimiter = asciidoc_delimiter(line.trim_end());
    if let Some(opening) = open {
        return ((delimiter != Some(opening)).then_some(opening), None);
    }
    let shape = (delimiter.is_none() && !line.starts_with("//"))
        .then(|| asciidoc_shape(crate::lines::without_ending(line)));
    (delimiter, shape)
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
/// its role, and, when it is text, its shape among the paragraphs around it
/// and the bytes of the container markers before its content.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Classified<'a> {
    pub(crate) start: usize,
    pub(crate) line: &'a str,
    pub(crate) role: Role,
    shape: Shape,
    prefix_bytes: usize,
}

/// The lines of a whole source in `format` and their roles, Markdown front
/// matter included.
pub(crate) fn classify(
    source: &str,
    format: crate::Format,
) -> impl Iterator<Item = Classified<'_>> {
    walk(whole(source, format), Classify::step)
}

/// The state before the first line of a whole source in `format`.
fn whole(source: &str, format: crate::Format) -> Classify<'_> {
    let header_end = if format == crate::Format::Markdown {
        crate::frontmatter::end(source).unwrap_or(0)
    } else {
        0
    };
    Classify {
        header_end,
        ..body(source, format)
    }
}

/// The state before the first line of a body in `format` that front
/// matter, if any, was already cut from.
fn body(body: &str, format: crate::Format) -> Classify<'_> {
    Classify {
        rest: body,
        blocks: Blocks::new(format),
        header_end: 0,
        next_start: 0,
    }
}

/// The items `step` makes from `state` on, up to the first it makes none.
fn walk<S, T>(state: S, step: impl Fn(S) -> (S, Option<T>)) -> impl Iterator<Item = T> {
    let mut state = Some(state);
    std::iter::from_fn(move || {
        let (next, item) = step(state.take()?);
        state = item.is_some().then_some(next);
        item
    })
}

/// The lines of a source still to read, and the state of the source's
/// blocks before them; see [`classify`].
#[derive(Clone, Debug)]
struct Classify<'a> {
    /// The source from the next line on.
    rest: &'a str,
    blocks: Blocks,
    /// The byte the body starts at after front matter; the body's fenced
    /// code state starts there.
    header_end: usize,
    /// The byte the next line starts at.
    next_start: usize,
}

impl<'a> Classify<'a> {
    /// The state after the next line, and that line and its role; `None`
    /// once every line is read.
    fn step(self) -> (Classify<'a>, Option<Classified<'a>>) {
        let Some((line, rest)) = crate::lines::first(self.rest) else {
            return (self, None);
        };
        debug_assert!(!line.is_empty(), "a line holds at least one byte");
        let start = self.next_start;
        let (blocks, role, shape, prefix_bytes) = if start < self.header_end {
            (self.blocks, Role::Header, Shape::Alone, 0)
        } else {
            let (blocks, shape, prefix_bytes) = self.blocks.read(line);
            let (role, shape) =
                shape.map_or((Role::Code, Shape::Alone), |shape| (Role::Text, shape));
            (blocks, role, shape, prefix_bytes)
        };
        debug_assert!(
            prefix_bytes <= line.len(),
            "container markers are inside their line"
        );
        let next = Classify {
            rest,
            blocks,
            header_end: self.header_end,
            next_start: start.saturating_add(line.len()),
        };
        let classified = Classified {
            start,
            line,
            role,
            shape,
            prefix_bytes,
        };
        (next, Some(classified))
    }
}

impl Classified<'_> {
    /// The container markers this line starts with, as bytes counted from
    /// `base`, when they hold a block quote marker.
    fn quote_markers(&self, base: usize) -> Option<std::ops::Range<usize>> {
        let markers = self.line.get(..self.prefix_bytes)?;
        let start = self.start.saturating_sub(base);
        markers
            .contains('>')
            .then(|| start..start.saturating_add(markers.len()))
    }
}

/// A run of whole lines of a source: one paragraph of text lines that an
/// inline code span may cross, or a single line that is code, front matter,
/// blank or a block of its own.
#[derive(Clone, Debug)]
pub(crate) struct Stretch<'a> {
    /// The byte of the source the stretch starts at.
    pub(crate) start: usize,
    /// The stretch's lines, with their endings.
    pub(crate) text: &'a str,
    pub(crate) role: Role,
    /// The format of the source, whose inline syntax the stretch is in.
    pub(crate) format: crate::Format,
    /// The state of the source's blocks after the stretch's first line,
    /// from which its later lines read again as they did.
    blocks: Blocks,
    /// Whether a block quote marker starts a later line.
    is_quoted: bool,
}

impl Stretch<'_> {
    /// The container markers that start the stretch's later lines and hold
    /// a block quote marker, as bytes of its text, in order; its lines are
    /// read again only when it has any.
    fn quoted(&self) -> Vec<std::ops::Range<usize>> {
        if !self.is_quoted {
            return Vec::new();
        }
        let first = crate::lines::first(self.text).map_or(0, |(line, _)| line.len());
        let later = Classify {
            rest: self.text.get(first..).unwrap_or_default(),
            blocks: self.blocks.clone(),
            header_end: 0,
            next_start: first,
        };
        walk(later, Classify::step)
            .filter_map(|line| line.quote_markers(0))
            .collect()
    }
}

/// The stretches of a whole source in `format`.
pub(crate) fn stretches(source: &str, format: crate::Format) -> impl Iterator<Item = Stretch<'_>> {
    walk(
        Stretches::new(source, format, whole(source, format)),
        Stretches::step,
    )
}

/// The stretches of a body in `format` that front matter was cut from, to
/// be read a line at a time with [`Stretches::open`].
pub(crate) fn body_stretches(source: &str, format: crate::Format) -> Stretches<'_> {
    Stretches::new(source, format, body(source, format))
}

/// The stretches of a source; see [`stretches`].
pub(crate) struct Stretches<'a> {
    source: &'a str,
    format: crate::Format,
    lines: Classify<'a>,
    /// The line read past the open stretch, which opens the next one.
    peeked: Option<Classified<'a>>,
    /// Whether a later text line may still join the open stretch.
    joins: bool,
}

impl<'a> Stretches<'a> {
    fn new(source: &'a str, format: crate::Format, lines: Classify<'a>) -> Stretches<'a> {
        Stretches {
            source,
            format,
            lines,
            peeked: None,
            joins: false,
        }
    }

    /// The next line, the one read past the open stretch first.
    fn pull(self) -> (Stretches<'a>, Option<Classified<'a>>) {
        if let Some(line) = self.peeked {
            let next = Stretches {
                peeked: None,
                ..self
            };
            return (next, Some(line));
        }
        let (lines, line) = self.lines.step();
        (Stretches { lines, ..self }, line)
    }

    /// The first line of the next stretch, which later lines may join only
    /// when it is text that starts or continues a paragraph, and the
    /// stretches after that line.
    pub(crate) fn open(self) -> (Stretches<'a>, Option<Classified<'a>>) {
        let (next, first) = self.pull();
        let is_joinable = first.is_some_and(|first| {
            first.role == Role::Text && matches!(first.shape, Shape::Starts | Shape::Continues)
        });
        let next = Stretches {
            joins: is_joinable,
            ..next
        };
        (next, first)
    }

    /// The next line of the open stretch, when it continues its paragraph;
    /// a line that does not is left to open the next stretch.
    fn extend(self) -> (Stretches<'a>, Option<Classified<'a>>) {
        if !self.joins {
            return (self, None);
        }
        let (next, line) = self.pull();
        match line {
            Some(line) if line.role != Role::Text || line.shape != Shape::Continues => {
                // The line is the first of the next stretch.
                let next = Stretches {
                    peeked: Some(line),
                    joins: false,
                    ..next
                };
                (next, None)
            }
            Some(_) | None => (next, line),
        }
    }

    /// The next stretch, and the stretches after it.
    fn step(self) -> (Stretches<'a>, Option<Stretch<'a>>) {
        let (next, first) = self.open();
        let Some(first) = first else {
            return (next, None);
        };
        debug_assert!(
            next.peeked.is_none(),
            "the first line was the one read past"
        );
        let Stretches {
            source,
            format,
            mut lines,
            joins,
            ..
        } = next;
        let blocks = lines.blocks.clone();
        let mut peeked = None;
        let mut is_joining = joins;
        let mut is_quoted = false;
        let mut end = first.start.saturating_add(first.line.len());
        while is_joining {
            let (after, line) = lines.step();
            lines = after;
            match line {
                Some(line) if line.role == Role::Text && line.shape == Shape::Continues => {
                    is_quoted |= line.quote_markers(first.start).is_some();
                    end = line.start.saturating_add(line.line.len());
                }
                // The line, if any, is the first of the next stretch.
                Some(_) | None => {
                    peeked = line;
                    is_joining = false;
                }
            }
        }
        debug_assert!(end > first.start, "a stretch holds its first line");
        debug_assert!(end <= source.len(), "a stretch ends inside its source");
        let stretch = Stretch {
            start: first.start,
            text: source.get(first.start..end).unwrap_or_default(),
            role: first.role,
            format,
            blocks,
            is_quoted,
        };
        let next = Stretches {
            source,
            format,
            lines,
            peeked,
            joins: false,
        };
        (next, Some(stretch))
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
///
/// The block quote markers that start the paragraph's later lines are known
/// with those lines, and read as the whitespace they stand in for.
///
/// Every step takes the boxed spans and hands them back as they are after
/// it, so a step moves a pointer rather than the reader's state.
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
    /// The container markers that start the later lines known and hold a
    /// block quote marker, in order.
    quoted: Vec<std::ops::Range<usize>>,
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
    /// The spans of the paragraph `stretch` holds.
    pub(crate) fn of(stretch: &Stretch<'a>) -> Box<CodeSpans<'a>> {
        Box::new(CodeSpans {
            quoted: stretch.quoted(),
            ..CodeSpans::new(stretch.text, stretch.format)
        })
    }

    /// The spans of the whole paragraph `text` in `format`, none of whose
    /// later lines start with a block quote marker.
    fn new(text: &'a str, format: crate::Format) -> CodeSpans<'a> {
        CodeSpans {
            text,
            is_markdown: format == crate::Format::Markdown,
            end: text.len(),
            rest: None,
            base: 0,
            quoted: Vec::new(),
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
    ) -> Box<CodeSpans<'a>> {
        let format = rest.format;
        Box::new(CodeSpans {
            end: first.line.len(),
            rest: Some(rest),
            base: first.start,
            ..CodeSpans::new(source.get(first.start..).unwrap_or_default(), format)
        })
    }

    /// The stretches of the source after the paragraph's lines found so far.
    pub(crate) fn into_rest(self: Box<Self>) -> Option<Stretches<'a>> {
        self.rest
    }

    /// The line of the paragraph that starts at byte `from`, with its
    /// ending, once the paragraph is known to reach it.
    pub(crate) fn line(self: Box<Self>, from: usize) -> (Box<CodeSpans<'a>>, Option<&'a str>) {
        let (spans, is_known) = self.reach(from);
        let line = spans
            .text
            .get(from..spans.end)
            .filter(|_| is_known)
            .and_then(crate::lines::first)
            .map(|(line, _)| line);
        (spans, line)
    }

    /// Take in the paragraph's later lines until byte `at` is known; whether
    /// it is.
    fn reach(self: Box<Self>, at: usize) -> (Box<CodeSpans<'a>>, bool) {
        let mut spans = self;
        while at >= spans.end {
            let (grown, is_grown) = spans.grow();
            spans = grown;
            if !is_grown {
                return (spans, false);
            }
        }
        (spans, true)
    }

    /// Take the paragraph's next line into it from its stretches, noting the
    /// block quote markers it starts with; whether there was one.
    fn grow(self: Box<Self>) -> (Box<CodeSpans<'a>>, bool) {
        let mut spans = self;
        let Some(rest) = spans.rest.take() else {
            return (spans, false);
        };
        let (rest, line) = rest.extend();
        spans.rest = Some(rest);
        let Some(line) = line else {
            return (spans, false);
        };
        let start = line.start.saturating_sub(spans.base);
        debug_assert!(
            start == spans.end,
            "the paragraph's lines are taken in order"
        );
        spans.quoted.extend(line.quote_markers(spans.base));
        spans.end = start.saturating_add(line.line.len());
        debug_assert!(spans.end <= spans.text.len(), "a line is inside the text");
        (spans, true)
    }

    /// Whether byte `at`, which is known, is in the container markers that
    /// start a later line of the paragraph and hold a block quote marker.
    fn is_marker(&self, at: usize) -> bool {
        let index = self.quoted.partition_point(|prefix| prefix.end <= at);
        self.quoted
            .get(index)
            .is_some_and(|prefix| prefix.contains(&at))
    }

    /// The bytes known to be the paragraph's.
    fn known(&self) -> &'a [u8] {
        self.text.as_bytes().get(..self.end).unwrap_or_default()
    }

    /// The code span, backticks included, that holds byte `at`; `at` never
    /// decreases from one call to the next.
    pub(crate) fn at(
        self: Box<Self>,
        at: usize,
    ) -> (Box<CodeSpans<'a>>, Option<std::ops::Range<usize>>) {
        let mut spans = self;
        loop {
            if let Some(span) = spans.span.clone().filter(|span| span.contains(&at)) {
                return (spans, Some(span));
            }
            if at < spans.position {
                return (spans, None);
            }
            let (next, found) = spans.next_span(at.saturating_add(1));
            spans = next;
            if found.is_none() {
                return (spans, None);
            }
        }
    }

    /// The parts of the code spans inside `range`, in order; `range` never
    /// starts before the end of an earlier call's.
    pub(crate) fn within(
        self: Box<Self>,
        range: std::ops::Range<usize>,
    ) -> (Box<CodeSpans<'a>>, Vec<std::ops::Range<usize>>) {
        let clip = |span: std::ops::Range<usize>| {
            let clipped = span.start.max(range.start)..span.end.min(range.end);
            (!clipped.is_empty()).then_some(clipped)
        };
        let mut found: Vec<std::ops::Range<usize>> =
            self.span.clone().and_then(clip).into_iter().collect();
        let mut spans = self;
        loop {
            let (next, span) = spans.next_span(range.end);
            spans = next;
            let Some(span) = span else {
                return (spans, found);
            };
            found.extend(clip(span));
        }
    }

    /// The next span whose opening run starts before `until`.
    fn next_span(
        self: Box<Self>,
        until: usize,
    ) -> (Box<CodeSpans<'a>>, Option<std::ops::Range<usize>>) {
        debug_assert!(
            self.position <= self.text.len(),
            "the reader is in the text"
        );
        debug_assert!(
            self.active_from <= self.openers.len(),
            "only open brackets are inactive"
        );
        let mut spans = self;
        while spans.position < until {
            let Some(&byte) = spans.known().get(spans.position) else {
                return (spans, None);
            };
            match byte {
                b'\\' => {
                    let is_escape = spans
                        .known()
                        .get(spans.position.saturating_add(1))
                        .is_some_and(u8::is_ascii_punctuation);
                    spans.position = spans.position.saturating_add(if is_escape { 2 } else { 1 });
                }
                b'`' => {
                    let start = spans.position;
                    let end = spans.run_end(start);
                    let (next, close) = spans.closer(start..end);
                    spans = next;
                    match close {
                        Some(close) => {
                            let span = start..close.saturating_add(end.saturating_sub(start));
                            spans.position = span.end;
                            spans.span = Some(span.clone());
                            return (spans, Some(span));
                        }
                        None => spans.position = end,
                    }
                }
                b'!' | b'[' | b']' | b'<' if spans.is_markdown => spans = spans.inline(byte),
                _ => spans.position = spans.position.saturating_add(1),
            }
        }
        (spans, None)
    }

    /// Read the Markdown inline syntax that `byte`, at the reader's place,
    /// may start, moving the place past it: an autolink or raw HTML at `<`,
    /// a link or image opener at `[` or `![`, and at `]` the destination and
    /// title of the inline link or image it closes.
    fn inline(self: Box<Self>, byte: u8) -> Box<CodeSpans<'a>> {
        debug_assert!(
            matches!(byte, b'<' | b'[' | b'!' | b']'),
            "only these bytes start inline syntax a backtick may be in"
        );
        let at = self.position;
        let next = at.saturating_add(1);
        let is_image = byte == b'!' && self.known().get(next) == Some(&b'[');
        let (mut spans, position) = match byte {
            b'<' => {
                let (spans, end) = crate::fence::html::inline_end(self, at);
                (spans, end.unwrap_or(next))
            }
            b'[' | b'!' if byte == b'[' || is_image => {
                let mut spans = self;
                spans.openers.push(is_image);
                (spans, next.saturating_add(usize::from(is_image)))
            }
            b']' => self.close_bracket(next),
            _ => (self, next),
        };
        debug_assert!(position > at, "the reader moves past the byte it read");
        spans.position = position;
        spans
    }

    /// The place after a `]` that ends right before `after`: past the
    /// destination and title of the inline link or image it closes, or
    /// `after` when it closes none.
    fn close_bracket(self: Box<Self>, after: usize) -> (Box<CodeSpans<'a>>, usize) {
        debug_assert!(after > 0, "a `]` ends right before `after`");
        debug_assert!(
            self.known().get(after.saturating_sub(1)) == Some(&b']'),
            "a `]` ends right before `after`"
        );
        let mut spans = self;
        let Some(is_image) = spans.openers.pop() else {
            return (spans, after);
        };
        let remaining = spans.openers.len();
        let is_active = is_image || remaining >= spans.active_from;
        spans.active_from = spans.active_from.min(remaining);
        if !is_active || spans.known().get(after) != Some(&b'(') {
            return (spans, after);
        }
        let (mut spans, end) = spans.link_end(after);
        let Some(end) = end else {
            return (spans, after);
        };
        if !is_image {
            // No link holds another, so no `[` before this one opens one.
            spans.active_from = remaining;
        }
        debug_assert!(end > after, "a link tail ends past its `(`");
        (spans, end)
    }

    /// The byte after the `)` that closes the inline link tail whose `(` is
    /// at `open`: optional whitespace, a destination on one line, and
    /// optionally whitespace and a title, then optional whitespace and `)`;
    /// the whitespace may cross a line break and the block quote markers
    /// after it.
    fn link_end(self: Box<Self>, open: usize) -> (Box<CodeSpans<'a>>, Option<usize>) {
        use crate::fence::html::Lookahead as _;
        let (spans, start) = crate::fence::html::skip_space(self, open.saturating_add(1));
        debug_assert!(start > open, "the destination follows the `(`");
        let (spans, first) = spans.byte(start);
        match first {
            Some(b')') => return (spans, Some(start.saturating_add(1))),
            Some(_) => {}
            None => return (spans, None),
        }
        // A destination holds no line ending, so it lies inside the line
        // `start` is on, which reading `start` made known.
        let Some(rest) = spans
            .text
            .get(start..spans.end)
            .and_then(crate::fence::destination)
        else {
            return (spans, None);
        };
        let after = spans.end.saturating_sub(rest.len());
        debug_assert!(after > start, "a destination is at least one byte");
        let (spans, spaced) = crate::fence::html::skip_space(spans, after);
        let (spans, next) = spans.byte(spaced);
        if next == Some(b')') {
            return (spans, Some(spaced.saturating_add(1)));
        }
        if next.is_none() || spaced == after {
            // A title is set off from the destination by whitespace.
            return (spans, None);
        }
        let (spans, title) = spans.title_end(spaced);
        let Some(title) = title else {
            return (spans, None);
        };
        let (spans, close) = crate::fence::html::skip_space(spans, title);
        let (spans, last) = spans.byte(close);
        (
            spans,
            (last == Some(b')')).then_some(close.saturating_add(1)),
        )
    }

    /// The byte after the link title whose opening `"`, `'` or `(` is at
    /// `open`: up to the first closing character no backslash escapes, with
    /// no unescaped `(` inside parentheses.
    fn title_end(self: Box<Self>, open: usize) -> (Box<CodeSpans<'a>>, Option<usize>) {
        use crate::fence::html::Lookahead as _;
        let (mut spans, quote) = self.byte(open);
        let Some((quote, needle)) =
            quote.and_then(|quote| Some((quote, crate::fence::html::Needle::closing(quote)?)))
        else {
            return (spans, None);
        };
        let mut at = open.saturating_add(1);
        debug_assert!(at > open, "the title follows its opener");
        loop {
            let (next, close) = spans.find(at, needle);
            spans = next;
            let Some(close) = close else {
                return (spans, None);
            };
            debug_assert!(close >= at, "a closer is found ahead");
            while at < close {
                let (next, byte) = spans.byte(at);
                spans = next;
                match byte {
                    Some(b'\\') => {
                        let (next, escaped) = spans.byte(at.saturating_add(1));
                        spans = next;
                        let is_escape = escaped.is_some_and(|next| next.is_ascii_punctuation());
                        at = at.saturating_add(if is_escape { 2 } else { 1 });
                    }
                    Some(b'(') if quote == b'(' => return (spans, None),
                    Some(_) => at = at.saturating_add(1),
                    None => return (spans, None),
                }
            }
            if at == close {
                return (spans, Some(close.saturating_add(1)));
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
    fn closer(self: Box<Self>, run: std::ops::Range<usize>) -> (Box<CodeSpans<'a>>, Option<usize>) {
        debug_assert!(!run.is_empty(), "an opening run holds a backtick");
        let run_bytes = run.len();
        let after = run.end;
        debug_assert!(after <= self.end, "a run ends inside the lines known");
        let mut spans = self;
        spans.frontier = spans.frontier.max(after);
        if let Some(starts) = spans.ahead.get_mut(&run_bytes) {
            while starts.front().is_some_and(|start| *start < after) {
                starts.pop_front();
            }
            if let Some(start) = starts.front().copied() {
                return (spans, Some(start));
            }
        }
        loop {
            let unread = spans.known().get(spans.frontier..).unwrap_or_default();
            let found = unread.iter().position(|byte| *byte == b'`');
            #[cfg(test)]
            {
                spans.looked = spans.looked.saturating_add(
                    found.map_or(unread.len(), |ahead_bytes| ahead_bytes.saturating_add(1)),
                );
            }
            let Some(ahead_bytes) = found else {
                spans.frontier = spans.end;
                let (grown, is_grown) = spans.grow();
                spans = grown;
                if is_grown {
                    continue;
                }
                return (spans, None);
            };
            let start = spans.frontier.saturating_add(ahead_bytes);
            let end = spans.run_end(start);
            spans.frontier = end;
            let found = end.saturating_sub(start);
            if found == run_bytes {
                return (spans, Some(start));
            }
            spans.ahead.entry(found).or_default().push_back(start);
        }
    }
}

impl crate::fence::html::Lookahead for Box<CodeSpans<'_>> {
    /// The byte at `at` of the paragraph, taking in its later lines as far
    /// as `at`; a block quote marker before the content of a later line
    /// reads as a space.
    fn byte(self, at: usize) -> (Self, Option<u8>) {
        let (spans, is_known) = self.reach(at);
        let byte = spans.known().get(at).copied().filter(|_| is_known);
        let byte = byte.map(|byte| {
            if byte == b'>' && spans.is_marker(at) {
                b' '
            } else {
                byte
            }
        });
        (spans, byte)
    }

    /// The first `needle` at or after `from` in the paragraph, taking in its
    /// later lines until one holds it; a block quote marker before the
    /// content of a later line is none. A search that finds none is
    /// remembered, so a later one from past where it began reads nothing.
    fn find(self, from: usize, needle: crate::fence::html::Needle) -> (Self, Option<usize>) {
        let index = needle.index();
        debug_assert!(
            index < crate::fence::html::Needle::COUNT,
            "every needle has a place"
        );
        if self.absent.get(index).is_some_and(|absent| from >= *absent) {
            return (self, None);
        }
        let wanted = needle.bytes();
        debug_assert!(!wanted.is_empty(), "a needle holds bytes to find");
        let mut spans = self;
        let mut start = from;
        loop {
            let found = spans.known().get(start..).and_then(|unread| {
                unread
                    .windows(wanted.len())
                    .position(|window| window == wanted)
            });
            if let Some(ahead_bytes) = found {
                let at = start.saturating_add(ahead_bytes);
                // Only a lone `>` may be a block quote marker.
                if wanted != b">" || !spans.is_marker(at) {
                    return (spans, Some(at));
                }
                start = at.saturating_add(1);
                continue;
            }
            // A needle may straddle the end of the lines known.
            let resume = spans
                .end
                .saturating_sub(wanted.len().saturating_sub(1))
                .max(from);
            let (grown, is_grown) = spans.grow();
            spans = grown;
            if !is_grown {
                if let Some(absent) = spans.absent.get_mut(index) {
                    *absent = (*absent).min(from);
                }
                return (spans, None);
            }
            start = resume.max(start);
        }
    }
}

#[cfg(test)]
mod tests {
    /// The code spans of `text`, read as its first stretch.
    fn code_spans(text: &str) -> Box<super::CodeSpans<'_>> {
        let stretch = super::stretches(text, crate::Format::Markdown)
            .next()
            .expect("a stretch");
        super::CodeSpans::of(&stretch)
    }

    /// Every code span of `text`.
    fn spans(text: &str) -> Vec<std::ops::Range<usize>> {
        code_spans(text).within(0..text.len()).1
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
        let (code, first) = code_spans(text).at(0);
        assert_eq!(first, None);
        let (code, second) = code.at(8);
        assert_eq!(second, Some(2..17));
        assert_eq!(code.within(14..20).1, vec![14..17]);
    }

    #[test]
    fn quote_markers_of_later_lines_are_whitespace_to_inline_syntax() {
        // CommonMark reads a link to "/a`b" and then one code span.
        let text = "> [x](\n> /a`b)\n> `[[Old]] ![ink](OLD)`\n";
        let opener = text.rfind("> `").expect("an opener") + 2;
        assert_eq!(spans(text), vec![opener..text.len() - 1]);
        // A tag across a quoted line break ends at its own `>`, not the
        // marker, so the backtick in its attribute opens nothing.
        let tag = "> <a\n> href=\"`\">\n> `[[Old]]`\n";
        let opener = tag.rfind("> `").expect("an opener") + 2;
        assert_eq!(spans(tag), vec![opener..tag.len() - 1]);
        // A `>` in a line's own content, with no container before it, is
        // the tag's.
        assert_eq!(spans("a <b\n    > `c`\n"), vec![11..14]);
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
        let (code, span) = code_spans(&text).at(6);
        assert_eq!(span, Some(5..11));
        assert!(code.ahead.is_empty(), "no run past the closer was recorded");
        assert_eq!(code.frontier, 11);
    }

    #[test]
    fn unmatched_openers_read_the_tail_after_them_once() {
        let runs: String = (1..=200).map(|length| "`".repeat(length) + " ").collect();
        let text = format!("{runs}{}", "x".repeat(200_000));
        let (code, found) = code_spans(&text).within(0..text.len());
        assert_eq!(found, Vec::new());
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
        let (lines, first) = super::body_stretches(&source, crate::Format::Markdown).open();
        let code = super::CodeSpans::growing(&source, first.expect("a first line"), lines);
        let (code, line) = code.line(0);
        assert_eq!(line, Some("#a `b\n"));
        assert_eq!(code.end, 6, "no later line of the paragraph was read");
        // The single backtick pairs with the one on the next line, which the
        // lookahead takes in, and no further.
        let (code, span) = code.at(3);
        assert_eq!(span, Some(3..12));
        assert_eq!(code.end, 18);
        assert_eq!(code.line(6).1, Some("more ` text\n"));
    }
}
