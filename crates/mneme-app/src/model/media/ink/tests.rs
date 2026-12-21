#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

fn vault() -> (tempfile::TempDir, crate::notes::Vault) {
    let directory = tempfile::tempdir().expect("private test folder");
    let scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "ink-tests").expect("scope");
    let vault =
        crate::notes::Vault::ensure_folder(directory.path(), "ink-tests", scope).expect("vault");
    (directory, vault)
}

fn stroke(id: &str, from: (f64, f64), to: (f64, f64)) -> mneme_notes::ink::Stroke {
    mneme_notes::ink::Stroke {
        id: id.to_owned(),
        pen: mneme_notes::ink::Pen::Pen,
        input: mneme_notes::ink::Input::Finger,
        color: [0, 0, 0, 255],
        width: 2.0,
        offset: mneme_notes::ink::Point { x: 0.0, y: 0.0 },
        samples: [from, to]
            .into_iter()
            .enumerate()
            .map(|(index, (x, y))| mneme_notes::ink::Sample {
                point: mneme_notes::ink::Point { x, y },
                time_ms: index as u64,
                pressure: None,
                tilt_x: None,
                tilt_y: None,
            })
            .collect(),
    }
}

fn drawing() -> mneme_notes::ink::Document {
    let mut document = mneme_notes::ink::Document::new(
        "ink-test-document".to_owned(),
        mneme_notes::ink::Capabilities::UNOBSERVED,
    );
    document.pages[0].layers[0]
        .strokes
        .push(stroke("stroke-a", (10.0, 10.0), (110.0, 110.0)));
    document
}

fn move_a(dx: f64) -> mneme_notes::ink::Change {
    mneme_notes::ink::Change::Move {
        page: "page-1".to_owned(),
        layer: "layer-1".to_owned(),
        ids: vec!["stroke-a".to_owned()],
        dx,
        dy: 0.0,
    }
}

#[test]
fn finalized_edits_are_immutable_and_reopen_with_stable_ids() {
    let (_directory, vault) = vault();
    let original = drawing();
    let note = vault.import_ink(&original, "Ink identity").expect("import");
    let old_bytes = vault.ink_original(note.capture).expect("original");
    let mut session = Session::open(&vault, note.document, note.capture).expect("session");
    let moved = session.apply(&vault, move_a(50.0)).expect("move");
    assert!(moved.note_updated);
    assert_eq!(moved.capture.source(), note.capture.source());
    assert_ne!(moved.capture, note.capture);
    assert_eq!(
        vault.ink_original(note.capture).expect("old exact bytes"),
        old_bytes
    );
    session.undo(&vault).expect("undo save").expect("undo");
    assert_eq!(vault.ink_document(session.pin).expect("undone"), original);
    session.redo(&vault).expect("redo save").expect("redo");
    let latest = session.pin;
    drop(session);
    let reopened = Session::open(&vault, note.document, latest).expect("reopen");
    let actual = &reopened.editor.document().pages[0].layers[0].strokes[0];
    assert_eq!(actual.id, "stroke-a");
    assert_eq!(
        actual.samples,
        original.pages[0].layers[0].strokes[0].samples
    );
    assert_eq!(actual.offset.x, 50.0);
}

