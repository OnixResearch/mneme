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
/// rest of the note is not scanned for more.
pub fn of_source(source: &str, format: crate::Format) -> Vec<String> {
    match format {
        crate::Format::Markdown => {
            let (mut tags, body) = of_front_matter(source).unwrap_or_default();
            of_prose(&source[body..], &mut tags);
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
    /// a full list allocates nothing more.
    fn add(&mut self, text: &str) {
        if self.is_full() {
            return;
        }
        if let Some(tag) = tag(text)
            && !self.seen.contains(&tag)
        {
            self.seen.insert(tag.clone());
            self.found.push(tag);
        }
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

/// The tags of a comma-separated or bracketed list.
fn of_list(value: &str, tags: &mut Tags) {
    let inner = value.trim().trim_start_matches('[').trim_end_matches(']');
    for item in inner.split(',') {
        if tags.is_full() {
            return;
        }
        tags.add(item.trim().trim_matches(['"', '\'']));
    }
}

/// The `tags:` of the front matter and the byte where the body starts after
/// its closing `---` or `...`; `None` without front matter, since an unclosed
/// block is not front matter. A full tag list stops collecting but not the
/// search for the closing delimiter, so front matter is never read as prose.
fn of_front_matter(source: &str) -> Option<(Tags, usize)> {
    let mut lines = source.split_inclusive('\n');
    let first = lines.next().filter(|line| line.trim_end() == "---")?;
    let mut tags = Tags::default();
    let mut offset = first.len();
    let mut is_in_list = false;
    for line in lines {
        offset = offset.saturating_add(line.len());
        let trimmed = line.trim();
        if trimmed == "---" || trimmed == "..." {
            return Some((tags, offset));
        }
        if is_in_list && let Some(item) = trimmed.strip_prefix("- ") {
            tags.add(item.trim_matches(['"', '\'']));
            continue;
        }
        is_in_list = false;
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key.trim();
        if key.eq_ignore_ascii_case("tags") || key.eq_ignore_ascii_case("tag") {
            if value.trim().is_empty() {
                is_in_list = true;
            } else {
                of_list(value, &mut tags);
            }
        }
    }
    None
}

/// The `#tag` words of Markdown prose outside fenced and inline code.
fn of_prose(body: &str, tags: &mut Tags) {
    for (line, is_text) in super::text_lines(body, crate::Format::Markdown) {
        if tags.is_full() {
            return;
        }
        if is_text {
            of_line(line.trim_end_matches(['\n', '\r']), tags);
        }
    }
}

/// The `#tag` words of one prose line.
fn of_line(line: &str, tags: &mut Tags) {
    let mut is_in_code = false;
    let mut previous: Option<char> = None;
    let mut resume_at = 0_usize;
    for (index, character) in line.char_indices() {
        if index < resume_at {
            continue;
        }
        if character == '`' {
            is_in_code = !is_in_code;
        }
        let is_word_start = previous.is_none_or(|before| before.is_whitespace() || before == '(');
        previous = Some(character);
        if is_in_code || character != '#' || !is_word_start {
            continue;
        }
        let rest = &line[index.saturating_add(1)..];
        let length = rest
            .char_indices()
            .find(|(_, next)| !is_tag_character(*next))
            .map_or(rest.len(), |(position, _)| position);
        tags.add(&rest[..length]);
        resume_at = index.saturating_add(1).saturating_add(length);
    }
}

/// The tags of an AsciiDoc `:tags:` attribute entry.
fn of_attribute(source: &str, tags: &mut Tags) {
    for value in source
        .lines()
        .filter_map(|line| line.trim().strip_prefix(":tags:"))
    {
        if tags.is_full() {
            return;
        }
        of_list(value, tags);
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
}
