# Design: Grammar-Constrained Model Extraction & Qualification

## 1. Versioned Schema & Grammar Contract

Define `mneme.extractor-schema.v1` in `crates/mneme-consolidation`:

- **Canonical JSON Schema + GBNF artifact:** Checked into `mneme-core` and hashed by BLAKE3 (`grammar_digest`), constraining output to:
  - `claims[]`: `{ predicate, subject, object, posture, source_span: { start_byte, end_byte }, quote, confidence_milli }`
  - `entities[]`: `{ canonical_name, kind, aliases[] }`
  - `metric_bounds[]`: optional `{ metric, unit, op, lower_scaled, upper_scaled, scale }`
- **Worker capability negotiation:** The supervised inference worker declares `supports_json_schema` / `supports_gbnf` in its pinned profile manifest (`recognizer/extractor.json`). If a profile requests constrained mode against a worker lacking grammar support, fail closed with `WorkerUnavailable` rather than silently falling back to unconstrained sampling.

## 2. Grounding, Deduplication, & Warrant Conservation Pipeline

Every decoded extractor response passes four deterministic Rust gates before touching the workspace commit path:

1. **Strict JSON & duplicate-key gate:** Reject duplicate keys, NaN/Inf floats, or out-of-range integers (`UniqueJson`).
2. **Exact source-span verification:** Confirm `source_span` lies on UTF-8 boundaries inside the pinned `SourceRevision` bytes and that `quote` matches the slice (eliminating hallucinated citations).
3. **Read-set lineage & warrant conservation:** Populate `read_set` with the exact input `SourceRevision` IDs (preventing echo-chamber `N_eff` inflation) and run Wave 16 `check_warrant_conservation` so extracted claims never launder speculative prose into higher-warrant assertions.
4. **Strict non-promotion:** Commit all surviving items strictly as `lifecycle = proposed` with `producer = extractor:<model_digest>:<grammar_digest>` so Wave 16 calibration ledgers can track and trust-discount each model independently over time.

## 3. Hidden-Answer Qualification Harness

Extend `crates/mneme-eval/src/reader/experiment/consolidation.rs`:

- Run matched arms (deterministic baseline vs grammar-constrained pinned local model) over isolated hidden-answer workspaces with identical token, wall-clock, and memory accounting.
- Emit a canonical qualification report recording `model_digest`, `runtime_digest`, `grammar_digest`, `malformed_rate`, `citation_grounding_rate`, `warrant_violation_count`, hidden-answer score delta, and p50/p95 latency.
- Keep deterministic consolidation as the zero-dependency fallback whenever no extractor profile is configured.
