## 1. Semantic request and identity

- [x] 1.1 Add explicit `Mode::Semantic` and an optional typed `SemanticRequest`; keep lexical-only construction as the unchanged default.
- [x] 1.2 Bind model artifact/revision, runtime, tokenizer, input/output schemas, preprocessing and prefixes, chunking, pooling, dimensions, normalization, worker command, and invocation bounds into a canonical identity.
- [x] 1.3 Add exact authorized-document/query embedding requests and verify reported model, output index order/count, source/chunk mapping, dimensions, finite values, and nonzero vectors before use.
- [x] 1.4 Cache document vectors only in memory, under the complete context and semantic configuration identity; never persist derived content.

## 2. Recall execution and release

- [x] 2.1 Add exact cosine ranking and versioned fusion without changing lexical, structured, trigram, candidate, quote, or ancestry meanings.
- [x] 2.2 Enforce corpus, input/output, time, work, and cancellation bounds; return explicit unavailable/failed/timed-out/cancelled statuses and policy-controlled, attributed fallback.
- [x] 2.3 Recheck current scope/eligibility generation after delayed embedding work and before cache insertion, ranking, and delivery; reject stale output and use the existing retry/barrier path.
- [x] 2.4 Add production `ApiService` semantic backend configuration and wire-mode parsing/capability reporting while keeping semantic mode opt-in.

## 3. Evidence, evaluation, and public contract

- [x] 3.1 Add fixture tests for identity mismatch, reordered/missing/duplicate rows, source mapping, malformed, oversized, wrong-dimension, non-finite and zero vectors, ties, empty corpus, fewer candidates than requested, cancellation, timeout, unavailable backend and fallback attribution.
- [x] 3.2 Integrate the actual pinned semantic arm with issue #14's reader runner; compare identical development and held-out inputs, and retain configuration, invocation, cost, context, citation, uncertainty and answer outcomes.
- [x] 3.3 Update `docs/recall-evaluation.md` with the selected model/runtime, measured arm results, limitations and continue/stop decision only after parent-provided real results exist.
- [x] 3.4 Verify the OpenSpec, production recall, API and controlled-runner checks through the parent integration gate; do not weaken existing gates or change lexical defaults.
