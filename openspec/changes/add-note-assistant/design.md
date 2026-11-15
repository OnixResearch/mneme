# Design: add-note-assistant

## Context

The desktop already owns note search, editing and explicit inbox decisions. The shared engine exposes a bounded, supervised JSON worker call for an operator-configured model. This change connects those boundaries without giving a worker authority to edit the workspace.

## Goals

- Answer note questions with a visible, openable list of retrieved sources and explicit citation limitations.
- Let readers review and insert generated writing as an undoable unsaved editor change.
- Keep calls opt-in, bounded, cancellable and honest about failures.

## Non-goals

- No automatic memory claims, evidence extraction, or Inbox changes.
- No in-app model installation, credential management, provider selection, semantic retrieval or citation proof.

## Decisions

### Authority and data flow

The desktop owns the assistant view, request lifetime, proposal lifecycle and user-facing failures. The assistant module owns bounded note retrieval, prompts, OpenAI-compatible request serialization, output parsing and source labels. It accepts only the existing operator-supplied `mneme_recall::inference::InvocationConfig` / `InvocationLimits` worker seam; it does not spawn or supervise a process itself.

`Ask` uses the indexed note search over the active vault, capped at eight passages of at most 4 KiB each. It sends only the question and those passages to the configured worker. The answer view includes all returned source notes, clearly marks sources whose exact `[[S<n>]]` markers occur in the answer, and warns when there were no passages or no citation. Search coverage is identified as potentially incomplete when the bounded index reports truncation or skipped notes. A note-source button opens its source document.

`Summarize note` sends the current note text. `Draft from selection` sends only the current selection, with the document identity retained for review and safe insertion. Each returns a text proposal in the assistant panel; neither writes a draft, commits a note, nor changes memory until the user chooses **Insert**. Insert replaces or appends at the active editor location as a single undo step and leaves the note unsaved; **Discard** removes the proposal. Insertion refuses if the original source note is no longer open or is unavailable.

All generated outputs are text-only. The assistant does not derive assertions, evidence, or other memory records, so this change has no memory-changing result to submit to Inbox. Any future memory-producing assistant operation must use the existing proposal workflow and may not commit without acceptance.

## Opt-in profile

The worker is disabled unless the operator writes `note-assistant.json` in the Mneme configuration directory and restarts the desktop. The JSON uses the same identities, worker command and finite limits as the shared bounded model invocation:

```json
{
  "settings": "mneme-note-assistant-v1",
  "model": {
    "adapter_id": "operator-serving-runtime",
    "adapter_version": "pinned-runtime-version",
    "model_id": "operator-model-id",
    "model_revision": "pinned-model-revision",
    "artifact_digest": "sha256:<64 lowercase hex digits>",
    "tokenizer_id": "operator-tokenizer-id",
    "tokenizer_digest": "sha256:<64 lowercase hex digits>"
  },
  "worker": {
    "executable": "/absolute/path/to/operator-worker",
    "args": ["fixed", "operator", "arguments"]
  },
  "limits": {
    "max_input_bytes": 262144,
    "max_output_bytes": 65536,
    "max_wall_time_ms": 30000
  }
}
```

The profile and invocation limits are validated by the shared engine seam. The assistant sends one bounded JSON Chat Completions request on worker stdin and parses one bounded response from stdout. Requests set `stream:false`, `temperature:0`, and the exact configured model id. The reported model must match that id. Note text and selected text are sent only to the explicitly configured executable; this can be a local or remote operator-managed endpoint.

Missing configuration produces a hint naming the file and required profile. Invalid configuration, absent worker, timeout, cancellation, malformed or oversized output, and model mismatch are surfaced as errors. There is no fallback answer and no silent edit. Escape cancels the active invocation; a monotonically increasing request id prevents a cancelled or superseded request from replacing a newer result.

## Limits

- Retrieval searches notes only; it does not run the engine's evidence-memory recall. Listed sources therefore identify note passages supplied to the model, not evidence records.
- The citation check is a literal check for source markers, not semantic verification that every claim is supported. Uncited answers are explicitly warned about; a cited answer remains operator/model output, not proof.
- There is no claim extraction or memory mutation in this slice. Generated summaries/drafts remain explicit editor proposals and do not enter Inbox because they are note text, not memory records.
- The assistant profile currently has no in-app editor; operators create or edit `note-assistant.json` outside the running application and restart it.

## Verification

The `ui/assist` acceptance runner uses a short-lived executable fake worker, a real note vault and production `Settings::load` / assistant request path. Cases cover cited and uncited answers, empty retrieval without dispatch, missing configuration without dispatch, timeout, malformed JSON, draft and summary proposals, and unchanged workspace revision/Inbox before acceptance. Desktop shell tests cover no-config messaging, proposal discard and one-step unsaved insertion/undo. The required visual check uses the task's dedicated X display and fake worker.
