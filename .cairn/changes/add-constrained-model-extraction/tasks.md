# Tasks

## Engine (`OnixResearch/mneme-core`)
- [ ] Author versioned `mneme.extractor-schema.v1` canonical JSON Schema and GBNF grammar with BLAKE3 digest identity in `crates/mneme-consolidation`.
- [ ] Extend the supervised worker protocol (`mneme-recall/src/inference.rs` and `mneme-consolidation`) to pass `response_format` / `grammar` constraints and fail closed when a constrained profile targets an unsupported backend.
- [ ] Add post-decode exact source-span + quote verification, `read_set` lineage tagging, and Wave 16 `check_warrant_conservation` enforcement before proposing extracted claims.
- [ ] Attribute extracted proposals to `extractor:<model_digest>:<grammar_digest>` for Wave 16 `CalibrationLedger` tracking and add unit/property tests covering malformed rejection, citation hallucination rejection, and non-promotion.

## App (`OnixResearch/mneme`)
- [ ] Pin updated `mneme-core` with `just pin-core <rev>` and verify `just verify-core-pin`.
- [ ] Wire pinned local GGUF/llama.cpp grammar-constrained extractor profile into `flake.nix` (optional package alongside `voice-recognizer`) and `crates/mneme-eval`.
- [ ] Execute the live hidden-answer qualification run against the 28-case regression set and hidden-answer suites, replacing `INCONCLUSIVE` with a verified GO/NO-GO report in `docs/consolidation-evaluation.md` and `docs/benchmarks.md`.
- [ ] Pass `just check`, `just rust-test`, and Octet gate.
