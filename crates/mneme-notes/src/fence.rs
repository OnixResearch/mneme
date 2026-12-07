//! Markdown fenced code blocks, delimited as CommonMark §4.5 delimits them.
//!
//! A fence opens with a run of at least three backticks or three tildes,
//! indented at most three columns past the content of the container it is in.
//! The info string after a backtick run holds no backtick, so a line such as
//! ```` ``` `x` ``` ```` is inline code, not a fence. The block closes at a
//! line whose run is of the same character, at least as long as the opening
//! run, indented at most three columns past the container and followed only by
//! ASCII spaces and tabs; a block that never closes runs to the end of its
//! container.
//!
//! Containers are found before fences are matched. Block quote markers (`>`)
//! and list item markers open containers in the order they are written, so a
//! quote inside a list item and a list item inside a quote are both tracked,
//! and every later line must continue each open container in that order: a
//! quote with its `>`, a list item with indentation to its content column or a
//! blank line. A line that does not continue a container ends it, and the
//! fenced code inside it, and is then read afresh in the parent; only a line
//! continuing an open paragraph may leave its containers open lazily.
//! A line that continues every open container while a paragraph is open in
//! the innermost one continues that paragraph unless it starts a block that
//! may interrupt one: a list item interrupts a paragraph only when it has
//! content and is a bullet or an ordered item numbered 1, so `2. text` after
//! a paragraph line is more of that paragraph and opens no container.
//! A list item whose marker line holds nothing else may begin with at most
//! one blank line: a blank line right after that marker ends the item, so
//! what follows is read in the item's parent.
//! A line that does not continue every open container is read where it
//! stands before it may continue a paragraph lazily, so there any list item,
//! empty or numbered past 1, starts a block: `- a` then `+` holds two lists.
//! A link reference definition (`[label]: destination "title"`) is no
//! paragraph, so the line after it neither continues one nor is kept from
//! interrupting one. It cannot interrupt a paragraph itself. Its label may
//! run over lines, its destination may sit on the line after the `:` and
//! its title on the line after the destination, and a title may run over
//! lines, as long as no blank line or block that interrupts a paragraph
//! comes between, and those lines may be lazy; a setext heading underline in
//! the definition's own containers makes the lines above it a heading, so
//! the line after the underline is read afresh. Until the definition is
//! whole its lines read as a paragraph, which they are when it never is; a
//! title that fails after a whole destination leaves the definition there,
//! and its lines are a paragraph of their own.
//! An HTML block, as [`html`] starts and ends one, is no paragraph and
//! holds no fenced code: a fence delimiter inside one opens nothing.
//! Indentation is ASCII spaces and tabs counted in columns, with a tab
//! advancing to the next multiple of four; a tab only partly inside removed
//! indentation leaves the rest of its columns as spaces, and any other
//! whitespace is content. Each line is read without exactly its line ending
//! (`\n`, `\r\n` or `\r`), and the work spent on a line is linear in its
//! length. Every rule in this crate and the desktop that asks whether a
//! Markdown line is fenced code asks [`Scanner`]. Containers nest to any
//! depth: every open container is tracked, so a fence nine quotes deep is
//! never mistaken for one eight deep.

/// Columns one tab advances to the next multiple of.
const TAB_STOP: usize = 4;
/// The most columns a fence, quote marker or list marker may be indented
/// past its container's content.
const MAX_INDENT: usize = 3;
/// The most digits an ordered list marker holds.
const MARKER_DIGITS: usize = 9;
/// The most characters between the brackets of a link label.
const LABEL_LENGTH: u16 = 999;
/// The most unescaped parentheses a link destination nests.
const PAREN_DEPTH: usize = 32;
/// The fewest backticks or tildes that open fenced code.
const MIN_RUN_BYTES: usize = 3;

pub(crate) mod html;

/// What one Markdown line is to fenced code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line<'a> {
    /// Outside fenced code.
    Text,
    /// The opening fence of a block, with its info string as written after
    /// the run.
    Open { info: &'a str },
    /// A line of code: `padding` spaces stand for the columns of a tab only
    /// partly inside the removed container and fence indentation, and `text`
    /// is the rest of the line as written, without its line ending.
    Code { padding: u8, text: &'a str },
    /// The closing fence.
    Close,
}

impl Line<'_> {
    /// Whether the line is fenced code or one of its fences.
    pub fn is_code(self) -> bool {
        !matches!(self, Line::Text)
    }
}

/// The containers and fenced code block the next Markdown line starts in.
///
/// Feed every line of a source in order to [`Scanner::line`]. Front matter is
/// the caller's to skip; see [`crate::frontmatter`].
///
/// Cloning a scanner shares its open containers until one of the copies
/// opens or closes one, so keeping the state of every line costs no more
/// than the containers each line changes. A scanner with no container open
/// holds none, so a default scanner allocates nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Scanner {
    /// The open containers, outermost first, or `None` when none is open,
    /// which every state with none open holds and which allocates nothing.
    containers: Option<std::sync::Arc<Containers>>,
    /// The fenced code block open in the innermost container.
    fence: Option<CodeBlock>,
    /// The HTML block open in the innermost container, and what ends it.
    html: Option<html::Block>,
    /// Whether the previous line left a paragraph open, which a line that
    /// ends no container by starting a block may continue lazily.
    is_paragraph: bool,
    /// Whether the innermost container is a list item whose marker line, the
    /// previous line, held nothing else, so a blank line ends it.
    is_item_empty: bool,
    /// The link reference definition the lines so far began and the next
    /// line may go on with.
    definition: Option<Definition>,
}

/// Every open container, outermost first, and where the block quotes among
/// them are.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Containers {
    open: Vec<Container>,
    /// The places in `open` of its block quotes, in increasing order.
    quotes: Vec<usize>,
}

impl Containers {
    /// The containers outside place `depth`.
    fn prefix(&self, depth: usize) -> Containers {
        let quotes = self.quotes.partition_point(|quote| *quote < depth);
        Containers {
            open: self.open.get(..depth).unwrap_or_default().to_vec(),
            quotes: self.quotes.get(..quotes).unwrap_or_default().to_vec(),
        }
    }

    /// The place of the first block quote at or after place `from`, or the
    /// depth when none is.
    fn quote_from(&self, from: usize) -> usize {
        let first = self.quotes.partition_point(|quote| *quote < from);
        self.quotes.get(first).copied().unwrap_or(self.open.len())
    }
}

/// The containers with none open, which a scanner holds as `None`.
static NO_CONTAINERS: Containers = Containers {
    open: Vec::new(),
    quotes: Vec::new(),
};

/// The open containers a line continues: how many of them it does, and how
/// many are open.
#[derive(Clone, Copy)]
struct Matched {
    /// The number of open containers the line continues.
    continues: usize,
    /// The number of open containers.
    open: usize,
}

impl Matched {
    /// Whether the line continues every open container.
    fn is_own(self) -> bool {
        self.continues == self.open
    }

    /// Whether the line ends some open containers.
    fn is_short(self) -> bool {
        self.continues < self.open
    }
}

/// The containers the line continues after the blank line that ends the
/// empty list item its marker line opened, and the cursor after the check.
fn end_empty_item<'a>(
    is_item_empty: bool,
    cursor: Cursor<'a>,
    matched: Matched,
) -> (Cursor<'a>, Matched) {
    debug_assert!(
        matched.continues <= matched.open,
        "the line continues open containers"
    );
    debug_assert!(
        cursor.byte <= cursor.text.len(),
        "the cursor is in its line"
    );
    if !is_item_empty || !matched.is_own() {
        return (cursor, matched);
    }
    let blanks = cursor.blanks();
    let cursor = cursor.with_blanks(blanks);
    if cursor.is_blank(blanks) {
        // A list item begins with at most one blank line.
        let continues = matched.open.saturating_sub(1);
        (
            cursor,
            Matched {
                continues,
                ..matched
            },
        )
    } else {
        (cursor, matched)
    }
}

/// One open container.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Container {
    /// A block quote.
    Quote,
    /// A list item whose content starts this many columns past the content of
    /// the container around it.
    Item(usize),
}

/// An open fenced code block: its fence character, the length of its opening
/// run and the columns that run is indented past its container's content.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct CodeBlock {
    character: u8,
    run_bytes: usize,
    indent: usize,
}

impl Scanner {
    /// The open containers, outermost first.
    fn containers(&self) -> &Containers {
        self.containers.as_deref().unwrap_or(&NO_CONTAINERS)
    }

    /// Whether the next line starts inside fenced code.
    pub fn is_in_fence(&self) -> bool {
        self.fence.is_some()
    }

