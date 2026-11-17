## Why

Issue #19 asks whether a new, explicitly identified Qwen3.8-27B reader/extractor candidate addresses the retained malformed-output failure. The owner has not authorized a live model run, so this change records exact candidate identity and device-free contract evidence without making a model-quality claim.

## What Changes

- Pin separate reader and extractor profiles to the exact GGUF artifact, embedded tokenizer, loaded GGUF chat-template digest, llama.cpp binary/revision/argv, role prompt and schema digests, decoding settings, reasoning/history policy, and finite input/output/time/call limits.
- Preserve the existing reader configuration as a named historical control (temperature 0, top-p 1, seed 42, 256 output tokens, JSON-object response).
- Add a device-free `mneme eval qualify-qwen-candidate` command that validates the pinned profile and emits a retained `INCONCLUSIVE` report with source-only and deterministic historical controls and a named blocked Qwen arm.
- Exercise exact profile refusal, supervised extractor parsing/proposal validation, citation resolution, optional uncertainty and private-label isolation without loading a model or changing default behavior.

## Capabilities

### New Capabilities

- `reader-candidate-qualification`: device-free, identity-bound qualification reporting for an explicitly pinned reader/extractor candidate. This is assurance tooling, not an automatic acceptance authority.

## Impact

Rust `mneme-eval` profile validation, test coverage and retained-report generation; the `mneme eval qualify-qwen-candidate` CLI; the synthetic profile/report artifacts and `docs/benchmarks.md`. The command never launches a worker. The existing reader and extractor contracts and deterministic consolidation default remain unchanged.

## Dependencies

- `evaluate-hidden-answer-models`: [archived proposal](../archive/2026-11-14-evaluate-hidden-answer-models/proposal.md) provides the hidden-answer reader and privacy-separated experiment contracts.
- `connect-bounded-model-extractor`: [archived proposal](../archive/2026-11-14-connect-bounded-model-extractor/proposal.md) owns the supervised extraction boundary and pending-proposal path.
