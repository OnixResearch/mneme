# Design: Validity Envelopes & $O(\Delta)$ DBSP Regime Drift Watch

## Typed `ValidityEnvelope` & `RegimePredicate`

An assertion or `OracleVerdict` may attach an optional `ValidityEnvelope` specifying the conjunction of operating-regime conditions under which the claim remains in-regime:

```rust
pub struct ValidityEnvelope {
    pub predicates: Vec<RegimePredicate>,
}

pub enum RegimePredicate {
    Eq { key: String, expected: RegimeValue },
    Neq { key: String, forbidden: RegimeValue },
    Lte { key: String, max_scaled: i128 },
    Gte { key: String, min_scaled: i128 },
    InSet { key: String, allowed: BTreeSet<RegimeValue> },
    MatchesDigest { key: String, digest: ContentDigest },
}
```

- `RegimeValue` supports canonical strings, exact `i128` scaled integers, and `ContentDigest` values (no floating-point equality ambiguity).
- Evaluation is pure, total, and fail-closed on missing/mismatched types:
  - `Satisfied`: all predicates hold against current live world-state facts.
  - `UnknownMissingFact { missing_keys }`: one or more referenced world-state keys have no live fact bound.
  - `RegimeDrifted { violations }`: at least one predicate is falsified by a live world-state fact, recording `(key, predicate, observed_value)`.

## $O(\Delta)$ DBSP `RegimeDriftWatch`

To avoid rescanning all workspace assertions on every commit:

1. **Inverted Key Index:** Maintain an incremental index mapping `world_state_key -> BTreeSet<(RecordId, PredicateIndex)>` inside the DBSP/IVM state.
2. **Delta Step:** On a commit with world-state delta $\Delta W$ (updated/inserted/retracted world-state facts) and envelope delta $\Delta E$ (added/removed assertions with envelopes):
   - Only predicates referencing keys touched in $\Delta W$, plus newly added envelopes in $\Delta E$, are re-evaluated.
   - Work per commit is $O(|\Delta E| + \sum_{k \in \Delta W} \text{deg}(k))$, independent of total unrelated assertions in the workspace.
3. **Materialized Drift View:** Maintain a materialized `RegimeDrifted` relation (`(RecordId, ViolationSummary)`) that automatically clears if world-state returns to the valid regime or the envelope is superseded.
4. **Epistemic Effect:** `RegimeDrifted` does not erase the historical record; it marks the assertion/verdict as out-of-regime so downstream planners, belief evaluators, and warrant gates treat it as non-binding until re-verified in the new regime.

## CLI Surface (`mneme memory regime-status`)

`mneme memory regime-status [--scope <scope>] [--drifted-only] [--json]` displays:
- Current live world-state keys and values in scope.
- Counts of `Satisfied`, `UnknownMissingFact`, and `RegimeDrifted` assertions/verdicts.
- Detailed violation records (record ID, predicate, expected vs observed value, and revision where drift occurred).
