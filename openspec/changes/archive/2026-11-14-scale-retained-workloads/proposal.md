## Why

Issue #17 asks for sustained-memory operation costs rather than reopening the repaired membership representation. The frozen baseline driver measures 4,000 live entities separately from history, sources and scope count. Warm private commits measured p50 145.626 ms; phase instrumentation identifies snapshot reconstruction and full manifest rebuilding as the dominant preparation costs.

## What Changes

- Add a pinned Rust workload driver with independent snapshot/history/evidence/outcome checks, raw latency samples, cache ownership and storage-medium declarations, retained failed runs and explicitly unmeasured counters.
- Evaluate reuse of the exact immutable record digests and moving inherited envelopes under a frozen performance rule. The measured candidate failed the ZFS tail budget and was removed; the current manifest implementation and identity format are unchanged.
- Enforce the existing one-million-revision history bound while streaming eligible rows, before decoding an entry beyond it. Refuse explicitly rather than returning a truncated successful history.
- Compare baseline and candidate on predeclared targets, including tmpfs and persistent storage, and disclose unchanged asymptotic costs and unfavorable results.

## Capabilities

### New Capabilities
- `sustained-workload-scaling`: reproducible measurement and contract-preserving qualification of retained-workload operation cost.

### Modified Capabilities
- `workspace-transactions`: retained-history refusal occurs before out-of-budget materialization and cannot be mistaken for a complete empty answer.

## Impact

Prerequisites: `add-canonical-workspace`, `add-memory-evaluation`, and
`extract-headless-engine` establish the measured coordinator, independent
workload checks, and source-pinned engine boundary.

Application `mneme-eval` example driver, engine snapshot/commit/history internals, engine invariant tests, benchmark reproduction and exact engine consumer pin. No new canonical database, distributed writer, manifest migration, model requirement or change to default recall is introduced. This change's primary capability is repository assurance tooling; existing engine/product checks remain mandatory.

Issue #17's performance-improvement acceptance is not met by this negative result and remains open. The implementation retained from this change is the independent workload and early history-bound refusal, not the rejected manifest optimization.
