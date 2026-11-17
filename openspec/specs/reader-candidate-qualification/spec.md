# reader-candidate-qualification Specification

## Purpose
Qualify an explicitly pinned reader or extractor candidate by its exact artifact, runtime, prompt, schema and decoding identities, and report the outcome without loading a model unless a live run is authorized. A report is evidence for a decision, not an acceptance authority; deterministic consolidation remains the default.

## Requirements

### Requirement: Exact device-free candidate identity

Qualification MUST validate an exact versioned reader/extractor profile binding the checkpoint/quant artifact, tokenizer, loaded chat template, runtime revision and argv, output schema, decoding, thinking/history policy and finite input/output/time limits. Changed or unsupported controls MUST be refused unless assigned a new identity.

#### Scenario: Changed reasoning or output mode is refused
- WHEN a profile changes reasoning or response format, even with recomputed profile digests
- THEN profile validation refuses the unregistered identity

### Requirement: No unauthorized model execution

The device-free Qwen qualification command MUST NOT launch a worker. Its retained report MUST say `INCONCLUSIVE`, include source-only and deterministic historical controls, and record the live Qwen arm as blocked when the owner has not authorized execution.

#### Scenario: Owner has not authorized a live run
- WHEN the operator generates the candidate report from the pinned profile
- THEN no Qwen call occurs, the live arm gives the exact blocked reason, and fresh held-out evidence remains false

### Requirement: Preserve existing reader and extractor boundaries

Qualification fixtures MUST preserve optional uncertainty when omitted and MUST refuse malformed, oversized or truncated output, unsupported handles/citations, invalid UTF-8 boundaries and out-of-range spans. Private expected labels MUST NOT affect model-visible request bytes or digests.

#### Scenario: Valid extraction remains pending
- WHEN a syntactically valid claim uses a host-selected handle and exact source bytes with uncertainty omitted
- THEN the existing supervised proposal path emits a pending proposal without accepting it