#[test]
fn note_conflict_keeps_finalized_original_and_recoverable_journal() {
    let (_directory, vault) = vault();
    let note = vault
        .import_ink(&drawing(), "Ink recovery")
        .expect("import");
    let mut session = Session::open(&vault, note.document, note.capture).expect("session");
    let mut independent = vault.open_note(note.document).expect("note");
    independent
        .set_draft(format!(
            "{}\nIndependent note edit.\n",
            independent.state().source
        ))
        .expect("draft");
    independent.save_draft().expect("independent save");
    let saved = session
        .apply(&vault, move_a(40.0))
        .expect("original saves despite note conflict");
    assert!(!saved.note_updated);
    let recoveries = session.recoveries(&vault).expect("recovery inventory");
    assert!(!recoveries.is_empty());
    drop(session);
    let mut reopened =
        Session::open(&vault, note.document, note.capture).expect("old embed reopens exactly");
    let recovered = reopened
        .recover(&vault, &recoveries[0].candidate)
        .expect("explicit recovery");
    assert_eq!(recovered.capture, saved.capture);
    assert!(!recovered.note_updated);
    reopened
        .link_latest(&vault)
        .expect("explicit current note link");
    let current = vault.open_note(note.document).expect("note after recovery");
    assert!(current.state().source.contains("Independent note edit."));
    assert!(current.state().source.contains(&target(saved.capture)));
    assert_eq!(
        vault.ink_document(note.capture).expect("old pin").pages[0].layers[0].strokes[0]
            .offset
            .x,
        0.0
    );
}

#[test]
fn concurrent_editor_never_overwrites_a_saved_drawing_revision() {
    let (_directory, vault) = vault();
    let note = vault
        .import_ink(&drawing(), "Ink contention")
        .expect("import");
    let mut first = Session::open(&vault, note.document, note.capture).expect("first");
    let mut second = Session::open(&vault, note.document, note.capture).expect("second");
    let winner = first
        .apply(&vault, move_a(10.0))
        .expect("first save")
        .capture;
    assert!(second.apply(&vault, move_a(20.0)).is_err());
    assert_eq!(vault.latest_ink(winner.source()).expect("current"), winner);
    assert_eq!(
        vault.ink_document(winner).expect("winning drawing").pages[0].layers[0].strokes[0]
            .offset
            .x,
        10.0
    );
    let recovery = second
        .recoveries(&vault)
        .expect("losing gesture retained")
        .into_iter()
        .find(|recovery| recovery.strokes == 1)
        .expect("finalized losing gesture");
    let copy = second
        .recover_as_copy(&vault, &recovery.candidate)
        .expect("explicit recovery fork");
    let copy = vault
        .ink_document(copy.capture)
        .expect("editable recovered copy");
    assert_eq!(copy.pages[0].layers[0].strokes[0].offset.x, 20.0);
    assert_eq!(copy.pages[0].layers[0].strokes[0].id, "stroke-a");
    assert_eq!(
        vault.latest_ink(winner.source()).expect("winner unchanged"),
        winner
    );
}

#[test]
fn raster_mapping_checks_painted_paths_not_nearest_stroke_or_box() {
    let document = drawing();
    let selection = raster::Selection {
        page: 0,
        layer: "layer-1".to_owned(),
        region: raster::Rect {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 200.0,
        },
    };
    let raster = raster::render(&document, &selection).expect("raster");
    assert_eq!(
        raster
            .mapping
            .locate(raster::Rect {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0
            })
            .expect("whole raster"),
        ["stroke-a"]
    );
    assert!(
        raster
            .mapping
            .locate(raster::Rect {
                x: 0.05,
                y: 0.8,
                width: 0.1,
                height: 0.1
            })
            .expect("off diagonal")
            .is_empty()
    );
    let answer = serde_json::json!({"status":"complete","text":"café λ","segments":[{"start":0,"end":"café λ".len()-1,"location":{"kind":"region","frame":"normalized","x":0.0,"y":0.0,"width":1.0,"height":1.0},"block":{"reading":"structure","identity":"page-0/block-1","label":"formula","order":0}}],"scores":[],"alternatives":[]});
    let mapped = recognition::map_answer(answer.clone(), &raster.mapping).expect("mapped answer");
    assert_eq!(
        mapped["segments"][0]["location"]["strokes"],
        serde_json::json!(["stroke-a"])
    );
    assert_eq!(
        mapped["segments"][0]["block"],
        answer["segments"][0]["block"]
    );
    assert_eq!(mapped["text"], "café λ");
    assert_eq!(
        mapped["status"], "complete",
        "a region read whole is complete for the region it covers"
    );
    assert!(
        mapped.get("page").is_none(),
        "the derived raster's report is not ink-page provenance"
    );
    let mut off_ink = answer;
    off_ink["segments"][0]["location"] = serde_json::json!({"kind":"region","frame":"normalized","x":0.05,"y":0.8,"width":0.1,"height":0.1});
    assert!(recognition::map_answer(off_ink, &raster.mapping).is_err());
}

