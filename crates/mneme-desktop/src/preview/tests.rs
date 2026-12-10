// Fixture assertions fail by panic here, not in a production path.
#![allow(clippy::expect_used, clippy::panic)]

use super::*;

#[test]
fn parses_headings_paragraphs_lists_and_code() {
    let source = "\
= Kickoff
:toc:

Intro line
wrapped over two lines.

== Section

* first
** nested
. ordered

[source,rust]
----
let x = 1;
* not emphasis
----
";
    let blocks = parse(source);
    assert!(matches!(
        &blocks[0],
        Block::Heading { level: 1, text } if text == "Kickoff"
    ));
    assert!(
        matches!(&blocks[1], Block::Paragraph(spans) if matches!(&spans[0], Span::Text(text) if text == "Intro line wrapped over two lines."))
    );
    assert!(matches!(
        &blocks[2],
        Block::Heading { level: 2, text } if text == "Section"
    ));
    match &blocks[3] {
        Block::List { kind, items } => {
            assert_eq!(*kind, ListKind::Bullets);
            assert_eq!(items.len(), 2);
            assert_eq!(items[0].depth, 0);
            assert_eq!(items[1].depth, 1);
        }
        other => panic!("expected bullet list, got {other:?}"),
    }
    match &blocks[4] {
        Block::List { kind, items } => {
            assert_eq!(*kind, ListKind::Ordered);
            assert_eq!(items.len(), 1);
        }
        other => panic!("expected ordered list, got {other:?}"),
    }
    match &blocks[5] {
        Block::Code {
            language, lines, ..
        } => {
            assert_eq!(language.as_deref(), Some("rust"));
            assert_eq!(
                lines,
                &vec!["let x = 1;".to_owned(), "* not emphasis".to_owned()]
            );
        }
        other => panic!("expected code block, got {other:?}"),
    }
}

