# Add oracle verdicts and no-go retesting conventions

## Why

Issue [#100](https://github.com/OnixResearch/mneme/issues/100) asks for a
cumulative negative-result memory: causal-skeleton relations, external-oracle
verdicts on hypotheses, and denials that carry the blocker that caused them so a
newly arrived mitigation re-opens exactly the ideas it can unblock.

## What Changes

- Document relation/entity conventions on **existing** `entity` and `relation`
  records: `precondition`, `failure_mode`, `mitigation`, `oracle_verdict`
  (`oracle_kind`, `artifact_digest`, `outcome`, `boundary_conditions`),
  `denied_because`, `mitigates`, `retested_with`.
- Ship a standing, versioned `mneme-datalog` rule bundle
  (`examples/oracle-verdict-rules.json`, id `mneme.oracle-verdicts`) deriving
  `falsified_under`, `open_hypothesis` and `unblocked_retest_candidate`, with
  stratified negation on `retested_with`.
- Add a fixture workspace and CLI test asserting exact rows.

No record schema, kernel, engine or CLI behavior changes; defaults are unchanged.

## Capabilities

### New Capabilities

- `oracle-verdicts`: conventions and a standing rule bundle; all mined or
  model-produced records stay `proposed`, and a retest candidate is a proposal,
  never an executed action.

### Modified Capabilities

None.

## Impact

Documentation, one example rule bundle, one fixture and CLI tests. Mneme-core is
untouched.

## Follow-up (not in this slice)

- A typed `oracle_verdict` record kind / schema version bump.
- A read-only JSONL export of labeled `(hypothesis, bridge, verdict)` tuples for
  reranker training (#85). Entity `properties` are not Datalog extents, so the
  export needs a record-reading command rather than a rule; see
  [the convention doc](../../../docs/oracle-verdicts.md#training-export-follow-up).

## Dependencies

- `add-datalog-views`: standing rule bundle evaluation and stratified negation.