#[test]
fn page_only_output_retains_raster_frames_and_rebases_unread_regions() {
    let mut document = drawing();
    let mut second = document.pages[0].clone();
    second.id = "page-2".to_owned();
    second.frame.width = 200.0;
    second.frame.height = 400.0;
    second.layers[0].id = "layer-2".to_owned();
    second.layers[0].strokes[0] = stroke("stroke-b", (10.0, 10.0), (110.0, 90.0));
    document.pages.push(second);
    let selection = raster::Selection {
        page: 1,
        layer: "layer-2".to_owned(),
        region: raster::Rect {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 200.0,
        },
    };
    let image = raster::render(&document, &selection).expect("cropped second page");
    let detection = serde_json::json!({
        "identity":"page-0/detection-4", "label":"formula", "order":null,
        "region":{"kind":"region","frame":"normalized","x":0.25,"y":0.5,"width":0.5,"height":0.25}
    });
    let empty = serde_json::json!({"status":"complete", "text":"", "segments":[], "page":{
        "index":0, "source-width":image.width, "source-height":image.height,
        "processed-width":image.height, "processed-height":image.width,
        "orientation-ccw-degrees":90,"nonlinear-unwarping":false,
        "coverage-basis":"detected-blocks-not-exhaustive-page","missing":[],"detections":[]
    }});
    let mapped = recognition::map_answer(empty.clone(), &image.mapping).expect("empty report");
    assert_eq!(
        mapped["page"]["index"], 1,
        "retain the no-detection report on the selected page"
    );
    assert!(
        mapped.get("coverage").is_none(),
        "no detection is not full coverage"
    );
    let mut unread = empty;
    unread["status"] = "partial".into();
    unread["coverage"] = serde_json::json!({"completed":0,"total":1});
    unread["page"]["missing"] = serde_json::json!([detection]);
    unread["page"]["detections"] = unread["page"]["missing"].clone();
    let mapped = recognition::map_answer(unread, &image.mapping).expect("unread report");
    assert_eq!(mapped["status"], "partial");
    assert_eq!(mapped["segments"], serde_json::json!([]));
    let report: mneme_core::RecognitionPageReport =
        serde_json::from_value(mapped["page"].clone()).expect("engine report schema");
    let coverage = mneme_core::RecognitionCoverage::new(0, 1).expect("partial coverage");
    let page = report.bind(Some(coverage)).expect("valid report");
    assert_eq!(page.source_dimensions(), (image.width, image.height));
    assert_eq!(page.processed_dimensions(), (image.height, image.width));
    assert_eq!(page.missing()[0].identity(), "page-1/detection-4");
    assert_eq!(page.detections(), page.missing());
    assert_eq!(
        page.missing()[0].location(1),
        mneme_core::MediaLocation::PageRegion {
            page: 1,
            frame: mneme_core::CoordinateFrame::Normalized,
            x: 0.1675,
            y: 0.125,
            width: 0.265,
            height: 0.05375,
        }
    );
}

