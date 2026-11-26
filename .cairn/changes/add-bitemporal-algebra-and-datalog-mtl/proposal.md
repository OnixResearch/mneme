# Why

Independent audits (`theory-logic` & `theory-epistemology`) uncovered two live temporal soundness defects in `mneme-core@f3b2653`:

1. **Closed-interval boundary collision bug:** `mneme-core/crates/mneme-core/src/clock.rs:330-357` (`ValidTime::between`), `mneme-memory/src/beliefs.rs:895-902` (`valid_time_applies`), `mneme-datalog/src/engine.rs:1118-1125` (`valid_at`), and `mneme-retention/src/lib.rs:1236-1239` (`expired_time`) enforce **inclusive `[start, end]`**. Expiring claim $A_1$ at `effective = T` and starting replacement $A_2$ with `ValidTime::since(T)` makes both claims active at `at == T`, causing spurious conflicts in `View::conflicts` (`beliefs.rs:966-1001`).
2. **Disjoint valid-time join fallacy & missing metric operators:** When `evaluation.at == None` (`mneme-datalog/src/engine.rs:833, 850, 1128-1142`), `mneme-datalog` joins assertions with completely disjoint `ValidTime` intervals (e.g. `[2018, 2019]` $\bowtie$ `[2024, 2025]`) as simultaneously true and merely collects stringified bounds into `temporal_parameters: BTreeSet<String>` (`engine.rs:55, 2657-2691`). It also cannot express metric temporal rules (e.g., `"verified within 24h after refactor"` or `"continuously passing for 7d"` in `examples/oracle-verdict-rules.json`).

**Research Basis:** R. T. Snodgrass, *Developing Time-Oriented Database Applications in SQL* (1999); M. H. Böhlen, R. T. Snodgrass, & M. D. Soo, *Coalescing in Temporal Databases* (VLDB 1996); J. F. Allen (CACM 1983); S. Brandt et al., *Querying Log Data with Metric Temporal Logic* (JAIR 2018); P. A. Wałęga et al., *DatalogMTL* (IJCAI 2019 / AAAI 2023).

# What Changes

- Add pure, Lean 4–proved `mneme_kernel::temporal` defining canonical half-open `Period([start, end))`, `intersect`, Allen's 13 interval predicates, `coalesce`, and bounded DatalogMTL metric operators ($\diamondminus_\varrho, \boxminus_\varrho, \mathcal{S}_\varrho$) with `ValidTime::Unknown` as fail-closed $\bot$.
- Migrate valid-time handoff semantics to half-open `[start, end)` (backward-compatibly mapping legacy `Instant(t)` to `[t, t+1ns)`), fixing `plan_expiry` and `valid_time_applies`.
- Replace stringified `temporal_parameters` in `mneme-datalog` with structured coalesced `IntervalSet` intersection in **Sequenced** mode (default: prune empty intersections even when `at == None`) plus opt-in **Non-Sequenced** Allen predicates and bounded DatalogMTL literal wrappers.
- Add `View::bitemporal_diff(rev_a, rev_b, valid_window)` in `mneme-memory` distinguishing `WorldEvolution` from `RetroactiveCorrection`.
