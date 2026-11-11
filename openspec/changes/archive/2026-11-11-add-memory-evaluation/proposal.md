# Add memory evaluation

## Why

A memory system can retrieve relevant text while still returning the wrong current fact, losing evidence, repeating an action, or resurrecting erased content. A single answer-quality score cannot establish correctness. Mneme needs an incremental harness that separates durable-state guarantees from extraction, retrieval, reading, and task outcomes before optional engines complicate the system.

## What Changes

- Establish reproducible synthetic fixtures, adapter contracts, and reports before runtime capabilities land.
- Activate capability suites incrementally and distinguish passed, failed, skipped, and unimplemented behavior.
- Test transaction recovery, evidence ancestry, temporal updates, scope boundaries, retention, deletion, and replay separately from answer quality.
- Compare no-memory, lexical/raw-episode, vector, and structured-plus-search baselines under controlled readers and context budgets when each baseline is available.
- Add bounded-context and task-resumption tests with observed outcomes rather than plan-only success labels.
- Define optional pinned adapters for LongMemEval and LongMemEval-V2 without claiming scores or bundling their data.
- Assess the private memory-ir contracts, query/store policy, and evaluation core before duplicating compatible code or assumptions.

## Capabilities

### New Capabilities

- `memory-evaluation`: A reproducible staged harness for memory correctness, evidence-grounded quality, costs, and task outcomes.

### Modified Capabilities

None. The proposal defines future evaluation behavior; it does not claim implemented tests or measured results.

## Impact

Future implementation will add fixtures, backend adapters, deterministic assertions, optional reader/judge integrations, and machine-readable reports. Small local synthetic runs come first. External benchmark runs are optional and separately configured. The harness does not become a runtime storage authority or require embeddings and Prolog before the first memory slice can be evaluated.

## Dependencies

- Harness scaffolding has no prerequisite runtime capability and must be available early.
- Each capability suite activates only when its associated schema, transaction, memory, document, query, API, or UI behavior exists; unavailable adapters are reported rather than creating a circular dependency.
- [Reuse assessment](../../../../docs/reuse.md) is the starting point for comparing the private OnixResearch/memory-ir evaluation and policy contracts. License-pending code is not imported or copied by this proposal.
- [Roadmap](../../../../docs/roadmap.md) defines the initial small event/typed-record/recall slice and phase-specific exit evidence.
