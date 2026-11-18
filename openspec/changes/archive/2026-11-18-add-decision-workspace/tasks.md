# Tasks: add-decision-workspace

Checkboxes record verification receipts: those produced by the qualification run
on `work/qualify-decisions`, then the integration on `work/core` (engine
`9f17d7e`) that completed 2.3, 3.3 and 4.3.

## 1. Canonical investigations

- [x] 1.1 Implement and verify the shared revisioned investigation boundary with alternatives, retained failed/inconclusive attempts, explicit attributed local/proposed choices and exact native/source references.
  Receipt: `cargo test --locked -p mneme-eval synthetic_research_acceptance` passed
  (`ui/research/retained-attempts-decisions-and-stale-edits`,
  `typed-edges-do-not-borrow-authority`); the CLI/library parity test compared
  the exact JSON projection from both surfaces; the native projection showed two
  alternatives, a retained failed and an unsupported-environment attempt, the
  attributed local decision and its scope; `research manifest-pilot` bound a
  retained report by exact pins.
- [x] 1.2 Verify typed edge meanings, target evidence validation, relation-specific cycles, historical immutability, stale proposal preservation and idempotent replay.
  Receipt: `ui/research/typed-edges-do-not-borrow-authority` and
  `retained-attempts-decisions-and-stale-edits` passed; the persisted suite case
  covers idempotent replay and historical projection. CLI `research put` of a
  stale edit exited 2 with "proposed edit remains" and the retained JSON still
  held the user's text; `research project-adr` refused a locally rewritten
  native lifecycle with the same preservation message.
- [x] 1.3 Verify current engine support/impact projection: decisive correction, independent support after withdrawal, final-support loss, contradiction, pruning, shared ancestry and bounded unknown consequences.
  Receipt: `ui/research/decisive-assumption-and-independent-support` and
  `summaries-share-one-ancestry-root` passed. The native projection displayed an
  accepted claim with `3 independent ancestry roots`, `shared ancestry false`,
  three eligible supports, per-decision impacts (`no change observed within
  coverage`, surviving eligible claims) and the coverage/omission line.

## 2. Native owners and interaction

- [x] 2.1 Verify faithful actual Cairn status capture and immutable accepted-ADR presentation; prove graph edits cannot accept or rewrite native authority.
  Receipt: actual `cairn adr import`/`adr accept`/`adr status` on this host
  produced an accepted receipt (`/tmp/mneme-bench/qualify-decisions/adr-store`,
  state `74bf782d…`, content `4a58b1ee…`). `research project-adr` captured that
  exact lifecycle/owner state with an exact committed receipt passage. The store
  file SHA-256 `a855cebe…a2` was unchanged before and after capture; a forged
  `lifecycle` PUT was refused and the committed ADR stayed `accepted`. Defect
  fixed: the status invocation passed a non-canonical digest and empty non-JSON
  input, so every capture failed; regression test
  `model::research::native::tests::status_capture_returns_the_actual_worker_receipt`.
- [x] 2.2 Verify native work artifacts remain separate from planning cues and that read/navigation actions never execute work or accept native decisions.
  Receipt: `ui/research/native-work-cues-remain-separate-from-owner-reports`
  passed. The native palette exposes only "Research: capture native Cairn status
  (never accept)"; the CLI exposes only read-only `project-adr`; opening notes,
  passages and investigations dispatched no work and accepted no decision.
- [x] 2.3 Verify the running native list/details/editor, keyboard and palette parity, visible focus/status and exact evidence-return path.
  Receipt: the qualification run drove list, details, structured editor, palette
  commands and the passage return path, with textual status/focus messages. On
  `work/core` the desktop opened an investigation whose decision cites a seeded
  accepted claim with three independent retained supports (`mneme research
  show` reports the same three). From the keyboard, Alt+8, Alt+Enter and
  Alt+Shift+Enter opened evidence `5151…` at its exact source pin, a second
  Alt+Shift+Enter stepped to `5353…`, and Alt+Left returned "to the originating
  investigation and selected revision". With the pointer, **Inspect exact
  evidence** opened `5555…` on source 2 and **Return to decision** returned the
  same way.

## 3. Passage citations

