//! Tags: `#tag` words in Markdown prose, and the tag list of Markdown front
//! matter or an AsciiDoc `:tags:` attribute.
//!
//! A tag is letters, digits, `_`, `-` and `/`, with at least one character
//! that is not a digit, so `#123` and an issue number are not tags. Tags are
//! compared lowercase. Code, headings' own markers and URL fragments are never
//! tags.

/// Tags one note reports at most.
pub const NOTE_TAG_LIMIT: usize = 256;

/// The tags of one source, lowercase and without `#`, in first-use order.
///
/// At most [`NOTE_TAG_LIMIT`] tags are kept; once that many are found, the
/// rest of the note is not scanned for more, except that Markdown front matter
/// is still read to its closing delimiter so none of it is taken for prose.
pub fn of_source(source: &str, format: crate::Format) -> Vec<String> {
    match format {
        crate::Format::Markdown => {
            let (mut tags, body) = of_front_matter(source).unwrap_or_default();
            if !tags.is_full() {
                of_prose(source.get(body..).unwrap_or_default(), &mut tags);
            }
            tags.found
        }
        crate::Format::AsciiDoc => {
            let mut tags = Tags::default();
            of_attribute(source, &mut tags);
            tags.found
        }
    }
}

/// Distinct tags in first-use order, never more than [`NOTE_TAG_LIMIT`].
#[derive(Default)]
struct Tags {
    found: Vec<String>,
    seen: std::collections::BTreeSet<String>,
}

impl Tags {
    fn is_full(&self) -> bool {
        self.found.len() >= NOTE_TAG_LIMIT
    }

    /// Keep the tag `text` names, unless it is a repeat or the list is full;
    /// a full list allocates nothing more. Whether the list is now full.
    fn add(&mut self, text: &str) -> bool {
        if !self.is_full()
            && let Some(tag) = tag(text)
            && !self.seen.contains(&tag)
        {
            self.seen.insert(tag.clone());
            self.found.push(tag);
        }
        self.is_full()
    }
}

/// A lowercase tag from `text` without a leading `#`, when it is one.
fn tag(text: &str) -> Option<String> {
    let text = text.trim().trim_start_matches('#');
    let is_tag = !text.is_empty()
        && text.chars().all(is_tag_character)
        && text.chars().any(|character| !character.is_ascii_digit());
    is_tag.then(|| text.to_lowercase())
}

fn is_tag_character(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '-' | '/')
}

/// The tags of a comma-separated list; whether the list of tags is now full.
fn of_items(items: &str, tags: &mut Tags) -> bool {
    items
        .split(',')
        .any(|item| tags.add(item.trim().trim_matches(['"', '\''])))
}

/// The text of one YAML scalar written on one line: a double-quoted one
/// with its escapes decoded, a single-quoted one with `''` standing for `'`,
/// or a plain one without stray quotes around it. `None` for a double-quoted
/// scalar holding an escape YAML does not define.
fn scalar(item: &str) -> Option<std::borrow::Cow<'_, str>> {
    let item = item.trim();
    let quoted = |quote: char| {
        item.strip_prefix(quote)
            .and_then(|rest| rest.strip_suffix(quote))
            .filter(|_| item.len() >= 2)
    };
    if let Some(inner) = quoted('"') {
        let mut text = String::with_capacity(inner.len());
        let mut escape: Option<Escape> = None;
        for character in inner.chars() {
            match escape {
                Some(open) => match open.read(character) {
                    Step::Open(next) => escape = Some(next),
                    Step::Done(decoded) => {
                        escape = None;
                        text.push(decoded);
                    }
                    Step::Invalid => return None,
                },
                None if character == '\\' => escape = Some(Escape::Backslash),
                None => text.push(character),
            }
        }
        return escape.is_none().then_some(std::borrow::Cow::Owned(text));
    }
    if let Some(inner) = quoted('\'') {
        return Some(std::borrow::Cow::Owned(inner.replace("''", "'")));
    }
    Some(std::borrow::Cow::Borrowed(item.trim_matches(['"', '\''])))
}

/// A YAML double-quoted escape being read: just after its backslash, or with
/// `left` hex digits of a `\x`, `\u` or `\U` escape still to come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Escape {
    Backslash,
    Hex { left: u8, value: u32 },
}

/// What one character read inside an escape does.
enum Step {
    /// The escape goes on.
    Open(Escape),
    /// The escape is complete and stands for this character.
    Done(char),
    /// YAML defines no such escape.
    Invalid,
}

impl Escape {
    /// Read `character` inside this escape.
    fn read(self, character: char) -> Step {
        match self {
            Escape::Backslash => {
                let hex = |left| Step::Open(Escape::Hex { left, value: 0 });
                match character {
                    'x' => hex(2),
                    'u' => hex(4),
                    'U' => hex(8),
                    other => single_escape(other).map_or(Step::Invalid, Step::Done),
                }
            }
            Escape::Hex { left, value } => {
                let Some(digit) = character.to_digit(16) else {
                    return Step::Invalid;
                };
                let value = value.saturating_mul(16).saturating_add(digit);
                match left.saturating_sub(1) {
                    0 => char::from_u32(value).map_or(Step::Invalid, Step::Done),
                    left => Step::Open(Escape::Hex { left, value }),
                }
            }
        }
    }
}

/// The character a one-character YAML escape after a backslash stands for.
fn single_escape(code: char) -> Option<char> {
    Some(match code {
        '0' => '\0',
        'a' => '\u{7}',
        'b' => '\u{8}',
        't' | '\t' => '\t',
        'n' => '\n',
        'v' => '\u{b}',
        'f' => '\u{c}',
        'r' => '\r',
        'e' => '\u{1b}',
        ' ' => ' ',
        '"' => '"',
        '/' => '/',
        '\\' => '\\',
        'N' => '\u{85}',
        '_' => '\u{a0}',
        'L' => '\u{2028}',
        'P' => '\u{2029}',
        _ => return None,
    })
}

/// The quote of a quoted YAML scalar still open at the end of `text`, one
/// front matter line without its ending, which starts inside a scalar quoted
/// with `quote` when one is given and inside `flow` flow collections, which
/// it leaves as deep as the line leaves them.
///
/// A quote opens a scalar only where one may start: at the start of the
/// line, after a `- ` or `? ` indicator, after a `:` followed by a blank or,
/// in a flow collection, after a quoted scalar or nested collection, or in a
/// flow collection after its `[`, `{` or a `,`, and after a node's anchor
/// (`&name`) or tag (`!tag`, `!!str`, `!<tag:…>`) in any of those places.
/// Elsewhere a quote is a character of a plain scalar, as in `it's`. Inside
/// double quotes a backslash escapes the next character, and inside single
/// quotes `''` is a quote; a `#` after a blank outside quotes starts a
/// comment.
fn open_quote(text: &str, quote: Option<char>, flow: &mut usize) -> Option<char> {
    let mut quote = quote;
    let mut may_start = quote.is_none();
    // Whether the node before is quoted or a flow collection, so a `:` in a
    // flow collection needs no blank after it.
    let mut is_after_json = false;
    let mut is_escaped = false;
    let mut is_after_blank = true;
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if let Some(open) = quote {
            if is_escaped {
                is_escaped = false;
            } else if open == '"' && character == '\\' {
                is_escaped = true;
            } else if character == open && open == '\'' && characters.peek() == Some(&'\'') {
                characters.next();
            } else if character == open {
                quote = None;
                may_start = false;
                is_after_json = true;
            }
            is_after_blank = false;
            continue;
        }
        let is_blank_next = characters
            .peek()
            .is_none_or(|next| matches!(next, ' ' | '\t'));
        match character {
            ' ' | '\t' => {
                is_after_blank = true;
                continue;
            }
            '#' if is_after_blank => return None,
            '"' | '\'' if may_start => quote = Some(character),
            // A node's properties leave the scalar after them to start.
            '&' | '!' if may_start => skip_property(character, &mut characters, *flow > 0),
            '-' | '?' if may_start && is_blank_next => {}
            ':' if is_blank_next || (*flow > 0 && is_after_json) => may_start = true,
            '[' | '{' if may_start => *flow = flow.saturating_add(1),
            ',' if *flow > 0 => may_start = true,
            ']' | '}' if *flow > 0 => {
                *flow = flow.saturating_sub(1);
                may_start = false;
            }
            _ => may_start = false,
        }
        is_after_json = matches!(character, ']' | '}');
        is_after_blank = false;
    }
    quote
}

