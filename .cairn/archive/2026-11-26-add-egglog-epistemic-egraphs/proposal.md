# Why

`mneme-datalog` (`mneme-core/crates/mneme-datalog/src/lib.rs:93-96`, `rules.rs:59-141`) supports only `Term::Variable | Term::Constant` with no equivalence-class sort, union-find, or congruence closure. Across federated vaults (`vault_entity` / `vault_relation` at `engine.rs:721-787`), shared `external-id`s (`entitycmd.rs:14`), note aliases (`mneme-notes/src/linking.rs:94-158`), and `vein` structural clones (`examples/code-analysis-rules.json:750-851` `ast_clone_of` / `cross_repo_clone`), transitive-symmetric `same_as(X, Y)` Datalog rules blow up quadratically $O(|C|^2)$ under `max_recursion_depth` (`engine.rs:1493`), cannot rewrite downstream relations/assertions onto canonical entity reps, and cannot attach monotone lattice tags across merged classes.

**Research Basis:** Y. Zhang, Y. R. Wang, O. Flatt, D. Cao, P. Zucker, E. Rosenthal, Z. Tatlock, & M. Willsey, *Better Together: Unifying Datalog and Equality Saturation* (PLDI 2023); M. Willsey et al., *egg: Fast and Extensible Equality Saturation* (POPL 2021); Y. Zhang et al., *Relational E-Matching* (POPL 2022).

# What Changes

- Add a projection-local (disposable, zero canonical mutation) `EClassTable` + deterministic `UnionFind` (canonical rep = lexicographically smallest `RecordId`) and congruence closure (`rebuild`) inside `mneme-datalog` over `freejoin.rs` tries.
- Add gated `Action::Union { left, right }` and optional lattice-valued functional heads, **stratified strictly by epistemic tier**: `Accepted` equivalences merge in the `Accepted` e-graph; `Proposed` equivalences (`ast_clone_of`, heuristic aliases) merge ONLY in a `Proposed` overlay so any tuple canonicalized via a `Proposed` union inherits `EpistemicStatus::Proposed` via `join` (zero silent promotion).
- Meter every `union`/`rebuild` step through `Budget::charge` (`engine.rs:111-122`).
