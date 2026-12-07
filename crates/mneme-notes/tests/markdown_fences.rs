//! Markdown fenced code follows CommonMark §4.5 in every reader of the notes
//! core: a fence closes only at a run of its own character at least as long as
//! the opening run with nothing after it but spaces and tabs, so a shorter run,
//! the other fence character or a run with an info string inside the block is
//! code, and nothing in that code is a tag, a link or a block reference.

use mneme_notes::Format;
use mneme_notes::linking::{blocks, rewrite, tags, wiki_links};

/// Four backticks holding triple-backtick lines, then prose.
const CASE_A: &str = "````md\n```\n#leaked [[Secret Note]] [[Other#^abc123]]\n```\n````\nafter #real [[Real Note]]\n";

/// Three backticks holding a ```` ```rust ```` line, then prose.
const CASE_B: &str =
    "```\n```rust\n#leaked [[Secret Note]] [[Other#^abc123]]\n```\nafter #real [[Real Note]]\n";

fn targets(source: &str) -> Vec<String> {
    wiki_links(source, Format::Markdown)
        .into_iter()
        .map(|link| link.target)
        .collect()
}

/// `source` reports only the prose tag and link, and no block reference.
fn assert_only_prose(source: &str) {
    assert_eq!(
        tags::of_source(source, Format::Markdown),
        vec!["real"],
        "{source:?}"
    );
    assert_eq!(targets(source), vec!["Real Note"], "{source:?}");
    assert_eq!(
        blocks::references(source, Format::Markdown),
        Vec::new(),
        "{source:?}"
    );
}

#[test]
fn a_shorter_run_inside_a_longer_fence_is_code() {
    assert_only_prose(CASE_A);
}

#[test]
fn a_run_with_an_info_string_inside_a_fence_is_code() {
    assert_only_prose(CASE_B);
}

#[test]
fn the_other_fence_character_inside_a_fence_is_code() {
    assert_only_prose(
        "~~~\n```\n#leaked [[Secret Note]] [[Other#^abc123]]\n```\n~~~\nafter #real [[Real Note]]\n",
    );
    assert_only_prose(
        "```\n~~~\n#leaked [[Secret Note]] [[Other#^abc123]]\n~~~\n```\nafter #real [[Real Note]]\n",
    );
}

#[test]
fn a_longer_run_or_trailing_blanks_close_a_fence() {
    assert_only_prose("```\n#leaked [[Secret Note]]\n````\nafter #real [[Real Note]]\n");
    assert_only_prose("~~~\n#leaked [[Secret Note]]\n~~~~~ \t\nafter #real [[Real Note]]\n");
}

#[test]
fn a_run_with_a_suffix_does_not_close_a_fence() {
    assert_only_prose(
        "```\n#leaked\n``` trailing\n#leaked2 [[Secret Note]] [[Other#^abc123]]\n```\nafter #real [[Real Note]]\n",
    );
}

#[test]
fn an_unterminated_fence_runs_to_the_end_of_the_note() {
    assert_only_prose(
        "before #real [[Real Note]]\n````\n#leaked [[Secret Note]]\n```\n#leaked2 [[Other#^abc123]]\n",
    );
}

#[test]
fn a_backtick_run_whose_info_string_holds_a_backtick_is_not_a_fence() {
    assert_only_prose("``` `x` ```\nafter #real [[Real Note]]\n");
}

#[test]
fn an_indented_fence_in_a_list_item_is_code() {
    assert_only_prose(
        "- item\n  ```\n  #leaked [[Secret Note]]\n  ```rust\n  [[Other#^abc123]]\n  ```\nafter #real [[Real Note]]\n",
    );
}

#[test]
fn a_rename_rewrites_prose_links_and_leaves_every_code_block_byte_identical() {
    let code = "````\n```\n[[Old Name]]\n```\n````\n~~~\n```\n[[Old Name]]\n~~~\n```\n```rust\n[[Old Name]]\n```\n";
    let source = format!("[[Old Name]] in prose\n{code}[[Old Name|alias]] after\n");
    let expected = format!("[[New Name]] in prose\n{code}[[New Name|alias]] after\n");
    let names_old = |name: &str| name == "Old Name";
    assert_eq!(
        rewrite::retarget(&source, Format::Markdown, &names_old, "New Name"),
        Some(expected)
    );
    assert_eq!(
        rewrite::retarget(code, Format::Markdown, &names_old, "New Name"),
        None
    );
}

fn id(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn note(byte: u8, title: &str, text: &str) -> mneme_notes::ports::CatalogNote {
    mneme_notes::ports::CatalogNote {
        document: id(byte),
        title: title.to_owned(),
        path: Some(format!("{}.md", mneme_notes::linking::slug(title))),
        text: mneme_notes::ports::NoteText::Text(text.to_owned()),
        has_draft: false,
        recognized: Vec::new(),
    }
}

fn backlinks(index: &mneme_notes::vault::NoteIndex, byte: u8) -> Option<Vec<String>> {
    index.links(id(byte)).map(|report| {
        report
            .backlinks
            .into_iter()
            .map(|summary| summary.title)
            .collect()
    })
}

#[test]
fn indexing_fenced_code_derives_no_tag_backlink_edge_or_mention() -> Result<(), String> {
    let mentions =
        "````\n```\nSecret Note in code\n```\nSecret Note still code\n````\nSecret Note in prose\n";
    let index = mneme_notes::vault::NoteIndex::build(mneme_notes::ports::Catalog {
        key: mneme_notes::ports::CatalogKey {
            revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            generation: 1,
            scope: mneme_core::ScopeId::new(mneme_core::ScopeClass::User, "default")
                .map_err(|error| format!("{error:?}"))?,
        },
        notes: vec![
            note(1, "Case", CASE_A),
            note(2, "Secret Note", "secret\n"),
            note(3, "Other", "other ^abc123\n"),
            note(4, "Real Note", "real\n"),
            note(5, "Mentions", mentions),
        ],
    });
    assert_eq!(index.tags(), vec![("real".to_owned(), 1)]);
    assert_eq!(backlinks(&index, 2), Some(Vec::new()));
    assert_eq!(backlinks(&index, 3), Some(Vec::new()));
    assert_eq!(backlinks(&index, 4), Some(vec!["Case".to_owned()]));
    assert_eq!(index.link_pairs(), vec![(id(1), id(4))]);
    assert_eq!(
        index.links(id(1)).map(|report| report.blocks.len()),
        Some(0)
    );
    let lines: Option<Vec<(String, usize)>> = index.unlinked_occurrences(id(2)).map(|report| {
        report
            .occurrences
            .into_iter()
            .map(|occurrence| (occurrence.note.title, occurrence.line))
            .collect()
    });
    assert_eq!(lines, Some(vec![("Mentions".to_owned(), 7)]));
    Ok(())
}