/// Skip the rest of a node's anchor or tag, whose first character
/// `indicator`, a `&` or `!`, was just read: a verbatim `!<…>` through its
/// `>`, then up to the next blank, or in a flow collection the next `,`,
/// `[`, `]`, `{` or `}`, which no anchor or tag holds.
fn skip_property(
    indicator: char,
    characters: &mut std::iter::Peekable<std::str::Chars<'_>>,
    is_in_flow: bool,
) {
    if indicator == '!' && characters.next_if_eq(&'<').is_some() {
        while characters.next().is_some_and(|character| character != '>') {}
    }
    while characters
        .next_if(|next| {
            !matches!(next, ' ' | '\t')
                && !(is_in_flow && matches!(next, ',' | '[' | ']' | '{' | '}'))
        })
        .is_some()
    {}
}

/// `value` without the anchor and tag properties it may start with, each
/// followed by blanks, as `&name !!seq [a, b]` is the list `[a, b]`.
fn without_properties(value: &str) -> &str {
    let mut rest = value;
    while rest.starts_with(['&', '!']) {
        let end = rest.find([' ', '\t']).unwrap_or(rest.len());
        rest = rest
            .get(end..)
            .unwrap_or_default()
            .trim_start_matches([' ', '\t']);
    }
    rest
}

/// The value a front matter line gives, after any `- ` item indicators and
/// up to one `key:`, without its anchor and tag.
fn value_of(trimmed: &str) -> &str {
    let mut rest = trimmed;
    while let Some(item) = rest.strip_prefix("- ").or_else(|| rest.strip_prefix("-\t")) {
        rest = item.trim_start();
    }
    without_properties(split_mapping(rest).map_or(rest, |(_, value)| value).trim())
}

/// `text` around its first mapping value indicator: a `:` that a space, a
/// tab or the end of `text` follows, so `a:b` is a plain scalar, not a key.
/// A quoted key, after any anchor and tag, is read to its closing quote
/// first, so a `: ` inside it is its text, and the `:` after it needs no
/// blank after it, as in `"a":b`; a line whose quoted scalar does not close
/// on it holds no key.
fn split_mapping(text: &str) -> Option<(&str, &str)> {
    let key = without_properties(text.trim_start_matches([' ', '\t']));
    let quoted = quoted_length(key)?;
    let start = text.len().saturating_sub(key.len()).saturating_add(quoted);
    let at = text.match_indices(':').map(|(at, _)| at).find(|at| {
        *at >= start
            && is_value_indicator(
                (quoted > 0).then(|| text.get(start..*at)).flatten(),
                text.as_bytes().get(at.saturating_add(1)),
            )
    })?;
    Some((text.get(..at)?, text.get(at.saturating_add(1)..)?))
}

/// Whether a `:` is a mapping value indicator: `next`, the byte after it, is
/// a blank or there is none, or `gap`, the text between a quoted key and it,
/// holds only blanks.
fn is_value_indicator(gap: Option<&str>, next: Option<&u8>) -> bool {
    gap.is_some_and(|gap| gap.trim_matches([' ', '\t']).is_empty())
        || matches!(next, None | Some(b' ' | b'\t'))
}

/// The bytes of the quoted scalar `text` starts with, through its closing
/// quote: inside double quotes a backslash escapes the next character, and
/// inside single quotes `''` is a quote. `Some(0)` when `text` starts with no
/// quote, `None` when its quote does not close.
fn quoted_length(text: &str) -> Option<usize> {
    let Some(quote @ (b'"' | b'\'')) = text.bytes().next() else {
        return Some(0);
    };
    let mut bytes = text.bytes().enumerate().skip(1).peekable();
    while let Some((index, byte)) = bytes.next() {
        if quote == b'"' && byte == b'\\' {
            let _escaped = bytes.next();
        } else if byte == quote {
            if quote == b'\'' && bytes.next_if(|(_, next)| *next == quote).is_some() {
                continue;
            }
            return Some(index.saturating_add(1));
        }
    }
    None
}

/// Whether a trimmed front matter line is an item of a block list.
fn is_item(trimmed: &str) -> bool {
    trimmed == "-" || trimmed.starts_with("- ") || trimmed.starts_with("-\t")
}

/// `line` up to a YAML comment: a `#` outside quotes at its start or after a
/// space or tab.
///
/// A node may start at the start of `line`, after a node's anchor or tag, after
/// a `- ` or `? ` indicator where a node may start, after a `:` followed by a
/// blank or, in a flow collection, after a quoted scalar or nested
/// collection, and in a flow collection after its `[`, `{` or a `,`. Blanks
/// keep that place, but the first character of a plain scalar ends it, so the
/// blanks inside `a !<x` start no node. Only where a node may start does a
/// quote open a scalar, so the `'` of a word `it's` opens none, and does a
/// `&` or `!` begin an anchor or tag, which is skipped whole, so no `'` or
/// `#` inside `!x'y`, `!-'y` or `&a:b'c` opens a quote or a comment. Inside
/// double quotes a backslash escapes the next character; inside single
/// quotes `''` is a quote.
fn without_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut at_node_start = true;
    let mut is_after_blank = true;
    // Whether the node before is quoted or a flow collection, so a `:` in a
    // flow collection needs no blank after it.
    let mut is_after_json = false;
    let mut flow = 0_usize;
    let mut characters = line.chars().peekable();
    while let Some(character) = characters.next() {
        if let Some(open) = quote {
            if open == '"' && character == '\\' {
                let _escaped = characters.next();
            } else if character == open && !(open == '\'' && characters.next_if_eq(&'\'').is_some())
            {
                quote = None;
                is_after_json = true;
            }
            is_after_blank = false;
            continue;
        }
        let is_blank_next = characters
            .peek()
            .is_none_or(|next| matches!(next, ' ' | '\t'));
        match character {
            ' ' | '\t' => {
                is_after_blank = true;
                continue;
            }
            '#' if is_after_blank => {
                // The comment is this `#` and every character after it.
                let comment = characters
                    .map(char::len_utf8)
                    .fold(character.len_utf8(), usize::saturating_add);
                return line
                    .get(..line.len().saturating_sub(comment))
                    .unwrap_or(line);
            }
            '"' | '\'' if at_node_start => quote = Some(character),
            // A node's properties leave the node after them to start.
            '&' | '!' if at_node_start => skip_property(character, &mut characters, flow > 0),
            '-' | '?' if at_node_start && is_blank_next => {}
            ':' if is_blank_next || (flow > 0 && is_after_json) => at_node_start = true,
            '[' | '{' if at_node_start => flow = flow.saturating_add(1),
            ',' if flow > 0 => at_node_start = true,
            ']' | '}' if flow > 0 => {
                flow = flow.saturating_sub(1);
                at_node_start = false;
            }
            _ => at_node_start = false,
        }
        is_after_json = matches!(character, ']' | '}');
        is_after_blank = false;
    }
    line
}

