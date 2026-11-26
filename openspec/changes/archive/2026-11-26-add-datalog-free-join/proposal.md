# Add worst-case optimal Free Join evaluation to mneme-datalog

## Why

[Issue #98](https://github.com/OnixResearch/mneme/issues/98) added greedy body
ordering and `BTreeMap` column indexes to `mneme-datalog`, eliminating Cartesian
blowup on unfactored acyclic rules. However, cyclic graph queries (triangles,
co-citation 4-cliques, and multi-hop contradiction loops) still materialize
asymptotically large intermediate results under any binary join order, exhausting
default intermediate row (`max_result_rows: 1_000`) and work (`max_work: 100_000`)
limits. Issue [#131](https://github.com/OnixResearch/mneme/issues/131) adopts
Free Join (Wang, Willsey, Suciu, SIGMOD 2023) to unify worst-case optimal
multi-way trie intersection with indexed acyclic execution.

## What Changes

- Add deterministic sorted `BTreeMap` tries (`FactTrie` / `TrieNode`) on
  `FactStore` in `mneme-core` (`crates/mneme-datalog/src/freejoin.rs`),
  incrementally updated during `add_fact` across recursive strata and shared
  across atoms with identical `(arity, col_order)`.
- Implement a deterministic Free Join planner and iterative multi-way
  intersection evaluator (`evaluate_free_join_body`) for multi-atom rule bodies:
  orders join/filter variables before single-atom payload variables, prioritizes
  cycle-closing and connected multi-way intersections, pushes `Compare` and
  ground `Negative` filters down to the earliest level that binds all their
  variables, and intersects participating trie cursors by minimum live
  cardinality without materializing intermediate binary join tables.
- Preserve exact row equivalence, lexicographical row order, `supports`
  provenance order and `max_supports_per_fact` truncation (via canonical
  written-positive sorting), coverage/exhaustiveness flags, stratified negation,
  and honest bounded work accounting for trie builds, constant probes, visited
  keys, probes, and filters.
- Add cyclic triangle, cyclic 4-clique, and seeded cyclic equivalence tests plus
  before/after work measurements in
  [datalog-evaluation.md](../../../../docs/datalog-evaluation.md).

## Capabilities

### New Capabilities

- `datalog-free-join`: worst-case optimal deterministic Free Join multi-way
  sorted-trie evaluator and planner for cyclic and acyclic `mneme-datalog`
  rules inside the `add-datalog-views`, `extract-headless-engine`, and
  `add-datalog-join-planning` contract.

### Modified Capabilities

- `datalog-views`: cyclic multi-atom rule bodies complete exhaustively within
  default work and row budgets while preserving exact semantics.