#[test]
fn another_actor_reuses_the_same_raster_and_map_without_a_commit() {
    let (_directory, author) = vault();
    let capture = author
        .import_ink(&drawing(), "Shared raster")
        .expect("import")
        .capture;
    let selection = raster::Selection {
        page: 0,
        layer: "layer-1".to_owned(),
        region: raster::Rect {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 200.0,
        },
    };
    let (image, artifacts) =
        super::recognition::retain_raster(&author, capture, &selection).expect("author raster");
    let workspace = author.open_workspace_handle().expect("workspace");
    let before = workspace.current_revision().expect("revision before reuse");
    let reader =
        crate::notes::Vault::open(workspace.root(), "second-editor", author.scope().clone());
    let (reused, pins) = super::recognition::retain_raster(&reader, capture, &selection)
        .expect("reuse across actors");
    assert_eq!(pins.image, artifacts.image);
    assert_eq!(pins.mapping, artifacts.mapping);
    assert_eq!(reused.bytes, image.bytes);
    assert_eq!(
        workspace.current_revision().expect("revision after reuse"),
        before
    );
}

#[test]
fn embed_update_leaves_citations_code_and_other_embeds_unchanged() {
    let old = "mneme-ink:11111111111111111111111111111111/22222222222222222222222222222222";
    let new = "mneme-ink:11111111111111111111111111111111/33333333333333333333333333333333";
    let source = format!(
        "![drawing]({old})\n[exact citation]({old})\n`![literal]({old})`\n```md\n![code]({old})\n```\nimage::{old}[drawing]\n"
    );
    let expected = format!(
        "![drawing]({new})\n[exact citation]({old})\n`![literal]({old})`\n```md\n![code]({old})\n```\nimage::{new}[drawing]\n"
    );
    assert_eq!(
        replace_embeds(&source, mneme_notes::Format::Markdown, old, new).as_deref(),
        Some(expected.as_str())
    );
}

const OLD_INK: &str = "mneme-ink:11111111111111111111111111111111/22222222222222222222222222222222";
const NEW_INK: &str = "mneme-ink:11111111111111111111111111111111/33333333333333333333333333333333";

/// `source` with every `OLD` replaced by the old target and every `NEW` by the new one.
fn with_targets(source: &str) -> String {
    source.replace("OLD", OLD_INK).replace("NEW", NEW_INK)
}

fn markdown_embeds(source: &str) -> Option<String> {
    replace_embeds(
        &with_targets(source),
        mneme_notes::Format::Markdown,
        OLD_INK,
        NEW_INK,
    )
}

#[test]
fn a_markdown_thematic_break_is_not_code() {
    assert_eq!(
        markdown_embeds("![first](OLD)\n\n----\n\n![second](OLD)\n"),
        Some(with_targets("![first](NEW)\n\n----\n\n![second](NEW)\n"))
    );
    assert_eq!(
        markdown_embeds("Intro\n\n----\n\n![drawing](OLD)\n"),
        Some(with_targets("Intro\n\n----\n\n![drawing](NEW)\n"))
    );
}

#[test]
fn an_ordered_item_not_numbered_one_leaves_a_following_fence_top_level() {
    assert_eq!(
        markdown_embeds("paragraph\n2. ordinary\n   ~~~\n![code](OLD)\n"),
        None,
        "`2.` continues the paragraph, so the fence holds the embed"
    );
    assert_eq!(
        markdown_embeds("paragraph\n1. ordinary\n   ~~~\n![prose](OLD)\n"),
        Some(with_targets(
            "paragraph\n1. ordinary\n   ~~~\n![prose](NEW)\n"
        )),
        "the item numbered 1 holds the fence, and the line ends both"
    );
}

#[test]
fn an_indented_rule_does_not_end_an_inline_code_span() {
    assert_eq!(
        markdown_embeds("start ``open\n    ___\n![code](OLD)\nend``\n"),
        None
    );
    assert_eq!(
        markdown_embeds("start ``open\n   ___\n![prose](OLD)\nend``\n"),
        Some(with_targets("start ``open\n   ___\n![prose](NEW)\nend``\n"))
    );
}