/// Whether a YAML value is a block scalar indicator: `|` or `>` with optional
/// chomping and indentation indicators.
fn is_block_scalar(value: &str) -> bool {
    value.strip_prefix(['|', '>']).is_some_and(|rest| {
        rest.trim()
            .bytes()
            .all(|byte| matches!(byte, b'+' | b'-' | b'0'..=b'9'))
    })
}

/// Whether a YAML value written after its key or `- ` indicator is a plain
/// scalar, which lines indented deeper than that key or item go on with.
fn is_plain(value: &str) -> bool {
    !value.is_empty() && !value.starts_with(['"', '\'', '[', '{', '|', '>'])
}

/// The columns of the spaces and tabs a line starts with.
fn indent(line: &str) -> usize {
    line.bytes()
        .take_while(|byte| matches!(byte, b' ' | b'\t'))
        .count()
}

/// Where a front matter line is.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Place {
    /// In the mapping, between values.
    #[default]
    Outside,
    /// In the block list of `- item` lines under `tags:`.
    Block,
    /// In the flow list under `tags:`, whose closing `]` is still to come.
    Flow,
    /// In a block scalar, or a plain scalar that may go on: blank lines and
    /// lines indented deeper than `parent` columns are its text, whatever
    /// they hold, so no quote or flow collection opens there. It is an item
    /// of the `tags` block list or any other value.
    Scalar { parent: usize, is_item: bool },
    /// In a scalar quoted with `quote` that an earlier line left open: every
    /// line up to its closing quote is its text, whatever it holds. It is an
    /// item of the `tags` block list or any other value, inside `flow` flow
    /// collections of that value.
    Quoted {
        quote: char,
        is_item: bool,
        flow: usize,
    },
    /// Inside `flow` flow collections of a value other than the `tags` flow
    /// list that an earlier line left open: every line up to the closing
    /// bracket or brace is their text, whatever it holds. The value is an
    /// item of the `tags` block list or any other value.
    Nested { flow: usize, is_item: bool },
}

impl Place {
    /// Where the next line is after one that leaves a value of the `tags`
    /// block list or of another key inside `flow` flow collections, and
    /// inside the quoted scalar `quote` when one is open.
    fn in_value(quote: Option<char>, flow: usize, is_item: bool) -> Option<Place> {
        match quote {
            Some(quote) => Some(Place::Quoted {
                quote,
                is_item,
                flow,
            }),
            None if flow > 0 => Some(Place::Nested { flow, is_item }),
            None => None,
        }
    }

    /// Where the next line is after one that ends a value of the `tags`
    /// block list or of another key.
    fn after_value(is_item: bool) -> Place {
        if is_item {
            Place::Block
        } else {
            Place::Outside
        }
    }

    /// Where the next line is after one whose value, written after a key or
    /// item indented `parent` columns, is `value`: inside it when it is a
    /// block scalar, or a plain scalar that later lines may go on with.
    fn after(value: &str, parent: usize, is_item: bool) -> Place {
        if is_plain(value) || is_block_scalar(value) {
            Place::Scalar { parent, is_item }
        } else {
            Place::after_value(is_item)
        }
    }

    /// Where the next line is when `content` is text of a value an earlier
    /// line left open: a quoted scalar, a flow collection, or a block or
    /// plain scalar. `None` when the line is read on its own.
    fn holding(self, content: &str) -> Option<Place> {
        let (quote, mut flow, is_item) = match self {
            Place::Quoted {
                quote,
                is_item,
                flow,
            } => (Some(quote), flow, is_item),
            Place::Nested { flow, is_item } => (None, flow, is_item),
            Place::Scalar { parent, .. } => {
                let is_text = content.trim().is_empty() || indent(content) > parent;
                return is_text.then_some(self);
            }
            _ => return None,
        };
        let quote = open_quote(content, quote, &mut flow);
        Some(Place::in_value(quote, flow, is_item).unwrap_or(Place::after_value(is_item)))
    }

    /// Where a line that no value holds is read: after the scalar an earlier
    /// line left open, or where it is.
    fn resumed(self) -> Place {
        if let Place::Scalar { is_item, .. } = self {
            Place::after_value(is_item)
        } else {
            self
        }
    }
}

/// Where the next line is after `content`, a line of the `tags` block list
/// leaving open the quote and `flow` flow collections [`open_quote`] found,
/// and the item's scalar when it names one. `None` when the line is no item
/// and so ends the list; a blank line, a comment line or an empty `-` item
/// keeps it going.
fn block_item(
    content: &str,
    quote: Option<char>,
    flow: usize,
) -> Option<(Place, Option<std::borrow::Cow<'_, str>>)> {
    let trimmed = without_comment(content).trim();
    if trimmed.is_empty() || trimmed == "-" {
        return Some((Place::Block, None));
    }
    let item = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("-\t"))?;
    let item = without_properties(item.trim());
    Some(match Place::in_value(quote, flow, true) {
        Some(place) => (place, None),
        None => (Place::after(item, indent(content), true), scalar(item)),
    })
}

/// The state of a front matter header as its lines stream past: where the
/// line is, the flow list item being read, the indentation of the root
/// mapping's keys, and the `tags` block list item an earlier line named.
#[derive(Default)]
struct Header {
    place: Place,
    flow: Flow,
    /// The columns the first key is indented, which every key of the root
    /// mapping shares.
    root: Option<usize>,
    /// The scalar of the `tags` block list item on an earlier line, a tag
    /// once the item ends. A plain item that goes on over a deeper line
    /// holds a blank there, so it names no tag.
    pending: Option<String>,
    /// The columns of the key on the last line read, other than blank and
    /// comment lines, when its value is empty there: a plain scalar starting
    /// on the next line belongs to that key, and goes on over the lines
    /// indented deeper than the key, not deeper than its own first line.
    owner: Option<usize>,
}