#[test]
fn parses_quotes_admonitions_and_rules() {
    let source = "\
NOTE: read this first

[quote]
____
quoted words
____

'''
";
    let blocks = parse(source);
    assert!(matches!(
        &blocks[0],
        Block::Admonition { kind: AdmonitionKind::Note, spans }
            if matches!(&spans[0], Span::Text(text) if text == "read this first")
    ));
    match &blocks[1] {
        Block::Quote(lines) => assert_eq!(lines.len(), 1),
        other => panic!("expected quote, got {other:?}"),
    }
    assert_eq!(blocks[2], Block::Rule);
}

#[test]
fn parses_inline_spans_and_wiki_links() {
    let spans = parse_inline(
        "a *strong* _soft_ `code` [[Note|alias]] link:https://x.test[site] https://y.test",
    );
    assert_eq!(
        spans,
        vec![
            Span::Text("a ".to_owned()),
            Span::Strong("strong".to_owned()),
            Span::Text(" ".to_owned()),
            Span::Emphasis("soft".to_owned()),
            Span::Text(" ".to_owned()),
            Span::Code("code".to_owned()),
            Span::Text(" ".to_owned()),
            Span::Link {
                label: "alias".to_owned(),
                target: "Note".to_owned(),
                wiki: true
            },
            Span::Text(" ".to_owned()),
            Span::Link {
                label: "site".to_owned(),
                target: "https://x.test".to_owned(),
                wiki: false
            },
            Span::Text(" ".to_owned()),
            Span::Link {
                label: "https://y.test".to_owned(),
                target: "https://y.test".to_owned(),
                wiki: false
            }
        ]
    );
}

#[test]
fn markdown_footnote_definitions_are_hidden_from_rendered_source_parts() {
    let rendered = parse_parts(
        mneme_notes::Format::Markdown,
        "Read [^one].\n\n[^one]: A retained note.\n",
    );
    assert!(
        rendered
            .parts
            .iter()
            .any(|part| part.lines == (2..3) && part.is_hidden)
    );
    assert!(matches!(
        rendered.blocks.last(),
        Some(Block::Footnotes { entries }) if entries.len() == 1 && entries[0].text == "A retained note."
    ));
}

#[test]
fn bare_carriage_returns_end_the_lines_of_rendered_parts() {
    let rendered = parse_parts(mneme_notes::Format::Markdown, "---\ra: b\r---\r# Real");
    let lines: Vec<std::ops::Range<usize>> = rendered
        .parts
        .iter()
        .map(|part| part.lines.clone())
        .collect();
    assert_eq!(lines, vec![0..3, 3..4]);
    let heading = rendered.parts.get(1).map(|part| part.blocks.clone());
    assert_eq!(
        heading.and_then(|blocks| rendered.blocks.get(blocks).map(<[Block]>::to_vec)),
        Some(vec![Block::Heading {
            level: 1,
            text: "Real".to_owned()
        }])
    );
}

#[test]
fn unclosed_asciidoc_math_and_footnotes_keep_source_and_reason() {
    let math = parse_inline("stem:[x + 1");
    assert!(math.iter().any(|span| matches!(
        span,
        Span::Math { source, layout: Err(reason) }
            if source == "stem:[x + 1" && reason.contains("closing bracket")
    )));
    let footnote = parse_inline("footnote:[missing");
    assert!(footnote.iter().any(|span| matches!(
        span,
        Span::FootnoteReference { source, reason: Some(reason), .. }
            if source == "footnote:[missing" && reason.contains("closing bracket")
    )));
}

#[test]
fn comment_blocks_and_unsupported_macros_do_not_leak_content() {
    let source = "\
////
hidden comment
////
image::photo.png[]

Visible
";
    let blocks = parse(source);
    assert_eq!(blocks.len(), 2);
    assert!(matches!(&blocks[0], Block::Image { pin: None, caption, .. } if caption.is_empty()));
    assert!(matches!(&blocks[1], Block::Paragraph(spans)
        if matches!(&spans[0], Span::Text(text) if text == "Visible")));
}

#[test]
fn parses_canonical_pinned_image_with_authored_caption() {
    let pin = mneme_doc::SourcePin {
        source: mneme_core::RecordId::from_bytes([0x31; 16]),
        revision: mneme_core::RevisionId::from_bytes([0x42; 16]),
    };
    let target = mneme_doc::images::target(pin);
    let blocks = parse(&format!("image::{target}[a caption]"));
    assert!(matches!(
        blocks.as_slice(),
        [Block::Image {
            pin: Some(parsed),
            caption,
            ..
        }] if *parsed == pin && caption == "a caption"
    ));
}

#[test]
fn invalid_image_target_keeps_caption_as_an_unavailable_block() {
    let blocks = parse("image::file:///tmp/photo.png[local photo]");
    assert!(matches!(
        blocks.as_slice(),
        [Block::Image {
            pin: None,
            caption,
            ..
        }] if caption == "local photo"
    ));
}

#[test]
fn image_caption_escapes_closing_brackets_without_expanding() {
    let pin = mneme_doc::SourcePin {
        source: mneme_core::RecordId::from_bytes([0x51; 16]),
        revision: mneme_core::RevisionId::from_bytes([0x62; 16]),
    };
    let macro_line = format!(
        "image::{}[caption \\] with \\\\]",
        mneme_doc::images::target(pin)
    );
    let blocks = parse(&macro_line);
    assert!(matches!(
        blocks.as_slice(),
        [Block::Image { caption, .. }] if caption == "caption ] with \\"
    ));
}

#[test]
fn unclosed_link_macros_parse_in_linear_steps() {
    // DesktopAudit-6: `link:a[` repeated had each attempt scan to the end
    // of the text, so 100 KB of it cost on the order of 1e9 inner steps.
    let unit = "link:a[";
    let small = unit.repeat(2_500);
    let large = unit.repeat(25_000);
    let small_steps = parse_reporting(&small).steps;
    let large_steps = parse_reporting(&large).steps;
    assert!(
        small_steps <= small.len().saturating_mul(12),
        "small input took {small_steps} steps for {} bytes",
        small.len()
    );
    assert!(
        large_steps <= large.len().saturating_mul(12),
        "100 KB input took {large_steps} steps for {} bytes",
        large.len()
    );
    // Ten times the input must not cost a hundred times the work.
    assert!(
        large_steps <= small_steps.saturating_mul(20),
        "steps grew superlinearly: {small_steps} then {large_steps}"
    );
}

#[test]
fn unclosed_link_macro_content_stays_literal_text() {
    let source = "see link:a[ and link:b[tail";
    let blocks = parse(source);
    assert_eq!(blocks.len(), 1);
    assert!(
        matches!(&blocks[0], Block::Paragraph(spans)
            if spans.iter().all(|span| !matches!(span, Span::Link { .. }))),
        "an unclosed link macro must not become a link: {blocks:?}"
    );
}

#[test]
fn bounded_link_macro_still_parses() {
    let spans = parse_inline("see link:https://x.test[label] now");
    assert!(spans.iter().any(|span| matches!(
        span,
        Span::Link { label, target, wiki }
            if label == "label" && target == "https://x.test" && !*wiki
    )));
    let long_label = "a".repeat(LINK_LABEL_LIMIT + 1);
    // A non-URL target keeps the assertion about the macro bound: with a
    // URL target the bare `https://…` run would still be autolinked, which
    // is correct behaviour but proves nothing about the label bound.
    let source = format!("link:target[{long_label}]");
    let spans = parse_inline(&source);
    assert!(
        spans.iter().all(|span| !matches!(span, Span::Link { .. })),
        "a label beyond the bound is not a link: {spans:?}"
    );
    assert!(
        spans.iter().any(|span| matches!(
            span,
            Span::Text(text) if text.contains("link:target[")
        )),
        "the over-long macro must stay literal text: {spans:?}"
    );
}

/// One table row: a list of inline cells.
type Row = Vec<Vec<Span>>;

fn table(source: &str) -> (Option<Row>, Vec<Row>, bool) {
    match parse(source).into_iter().next() {
        Some(Block::Table {
            header,
            rows,
            is_truncated,
        }) => (header, rows, is_truncated),
        other => panic!("expected a table, got {other:?}"),
    }
}

fn cell_text(cell: &[Span]) -> String {
    cell.iter()
        .map(|span| match span {
            Span::Text(text) | Span::Strong(text) | Span::Emphasis(text) | Span::Code(text) => {
                text.clone()
            }
            Span::Link { label, .. } => label.clone(),
            Span::Math { source, .. } | Span::FootnoteReference { source, .. } => source.clone(),
            Span::LineBreak => " ".to_owned(),
        })
        .collect()
}

#[test]
fn a_table_takes_its_columns_from_the_first_row_and_an_implicit_header() {
    let (header, rows, is_truncated) =
        table("|===\n| Name | Owner\n\n| Plan | *Ann*\n| Ship\n| Bo\ncontinued\n|===\n");
    let header = header.expect("implicit header");
    assert_eq!(cell_text(&header[1]), "Owner");
    assert_eq!(rows.len(), 2);
    assert!(matches!(&rows[0][1][0], Span::Strong(text) if text == "Ann"));
    assert_eq!(cell_text(&rows[1][1]), "Bo continued");
    assert!(!is_truncated);
    let (no_header, body, _) = table("|===\n| a | b\n| c | d\n|===");
    assert!(no_header.is_none());
    assert_eq!(body.len(), 2);
    let (explicit, _, _) = table("[%header]\n|===\n| a | b\n| c | d\n|===");
    assert!(explicit.is_some());
}

#[test]
fn an_oversized_table_is_cut_and_labelled() {
    let source = format!("|===\n{}|===\n", "| x\n".repeat(TABLE_CELL_LIMIT + 3));
    let (_, rows, is_truncated) = table(&source);
    assert_eq!(rows.len(), TABLE_CELL_LIMIT);
    assert!(is_truncated);
}

#[test]
fn checklist_items_carry_their_state_and_source_line() {
    let blocks = parse("= Tasks\n\n* [ ] write\n* [x] test\n* plain\n. [ ] ordered\n");
    let Some(Block::List { items, .. }) = blocks.get(1) else {
        panic!("expected a list, got {blocks:?}");
    };
    assert_eq!(
        items[0].task,
        Some(Task {
            is_done: false,
            line: 2
        })
    );
    assert_eq!(
        items[1].task,
        Some(Task {
            is_done: true,
            line: 3
        })
    );
    assert_eq!(items[2].task, None);
    assert!(matches!(&items[0].spans[0], Span::Text(text) if text == "write"));
    let Some(Block::List { items: ordered, .. }) = blocks.get(2) else {
        panic!("expected an ordered list, got {blocks:?}");
    };
    assert_eq!(ordered[0].task, None, "only bullets are checklists");
}

#[test]
fn line_comments_are_hidden_and_keep_the_paragraph_together() {
    let blocks = parse("first line\n// hidden note\nsecond line\n");
    assert_eq!(blocks.len(), 1, "{blocks:?}");
    assert!(matches!(
        &blocks[0],
        Block::Paragraph(spans)
            if matches!(&spans[0], Span::Text(text) if text == "first line second line")
    ));
}

#[test]
fn asciidoc_query_blocks_parse_standing_inline_and_invalid() {
    let source = "= MOC\n\n[mneme-query, relation=proposed_links, limit=25]\n\n[mneme-query, relation=shared, layout=list]\n----\nshared(A, B) :- relation(:links_repo, A, T), relation(:links_repo, B, T), A != B.\n----\n\n[mneme-query, bogus=1]\n\nAfter.\n";
    let blocks = parse(source);
    assert!(matches!(
        &blocks[1],
        Block::Query { spec: Ok(spec), body: None, .. }
            if spec.relation.as_deref() == Some("proposed_links") && spec.limit == 25
    ));
    assert!(matches!(
        &blocks[2],
        Block::Query { spec: Ok(spec), body: Some(body), .. }
            if spec.relation.as_deref() == Some("shared")
                && spec.layout == mneme_doc::datalog::QueryLayout::List
                && body.contains("shared(A, B)")
    ));
    assert!(matches!(
        &blocks[3],
        Block::Query {
            spec: Err(_),
            body: None,
            ..
        }
    ));
    assert!(matches!(&blocks[4], Block::Paragraph(_)));
}
