# Tasks: add-note-assistant

## 1. Bounded assistant core

- [x] 1.1 Add an opt-in note assistant profile using the shared worker/model/limit invocation contract; validated by the worker timeout/malformed-output cases and shell opt-in test.
- [x] 1.2 Implement bounded note-passage retrieval, Chat Completions requests, source disclosure, and explicit summary/draft proposals; verified by all eight `ui/assist` cases.
- [x] 1.3 Keep all generated results non-committing; surface worker failures and cancellation without fallback output; verified by proposal custody, discard/undo, timeout, malformed-output, and cancellation tests.

## 2. Desktop integration

- [x] 2.1 Add the assistant context panel, palette commands, source-note navigation, and actionable missing-configuration message; confirmed in the display `:89` smoke flow and unconfigured shell test.
- [x] 2.2 Add cancellable background requests and Insert/Discard proposal handling; insertion is one undoable unsaved editor edit, verified by shell tests and the visual Insert flow.
- [x] 2.3 Add shell tests for opt-in behavior, proposal discard, and insertion/undo without committing; all 126 desktop shell tests passed.

## 3. Acceptance

- [x] 3.1 Register `ui/assist` with fake-worker cases for cited and uncited answers, empty retrieval, unconfigured worker, timeout, malformed output, and draft/summary proposal custody; all eight passed.
- [x] 3.2 Verify the visual Ask/Summarize/Insert flow on display `:89` with a configured fake worker; Ask displayed its cited note, Summary appeared as a proposal, and Insert created an unsaved editor draft.
- [x] 3.3 Run the shared brief's focused, strict acceptance, and Nix checks; report outcomes for integration: Rust gates and Octet strict passed, `ui/assist` passed 8/8; full acceptance had only the five baseline manifest-digest cases fail, and `npm run check` awaits integrator-owned docs updates.
