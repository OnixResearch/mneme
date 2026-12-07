//! Markdown fenced code follows CommonMark §4.5 in every reader of the notes
//! core: a fence closes only at a run of its own character at least as long as
//! the opening run with nothing after it but spaces and tabs, so a shorter run,
//! the other fence character or a run with an info string inside the block is
//! code, and nothing in that code is a tag, a link or a block reference. A
//! fence is found inside its list item or block quote, and an inline code span
//! runs between backtick runs of the same length.

/// Four backticks holding triple-backtick lines, then prose.
const CASE_A: &str = "````md\n```\n#leaked [[Secret Note]] [[Other#^abc123]]\n```\n````\nafter #real [[Real Note]]\n";

/// Three backticks holding a ```` ```rust ```` line, then prose.
const CASE_B: &str =
    "```\n```rust\n#leaked [[Secret Note]] [[Other#^abc123]]\n```\nafter #real [[Real Note]]\n";

/// A run followed by U+00A0 NO-BREAK SPACE inside a fence: not ASCII blank, so
/// not a closer.
const NO_BREAK: &str = "```\n#leaked [[Secret Note]]\n```\u{a0}\n#leaked2 [[Other#^abc123]]\n```\nafter #real [[Real Note]]\n";

fn targets(source: &str) -> Vec<String> {
    mneme_notes::linking::wiki_links(source, mneme_notes::Format::Markdown)
        .into_iter()
        .map(|link| link.target)
        .collect()
}

