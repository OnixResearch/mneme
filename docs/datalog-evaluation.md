# Datalog engine evaluation

Reviewed 2026-11-11 for `add-datalog-views`. This records an evaluation of a
Rust-compatible external engine and the reuse boundary of OnixResearch query
code. It does not establish termination, completeness, or correctness for any
engine.

## Selected profile

Mneme keeps its own small Rust rule profile in `mneme-datalog`:

- Positive relational rules with constants, repeated variables in a body, and
  positive recursion over finite values.
- Stratified negation, comparisons against bound terms, and a final aggregate
  (`count`, `sum`, `min`, `max`) only after all positive inputs are complete.
- No function terms, arithmetic constructors, host callbacks, disjunction, or
  value-generating recursion. A rule cannot compute a new value in its head.
- Bounds on work, wall time, rows, supports per fact, and iteration depth.
- Rules and declared-complete source extents are versioned in the bundle;
  build IDs bind revision, scope, eligibility generation, bundle content,
  evaluation limits, and declared incomplete extents.
- Support is conditional and ancestry-preserving. The profile does not claim an
  exhaustive inventory of proofs; `support_truncated` labels the cap.
- Absence is available only for a declared-complete relation whose evaluation is
  complete, non-cancelled, non-timed-out, and not row- or support-truncated.
  Unrelated incomplete extents do not invalidate a complete queried relation.
- A `QueryResult` carries `stale`. An answer served past a newer commit is
  returned only when the caller permits it, and then discloses both the
  requested (head) revision and the served revision; a refused stale request
  names the same pair. `stale_builds_require_explicit_permission_and_publication_is_registered`
  pins the refusal and the allowed path.

The selected profile is tested by `cargo test -p mneme-datalog` and by the
`datalog/rules`, `datalog/completeness`, and `datalog/limits` evaluation suites.
The suites exercise scoped positive recursion, a refused generative head,
declared-complete negation, explicit forget with stale-build rejection, canonical
result summaries, timeout, and row caps.

## Cozo evaluation

`cozo 0.7.6` (MPL-2.0, crates.io) was compiled in an isolated temporary project
with the in-memory engine. A three-edge graph (`a -> b -> c -> d`) was loaded as
a relation and queried with a recursive `path` rule. Observations:

| Probe | Observed behavior |
| --- | --- |
| Snapshot loading | A Cozo relation is loaded through scripts; there is no Mneme workspace revision, scope, eligibility generation, or committed-snapshot binding. |
| Recursive path | The recursive rule returned the expected six paths for the three-edge graph. |
| Timeout | `:timeout 0.000001` returned `eval::killed` ("Running query is killed before completion"), so host-enforced timeout exists. |
| Row cap | `:limit 2` returned four rows in this fixture. The final output was not capped as requested; this must not be treated as a guaranteed output bound. |
| `::explain` | Returned compilation/plan columns (`stratum`, `rule_idx`, `op`, `joins_on`, ...). No per-row proof, support inventory, source assertion, or rule-version explanation was exposed. |
| Deletion | Removing `c -> d` removed dependent paths on the next query. There is no Mneme retention selector, suppression ancestry, or stale-projection barrier. |
| Value/schema model | Cozo uses its own data model and parser; it does not validate Mneme's Preserves projections, stable relation identities, or source extents. |

Representative command used:

```sh
# /tmp/cozo-eval/Cargo.toml: cozo = { version = "0.7.6", default-features = false, features = ["rayon"] }
cargo run --quiet
```

Cozo is not selected as a product dependency. It supplies a useful comparison
engine and kill behavior, but adopting it would add an unneeded MPL-2.0 database
and query language while still requiring external wrappers for Mneme context,
scope, provenance, completeness, deletion barriers, and serialization. The
observed `:limit` behavior means even its bounds cannot be trusted without an
adapter-level wrapper.

## memory-ir reuse mapping

`brittonr/memory-ir` (`rust/memory-ir-query-core`, AGPL-3.0-only) was reviewed as
the closest existing OnixResearch query core:

- It models an immutable repository epoch, explicit query authority, filter and
  ordering identity in cache keys, continuation binding, and provenance pages.
  This aligns with the requirement that results bind the served revision and
  that a resumed page cannot silently cross an epoch.
- It exposes complete/incomplete coverage decisions in its own contract and
  accelerator conformance surfaces.
- It is a pure query/paging core over records supplied by a shell. It is not a
  Datalog evaluator: no joins, fixed-point rules, negation strata, aggregate
  semantics, rule versioning, or derivation support.