    /// What `line` is, and the state after it.
    #[inline]
    pub fn line<'a>(self, line: &'a str) -> (Scanner, Line<'a>) {
        let (scanner, kind, _, _, _) = self.classify(line);
        (scanner, kind)
    }

    /// What `line` is, whether it continues the paragraph open before it, in
    /// its own containers or lazily, the byte past the markers and
    /// indentation of the containers it continues, and the state after it.
    pub(crate) fn line_in_paragraph<'a>(self, line: &'a str) -> (Scanner, Line<'a>, bool, usize) {
        let (scanner, kind, continues, prefix, _) = self.classify(line);
        (scanner, kind, continues, prefix)
    }

    /// Whether the last line read left a paragraph open.
    pub(crate) fn is_in_paragraph(&self) -> bool {
        self.is_paragraph
    }

    /// What `line` is, whether it continues an open paragraph, the byte past
    /// the containers it continues, and the bytes the scanner examined to
    /// decide.
    fn classify<'a>(mut self, line: &'a str) -> (Scanner, Line<'a>, bool, usize, usize) {
        debug_assert!(
            self.fence.is_none() || self.html.is_none(),
            "a line starts in at most one block"
        );
        debug_assert!(
            self.definition.is_none() || self.fence.is_none(),
            "no definition goes on inside fenced code"
        );
        let cursor = Cursor::new(crate::lines::without_ending(line));
        let (cursor, matched) = self.matched(cursor);
        let prefix = cursor.byte;
        let is_item_empty = std::mem::take(&mut self.is_item_empty);
        let (mut cursor, matched) = end_empty_item(is_item_empty, cursor, matched);
        let definition = self.definition.take();
        if let Some(definition) = definition
            && let Some((read, is_continued, work)) =
                self.define(definition, cursor, matched.is_own())
        {
            (self.is_paragraph, self.definition) = read.state();
            return (self, Line::Text, is_continued, prefix, work);
        }
        let is_continuing = self.is_paragraph && matched.is_own();
        if matched.is_own()
            && let Some(fence) = self.fence
        {
            let (is_closed, work) = fence.closes(cursor);
            cursor = cursor.with_work(work);
            if is_closed {
                self.fence = None;
                self.is_paragraph = false;
                return (self, Line::Close, false, prefix, cursor.work);
            }
            let (cursor, kind) = fence.code(cursor);
            return (self, kind, false, prefix, cursor.work);
        }
        if matched.is_own() && self.html.is_some() {
            let (scanner, cursor) = self.html_line(cursor);
            self = scanner;
            return (self, Line::Text, false, prefix, cursor.work);
        }
        if matched.is_short() && self.fence.is_none() && self.is_paragraph {
            let blanks = cursor.blanks();
            cursor = cursor.with_blanks(blanks);
            if !cursor.is_blank(blanks) && !cursor.starts_block(false) {
                // A lazy continuation line keeps every container open.
                return (self, Line::Text, true, prefix, cursor.work);
            }
        }
        self.fence = None;
        self.html = None;
        let containers = close_from(self.containers.take(), matched.continues);
        let (containers, cursor, kind, opened, is_continuing) =
            open_line(containers, cursor, is_continuing);
        self.containers = containers;
        self.is_paragraph = opened.is_paragraph;
        self.is_item_empty = opened.is_item_empty;
        self.fence = opened.fence;
        self.html = opened.html;
        self.definition = opened.definition;
        let is_continuation = is_continuing && self.is_paragraph;
        (self, kind, is_continuation, prefix, cursor.work)
    }

    /// The line at `cursor` inside the open HTML block, which it ends when
    /// it holds that block's end; the state after it.
    fn html_line<'a>(mut self, cursor: Cursor<'a>) -> (Scanner, Cursor<'a>) {
        self.is_paragraph = false;
        let (cursor, is_ended) = self.ends_html(cursor);
        if is_ended {
            self.html = None;
        }
        (self, cursor)
    }

    /// Whether the line at `cursor`, inside the open HTML block's
    /// container, ends that block; the cursor after reading it.
    fn ends_html<'a>(&self, cursor: Cursor<'a>) -> (Cursor<'a>, bool) {
        debug_assert!(
            cursor.byte <= cursor.text.len(),
            "the cursor is in its line"
        );
        match self.html {
            Some(html::Block::Until(end)) => {
                let (is_in, work) = end.is_in(cursor.rest());
                (cursor.with_work(work), is_in)
            }
            Some(html::Block::Blank) => {
                let blanks = cursor.blanks();
                let cursor = cursor.with_blanks(blanks);
                (cursor, cursor.is_blank(blanks))
            }
            None => (cursor, true),
        }
    }

    /// Read the line at `cursor` as the next line of `definition`, when it
    /// continues the paragraph the definition is read in, inside every open
    /// container when `is_own` or else lazily: what the line does to the
    /// definition, whether it continues the text of the line before, and the
    /// bytes examined. `None` when the line is blank, starts a block that
    /// ends that paragraph, is a setext heading underline in the paragraph's
    /// own containers, which makes the lines above a heading, or is no part
    /// of the whole definition above it; the line is then read afresh.
    fn define(
        &self,
        definition: Definition,
        cursor: Cursor<'_>,
        is_own: bool,
    ) -> Option<(Read, bool, usize)> {
        debug_assert!(
            cursor.byte <= cursor.text.len(),
            "the cursor is in its line"
        );
        if self.fence.is_some() {
            return None;
        }
        let blanks = cursor.blanks();
        let mut rest = cursor.with_blanks(blanks);
        if rest.is_blank(blanks) || rest.starts_block(is_own) {
            return None;
        }
        let indentation = rest.indentation(blanks);
        rest = rest.skip_blanks(blanks);
        let text = rest.rest();
        debug_assert!(
            text.len() <= cursor.text.len(),
            "the rest of the line is in it"
        );
        if is_own && indentation <= MAX_INDENT {
            let (is_underline, work) = is_underline(text);
            rest = rest.with_work(work);
            if is_underline {
                return None;
            }
        }
        let read = definition.next_line(text)?;
        // A title after a whole definition starts text of its own.
        let is_joined = definition != Definition::Title;
        Some((read, is_joined, rest.work.saturating_add(text.len())))
    }

    /// How many of the open containers the line at `cursor` continues, and
    /// how many are open, consuming their markers and indentation. Once only
    /// blanks are left, every list item continues and no quote does, so the
    /// first quote from there on is found without visiting the items before
    /// it. The cursor is the one after them.
    fn matched<'a>(&self, cursor: Cursor<'a>) -> (Cursor<'a>, Matched) {
        let containers = self.containers();
        let open = containers.open.len();
        debug_assert!(
            containers.quotes.len() <= open,
            "every quote is an open container"
        );
        debug_assert!(
            cursor.byte <= cursor.text.len(),
            "the cursor is in its line"
        );
        let mut cursor = cursor;
        let mut measured = None;
        for (index, container) in containers.open.iter().enumerate() {
            let run = match measured {
                Some(run) => run,
                None => {
                    let run = cursor.blanks();
                    cursor = cursor.with_blanks(run);
                    run
                }
            };
            if cursor.is_blank(run) {
                let continues = containers.quote_from(index);
                return (cursor, Matched { continues, open });
            }
            if let Container::Item(width) = *container {
                if cursor.indentation(run) < width {
                    let matched = Matched {
                        continues: index,
                        open,
                    };
                    return (cursor, matched);
                }
                cursor = cursor.skip_columns(width);
                // The cursor stays in the run the blanks end, which the next
                // container asks about again.
                measured = Some(Blanks { work: 0, ..run });
            } else {
                let (next, is_quote) = cursor.quote_marker(run);
                cursor = next;
                if !is_quote {
                    let matched = Matched {
                        continues: index,
                        open,
                    };
                    return (cursor, matched);
                }
                measured = None;
            }
        }
        let matched = Matched {
            continues: open,
            open,
        };
        (cursor, matched)
    }
}

/// The list item marker a line's cursor starts with.
#[derive(Clone, Copy)]
enum Marker {
    /// No list item marker starts there.
    None,
    /// The marker may not interrupt the open paragraph.
    Refused,
    /// The marker opens an item whose content starts `width` columns past
    /// the container around it; the item is empty when `is_empty`.
    Opens { width: usize, is_empty: bool },
}

/// What a line read afresh opens past the containers it keeps.
#[derive(Clone, Copy)]
struct Opened {
    /// Whether a paragraph is open after the line.
    is_paragraph: bool,
    /// Whether the line is an empty list item's marker.
    is_item_empty: bool,
    /// The fenced code block the line opens.
    fence: Option<CodeBlock>,
    /// The HTML block the line opens, which ends on its first line when it
    /// is `None`.
    html: Option<html::Block>,
    /// The link reference definition the line starts.
    definition: Option<Definition>,
}

impl Opened {
    /// A line that opens no block: a paragraph is open when `is_paragraph`.
    fn text(is_paragraph: bool) -> Opened {
        Opened {
            is_paragraph,
            is_item_empty: false,
            fence: None,
            html: None,
            definition: None,
        }
    }

