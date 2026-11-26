# Add cardinality-aware join ordering and indexed lookups to mneme-datalog

## Why

Multi-atom Datalog rules previously executed nested-loop full scans over
`FactStore.rows` in written body order, including full-relation scans inside
stratified negation (`matches_atom`). Issue
[#98](https://github.com/OnixResearch/mneme/issues/98) observed a 5-atom
unfactored `entity`/`relation` bridge-discovery rule over ~194 records hitting
the `100,000` default work limit (`ExecutionStatus::Timeout`, `exhaustive: false`),
while a manually factored 2–3 atom version completed in `37,366` work.

## What Changes

- Maintain deterministic `BTreeMap`-backed column indexes (`FactColumnIndex`)
  on `FactStore` for bound join positions, updated incrementally as new rows
  are materialized.
- Add a greedy deterministic body planner (`plan_rule_body`) that schedules
  ready `Compare` and `Negative` filters as soon as their variables are bound,
  and orders remaining `Positive` literals by empty extent, fully-bound filter
  status, bound-variable connectivity, number of bound positions, fewer new free
  variables, smallest extent, and written body order tie-break.
- Probe `store.rows` directly in `O(log N)` for fully bound positive and
  negative literals, and probe `FactColumnIndex` buckets for partially bound
  joins while charging every index build row, probe, and visited candidate row
  to the bounded work budget.
- Preserve identical rows, lexicographical row order, `supports` provenance
  order/truncation (via canonical binding re-sorting when positive atoms are
  reordered), coverage, and exhaustiveness flags.
- Add benchmark measurements and regression/equivalence test results in
  [datalog-evaluation.md](../../../../docs/datalog-evaluation.md).

## Capabilities

### New Capabilities

- `datalog-join-planning`: deterministic indexed join and negation evaluation
  with cardinality-aware body planning inside the bounded `add-datalog-views`
  and `extract-headless-engine` engine contract.

### Modified Capabilities

- `datalog-views`: bounded multi-atom rule execution completes within default
  work budgets without manual rule factoring.