#[test]
fn a_blank_line_ends_an_empty_list_item_before_its_fence() {
    assert_eq!(
        markdown_embeds("-\n\n  ~~~\n[[Old]]\n![ink](OLD)\n~~~\n"),
        None,
        "the fence is top-level, so it holds the embed"
    );
    assert_eq!(
        markdown_embeds("-\n\n  ~~~\n![code](OLD)\n~~~\n![prose](OLD)\n"),
        Some(with_targets(
            "-\n\n  ~~~\n![code](OLD)\n~~~\n![prose](NEW)\n"
        ))
    );
}

#[test]
fn an_empty_item_after_another_list_ends_before_its_fence() {
    assert_eq!(
        markdown_embeds("- a\n+\n\n  ~~~\n[[Old]]\n![ink](OLD)\n~~~\n"),
        None,
        "`+` starts its own empty item, so the fence is top-level"
    );
    assert_eq!(
        markdown_embeds("- a\n+\n\n  ~~~\n![code](OLD)\n~~~\n![prose](OLD)\n"),
        Some(with_targets(
            "- a\n+\n\n  ~~~\n![code](OLD)\n~~~\n![prose](NEW)\n"
        ))
    );
}

#[test]
fn a_link_reference_definition_over_lines_does_not_join_the_next_paragraph() {
    assert_eq!(
        markdown_embeds("[ref]:\n /a`b\n`[[Old]] ![ink](OLD)`\n"),
        None,
        "the definition ends at its destination, so the span holds the embed"
    );
    assert_eq!(
        markdown_embeds("[ref]:\n /a\n2. list\n   ~~~\n![prose](OLD)\n"),
        Some(with_targets(
            "[ref]:\n /a\n2. list\n   ~~~\n![prose](NEW)\n"
        )),
        "the list opens after the definition, and the line ends its fence"
    );
}

#[test]
fn a_link_reference_definition_does_not_join_the_next_paragraph() {
    assert_eq!(
        markdown_embeds("[ref]: /a`b\n`![ink](OLD)`\n"),
        None,
        "the span on the second line holds the embed"
    );
    assert_eq!(
        markdown_embeds("[ref]: /url\n2. list\n   ~~~\n![prose](OLD)\n"),
        Some(with_targets(
            "[ref]: /url\n2. list\n   ~~~\n![prose](NEW)\n"
        )),
        "the list opens after the definition, and the line ends its fence"
    );
}

#[test]
fn a_setext_underline_ends_a_label_before_the_next_definition() {
    assert_eq!(
        markdown_embeds("[a\n===\n[r]: /x`y\n`[[Old]] ![ink](OLD)`\n"),
        None,
        "`[a` is a heading, so `[r]:` defines and the span holds the embed"
    );
    assert_eq!(
        markdown_embeds("[a\n===\n[r]: /x`y\n`![code](OLD)` ![prose](OLD)\n"),
        Some(with_targets(
            "[a\n===\n[r]: /x`y\n`![code](OLD)` ![prose](NEW)\n"
        ))
    );
}

#[test]
fn a_fence_marker_inside_an_html_comment_opens_nothing() {
    assert_eq!(
        markdown_embeds("<!--\n~~~\n-->\n\n~~~\n[[Old]] ![ink](OLD)\n~~~\n"),
        None,
        "the real fence holds the embed"
    );
    assert_eq!(
        markdown_embeds("<!--\n~~~\n-->\n\n~~~\n![code](OLD)\n~~~\n![prose](OLD)\n"),
        Some(with_targets(
            "<!--\n~~~\n-->\n\n~~~\n![code](OLD)\n~~~\n![prose](NEW)\n"
        ))
    );
}

#[test]
fn a_backtick_in_a_link_destination_opens_no_code_span() {
    assert_eq!(
        markdown_embeds("[x](/a`b)\n`[[Old]] ![ink](OLD)`\n"),
        None,
        "the link forms first, so the next line's span holds the embed"
    );
    assert_eq!(
        markdown_embeds("<http://a`b> `![code](OLD)` ![prose](OLD)\n"),
        Some(with_targets("<http://a`b> `![code](OLD)` ![prose](NEW)\n"))
    );
}