    /// An empty list item's marker line.
    fn empty_item() -> Opened {
        Opened {
            is_item_empty: true,
            ..Opened::text(false)
        }
    }
}

/// Read the line at `cursor` afresh, in `containers`, the containers it
/// continues: the containers it keeps, the cursor after its markers, the
/// line, what it opens, and whether it is still read where an open paragraph
/// may continue, a container it opens clearing that.
fn open_line<'a>(
    containers: Option<std::sync::Arc<Containers>>,
    start: Cursor<'a>,
    is_continuing: bool,
) -> (
    Option<std::sync::Arc<Containers>>,
    Cursor<'a>,
    Line<'a>,
    Opened,
    bool,
) {
    let mut containers = containers;
    let mut cursor = start;
    let mut is_continuing = is_continuing;
    let mut suffix = Suffix::UNKNOWN;
    let (cursor, kind, opened) = loop {
        debug_assert!(
            cursor.column >= cursor.byte_column,
            "a partly consumed tab is behind the column reached"
        );
        debug_assert!(
            cursor.byte <= cursor.text.len(),
            "the cursor is in its line"
        );
        let blanks = cursor.blanks();
        cursor = cursor.with_blanks(blanks);
        if cursor.is_blank(blanks) {
            break (cursor, Line::Text, Opened::text(false));
        }
        let base = cursor.column;
        let indentation = cursor.indentation(blanks);
        if indentation > MAX_INDENT {
            // The continuation of an open paragraph, or indented code.
            break (cursor, Line::Text, Opened::text(is_continuing));
        }
        let (next, is_quote) = cursor.quote_marker(blanks);
        cursor = next;
        if is_quote {
            containers = pushed(containers, Container::Quote);
            is_continuing = false;
            continue;
        }
        cursor = cursor.skip_blanks(blanks);
        let (next, next_suffix, is_break) = ends_paragraph(cursor, suffix, is_continuing);
        cursor = next;
        suffix = next_suffix;
        if is_break {
            break (cursor, Line::Text, Opened::text(false));
        }
        let (marker, next) = open_marker(cursor, base, is_continuing);
        cursor = next;
        if let Marker::Refused = marker {
            break (cursor, Line::Text, Opened::text(is_continuing));
        }
        if let Marker::Opens { width, is_empty } = marker {
            containers = pushed(containers, Container::Item(width));
            is_continuing = false;
            if is_empty {
                break (cursor, Line::Text, Opened::empty_item());
            }
            continue;
        }
        break open_tail(cursor, indentation, is_continuing);
    };
    (containers, cursor, kind, opened, is_continuing)
}

/// Open the HTML block, fence or link reference definition the rest of the
/// line starts, or read it as paragraph text, `indentation` being that of
/// the line and `is_continuing` whether a paragraph may be continued.
fn open_tail<'a>(
    mut cursor: Cursor<'a>,
    indentation: usize,
    is_continuing: bool,
) -> (Cursor<'a>, Line<'a>, Opened) {
    debug_assert!(
        indentation <= MAX_INDENT,
        "no block starts past the indentation limit"
    );
    debug_assert!(
        cursor.byte <= cursor.text.len(),
        "the cursor is in its line"
    );
    let (block, work) = html::Block::start(cursor.rest(), is_continuing);
    cursor = cursor.with_work(work);
    if let Some(block) = block {
        let is_whole = if let html::Block::Until(end) = block {
            let (is_in, work) = end.is_in(cursor.rest());
            cursor = cursor.with_work(work);
            is_in
        } else {
            false
        };
        let html = (!is_whole).then_some(block);
        return (
            cursor,
            Line::Text,
            Opened {
                html,
                ..Opened::text(false)
            },
        );
    }
    let (fence, work) = opening(cursor.rest());
    cursor = cursor.with_work(work);
    if let Some((character, run_bytes)) = fence {
        cursor = cursor.consume(run_bytes);
        let block = CodeBlock {
            character,
            run_bytes,
            indent: indentation,
        };
        return (
            cursor,
            Line::Open {
                info: cursor.rest(),
            },
            Opened {
                fence: Some(block),
                ..Opened::text(false)
            },
        );
    }
    if !is_continuing && let Some(read) = Definition::begin(cursor.rest()) {
        // A definition is no paragraph, and never interrupts one.
        cursor = cursor.with_work(cursor.rest().len());
        let (is_paragraph, definition) = read.state();
        let opened = Opened {
            definition,
            ..Opened::text(is_paragraph)
        };
        return (cursor, Line::Text, opened);
    }
    debug_assert!(
        cursor.byte <= cursor.text.len(),
        "the cursor is in its line"
    );
    let is_paragraph = !is_heading(cursor.rest());
    (cursor, Line::Text, Opened::text(is_paragraph))
}

/// Whether the line at `cursor`, which is not blank, ends the paragraph it
/// may continue: it starts a thematic break, or a setext heading underline
/// while `is_continuing`, which makes the lines above it a heading; the
/// cursor after reading it and the line's break suffix.
fn ends_paragraph<'a>(
    cursor: Cursor<'a>,
    suffix: Suffix,
    is_continuing: bool,
) -> (Cursor<'a>, Suffix, bool) {
    debug_assert!(
        cursor.column >= cursor.byte_column,
        "a partly consumed tab is behind the column reached"
    );
    debug_assert!(
        cursor.byte <= cursor.text.len(),
        "the cursor is in its line"
    );
    let (is_rule, suffix, examined) = suffix.at(cursor.text, cursor.byte);
    let cursor = cursor.with_work(examined);
    if is_rule || !is_continuing {
        return (cursor, suffix, is_rule);
    }
    let (is_underline, work) = is_underline(cursor.rest());
    (cursor.with_work(work), suffix, is_underline)
}

/// The list item marker the line at `cursor` starts with, `base` being the
/// column before the marker's indentation, and the cursor after what it read:
/// past the marker and the blanks before its content when an item opens.
/// While `is_continuing`, a marker that may not interrupt the open paragraph
/// opens no item.
fn open_marker<'a>(cursor: Cursor<'a>, base: usize, is_continuing: bool) -> (Marker, Cursor<'a>) {
    let (marker, work) = list_marker(cursor.rest());
    let cursor = cursor.with_work(work);
    let Some(marker_bytes) = marker else {
        return (Marker::None, cursor);
    };
    debug_assert!(base <= cursor.column, "the marker is past its indentation");
    let cursor = if is_continuing {
        let (interrupts, work) = interrupts_paragraph(cursor.rest(), marker_bytes);
        let cursor = cursor.with_work(work);
        if !interrupts {
            return (Marker::Refused, cursor);
        }
        cursor
    } else {
        cursor
    };
    let cursor = cursor.consume(marker_bytes);
    let after_marker = cursor.column;
    let blanks = cursor.blanks();
    let cursor = cursor.with_blanks(blanks);
    let is_empty = cursor.is_blank(blanks);
    let indentation = cursor.indentation(blanks);
    // An empty item, or one whose content is indented code, has its content
    // one column past the marker.
    let gap = Some(indentation)
        .filter(|spaces| !is_empty && *spaces <= MAX_INDENT.saturating_add(1))
        .unwrap_or(1);
    let width = after_marker.saturating_add(gap).saturating_sub(base);
    debug_assert!(width > marker_bytes, "an item's content is past its marker");
    if is_empty {
        return (Marker::Opens { width, is_empty }, cursor);
    }
    (Marker::Opens { width, is_empty }, cursor.skip_columns(gap))
}

/// The containers with `container` opened inside the innermost one.
fn pushed(
    containers: Option<std::sync::Arc<Containers>>,
    container: Container,
) -> Option<std::sync::Arc<Containers>> {
    let mut containers = containers;
    let entries = std::sync::Arc::make_mut(containers.get_or_insert_with(Default::default));
    let index = entries.open.len();
    if container == Container::Quote {
        entries.quotes.push(index);
    }
    entries.open.push(container);
    containers
}

/// The containers outside place `depth`. Containers shared with another copy
/// of the state are not cloned to be dropped: only those kept are copied.
/// Closing the last one holds none, as `None`.
fn close_from(
    containers: Option<std::sync::Arc<Containers>>,
    depth: usize,
) -> Option<std::sync::Arc<Containers>> {
    let mut containers = containers;
    let open = containers.as_deref().unwrap_or(&NO_CONTAINERS).open.len();
    debug_assert!(depth <= open, "the line continues open containers");
    if depth >= open {
        return containers;
    }
    debug_assert!(open > 0, "a container is open past the place it ends");
    if depth == 0 {
        return None;
    }
    let is_shared = containers
        .as_mut()
        .is_some_and(|entries| std::sync::Arc::get_mut(entries).is_none());
    if is_shared {
        return containers.map(|entries| std::sync::Arc::new(entries.prefix(depth)));
    }
    if let Some(entries) = containers.as_mut().and_then(std::sync::Arc::get_mut) {
        entries.open.truncate(depth);
        let quotes = entries.quotes.partition_point(|quote| *quote < depth);
        entries.quotes.truncate(quotes);
    }
    containers
}