- Its AGPL-3.0-only license is incompatible with an assumed permissive Mneme
  distribution and would require a product licensing decision. No code is
  imported, linked, or copied.

Mneme therefore keeps the epoch/revision, authority, and completeness principles
in its own types without claiming source or binary compatibility. `BuildContext`
pins `requested_revision`, `served_revision`, scope, schema, bundle identity, and
eligibility generation; `QueryResult` separately exposes status, coverage,
exhaustiveness, truncation, absence, and the explicit requested revision. No
memory-ir API is imported.

## Lion reference cases

Lion's reviewed cases were mapped as follows:

- **Two supports, then retract one.** Mneme's derivation support is per-fact and
  retains rule, premises, canonical ancestry, sources, revision, scope, and
  temporal parameters. Removing one support does not delete a fact that has
  another; removing the last support removes it. Tests in `mneme-datalog` and
  `mneme-retention` cover the support separation.
- **Computed-body recursion.** Lion accepts a body equality that computes a new
  string for a recursive head. Mneme's profile has no function/constructor term,
  so such a rule is not evaluable: a head variable that is not bound by a
  positive body relation is rejected with `unsafe-head-variable`. The profile
  does not claim to terminate or reproduce Lion's computed recursion.
- **Typed values.** Facts are ground Preserves `Value`s decoded from committed
  records. Unsupported values are rejected at the record boundary rather than
  coerced by a query engine.
- **`why` single proof.** Mneme does not copy Lion's first-proof explanation.
  Derivations carry premises and source roots and are explicitly budgeted;
  support truncation is reported.

## Residual boundaries

- Incremental DBSP/FlowLog view maintenance (`StandingViews`, `WatchService`,
  and `ReplSession` in `mneme-datalog`) advances non-temporal views across
  same-custody workspace revisions in work proportional to the revision delta.
  One-shot `Service::build` calls, bundles with temporal literals or an
  explicit valid-time instant (`at`), and any custody-changing retention or
  erasure barrier still rebuild cleanly from the pinned snapshot so erased
  records can never survive in a maintained view.
- `max_time_ms` is checked after rule iterations, not preemptively inside a
  single large iteration; an individual evaluation step can exceed the requested
  wall time. Work, row, support, and depth caps still bound the result.
- Timed-out, cancelled, and failed builds are never published and are recomputed
  on retry rather than served from the build cache.
- Recursion is bounded by iteration count and the finite base domain. A rule that
  cannot reach a new ground fact remains stable; there is no host callback that
  could generate values.
- Aggregates require complete positive inputs. Recursion through aggregates or
  negation is rejected by stratification/completeness diagnostics.

## Join planning and indexed evaluation

Measured 2026-11-25 on `mneme-core` (`ed0f382`) for `add-datalog-join-planning`:

`mneme-datalog` now pairs greedy deterministic body ordering (`plan_rule_body`)
with `BTreeMap`-backed column indexes (`FactColumnIndex` on `FactStore`) and
direct `O(log N)` ground probes for fully bound positive/negative literals.
Every index build row, probe, and visited candidate row is charged against
`Budget`, and final surviving bindings are sorted back into written-positive
order whenever positive atoms are reordered so `FactData.supports` order and
truncation remain identical to naive written-order evaluation.

| Fixture | Naive scan work (status) | Planned + indexed work (status) |
| --- | --- | --- |
| 5-atom unfactored bridge query (194 records, default 100k limit) | `Timeout` at `100,000` (`165,894` under raised limit) | `10,064` (`Complete`, `exhaustive: true`) |
| 2-atom indexed join (`left(k, 0), right(k, s)`, 200 rows) | `4,562` (`Complete`) | `684` (`Complete`) |

See `mneme-datalog::engine::tests` and `crates/mneme-datalog/tests/datalog.rs`
in `mneme-core` for the equivalence, cyclic-triangle, permutation, and
unfactored 5-atom regression tests.

## Free Join worst-case optimal evaluation

Measured 2026-11-26 on `mneme-core` (`fbad335`) for `add-datalog-free-join`:

`mneme-datalog` now evaluates multi-atom rule bodies (2+ positive atoms) with
deterministic Free Join (`crates/mneme-datalog/src/freejoin.rs`), combining
sorted `BTreeMap` tries (`FactTrie` on `FactStore`, incrementally updated in
`add_fact` and shared across atoms with matching `(arity, col_order)`),
minimum-cardinality multi-way variable-at-a-time intersection, join-before-payload
variable ordering, and early `Compare` and ground `Negative` pushdown.
Single-atom and zero-atom rules continue on the planned/indexed path.

