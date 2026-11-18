# Tasks: add-project-direction-context

Checkboxes record verification receipts: those produced by the qualification run
on `work/qualify-direction`, then the integration on `work/core` (engine
`9f17d7e`) that completed 2.3 and section 3.

## 1. Exact direction and work history

- [x] 1.1 Compile the pure/library/native/CLI/MCP source and run `history-binding-conflict-and-retry`, preserving immutable old bindings, stale proposed bytes and original retry receipts.
  - Receipt: `cargo test --locked -p mneme-eval --lib suites::direction::tests::context_contract_cases` → 1 passed (all eight cases); `mneme eval run` report direction/context → `history-binding-conflict-and-retry` passed.
- [x] 1.2 Run `separate-freshness-axes`, including unchanged decision/changed candidate, changed decision/unchanged candidate and superseded decision.
  - Receipt: same eval contract test and acceptance report → `separate-freshness-axes` passed.
- [x] 1.3 Run `unknown-outcome-inspection-is-read-only`, retaining failed and unknown outcomes and proving inspection creates no workspace revision or new attempt.
  - Receipt: same eval contract test and acceptance report → `unknown-outcome-inspection-is-read-only` passed.

## 2. Bounded context and authority

- [x] 2.1 Run `exposure-correction-truncation-and-cached-access`, preserving support/ancestry/applicability under exposure-only changes and current correction/access fences before cache delivery.
  - Receipt: same eval contract test and acceptance report → `exposure-correction-truncation-and-cached-access` passed.
- [x] 2.2 Run `independent-support-survives-withdrawal` and `research-projection-cannot-bypass-current-inputs`; integrate real ResearchDesk inputs without another decision store.
  - Receipt: both cases passed in the eval contract test and acceptance report; the consumed envelope (`entity-type`/`properties.research`/`research-inputs`) is the exact record `model::research` writes, with no second investigation store.
- [x] 2.3 Run `human-answers-apply-only-in-their-valid-scope`, including canonical-writer forgery refusal, changed options and conflicting answers. Qualifying the standing-policy handoff against its external owner belongs to Kiln #62 and is kept explicit under 3.4.
  - Receipt: `human-answers-apply-only-in-their-valid-scope` passed (forged label, changed options, conflicting answers, blocked scope) and the native answer form committed a `desktop-user` answer that removed the question and kept `answers_complete`. Mneme's share of standing policy is a reference, not a grant: `Profile::delegation` is a validated pin with no execution path, and the MCP context tool refuses an added `waive_approval` field (`mneme-cli` test `direction`). No Kiln standing-policy run is claimed.
- [x] 2.4 Run `declared-local-context-preserves-classes-and-optional-absence`; retain native identities/classes, required/optional distinction, path refusals and portable omission.
  - Receipt: same eval contract test and acceptance report → `declared-local-context-preserves-classes-and-optional-absence` passed.
- [x] 2.5 Run the real `mneme-cli` direction integration test for application/CLI/MCP parity, strict unknown-flag/scope refusal, read-only behavior and create-new export.
  - Receipt: `cargo test --locked -p mneme-cli --test direction` → 1 passed; `mneme direction context --waive-approval` exit 2 (unexpected argument), `--scope project:birch` exit 2 (not authorized), second `direction export` exit 2 (File exists); documented metadata/save/context/cached/history/export smoke passed with one semantic identity.

## 3. Native surface and integration custody

- [x] 3.1 Visually drive the Direction tab through create/edit/history, exact Query JSON inspection/export, binding and human-answer forms; retain proposed input on conflict and on edits made while a save is in flight.
  - Receipt: the qualification run drove list/select/history, the exact Query JSON form, Inspect, export of a fresh local manifest, the binding and human-answer form commits, a stale-base refusal retaining the proposed bytes, and a retry test that keeps bytes typed while a save is in flight. On `work/core` the native form created direction `583a25cb…` from **New direction** (listed natively and by `mneme direction list`), then edited it from **Commit authored form** ("recorded 583a25cb… at 9755f11f…; source form retained"); `mneme direction history` lists both revisions with their change reasons.
- [x] 3.2 Verify current-fence invalidation with and without an open note, current corrections/forgetting before cached delivery/export and bounded answer coverage without repeated resolved questions.
  - Receipt: without an open note, an external revision invalidated listing, history and manifest, and resolved questions were not repeated (qualification run). With a note open the fence was never polled, so another process's revision left a stale listing; revalidation now checks it either way. Natively, with a note open, a `mneme direction save` by another process cleared the listing within one tick ("direction context cleared: workspace revision or eligibility changed; authored form retained, base must be revalidated"), while the panel's own save kept its receipt across revalidation. `shell::desktop::direction::tests::an_open_note_does_not_keep_a_stale_listing` fails without either change. Current corrections and forgetting before cached delivery and export: `exposure-correction-truncation-and-cached-access` (2.1).
- [x] 3.3 Run the parent-owned pinned gates, register the active change/capability and exact required cases in global plan/acceptance materials, and retain source-bound results.
  - Receipt: `docs/plan.json` (phase 18) and `acceptance/required-capabilities.json` (`direction/context`, eight cases) register the change. On `work/core` at engine `9f17d7e`: strict `mneme eval run` satisfied 483 cases with 0 failed; clippy with `-D warnings`, the strict Octet profile and the full-catalog ratchet passed; the `mneme-cli` `cli` and `direction` tests and the `mneme-desktop`, `mneme-eval` and `mneme-notes` tests passed. The full source-bound verification is recorded in `docs/implementation-progress.md`.
- [x] 3.4 Keep external Kiln/Lattice/Cairn/Memory Lab qualification and absent outcome/cost observations explicit. Archive only after actual relevant verification exists.
  - Receipt: [direction context](../../../../docs/direction-context.md) states that live Kiln/Lattice campaign boundaries, current external Cairn state, standing delegation execution and Memory Lab outcomes are owned and qualified by those consumers, and claims none ran; the README's open items list them. Archived after the receipts above.
