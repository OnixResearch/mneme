# Why

Engineering and scientific workspaces rely heavily on quantitative claims ("p99 latency <= 12.5 ms", "memory overhead <= 64 MiB", "throughput >= 10,000 ops/s"). Because Mneme currently stores quantitative claims as opaque text or untyped tags, two mutually exclusive bounds (e.g., `latency <= 10 ms` and `latency >= 15 ms` in the same operating regime) or an `OracleVerdict` measuring `18.2 ms` against a claim of `<= 10 ms` do not automatically generate formal contradictions or ASPIC+ attacks.

Representing quantitative claims as typed `MetricBound` records with exact `i128` scaled fixed-point rationals, canonical units, and optional `ValidityEnvelope` constraints enables deterministic, arithmetic-exact contradiction synthesis and ASPIC+ attack generation without floating-point rounding bugs or LLM heuristics.

# What Changes

- **Typed `MetricBound` model (`mneme-core`):** Define `MetricBound` with canonical `metric_id`, comparator (`Lt`, `Lte`, `Gt`, `Gte`, `Eq`, `Between`), exact `i128` scaled fixed-point rational values (`numerator`/`scale`), canonical `unit`, and optional `ValidityEnvelope`.
- **Deterministic contradiction & ASPIC+ attack synthesizer (`mneme-core`):** Compare active `MetricBound` assertions against (a) `OracleVerdict` / empirical metric observations and (b) pairwise `MetricBound` assertions on the same `(metric_id, unit)` whose `ValidityEnvelope`s overlap, synthesizing deterministic contradiction records and ASPIC+ defeat/rebuttal attacks when intervals are disjoint or observations violate bounds.
- **CLI inspection (`mneme`):** Add `mneme memory check-bounds` to audit quantitative bounds, list observation violations and pairwise incompatible bounds, and display synthesized ASPIC+ attacks.