impl Header {
    /// Read one front matter line.
    ///
    /// Only a `tags:` or `tag:` key of the root mapping, indented as its
    /// first key is, names the tags; a key indented under another, inside a
    /// block or plain scalar, inside a quoted scalar or inside a flow
    /// collection that spans lines is that value's text. A block list keeps
    /// going across blank lines, comment lines and empty `-` items, and a
    /// flow list across lines until its `]`.
    fn line(&mut self, line: &str, tags: &mut Tags) {
        let content = crate::lines::without_ending(line);
        if self.place == Place::Flow {
            if self.flow.text(content, tags) {
                self.place = Place::Outside;
            }
            return;
        }
        if let Some(place) = self.place.holding(content) {
            if !without_comment(content).trim().is_empty() {
                self.pending = None;
            }
            self.place = place;
            return;
        }
        if let Some(item) = self.pending.take()
            && tags.add(&item)
        {
            // The item filled the list: nothing after it is parsed or copied.
            return;
        }
        self.place = self.place.resumed();
        let text = without_comment(content);
        let trimmed = text.trim();
        let mut flow = 0_usize;
        let quote = open_quote(content, None, &mut flow);
        if self.place == Place::Block {
            if let Some((place, item)) = block_item(content, quote, flow) {
                self.place = place;
                self.pending = item.map(std::borrow::Cow::into_owned);
                return;
            }
            self.place = Place::Outside;
        }
        if !trimmed.is_empty() {
            self.mapping_line(content, text, quote, flow, tags);
        }
    }

    fn mapping_line(
        &mut self,
        content: &str,
        text: &str,
        quote: Option<char>,
        flow: usize,
        tags: &mut Tags,
    ) {
        let trimmed = text.trim();
        let depth = indent(content);
        let key = (!is_item(trimmed)).then(|| split_mapping(text)).flatten();
        let value = value_of(trimmed);
        let owner = std::mem::replace(
            &mut self.owner,
            key.filter(|_| value.is_empty()).map(|_| depth),
        );
        // The first key sets the root mapping's indentation.
        let root = key.map(|_| *self.root.get_or_insert(depth));
        let tags_value = tag_key_value(key, root == Some(depth));
        let raw = raw_value(content);
        if tags_value.is_some() && raw.starts_with('[') {
            self.flow = Flow::default();
            if !self.flow.text(raw, tags) {
                self.place = Place::Flow;
            }
            return;
        }
        if let Some(place) = Place::in_value(quote, flow, false) {
            self.place = place;
            return;
        }
        if tags_value == Some("") {
            self.place = Place::Block;
            return;
        }
        if let Some(items) = tags_value {
            // Each comma-separated item is read as `scalar` reads it.
            for item in items.split(',').filter_map(scalar) {
                if tags.add(&item) {
                    break;
                }
            }
        }
        let parent = scalar_parent(owner, depth, key.is_none() && !is_item(trimmed));
        self.place = Place::after(value, parent, false);
    }

    /// `tags` with the tag of the block list item the last line named, which
    /// the end of the front matter ends.
    fn finish(self, mut tags: Tags) -> Tags {
        if let Some(item) = self.pending {
            tags.add(&item);
        }
        tags
    }
}

/// The value of `key`, a line's name and value around its `:`, when it is
/// the `tags:` or `tag:` key and `is_root`, without its anchor and tag.
fn tag_key_value<'a>(key: Option<(&str, &'a str)>, is_root: bool) -> Option<&'a str> {
    let (name, value) = key.filter(|_| is_root)?;
    let name = name.trim();
    (name.eq_ignore_ascii_case("tags") || name.eq_ignore_ascii_case("tag"))
        .then(|| without_properties(value.trim()))
}

/// The raw value of the front matter line `content` after its first `:`
/// and the value's anchor and tag, where a flow list starts: the flow list
/// reads its own comments and quotes.
fn raw_value(content: &str) -> &str {
    split_mapping(content).map_or("", |(_, raw)| {
        without_properties(raw.trim_start_matches([' ', '\t']))
    })
}

/// The columns a block or plain scalar on a line indented `depth` columns
/// goes on under: its key's, which for a scalar that starts on its own line
/// below the key, `is_bare`, is the indentation of `owner`, that key.
fn scalar_parent(owner: Option<usize>, depth: usize, is_bare: bool) -> usize {
    owner
        .filter(|owner| is_bare && *owner < depth)
        .unwrap_or(depth)
}

/// One item of a flow list as it streams past, across lines.
///
/// An item ends at a `,` or the list's `]` outside quotes and nested
/// collections; inside a nested collection, which is never a tag, quoted
/// scalars are still followed, so a `]` or `,` quoted there ends nothing. A
/// value indicator `:`, which after a quoted scalar or nested collection
/// needs no blank after it, as in `{"k":"v"}`, makes the item a mapping that
/// is never a tag and lets a quoted value start after it. A node's anchor or
/// tag before an item is not its text. A quoted item is read
/// without its quotes, with `''` in single quotes standing for `'` and a
/// YAML escape in double quotes decoded, so
/// `"a\u0062"` is `ab`; an escape YAML does not define, text after its
/// closing quote, a nested `[…]` or `{…}`, or a break inside the item, which
/// YAML folds to a space, leaves no tag. Only characters a tag may hold are
/// kept, so an item that cannot be a tag stops growing, and once the item
/// that fills the list of tags ends, nothing more of the list is read.
#[derive(Default)]
struct Flow {
    /// Whether the list's opening `[` has passed.
    is_open: bool,
    item: String,
    /// The quote character of an open quoted item.
    quote: Option<char>,
    /// The escape being read in double quotes.
    escape: Option<Escape>,
    /// Whether a backslash ended the previous line inside double quotes, so
    /// the blanks this line starts with are not text.
    skips_blanks: bool,
    /// Brackets and braces open inside the list.
    nesting: usize,
    /// Inside a nested collection: the quote of an open quoted scalar,
    /// whether a backslash in double quotes escapes the next character,
    /// whether a quoted scalar may start at the next character, and whether
    /// the node before is quoted or a collection, so a `:` needs no blank.
    nested_quote: Option<char>,
    is_nested_escaped: bool,
    nested_may_start: bool,
    is_nested_after_json: bool,
    /// Whether a `:` made the item a mapping whose value may start next.
    is_value_next: bool,
    /// Whether any character of the item has been read outside quotes, so
    /// a quote no longer opens it even when it kept no text, as after the
    /// `.` of `.'foo`.
    has_text: bool,
    /// Whether the item's closing quote has passed.
    is_closed: bool,
    /// Whether a blank follows the item's text, so more text spoils it.
    is_blank_after: bool,
    /// Whether the item can no longer be a tag.
    is_spoiled: bool,
}

