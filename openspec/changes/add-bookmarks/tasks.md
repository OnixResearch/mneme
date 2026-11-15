# Tasks: add-bookmarks

## 1. Desktop behavior

- [x] 1.1 Add stable note, heading and search targets with tested ordering, resolution and labels (`pins` unit tests and all four `ui/bookmarks` acceptance cases).
- [x] 1.2 Wire palette additions/removal, ordered sidebar controls, current-title lookup and per-vault prefs persistence (`palette_bookmarks_open_the_note_heading_and_both_search_modes`, `bookmarks_section_renders_notes_headings_and_searches`, and `ui/bookmarks`).
- [x] 1.3 Verify restart persistence, session-only fallback, rename following, missing-note removal and workspace isolation (`note_bookmarks_persist_per_vault_without_workspace_files`, `bookmarks_without_a_store_last_only_for_the_session`, `renamed_note_bookmark_uses_current_title_and_opens_stable_identity`, `archived_bookmark_is_missing_and_can_still_be_removed`, and acceptance cases).
- [x] 1.4 Verify the sidebar visually on display :80 with note, heading and search bookmarks (`/tmp/mneme-bench/bookmarks-final.png`).

## 2. Acceptance and records

- [x] 2.1 Register `ui/bookmarks` and its four required cases; all four passed in the CLI acceptance run (`/tmp/mneme-bench/bookmarks-acceptance.json`). The five `evaluation/baselines` comparator self-tests failed only on the fixture-manifest digest change allowed by the shared brief.
- [x] 2.2 Strict OpenSpec validation, isolated clippy, Rust tests, acceptance and Octet were run; OpenSpec, clippy, tests and strict Octet passed. `npm run check`/`check:tooling` were run but remain blocked by the integrator-owned `docs/plan.json` scope registry: it lacks `add-bookmarks / bookmarks` and also reports the existing unlisted `add-optional-inet-compute` change. No README/docs/plan/baseline files were changed.