- [x] 3.1 Verify synthetic clip, committed selection, attach, copy, restart and exact reopen across note edit/rename with captured URL/time and explicit retained representation.
  Receipt: the running app clipped a synthetic HTML article through the
  operator fetcher (`captured: 2026-11-18T09:18:29Z`, source
  `https://example.invalid/synthetic-article`); selected bytes `156..187`,
  attached as `Organization on keep`, and copied
  `mneme-passage:c386…/156/187/…/captured-markdown` with the exact quote, URL and
  capture time. The note was edited, saved and renamed; the saved passage then
  reopened the old source revision `d621ad61…` with the same bytes and no edited
  text, and reopened identically after an app restart.
- [x] 3.2 Verify repeated/Unicode/combining/code/markup/wrapping selections, checked contiguous source maps, independent per-view selections and stale projection refusal.
  Receipt: native
  `unicode_byte_cursors_select_the_exact_repeated_passage` passed. Native
  selection of the second `é é` passage produced exact bytes `156..187`.
  `ui/research/checked-unicode-repeated-markup-and-code-maps` and
  `passage-view-revision-scope-and-forget-fences` passed, covering non-UTF-8
  byte refusal, code spans, non-contiguous markup refusal, stale maps,
  independent left/right view selections and stale view/generation refusal; a
  stale native copy was refused with "passage projection changed; select again".
- [x] 3.3 Verify current scope, prune, forgetting and cached/historical/export fences; drafts must not become committed citations.
  Receipt: `ui/research/passage-view-revision-scope-and-forget-fences` passed the
  scope, deletion/forgetting and historical/cached/export fences. A selection in
  unsaved text is refused before any citation request:
  `shell::desktop::research::tests::a_draft_selection_never_becomes_a_citation_request`,
  whose committed control starts one. Natively, citing a selection that held
  unsaved text showed "selection is draft or unavailable; commit it before
  citing" on the note's toolbar (the refusal had been shown only inside the
  closed research panel), `mneme research show` still listed no passage, and the
  same note's committed text then cited bytes 0..50 ("Passage ready").

## 4. Acceptance and closeout

- [x] 4.1 Run the registered `ui/research` production-store suite, targeted native Unicode test and installed CLI/library parity test at the selected engine pin.
  Receipt: `mneme eval run --fixtures fixtures/evaluation --required
  acceptance/required-capabilities.json` reported `ui/research` passed with all
  nine cases, 510 passed / 0 failed overall (`result: satisfied`). The targeted
  native Unicode test and the CLI/library parity test passed at engine pin
  `753edaab…` (the eval test filter was renamed to the documented
  `synthetic_research_acceptance`).
  That test has since been renamed `suites::research::tests::synthetic_acceptance`
  (Octet `path_segment_repetition`); the receipts above ran it under its old
  name, which no longer matches any test.
- [x] 4.2 Run the retained manifest-reuse report pilot with actual available artifacts and record missing historical inputs without inventing a benchmark run.
  Receipt: `research manifest-pilot` imported the retained
  `openspec/changes/archive/2026-11-14-scale-retained-workloads/design.md`,
  recorded `18.3%` against `10%`, outcome `inconclusive-measurement`, and the
  missing original result/source manifest, environment and samples. Only
  `design.md`/`proposal.md`/specs/tasks exist in the archive; no result artifact
  was passed and no benchmark was run.
- [x] 4.3 Integrate the selected change into the global plan and required-capability inventory; run parent-owned OpenSpec/application/engine gates and retain exact results before archive.
  Receipt: `docs/plan.json` (phase 18) and `acceptance/required-capabilities.json`
  (`ui/research`, nine cases) register the change. On `work/core` at engine
  `9f17d7e`: strict `mneme eval run` satisfied 483 cases with 0 failed,
  including `ui/research` (nine) and `direction/context` (eight); clippy with
  `-D warnings`, the strict Octet profile (0 findings) and the full-catalog
  ratchet (no finding outside the accepted families) passed; `mneme-notes`,
  `mneme-desktop --lib` and `mneme-eval --lib` tests passed. The full
  source-bound verification is recorded in `docs/implementation-progress.md`.