impl Flow {
    /// Read `text`, one line of the list from its opening `[` or a later
    /// whole line; whether the list's closing `]` was in it or the list of
    /// tags is full, so the rest of the list need not be read. A `#` at the
    /// start of a line or after a blank starts a comment.
    fn text(&mut self, text: &str, tags: &mut Tags) -> bool {
        let mut is_after_blank = true;
        let mut characters = text.chars().peekable();
        while let Some(character) = characters.next() {
            if self.quote.is_some() && self.skips_blanks {
                if matches!(character, ' ' | '\t') {
                    continue;
                }
                self.skips_blanks = false;
            }
            if let Some(escape) = self.escape {
                match escape.read(character) {
                    Step::Open(next) => self.escape = Some(next),
                    Step::Done(decoded) => {
                        self.escape = None;
                        self.push(decoded);
                    }
                    Step::Invalid => {
                        self.escape = None;
                        self.is_spoiled = true;
                    }
                }
                is_after_blank = false;
                continue;
            }
            match self.quote {
                Some('"') if character == '\\' => self.escape = Some(Escape::Backslash),
                Some('\'') if character == '\'' && characters.peek() == Some(&'\'') => {
                    characters.next();
                    self.push('\'');
                }
                Some(quote) if character == quote => {
                    self.quote = None;
                    self.is_closed = true;
                }
                Some(_) => self.push(character),
                None if self.nesting > 0 => {
                    if self.nested(character, &mut characters, is_after_blank) {
                        break;
                    }
                }
                None if character == '#' && is_after_blank => break,
                None => {
                    if self.unquoted(character, &mut characters, tags) {
                        return true;
                    }
                }
            }
            is_after_blank = matches!(character, ' ' | '\t');
        }
        // An escaped line break inside a nested quoted scalar escapes
        // nothing on the next line.
        self.is_nested_escaped = false;
        match self.escape.take() {
            // An escaped line break joins the lines without a space.
            Some(Escape::Backslash) => self.skips_blanks = true,
            // A hex escape cut by the line break is not YAML.
            Some(Escape::Hex { .. }) => self.is_spoiled = true,
            // A line break inside an item folds into a space.
            None => self.blank(),
        }
        false
    }

    /// Read `character` outside quotes and nested collections, where it is
    /// not a comment's `#`; whether the list's closing `]` ended the list,
    /// or a `,` ended an item that filled the list of tags.
    fn unquoted(
        &mut self,
        character: char,
        characters: &mut std::iter::Peekable<std::str::Chars<'_>>,
        tags: &mut Tags,
    ) -> bool {
        debug_assert!(self.quote.is_none(), "a quoted item reads its own text");
        debug_assert_eq!(self.nesting, 0, "a nested collection reads its own");
        let is_start = (!self.has_text && !self.is_closed) || self.is_value_next;
        let is_blank_next = characters
            .peek()
            .is_none_or(|next| matches!(next, ' ' | '\t'));
        match character {
            '[' if !self.is_open => self.is_open = true,
            '"' | '\'' if is_start => {
                self.quote = Some(character);
                self.is_value_next = false;
            }
            '&' | '!' if is_start => skip_property(character, characters, true),
            ':' if is_blank_next || self.is_closed => {
                // The item is a mapping, never a tag.
                self.is_spoiled = true;
                self.is_value_next = true;
            }
            '[' | '{' => {
                self.nesting = self.nesting.saturating_add(1);
                self.nested_may_start = true;
                self.is_nested_after_json = false;
                self.is_spoiled = true;
                self.is_value_next = false;
                self.has_text = true;
            }
            ']' => {
                self.finish(tags);
                return true;
            }
            ',' => return self.finish(tags),
            ' ' | '\t' => self.blank(),
            _ => {
                self.is_spoiled |= self.is_closed;
                self.is_value_next = false;
                self.push(character);
            }
        }
        false
    }

    /// Add one character of the item's text.
    fn push(&mut self, character: char) {
        if matches!(character, ' ' | '\t') {
            self.blank();
            return;
        }
        self.has_text = true;
        if self.is_blank_after || !(is_tag_character(character) || character == '#') {
            self.is_spoiled = true;
        }
        if !self.is_spoiled {
            self.item.push(character);
        }
    }

    /// Read `character` inside a nested collection, whose quoted scalars are
    /// followed so that only its own closing bracket or brace ends it;
    /// whether a comment starts there.
    fn nested(
        &mut self,
        character: char,
        characters: &mut std::iter::Peekable<std::str::Chars<'_>>,
        is_after_blank: bool,
    ) -> bool {
        if let Some(quote) = self.nested_quote {
            if self.is_nested_escaped {
                self.is_nested_escaped = false;
            } else if quote == '"' && character == '\\' {
                self.is_nested_escaped = true;
            } else if character == quote {
                // In single quotes `''` stands for a quote and closes nothing.
                let is_doubled = quote == '\'' && characters.next_if_eq(&'\'').is_some();
                if !is_doubled {
                    self.nested_quote = None;
                    self.nested_may_start = false;
                    self.is_nested_after_json = true;
                }
            }
            return false;
        }
        let is_blank_next = characters
            .peek()
            .is_none_or(|next| matches!(next, ' ' | '\t'));
        match character {
            '#' if is_after_blank => return true,
            '"' | '\'' if self.nested_may_start => self.nested_quote = Some(character),
            '&' | '!' if self.nested_may_start => skip_property(character, characters, true),
            '[' | '{' => {
                self.nesting = self.nesting.saturating_add(1);
                self.nested_may_start = true;
            }
            ']' | '}' => {
                self.nesting = self.nesting.saturating_sub(1);
                self.nested_may_start = false;
            }
            ',' => self.nested_may_start = true,
            ':' | '?' if is_blank_next => self.nested_may_start = true,
            // After a quoted key or a collection, a `:` needs no blank.
            ':' if self.is_nested_after_json => self.nested_may_start = true,
            ' ' | '\t' => return false,
            _ => self.nested_may_start = false,
        }
        self.is_nested_after_json = matches!(character, ']' | '}');
        false
    }

    /// A blank after the item's text, which more text would follow.
    fn blank(&mut self) {
        if self.has_text || self.is_closed {
            self.is_blank_after = true;
        }
    }

    /// End the item, keeping its tag; whether the list of tags is now full.
    fn finish(&mut self, tags: &mut Tags) -> bool {
        if !self.is_spoiled && self.quote.is_none() {
            tags.add(&self.item);
        }
        self.item.clear();
        self.quote = None;
        self.escape = None;
        self.skips_blanks = false;
        self.is_closed = false;
        self.is_blank_after = false;
        self.is_spoiled = false;
        self.is_value_next = false;
        self.has_text = false;
        tags.is_full()
    }
}

/// The `tags:` of the front matter and the byte where the body starts after
/// its closing delimiter, found as [`crate::frontmatter`] finds it; `None`
/// without front matter, since an unclosed block is not front matter. A full
/// tag list stops collecting but not the search for the closing delimiter,
/// so front matter is never read as prose. Each line is read as it streams
/// past, so a list of any length holds no more than [`NOTE_TAG_LIMIT`] tags.
fn of_front_matter(source: &str) -> Option<(Tags, usize)> {
    let mut lines = crate::lines::of(source);
    let first = lines
        .next()
        .filter(|line| crate::frontmatter::is_opener(line))?;
    let mut tags = Tags::default();
    let mut header = Header::default();
    let mut offset = first.len();
    for line in lines {
        offset = offset.saturating_add(line.len());
        if crate::frontmatter::is_closer(line) {
            return Some((header.finish(tags), offset));
        }
        if !tags.is_full() {
            header.line(line, &mut tags);
        }
    }
    None
}

