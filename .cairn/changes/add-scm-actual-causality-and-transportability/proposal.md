# Why

Inspection of `#100` (`mneme/docs/oracle-verdicts.md:13, 20-22` and `mneme/examples/oracle-verdict-rules.json:115-1860`) revealed two causal-reasoning defects:

1. **Inert causal-skeleton relations:** `oracle-verdicts.md` documents `precondition`, `failure_mode`, and `mitigation`, yet all 6 rules in `examples/oracle-verdict-rules.json` never reference them.
2. **Single-blocker fallacy & blind interventions:** `unblocked_retest_candidate(H, B, X)` (`oracle-verdict-rules.json:1600-1860`) fires whenever *any single* `denied_because(H, B)` has a `mitigates(X, B)`, proposing futile or harmful retests when (i) $H$ has conjunctive blockers $B_1 \wedge B_2$ with $B_2$ still unmitigated, (ii) intervention `do(X)` invalidates a `precondition(M, C)` of mechanism $M$, or (iii) a falsifying verdict occurred only because a precondition was violated rather than because the mechanism failed — and it cannot determine whether a verdict in context $C_1$ transports to target context $C_2$.

**Research Basis:** J. Pearl, *Causality* (2nd ed., 2009); J. Y. Halpern & J. Pearl (BJPS 2005) / J. Halpern, *Actual Causality* (MIT Press, 2016); J. Pearl & E. Bareinboim, *External Validity: From Do-Calculus to Transportability Across Populations* (Statistical Science 29(4), 2014).

# What Changes

- Ship a backward-compatible `mneme.causal-skeleton` v2 rule bundle (`examples/causal-skeleton-rules.json`) + documented structured relation conventions (`implements(H, M)`, `precondition(M, C)`, `enables(X, C)` / `invalidates(X, C)`, `causes_failure(M, F)`, `mitigates(X, F)`, `verdict_context(V, C, state)`).
- Derive three formal SCM / Halpern–Pearl / transportability relations in Datalog within default work budgets:
  1. `valid_refutation(V, H)` vs `untested_precondition(V, H, C)`,
  2. `ready_retest_candidate(H, X)` & `remaining_blocker(H, X, B2)` (requiring **all** active blockers mitigated with zero `invalidates(X, precondition)` conflicts),
  3. `verdict_transports(V, M, TargetCtx)` via selection-diagram $S$-node d-separation / causal-path checks.
