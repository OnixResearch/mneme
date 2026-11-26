# Design: Bitemporal Relational Algebra & DatalogMTL

## 1. `mneme_kernel::temporal` (Lean 4 Verified)
- Pure `no_std` types: `Period { start: i128, end: i128 }` representing half-open `[start, end)` (`start < end`), `IntervalSet` (sorted, disjoint, coalesced `Vec<Period>`), and `TemporalValidity::Known(IntervalSet) | Unknown`.
- Operations: `intersect(a, b)`, `coalesce(periods)`, Allen's 13 interval relations (`before`, `meets`, `overlaps`, `during`, etc.), and bounded metric operators `diamond_minus(I, rho)`, `box_minus(I, rho)`, `since(I1, I2, rho)`.
- **Lean 4 theorems (`proofs/kernel/`):** `intersect` associativity/commutativity/empty annihilation, `coalesce` idempotence and snapshot-equivalence ($\forall t,\, t \in \bigcup \mathcal{I} \iff t \in \bigcup \mathrm{coalesce}(\mathcal{I})$), and fail-closed `Unknown` (`Unknown` never satisfies bounded metric operators).

## 2. Sequenced Joins & Bounded DatalogMTL in `mneme-datalog`
- Replace `FactData.temporal_parameters: BTreeSet<String>` (`engine.rs:55, 1128-1142, 2657-2691`) with `IntervalSet` (preserving JSON projection compatibility via structured interval bounds).
- **Sequenced join (default):** Every multi-premise rule intersects premise `IntervalSet`s (`I_1 ∩ I_2`), pruning empty intersections even when `evaluation.at == None`, and coalescing identical derived heads across contiguous/overlapping intervals.
- **Bounded DatalogMTL literals (`lib.rs:142-159`, `rules.rs`):** Add bounded metric wrappers (`diamond_minus`, `box_minus`, `since`) over finite nanosecond intervals $\varrho = [t_1, t_2]$, restricted in v1 to non-recursive or bounded-horizon strata with `max_intervals_per_fact` and `Budget::charge`.

## 3. Half-Open Expiry & Bitemporal Diff (`mneme-memory` / `mneme-retention`)
- Update `ValidTime::between` / `valid_time_applies` (`beliefs.rs:895-902`) and `expired_time` (`mneme-retention/src/lib.rs:1236-1239`) to half-open `[start, end)` semantics (legacy `Instant(t)` decodes as `[t, t + 1ns)`).
- Add `View::bitemporal_diff(rev_a, rev_b, valid_window)` classifying changes between two revisions as `WorldEvolution` (new facts at later valid time) vs `RetroactiveCorrection` (changed assertions overlapping past valid time).

## Verification Plan
- `just proofs` passes with zero `sorry`s on `mneme_kernel::temporal`.
- Expiry handoff test: expiring $A_1$ at `T` + `since(T)` for $A_2$ yields `0` conflicts at `at == T`, $A_1$ at `T - 1ns`, and $A_2$ at `T`.
- Disjoint-interval test: joining `[2018, 2020)` with `[2022, 2024)` at `at == None` yields `0` rows; `[2018, 2023)` $\bowtie$ `[2021, 2024)` yields 1 row stamped `[2021, 2023)`.
- Metric temporal test: `retested_within_24h` ($\diamondminus_{[0,24\text{h}]}$) and `sustained_verified_7d` ($\boxminus_{[0,7\text{d}]}$) match a discrete-timestamp oracle across 100 randomized traces.
