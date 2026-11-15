# Add note assistant

## Why

Issue [#41](https://github.com/OnixResearch/mneme/issues/41) asks Mneme to answer questions over a user's notes and help write without silently changing the note or its memory. The desktop had no assistant panel or bounded, opt-in model connection.

## What Changes

- Add a note-assistant panel and palette commands for **Ask**, **Summarize note**, and **Draft from selection**.
- Search at most eight bounded note passages before an Ask call, show every retrieved note as a source, distinguish sources the answer cites, and disclose empty retrieval or an answer with no citation.
- Run an operator-configured OpenAI-compatible Chat Completions worker through the shared bounded, cancellable JSON invocation seam. No configuration means no worker call and an actionable configuration hint.
- Show summaries and selected-text drafts as proposals with explicit **Insert** and **Discard** actions. Insertion is one undoable, unsaved editor edit; it does not commit a note or memory record.
- Report unavailable workers, timeouts, cancellation, oversized responses, malformed output and model identity mismatch rather than substituting text.
- Add `ui/assist` fake-worker acceptance cases and the `note-assistant` required capability.

## Capabilities

### New Capabilities

- `note-assistant`: bounded, opt-in note questions and explicit editor proposals.

### Modified Capabilities

None.

## Impact

Application only: `mneme-desktop::notes::assistant`, the shell's context panel, palette and editor integration, and the `mneme-eval` `ui/assist` suite. The engine is unchanged. Assistant outputs are text-only: no claim extraction or memory mutation is requested or produced, so no assistant-generated Inbox proposal is created. If a future operation derives a memory record, it must use the existing pending-proposal path and require user acceptance.

## Configuration

The opt-in profile is `<Mneme configuration directory>/note-assistant.json`; its worker executable and fixed arguments, model/runtime/tokenizer identities and invocation limits must be supplied by the operator. The UI reports the path and required profile fields when the file is absent. See the implementation design for the JSON shape.

## Dependencies

- [connect-bounded-model-extractor](../archive/2026-11-14-connect-bounded-model-extractor/proposal.md) supplies the shared bounded, supervised JSON worker seam.
