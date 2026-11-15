//! Link targets pointed at a renamed note.
//!
//! When a note's name changes, the links that named it would stop resolving.
//! [`retarget`] rewrites exactly the wiki links whose target named the note,
//! keeping each link's `#heading` and `|alias` and every other byte of the
//! source, including links inside code, which are not links.

/// `source` with every wiki link whose target `names_note` accepts pointed at
/// `target`, keeping the link's heading and alias; `None` when no link
/// changed.
pub fn retarget(
    source: &str,
    format: crate::Format,
    names_note: &dyn Fn(&str) -> bool,
    target: &str,
) -> Option<String> {
    let spans = super::link_spans(source, format);
    let mut rewritten = String::with_capacity(source.len().saturating_add(spans.len() * 16));
    let mut copied = 0_usize;
    let mut is_changed = false;
    for span in spans {
        let raw = &source[span.clone()];
        if super::parse_wiki_target(raw, format).is_none() {
            continue;
        }
        let (named, _) = split_target(raw);
        if named.trim() == target || !names_note(named.trim()) {
            continue;
        }
        let leading = named.len() - named.trim_start().len();
        let target_start = span.start.saturating_add(leading);
        let target_end = span.start.saturating_add(named.trim_end().len());
        rewritten.push_str(&source[copied..target_start]);
        rewritten.push_str(target);
        copied = target_end;
        is_changed = true;
    }
    if !is_changed {
        return None;
    }
    rewritten.push_str(&source[copied..]);
    Some(rewritten)
}

/// The target part of a link's text and the `#heading` or `|alias` after it.
fn split_target(raw: &str) -> (&str, &str) {
    let end = raw.find(['#', '|']).unwrap_or(raw.len());
    raw.split_at(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rename(source: &str, format: crate::Format) -> Option<String> {
        let old = ["old note", "notes/old", "notes/old.md"];
        retarget(
            source,
            format,
            &|target| old.contains(&crate::linking::normalize(target).as_str()),
            "New Note",
        )
    }

    #[test]
    fn links_to_the_note_keep_headings_aliases_and_every_other_byte() {
        let source = "See [[Old Note]], [[ old  note |the old one]], [[Old Note#Plan]],\r\n![[notes/old]] and [[Other]].\n`[[Old Note]]`\n```\n[[Old Note]]\n```\n";
        assert_eq!(
            rename(source, crate::Format::Markdown).as_deref(),
            Some(
                "See [[New Note]], [[ New Note |the old one]], [[New Note#Plan]],\r\n![[New Note]] and [[Other]].\n`[[Old Note]]`\n```\n[[Old Note]]\n```\n"
            )
        );
        assert_eq!(
            rename("Only [[Other]] here.\n", crate::Format::Markdown),
            None
        );
    }

    #[test]
    fn an_asciidoc_anchor_is_not_a_link() {
        let source = "[[old note,Old note]]\nSee [[Old Note]].\n----\n[[Old Note]]\n----\n";
        assert_eq!(
            rename(source, crate::Format::AsciiDoc).as_deref(),
            Some("[[old note,Old note]]\nSee [[New Note]].\n----\n[[Old Note]]\n----\n")
        );
    }
}
