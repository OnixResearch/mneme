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

/// `line` up to a YAML comment: a `#` outside quotes at its start or after a
/// space or tab.
fn without_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut previous: Option<char> = None;
    for (index, character) in line.char_indices() {
        match quote {
            Some(open) if character == open => quote = None,
            Some(_) => {}
            None if matches!(character, '"' | '\'') => quote = Some(character),
            None if character == '#'
                && previous.is_none_or(|before| matches!(before, ' ' | '\t')) =>
            {
                return line.get(..index).unwrap_or(line);
            }
            None => {}
        }
        previous = Some(character);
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

/// The columns of the spaces and tabs a line starts with.
fn indent(line: &str) -> usize {
    line.bytes()
        .take_while(|byte| matches!(byte, b' ' | b'\t'))
        .count()
}

/// Where a front matter line is.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Place {
    /// In the top-level mapping, between values.
    #[default]
    Outside,
    /// In the block list of `- item` lines under `tags:`.
    Block,
    /// In the flow list under `tags:`, whose closing `]` is still to come.
    Flow,
    /// In a block scalar: blank lines and lines indented deeper than
    /// `parent` columns are its text. It is a value of the top-level
    /// mapping, or an item of the `tags` block list.
    Scalar { parent: usize, is_item: bool },
}

/// The state of a front matter header as its lines stream past: where the
/// line is and the flow list item being read.
#[derive(Default)]
struct Header {
    place: Place,
    flow: Flow,
}

impl Header {
    /// Read one front matter line.
    ///
    /// Only a `tags:` or `tag:` key at column zero, a key of the top-level
    /// mapping, names the tags; a key indented under another or inside a
    /// block scalar is that value's text. A block list keeps going across
    /// blank lines, comment lines and empty `-` items, and a flow list across
    /// lines until its `]`.
    fn line(&mut self, line: &str, tags: &mut Tags) {
        let content = crate::lines::without_ending(line);
        match self.place {
            Place::Flow => {
                if self.flow.text(content, tags) {
                    self.place = Place::Outside;
                }
                return;
            }
            Place::Scalar { parent, is_item } => {
                if content.trim().is_empty() || indent(content) > parent {
                    return;
                }
                self.place = if is_item {
                    Place::Block
                } else {
                    Place::Outside
                };
            }
            Place::Outside | Place::Block => {}
        }
        let text = without_comment(content);
        let trimmed = text.trim();
        if self.place == Place::Block {
            if trimmed.is_empty() || trimmed == "-" {
                return;
            }
            if let Some(item) = trimmed
                .strip_prefix("- ")
                .or_else(|| trimmed.strip_prefix("-\t"))
            {
                let item = item.trim();
                if is_block_scalar(item) {
                    self.place = Place::Scalar {
                        parent: indent(content),
                        is_item: true,
                    };
                } else {
                    tags.add(item.trim_matches(['"', '\'']));
                }
                return;
            }
            self.place = Place::Outside;
        }
        if indent(content) > 0 {
            return;
        }
        let Some((key, value)) = text.split_once(':') else {
            return;
        };
        let value = value.trim();
        if is_block_scalar(value) {
            self.place = Place::Scalar {
                parent: 0,
                is_item: false,
            };
            return;
        }
        let key = key.trim_end();
        if !key.eq_ignore_ascii_case("tags") && !key.eq_ignore_ascii_case("tag") {
            return;
        }
        if value.is_empty() {
            self.place = Place::Block;
            return;
        }
        // The flow list reads its own comments and quotes, so it starts from
        // the raw line.
        let raw = content
            .split_once(':')
            .map_or("", |(_, raw)| raw.trim_start_matches([' ', '\t']));
        if raw.starts_with('[') {
            self.flow = Flow::default();
            if !self.flow.text(raw, tags) {
                self.place = Place::Flow;
            }
            return;
        }
        of_items(value, tags);
    }
}

/// One item of a flow list as it streams past, across lines.
///
/// An item ends at a `,` or the list's `]` outside quotes and nested
/// collections. A quoted item is read without its quotes, with `''` in single
/// quotes and a backslash escape in double quotes standing for the character
/// after them; text after its closing quote, a nested `[…]` or `{…}`, or a
/// break inside the item, which YAML folds to a space, leaves no tag. Only
/// characters a tag may hold are kept, so an item that cannot be a tag
/// stops growing.
#[derive(Default)]
struct Flow {
    /// Whether the list's opening `[` has passed.
    is_open: bool,
    item: String,
    /// The quote character of an open quoted item.
    quote: Option<char>,
    /// Whether a backslash in double quotes escapes the next character.
    is_escaped: bool,
    /// Brackets and braces open inside the list.
    nesting: usize,
    /// Whether the item's closing quote has passed.
    is_closed: bool,
    /// Whether a blank follows the item's text, so more text spoils it.
    is_blank_after: bool,
    /// Whether the item can no longer be a tag.
    is_spoiled: bool,
}

