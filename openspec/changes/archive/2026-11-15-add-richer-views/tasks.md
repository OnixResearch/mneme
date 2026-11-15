## Implementation

- [x] 1.1 Add per-vault property kinds, value validation with specific refusal reasons, and strict relation-link parsing; covered by `declared_kinds_refuse_values_with_specific_reasons` and property parser unit cases.
- [x] 1.2 Add a bounded iterative formula parser/evaluator and bounded list, gallery and calendar layouts, plus relation count/sum/min/max rollups and incomplete-result messages; covered by `mneme-notes` formula/query unit tests and `all-layouts-and-formulas-run-over-a-real-vault` / `relation-rollups-and-incomplete-views-report-coverage`.
- [x] 1.3 Make table cells editable through the existing open-note undo path or the guarded other-note vault command; persist declared kinds in the vault `property-types` section; covered by `table_edit_updates_the_open_source_as_one_undo_step`, `another_note_cell_commit_refuses_a_persisted_draft` and `declared_number_type_is_kept_per_vault_and_rejects_bad_cell_text`.
- [x] 1.4 Render list, gallery pinned-image covers with missing-name fallback, calendar month grids and formula cells; covered by `gallery_calendar_and_formula_blocks_render_in_the_note` and visual captures on display `:91`.
- [x] 1.5 Add and register the `ui/views` acceptance suite, real-vault fixture, required-capability mapping and `add-richer-views` OpenSpec change; strict OpenSpec validation passes.

## Verification

- `cargo fmt -p mneme-notes -p mneme-desktop -p mneme-eval -p mneme-cli`: passed.
- `cargo clippy --offline --all-targets -p mneme-notes -p mneme-desktop -p mneme-eval -p mneme-cli -- -D warnings`: passed.
- `cargo test --offline -q -p mneme-notes -p mneme-desktop -p mneme-eval`: passed (all reported targets).
- Required acceptance command: 349 cases passed; the only 5 failures are the permitted `evaluation/baselines` comparator self-tests whose committed fixture-manifest digest is stale. `richer-views` and all three new cases passed. The baseline is integrator-owned and was not edited.
- Strict Octet profile: `Status: clean`, zero findings/warnings/errors. Full-catalog pass listed no new findings outside accepted families.
- `node scripts/openspec.mjs validate add-richer-views --strict`: passed.
- `npm run check`: blocked in `check-docs`; it reports this and other active changes as unlisted, and reports a pre-existing missing archived accessibility link. The integrator owns docs scope/counts and README/spec indexes; see the isolated-integration limitation in `design.md`.
- Visual check on display `:91`: table edit changed `Project.hours` from 9 to 12 and recomputed the formula cell from 19 to 25; gallery cards showed the missing-cover property name; calendar rendered a bounded May 2026 month grid. Captures: `/tmp/mneme-bench/views-final-formula.png`, `views-final-gallery.png`, `views-final-calendar.png`.
