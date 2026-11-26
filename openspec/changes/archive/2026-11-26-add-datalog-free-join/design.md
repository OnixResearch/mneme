# Design: add-datalog-free-join

## Authority and invariants

All rule validation, stratification, range-restriction checks, snapshot
isolation, coverage propagation, `mneme-kernel::budget` arithmetic, and
completeness decisions remain unchanged (`mneme-kernel` is untouched). Free Join
is strictly an internal execution strategy inside `mneme-datalog` for rules
with two or more positive body atoms; single-atom and zero-atom rules continue
through the existing planned/indexed path without unnecessary trie construction.

## Sorted tries and sharing

`mneme_core::Value` implements total `Ord` (Preserves canonical order). Each
`FactTrie` stores a recursive `BTreeMap<Value, TrieNode>` keyed by an atom's
`(arity, col_order)` permutation:

- Constant columns are placed first in `col_order`, followed by variables in the
  plan's global variable order (with repeated variable columns grouped together).
- Atoms on the same predicate with matching `(arity, col_order)`—such as all six
  `edge` atoms in a 4-clique or multiple `relation(in_class, ...)` / `entity`
  atoms—share a single `FactTrie` on `FactStore`, built once and updated
  incrementally in `O(log N)` by `add_fact` across recursive rounds.

## Free Join variable ordering and multi-way intersection

`select_variable_order` orders variables deterministically by
`(is_payload_only, is_unconnected, Reverse(closes_atoms), Reverse(connected_atoms), Reverse(total_atoms), min_extent, first_pos)`:

1. Variables appearing in multiple positive atoms or constrained by `Compare` /
   `Negative` filters precede single-atom payload variables, preventing expansion
   of payload columns before joins and filters prune doomed tuples.
2. Within join variables, variables that close cycles (`closes_atoms`), connect
   to already-narrowed trie cursors (`connected_atoms`), and participate in more
   atoms (`total_atoms`) are chosen first, with smallest extent and written body
   position as deterministic tie-breakers.
3. Ground `Compare`, ground `Negative`, and all-constant `Positive` literals run
   before any trie construction, and constant prefixes are probed in descending
   constant count / ascending extent order to short-circuit empty branches early.
4. At each DFS level, `make_frame` selects the participating trie cursor with
   the smallest `BTreeMap::len()` as the outer driver and probes every other
   participating cursor in `O(log N)` (`BTreeMap::get`). Ready `Compare` and
   ground `Negative` filters run immediately at the level that finishes binding
   their variables.

## Provenance and work accounting

- Every scanned row during trie construction, every constant prefix probe, every
  visited driver key, every trie probe (including repeated-variable steps), every
  `Compare` check, and every `Negative` lookup is charged against `Budget`.
- Surviving full-body bindings are bounded by `Limits::max_result_rows` and
  sorted back to written-positive atom order (`sort_bindings_by_written_order`)
  before materializing heads, supports, and aggregates so `FactData.supports`
  order and `max_supports_per_fact` truncation remain bit-for-bit identical to
  binary and naive evaluation.
