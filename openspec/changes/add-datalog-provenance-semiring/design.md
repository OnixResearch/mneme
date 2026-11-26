# Design: add-datalog-provenance-semiring

## Authority and invariants

All epistemic status propagation and Why-Not explanations execute read-only
against an authorized, revision-pinned `mneme_datalog::Build` (re-checking
eligibility generation, committed revision, and staleness barriers on
`Service::explain_missing_build`). Canonical records are never mutated or
promoted: `Accepted × Proposed = Proposed` enforces non-promotion algebraically.
`mneme-kernel` remains untouched.

## Epistemic provenance semiring (PODS 2007)

- **Carrier**: `EpistemicStatus` with total order `Accepted > Proposed > Rejected`.
- **Conjunction (`×` / `join`)**: `min(a, b)` over all premises in a rule
  instantiation (or over all bindings in an aggregate group before support
  truncation). Identity is `Accepted`; annihilator is `Rejected`.
- **Disjunction (`+` / `union`)**: `max(a, b)` over all independent
  derivations of a materialized row, updated even when `supports` reaches
  `max_supports_per_fact` so the semiring sum remains exact and order-independent.
  Identity is `Rejected`.
- **Fixpoint convergence**: When a row's `epistemic` value strictly increases in
  a round, `add_fact` marks the stratum changed so dependent derived rows
  converge deterministically regardless of rule order.

## Bounded Why-Not provenance (`explain_missing`)

- **Present check**: Returns `MissingStatus::Present` with `present_epistemic`
  and `present_supports` when the target ground atom already exists in the
  build.
- **Build-cutoff check**: Returns `MissingStatus::BudgetCutoff` when
  `build.limit_reached()` is set, `build.status()` stopped early (`Timeout`,
  `Cancelled`, `Failed`), or any dependency of the target predicate has
  incomplete/unknown coverage.
- **Iterative bounded traversal**: Uses an explicit frame stack (`GoalFrame`)
  bounded by `ExplainLimits { max_work, max_depth, max_reasons }` (charging
  against `mneme_kernel::budget::charge`) with cycle detection (`visiting`),
  unifying rule heads, checking ground positive/negative/`Compare` literals,
  expanding existential body-only variables deterministically, and reporting
  `MissingBaseFact`, `MissingDerivedFact`, `MissingExistentialMatch`,
  `BlockingNegation`, `UnmetConstraint`, `HeadMismatch`, `NoDefiningRules`,
  `Cycle`, or `BudgetCutoff`.