/// The `#tag` words of Markdown prose outside fenced and inline code, stopping
/// at the tag that fills the list. Each paragraph's lines are found one at a
/// time as the scan reaches them, so nothing after that tag is read, not even
/// the rest of its paragraph, unless inline code before it looks ahead for
/// its closer.
fn of_prose(body: &str, tags: &mut Tags) {
    let mut stretches = super::prose::body_stretches(body, crate::Format::Markdown);
    loop {
        let (rest, first) = stretches.open();
        let Some(first) = first else {
            return;
        };
        if first.role != super::prose::Role::Text {
            stretches = rest;
            continue;
        }
        let mut code = super::prose::CodeSpans::growing(body, first, rest);
        let mut start = 0_usize;
        loop {
            let (next, line) = code.line(start);
            let Some(line) = line else {
                code = next;
                break;
            };
            let (next, is_full) = of_line(crate::lines::without_ending(line), start, next, tags);
            code = next;
            if is_full {
                return;
            }
            start = start.saturating_add(line.len());
        }
        let Some(rest) = code.into_rest() else {
            return;
        };
        stretches = rest;
    }
}

/// The `#tag` words of one prose line, which starts at byte `start` of the
/// paragraph whose inline code `code` finds, outside that code; whether the
/// list of tags is now full, and the code spans after the line. Inline code
/// is only looked for as far as the scan reaches, and asked about only at a
/// `#` that starts a word: a span ends with a backtick, so the character
/// before a `#` right after one is that backtick, as written.
fn of_line<'a>(
    line: &str,
    start: usize,
    code: Box<super::prose::CodeSpans<'a>>,
    tags: &mut Tags,
) -> (Box<super::prose::CodeSpans<'a>>, bool) {
    let mut code = code;
    let mut previous: Option<char> = None;
    let mut resume_at = 0_usize;
    for (index, character) in line.char_indices() {
        if index < resume_at {
            continue;
        }
        let is_word_start = previous.is_none_or(|before| before.is_whitespace() || before == '(');
        previous = Some(character);
        if character != '#' || !is_word_start {
            continue;
        }
        let (next, span) = code.at(start.saturating_add(index));
        code = next;
        if let Some(span) = span {
            previous = Some('`');
            resume_at = span.end.saturating_sub(start);
            continue;
        }
        let rest = line.get(index.saturating_add(1)..).unwrap_or_default();
        let length = rest
            .char_indices()
            .find(|(_, next)| !is_tag_character(*next))
            .map_or(rest.len(), |(position, _)| position);
        if tags.add(rest.get(..length).unwrap_or_default()) {
            return (code, true);
        }
        resume_at = index.saturating_add(1).saturating_add(length);
    }
    (code, false)
}

