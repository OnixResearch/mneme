# Design: add-datalog-join-planning

## Authority and invariants

All rule validation, stratification, range-restriction checks, pinned snapshot
visibility, coverage propagation, and bounded budget arithmetic remain in
`mneme-datalog` and `mneme-kernel::budget`. Join planning is strictly an
internal execution strategy inside `mneme-datalog::engine`; it introduces no
new public rule syntax, no nondeterminism, and no relaxed limits.

## Deterministic indexing

`mneme_core::Value` implements total `Ord` (Preserves total order) rather than
`Hash`. `FactStore` stores canonical rows in `BTreeMap<FactKey, FactData>` and
lazily builds `FactColumnIndex` (`BTreeMap<Vec<Value>, Vec<FactKey>>`) keyed by
`(arity, bound_cols)` on first use.

- **Fully bound literals**: When every position of a `Positive` or `Negative`
  atom is a constant or already-bound variable (which holds for all validated
  `Negative` atoms under range restriction), evaluation probes `store.rows`
  directly without constructing a secondary index.
- **Partially bound joins**: The first join needing `(arity, bound_cols)`
  builds the index once, charging 1 work unit per scanned row to the evaluation
  `Budget`. Each input binding then probes `index.buckets` (charging 1 work
  unit per probe) and visits only matching `FactKey`s (charging 1 per visited
  row).
- **Recursive incremental maintenance**: When `add_fact` inserts a new row into
  `FactStore`, existing `FactColumnIndex` buckets for that store receive the new
  key in sorted `FactKey` order so recursive strata do not rebuild indexes from
  scratch each round.

## Greedy body ordering and provenance preservation

Before executing a rule in a round, `plan_rule_body` orders non-aggregate
literals given live extent sizes in `evaluation.facts`:

1. Any `Compare` or `Negative` literal whose variables are all bound runs
   immediately (filter pushdown), preserving stratified negation because all
   negated predicates live in strictly lower strata and are immutable.
2. Otherwise, the next `Positive` literal minimizes `(extent > 0,
   has_unbound_vars, is_unconnected, Reverse(bound_positions),
   unbound_distinct_vars, extent, body_index)`.
3. `premises_for_binding` still walks the rule's original `rule.body` order, and
   whenever `plan_rule_body` reorders positive atoms, surviving `bindings` are
   sorted back to written-positive term order before materializing `FactData`
   and `supports` (or running `Aggregate`), preserving identical `supports`
   order and `max_supports_per_fact` truncation.

## Alternatives considered

- **Hash indexes**: Would require a custom `Hash` over Preserves `Value`
  variants including `Double`, `Set`, and `Dictionary` and risk hash-seed
  order differences; `BTreeMap` stays deterministic with `O(log N)` probes.
- **Worst-case optimal / Free Join trie (`arXiv:2301.10841`)**: Full variable-at-a-time
  trie intersection was deferred; indexed joins + greedy most-bound /
  smallest-extent ordering already eliminate Cartesian blowup and full scans
  on both unfactored 5-atom entity/relation rules and cyclic triangle patterns
  with zero changes to provenance or row-order semantics.
