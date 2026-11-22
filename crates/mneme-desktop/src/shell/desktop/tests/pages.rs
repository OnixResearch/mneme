//! Synthetic UI-state edges; these do not qualify rasterization or OCR accuracy.

use super::*;

fn capture() -> mneme_core::SourcePin {
    mneme_core::SourcePin::new(
        mneme_core::RecordId::from_bytes([0xa1; 16]),
        mneme_core::RevisionId::from_bytes([0xb1; 16]),
    )
}

fn region(page: u32) -> mneme_core::MediaLocation {
    mneme_core::MediaLocation::PageRegion {
        page,
        frame: mneme_core::CoordinateFrame::Normalized,
        x: 0.25,
        y: 0.1,
        width: 0.5,
        height: 0.2,
    }
}

fn install_review(state: &mut State) -> mneme_core::SourcePin {
    let document = state.controller.as_ref().expect("note").state();
    let text = mneme_core::SourcePin::new(
        mneme_core::RecordId::from_bytes([0xc1; 16]),
        mneme_core::RevisionId::from_bytes([0xd1; 16]),
    );
    state.media.review = Some(mneme_desktop::model::media::Review {
        document: document.document,
        revision: document.revision,
        media: vec![mneme_desktop::model::media::Medium {
            kind: mneme_notes::linking::media::Medium::Pages,
            pin: capture(),
            original: mneme_desktop::model::media::Original::Retained,
            media_type: Some("application/pdf".to_owned()),
            extent: Some(mneme_core::MediaExtent::Pages { page_count: 2 }),
            frame: None,
            selected: vec![mneme_desktop::model::media::Text {
                pin: text,
                content: Ok("quartz".to_owned()),
                is_corrected: false,
                is_alignment_invalidated: false,
                segments: vec![mneme_desktop::model::media::Segment {
                    span: mneme_core::SourceSpan::new(0, 5).expect("span"),
                    text: "quartz".to_owned(),
                    location: Some(region(1)),
                    block: None,
                }],
                model: "synthetic UI state".to_owned(),
                covers: mneme_core::CapturePart::Whole,
                coverage: (2, 2),
                provenance: "synthetic".to_owned(),
                telemetry: Vec::new(),
                page: None,
                machine_output: None,
            }],
            alternatives: Vec::new(),
        }],
    });
    text
}

#[test]
fn a_focused_second_page_never_highlights_or_loads_the_first_page() {
    let (_temp, mut state) = demo_state();
    let text = install_review(&mut state);
    let _ = update(
        &mut state,
        Message::Media(editing::media::Event::Focus {
            capture: capture(),
            text,
            segment: 0,
        }),
    );
    let shown = state
        .pages
        .preview
        .as_ref()
        .expect("second page preview request");
    assert_eq!((shown.capture, shown.page), (capture(), 1));
    assert_eq!(
        state
            .media
            .focus
            .as_ref()
            .and_then(|focus| focus.location.clone()),
        Some(region(1))
    );
    let original_generation = state.pages.preview_generation;
    let _ = update(
        &mut state,
        Message::Pages(editing::pages::Event::View {
            capture: capture(),
            page: 2,
        }),
    );
    assert_eq!(
        state.pages.preview_generation, original_generation,
        "an out-of-extent page never supersedes the displayed page"
    );
    assert_eq!(
        state
            .pages
            .preview
            .as_ref()
            .expect("second page retained")
            .page,
        1
    );
}

#[test]
fn manual_page_navigation_stays_put_until_another_passage_is_focused() {
    let (_temp, mut state) = demo_state();
    let text = install_review(&mut state);
    let _ = update(
        &mut state,
        Message::Media(editing::media::Event::Focus {
            capture: capture(),
            text,
            segment: 0,
        }),
    );
    let _ = update(
        &mut state,
        Message::Pages(editing::pages::Event::View {
            capture: capture(),
            page: 0,
        }),
    );
    let _ = editing::pages::preview::follow_focus(&mut state);
    assert_eq!(
        state
            .pages
            .preview
            .as_ref()
            .expect("manually selected page")
            .page,
        0
    );
    let focus = state
        .media
        .focus
        .as_ref()
        .expect("original navigation target");
    assert_eq!(focus.capture, capture());
    assert!(
        focus.location.is_none(),
        "another page must not inherit the old highlight"
    );
    let _ = update(
        &mut state,
        Message::Media(editing::media::Event::Focus {
            capture: capture(),
            text,
            segment: 0,
        }),
    );
    assert_eq!(state.pages.preview.as_ref().expect("passage page").page, 1);
    assert_eq!(
        state
            .media
            .focus
            .as_ref()
            .and_then(|focus| focus.location.as_ref()),
        Some(&region(1))
    );
}

#[test]
fn editing_a_passage_opens_its_original_page_even_after_manual_navigation() {
    let (_temp, mut state) = demo_state();
    let text = install_review(&mut state);
    let _ = update(
        &mut state,
        Message::Pages(editing::pages::Event::View {
            capture: capture(),
            page: 0,
        }),
    );
    let _ = update(
        &mut state,
        Message::Media(editing::media::Event::Edit {
            capture: capture(),
            text,
            segment: 0,
        }),
    );
    assert_eq!(
        state
            .pages
            .preview
            .as_ref()
            .expect("edited passage's original")
            .page,
        1
    );
    assert_eq!(
        state
            .media
            .focus
            .as_ref()
            .and_then(|focus| focus.location.as_ref()),
        Some(&region(1))
    );
    let edit = state.media.edit.as_ref().expect("passage editor");
    assert_eq!(edit.text, text);
    assert_eq!(edit.buffer, "quartz");
}

#[test]
fn an_older_page_delivery_cannot_replace_a_newer_page_or_cross_cache_invalidation() {
    let (_temp, mut state) = demo_state();
    install_review(&mut state);
    let fence = editing::pages::Fence::of(&state).expect("current note");
    let _ = update(
        &mut state,
        Message::Pages(editing::pages::Event::View {
            capture: capture(),
            page: 0,
        }),
    );
    let first = state.pages.preview_generation;
    let _ = update(
        &mut state,
        Message::Pages(editing::pages::Event::View {
            capture: capture(),
            page: 1,
        }),
    );
    let stale = Message::Pages(editing::pages::Event::Preview {
        generation: first,
        fence: fence.clone(),
        capture: capture(),
        page: 0,
        outcome: Delivery::new(Err("old page read failed".to_owned())),
    });
    let _ = update(&mut state, stale);
    let shown = state.pages.preview.as_ref().expect("new page pending");
    assert_eq!(shown.page, 1);
    assert!(matches!(shown.pixels, Ok(None)));
    let current = state.pages.preview_generation;
    invalidate_content_caches(&mut state, "scope or forgetting changed");
    let _ = update(
        &mut state,
        Message::Pages(editing::pages::Event::Preview {
            generation: current,
            fence,
            capture: capture(),
            page: 1,
            outcome: Delivery::new(Err("pre-barrier page read failed".to_owned())),
        }),
    );
    assert!(
        state.pages.preview.is_none(),
        "a delayed pre-barrier delivery resurrected the page"
    );
}
