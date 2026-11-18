# Tasks: add-decision-workspace

Source implementation and fixtures are present. Checkboxes record verification
receipts produced by the qualification run on `work/qualify-decisions`; a box
stays open when its named check was not executed.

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
- [ ] 2.3 Verify the running native list/details/editor, keyboard and palette parity, visible focus/status and exact evidence-return path.
  Unchecked: the running window was driven through list, details, structured
  editor, palette commands and the passage return path, and it shows textual
  status/focus messages. The engine-evidence "Inspect exact evidence" button and
  `Alt+Shift+Enter` were exercised on a projection seeded with an accepted claim
  and three eligible supports, but this session did not observe the evidence
  reader opening, so the exact engine-evidence-return path has no receipt.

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
- [ ] 3.3 Verify current scope, prune, forgetting and cached/historical/export fences; drafts must not become committed citations.
  Unchecked: `ui/research/passage-view-revision-scope-and-forget-fences` passed
  the scope, deletion/forgetting and historical/cached/export fences, but the
  draft-selection refusal was not observed in this session.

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
- [ ] 4.3 Integrate the selected change into the global plan and required-capability inventory; run parent-owned OpenSpec/application/engine gates and retain exact results before archive.
  Parent-owned; left for the integration owner.
