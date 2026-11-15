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
pub fn of_source(source: &str, format: crate::Format) -> Vec<String> {
    let found = match format {
        crate::Format::Markdown => {
            let (mut found, body) = of_front_matter(source);
            found.extend(of_prose(&source[body..]));
            found
        }
        crate::Format::AsciiDoc => of_attribute(source),
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut unique: Vec<String> = found
        .into_iter()
        .filter(|tag| seen.insert(tag.clone()))
        .collect();
    unique.truncate(NOTE_TAG_LIMIT);
    unique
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
fn of_list(value: &str) -> Vec<String> {
    let inner = value.trim().trim_start_matches('[').trim_end_matches(']');
    inner
        .split(',')
        .filter_map(|item| tag(item.trim().trim_matches(['"', '\''])))
        .collect()
}

/// The `tags:` of the front matter and the byte where the body starts:
/// nothing and 0 without front matter, since an unclosed block is not front
/// matter.
fn of_front_matter(source: &str) -> (Vec<String>, usize) {
    let mut lines = source.split_inclusive('\n');
    let Some(first) = lines.next().filter(|line| line.trim_end() == "---") else {
        return (Vec::new(), 0);
    };
    let mut found = Vec::with_capacity(8);
    let mut offset = first.len();
    let mut is_in_list = false;
    for line in lines {
        if found.len() >= NOTE_TAG_LIMIT {
            break;
        }
        offset = offset.saturating_add(line.len());
        let trimmed = line.trim();
        if trimmed == "---" || trimmed == "..." {
            return (found, offset);
        }
        if is_in_list && let Some(item) = trimmed.strip_prefix("- ") {
            found.extend(tag(item.trim_matches(['"', '\''])));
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
                found.extend(of_list(value));
            }
        }
    }
    (Vec::new(), 0)
}

/// The `#tag` words of Markdown prose outside fenced and inline code.
fn of_prose(body: &str) -> Vec<String> {
    let mut found = Vec::with_capacity(body.matches('#').count().min(NOTE_TAG_LIMIT));
    let mut fence: Option<&'static str> = None;
    for line in body.lines() {
        let trimmed = line.trim_start();
        let marker = ["```", "~~~"]
            .into_iter()
            .find(|marker| trimmed.starts_with(marker));
        if found.len() >= NOTE_TAG_LIMIT {
            break;
        }
        match (fence, marker) {
            (Some(open), Some(found_marker)) if open == found_marker => fence = None,
            (None, Some(found_marker)) => fence = Some(found_marker),
            (Some(_), _) => {}
            (None, None) => found.extend(of_line(line)),
        }
    }
    found
}

/// The `#tag` words of one prose line.
fn of_line(line: &str) -> Vec<String> {
    let mut found = Vec::with_capacity(line.matches('#').count());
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
        found.extend(tag(&rest[..length]));
        resume_at = index.saturating_add(1).saturating_add(length);
    }
    found
}

/// The tags of an AsciiDoc `:tags:` attribute entry.
fn of_attribute(source: &str) -> Vec<String> {
    source
        .lines()
        .filter_map(|line| line.trim().strip_prefix(":tags:"))
        .flat_map(of_list)
        .collect()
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
}
