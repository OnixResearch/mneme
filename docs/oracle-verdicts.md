# Oracle verdicts and no-go retesting

Conventions on existing `entity` and `relation` records (no schema change) plus
the standing rule bundle [`examples/oracle-verdict-rules.json`](../examples/oracle-verdict-rules.json)
(id `mneme.oracle-verdicts`, version `1`). Issue
[#100](https://github.com/OnixResearch/mneme/issues/100).

## Entities (`entity-type`)

| Type | Meaning |
| --- | --- |
| `hypothesis` | A claim awaiting an external oracle. |
| `mechanism`, `failure_mode`, `context`, `blocker`, `unblocker` | Causal-skeleton nouns. An unblocker is any paper, tool or commit. |
| `oracle_verdict` | An immutable verification receipt. `properties`: `oracle_kind`, `artifact_digest`, `outcome` (`verified`/`falsified`/`inconclusive`), `boundary_conditions` (text). |

## Relations (`relation-type`, from → to)

| Type | Meaning |
| --- | --- |
| `precondition` | mechanism → context it needs |
| `failure_mode` | mechanism → failure mode |
| `mitigation` | failure mode → unblocker that mitigates it |
| `verifies` / `falsifies` / `inconclusive_for` | verdict → hypothesis; must agree with the verdict's `outcome` property |
| `boundary_condition` | verdict → context it holds under |
| `denied_because` | hypothesis → blocker behind a no-go |
| `mitigates` | unblocker → blocker |
| `retested_with` | hypothesis → unblocker already used to retest |

Every mined or model-produced record sets `properties.status = proposed`
(symbol). Nothing here promotes belief; a verdict is a pointer to an external
receipt, and a candidate is a derived row for a human or reviewed job to act on.

## Derived relations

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

A row means *a retest is proposed*, not that absence of other candidates is
established. Run with an unbounded-enough limit and check `status`/`exhaustive`.
`fixtures/oracle-verdicts/workspace-command.json` is the synthetic workspace
asserted by the `oracle_verdict_*` tests in `crates/mneme-cli/tests/cli.rs`.

## Training export (follow-up)

A read-only JSONL export of labeled `(hypothesis, bridge, verdict)` tuples for
reranker training (#85) is not included: verdict metadata lives in entity
`properties`, which Datalog does not expose, so it needs a record-reading command
and ideally the typed `oracle_verdict` record from a later schema slice.