impl CodeBlock {
    /// Whether the line at `cursor` closes this fence: a run of its character
    /// at least as long as the opening run, indented at most three columns,
    /// then nothing but ASCII spaces and tabs; and the bytes examined to
    /// decide. The cursor is a copy, so a line that does not close keeps its
    /// indentation for its code.
    fn closes(self, cursor: Cursor<'_>) -> (bool, usize) {
        let blanks = cursor.blanks();
        let mut examined = blanks.work;
        if cursor.indentation(blanks) > MAX_INDENT {
            return (false, examined);
        }
        let cursor = cursor.skip_blanks(blanks);
        let rest = cursor.rest();
        let (run_bytes, work) = run(rest, self.character);
        examined = examined.saturating_add(work);
        let suffix = rest.get(run_bytes..).unwrap_or_default();
        examined = examined.saturating_add(suffix.len());
        let is_closing =
            run_bytes >= self.run_bytes && suffix.bytes().all(|byte| matches!(byte, b' ' | b'\t'));
        (is_closing, examined)
    }

    /// The code of the line at `cursor`, after at most the opening run's
    /// indentation.
    fn code<'a>(self, cursor: Cursor<'a>) -> (Cursor<'a>, Line<'a>) {
        let cursor = cursor.skip_columns(self.indent);
        (cursor, cursor.code())
    }
}

/// A position in one line: the bytes consumed, the column reached, which is
/// past the column of the next byte only inside a tab partly consumed, and
/// the bytes examined so far.
#[derive(Clone, Copy)]
struct Cursor<'a> {
    text: &'a str,
    /// The next byte not consumed.
    byte: usize,
    /// The column `byte` starts at.
    byte_column: usize,
    /// The column consumed up to.
    column: usize,
    /// The run of spaces and tabs last measured: the byte and column after
    /// it. Columns count from the start of the line, so the end is the same
    /// from any byte of the run, and one run is walked once however many
    /// containers ask about it.
    blank: Option<(usize, usize)>,
    /// Bytes examined so far.
    work: usize,
}

/// The spaces and tabs at a cursor's next byte: the byte and column after
/// them, and the bytes examined to find them.
#[derive(Clone, Copy)]
struct Blanks {
    byte: usize,
    column: usize,
    work: usize,
}

impl<'a> Cursor<'a> {
    fn new(text: &'a str) -> Cursor<'a> {
        Cursor {
            text,
            byte: 0,
            byte_column: 0,
            column: 0,
            blank: None,
            work: 0,
        }
    }

    /// The line from the next byte not consumed on.
    fn rest(&self) -> &'a str {
        self.text.get(self.byte..).unwrap_or_default()
    }

    /// The spaces and tabs at the next byte: the byte and column after them,
    /// and the bytes examined to find them.
    fn blanks(&self) -> Blanks {
        if let Some((byte, column)) = self.blank
            && self.byte <= byte
        {
            return Blanks {
                byte,
                column,
                work: 0,
            };
        }
        let mut byte = self.byte;
        let mut column = self.byte_column;
        let mut work = 0_usize;
        debug_assert!(byte <= self.text.len(), "the cursor is in its line");
        debug_assert!(
            self.column >= self.byte_column,
            "a partly consumed tab is behind the column reached"
        );
        while let Some(blank) = self
            .text
            .as_bytes()
            .get(byte)
            .copied()
            .filter(|blank| matches!(blank, b' ' | b'\t'))
        {
            column = advance(column, blank);
            byte = byte.saturating_add(1);
            work = work.saturating_add(1);
        }
        Blanks { byte, column, work }
    }

    /// The cursor with `examined` more bytes counted as examined.
    fn with_work(&self, examined: usize) -> Cursor<'a> {
        Cursor {
            work: self.work.saturating_add(examined),
            ..*self
        }
    }

    /// The cursor with the run of blanks `blanks` measured at its next byte,
    /// and the bytes examined to find it counted.
    fn with_blanks(&self, blanks: Blanks) -> Cursor<'a> {
        Cursor {
            blank: Some((blanks.byte, blanks.column)),
            work: self.work.saturating_add(blanks.work),
            ..*self
        }
    }

    /// Whether nothing but spaces and tabs is left, `blanks` being those at
    /// the next byte.
    fn is_blank(&self, blanks: Blanks) -> bool {
        blanks.byte >= self.text.len()
    }

    /// The columns from the column reached to the next non-blank, `blanks`
    /// being those at the next byte.
    fn indentation(&self, blanks: Blanks) -> usize {
        blanks.column.saturating_sub(self.column)
    }

    /// The cursor past the spaces and tabs at the next byte, `blanks` being
    /// those at it.
    fn skip_blanks(&self, blanks: Blanks) -> Cursor<'a> {
        Cursor {
            byte: blanks.byte,
            byte_column: blanks.column,
            column: blanks.column,
            ..*self
        }
    }

    /// Consume up to `columns` columns of spaces and tabs; a tab reaching
    /// past them is consumed only in part.
    fn skip_columns(&self, columns: usize) -> Cursor<'a> {
        let mut cursor = *self;
        let target = cursor.column.saturating_add(columns);
        debug_assert!(
            cursor.byte <= cursor.text.len(),
            "the cursor is in its line"
        );
        debug_assert!(
            cursor.column >= cursor.byte_column,
            "a partly consumed tab is behind the column reached"
        );
        while cursor.column < target {
            let Some(blank) = cursor
                .text
                .as_bytes()
                .get(cursor.byte)
                .copied()
                .filter(|blank| matches!(blank, b' ' | b'\t'))
            else {
                return cursor;
            };
            cursor.work = cursor.work.saturating_add(1);
            let next = advance(cursor.byte_column, blank);
            if next > target {
                cursor.column = target;
                return cursor;
            }
            cursor.byte = cursor.byte.saturating_add(1);
            cursor.byte_column = next;
            cursor.column = next;
        }
        cursor
    }

    /// Consume `consumed_bytes` bytes of non-blank ASCII, a column each.
    fn consume(&self, consumed_bytes: usize) -> Cursor<'a> {
        Cursor {
            byte: self.byte.saturating_add(consumed_bytes),
            byte_column: self.byte_column.saturating_add(consumed_bytes),
            column: self.byte_column.saturating_add(consumed_bytes),
            ..*self
        }
    }

    /// Consume a block quote marker indented at most three columns and the
    /// one column of space or tab after it, when the line continues with one,
    /// `blanks` being those at `self`; and whether the line does.
    fn quote_marker(&self, blanks: Blanks) -> (Cursor<'a>, bool) {
        let is_quote = self.indentation(blanks) <= MAX_INDENT
            && self.text.as_bytes().get(blanks.byte) == Some(&b'>');
        if !is_quote {
            return (*self, false);
        }
        let cursor = self.skip_blanks(blanks);
        (cursor.consume(1).skip_columns(1), true)
    }

    /// The rest of the line as code: the spaces left of a tab partly
    /// consumed, then the bytes after it.
    fn code(&self) -> Line<'a> {
        debug_assert!(self.byte <= self.text.len(), "the cursor is in its line");
        debug_assert!(
            self.column >= self.byte_column,
            "a partly consumed tab is behind the column reached"
        );
        let partial = self
            .text
            .as_bytes()
            .get(self.byte)
            .copied()
            .filter(|_| self.column > self.byte_column);
        let Some(tab) = partial else {
            return Line::Code {
                padding: 0,
                text: self.rest(),
            };
        };
        // Fewer than a tab stop of columns are left, so this counts at most
        // three.
        let padding = (self.column..advance(self.byte_column, tab))
            .fold(0_u8, |padding, _| padding.saturating_add(1));
        Line::Code {
            padding,
            text: self
                .text
                .get(self.byte.saturating_add(1)..)
                .unwrap_or_default(),
        }
    }

    /// Whether the rest of the line, read after containers it ends, would
    /// start a block rather than continue a paragraph. Inside the
    /// paragraph's own containers, when `is_in_paragraph`, a list item starts
    /// one only when it may interrupt the paragraph; read lazily, after the
    /// containers the line does not continue, any list item does.
    fn starts_block(&self, is_in_paragraph: bool) -> bool {
        debug_assert!(self.byte <= self.text.len(), "the cursor is in its line");
        let blanks = self.blanks();
        if self.indentation(blanks) > MAX_INDENT {
            return false;
        }
        let cursor = self.skip_blanks(blanks);
        let rest = cursor.rest();
        debug_assert!(
            !matches!(rest.as_bytes().first(), Some(b' ' | b'\t')),
            "the blanks before the rest are consumed"
        );
        let (marker, _) = list_marker(rest);
        let is_item = marker.is_some_and(|marker_bytes| {
            !is_in_paragraph || interrupts_paragraph(rest, marker_bytes).0
        });
        if rest.starts_with('>') {
            return true;
        }
        let (is_rule, _, _) = Suffix::UNKNOWN.at(cursor.text, cursor.byte);
        if is_item || is_rule {
            return true;
        }
        if opening(rest).0.is_some() || is_heading(rest) {
            return true;
        }
        html::Block::start(rest, true).0.is_some()
    }
}

