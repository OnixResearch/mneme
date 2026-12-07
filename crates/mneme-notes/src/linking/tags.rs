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
                of_prose(&source[body..], &mut tags);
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

/// The tags of a comma-separated or bracketed list; whether the list of tags
/// is now full.
fn of_list(value: &str, tags: &mut Tags) -> bool {
    let inner = value.trim().trim_start_matches('[').trim_end_matches(']');
    of_items(inner, tags)
}

/// The tags of comma-separated items; whether the list of tags is now full.
fn of_items(items: &str, tags: &mut Tags) -> bool {
    items
        .split(',')
        .any(|item| tags.add(item.trim().trim_matches(['"', '\''])))
}

/// Where a front matter line is in the `tags` value.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Sequence {
    /// Outside it.
    #[default]
    Outside,
    /// In a block list of `- item` lines.
    Block,
    /// In a flow list whose closing `]` is still to come.
    Flow,
}

/// Whether `line` is `delimiter` at column zero, followed only by ASCII
/// spaces and tabs before its line ending.
fn is_delimiter_line(line: &str, delimiter: &str) -> bool {
    line.trim_end_matches(['\n', '\r'])
        .trim_end_matches([' ', '\t'])
        == delimiter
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

/// The tags of the rest of a flow list, up to its closing `]`, and where the
/// next line is.
fn of_flow(text: &str, tags: &mut Tags) -> Sequence {
    match text.split_once(']') {
        Some((items, _)) => {
            of_items(items, tags);
            Sequence::Outside
        }
        None => {
            of_items(text, tags);
            Sequence::Flow
        }
    }
}

/// The tags one front matter line adds, and where the next line is.
///
/// A block list keeps going across blank lines, comment lines and empty `-`
/// items, and a flow list across lines until its `]`.
fn of_front_matter_line(line: &str, sequence: Sequence, tags: &mut Tags) -> Sequence {
    let content = without_comment(line.trim_end_matches(['\n', '\r']));
    let trimmed = content.trim();
    match sequence {
        Sequence::Flow => return of_flow(trimmed, tags),
        Sequence::Block if trimmed.is_empty() || trimmed == "-" => return Sequence::Block,
        Sequence::Block => {
            if let Some(item) = trimmed
                .strip_prefix("- ")
                .or_else(|| trimmed.strip_prefix("-\t"))
            {
                tags.add(item.trim().trim_matches(['"', '\'']));
                return Sequence::Block;
            }
        }
        Sequence::Outside => {}
    }
    let Some((key, value)) = trimmed.split_once(':') else {
        return Sequence::Outside;
    };
    let key = key.trim();
    if !key.eq_ignore_ascii_case("tags") && !key.eq_ignore_ascii_case("tag") {
        return Sequence::Outside;
    }
    let value = value.trim();
    if value.is_empty() {
        return Sequence::Block;
    }
    if let Some(rest) = value.strip_prefix('[') {
        return of_flow(rest, tags);
    }
    of_list(value, tags);
    Sequence::Outside
}

/// The `tags:` of the front matter and the byte where the body starts after
/// its closing `---` or `...` at column zero; `None` without front matter,
/// since an unclosed block is not front matter. A full tag list stops
/// collecting but not the search for the closing delimiter, so front matter is
/// never read as prose. Each line is read as it streams past, so a list of any
/// length holds no more than [`NOTE_TAG_LIMIT`] tags.
fn of_front_matter(source: &str) -> Option<(Tags, usize)> {
    let mut lines = source.split_inclusive('\n');
    let first = lines.next().filter(|line| is_delimiter_line(line, "---"))?;
    let mut tags = Tags::default();
    let mut offset = first.len();
    let mut sequence = Sequence::Outside;
    for line in lines {
        offset = offset.saturating_add(line.len());
        if is_delimiter_line(line, "---") || is_delimiter_line(line, "...") {
            return Some((tags, offset));
        }
        if !tags.is_full() {
            sequence = of_front_matter_line(line, sequence, &mut tags);
        }
    }
    None
}

/// The `#tag` words of Markdown prose outside fenced and inline code, stopping
/// at the tag that fills the list.
fn of_prose(body: &str, tags: &mut Tags) {
    for (line, is_text) in super::text_lines(body, crate::Format::Markdown) {
        if is_text && of_line(line.trim_end_matches(['\n', '\r']), tags) {
            return;
        }
    }
}

/// The `#tag` words of one prose line outside its inline code spans; whether
/// the list of tags is now full.
fn of_line(line: &str, tags: &mut Tags) -> bool {
    let code = super::code_spans(line);
    let mut next_code = 0_usize;
    let mut previous: Option<char> = None;
    let mut resume_at = 0_usize;
    for (index, character) in line.char_indices() {
        if index < resume_at {
            continue;
        }
        while code.get(next_code).is_some_and(|span| span.end <= index) {
            next_code = next_code.saturating_add(1);
        }
        if let Some(span) = code.get(next_code).filter(|span| span.start <= index) {
            previous = Some('`');
            resume_at = span.end;
            continue;
        }
        let is_word_start = previous.is_none_or(|before| before.is_whitespace() || before == '(');
        previous = Some(character);
        if character != '#' || !is_word_start {
            continue;
        }
        let rest = &line[index.saturating_add(1)..];
        let length = rest
            .char_indices()
            .find(|(_, next)| !is_tag_character(*next))
            .map_or(rest.len(), |(position, _)| position);
        if tags.add(&rest[..length]) {
            return true;
        }
        resume_at = index.saturating_add(1).saturating_add(length);
    }
    false
}

/// The tags of an AsciiDoc `:tags:` attribute entry, stopping at the tag that
/// fills the list.
fn of_attribute(source: &str, tags: &mut Tags) {
    for line in source.lines() {
        if let Some(value) = line.trim().strip_prefix(":tags:")
            && of_list(value, tags)
        {
            return;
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
    fn a_tag_that_fills_the_list_ends_the_scan() {
        let names: Vec<String> = (0..NOTE_TAG_LIMIT)
            .map(|index| format!("p{index}"))
            .collect();
        let prose: String = names.iter().map(|name| format!("#{name} ")).collect();
        let source = format!("{prose}#late\n#later\n");
        assert_eq!(of_source(&source, crate::Format::Markdown), names);
        let attributes = format!(":tags: {}\n:tags: late\n", names.join(", "));
        assert_eq!(of_source(&attributes, crate::Format::AsciiDoc), names);
    }
}
