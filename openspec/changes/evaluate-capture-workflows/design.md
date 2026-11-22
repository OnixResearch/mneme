# Capture evaluation design

## Authority and reuse

The existing production Vault owns intake, immutable originals and selected
recognized text. Engine recognition owns job locks, attempts, suppression and
publication. Vault search and the agent API own retrieval; the evaluator checks
their results without reimplementing selection. Existing signed-folder exchange
acceptance runs two real workspaces, with separate device configuration; no
SQLite file is a transferred artifact. The existing reuse assessment remains
applicable; no private memory-ir implementation is copied.

The evaluator owns independently authored transcripts/regions, scorer rules,
frozen thresholds and reports. Expected text is used only after initial jobs
finish, then for explicit correction tasks; reprocessed machine output is read
from its actual job runs, never substituted with a selected human correction.
Provider scores and interpretations are telemetry, not acceptance confidence.

## Files and privacy

`corpus.json` names opaque IDs, canonical relative asset paths, exact SHA-256,
modality and development/held-out split. `truth.private.json` separately names
its author and method, transcripts, independent locations, labels, queries and
correction targets. The worker receives only the engine's capture header,
original bytes and operator-owned configuration. Truth/manifest paths, labels,
queries and corrections are never recognizer arguments. Private reports and
workspaces contain private text and remain outside the repository. This is
input separation, not a filesystem sandbox against malicious operator code.

Generated original geometry, PDF, ink JSON and non-speech PCM are redistributable
controls. Connected bitmap print is not natural cursive, mixed tones are not
overlapping speech, and generated silence cannot replace independently
transcribed speech. A quality decision requires the protocol's full labeled
population in addition to actual speech and pages with product tasks.

## Freeze and execution

Freeze verifies all original digests, rejects copied bytes across splits,
validates independent truth, hashes production configuration and artifact files,
and records production recognizer definitions, the executed CLI, locked engine,
Cargo.lock and toolchain identity. Thresholds, allowed vocabulary and arm names
are fixed before invocation. Speech prompt text must equal the separately
recorded allowed vocabulary. Official PaddleOCR-VL is the initial page pipeline;
whisper.cpp is the initial speech pipeline. Optional adapters need their own
production integration and named arm, not a fallback disguised as either.

Run reserves initial/reprocess rows for the entire population before intake,
holds an exclusive output lock and claims a held-out freeze once. Reports are
atomically replaced and observed attempt snapshots append to a synced JSONL
journal. Intake without a durable receipt is uncertain, not repeated. Recovery
continues the same engine job without implicitly retrying uncertain work. The
explicit process-death control separately tests an operator-authorized retry.
Reprocessing has a distinct durable job ID even when settings are unchanged;
changed settings retain both exact named configurations.

## Scoring and decisions

WER uses Unicode lowercase whitespace words with declared ASCII edge
punctuation handling; CER uses case-sensitive Unicode scalar edits. Technical
phrases/numbers are occurrence-miss rates with multiplicity and contiguous
matching. Source matching is maximum-cardinality one-to-one matching by original
location, never by expected text. Coverage is expected-region recall; source
accuracy is matched-output precision. Formula edits are summed per independently
located formula. Reading-order inversions sort page first, then provider order
or output span order. Silence has hallucinated-word counts and undefined WER.

Every complete/partial/refused/unavailable/failed attempt stays in the planned
denominator. Job progress and unit attempt charges are retained separately.
Processing wall time and audio real-time factor are measured when witnessed;
unmeasured worker memory/CPU/GPU, human time and dictation latency are null.
Minimum edit operations are not measured human effort. True streaming latency
belongs to `mneme dictation qualify`, not repeated file transcription.

Quality cannot waive a failed product invariant. Positive decisions require
complete real held-out evidence, exact population/output bindings and a passing
lifecycle report from the same executable/engine/toolchain identity. `defer`
retains negative or unavailable results. No command changes a product default
and no named-corpus result establishes a universal handwriting default.

## Verification and limits

Eight registered deterministic cases cover independent scorer errors, actual
voice/page capture/search/correction/reprocess, editable ink revisions and
forgetting, malformed/oversized/unsupported/failed jobs, competing runners,
process death, stale/forgotten publication, and signed-folder originals over
2 MiB with corruption/resumption/forgetting. Existing media suites also cover
cancellation, scope, duplicate imports and delayed assets. They do not prove
physical playback, pressure/tilt or model accuracy. Parent owns the integrated
source-bound gates, physical evidence and actual pinned model decisions.