/// The tags of an AsciiDoc `:tags:` attribute entry, stopping at the tag that
/// fills the list.
fn of_attribute(source: &str, tags: &mut Tags) {
    for line in crate::lines::of(source) {
        if let Some(value) = crate::lines::without_ending(line)
            .trim()
            .strip_prefix(":tags:")
        {
            let value = value.trim();
            let items = value
                .strip_prefix('[')
                .and_then(|inner| inner.strip_suffix(']'))
                .unwrap_or(value);
            if of_items(items, tags) {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_labels_come_from_front_matter_and_prose_but_not_code() {
        let source = "---\ntitle: T\ntags: [Garden, \"spring\"]\naliases:\n  - other\n---\n# Heading #plan\nSow #beans and #Beans, not #123, not a#b, see https://x.y/#frag.\n`#code` (#paren) #deep/nested\n```\n#fenced\n```\n";
        assert_eq!(
            of_source(source, crate::Format::Markdown),
            vec!["garden", "spring", "plan", "beans", "paren", "deep/nested"]
        );
        let listed = "---\ntags:\n  - one\n  - two\nother: x\n---\nbody #three\n";
        assert_eq!(
            of_source(listed, crate::Format::Markdown),
            vec!["one", "two", "three"]
        );
        let unclosed = "---\ntags: [lost]\nbody #kept\n";
        assert_eq!(of_source(unclosed, crate::Format::Markdown), vec!["kept"]);
    }

    #[test]
    fn asciidoc_labels_come_only_from_the_attribute() {
        let source = "= Title\n:tags: Alpha, beta\n\nText #not-a-tag\n";
        assert_eq!(
            of_source(source, crate::Format::AsciiDoc),
            vec!["alpha", "beta"]
        );
    }

    /// A note listing `count` tags in front matter, as a flow list or a block
    /// list, then a title holding `#launch` and a prose tag.
    fn listing(count: usize, is_flow: bool) -> String {
        let names: Vec<String> = (0..count).map(|index| format!("t{index}")).collect();
        let list = if is_flow {
            format!("tags: [{}]\n", names.join(", "))
        } else {
            format!(
                "tags:\n{}",
                names
                    .iter()
                    .map(|name| format!("  - {name}\n"))
                    .collect::<String>()
            )
        };
        format!("---\n{list}title: Notes on #launch\n---\nbody #prose\n")
    }

    #[test]
    fn a_full_front_matter_list_keeps_its_first_tags_and_the_body_offset() {
        for is_flow in [true, false] {
            for count in [255, 256, 257, 2_000] {
                let mut expected: Vec<String> = (0..count.min(NOTE_TAG_LIMIT))
                    .map(|index| format!("t{index}"))
                    .collect();
                if count < NOTE_TAG_LIMIT {
                    expected.push("prose".to_owned());
                }
                let tags = of_source(&listing(count, is_flow), crate::Format::Markdown);
                assert_eq!(tags, expected, "{count} tags, flow list: {is_flow}");
            }
        }
    }

    #[test]
    fn repeats_do_not_use_up_the_limit() {
        let mut source = "---\ntags:\n".to_owned();
        for _ in 0..NOTE_TAG_LIMIT * 2 {
            source.push_str("  - same\n");
        }
        source.push_str("  - other\n---\n#same #more\n");
        assert_eq!(
            of_source(&source, crate::Format::Markdown),
            vec!["same", "other", "more"]
        );
    }

    #[test]
    fn an_unclosed_front_matter_listing_many_tags_is_prose() {
        let source = listing(300, false).replacen("\n---\nbody", "\nbody", 1);
        assert_eq!(
            of_source(&source, crate::Format::Markdown),
            vec!["launch", "prose"]
        );
    }

    #[test]
    fn front_matter_closes_only_at_a_column_zero_delimiter() {
        let source = "---\nnotes: |\n  a scalar line\n  ---\n  #not-prose\n  ...\ntags: [kept]\n---\nbody #prose\n";
        assert_eq!(
            of_source(source, crate::Format::Markdown),
            vec!["kept", "prose"]
        );
        let blanks = "---\r\ntags: [a]\r\n--- \t\r\nbody #b\r\n";
        assert_eq!(of_source(blanks, crate::Format::Markdown), vec!["a", "b"]);
        let no_break = "---\ntags: [a]\n---\u{a0}\n#hidden\n---\nbody #b\n";
        assert_eq!(of_source(no_break, crate::Format::Markdown), vec!["a", "b"]);
        let bare = "---\rtags: [a]\r---\rbody #b\r";
        assert_eq!(of_source(bare, crate::Format::Markdown), vec!["a", "b"]);
    }

    #[test]
    fn only_a_top_level_tags_key_outside_block_scalars_names_tags() {
        let scalar = "---\nnotes: |\n  tags: phantom\n  tags: [phantom2]\ntags: [real]\n---\n";
        assert_eq!(of_source(scalar, crate::Format::Markdown), vec!["real"]);
        let nested = "---\nmeta:\n  tags: [phantom]\n  tag: phantom2\ntags:\n  - real\n---\n";
        assert_eq!(of_source(nested, crate::Format::Markdown), vec!["real"]);
        let item_scalar = "---\ntags:\n  - |\n    - phantom\n  - real\n---\n";
        assert_eq!(
            of_source(item_scalar, crate::Format::Markdown),
            vec!["real"]
        );
        // Enough phantom entries to fill the list cannot displace real tags.
        let mut many = "---\nnotes: >-\n".to_owned();
        for index in 0..NOTE_TAG_LIMIT {
            many.push_str(&format!("  tags: [p{index}]\n"));
        }
        many.push_str("tags: [real]\n---\n");
        assert_eq!(of_source(&many, crate::Format::Markdown), vec!["real"]);
    }

    #[test]
    fn a_block_list_runs_past_blank_comment_and_empty_items() {
        let source = "---\ntags:\n  - one # first\n\n  # a comment\n  -\n  - \"two\"  # second\n  - 'th#ree'\nother: x\n  - not-listed\n---\n";
        assert_eq!(
            of_source(source, crate::Format::Markdown),
            vec!["one", "two"]
        );
        let inline = "---\ntags: one, two # trailing\n---\n";
        assert_eq!(
            of_source(inline, crate::Format::Markdown),
            vec!["one", "two"]
        );
    }

    #[test]
    fn a_flow_list_streams_across_lines_to_its_bracket() {
        let source =
            "---\ntags: [one, # comment\n  two,\n\n  'three'\n  ]\nother: [x]\n---\nbody #four\n";
        assert_eq!(
            of_source(source, crate::Format::Markdown),
            vec!["one", "two", "three", "four"]
        );
    }

    #[test]
    fn flow_list_items_respect_quotes_escapes_and_folding() {
        let quoted = "---\ntags: [\"a]b\", keep, 'x,y', \"c#d\", 'it''s', \"e\\\"f\", ok]\n---\n";
        assert_eq!(
            of_source(quoted, crate::Format::Markdown),
            vec!["keep", "ok"]
        );
        // A plain item folded across a line break is one item with a space.
        let folded = "---\ntags: [one\n  two, three, [nested, list], {a: b}, \"q\" x, last]\n---\n";
        assert_eq!(
            of_source(folded, crate::Format::Markdown),
            vec!["three", "last"]
        );
        let spanning = "---\ntags: [\"multi\n  line\", 'a\n\n  b', solo]\n---\n";
        assert_eq!(of_source(spanning, crate::Format::Markdown), vec!["solo"]);
    }

    #[test]
    fn a_tag_that_fills_the_list_ends_the_scan() {
        let names: Vec<String> = (0..NOTE_TAG_LIMIT)
            .map(|index| format!("p{index}"))
            .collect();
        let prose: String = names.iter().map(|name| format!("#{name} ")).collect();
        let source = format!("{prose}#late\n#later\n");
        assert_eq!(of_source(&source, crate::Format::Markdown), names);
        let attributes = format!(":tags: {}\n:tags: late\n", names.join(", "));
        assert_eq!(of_source(&attributes, crate::Format::AsciiDoc), names);
        // A long suffix of backtick runs after the tag that fills the list is
        // never paired.
        let suffix = format!("{prose}{}#late\n", "` `` ``` ".repeat(10_000));
        assert_eq!(of_source(&suffix, crate::Format::Markdown), names);
    }

    #[test]
    fn inline_code_crosses_soft_breaks_but_not_escaped_openers() {
        let source = "a ``x\n#hidden\ny`` #shown\n\n\\` #also `#code`\n";
        assert_eq!(
            of_source(source, crate::Format::Markdown),
            vec!["shown", "also"]
        );
    }

    #[test]
    fn a_quoted_scalar_spanning_lines_hides_the_keys_inside_it() {
        let double = "---\nnotes: \"line one\ntags: phantom\nline three\"\ntags: [real]\n---\n";
        assert_eq!(of_source(double, crate::Format::Markdown), vec!["real"]);
        let single = "---\nnotes: 'it''s\ntags: phantom\n'\ntags: [real]\n---\n";
        assert_eq!(of_source(single, crate::Format::Markdown), vec!["real"]);
        let escaped = "---\nnotes: \"a \\\"\ntags: [phantom]\\\\\"\ntags: [real]\n---\n";
        assert_eq!(of_source(escaped, crate::Format::Markdown), vec!["real"]);
        let item = "---\naliases:\n  - \"one\ntags: [phantom]\"\ntags:\n  - \"two\n  three\"\n  - real\n---\n";
        assert_eq!(of_source(item, crate::Format::Markdown), vec!["real"]);
        let flow = "---\naliases: [\"a\ntags: phantom\", b]\ntags: [real]\n---\n";
        assert_eq!(of_source(flow, crate::Format::Markdown), vec!["real"]);
        // The flow list stays open across lines, so the quote after its
        // comma opens, and the list closes only after the quote does.
        let spread = "---\nnotes: [first,\n  next, &memo \"open\ntags: phantom\nclose\"]\ntags: [real]\n---\n";
        assert_eq!(of_source(spread, crate::Format::Markdown), vec!["real"]);
        let inside = "---\nnotes: [first,\ntags: phantom]\ntags: [real]\n---\n";
        assert_eq!(of_source(inside, crate::Format::Markdown), vec!["real"]);
        let listed = "---\naliases:\n  - {k: [a,\n    'b\ntags: phantom']}\ntags:\n  - real\n---\n";
        assert_eq!(of_source(listed, crate::Format::Markdown), vec!["real"]);
        let json = "---\nnotes: [{\"k\":\"x\ntags: phantom\"}]\ntags: [real]\n---\n";
        assert_eq!(of_source(json, crate::Format::Markdown), vec!["real"]);
        // A quote inside a plain scalar opens nothing.
        let plain = "---\ntitle: it's \"mine\ntags: [real]\n---\n";
        assert_eq!(of_source(plain, crate::Format::Markdown), vec!["real"]);
        let nested = "---\nmeta:\n  notes: |\n    say \"hi\n  x: 1\ntags: [real]\n---\n";
        assert_eq!(of_source(nested, crate::Format::Markdown), vec!["real"]);
    }

    #[test]
    fn a_quoted_scalar_after_an_anchor_or_tag_still_hides_its_lines() {
        for properties in [
            "&memo",
            "!!str",
            "!note",
            "!<tag:yaml.org,2002:str>",
            "&a !!str",
        ] {
            let source = format!(
                "---\nnotes: {properties} \"line one\ntags: phantom\nline three\"\ntags: [real]\n---\n"
            );
            assert_eq!(
                of_source(&source, crate::Format::Markdown),
                vec!["real"],
                "{properties}"
            );
        }
        let item = "---\naliases:\n  - &a 'one\ntags: [phantom]'\ntags: &t [real]\n---\n";
        assert_eq!(of_source(item, crate::Format::Markdown), vec!["real"]);
        let flow = "---\naliases: [&a \"x\ntags: phantom\"]\ntags: !!seq\n  - &b \"kept\"\n---\n";
        assert_eq!(of_source(flow, crate::Format::Markdown), vec!["kept"]);
    }

    #[test]
    fn quotes_inside_a_nested_flow_collection_end_nothing() {
        for source in [
            "---\ntags: [[\"x]\", \"phantom\"], keep]\n---\n",
            "---\ntags: [['x]', 'it''s]'], keep]\n---\n",
            "---\ntags: [{a: \"},\\\"]\"}, keep]\n---\n",
            "---\ntags: [[\"multi\nline]\"], keep]\n---\n",
            "---\ntags: [{\"k\":\"x]]\"}, keep]\n---\n",
            "---\ntags: [{'k' :'x]]', [a]:'y]'}, keep]\n---\n",
            "---\ntags: [\"k\":\"x]]\", keep]\n---\n",
            "---\ntags: [k: \"x]]\", keep]\n---\n",
            // The `.` starts a plain item, so the quote after it opens none.
            "---\ntags: [.'foo, keep]\n---\n",
            "---\ntags: [.\"foo, keep]\n---\n",
        ] {
            assert_eq!(
                of_source(source, crate::Format::Markdown),
                vec!["keep"],
                "{source:?}"
            );
        }
        // A quote inside a nested plain scalar opens nothing.
        let plain = "---\ntags: [[it's], keep]\n---\n";
        assert_eq!(of_source(plain, crate::Format::Markdown), vec!["keep"]);
    }

    #[test]
    fn a_plain_scalar_goes_on_over_the_deeper_lines_after_it() {
        for source in [
            "---\nnotes: first\n  [unfinished\ntags: [real]\n---\n",
            "---\nnotes: first\n  'open\ntags: [real]\n---\n",
            "---\nnotes: &a first\n\n  {open\ntags: [real]\n---\n",
            "---\naliases:\n  - first\n    [open\ntags: [real]\n---\n",
            "---\nmeta:\n  notes: first\n    \"open\n  x: 1\ntags: [real]\n---\n",
            // A scalar starting on the line below its key goes on over the
            // lines indented as deep as its first.
            "---\nnotes:\n  first\n  [unfinished\ntags: [real]\n---\n",
            "---\nnotes: &a\n\n  first\n  'open\ntags: [real]\n---\n",
            "---\nmeta:\n  notes:\n    first\n    {open\n  x: 1\ntags: [real]\n---\n",
            // A `:` with no blank after it is the scalar's text, not a key.
            "---\nnotes:\n  a:b\n  [unfinished\ntags: [real]\n---\n",
            "---\nnotes:\n  a:[b\n  c\ntags: [real]\n---\n",
        ] {
            assert_eq!(
                of_source(source, crate::Format::Markdown),
                vec!["real"],
                "{source:?}"
            );
        }
        // An item that goes on over a deeper line holds a blank, so it is no
        // tag; a comment under it ends nothing.
        let items = "---\ntags:\n  - one\n    [x\n  - two\n    # note\n  - three\n---\n";
        assert_eq!(
            of_source(items, crate::Format::Markdown),
            vec!["two", "three"]
        );
    }

    #[test]
    fn a_quoted_key_holding_a_colon_is_read_through_its_closing_quote() {
        for source in [
            "---\n\"a:b: [c]\": |\n  [unfinished\ntags: [real]\n---",
            "---\n'a:b: [c]': |\n  [unfinished\ntags: [real]\n---",
            "---\n\"a\\\": [c]\": |\n  [unfinished\ntags: [real]\n---",
            "---\n'it''s: [c]': |\n  [unfinished\ntags: [real]\n---",
            // The `:` after a quoted key needs no blank after it.
            "---\n\"a: [c]\":|\n  [unfinished\ntags: [real]\n---",
            "---\n'a: [c]' : |\n  [unfinished\ntags: [real]\n---",
            // Node properties come before the quoted key.
            "---\n&k \"a:b: [c]\": |\n  [openxxx\ntags: [real]\n---",
            "---\n!!str 'a:b: [c]': |\n  [openxxx\ntags: [real]\n---",
            // A `#` inside the quoted key, after an escaped quote, is text.
            "---\n\"a\\\" # : [c]\": |\n  [openxxx\ntags: [real]\n---",
            "---\n'it''s # : [c]': |\n  [openxxx\ntags: [real]\n---",
            // A quote inside a tag or a word opens no quoted scalar.
            "---\n!x'y 'a # : [c]': |\n  [openxxx\ntags: [real]\n---",
            "---\n!-'y 'a # : [c]': |\n  [openxxx\ntags: [real]\n---",
            "---\n!:'y 'a # : [c]': |\n  [openxxx\ntags: [real]\n---",
            "---\n&a:b'c 'a # : [c]': |\n  [openxxx\ntags: [real]\n---",
            "---\nk: it's # [\ntags: [real]\n---",
            "---\nk: it's # \"a: [c]\ntags: [real]\n---",
            // A `!` inside a plain key begins no tag.
            "---\na !<x: | # notexxxx\n  [openxxx\ntags: [real]\n---",
        ] {
            assert_eq!(
                of_source(source, crate::Format::Markdown),
                vec!["real"],
                "{source:?}"
            );
        }
    }

    #[test]
    fn the_root_mapping_may_be_indented() {
        let flow = "---\n  title: T\n  tags: [real]\n  meta:\n    tags: [phantom]\n---\n";
        assert_eq!(of_source(flow, crate::Format::Markdown), vec!["real"]);
        let block = "---\n  tags:\n    - a\n    - b\n  other: x\n---\n";
        assert_eq!(of_source(block, crate::Format::Markdown), vec!["a", "b"]);
    }

    #[test]
    fn double_quoted_items_decode_yaml_escapes() {
        let flow = "---\ntags: [\"a\\u0062\", keep, \"\\x63d\", \"e\\U00000066\", \"bad\\q\", \"g\\th\", 'i''j']\n---\n";
        assert_eq!(
            of_source(flow, crate::Format::Markdown),
            vec!["ab", "keep", "cd", "ef"]
        );
        let block = "---\ntags:\n  - \"x\\u0079\"\n  - \"bad\\q\"\n---\n";
        assert_eq!(of_source(block, crate::Format::Markdown), vec!["xy"]);
        let value = "---\ntag: \"a\\u0062\"\n---\n";
        assert_eq!(of_source(value, crate::Format::Markdown), vec!["ab"]);
        let broken = "---\ntags: [\"multi\\\n    line\", solo]\n---\n";
        assert_eq!(
            of_source(broken, crate::Format::Markdown),
            vec!["multiline", "solo"],
            "an escaped line break joins the lines without their indentation"
        );
    }

    #[test]
    fn a_flow_list_that_fills_the_tags_reads_no_further_item() {
        let names: Vec<String> = (0..NOTE_TAG_LIMIT)
            .map(|index| format!("t{index}"))
            .collect();
        let source = format!(
            "---\ntags: [{}, late, also]\n---\nbody #prose\n",
            names.join(", ")
        );
        assert_eq!(of_source(&source, crate::Format::Markdown), names);
        let mut flow = Flow::default();
        let mut tags = Tags::default();
        // The list goes on past this line, so only stopping at the full list
        // leaves the unread item uncopied.
        let line = format!("[{}, unread", names.join(", "));
        assert!(flow.text(&line, &mut tags), "the full list stops the read");
        assert_eq!(flow.item, "", "the item after the last tag is never copied");
    }
}
