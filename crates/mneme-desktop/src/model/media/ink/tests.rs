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
    let (image, artifacts) = author
        .ink_raster(capture, &selection)
        .expect("author raster");
    let workspace = author.open_workspace_handle().expect("workspace");
    let before = workspace.current_revision().expect("revision before reuse");
    let reader =
        crate::notes::Vault::open(workspace.root(), "second-editor", author.scope().clone());
    let (reused, pins) = reader
        .ink_raster(capture, &selection)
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
        replace_embeds(&source, old, new).as_deref(),
        Some(expected.as_str())
    );
}
