# Oracle verdicts and no-go retesting

Conventions on existing `entity` and `relation` records (no schema change) plus
two standing rule bundles:

- **v1 (`mneme.oracle-verdicts`, version `1`):** [`examples/oracle-verdict-rules.json`](../examples/oracle-verdict-rules.json) (Issue [#100](https://github.com/OnixResearch/mneme/issues/100)).
- **v2 (`mneme.causal-skeleton`, version `2`):** [`examples/causal-skeleton-rules.json`](../examples/causal-skeleton-rules.json), a backward-compatible superset adding Structural Causal Model (SCM), Halpern–Pearl actual-causality, and Pearl–Bareinboim selection-diagram transportability derivations.

## Entities (`entity-type`)

| Type | Meaning |
| --- | --- |
| `hypothesis` | A claim awaiting an external oracle. |
| `mechanism`, `failure_mode`, `context`, `blocker`, `unblocker` | Causal-skeleton nouns. An `unblocker` is any intervention (paper, tool, patch, or commit); a `context` entity represents an environmental or experimental condition. |
| `oracle_verdict` | An immutable verification receipt. `properties`: `oracle_kind`, `artifact_digest`, `outcome` (`verified`/`falsified`/`inconclusive`), `boundary_conditions` (text). |
| `target_context` | *(v2)* A target deployment or evaluation population to which an `oracle_verdict` may or may not transport. |

## Relations (`relation-type`, from → to)

### v1 relations (preserved)

| Type | Meaning |
| --- | --- |
| `precondition` | mechanism → context (condition it needs) |
| `failure_mode` | mechanism → failure mode (v1 alias for `causes_failure`) |
| `mitigation` | failure mode → unblocker that mitigates it |
| `verifies` / `falsifies` / `inconclusive_for` | verdict → hypothesis; must agree with the verdict's `outcome` property |
| `boundary_condition` | verdict → context it holds under |
| `denied_because` | hypothesis → blocker behind a no-go |
| `mitigates` | unblocker → blocker (or failure mode) |
| `retested_with` | hypothesis → unblocker already used to retest |

### v2 causal-skeleton relations (`mneme.causal-skeleton`)

All v2 relations use existing binary `relation` records with zero storage-format
break; every mined or model-produced record sets `properties.status = proposed`
(symbol).

| Type | Meaning |
| --- | --- |
| `implements` | hypothesis → mechanism that the hypothesis tests or relies on |
| `precondition` | mechanism → context (condition that must be satisfied for the mechanism to be validly tested) |
| `causes_failure` | mechanism (or condition) → failure mode (`failure_mode` from v1 is accepted equivalently) |
| `mitigates` | unblocker (intervention) → blocker or failure mode (`mitigation(F, X)` from v1 is accepted equivalently) |
| `enables` | unblocker (or condition) → context (condition established by `do(X)` or upstream causal link) |
| `invalidates` | unblocker (or condition) → context (condition broken/violated by `do(X)` or upstream causal link) |
| `verdict_context_satisfied` / `verdict_context_violated` / `verdict_context_unknown` | verdict → context, encoding ternary `verdict_context(Verdict, Condition, state)` with `state ∈ {"satisfied", "violated", "unknown"}` |
| `target_context_satisfied` / `target_context_violated` / `target_context_unknown` | target_context → context, encoding ternary `target_context(TargetCtx, Condition, state)` with `state ∈ {"satisfied", "violated", "unknown"}` |

Every mined or model-produced record sets `properties.status = proposed`
(symbol). Nothing here promotes belief; a verdict is a pointer to an external
receipt, and a candidate is a derived row for a human or reviewed job to act on.

## Derived relations

### v1 (`examples/oracle-verdict-rules.json`)

| Relation | Rule |
| --- | --- |
| `falsified_under(M, C)` | `falsifies(V, M)`, `boundary_condition(V, C)` |
| `open_hypothesis(H, Label)` | hypothesis entity, `not falsified(H)`, `not verified(H)` |
| `unblocked_retest_candidate(H, B, X)` | `denied_because(H, B)`, `mitigates(X, B)`, `not retested(H, X)` |

Helper relations `falsified`, `verified`, `retested` keep the negation
stratified. Each row carries its rule id and premises in `supports`.

```sh
mneme memory query <workspace> --scope project:oracle-lab \
  --rules examples/oracle-verdict-rules.json --relation unblocked_retest_candidate
```

### v2 (`examples/causal-skeleton-rules.json`)

The v2 bundle preserves all v1 derived relations above and adds three formal
causal derivations evaluated within default Datalog work limits:

1. **Precondition-validity separation** — distinguishes falsifications that
   genuinely refuted a mechanism from runs whose preconditions were violated,
   unknown, or unrecorded:

   | Relation | Meaning |
   | --- | --- |
   | `verdict_context(V, C, State)` | Ternary view normalized from `verdict_context_{satisfied,violated,unknown}` (`"satisfied"` \| `"violated"` \| `"unknown"`). |
   | `untested_precondition(V, H, C)` | `falsifies(V, H)`, `implements(H, M)`, `precondition(M, C)`, and `C` was violated (`verdict_context(V, C, "violated")`) or not explicitly satisfied (`not precondition_satisfied(V, C)`). |
   | `valid_refutation(V, H)` | `falsifies(V, H)` with stratified `not any_violated_precondition(V, H)` — requires explicit satisfaction of every precondition of `H`'s mechanism. |

2. **Halpern–Pearl grounded sufficient interventions** — replaces the
   single-blocker fallacy of v1 `unblocked_retest_candidate` by requiring all
   conjunctive blockers to be mitigated with zero precondition conflicts:

   | Relation | Meaning |
   | --- | --- |
   | `remaining_blocker(H, X, B2)` | Candidate intervention `X` mitigates at least one blocker of `H`, yet `denied_because(H, B2)` remains unmitigated by `X`. |
   | `intervention_conflict(H, X, C)` | `implements(H, M)`, `precondition(M, C)`, and `invalidates(X, C)` — `do(X)` breaks a precondition required by `M`. |
   | `ready_retest_candidate(H, X)` | `X` mitigates at least one blocker of `H`, `not has_remaining_blocker(H, X)`, `not has_intervention_conflict(H, X)`, and `not retested(H, X)`. |
   | `precondition_restoring_intervention(V, H, X, C)` | `untested_precondition(V, H, C)`, `enables(X, C)`, `not has_intervention_conflict(H, X)`, and `not retested(H, X)`. |

3. **Selection-diagram transportability** — implements Pearl–Bareinboim
   $S$-node causal reachability checks from a verdict's context to a target
   context:

   | Relation | Meaning |
   | --- | --- |
   | `target_context(TargetCtx, C, State)` | Ternary view normalized from `target_context_{satisfied,violated,unknown}`. |
   | `active_s_node(V, TargetCtx, C)` | Explicit context discrepancy between `V` and `TargetCtx` where `verdict_context` and `target_context` disagree (`S1 != S2`) or both report `"unknown"`. |
   | `verdict_transports(V, M, TargetCtx)` | Verdict `V` on mechanism `M` transports to `TargetCtx` iff no `active_s_node` is or causally reaches (via `enables`, `invalidates`, `causes_failure`/`failure_mode`, `precondition`) a precondition or failure mode of `M`, no causal ancestor of `M` is `"unknown"` or unobserved on one side, and every precondition of `M` is observed in both `V` and `TargetCtx`. |

```sh
mneme memory query <workspace> --scope project:oracle-lab \
  --rules examples/causal-skeleton-rules.json --relation ready_retest_candidate

mneme memory query <workspace> --scope project:oracle-lab \
  --rules examples/causal-skeleton-rules.json --relation verdict_transports
```

A row means *a retest or transport is proposed*, not that absence of other
candidates is established. Run with an unbounded-enough limit and check
`status`/`exhaustive`.

## Fixtures and tests

- [`fixtures/oracle-verdicts/workspace-command.json`](../fixtures/oracle-verdicts/workspace-command.json): shared v1 + v2 synthetic workspace asserted by the `oracle_verdict_*` tests in [`crates/mneme-cli/tests/cli.rs`](../crates/mneme-cli/tests/cli.rs).
- [`fixtures/oracle-verdicts/causal-skeleton-scenarios.json`](../fixtures/oracle-verdicts/causal-skeleton-scenarios.json): adversarial v2 scenarios (conjunctive blockers, precondition-invalidating interventions, violated/unknown/omitted preconditions, transitive causal-path and failure-mode $S$-nodes, and Why-Not explanations) asserted in [`crates/mneme-cli/tests/causal_skeleton.rs`](../crates/mneme-cli/tests/causal_skeleton.rs).

## Training export (follow-up)

A read-only JSONL export of labeled `(hypothesis, bridge, verdict)` tuples for
reranker training (#85) is not included: verdict metadata lives in entity
`properties`, which Datalog does not expose, so it needs a record-reading command
and ideally the typed `oracle_verdict` record from a later schema slice.