#[test]
fn a_lone_raw_text_closing_tag_starts_an_html_block() {
    assert_eq!(
        markdown_embeds("</pre>\n~~~\n\n~~~\n[[Old]] ![ink](OLD)\n~~~\n"),
        None,
        "the first `~~~` is the block's, so the real fence holds the embed"
    );
    assert_eq!(
        markdown_embeds("</pre>\n~~~\n\n~~~\n![code](OLD)\n~~~\nafter [[Edit]] ![prose](OLD)\n"),
        Some(with_targets(
            "</pre>\n~~~\n\n~~~\n![code](OLD)\n~~~\nafter [[Edit]] ![prose](NEW)\n"
        ))
    );
}

#[test]
fn a_quoted_link_destination_on_the_next_line_skips_the_quote_marker() {
    assert_eq!(
        markdown_embeds("> [x](\n> /a`b)\n> `[[Old]] ![ink](OLD)`\n"),
        None,
        "the `>` is the quote's, so the link ends and the span holds the embed"
    );
    assert_eq!(
        markdown_embeds("> [x](\n> /a`b)\n> `![code](OLD)` ![prose](OLD)\n"),
        Some(with_targets(
            "> [x](\n> /a`b)\n> `![code](OLD)` ![prose](NEW)\n"
        ))
    );
}

#[test]
fn markdown_fenced_code_follows_the_shared_fence_rule() {
    assert_eq!(
        markdown_embeds("````md\n```\n![code](OLD)\n```\n![code](OLD)\n````\n"),
        None
    );
    assert_eq!(
        markdown_embeds("~~~\n```\n![code](OLD)\n~~~\n![prose](OLD)\n"),
        Some(with_targets("~~~\n```\n![code](OLD)\n~~~\n![prose](NEW)\n"))
    );
    assert_eq!(
        markdown_embeds("```\n~~~\n![code](OLD)\n``` not a closer\n![code](OLD)\n"),
        None
    );
}

#[test]
fn asciidoc_listing_literal_and_comment_blocks_keep_their_embeds() {
    let source = with_targets(
        "image::OLD[drawing]\n----\nimage::OLD[listing]\n----\n....\nimage::OLD[literal]\n....\n////\nimage::OLD[comment]\n////\n",
    );
    let expected = with_targets(
        "image::NEW[drawing]\n----\nimage::OLD[listing]\n----\n....\nimage::OLD[literal]\n....\n////\nimage::OLD[comment]\n////\n",
    );
    assert_eq!(
        replace_embeds(&source, mneme_notes::Format::AsciiDoc, OLD_INK, NEW_INK),
        Some(expected)
    );
}

fn asciidoc_embeds(source: &str) -> Option<String> {
    replace_embeds(
        &with_targets(source),
        mneme_notes::Format::AsciiDoc,
        OLD_INK,
        NEW_INK,
    )
}

#[test]
fn a_run_followed_by_a_no_break_space_does_not_close_a_markdown_fence() {
    assert_eq!(
        markdown_embeds("```\n![code](OLD)\n```\u{a0}\n![code](OLD)\n```\n![prose](OLD)\n"),
        Some(with_targets(
            "```\n![code](OLD)\n```\u{a0}\n![code](OLD)\n```\n![prose](NEW)\n"
        ))
    );
}

#[test]
fn multi_backtick_code_spans_keep_their_embeds() {
    assert_eq!(
        markdown_embeds("``![not](OLD)`` ```a `` ![not](OLD)``` ![yes](OLD)\n"),
        Some(with_targets(
            "``![not](OLD)`` ```a `` ![not](OLD)``` ![yes](NEW)\n"
        ))
    );
    assert_eq!(
        markdown_embeds("`` ![yes](OLD) `\n"),
        Some(with_targets("`` ![yes](NEW) `\n"))
    );
    assert_eq!(
        asciidoc_embeds("``image::OLD[not]`` image::OLD[yes]\n"),
        Some(with_targets("``image::OLD[not]`` image::NEW[yes]\n"))
    );
}