/// `source` reports only the prose tag and link, and no block reference.
fn assert_only_prose(source: &str) {
    assert_eq!(
        mneme_notes::linking::tags::of_source(source, mneme_notes::Format::Markdown),
        vec!["real"],
        "{source:?}"
    );
    assert_eq!(targets(source), vec!["Real Note"], "{source:?}");
    assert_eq!(
        mneme_notes::linking::blocks::references(source, mneme_notes::Format::Markdown),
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

/// The highlight category of the start of each line of a Markdown `source`.
fn categories(source: &str) -> Vec<Option<mneme_notes::editing::highlight::Category>> {
    let mut state =
        mneme_notes::editing::highlight::LineState::start(mneme_notes::Format::Markdown);
    source
        .lines()
        .map(|line| {
            let (spans, next) = mneme_notes::editing::highlight::scan(state.clone(), line);
            state = next;
            spans.first().map(|span| span.category)
        })
        .collect()
}

#[test]
fn a_run_followed_by_a_no_break_space_does_not_close_a_fence() {
    assert_only_prose(NO_BREAK);
    assert_only_prose(&NO_BREAK.replace('\n', "\r\n"));
    let code = "```\n[[Old Name]]\n```\u{a0}\n[[Old Name]]\n```\n";
    assert_eq!(
        mneme_notes::linking::rewrite::retarget(
            &format!("{code}[[Old Name]]\n"),
            mneme_notes::Format::Markdown,
            &|name: &str| name == "Old Name",
            "New Name"
        ),
        Some(format!("{code}[[New Name]]\n"))
    );
    assert_eq!(
        categories(NO_BREAK)[..5],
        [
            Some(mneme_notes::editing::highlight::Category::Delimiter),
            Some(mneme_notes::editing::highlight::Category::Verbatim),
            Some(mneme_notes::editing::highlight::Category::Verbatim),
            Some(mneme_notes::editing::highlight::Category::Verbatim),
            Some(mneme_notes::editing::highlight::Category::Delimiter)
        ]
    );
    let headings: Vec<String> = mneme_notes::editing::outline::headings(
        "```\n# a\n```\u{a0}\n# b\n```\n# Real\n",
        mneme_notes::Format::Markdown,
    )
    .into_iter()
    .map(|heading| heading.text)
    .collect();
    assert_eq!(headings, vec!["Real"]);
    let source = "```\n```\u{a0}\n\ncode\n```\nafter\n";
    let parts: Vec<&str> =
        mneme_notes::editing::outline::parts(source, mneme_notes::Format::Markdown)
            .into_iter()
            .filter_map(|range| source.lines().nth(range.start))
            .collect();
    assert_eq!(parts, vec!["```", "after"]);
}

#[test]
fn fences_open_inside_list_items_and_block_quotes() {
    assert_only_prose(
        "- ```\n  #leaked [[Secret Note]] [[Other#^abc123]]\n  ```\nafter #real [[Real Note]]\n",
    );
    assert_only_prose(
        "> ```\n> #leaked [[Secret Note]] [[Other#^abc123]]\n> ```\nafter #real [[Real Note]]\n",
    );
    assert_only_prose(
        "1. item\n   - nested\n\n     ```\n     #leaked [[Secret Note]] [[Other#^abc123]]\n     ```\nafter #real [[Real Note]]\n",
    );
    assert_eq!(
        categories("> ```\n> # code\n> ```\n"),
        vec![
            Some(mneme_notes::editing::highlight::Category::Delimiter),
            Some(mneme_notes::editing::highlight::Category::Verbatim),
            Some(mneme_notes::editing::highlight::Category::Delimiter)
        ]
    );
}

#[test]
fn fence_indentation_is_ascii_columns_not_any_whitespace() {
    // A tab reaches column four, so the run is in an indented code block, and
    // other whitespace before a run is content: none of these is a fence.
    for indent in ["\t", " \t", "    ", "\u{a0}", "\u{3000}"] {
        let source = format!("{indent}```\nafter #real [[Real Note]]\n");
        assert_only_prose(&source);
    }
    assert_only_prose(
        "   ```\n#leaked [[Secret Note]] [[Other#^abc123]]\n   ```\nafter #real [[Real Note]]\n",
    );
}

#[test]
fn multi_backtick_code_spans_hide_links_tags_and_block_references() {
    assert_only_prose(
        "``[[Secret Note]] #leaked``, ```#leaked2 ``[[Other#^abc123]]`` ```\nafter #real [[Real Note]]\n",
    );
    // Runs that no run of their length closes are literal backticks.
    assert_only_prose("`` ``` [[Real Note]] ` #real\n");
    let source = "``[[Old Name]]`` and ```[[Old Name]] `` x``` and [[Old Name]]\n";
    assert_eq!(
        mneme_notes::linking::rewrite::retarget(
            source,
            mneme_notes::Format::Markdown,
            &|name: &str| name == "Old Name",
            "New Name"
        ),
        Some(source.replacen("and [[Old Name]]", "and [[New Name]]", 1))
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
        mneme_notes::linking::rewrite::retarget(
            &source,
            mneme_notes::Format::Markdown,
            &names_old,
            "New Name"
        ),
        Some(expected)
    );
    assert_eq!(
        mneme_notes::linking::rewrite::retarget(
            code,
            mneme_notes::Format::Markdown,
            &names_old,
            "New Name"
        ),
        None
    );
}

/// `source` with every wiki link to `Old` pointed at `New`, or `None` when
/// no link changed.
fn rename(source: &str, format: mneme_notes::Format) -> Option<String> {
    mneme_notes::linking::rewrite::retarget(source, format, &|name: &str| name == "Old", "New")
}

#[test]
fn containers_nest_in_order_and_end_their_fences() {
    // A quote inside a list item: the second line continues both, so its
    // link is code.
    let nested = "- > ~~~\n  > [[Old]]\n  > ~~~\n[[Old]]\n";
    assert_eq!(
        rename(nested, mneme_notes::Format::Markdown),
        Some(nested.replacen("\n[[Old]]\n", "\n[[New]]\n", 1))
    );
    // A line without `>` ends the quote and the fence inside it.
    let ended = "> ~~~\n> [[Old]]\n[[Old]]\n";
    assert_eq!(
        rename(ended, mneme_notes::Format::Markdown),
        Some("> ~~~\n> [[Old]]\n[[New]]\n".to_owned())
    );
}

#[test]
fn inline_code_spans_cross_soft_breaks_and_skip_escaped_openers() {
    let multiline = "Text ``open\n[[Old]] #hidden ((abc123))\nclose`` [[Old]]\n";
    assert_eq!(
        rename(multiline, mneme_notes::Format::Markdown),
        Some(multiline.replacen("`` [[Old]]", "`` [[New]]", 1))
    );
    assert_eq!(
        mneme_notes::linking::tags::of_source(multiline, mneme_notes::Format::Markdown),
        Vec::<String>::new()
    );
    assert_eq!(
        mneme_notes::linking::blocks::references(multiline, mneme_notes::Format::Markdown),
        Vec::new()
    );
    let escaped = "\\` [[Old]] `[[Old]]` ((abc123))\n";
    assert_eq!(
        rename(escaped, mneme_notes::Format::Markdown),
        Some("\\` [[New]] `[[Old]]` ((abc123))\n".to_owned())
    );
    let references: Vec<String> =
        mneme_notes::linking::blocks::references(escaped, mneme_notes::Format::Markdown)
            .into_iter()
            .map(|reference| reference.id)
            .collect();
    assert_eq!(references, vec!["abc123"]);
}

#[test]
fn a_fence_nine_containers_deep_is_not_closed_by_one_eight_deep() {
    let nine = "> ".repeat(9);
    let eight = "> ".repeat(8);
    let source = format!("{nine}~~~\n{eight}~~~\n{eight}[[Old]] #hidden\n");
    assert_eq!(rename(&source, mneme_notes::Format::Markdown), None);
    assert_eq!(
        mneme_notes::linking::tags::of_source(&source, mneme_notes::Format::Markdown),
        Vec::<String>::new()
    );
    let after = format!("{source}\n[[Old]]\n");
    assert_eq!(
        rename(&after, mneme_notes::Format::Markdown),
        Some(format!("{source}\n[[New]]\n")),
        "a line outside every container ends both fences"
    );
}

#[test]
fn a_lone_underscore_does_not_end_an_inline_code_span() {
    let source = "start ``open\n_\n[[Old]] #hidden\nend``\n";
    assert_eq!(rename(source, mneme_notes::Format::Markdown), None);
    assert_eq!(
        mneme_notes::linking::tags::of_source(source, mneme_notes::Format::Markdown),
        Vec::<String>::new()
    );
    let ruled = "start ``open\n___\n[[Old]] #shown\nend``\n";
    assert_eq!(
        rename(ruled, mneme_notes::Format::Markdown),
        Some(ruled.replacen("[[Old]]", "[[New]]", 1)),
        "three underscores are a thematic break that ends the paragraph"
    );
    assert_eq!(
        mneme_notes::linking::tags::of_source(ruled, mneme_notes::Format::Markdown),
        vec!["shown"]
    );
}

#[test]
fn uuid_references_skip_multi_backtick_spans_and_fence_info() {
    for source in [
        "``a ((beds)) b``\n",
        "- ~~~ ((beds))\n  code\n  ~~~\n",
        "---\nnote: ((beds))\n---\nbody\n",
    ] {
        assert_eq!(
            mneme_notes::linking::blocks::references(source, mneme_notes::Format::Markdown),
            Vec::new(),
            "{source:?}"
        );
    }
    let markers = mneme_notes::linking::blocks::markers(
        "- ~~~ ^beds\n  code\n  ~~~\n",
        mneme_notes::Format::Markdown,
    );
    assert_eq!(markers.found, Vec::new(), "fence info names no block");
    assert_eq!(
        mneme_notes::linking::blocks::name(
            "- ~~~\n  code\n  ~~~\n",
            mneme_notes::Format::Markdown,
            0,
            "beds"
        ),
        None,
        "an id on a fence opener would be its info string"
    );
}

#[test]
fn an_ordered_item_not_numbered_one_does_not_interrupt_a_paragraph() {
    // `2.` continues the paragraph, so `~~~` opens a top-level fence that
    // holds the link.
    let source = "paragraph\n2. ordinary\n   ~~~\n[[Old]] #hidden ((abc123))\n";
    assert_eq!(rename(source, mneme_notes::Format::Markdown), None);
    assert_eq!(
        mneme_notes::linking::tags::of_source(source, mneme_notes::Format::Markdown),
        Vec::<String>::new()
    );
    assert_eq!(
        mneme_notes::linking::blocks::references(source, mneme_notes::Format::Markdown),
        Vec::new()
    );
    // Numbered 1, the item interrupts: the fence is the item's, and the
    // unindented line ends both.
    let first = "paragraph\n1. ordinary\n   ~~~\n[[Old]]\n";
    assert_eq!(
        rename(first, mneme_notes::Format::Markdown),
        Some(first.replacen("[[Old]]", "[[New]]", 1))
    );
    // The same paragraph rule holds for inline code across the lines.
    let spanned = "start ``open\n2. ordinary\n[[Old]] #hidden\nend``\n";
    assert_eq!(rename(spanned, mneme_notes::Format::Markdown), None);
    assert_eq!(
        mneme_notes::linking::tags::of_source(spanned, mneme_notes::Format::Markdown),
        Vec::<String>::new()
    );
}

#[test]
fn an_indented_rule_does_not_end_an_inline_code_span() {
    let source = "start ``open\n    ___\n[[Old]] #hidden\nend``\n";
    assert_eq!(rename(source, mneme_notes::Format::Markdown), None);
    assert_eq!(
        mneme_notes::linking::tags::of_source(source, mneme_notes::Format::Markdown),
        Vec::<String>::new()
    );
    let heading = "start ``open\n    # not a heading\n[[Old]]\nend``\n";
    assert_eq!(rename(heading, mneme_notes::Format::Markdown), None);
    let ruled = "start ``open\n   ___\n[[Old]]\nend``\n";
    assert_eq!(
        rename(ruled, mneme_notes::Format::Markdown),
        Some(ruled.replacen("[[Old]]", "[[New]]", 1)),
        "three columns of indentation still make a thematic break"
    );
}

#[test]
fn a_blank_line_ends_an_empty_list_item_before_its_fence() {
    // The item ends at the blank line, so the fence is top-level and holds
    // the link.
    let source = "-\n\n  ~~~\n[[Old]] #hidden ((abc123))\n~~~\n[[Old]]\n";
    assert_eq!(
        rename(source, mneme_notes::Format::Markdown),
        Some("-\n\n  ~~~\n[[Old]] #hidden ((abc123))\n~~~\n[[New]]\n".to_owned())
    );
    assert_eq!(
        mneme_notes::linking::tags::of_source(source, mneme_notes::Format::Markdown),
        Vec::<String>::new()
    );
    assert_eq!(
        mneme_notes::linking::blocks::references(source, mneme_notes::Format::Markdown),
        Vec::new()
    );
    // Content right after the marker keeps the item, which holds the fence
    // until the unindented line ends both.
    let kept = "-\n  ~~~\n[[Old]]\n";
    assert_eq!(
        rename(kept, mneme_notes::Format::Markdown),
        Some("-\n  ~~~\n[[New]]\n".to_owned())
    );
}

#[test]
fn an_empty_item_after_another_list_ends_at_the_blank_line() {
    // `+` cannot continue `- a` lazily: it starts an empty item of a list of
    // its own, which the blank line ends, so the fence is top-level.
    let source = "- a\n+\n\n  ~~~\n[[Old]]\n![ink](OLD)\n#hidden\n~~~\n[[Old]] #shown\n";
    assert_eq!(
        rename(source, mneme_notes::Format::Markdown),
        Some(source.replacen("[[Old]] #shown", "[[New]] #shown", 1))
    );
    assert_eq!(
        mneme_notes::linking::tags::of_source(source, mneme_notes::Format::Markdown),
        vec!["shown"]
    );
    let exact = "- a\n+\n\n  ~~~\n[[Old]]\n![ink](OLD)\n~~~\n";
    assert_eq!(rename(exact, mneme_notes::Format::Markdown), None);
}

#[test]
fn a_link_reference_definition_is_no_paragraph() {
    // The backtick in the destination pairs with nothing: the next line's
    // span holds the link.
    let spanned = "[ref]: /a`b\n`[[Old]]` #shown\n";
    assert_eq!(rename(spanned, mneme_notes::Format::Markdown), None);
    assert_eq!(
        mneme_notes::linking::tags::of_source(spanned, mneme_notes::Format::Markdown),
        vec!["shown"]
    );
    let titled = "[ref]: /url\n\"a`b\"\n`[[Old]]`\n";
    assert_eq!(rename(titled, mneme_notes::Format::Markdown), None);
    // A definition leaves no paragraph for `2.` to continue, so the list
    // opens and its fence ends at the unindented link.
    let listed = "[ref]: /url\n2. list\n   ~~~\n[[Old]]\n";
    assert_eq!(
        rename(listed, mneme_notes::Format::Markdown),
        Some(listed.replacen("[[Old]]", "[[New]]", 1))
    );
    // Inside a paragraph the same line is text and cannot interrupt it.
    let continued = "start ``open\n[ref]: /url\n[[Old]] #hidden\nend``\n";
    assert_eq!(rename(continued, mneme_notes::Format::Markdown), None);
    assert_eq!(
        mneme_notes::linking::tags::of_source(continued, mneme_notes::Format::Markdown),
        Vec::<String>::new()
    );
}

#[test]
fn a_link_reference_definition_may_spread_over_lines() {
    // The destination on the line after the `:` ends the definition, so its
    // backtick pairs with nothing and the last line is one code span.
    let exact = "[ref]:\n /a`b\n`[[Old]] ![ink](OLD)`\n";
    assert_eq!(rename(exact, mneme_notes::Format::Markdown), None);
    let tagged = "[ref]:\n /a`b\n`[[Old]] ![ink](OLD) #hidden` #shown\n";
    assert_eq!(rename(tagged, mneme_notes::Format::Markdown), None);
    assert_eq!(
        mneme_notes::linking::tags::of_source(tagged, mneme_notes::Format::Markdown),
        vec!["shown"]
    );
    // A title on the next line, or over lines, is the definition's too.
    let titled = "[ref]: /url\n\"a`b\nc\"\n`[[Old]]` #shown\n";
    assert_eq!(rename(titled, mneme_notes::Format::Markdown), None);
    assert_eq!(
        mneme_notes::linking::tags::of_source(titled, mneme_notes::Format::Markdown),
        vec!["shown"]
    );
    // A definition that never completes is a paragraph its lines share.
    let failed = "[ref]:\n/a `b\n[[Old]] #hidden`\n";
    assert_eq!(rename(failed, mneme_notes::Format::Markdown), None);
    assert_eq!(
        mneme_notes::linking::tags::of_source(failed, mneme_notes::Format::Markdown),
        Vec::<String>::new()
    );
}

#[test]
fn a_setext_underline_ends_a_label_and_the_next_line_may_define() {
    // `===` makes `[a` a heading, so `[r]:` is a definition whose backtick
    // pairs with nothing and the last line is one code span.
    let exact = "[a\n===\n[r]: /x`y\n`[[Old]] ![ink](OLD)`\n";
    assert_eq!(rename(exact, mneme_notes::Format::Markdown), None);
    let tagged = "[a\n--\n[r]: /x`y\n`[[Old]] #hidden` #shown\n";
    assert_eq!(rename(tagged, mneme_notes::Format::Markdown), None);
    assert_eq!(
        mneme_notes::linking::tags::of_source(tagged, mneme_notes::Format::Markdown),
        vec!["shown"]
    );
    // Indented four columns the line is more of the label, which then fails
    // at `[r`, so its lines are one paragraph with the code span.
    let indented = "[a\n    ===\n[r]: /x`y\n[[Old]] #hidden`\n";
    assert_eq!(rename(indented, mneme_notes::Format::Markdown), None);
    assert_eq!(
        mneme_notes::linking::tags::of_source(indented, mneme_notes::Format::Markdown),
        Vec::<String>::new()
    );
}

#[test]
fn a_fence_marker_inside_an_html_block_opens_nothing() {
    // The `~~~` is the comment's; the real fence opens after the blank line.
    let exact = "<!--\n~~~\n-->\n\n~~~\n[[Old]] ![ink](OLD)\n~~~\n";
    assert_eq!(rename(exact, mneme_notes::Format::Markdown), None);
    let after = format!("{exact}[[Old]] #shown\n");
    assert_eq!(
        rename(&after, mneme_notes::Format::Markdown),
        Some(after.replacen("[[Old]] #shown", "[[New]] #shown", 1))
    );
    assert_eq!(
        mneme_notes::linking::tags::of_source(&after, mneme_notes::Format::Markdown),
        vec!["shown"]
    );
    for block in [
        "<div>\n```\n</div>\n\n",
        "<script>\n~~~\n</script>\n",
        "<?php\n```\n?>\n",
        "<!DOCTYPE\n~~~\n>\n",
        "<![CDATA[\n~~~\n]]>\n",
        "<custom-tag a=\"1\">\n```\n\n",
        "- <!--\n  ~~~\n  -->\n",
    ] {
        let source = format!("{block}~~~\n[[Old]] #hidden\n~~~\n[[Old]] #shown\n");
        assert_eq!(
            rename(&source, mneme_notes::Format::Markdown),
            Some(source.replacen("[[Old]] #shown", "[[New]] #shown", 1)),
            "{block:?}"
        );
        assert_eq!(
            mneme_notes::linking::tags::of_source(&source, mneme_notes::Format::Markdown),
            vec!["shown"],
            "{block:?}"
        );
    }
    // A lone tag cannot interrupt a paragraph, so the fence after it opens.
    let lone = "text\n<custom-tag>\n~~~\n[[Old]] #hidden\n~~~\n[[Old]] #shown\n";
    assert_eq!(
        rename(lone, mneme_notes::Format::Markdown),
        Some(lone.replacen("[[Old]] #shown", "[[New]] #shown", 1))
    );
    // A blank line ends a `<div>` block, and the fence after it opens.
    let div = "<div>\n\n~~~\n[[Old]] #hidden\n~~~\n";
    assert_eq!(rename(div, mneme_notes::Format::Markdown), None);
    assert_eq!(
        mneme_notes::linking::tags::of_source(div, mneme_notes::Format::Markdown),
        Vec::<String>::new()
    );
}

#[test]
fn a_lone_raw_text_closing_tag_starts_an_html_block() {
    // `</pre>` alone starts a block the blank line ends, so the first `~~~`
    // is the block's and the second opens the fence around the targets.
    let exact = "</pre>\n~~~\n\n~~~\n[[Old]] ![ink](OLD)\n~~~\n";
    assert_eq!(rename(exact, mneme_notes::Format::Markdown), None);
    for tag in ["</pre>", "</script>", "</STYLE>", "</textarea >"] {
        let source = format!("{tag}\n~~~\n\n~~~\n[[Old]] #hidden\n~~~\nafter [[Old]] #shown\n");
        assert_eq!(
            rename(&source, mneme_notes::Format::Markdown),
            Some(source.replacen("after [[Old]]", "after [[New]]", 1)),
            "{tag:?}"
        );
        assert_eq!(
            mneme_notes::linking::tags::of_source(&source, mneme_notes::Format::Markdown),
            vec!["shown"],
            "{tag:?}"
        );
    }
    // An opening raw-text tag that is no type-1 start, such as `<pre/>`,
    // starts no block, so its next line opens the fence.
    let opening = "<pre/>\n~~~\n[[Old]] #hidden\n~~~\n";
    assert_eq!(rename(opening, mneme_notes::Format::Markdown), None);
}

#[test]
fn a_quoted_link_destination_on_the_next_line_skips_the_quote_marker() {
    // The second line's `>` is the quote's, so the link's destination is
    // "/a`b" and the third line is one code span.
    let exact = "> [x](\n> /a`b)\n> `[[Old]] ![ink](OLD)`\n";
    assert_eq!(rename(exact, mneme_notes::Format::Markdown), None);
    for source in [
        "> [x](\n> /a`b)\n> `[[Old]] #hidden` [[Old]] #shown\n",
        "> > [x](/a\n> > \"t`\")\n> > `[[Old]] #hidden` [[Old]] #shown\n",
        "> <a\n> href=\"`\">\n> `[[Old]] #hidden` [[Old]] #shown\n",
        "> <!X\n> ` >\n> `[[Old]] #hidden` [[Old]] #shown\n",
    ] {
        assert_eq!(
            rename(source, mneme_notes::Format::Markdown),
            Some(source.replacen("` [[Old]] #shown", "` [[New]] #shown", 1)),
            "{source:?}"
        );
        assert_eq!(
            mneme_notes::linking::tags::of_source(source, mneme_notes::Format::Markdown),
            vec!["shown"],
            "{source:?}"
        );
    }
}

#[test]
fn a_backtick_in_a_link_destination_opens_no_code_span() {
    // The link forms at `](` before the reader reaches its backtick, so the
    // next line is one code span.
    let exact = "[x](/a`b)\n`[[Old]] ![ink](OLD)`\n";
    assert_eq!(rename(exact, mneme_notes::Format::Markdown), None);
    for prefix in [
        "[x](/a`b)",
        "![x](/a`b)",
        "[x](</a`b>)",
        "[x](/a \"t`\")",
        "[x](/a\n'`')",
        "[x](\n/a`b\n)",
        "<http://a`b>",
        "<a`b@example.com>",
        "<span title=\"`\">",
        "a <!-- ` -->",
        "a <? ` ?>",
    ] {
        let source = format!("{prefix} `[[Old]] #hidden` [[Old]] #shown\n");
        assert_eq!(
            rename(&source, mneme_notes::Format::Markdown),
            Some(source.replacen("[[Old]] #shown", "[[New]] #shown", 1)),
            "{prefix:?}"
        );
        assert_eq!(
            mneme_notes::linking::tags::of_source(&source, mneme_notes::Format::Markdown),
            vec!["shown"],
            "{prefix:?}"
        );
    }
    // A backtick before the `]` opens a span that holds the bracket, and a
    // `]` that closes no inline link leaves the backtick after it an opener.
    for source in [
        "[a `b](c` [[Old]] #shown\n",
        "[x] (/a`b) [[Old]] #hidden`\n[[Old]] #shown\n",
        "[x](/a b`c) [[Old]] #hidden`\n[[Old]] #shown\n",
        "<b `>[[Old]] #hidden`\n[[Old]] #shown\n",
    ] {
        let renamed = source.rsplitn(2, "[[Old]]").collect::<Vec<_>>();
        assert_eq!(
            rename(source, mneme_notes::Format::Markdown),
            Some(format!("{}[[New]]{}", renamed[1], renamed[0])),
            "{source:?}"
        );
        assert_eq!(
            mneme_notes::linking::tags::of_source(source, mneme_notes::Format::Markdown),
            vec!["shown"],
            "{source:?}"
        );
    }
}

#[test]
fn front_matter_never_reaches_the_body_fence_scanner() {
    let source = "---\nnotes: |\n  ~~~\n---\n~~~\n[[Old]] #hidden ((abc123))\n~~~\n[[Old]] #real\n";
    assert_eq!(
        rename(source, mneme_notes::Format::Markdown),
        Some(source.replacen("~~~\n[[Old]] #real", "~~~\n[[New]] #real", 1))
    );
    assert_eq!(
        mneme_notes::linking::tags::of_source(source, mneme_notes::Format::Markdown),
        vec!["real"]
    );
    assert_eq!(
        mneme_notes::linking::blocks::references(source, mneme_notes::Format::Markdown),
        Vec::new()
    );
    assert_eq!(
        categories(source)[..7],
        [
            Some(mneme_notes::editing::highlight::Category::Delimiter),
            Some(mneme_notes::editing::highlight::Category::Attribute),
            Some(mneme_notes::editing::highlight::Category::Attribute),
            Some(mneme_notes::editing::highlight::Category::Delimiter),
            Some(mneme_notes::editing::highlight::Category::Delimiter),
            Some(mneme_notes::editing::highlight::Category::Verbatim),
            Some(mneme_notes::editing::highlight::Category::Delimiter)
        ]
    );
    // An indented `---` inside the header is not its closer.
    let indented = "---\nnotes: |\n  ---\n  ```\n---\n# Real\n";
    let headings: Vec<String> =
        mneme_notes::editing::outline::headings(indented, mneme_notes::Format::Markdown)
            .into_iter()
            .map(|heading| heading.text)
            .collect();
    assert_eq!(headings, vec!["Real"]);
}

#[test]
fn bare_carriage_returns_end_lines_for_every_reader() {
    let source = "Prose [[Old]]\r~~~\r[[Old]] #hidden ((abc123))\r~~~\r#real\r";
    assert_eq!(
        rename(source, mneme_notes::Format::Markdown),
        Some(source.replacen("Prose [[Old]]", "Prose [[New]]", 1))
    );
    assert_eq!(
        mneme_notes::linking::tags::of_source(source, mneme_notes::Format::Markdown),
        vec!["real"]
    );
    assert_eq!(
        mneme_notes::linking::blocks::references(source, mneme_notes::Format::Markdown),
        Vec::new()
    );
}

#[test]
fn asciidoc_comment_lines_are_not_rewritten() {
    let source = "// [[Old]] in a comment\n[[Old]] in prose\n//// note [[Old]]\n";
    assert_eq!(
        rename(source, mneme_notes::Format::AsciiDoc),
        Some("// [[Old]] in a comment\n[[New]] in prose\n//// note [[Old]]\n".to_owned())
    );
}

#[test]
fn naming_an_asciidoc_item_places_its_anchor_on_a_character_boundary() {
    for (source, expected) in [
        ("é:: definition\n", "[[fresh]]é:: definition\n"),
        ("  日本:: term\n", "  [[fresh]]日本:: term\n"),
        ("1. Item\n", "1. [[fresh]]Item\n"),
        ("* Item\n", "* [[fresh]]Item\n"),
    ] {
        let named =
            mneme_notes::linking::blocks::name(source, mneme_notes::Format::AsciiDoc, 0, "fresh");
        assert_eq!(
            named.as_ref().and_then(|named| named.source.as_deref()),
            Some(expected),
            "{source:?}"
        );
        let again =
            mneme_notes::linking::blocks::name(expected, mneme_notes::Format::AsciiDoc, 0, "other");
        assert_eq!(
            again.map(|named| named.id),
            Some("fresh".to_owned()),
            "{expected:?} reads its anchor back"
        );
    }
}

fn id(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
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

/// The (note title, line) of each unlinked mention of note `byte`.
fn mentions(index: &mneme_notes::vault::NoteIndex, byte: u8) -> Option<Vec<(String, usize)>> {
    index.unlinked_occurrences(id(byte)).map(|report| {
        report
            .occurrences
            .into_iter()
            .map(|occurrence| (occurrence.note.title, occurrence.line))
            .collect()
    })
}

/// The index of a catalog of `(title, text)` notes, whose ids are 1, 2, …
/// in order.
fn index(notes: &[(&str, &str)]) -> Result<mneme_notes::vault::NoteIndex, String> {
    assert!(
        notes.len() < usize::from(u8::MAX),
        "each note takes its own one-byte id"
    );
    let catalog: Vec<mneme_notes::ports::CatalogNote> = notes
        .iter()
        .zip(1_u8..)
        .map(|(&(title, text), byte)| mneme_notes::ports::CatalogNote {
            document: id(byte),
            title: title.to_owned(),
            path: Some(format!("{}.md", mneme_notes::linking::slug(title))),
            text: mneme_notes::ports::NoteText::Text(text.to_owned()),
            has_draft: false,
            recognized: Vec::new(),
        })
        .collect();
    assert_eq!(catalog.len(), notes.len(), "every note is in the catalog");
    Ok(mneme_notes::vault::NoteIndex::build(
        mneme_notes::ports::Catalog {
            key: mneme_notes::ports::CatalogKey {
                revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
                generation: 1,
                scope: mneme_core::ScopeId::new(mneme_core::ScopeClass::User, "default")
                    .map_err(|error| format!("{error:?}"))?,
            },
            notes: catalog,
        },
    ))
}

#[test]
fn indexing_fenced_code_derives_no_tag_backlink_edge_or_mention() -> Result<(), String> {
    let mentioning =
        "````\n```\nSecret Note in code\n```\nSecret Note still code\n````\nSecret Note in prose\n";
    let index = index(&[
        ("Case", CASE_A),
        ("Secret Note", "secret\n"),
        ("Other", "other ^abc123\n"),
        ("Real Note", "real\n"),
        ("Mentions", mentioning),
    ])?;
    assert_eq!(index.tags(), vec![("real".to_owned(), 1)]);
    assert_eq!(backlinks(&index, 2), Some(Vec::new()));
    assert_eq!(backlinks(&index, 3), Some(Vec::new()));
    assert_eq!(backlinks(&index, 4), Some(vec!["Case".to_owned()]));
    assert_eq!(index.link_pairs(), vec![(id(1), id(4))]);
    assert_eq!(
        index.links(id(1)).map(|report| report.blocks.len()),
        Some(0)
    );
    assert_eq!(mentions(&index, 2), Some(vec![("Mentions".to_owned(), 7)]));
    Ok(())
}

#[test]
fn indexing_skips_a_no_break_space_closer_and_multi_backtick_code() -> Result<(), String> {
    let index = index(&[
        ("Case", NO_BREAK),
        ("Secret Note", "secret\n"),
        ("Other", "other ^abc123\n"),
        ("Real Note", "real\n"),
        (
            "Fenced",
            "```\nSecret Note in code\n```\u{a0}\nSecret Note still code\n```\nSecret Note in prose\n",
        ),
        (
            "Spans",
            "``Secret Note`` and ```a `` Secret Note``` code\nSecret Note in prose\n",
        ),
    ])?;
    assert_eq!(index.tags(), vec![("real".to_owned(), 1)]);
    assert_eq!(backlinks(&index, 2), Some(Vec::new()));
    assert_eq!(backlinks(&index, 4), Some(vec!["Case".to_owned()]));
    assert_eq!(
        mentions(&index, 2),
        Some(vec![("Fenced".to_owned(), 6), ("Spans".to_owned(), 2)])
    );
    Ok(())
}
