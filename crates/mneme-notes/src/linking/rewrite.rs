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
        let anchored = "[[intro]]Old Note starts here.\nSee [[Old Note]].\n";
        assert_eq!(
            rename(anchored, crate::Format::AsciiDoc).as_deref(),
            Some("[[intro]]Old Note starts here.\nSee [[New Note]].\n")
        );
    }

    #[test]
    fn block_links_and_embeds_keep_their_block_id() {
        let source = "[[Old Note#^beans|beans]] and ![[notes/old#^beds]] but not ((beds)).\n";
        assert_eq!(
            rename(source, crate::Format::Markdown).as_deref(),
            Some("[[New Note#^beans|beans]] and ![[New Note#^beds]] but not ((beds)).\n")
        );
    }

    #[test]
    fn retained_alias_links_stay_untouched_and_resolve_after_rename() {
        let document = mneme_core::RecordId::from_bytes([7; 16]);
        let aliases = vec!["Alias".to_owned()];
        let before_rename = crate::linking::Resolver::from_names_and_aliases([(
            document,
            "Old Name",
            Some("old-name.md"),
            aliases.as_slice(),
        )]);
        let names_renamed_note = |name: &str| {
            crate::linking::normalize(name) != "alias"
                && before_rename.resolve(name) == crate::linking::Resolution::Resolved(document)
        };
        assert_eq!(
            retarget(
                "See [[Alias]] and [[Old Name]].",
                crate::Format::Markdown,
                &names_renamed_note,
                "New Name",
            )
            .as_deref(),
            Some("See [[Alias]] and [[New Name]].")
        );
        let after_rename = crate::linking::Resolver::from_names_and_aliases([(
            document,
            "New Name",
            Some("new-name.md"),
            aliases.as_slice(),
        )]);
        assert_eq!(
            after_rename.resolve("Alias"),
            crate::linking::Resolution::Resolved(document)
        );
    }
}
