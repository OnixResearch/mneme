# Add incremental, draft-safe live dictation

## Why

Voice notes retain a recording and transcribe it later. They do not supply
live input into an existing draft. Issue [#55](https://github.com/OnixResearch/mneme/issues/55)
requires provisional hypotheses outside the editor, immutable endpoint finals,
and recovery that cannot duplicate words or overwrite manual edits.

## What Changes

- An explicitly started session binds one note, scope, eligibility generation,
  draft, caret and selection. Stable session/sequence identities deduplicate
  finals. Moving the caret, changing the draft or dispatching a workspace
  command detaches automatic insertion; it never redirects to another note.
- One continuous PCM stream reaches an explicitly configured sherpa-onnx
  online WebSocket server. Partial revisions remain in the Media panel. Only
  server endpoint finals pass through the normal undoable, durable draft path.
  Speech is content, not a command language.
- Retained sessions admit a finished original under a stable source pin and
  publish durable endpoints through the existing recognition-job supervisor.
  Audio intervals retain the original frame clock, including silence. The
  non-retained mode removes temporary audio and explicitly lacks an original.
- CLI listening, inspection, explicit restart recovery, and actual-backend
  qualification share the library contracts. Native controls expose status,
  provisional text, stop/cancel, recovery and retained utterance playback.
- Deterministic native and production-vault fixtures cover delivery/recovery
  separately from the real streaming latency, accuracy and resource lane.

## Capabilities

### New Capabilities

- `live-dictation`: incremental speech into an existing draft, guarded final
  delivery, explicit original availability and truthful restart recovery.

### Modified Capabilities

None. The record-then-transcribe path remains available without streaming.

## Dependencies

- `add-voice-notes`: recorder, bounded audio admission and local transcription.
- `add-recognized-text-review`: pinned media, scoped review and source seeking.
- `fix-draft-custody`: session-owned durable drafts and generation fences.
- `add-editor-essentials`: the ordinary undoable source mutation path.
- `add-retention-and-retraction`: barriers and registered participant cleanup.
- `extract-headless-engine`: the exact engine revision's durable media jobs.

## Impact

Application-only Rust modules in the desktop and CLI, a target-specific pinned
WebSocket dependency, the `ui/live-dictation` suite, and
[operator/qualification guidance](../../../docs/live-dictation.md).
No engine source, kernel rule, default-model download, Android microphone
permission, or implicit command/action mode is added.

This is an active source candidate. Parent-owned compilation, fixtures, native
input evidence and real streaming qualification have not been executed by this
worker; tasks are deliberately unchecked and no baseline is archived.