/// A line's thematic break suffix, and whether it has been found yet.
#[derive(Clone, Copy)]
struct Suffix {
    /// Whether the line's suffix has been found.
    is_found: bool,
    /// The line's break suffix, when it ends in one.
    rule: Option<Rule>,
}

impl Suffix {
    /// The suffix of a line not read yet.
    const UNKNOWN: Suffix = Suffix {
        is_found: false,
        rule: None,
    };

    /// Whether a thematic break starts at byte `at` of the line `text`,
    /// finding the line's suffix when it is not yet known; the suffix and the
    /// bytes examined to find it.
    fn at(self, text: &str, at: usize) -> (bool, Suffix, usize) {
        let (suffix, work) = if self.is_found {
            (self, 0)
        } else {
            let found = Suffix {
                is_found: true,
                rule: Rule::of(text),
            };
            (found, text.len())
        };
        let is_rule = suffix.rule.is_some_and(|rule| rule.starts_at(text, at));
        (is_rule, suffix, work)
    }
}

/// Where a thematic break may start on one line: the line ends with three or
/// more of one of `-`, `*` and `_`, with only spaces and tabs between and
/// after them, from `start` on.
#[derive(Clone, Copy, Debug)]
struct Rule {
    /// The first byte of the line's longest suffix holding only `mark`,
    /// spaces and tabs.
    start: usize,
    mark: u8,
    /// The byte of the third `mark` from the end: a break starting after it
    /// has fewer than three marks.
    last_start: usize,
}

impl Rule {
    /// The break suffix of `text`, found from its end in one pass.
    fn of(text: &str) -> Option<Rule> {
        let bytes = text.as_bytes();
        let mut mark = None;
        let mut marks = 0_usize;
        let mut last_start = None;
        let mut start = bytes.len();
        for (index, byte) in bytes.iter().enumerate().rev() {
            if matches!(byte, b' ' | b'\t') {
                start = index;
                continue;
            }
            let expected = *mark.get_or_insert(*byte);
            if *byte != expected || !matches!(byte, b'-' | b'*' | b'_') {
                break;
            }
            marks = marks.saturating_add(1);
            if marks == 3 {
                last_start = Some(index);
            }
            start = index;
        }
        debug_assert!(start <= bytes.len(), "the suffix starts in the line");
        debug_assert!(
            last_start.is_none_or(|last| start <= last),
            "the third mark from the end is in the suffix"
        );
        Some(Rule {
            start,
            mark: mark?,
            last_start: last_start?,
        })
    }

    /// Whether a thematic break starts at byte `at` of `text`.
    fn starts_at(self, text: &str, at: usize) -> bool {
        (self.start..=self.last_start).contains(&at) && text.as_bytes().get(at) == Some(&self.mark)
    }
}

/// The character and run length of the fence `text` opens, `text` starting
/// at its run, and the bytes examined to decide.
fn opening(text: &str) -> (Option<(u8, usize)>, usize) {
    let Some(character) = text
        .as_bytes()
        .first()
        .copied()
        .filter(|byte| matches!(byte, b'`' | b'~'))
    else {
        return (None, 0);
    };
    let (run_bytes, mut work) = run(text, character);
    debug_assert!(run_bytes <= text.len(), "the run is in the text");
    debug_assert!(
        work <= text.len().saturating_add(1),
        "the run's work is within the line and one byte"
    );
    if run_bytes < MIN_RUN_BYTES {
        return (None, work);
    }
    let Some(info) = text.get(run_bytes..) else {
        return (None, work);
    };
    if character == b'`' {
        work = work.saturating_add(info.len());
        if info.contains('`') {
            return (None, work);
        }
    }
    (Some((character, run_bytes)), work)
}

/// Whether `text` is an ATX heading: one to six `#`, then a space, a tab or
/// nothing.
fn is_heading(text: &str) -> bool {
    let bytes = text.as_bytes();
    let level = bytes
        .iter()
        .take(7)
        .take_while(|byte| **byte == b'#')
        .count();
    (1..=6).contains(&level) && matches!(bytes.get(level), None | Some(b' ' | b'\t'))
}

/// The column after a space or tab at `column`.
fn advance(column: usize, blank: u8) -> usize {
    if blank == b'\t' {
        column
            .saturating_add(TAB_STOP)
            .saturating_sub(column % TAB_STOP)
    } else {
        column.saturating_add(1)
    }
}

/// The byte length of the list item marker `text` starts with: `-`, `+` or
/// `*`, or one to nine digits and `.` or `)`, then a space, a tab or nothing;
/// and the bytes examined to decide.
fn list_marker(text: &str) -> (Option<usize>, usize) {
    let bytes = text.as_bytes();
    let digits = bytes
        .iter()
        .take(MARKER_DIGITS.saturating_add(1))
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    let work = digits.saturating_add(2);
    debug_assert!(
        work <= bytes.len().saturating_add(2),
        "the digits examined are within the line and two bytes"
    );
    let Some(first) = bytes.first() else {
        return (None, work);
    };
    let marker_bytes = match first {
        b'-' | b'+' | b'*' => 1,
        _ if (1..=MARKER_DIGITS).contains(&digits)
            && matches!(bytes.get(digits), Some(b'.' | b')')) =>
        {
            digits.saturating_add(1)
        }
        _ => return (None, work),
    };
    debug_assert!(marker_bytes <= bytes.len(), "the marker is in the text");
    (
        matches!(bytes.get(marker_bytes), None | Some(b' ' | b'\t')).then_some(marker_bytes),
        work,
    )
}

/// The length of the run of `character` that `text` starts with, and the
/// bytes examined to find it.
fn run(text: &str, character: u8) -> (usize, usize) {
    let run_bytes = text.bytes().take_while(|byte| *byte == character).count();
    (run_bytes, run_bytes.saturating_add(1))
}

/// Whether `text`, from its first non-blank on, is a setext heading
/// underline: a run of `=` or of `-`, then only spaces and tabs; and the
/// bytes examined to decide.
fn is_underline(text: &str) -> (bool, usize) {
    let Some(mark) = text
        .bytes()
        .next()
        .filter(|byte| matches!(byte, b'=' | b'-'))
    else {
        return (false, 0);
    };
    let (run_bytes, mut work) = run(text, mark);
    let suffix = text.get(run_bytes..).unwrap_or_default();
    work = work.saturating_add(suffix.len());
    (
        suffix.bytes().all(|byte| matches!(byte, b' ' | b'\t')),
        work,
    )
}

/// Whether the list item marker of `marker_bytes` bytes that `text` starts with
/// may interrupt a paragraph: the item has content, and it is a bullet or an
/// ordered item numbered 1; and the bytes examined to decide.
fn interrupts_paragraph(text: &str, marker_bytes: usize) -> (bool, usize) {
    let after = text.get(marker_bytes..).unwrap_or_default();
    let has_content = after.bytes().any(|byte| !matches!(byte, b' ' | b'\t'));
    let digits = text
        .get(..marker_bytes.saturating_sub(1))
        .unwrap_or_default();
    let is_first = digits.is_empty() || digits.trim_start_matches('0') == "1";
    (has_content && is_first, after.len())
}

/// Whether `text` holds only ASCII spaces and tabs.
fn is_blank(text: &str) -> bool {
    text.bytes().all(|byte| matches!(byte, b' ' | b'\t'))
}

/// What the next line of a link reference definition begun on the lines
/// above must hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Definition {
    /// More of the label: `characters` so far, a line break counted as one,
    /// holding a non-blank when `has_content`.
    Label { characters: u16, has_content: bool },
    /// The destination, after the label's `:`.
    Destination,
    /// Nothing: the definition is whole, though a title may start here.
    Title,
    /// The rest of a title that `close` ends. The definition needs it
    /// unless `is_optional`, when it is whole without the title.
    InTitle { close: char, is_optional: bool },
}

/// What one line does to the link reference definition it is part of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Read {
    /// The definition goes on to the next line.
    Open(Definition),
    /// The line ends the whole definition.
    Whole,
    /// The line is paragraph text: the definition failed, and its lines are
    /// a paragraph, or from its title on when it was whole without one.
    Paragraph,
}