impl Flow {
    /// Read `text`, one line of the list from its opening `[` or a later
    /// whole line; whether the list's closing `]` was in it. A `#` at the
    /// start of a line or after a blank starts a comment.
    fn text(&mut self, text: &str, tags: &mut Tags) -> bool {
        let mut is_after_blank = true;
        let mut characters = text.chars().peekable();
        while let Some(character) = characters.next() {
            match self.quote {
                Some(_) if self.is_escaped => {
                    self.is_escaped = false;
                    self.push(character);
                }
                Some('"') if character == '\\' => self.is_escaped = true,
                Some('\'') if character == '\'' && characters.peek() == Some(&'\'') => {
                    characters.next();
                    self.push('\'');
                }
                Some(quote) if character == quote => {
                    self.quote = None;
                    self.is_closed = true;
                }
                Some(_) => self.push(character),
                None => match character {
                    '[' if !self.is_open => self.is_open = true,
                    '#' if is_after_blank => break,
                    '"' | '\'' if self.nesting == 0 && self.item.is_empty() && !self.is_closed => {
                        self.quote = Some(character);
                    }
                    '[' | '{' => {
                        self.nesting = self.nesting.saturating_add(1);
                        self.is_spoiled = true;
                    }
                    ']' | '}' if self.nesting > 0 => {
                        self.nesting = self.nesting.saturating_sub(1);
                    }
                    ']' => {
                        self.finish(tags);
                        return true;
                    }
                    ',' if self.nesting == 0 => self.finish(tags),
                    ' ' | '\t' => self.blank(),
                    _ => {
                        if self.is_closed {
                            self.is_spoiled = true;
                        }
                        self.push(character);
                    }
                },
            }
            is_after_blank = matches!(character, ' ' | '\t');
        }
        // A line break inside an item folds into a space.
        self.blank();
        false
    }

    /// Add one character of the item's text.
    fn push(&mut self, character: char) {
        if matches!(character, ' ' | '\t') {
            self.blank();
            return;
        }
        if self.is_blank_after || !(is_tag_character(character) || character == '#') {
            self.is_spoiled = true;
        }
        if !self.is_spoiled {
            self.item.push(character);
        }
    }

    /// A blank after the item's text, which more text would follow.
    fn blank(&mut self) {
        if !self.item.is_empty() || self.is_closed {
            self.is_blank_after = true;
        }
    }

    /// End the item, keeping its tag.
    fn finish(&mut self, tags: &mut Tags) {
        if !self.is_spoiled && self.quote.is_none() {
            tags.add(&self.item);
        }
        self.item.clear();
        self.quote = None;
        self.is_escaped = false;
        self.is_closed = false;
        self.is_blank_after = false;
        self.is_spoiled = false;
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
            return Some((tags, offset));
        }
        if !tags.is_full() {
            header.line(line, &mut tags);
        }
    }
    None
}

/// The `#tag` words of Markdown prose outside fenced and inline code, stopping
/// at the tag that fills the list.
fn of_prose(body: &str, tags: &mut Tags) {
    for stretch in super::prose::body_stretches(body, crate::Format::Markdown) {
        if stretch.role != super::prose::Role::Text {
            continue;
        }
        let mut code = super::prose::CodeSpans::new(stretch.text);
        let mut start = 0_usize;
        for line in crate::lines::of(stretch.text) {
            if of_line(crate::lines::without_ending(line), start, &mut code, tags) {
                return;
            }
            start = start.saturating_add(line.len());
        }
    }
}

/// The `#tag` words of one prose line, which starts at byte `start` of the
/// paragraph whose inline code `code` finds, outside that code; whether the
/// list of tags is now full. Inline code is only looked for as far as the
/// scan reaches.
fn of_line(
    line: &str,
    start: usize,
    code: &mut super::prose::CodeSpans<'_>,
    tags: &mut Tags,
) -> bool {
    let mut previous: Option<char> = None;
    let mut resume_at = 0_usize;
    for (index, character) in line.char_indices() {
        if index < resume_at {
            continue;
        }
        if let Some(span) = code.at(start.saturating_add(index)) {
            previous = Some('`');
            resume_at = span.end.saturating_sub(start);
            continue;
        }
        let is_word_start = previous.is_none_or(|before| before.is_whitespace() || before == '(');
        previous = Some(character);
        if character != '#' || !is_word_start {
            continue;
        }
        let rest = line.get(index.saturating_add(1)..).unwrap_or_default();
        let length = rest
            .char_indices()
            .find(|(_, next)| !is_tag_character(*next))
            .map_or(rest.len(), |(position, _)| position);
        if tags.add(rest.get(..length).unwrap_or_default()) {
            return true;
        }
        resume_at = index.saturating_add(1).saturating_add(length);
    }
    false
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
}
