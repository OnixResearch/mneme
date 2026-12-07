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

## Training export

`mneme memory export-oracle-verdicts` is a read-only JSONL export of labeled
`(hypothesis, bridge, verdict)` tuples for reranker training (#85). Verdict
metadata lives in entity `properties`, which Datalog does not expose, so the
command reads the committed record set directly.

```sh
mneme memory export-oracle-verdicts <workspace> --scope project:oracle-lab \
  [--output verdicts.jsonl] [--limit 10000] \
  [--revision <workspace-revision>] [--as-of 2026-01-01T00:00:00Z]
```

`--scope` selects the one scope exported; other scopes are never read by the
convention walk. `--revision` pins the historical content view and defaults to
the workspace head. `--as-of` further limits that view to records recorded at or
before the given RFC 3339 instant. `--limit` is between 1 and 100000 and bounds
the tuples emitted, not the eligibility work. `--output` names a new file; an
existing file is refused and never replaced.

### Tuple contract

Each line is one `mneme.oracle-verdict-export.v1` object, sorted by hypothesis
record id, verdict record id, then bridge record id. A bridge is a `verifies`,
`falsifies` or `inconclusive_for` relation from an `oracle_verdict` entity to a
`hypothesis` entity. A bridge is exported only when all of these hold:

- `oracle_kind` is an original string or symbol matching
  `[a-z0-9][a-z0-9_.-]{0,63}` (lowercase, at most 64 bytes).
- `artifact_digest` is an original string or symbol that is
  `sha256:<64 lowercase hex>` or `blake3:<64 lowercase hex>`.
- `outcome` is an original string or symbol equal to the bridge's label
  (`verified`, `falsified`, or `inconclusive`); `boundary_conditions`, when
  present, is text.
- Every `artifact_source` target cited by the verdict in the pinned revision or
  in the current workspace state is a present `source-revision` record in the
  exported scope that no retention suppression has touched.

Any other bridge is withheld and reported, never emitted.

### Provenance and forgetting

Retention eligibility is decided from authoritative current provenance, not
from the `--revision`/`--as-of` view. The exporter reads the current
`artifact_source` edges plus the retention suppression ledger
(`workspace.active_suppressions()`), so a citation added *after* the verdict
still binds a historical export: once the cited source is forgotten, an export
from before the citation existed withholds the verdict instead of treating it
as uncited. Provenance that cannot be resolved - the verdict is absent from the
current state, a cited record is no longer present, is not a `source-revision`,
is outside the exported scope, or is suppressed - withholds the bridge.
`artifact_sources` in `provenance` are the authoritative edges, with the
revision at which each was read.

The pinned store snapshot API has no scope parameter (and no scope-constrained
revision read exists), so the store loads the whole committed record set; the
exporter drops every record outside `--scope` before validation and never
retains or emits an out-of-scope payload. Withheld diagnostics name only
endpoints present in the requested view.

### Publication fence and output

Both the historical and authoritative snapshots are pinned to one eligibility
generation. The exporter holds the workspace handle, prepares the JSONL
privately, and rechecks the generation and current revision immediately before
publishing; a forget or unrelated commit that lands mid-export refuses the
command. Nothing is written to stdout before the fence passes. `--output` is
staged in a temporary file in the destination directory before the fence and
published afterwards with one atomic no-clobber hard link, so an existing file
is never replaced and a reader never sees a partial file.

With `--output` the summary JSON is printed to stdout; without it the tuples go
to stdout and the summary to stderr. The summary carries `schema`, `scope`,
`workspaceRevision`, `eligibilityGeneration`, `asOf`, `output`, `tuples`,
`truncated`, `withheldCount` (total withheld bridges), and `withheld` (at most
1000 detailed diagnostics).

### Future work

A typed `oracle_verdict` record kind in `mneme-core` (with its schema-version
bump) would replace the `properties` convention; the CLI export remains the
compatibility surface until then.