impl Read {
    /// Whether a paragraph is open after the line, and the definition the
    /// next line may go on with. Until it is whole a definition reads as a
    /// paragraph.
    fn state(self) -> (bool, Option<Definition>) {
        if let Read::Open(next) = self {
            return (next != Definition::Title, Some(next));
        }
        (self == Read::Paragraph, None)
    }
}

impl Definition {
    /// What a line that `text`, from its first non-blank on, starts does
    /// as a link reference definition: `None` unless it opens a label.
    fn begin(text: &str) -> Option<Read> {
        let inner = text.strip_prefix('[')?;
        Some(Definition::label(inner, 0, false))
    }

    /// What the next line, `text` from its first non-blank on, does to this
    /// definition; `None` when it is no part of the whole definition above.
    fn next_line(self, text: &str) -> Option<Read> {
        Some(match self {
            Definition::Label {
                characters,
                has_content,
            } => Definition::label(text, characters.saturating_add(1), has_content),
            Definition::Destination => Definition::destination(text),
            Definition::InTitle { close, is_optional } => {
                Definition::title_rest(text, close, is_optional)
            }
            // A whole definition: only a title goes on with it.
            _ => {
                if !text.starts_with(['"', '\'', '(']) {
                    return None;
                }
                Definition::title(text, true)
            }
        })
    }

    /// Read `text` inside a label, after `characters` of its characters: at
    /// most [`LABEL_LENGTH`] characters holding a non-blank and no bracket a
    /// backslash does not escape, then `]` and `:`.
    fn label(text: &str, characters: u16, has_content: bool) -> Read {
        debug_assert!(
            characters <= LABEL_LENGTH.saturating_add(1),
            "an open label holds at most its limit and one line break"
        );
        let mut count = characters;
        let mut has_content = has_content;
        let mut walk = text.char_indices().peekable();
        while let Some((index, character)) = walk.next() {
            match character {
                ']' if has_content => {
                    let rest = text.get(index.saturating_add(1)..).unwrap_or_default();
                    return rest
                        .strip_prefix(':')
                        .map_or(Read::Paragraph, Definition::after_colon);
                }
                '[' | ']' => return Read::Paragraph,
                '\\' if walk
                    .next_if(|(_, next)| next.is_ascii_punctuation())
                    .is_some() =>
                {
                    // The escaped character counts too.
                    count = count.saturating_add(1);
                }
                _ => {}
            }
            count = count.saturating_add(1);
            if count > LABEL_LENGTH {
                return Read::Paragraph;
            }
            has_content |= !character.is_whitespace();
        }
        debug_assert!(count <= LABEL_LENGTH, "a label past its limit is no label");
        Read::Open(Definition::Label {
            characters: count,
            has_content,
        })
    }

    /// Read `text`, the rest of the line after a label's `:`.
    fn after_colon(text: &str) -> Read {
        let text = text.trim_start_matches([' ', '\t']);
        if text.is_empty() {
            return Read::Open(Definition::Destination);
        }
        Definition::destination(text)
    }

    /// Read `text`, which starts at a destination: the destination, then
    /// nothing, or a blank and a title that the definition then needs.
    fn destination(text: &str) -> Read {
        let Some(rest) = destination(text) else {
            return Read::Paragraph;
        };
        if is_blank(rest) {
            return Read::Open(Definition::Title);
        }
        let spaced = rest.trim_start_matches([' ', '\t']);
        if spaced.len() == rest.len() {
            // A title is set off from the destination by a blank.
            return Read::Paragraph;
        }
        Definition::title(spaced, false)
    }

    /// Read `text`, which starts at a title: text in `"`, in `'`, or in
    /// parentheses, then only blanks.
    fn title(text: &str, is_optional: bool) -> Read {
        let close = match text.as_bytes().first() {
            Some(b'"') => '"',
            Some(b'\'') => '\'',
            Some(b'(') => ')',
            Some(_) | None => return Read::Paragraph,
        };
        Definition::title_rest(text.get(1..).unwrap_or_default(), close, is_optional)
    }

    /// Read `text` inside a title that `close` ends, where a backslash
    /// escapes the closing character and a parenthesized title holds no
    /// unescaped `(`; only blanks may follow the closing character.
    fn title_rest(text: &str, close: char, is_optional: bool) -> Read {
        let mut characters = text.char_indices().peekable();
        while let Some((index, character)) = characters.next() {
            if character == '\\' {
                characters.next_if(|(_, next)| next.is_ascii_punctuation());
            } else if character == close {
                let rest = text.get(index.saturating_add(1)..).unwrap_or_default();
                return if is_blank(rest) {
                    Read::Whole
                } else {
                    Read::Paragraph
                };
            } else if close == ')' && character == '(' {
                return Read::Paragraph;
            }
        }
        Read::Open(Definition::InTitle { close, is_optional })
    }
}

/// The rest of `text` after the link destination it starts with: `<`, text
/// without a line ending or an unescaped `<` or `>`, then `>`; or a run
/// without spaces or ASCII control characters whose unescaped parentheses
/// are balanced and nest at most [`PAREN_DEPTH`] deep, as the reference
/// parsers allow, so reading one stops within that many parentheses of
/// where it fails.
pub(crate) fn destination(text: &str) -> Option<&str> {
    if let Some(inner) = text.strip_prefix('<') {
        let mut characters = inner.char_indices().peekable();
        while let Some((index, character)) = characters.next() {
            match character {
                '>' => return inner.get(index.saturating_add(1)..),
                '<' | '\n' | '\r' => return None,
                '\\' => {
                    characters.next_if(|(_, next)| next.is_ascii_punctuation());
                }
                _ => {}
            }
        }
        return None;
    }
    let mut depth = 0_usize;
    let mut end = text.len();
    let mut characters = text.char_indices().peekable();
    while let Some((index, character)) = characters.next() {
        match character {
            '\\' => {
                characters.next_if(|(_, next)| next.is_ascii_punctuation());
            }
            '(' if depth < PAREN_DEPTH => depth = depth.saturating_add(1),
            '(' => return None,
            ')' if depth > 0 => depth = depth.saturating_sub(1),
            ')' | ' ' => {
                end = index;
                break;
            }
            _ if character.is_ascii_control() => {
                end = index;
                break;
            }
            _ => {}
        }
    }
    debug_assert!(depth <= PAREN_DEPTH, "parentheses nest within the limit");
    debug_assert!(end <= text.len(), "the destination ends in its text");
    (end > 0 && depth == 0).then(|| text.get(end..)).flatten()
}

#[cfg(test)]
mod tests {
    /// The name of what a line is.
    fn name(kind: super::Line<'_>) -> &'static str {
        if let super::Line::Open { .. } = kind {
            "open"
        } else if let super::Line::Code { .. } = kind {
            "code"
        } else if kind == super::Line::Close {
            "close"
        } else {
            "text"
        }
    }

    /// What each line of `source` is.
    fn kinds(source: &str) -> Vec<&'static str> {
        let mut scanner = super::Scanner::default();
        crate::lines::of(source)
            .map(|line| {
                let (next, kind) = std::mem::take(&mut scanner).line(line);
                scanner = next;
                name(kind)
            })
            .collect()
    }

    /// The code of each line of `source`, padding written out, or `-` for a
    /// line that is not code.
    fn code(source: &str) -> Vec<String> {
        let mut scanner = super::Scanner::default();
        crate::lines::of(source)
            .map(|line| {
                let (next, kind) = std::mem::take(&mut scanner).line(line);
                scanner = next;
                if let super::Line::Code { padding, text } = kind {
                    format!("{}{text}", " ".repeat(usize::from(padding)))
                } else {
                    "-".to_owned()
                }
            })
            .collect()
    }

    #[test]
    fn a_block_opens_on_three_or_more_of_one_character() {
        fn info(line: &str) -> Option<&str> {
            if let (_, super::Line::Open { info }) = super::Scanner::default().line(line) {
                Some(info)
            } else {
                None
            }
        }
        assert_eq!(info("```rust\n"), Some("rust"));
        assert_eq!(info("  ~~~~ info `with` ticks"), Some(" info `with` ticks"));
        for line in [
            "``",
            "``` `inline` ```",
            "----",
            "    ```",
            "\u{a0}```",
            "\u{3000}```",
        ] {
            assert_eq!(kinds(line), vec!["text"], "{line:?}");
        }
    }

