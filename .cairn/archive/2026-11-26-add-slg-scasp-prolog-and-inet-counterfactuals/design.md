# Design: SLG Tabling + `s(CASP)` Abduction for `mneme-prolog`, & Counterfactual INet Gate (`#5`)

## 1. Cycle-Safe SLG Tabling & Bounded Abduction (`mneme-prolog`)
- **Phase A (Tabling):** Detect recursive strongly connected components (SCCs) in `mneme-prolog/src/process.rs:698-704` and auto-emit `:- table p/n.` (or execute a small pure-Rust bounded SLG tabling engine over `TermProfile` metered directly via `mneme_kernel::budget::charge`), ensuring cyclic rules terminate deterministically.
- **Phase B (`QueryMode::Abduce`):** Compile `s(CASP)`-style dual rules for guarded negation (strictly gated by `evaluate_negative_guard` / `absence_established` at `lib.rs:152-171`) and collect minimal assumption sets $\Delta$ (`|\Delta| <= max_assumptions`) consistent with `denial` integrity constraints. All abduced facts stay `EpistemicStatus::Proposed` and surface exclusively as reviewable `PlanProposal`s requiring `PlanRegistry::accept` (`execution.rs:158`).

## 2. Counterfactual Provenance INet Evaluator with Pre-Registered Kill Gate (`mneme-eval`)
- Implement an in-process, bounded-arena Interaction Combinator reducer (`CON`/`DUP`/`ERA` + epistemic semiring gates) inside `mneme-eval/src/inet/` evaluating a justification hypergraph's semiring polynomial simultaneously across $K$ counterfactual source-retraction scenarios (`DUP` sharing identical sub-derivations).
- Preserve `consumer::decision::admit` (`Snapshot`/`Schema`/`Authorization`/`Erasure` supersession) and verify Lafont's one-step diamond property (schedule-independent normal form AND interaction fuel).
- **Pre-registered adoption gate:** Only graduate out of `mneme-eval` if median latency beats a memoized Rust DAG baseline by $\ge 2\times$ at $K \ge 64$ with 0 parity drift; otherwise archive the benchmark and close `#5` permanently.

## Verification Plan
- Left-recursive `reach(X, Y)` over a 50-node cyclic call graph terminates with `WorkerStatus::Complete` in `< 50 ms` and 100% parity with `mneme-datalog` `blast_radius`.
- Abduction test: goal missing 2 preconditions with 1 `denial`-conflicting candidate returns unique minimal consistent $\Delta$ (`|\Delta| = 2`), rejects the contradicting candidate, and commits 0 canonical records.
- INet confluence test: 1,000 random active-pair schedules yield identical normal forms AND identical `interaction_fuel`; benchmark gate measured across 500-node DAG $\times$ $K \in \{16, 64, 256\}$.
