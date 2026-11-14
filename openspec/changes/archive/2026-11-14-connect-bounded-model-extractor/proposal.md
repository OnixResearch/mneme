# Connect a bounded model extractor

## Why

Workspace consolidation currently uses deterministic summaries, while the public extractor trait can be declared as model-backed without actually invoking a model. That can misattribute deterministic output to model lineage, and the synchronous extractor callback cannot enforce a real inference deadline or cancellation boundary. Model proposals also need exact input/model identity, finite durable reservations, and current-state checks before commit.

## What Changes

- Add an opt-in model extractor path through existing consolidation jobs and evidence-linked pending proposals; deterministic consolidation remains the default.
- Share one bounded, supervised JSON worker invocation seam with recall consumers. The operator supplies an absolute executable and fixed arguments; the worker receives one exact OpenAI-compatible Chat Completions request on stdin and returns one bounded JSON response on stdout.
- Bind every attempt to model artifact/revision, tokenizer, prompt, output schema, decoding settings, adapter version, exact visible input digest/size, and configuration digest.
- Persist finite content-free call reservations, status, measured elapsed time, output bytes, token telemetry when provided, and proposal identities; do not persist source-bearing request/response text in progress.
- Resolve opaque entity handles against the pinned Mneme workspace, validate exact source-relative spans/quotes, retain semantic support as pending, and revalidate current scope, eligibility, base and source state before commit.
- Keep unavailable, malformed, oversized, cancelled, timed-out and failed attempts explicit; no fallback is attributed to the requested model.

## Capabilities

### New Capabilities

- `bounded-model-extraction`: opt-in supervised model extraction with bounded
  inputs, durable attempt accounting, and evidence-linked pending proposals.

### Modified Capabilities

- `memory-consolidation`: add a default-off bounded supervised model-extraction mode while preserving existing proposal, evidence, acceptance, uncertainty, conflict and retention rules.

## Impact

Prerequisites: `add-memory-consolidation` owns the production proposal path and
`evaluate-hidden-answer-models` supplies privacy-separated controlled evaluation.

This changes the engine consolidation and shared inference crates. Application CLI wiring, actual endpoint selection, held-out usefulness evaluation, plan/capability inventory updates and final verification remain integration responsibilities. No model-quality or performance improvement is claimed by the code contract alone.