| Fixture | Binary indexed (#98) work (status) | Free Join (#131) work (status) | Reduction |
| --- | --- | --- | --- |
| Cyclic triangle hub (375 edges, 15 triangles) | `Partial` at default `max_result_rows: 1,000` (`90,332` under raised limit) | `3,829` (`Complete`, `exhaustive: true`, default limits) | `23.6x` |
| Cyclic 4-clique hub (184 edges, 48 $K_4$ tuples) | `Partial` at default `max_result_rows: 1,000`; `Timeout` at `100,000` (`157,618` under raised limits) | `2,426` (`Complete`, `exhaustive: true`, default limits) | `65.0x` |
| 5-atom unfactored bridge query (194 records, acyclic) | `10,064` (`Complete`; naive `165,894`) | `8,554` (`Complete`, `exhaustive: true`, default limits) | `1.18x` vs #98 (`19.4x` vs naive) |
| 2-atom indexed join (`left(k, 0), right(k, s)`, 200 rows) | `684` (`Complete`; naive `4,562`) | `642` (`Complete`, `exhaustive: true`, default limits) | `1.07x` vs #98 (`7.1x` vs naive) |

See `mneme-datalog::engine::tests` (`cyclic_triangle_hub_query_completes_under_default_limits_vs_binary_blowup`,
`cyclic_four_clique_completes_under_default_limits_vs_binary_blowup`,
`property_equivalence_against_binary_and_naive_across_cyclic_seeded_programs`) and
`crates/mneme-datalog/tests/datalog.rs`
(`cyclic_triangle_and_four_clique_complete_under_default_limits_with_provenance`)
in `mneme-core` for exact before/after regression and equivalence verification.

## Incremental view maintenance (DBSP and FlowLog)

Tracks [issue #105](https://github.com/OnixResearch/mneme/issues/105), landed
across `#132`, `mneme-core#61`, and `mneme-core#68`.

- **DBSP** — Budiu, Chajed, McSherry, Ryzhyk, and Tannen, *DBSP: Automatic
  Incremental View Maintenance for Rich Query Languages* (`arXiv:2203.16684`,
  [https://arxiv.org/abs/2203.16684](https://arxiv.org/abs/2203.16684), VLDB
  2023): algebraic Z-set stream operators (`Δ`, integration, differentiation,
  and recursive fixed-point streams) enabling exact incremental view
  maintenance over recursive relational queries.
- **FlowLog** — *FlowLog: Fast and Extensible Datalog via Incrementality*
  (`arXiv:2511.00865`,
  [https://arxiv.org/abs/2511.00865](https://arxiv.org/abs/2511.00865)):
  applies incremental delta execution to accelerate Datalog evaluation over
  changing fact sets.

`mneme-datalog` implements this incremental architecture in `mneme-core`:

- **K-relation Z-sets (`crates/mneme-datalog/src/zset.rs`)**: `ZSet`,
  `EpistemicZSet`, `IndexedEpistemicZSet`, and bilinear delta joins preserve
  epistemic status weights (`Accepted`, `Proposed`, `Rejected`) through
  insertions, updates, and retractions.
- **Incremental Free Join pipeline (`crates/mneme-datalog/src/ivm.rs`)**: each
  stratum component maintains weighted Free Join delta tries (`WeightedFactTrie`)
  and inner-iteration traces for recursive rules so inserts, replacements,
  epistemic upgrades/downgrades, retractions, and cycles converge
  deterministically to the exact least fixpoint verified against full rebuilds
  (`crates/mneme-datalog/tests/ivm_proptest.rs`).
- **Custody-gated standing views (`crates/mneme-datalog/src/maintained.rs`)**:
  `StandingViews` caches evaluated views keyed by workspace identity, bundle
  digest, scope, access, and retention custody (eligibility generation, active
  suppressions, and key-puncture barriers). `StandingViewRefresh::Reused`
  serves unchanged revisions at zero work, `StandingViewRefresh::Advanced`
  applies `O(Δ)` revision deltas under unchanged custody, and any custody or
  erasure change forces `StandingViewRefresh::Rebuilt` from scratch.
- **Interactive and prospective consumers (`repl.rs`, `watch.rs`)**:
  `ReplSession` and `WatchService` (`mneme watch`) run standing incremental
  delta maintenance over workspace commits without full snapshot recomputation.

## Warded Datalog+- (Vadalog) expressivity and complexity reference

Tracks [issue #78](https://github.com/OnixResearch/mneme/issues/78).

- **Vadalog / Warded Datalog+-** — Bellomarini, Sallinger, and Gottlob, *The
  Vadalog System: Datalog-based Reasoning for Knowledge Graphs*
  (`arXiv:1807.08709`,
  [https://arxiv.org/abs/1807.08709](https://arxiv.org/abs/1807.08709), VLDB
  2018): extends Datalog with existential quantification in rule heads
  (tuple-generating dependencies, `∃z`) while keeping **PTIME data complexity**
  by restricting every rule's *dangerous* variables (affected variables that may
  bind to existential labelled nulls and appear in the head) to a single body
  atom (the *ward*) whose variables shared with the remaining body are
  *harmless* (cannot bind to labelled nulls).

`mneme-datalog` intentionally enforces safe heads (no unbound existential head
variables; rejected at registration with `unsafe-head-variable`) so evaluation
always terminates over the finite committed record domain without generating
unbounded labelled nulls. Comparing against Warded Datalog+- fixes the exact
boundary between ontology reasoning that works in `mneme-datalog` today and
existential patterns that would require a warded chase:

| Reasoning pattern | Example rule shape | Expressivity class | `mneme-datalog` status |
| --- | --- | --- | --- |
| Subclass closure (`C ⊑ D`) | `inferred_class(E, sup) :- inferred_class(E, sub).` | Safe recursive Datalog | Supported directly (and generated by `mneme datalog compile-ontology`, `#79`) |
| Subproperty closure (`P ⊑ Q`) | `inferred_relation(sup, X, Y) :- inferred_relation(sub, X, Y).` | Safe recursive Datalog | Supported directly (`#79`) |
| Inverse and transitive relations | `inv(Y, X) :- rel(X, Y).` / `reach(X, Z) :- reach(X, Y), reach(Y, Z).` | Safe recursive Datalog | Supported directly |
| Disjointness, domain, and range checks | `shape_violation(...) :- inferred_relation(p, X, Y), not inferred_class(X, c).` | Safe stratified Datalog (SHACL shape rewriting, `arXiv:2608.14324`, `#79`) | Supported directly (`mneme datalog compile-ontology`) |
| Bounded functional congruence / equivalence | `union(X, Y) :- ...` / `make(ctor, ...)` | Bounded e-graph saturation (`mneme-datalog::egraph`) | Supported under explicit `EGraphConfig` caps |
| Existential witness generation (`Employee(x) -> ∃y. works_for(x, y)`) | Head variable `Y` absent from positive body, propagated through a single ward atom with harmless joins | **Warded Datalog+-** (PTIME data complexity) | Refused by `RuleBundle::validate` with `unsafe-head-variable`; future existential extensions must preserve wardedness |
| Joins on affected/existential variables across two body atoms | `works_for(X, Z), managed_by(Z, W) -> escalation_chain(X, W)` where `Z` and `W` are affected | **Non-warded Datalog+-** (loses PTIME / termination guarantee) | Refused by `RuleBundle::validate` and flagged `non_warded` by `mneme_cli::ontology::analyze_wardedness` |

See [`fixtures/datalog/warded-boundary.json`](../fixtures/datalog/warded-boundary.json)
and `crates/mneme-cli/tests/datalog_ontology.rs` for the executable boundary
fixture verifying all three classes (`mneme_datalog_safe`, `warded_existential`,
`non_warded`).

## OWL-EL-to-SHACL shape rewriting

Tracks [issue #79](https://github.com/OnixResearch/mneme/issues/79).

- **Rewrite Once, Validate Anywhere** (`arXiv:2608.14324`,
  [https://arxiv.org/abs/2608.14324](https://arxiv.org/abs/2608.14324)):
  internalizes OWL EL ontology axioms directly into SHACL validation
  constraints so standard validators enforce ontological invariants without a
  decoupled reasoner.

`mneme_cli::ontology` (`mneme datalog compile-ontology`) compiles declarative
`mneme.owl-el-ontology.v1` specifications (`subclass`, `disjoint`, `domain`,
`range`, `subproperty`) into deterministic, stratified `mneme-datalog`
`RuleBundle` validation shapes over `entity/3` and `relation/3` emitting typed
`shape_violation/4` facts (`disjoint_classes`, `domain_mismatch`,
`range_mismatch`). See [Foundational upper-ontology references](ontology-references.md)
for the BFO SNAP/SPAN, DOLCE, and Spivak Olog vocabulary guiding these schemas.
