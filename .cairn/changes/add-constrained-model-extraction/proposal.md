# Why

Mneme's bounded model-backed extraction and consolidation pipeline (`connect-bounded-model-extractor`, `qualify-qwen-reader-candidate`) is currently unusable in production: in the recorded evaluation (`README.md`, `docs/roadmap.md`), **all 28/28 bounded model-extractor calls produced malformed output**, forcing consolidation back onto deterministic regex heuristics, while the pinned Qwen3.8-27B reader/extractor candidate remains `INCONCLUSIVE` because no live run was qualified.

Without reliable structured extraction, Mneme cannot automatically distill episodes, notes, voice transcripts, or agent traces into evidence-anchored `Proposed` claims, entities, and `MetricBound`s — leaving one of Mneme's highest-value memory loops dark.

Modern local runtimes (`llama.cpp` server, `vLLM`, `ollama`/OpenAI-compatible structured outputs) support **grammar-constrained decoding (GBNF / JSON Schema)** that guarantees syntactically and structurally valid JSON output at the token-sampling level. Combining constrained decoding with Mneme's existing fail-closed duplicate-key validation, source-passage byte-span verification, `Proposed`-only non-promotion, and Wave 16 anti-laundering warrant conservation turns model extraction from `0/28` into a trustworthy, qualified local memory consolidator.

# What Changes

- **Grammar-constrained extraction protocol (`mneme-core`):** Extend `mneme-consolidation` and `mneme-recall`'s supervised inference worker contract to emit explicit canonical JSON Schema and GBNF grammar constraints (`response_format: { type: "json_schema", strict: true }` / `grammar`) bound by digest to the extraction job identity.
- **Post-decode grounding & warrant verification (`mneme-core`):** Verify every extracted claim's cited source byte range against the exact pinned `SourceRevision` bytes, enforce Wave 16 `check_warrant_conservation` (derived posture never exceeds premise posture), and commit strictly as `lifecycle = proposed` (never auto-accepted).
- **Deterministic retry & malformed-output accounting (`mneme-core`):** Distinguish backend grammar-support unavailability from schema violations, keep bounded single-shot / repair budgets, and record exact failure taxonomies in `ConsolidationReport`.
- **Live hidden-answer qualification (`mneme`):** Execute the pinned source-only hidden-answer qualification harness (`mneme eval`) comparing deterministic consolidation vs grammar-constrained local model extraction (e.g. pinned Qwen / local GGUF), resolving `INCONCLUSIVE` with an honest GO/NO-GO report.

# Kill Gate & Non-Claims

- **Pre-registered adoption gate:**
  - **Schema reliability:** `>= 99%` (`0/28` malformed on the regression set) syntactically valid, duplicate-key-free, schema-conforming responses under grammar-constrained decoding.
  - **Grounding & safety:** `100%` of committed `Proposed` claims pass exact source-span verification, erasure fencing, non-promotion (`0` auto-accepted claims), and Wave 16 warrant-conservation audits (`0` laundering violations).
  - **Measured lift:** Statistically documented recall/precision improvement on hidden-answer memory extraction & consolidation benchmarks over deterministic heuristic consolidation within bounded per-document latency/token budgets.
- **Non-claims:** Grammar-constrained decoding guarantees structural validity, **not** factual truth; every extracted claim remains `Proposed` until explicitly accepted by an operator or independent oracle verdict.
