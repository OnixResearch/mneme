# Tasks: add-native-ink

All boxes remain unchecked until the integration owner records relevant
source-bound verification. Source implementation alone is not completion.

## 1. Original and custody

- [x] 1.1 Integrate and verify the bounded pure ink model, immutable source inventory and observed capability promotion. Receipt: `cargo test --locked -p mneme-desktop --lib model::media::ink::tests --all-features` 5 passed (includes `observed_pen_capabilities_accumulate_and_admit_only_observed_axes`); `cargo test --locked -p mneme-notes --lib linking::media::tests` 7 passed; `mneme eval run` report `/tmp/mneme-bench/qualify-ink/acceptance.json` satisfied with 510/510 cases and `ui/native-ink` passed.
- [x] 1.2 Verify write/move/erase/undo/redo, reopen and exact old citations using model tests and `ui/native-ink`. Receipt: model 5 passed plus `cargo test --locked -p mneme-desktop --lib ink --all-features` 33 passed (includes `shell::ink::tests` 4 and `finalized_edits_are_immutable_and_reopen_with_stable_ids`); `ui/native-ink` case `finalized-ink-reopens-after-move-erase-undo-redo` passed; desktop close/reopen kept pin `b969ef35…` with its 7 strokes; `mneme ink history` listed 18 exact pins; two exports of the same pin were byte-identical (`sha256 db1a58ed…`) and the old pin exported different bytes (empty revision, `sha256 e0c7c82d…`).
- [x] 1.3 Verify interrupted publication, explicit recovery, divergent recovery as another note and independent note-prose preservation. Receipt: `model::media::ink::tests::note_conflict_keeps_finalized_original_and_recoverable_journal` and `concurrent_editor_never_overwrites_a_saved_drawing_revision` passed; `ui/native-ink` case `interrupted-note-publication-keeps-finalized-ink` passed (recovery preserves independently authored prose and the explicit saved pin).

## 2. Native surfaces

- [x] 2.1 Verify desktop Iced drawing, continuous erasing, selection/move and zoom/pan through actual input, not a model-only test. Receipt: XTEST gestures on Xvfb `:96` against the a348e01 desktop build: five strokes (`04-stroke1.png`, `05-letters.png`); one erase drag removed four intersecting strokes, then undo restored and redo re-erased them (`11-erase-diag.png`, `12-undo-erase.png`, `13-redo-erase.png`); selecting 1 and 4/5 strokes and moving them +30,+40 px saved a new pin and undo restored (`15-selected.png`, `16-moved.png`, `17`/`18`); zoom by `+` and wheel, pan in Navigate, then new strokes landed within 1–2 px of the pointer at scale 1.24 (`18-zoomed.png`, `19-panned.png`, `20-drawn-after-zoom.png`, measured pixel extents in `22-vertical-clean.png`); close and reopen preserved all strokes and the exact pin (`24-reopened.png`). Defect found and fixed: the ink pane unmounted its canvas for every finalized gesture (placeholder "Saving/opening retained ink…"), which reflowed the input bounds and recorded a stale first sample; the surface now applies the bounded original in place with the failing-first test `shell::desktop::tests::ink::a_finalized_gesture_keeps_the_drawing_surface_and_publishes_its_stroke` (red before, green after) and the rebuilt desktop keeps the canvas mounted while saving (`42-fixed-save-inflight.png`). Remaining gap: a stroke started in the same frame as a status/message line-count change can still carry one stale first sample; reordering the status text below the canvas was attempted and reverted because the Fill canvas overlapped it.
- [ ] 2.2 Integrate the Activity and Gradle-free Java/dex hooks; verify raw touch before Gesture, bridge coordinates, session fencing and suspend/resume on Android.
- [ ] 2.3 Verify on a physical pen-capable device, retaining actual tool/axes evidence and recording unavailable pressure/tilt accurately. Desktop half, 2026-11-18 (the Pixel half stays open): aspen3's ELAN9008 stylus on niri 26.04 at eDP-1 scale 1.75 drew through `crates/mneme-tablet`; `/tmp/mneme-bench/pen/vault` stores 8 consecutive `input: stylus` strokes (185–3176 samples, 0.7–12.8 s) with reported pressure up to 0.88 and tilt_x up to 36.2°, and `capabilities` became `has_stylus/has_pressure/has_tilt: true`. The owner confirmed ink lands under the held tip after the iced canvas-transform patch (`brittonr/iced@92cf9ec`); before it, ink drew about 2–3 cm up and left of the tip, with the mouse too. Mouse strokes at four page positions on Xvfb with `WINIT_X11_SCALE_FACTOR=1.75` centred within 0.5 px of the pointer (one stroke started 10 px late, which XTEST can do; its centre was 4.5 px off). This ELAN pen has no eraser end, so the eraser path is covered only by `the_stylus_eraser_end_erases_while_the_writing_tool_stays_chosen` and the `pen::tests` mapping tests.

## 3. Recognition and shared review

- [ ] 3.1 Integrate the pinned shared handwriting worker and engine partial/coverage/page metadata, including empty page-only output.
- [ ] 3.2 Verify deterministic raster/map retention, selected-region real recognition and exact page/layer/stroke search navigation.
- [ ] 3.3 Verify reading labels, stale alignment after move/erase, deliberate new recognition versions, old citations and human-correction precedence.
- [ ] 3.4 Record platform recognizer evaluation and confirm no unreviewed ML Kit dependency or language-model download is introduced.

## 4. Scope, exchange and compatibility

- [ ] 4.1 Verify scope/forget barriers for original JSON, journals, PNG/map derivatives and recognized text, including a running/late worker.
- [ ] 4.2 Verify signed exchange of editable originals, raster maps and recognized text, and run existing large-media transfer/forget scenarios.
- [x] 4.3 Verify normal note hyperlinks/embeds, JSON Canvas file cards and unchanged supported-subset JSON Canvas round trips. Receipt: `ui/canvas` cases `obsidian-round-trip-keeps-unknown-fields`, `mneme-save-is-json-canvas`, `folder-rename-rewrites-file-card`, `geometry-hit-test-and-edge-anchors` all passed in the same acceptance report; `model::media::ink::tests::embed_update_leaves_citations_code_and_other_embeds_unchanged` passed; no JSON Canvas node kind or interchange field was added (ink is addressed by its ordinary note path).
- [ ] 4.4 Verify HTML/PDF ink omission labels rather than broken-image claims.

## 5. Qualification and closeout

- [x] 5.1 Run targeted Rust/native ink suites, strict acceptance and strict active OpenSpec validation; record exact commands and outcomes. Receipt: `cargo test --locked -p mneme-desktop --lib ink --all-features` 33 passed; `cargo test --locked -p mneme-notes --lib linking::media::tests` 7 passed; `mneme eval run --fixtures fixtures/evaluation --required acceptance/required-capabilities.json --report /tmp/mneme-bench/qualify-ink/acceptance.json` satisfied (510 passed, 0 failed; `ui/native-ink` passed); `node scripts/openspec.mjs validate add-native-ink --strict --no-interactive` valid.
- [ ] 5.2 Integrate plan/capability inventory and source-bound receipts without weakening gates.
- [ ] 5.3 Archive and populate the baseline only after implementation and required native/model/physical evidence exist.
