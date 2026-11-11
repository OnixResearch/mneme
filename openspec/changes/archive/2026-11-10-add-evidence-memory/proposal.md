## Why

An agent memory must distinguish what happened, what someone said, what a model inferred, and what the workspace currently accepts for a particular context. Otherwise a plan can become a false memory, an old claim can overwrite a correction, and copied summaries can appear to corroborate their own source. A useful explanation must identify exact evidence and rule versions rather than merely restate a conclusion.

## What Changes

- Define source snapshots, episodes, evidence spans, attributed assertions, hypotheses, and action outcomes as distinct typed records.
- Separate storage acceptance from epistemic lifecycle and valid time from recorded time.
- Preserve conflicting assertions and expose scoped, time-aware conflict state instead of silent overwrite.
- Record complete derivation justifications and alternative supports with rule/version/snapshot lineage.
- Track common evidence ancestry so summaries and quotations do not manufacture independent corroboration.
- Specify revision, supersession, retraction, and explanation behavior, including unavailable sources. These are proposed capabilities only.

## Capabilities

### New Capabilities

- `evidence-memory`: Attributed, temporally scoped memory with source evidence, explicit belief lifecycle, derivation support, and auditable revision.

### Modified Capabilities

None. No baseline capabilities exist.

## Impact

Extraction, reasoning, consolidation, retrieval, and agent commands will exchange evidence-backed records rather than unqualified triples. A logical consequence is explicitly relative to its premises and evaluation context. This model supports reproducible explanations but does not claim that rules prove real-world truth or that confidence scores are calibrated probabilities.

## Dependencies

- Requires [typed records](../../archive/2026-11-10-add-preserves-record-model/proposal.md) and [workspace transactions](../../archive/2026-11-10-add-canonical-workspace/proposal.md).
- Coordinates with [retention](../2026-11-10-add-retention-and-retraction/proposal.md), [Datalog views](../2026-11-10-add-datalog-views/proposal.md), [retrieval](../2026-11-10-add-hybrid-recall/proposal.md), and [consolidation](../2026-11-11-add-memory-consolidation/proposal.md).
- Shared architecture: [architecture](../../../../docs/architecture.md).
