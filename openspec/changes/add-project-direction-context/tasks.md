# Parent qualification checklist

Source implementation and fixtures are present. All qualification tasks remain
unchecked until the integration owner executes them; no archive is requested.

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
- [ ] 2.3 Run `human-answers-apply-only-in-their-valid-scope`, including canonical-writer forgery refusal, changed options and conflicting answers; qualify standing-policy handoff against its actual external owner.
  - Observed: `human-answers-apply-only-in-their-valid-scope` passed (forged label, changed options, conflicting answers, blocked scope) and the native answer form committed a `desktop-user` answer that removed the question and kept `answers_complete`. Unchecked: standing-policy handoff has no available external owner here.
- [x] 2.4 Run `declared-local-context-preserves-classes-and-optional-absence`; retain native identities/classes, required/optional distinction, path refusals and portable omission.
  - Receipt: same eval contract test and acceptance report → `declared-local-context-preserves-classes-and-optional-absence` passed.
- [x] 2.5 Run the real `mneme-cli` direction integration test for application/CLI/MCP parity, strict unknown-flag/scope refusal, read-only behavior and create-new export.
  - Receipt: `cargo test --locked -p mneme-cli --test direction` → 1 passed; `mneme direction context --waive-approval` exit 2 (unexpected argument), `--scope project:birch` exit 2 (not authorized), second `direction export` exit 2 (File exists); documented metadata/save/context/cached/history/export smoke passed with one semantic identity.

## 3. Native surface and integration custody

- [ ] 3.1 Visually drive the Direction tab through create/edit/history, exact Query JSON inspection/export, binding and human-answer forms; retain proposed input on conflict and on edits made while a save is in flight.
  - Observed: Direction tab list/select/history, exact Query JSON form, Inspect, export of a fresh local manifest, binding form commit (`recorded <pin> at <workspace>`), human-answer form commit, stale-base refusal retaining the proposed bytes, and a retry test that keeps bytes typed while a save is in flight. Unchecked: no successful direction create/edit save was performed from the native form.
- [ ] 3.2 Verify current-fence invalidation with and without an open note, current corrections/forgetting before cached delivery/export and bounded answer coverage without repeated resolved questions.
  - Observed: external revision/eligibility change invalidated listing, history and manifest without an open note ("direction context cleared: workspace/eligibility changed while no note was open; authored form retained, base must be revalidated"); resolved questions were not repeated. Unchecked: the open-note half of the fence check was not completed.
- [ ] 3.3 Run the parent-owned pinned gates, register the active change/capability and exact required cases in global plan/acceptance materials, and retain source-bound results.
- [ ] 3.4 Keep external Kiln/Lattice/Cairn/Memory Lab qualification and absent outcome/cost observations explicit. Archive only after actual relevant verification exists.
