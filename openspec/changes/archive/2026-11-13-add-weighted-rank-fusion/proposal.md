# Weight auxiliary rank fusion

## Why

Equal reciprocal-rank fusion gives character-trigram similarity the same
influence as weighted lexical evidence. Existing retrieval measurements show
that this often displaces the stronger lexical result.

## What Changes

Use a fixed lexical-to-trigram weight of 4:1 when both contribute. Keep
standalone vector retrieval and vector rescue after zero lexical matches at
full strength. Keep lexical-only as the product default and preserve raw and
fusion score components. Measure the policy on existing and unseen data.

## Capabilities

### New Capabilities

- `auxiliary-rank-fusion`: a versioned contribution policy for approximate
  character matching alongside lexical and structured evidence.

### Modified Capabilities

None. The `memory-retrieval` scope, freshness, attribution, and bounded result
requirements remain unchanged.

## Impact

Prerequisites: `add-hybrid-recall`, `add-weighted-lexical-ranking`,
`add-external-retrieval-benchmarks`. No model, remote service, or new dependency.
Opt-in mixed-mode rankings change; lexical-only rankings do not.
