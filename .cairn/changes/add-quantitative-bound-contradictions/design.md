# Design: Quantitative `MetricBound` & Deterministic Contradiction Synthesizer

## Exact `MetricBound` Representation

To avoid IEEE-754 precision loss and cross-platform nondeterminism, all numeric bounds and measurements use exact `i128` scaled fixed-point rationals:

```rust
pub struct ScaledValue {
    pub value: i128,
    pub scale_pow10: u8, // value * 10^(-scale_pow10)
}

pub struct MetricBound {
    pub metric_id: String,
    pub unit: String,
    pub relation: BoundRelation, // Lt, Lte, Gt, Gte, Eq, Between { low, high, low_inclusive, high_inclusive }
    pub envelope: Option<ValidityEnvelope>,
}
```

- **Exact Comparison:** Two `ScaledValue`s with different `scale_pow10` are aligned to `max(s1, s2)` using checked `i128` multiplication (falling back to exact cross-multiplication / overflow-safe comparison so valid `i128` values never panic or silently truncate).
- **Unit Discipline:** Bounds are compared only when `metric_id` and canonical `unit` match (with optional explicit lossless unit-family conversion tables such as `ns`/`us`/`ms`/`s` and `B`/`KiB`/`MiB`/`GiB`, never implicit lossy conversions).

## Regime-Aware Contradiction & ASPIC+ Attack Synthesis

1. **Envelope Compatibility Gate:** Two `MetricBound` assertions $B_1, B_2$ (or a bound $B$ and an `OracleVerdict` observation $O$) can contradict only if they apply to an overlapping regime — i.e., neither is `RegimeDrifted` in the current world-state and their `ValidityEnvelope`s are not provably disjoint (e.g., `arch == "x86_64"` vs `arch == "aarch64"` do not contradict).
2. **Observation vs Bound Falsification:** Given an `OracleVerdict` carrying a measured `ScaledValue` $v$ for `(metric_id, unit)` in a compatible regime, test $v \in \text{Interval}(B)$. If $v \notin \text{Interval}(B)$, synthesize a deterministic `BoundViolation` contradiction and an ASPIC+ rebuttal/undercut attack from the `OracleVerdict` against the `MetricBound` assertion.
3. **Pairwise Bound Incompatibility:** Represent each `MetricBound` as an exact half-open/closed interval $(L, U)$ over $\mathbb{Q}$. For any pair $(B_1, B_2)$ on the same `(metric_id, unit)` with compatible envelopes, compute $\text{Interval}(B_1) \cap \text{Interval}(B_2)$. If the intersection is empty (accounting strictly for `<` vs `<=` endpoints, e.g. $x < 5$ and $x \ge 5$ are disjoint, while $x \le 5$ and $x \ge 5$ intersect at $\{5\}$), synthesize a symmetric `PairwiseBoundContradiction` and ASPIC+ mutual rebuttal attack.
4. **Determinism:** Candidate pairs are iterated in canonical `(metric_id, unit, RecordId)` order, producing stable contradiction IDs and attack lists.

## CLI Surface (`mneme memory check-bounds`)

`mneme memory check-bounds [--scope <scope>] [--metric <metric_id>] [--json]` evaluates all active `MetricBound` assertions and `OracleVerdict` measurements in scope, reporting:
- Satisfied bounds, violated bounds (with exact delta from bound), and pairwise incompatible bound sets.
- Synthesized ASPIC+ attack edges and whether any `RegimeDrifted` bounds were excluded from contradiction synthesis.
