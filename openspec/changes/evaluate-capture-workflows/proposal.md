# Evaluate capture workflows

## Why

Issue [#56](https://github.com/OnixResearch/mneme/issues/56) needs observed
speech/page quality and actual capture-to-recall lifecycle evidence, not a
document-model leaderboard or a deterministic worker presented as inference.

## What Changes

- Add native `mneme eval capture generate|freeze|run|lifecycle|decide`.
- Separate originals, independent private truth, operator-selected production
  adapters, immutable preregistration and every observed attempt.
- Measure raw recognition, vault/agent selection and source navigation,
  correction/reprocessing, runtime and explicit failure denominators.
- Register independent scorer vectors and production vault/job/ink/exchange
  adversaries. Real pinned model qualification remains a separate, opt-in run.

## Capabilities

### New Capabilities

- `capture-evaluation`: reproducible speech/page/ink quality and product
  lifecycle assurance tooling; not an authority to accept recognized claims.

### Modified Capabilities

None.

## Impact

Rust `mneme-eval`, CLI dispatch, synthetic fixtures and dedicated documentation.
No model downloads, inference service, automatic defaults, SQLite exchange or
copied private recordings. Shared production capture/worker APIs are reused.

## Dependencies

- `add-memory-evaluation` and `evaluate-hidden-answer-models`: staged evaluation,
  actual production paths and withheld independent answers.
- `add-recognized-text-review`, `add-voice-notes`, `add-media-exchange`: current
  search/review, durable speech jobs and signed large-original transfer.
- Active `add-handwriting-pages`, `add-native-ink`, `add-live-dictation`:
  page intake/official Paddle pipeline, editable ink and separately measured
  incremental streaming. Parent integrates their exact engine dependencies.

This proposal stays active until real-model, native, Nix and exact-engine
verification exists. Runtime readiness is not model qualification.