#[test]
fn an_asciidoc_block_closes_only_at_its_own_delimiter() {
    assert_eq!(
        asciidoc_embeds("----\n....\nimage::OLD[listing]\n----\nimage::OLD[after]\n"),
        Some(with_targets(
            "----\n....\nimage::OLD[listing]\n----\nimage::NEW[after]\n"
        ))
    );
    assert_eq!(
        asciidoc_embeds("//// explanation\nimage::OLD[prose]\n"),
        Some(with_targets("//// explanation\nimage::NEW[prose]\n"))
    );
}

#[test]
fn asciidoc_comment_lines_keep_their_embeds() {
    assert_eq!(
        asciidoc_embeds("// image::OLD[comment]\nimage::OLD[prose]\n"),
        Some(with_targets("// image::OLD[comment]\nimage::NEW[prose]\n"))
    );
}

#[test]
fn fences_follow_their_containers_in_order() {
    // A quote inside a list item: the indented quoted line is code.
    assert_eq!(
        markdown_embeds("- > ~~~\n  > ![code](OLD)\n  > ~~~\n![prose](OLD)\n"),
        Some(with_targets(
            "- > ~~~\n  > ![code](OLD)\n  > ~~~\n![prose](NEW)\n"
        ))
    );
    // An unquoted line ends the quote and its fence.
    assert_eq!(
        markdown_embeds("> ~~~\n> ![code](OLD)\n![prose](OLD)\n"),
        Some(with_targets("> ~~~\n> ![code](OLD)\n![prose](NEW)\n"))
    );
}

#[test]
fn inline_code_spans_cross_soft_breaks_and_skip_escaped_openers() {
    assert_eq!(
        markdown_embeds("a ``open\n![code](OLD)\nclose`` ![prose](OLD)\n"),
        Some(with_targets(
            "a ``open\n![code](OLD)\nclose`` ![prose](NEW)\n"
        ))
    );
    assert_eq!(
        markdown_embeds("\\` ![prose](OLD) `![code](OLD)`\n"),
        Some(with_targets("\\` ![prose](NEW) `![code](OLD)`\n"))
    );
    assert_eq!(
        markdown_embeds("---\nnotes: |\n  ~~~\n---\n~~~\n![code](OLD)\n~~~\n"),
        None,
        "front matter does not reverse the body's fence state"
    );
}

#[test]
fn a_fence_nine_containers_deep_is_not_closed_by_one_eight_deep() {
    let nine = "> ".repeat(9);
    let eight = "> ".repeat(8);
    assert_eq!(
        markdown_embeds(&format!("{nine}~~~\n{eight}~~~\n{eight}![code](OLD)\n")),
        None,
        "the eight-deep run opens a fence of its own"
    );
}

#[test]
fn a_lone_underscore_continues_an_inline_code_span() {
    assert_eq!(
        markdown_embeds("start ``open\n_\n![code](OLD)\nend``\n"),
        None
    );
    assert_eq!(
        markdown_embeds("start ``open\n___\n![prose](OLD)\nend``\n"),
        Some(with_targets("start ``open\n___\n![prose](NEW)\nend``\n")),
        "three underscores are a thematic break that ends the paragraph"
    );
}

#[test]
fn only_image_targets_with_a_plain_unescaped_label_are_embeds() {
    let links = "[a](OLD) ".repeat(50);
    assert_eq!(
        markdown_embeds(&format!(
            "{links}![c](OLD) [d](OLD) ![e [x](y) f](OLD) \\![g](OLD) ![h](OLD)\n"
        )),
        Some(with_targets(&format!(
            "{links}![c](NEW) [d](OLD) ![e [x](y) f](OLD) \\![g](OLD) ![h](NEW)\n"
        )))
    );
}
