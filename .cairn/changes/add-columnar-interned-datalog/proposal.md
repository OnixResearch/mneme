# Why

At repository scale (`135,748` committed code-index records, `40,074` `calls` edges over `15,388` nodes), `mneme-datalog` currently requires **303.8 seconds and 52.83 GiB RSS** to evaluate exhaustive `blast_radius` (`2,374,416` reachability pairs) and **184–226 seconds / ~30 GiB RSS** for `untested_public_api`, `dependency_cycle`, `cross_repo_clone`, and `stale_doc_ref`. An independent BFS over the exact same SQLite edges completes in **2.73 seconds** — a **111× latency gap** and **~50×–200× memory blowup**. Under default query budgets (`max_time_ms = 2,000`), all five repository-scale code-analysis predicates time out with `0` rows because loading and materializing the snapshot alone takes `15–18 s` and `2.4 GiB` RSS.

The root cause is structural in `mneme-core/crates/mneme-datalog/src/engine.rs`: every tuple is stored as `FactKey = Vec<mneme_core::Value>` inside `BTreeMap<FactKey, FactData>`, duplicated into `FactColumnIndex` (`BTreeMap<Vec<Value>, Vec<FactKey>>`), and paired with per-row heap-allocated `BTreeSet`s for sources, canonical roots, and vaults. Furthermore, recursive queries materialize the entire all-pairs transitive closure even when a caller queries a single bound target symbol, and every CLI/MCP invocation rebuilds the entire relation store from scratch.

Replacing heap-heavy `Vec<Value>` trees with a dense `u32`-interned columnar/CSR engine, demand-driven (magic-sets) recursive seeding, and persistent revision-stamped standing views delivers a genuine **100× compute and memory improvement** while preserving exact epistemic provenance semiring semantics, deterministic ordering, and erasure fencing.

# What Changes

- **Dense `u32` interner & flat columnar/CSR relation store (`mneme-core`):** Intern `mneme_core::Value`, `RecordId`, `SourceKey`, and vault labels into contiguous dense `u32` arenas inside `mneme-datalog`. Represent arity-`K` relations as sorted flat `Vec<[u32; K]>` / CSR adjacency indices (shrinking a 2-ary `(Symbol, Caller)` pair from `~1–2 KiB` of tree/set allocations to `8` bytes), decoding back to `mneme_core::Value` only at final result projection.
- **Compact provenance & semiring storage (`mneme-core`):** Store per-fact epistemic status (`Accepted > Proposed > Rejected`) and bounded support/source handles as compact integer indices into arena-backed provenance tables instead of cloning `BTreeSet`s per intermediate tuple.
- **Demand-driven / magic-sets evaluation for bound queries (`mneme-core`):** When a query binds one or more arguments of a recursive head predicate (for example `blast_radius("mneme::save", ?Caller)`), rewrite/seed semi-naive evaluation from the bound demand set so recursion explores only the reachable cone rather than materializing all `2.37M` pairs.
- **Persistent revision-stamped standing views (`mneme-core`):** Persist compiled columnar base/standing relations alongside the workspace ledger keyed by `(scope, revision, eligibility_generation, rules_digest)` with incremental DBSP delta updates on commit and fail-closed invalidation on any erasure-generation advance.
- **CLI, MCP, & benchmark parity (`mneme`):** Wire demand-bound arguments into `mneme memory query`, `mneme_query_datalog`, `mneme_blast_radius`, and `mneme_datalog_repl`, and add a pre-registered 135k-record code-analysis scaling gate to `mneme-eval`.

# Kill Gate & Non-Claims

- **Pre-registered adoption gate:**
  - Exhaustive `blast_radius` (`2,374,416` rows on the 135k-record `mneme` code corpus): **`<= 3.0 s` wall time** (`>= 100×` speedup vs `303.8 s`) and **`<= 256 MiB` peak RSS** (`>= 200×` memory reduction vs `52.83 GiB`), with **0 missing/extra rows** vs independent BFS ground truth.
  - Bound single-symbol `blast_radius(target, ?Caller)` and non-`blast_radius` code-analysis predicates (`untested_public_api`, `dependency_cycle`, `cross_repo_clone`, `stale_doc_ref`): complete exhaustively under **default budgets (`<= 2,000 ms`)** on warm standing views.
  - Zero epistemic soundness, negation, provenance semiring, or erasure-barrier regressions across all existing `mneme-datalog` and `mneme-eval` suites.
- **Non-claims:** Does not introduce unsafe code (`#![forbid(unsafe_code)]` remains enforced), does not alter external Datalog syntax or JSON result envelopes, and does not relax fail-closed budget enforcement.