    #[test]
    fn only_a_run_at_least_as_long_with_an_ascii_blank_suffix_closes() {
        for (closer, closes) in [
            ("```", false),
            ("````", true),
            ("  `````  \t", true),
            ("   ````", true),
            ("    ````", false),
            ("\t````", false),
            ("````rust", false),
            ("~~~~", false),
            ("````\u{a0}", false),
            ("\u{a0}````", false),
            ("````\u{2003}", false),
        ] {
            for ending in ["", "\n", "\r\n", "\r"] {
                let source = format!("````\n{closer}{ending}");
                let expected = if closes { "close" } else { "code" };
                assert_eq!(kinds(&source), vec!["open", expected], "{source:?}");
            }
        }
        assert_eq!(kinds("````\n\n"), vec!["open", "code"]);
    }

    #[test]
    fn indentation_counts_columns_with_four_column_tab_stops() {
        assert_eq!(kinds("   ```"), vec!["open"]);
        assert_eq!(kinds(" \t```"), vec!["text"]);
        assert_eq!(kinds("\t```"), vec!["text"]);
    }

    #[test]
    fn code_in_a_list_item_or_quote_opens_past_its_container() {
        assert_eq!(
            kinds("- ```\n  code\n  ```\n"),
            vec!["open", "code", "close"]
        );
        assert_eq!(
            kinds("1. item\n   ```\n   code\n   ```\nafter\n"),
            vec!["text", "open", "code", "close", "text"]
        );
        assert_eq!(
            kinds("- a\n  - b\n\n      ```\n      code\n      ```\n"),
            vec!["text", "text", "text", "open", "code", "close"]
        );
        assert_eq!(
            kinds("- a\n  - b\n\n        ```\n"),
            vec!["text", "text", "text", "text"]
        );
        assert_eq!(
            kinds("- a\n\n  ```\n  code\n  ```\n"),
            vec!["text", "text", "open", "code", "close"]
        );
        assert_eq!(
            kinds("> ```\n> code\n> ```\n"),
            vec!["open", "code", "close"]
        );
        assert_eq!(
            kinds("> - ```\n>   code\n>   ```\n"),
            vec!["open", "code", "close"]
        );
    }

    #[test]
    fn containers_nest_in_the_order_they_are_written() {
        // A quote inside a list item continues with indentation, then `>`.
        assert_eq!(
            kinds("- > ~~~\n  > [[Old]]\n  > ~~~\n  > after\n"),
            vec!["open", "code", "close", "text"]
        );
        assert_eq!(
            kinds("- > ~~~\n> [[Old]]\n"),
            vec!["open", "text"],
            "a line without the item's indentation ends the item and its fence"
        );
    }

    #[test]
    fn a_line_that_ends_a_container_ends_its_code_and_is_read_afresh() {
        assert_eq!(
            kinds("> ~~~\n> code\n[[Real]]\n"),
            vec!["open", "code", "text"]
        );
        assert_eq!(kinds("> ~~~\n>\n\n"), vec!["open", "code", "text"]);
        assert_eq!(
            kinds("- ```\n  code\n```\nafter\n"),
            vec!["open", "code", "open", "code"],
            "the unindented run ends the item and opens a fence of its own"
        );
        assert_eq!(
            kinds("> a\nlazy\n> ```\n> code\n"),
            vec!["text", "text", "open", "code"]
        );
        assert_eq!(
            kinds("- a\nlazy\n  ```\n  code\nend\n"),
            vec!["text", "text", "open", "code", "text"],
            "a lazy line keeps the item open, so its fence ends with it"
        );
    }

    #[test]
    fn indentation_past_a_container_opens_no_code() {
        assert_eq!(kinds("- a\n\n      ```\n"), vec!["text", "text", "text"]);
        assert_eq!(kinds("text\n\n    ```\n"), vec!["text", "text", "text"]);
        assert_eq!(kinds("- a\n\nafter\n    ```\n"), vec!["text"; 4]);
        assert_eq!(kinds("* * *\n    ```\n"), vec!["text", "text"]);
        assert_eq!(kinds("- - -\n```\n"), vec!["text", "open"]);
    }

    #[test]
    fn only_a_list_item_that_may_interrupt_a_paragraph_opens_one_after_it() {
        assert_eq!(
            kinds("paragraph\n2. ordinary\n   ~~~\n[[Old]]\n"),
            vec!["text", "text", "open", "code"],
            "`2.` continues the paragraph, so the fence is top-level"
        );
        for marker in ["10.", "0)", "-", "1.", "*"] {
            assert_eq!(
                kinds(&format!("paragraph\n{marker}\n   ~~~\nx\n")),
                vec!["text", "text", "open", "code"],
                "an empty {marker:?} item does not interrupt"
            );
        }
        for marker in ["1.", "1)", "-", "+", "*"] {
            assert_eq!(
                kinds(&format!("paragraph\n{marker} item\n   ~~~\n[[Old]]\n")),
                vec!["text", "text", "open", "text"],
                "{marker:?} interrupts, so the fence is the item's and ends with it"
            );
        }
        assert_eq!(
            kinds("paragraph\n01. item\n    ~~~\nx\n"),
            vec!["text", "text", "open", "text"],
            "a leading zero still numbers the item 1"
        );
        assert_eq!(
            kinds("> paragraph\n> 2. ordinary\n>    ~~~\n> code\n"),
            vec!["text", "text", "open", "code"],
            "the paragraph is open in the innermost container"
        );
        assert_eq!(
            kinds("- a\n2. b\n   ~~~\n   code\n"),
            vec!["text", "text", "open", "code"],
            "a line that ends the paragraph's item starts a list of its own"
        );
        assert_eq!(
            kinds("heading\n==\n2. item\n   ~~~\n   code\n"),
            vec!["text", "text", "text", "open", "code"],
            "a setext underline ends the paragraph"
        );
        assert_eq!(
            kinds("paragraph\n\n2. item\n   ~~~\n   code\n"),
            vec!["text", "text", "text", "open", "code"]
        );
    }

    #[test]
    fn code_lines_drop_the_container_and_up_to_the_opening_indent() {
        let source = "> - ```\n>       deep\n>   flush\n>   \tx\n>  short\n";
        assert_eq!(
            code(source),
            vec!["-", "    deep", "flush", "\tx", "-"],
            "a line short of the item's content column ends the item"
        );
        assert_eq!(
            code("  ```\n     code\n one\n\tfour\n"),
            vec!["-", "   code", "one", "  four"],
            "a tab across the opening indent leaves its other columns"
        );
        assert_eq!(code("- ```\n\tx\n"), vec!["-", "  x"]);
    }

    #[test]
    fn a_blank_line_after_an_empty_item_marker_ends_the_item() {
        assert_eq!(
            kinds("-\n\n  ~~~\n[[Old]]\n![ink](OLD)\n~~~\n"),
            vec!["text", "text", "open", "code", "code", "close"],
            "the item ended at the blank line, so the fence is top-level"
        );
        assert_eq!(
            kinds("1.\n\n   ~~~\nx\n"),
            vec!["text", "text", "open", "code"]
        );
        assert_eq!(
            kinds("> -\n>\n>   ~~~\n> x\n"),
            vec!["text", "text", "open", "code"]
        );
        assert_eq!(
            kinds("-\n  ~~~\n  x\n"),
            vec!["text", "open", "code"],
            "content on the next line belongs to the item"
        );
        assert_eq!(
            kinds("-\n  a\n\n  ~~~\nx\n"),
            vec!["text", "text", "text", "open", "text"],
            "an item with content keeps going across a blank line"
        );
        assert_eq!(
            kinds("- -\n\n    ~~~\n    x\nend\n"),
            vec!["text", "text", "open", "code", "text"],
            "only the empty inner item ends; the fence is the outer item's"
        );
    }

    #[test]
    fn a_line_that_ends_a_paragraphs_containers_may_start_an_empty_item() {
        assert_eq!(
            kinds("- a\n+\n\n  ~~~\n[[Old]]\n![ink](OLD)\n~~~\n"),
            vec!["text", "text", "text", "open", "code", "code", "close"],
            "`+` starts an empty item of its own list, which the blank ends"
        );
        assert_eq!(
            kinds("- a\n2.\n\n   ~~~\nx\n"),
            vec!["text", "text", "text", "open", "code"],
            "so does an empty item numbered past 1"
        );
        assert_eq!(
            kinds("> a\n-\n\n  ~~~\nx\n"),
            vec!["text", "text", "text", "open", "code"],
            "an empty item ends the quote rather than continuing it lazily"
        );
        assert_eq!(
            kinds("- a\n  +\n\n  ~~~\nx\n"),
            vec!["text", "text", "text", "open", "text"],
            "inside the item an empty item cannot interrupt its paragraph"
        );
    }

