## Profile identity

The profile bundle is a non-executable JSON document with an exact version and deterministic digests. Reader and extractor profiles independently bind the same immutable Qwen3.8-27B UD-Q4_K_M GGUF revision and SHA-256, tokenizer identity embedded in that artifact, loaded GGUF `chat_template` metadata digest, llama.cpp source revision and binary digest, server and worker argv templates, role prompt/output-schema/settings digests, response-format behavior, decoding settings, thinking/history rules and bounded invocation limits. The historical reader control is separately named and retains temperature 0, top-p 1, seed 42, 256 output tokens and JSON-object output. Any field drift—including reasoning or output mode—requires a new profile identity; the validator accepts only the exact recorded profile.

The selected llama.cpp source revision supports `--reasoning off` and maps it to `enable_thinking=false`; the Qwen template uses that flag. The source-level option is checked in the pinned `common/arg.cpp`, but the model artifact is not loaded, so effective behavior is deliberately unobserved. The extractor uses strict prompted JSON parsing and does not claim constrained output. The Qwen reader's JSON-object mode uses the existing reader request contract.

## Contract fixtures

Tests validate the exact pinned bundle and reject changed reasoning/output settings even when an edited profile recomputes its own digests. Model-output fixtures run through the existing supervised extractor adapter and engine proposal validator: malformed and truncated JSON, valid JSON beyond the output bound, unknown handles, empty/oversized present uncertainty, split UTF-8 byte boundaries, and out-of-range spans all refuse. Omitted uncertainty remains valid and a valid extraction reaches the existing pending proposal path. Reader fixtures retain optional uncertainty and reject citations whose context handles were not visible. Mutating a private expected label must leave the serialized reader request and digest unchanged.

These tests exercise the native contracts, not Qwen behavior. No worker, checkpoint load, timeout, model call, accepted proposal, or live resource measurement occurs in the qualification command.

## Report interpretation

The report records the task family and the historical development/held-out source-only and deterministic results with observed costs, while clearly marking them as Ornith-reader controls that are not matched Qwen arms. It separately preserves the Ornith malformed-output count and model consolidation failures. Qwen's model arm is explicitly blocked because the owner did not authorize a live run; its attempts, usage, latency, schema/citation/semantic outcomes, acceptance and cost remain null, not zero. There is no fresh held-out family. The report therefore says `INCONCLUSIVE`, makes no usefulness claim, and does not alter deterministic consolidation defaults.