    #[test]
    fn a_link_reference_definition_is_no_paragraph() {
        assert_eq!(
            kinds("[ref]: /url\n2. list\n   ~~~\n[[Old]]\n"),
            vec!["text", "text", "open", "text"],
            "`2.` starts a list after a definition, and its fence ends with it"
        );
        assert_eq!(
            kinds("[ref]: /url \"title\"\n2. list\n   ~~~\n[[Old]]\n"),
            vec!["text", "text", "open", "text"]
        );
        assert_eq!(
            kinds("[ref]: /url\n'title'\n2. list\n   ~~~\n[[Old]]\n"),
            vec!["text", "text", "text", "open", "text"],
            "a title alone on the next line is the definition's"
        );
        assert_eq!(
            kinds("> [ref]: /url\n> 2. list\n>    ~~~\n>    x\n"),
            vec!["text", "text", "open", "code"]
        );
        assert_eq!(
            kinds("paragraph\n[ref]: /url\n2. list\n   ~~~\nx\n"),
            vec!["text", "text", "text", "open", "code"],
            "a definition does not interrupt a paragraph"
        );
        assert_eq!(
            kinds("[ref]: /url ok\n2. list\n   ~~~\nx\n"),
            vec!["text", "text", "open", "code"],
            "text after the destination makes the line a paragraph"
        );
        let mut scanner = super::Scanner::default();
        scanner = scanner.line("[ref]: /a`b\n").0;
        assert!(!scanner.is_in_paragraph());
        let (_, kind, continues, _) = scanner.line_in_paragraph("`[[Old]]`\n");
        assert_eq!((kind, continues), (super::Line::Text, false));
    }

    #[test]
    fn a_line_reports_the_bytes_its_containers_take() {
        for (source, expected) in [
            ("> a\n> b\n", 2_usize),
            ("> > a\n> b\n", 2),
            ("- a\n  b\n", 2),
        ] {
            let mut scanner = super::Scanner::default();
            for (index, line) in crate::lines::of(source).enumerate() {
                let (next, _, _, prefix) = scanner.line_in_paragraph(line);
                scanner = next;
                if index == 1 {
                    assert_eq!(prefix, expected, "{source:?}");
                }
            }
        }
    }

    #[test]
    fn a_definition_may_spread_over_lines() {
        let mut scanner = super::Scanner::default();
        let (next, kind, continues, _) = scanner.line_in_paragraph("[ref]:\n");
        scanner = next;
        assert_eq!((kind, continues), (super::Line::Text, false));
        let (next, kind, continues, _) = scanner.line_in_paragraph(" /a`b\n");
        scanner = next;
        assert_eq!((kind, continues), (super::Line::Text, true));
        let (next, kind, continues, _) = scanner.line_in_paragraph("`[[Old]] ![ink](OLD)`\n");
        scanner = next;
        assert_eq!(
            (kind, continues),
            (super::Line::Text, false),
            "the destination's line ends the definition, so a paragraph starts"
        );
        assert!(scanner.is_in_paragraph());
        for (source, expected) in [
            ("[ref]:\n/url\n2. list\n   ~~~\nx\n", 3),
            ("[a\nb]: /x\n2. list\n   ~~~\nx\n", 3),
            ("[a]: /x\n\"t\nu\"\n2. list\n   ~~~\nx\n", 4),
            ("[a]:\n/x\n(t)\n2. list\n   ~~~\nx\n", 4),
            ("> [a]:\n/x\n2. list\n   ~~~\nx\n", 3),
        ] {
            let mut kinds = kinds(source);
            assert_eq!(
                kinds.split_off(expected),
                vec!["open", "text"],
                "{source:?}"
            );
        }
        for (source, expected) in [
            ("[ref]:\n2. x\n   ~~~\nx\n", 2),
            ("[a]:\n/x \"t\n2. x\n   ~~~\nx\n", 3),
            ("[a]: /x\n\"t\" z\n2. x\n   ~~~\nx\n", 3),
        ] {
            let mut kinds = kinds(source);
            assert_eq!(
                kinds.split_off(expected),
                vec!["open", "code"],
                "a definition that fails is a paragraph `2.` continues: {source:?}"
            );
        }
    }

    #[test]
    fn definitions_follow_the_label_destination_and_title_rules() {
        let title = super::Read::Open(super::Definition::Title);
        let paragraph = super::Read::Paragraph;
        let whole = super::Read::Whole;
        for (line, expected) in [
            ("[a]: /u", title),
            ("[a]:/u", title),
            ("[a]: <>", title),
            ("[a]: <b c> 't'", whole),
            ("[a\\]]: /u (t)  ", whole),
            ("[a]: /u(b(c)) \"t \\\" x\"", whole),
            ("[a]: /\u{1}u", paragraph),
            ("[a]: /u\"t\"", title),
            ("[a]: <b>\"t\"", paragraph),
            (
                "[a]: /u 't",
                super::Read::Open(super::Definition::InTitle {
                    close: '\'',
                    is_optional: false,
                }),
            ),
            ("[a]: /u (t(x))", paragraph),
            ("[a]: /u(", paragraph),
            ("[a]: <b<c>", paragraph),
            ("[a]:", super::Read::Open(super::Definition::Destination)),
            (
                "[a",
                super::Read::Open(super::Definition::Label {
                    characters: 1,
                    has_content: true,
                }),
            ),
            ("[ ]: /u", paragraph),
            ("[]: /u", paragraph),
            ("[a[b]: /u", paragraph),
            ("[a] : /u", paragraph),
        ] {
            assert_eq!(super::Definition::begin(line), Some(expected), "{line:?}");
        }
        let long = format!("[{}]: /u", "x".repeat(999));
        assert_eq!(super::Definition::begin(&long), Some(title));
        let longer = format!("[{}]: /u", "x".repeat(1_000));
        assert_eq!(super::Definition::begin(&longer), Some(paragraph));
        let mut scanner = super::Scanner::default();
        let open_label = format!("[{}\n", "x".repeat(499));
        scanner = scanner.line(&open_label).0;
        let close_label = format!("{}]: /u\n", "x".repeat(499));
        scanner = scanner.line(&close_label).0;
        assert!(
            !scanner.is_in_paragraph(),
            "999 characters with the line break"
        );
        let open = super::Definition::Label {
            characters: 998,
            has_content: true,
        };
        assert_eq!(open.next_line("]: /u"), Some(title));
        assert_eq!(
            open.next_line("x]: /u"),
            Some(paragraph),
            "1,000 characters"
        );
    }

    #[test]
    fn nested_markers_on_one_line_cost_linear_work() {
        for count in [1_000_usize, 4_000] {
            let line = format!("{}text", "- ".repeat(count));
            let (_, kind, _, _, work) = super::Scanner::default().classify(&line);
            assert_eq!(kind, super::Line::Text);
            assert!(
                work <= line.len().saturating_mul(16),
                "{work} bytes examined for a {}-byte line",
                line.len()
            );
        }
    }

    #[test]
    fn containers_nest_past_eight_without_losing_a_level() {
        let nine = "> ".repeat(9);
        let eight = "> ".repeat(8);
        let source = format!("{nine}~~~\n{eight}~~~\n{eight}[[Old]]\n");
        assert_eq!(
            kinds(&source),
            vec!["open", "open", "code"],
            "the eight-deep run opens a fence of its own"
        );
        let items = "- ".repeat(12);
        let indent = "  ".repeat(12);
        let listed = format!(
            "{items}~~~\n{indent}code\n{}~~~\n{indent}~~~\n",
            "  ".repeat(11)
        );
        assert_eq!(
            kinds(&listed),
            vec!["open", "code", "open", "close"],
            "a line short of the twelfth item's column ends it and its fence"
        );
    }

    #[test]
    fn deep_containers_cost_linear_work_on_every_later_line() {
        let count = 4_000_usize;
        let mut scanner = super::Scanner::default();
        let opener = format!("{}text", "1. ".repeat(count));
        let indented = format!("{}more", "   ".repeat(count));
        let quoted = format!("{}> deep", "   ".repeat(count));
        for line in [
            opener.as_str(),
            indented.as_str(),
            "",
            "",
            quoted.as_str(),
            "",
        ] {
            let (next, kind, _, _, work) = scanner.classify(line);
            scanner = next;
            assert_eq!(kind, super::Line::Text, "{:?}", line.get(..8));
            assert!(
                work <= line.len().saturating_add(1).saturating_mul(16),
                "{work} bytes examined for a {}-byte line",
                line.len()
            );
        }
        // The blank line closed the quote and kept every item.
        assert_eq!(scanner.containers().open.len(), count);
    }

    #[test]
    fn closing_the_last_container_returns_the_initial_state() {
        let mut scanner = super::Scanner::default();
        assert_eq!(
            scanner,
            super::Scanner::default(),
            "the default state is bare"
        );
        scanner = scanner.line("> a\n").0;
        assert!(!scanner.containers().open.is_empty(), "the quote is open");
        scanner = scanner.line("\n").0;
        assert_eq!(scanner, super::Scanner::default());
        assert!(scanner.containers.is_none(), "no container is allocated");
    }
}
