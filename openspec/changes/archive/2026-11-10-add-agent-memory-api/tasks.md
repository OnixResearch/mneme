## 1. Shared contracts and transports

- [x] 1.1 Assess relevant memory-ir contracts and query/store policy before defining command, result, capability, and error schemas using typed-records; verify documented reuse/adapt/build decisions preserve scope, revision, erasure, and retry semantics without assuming licensing permission.
- [x] 1.2 Implement CLI dispatch to shared Rust handlers with machine-readable output; verify diagnostics stay on stderr and invalid inputs produce no mutations.
- [x] 1.3 Implement local stdio MCP dispatch using the typed-records tagged JSON mapping; verify shared round-trip fixtures, rejected unsupported tags/versions, and protocol-clean stdout.
- [x] 1.4 Bind local sessions to authorized principals and scopes before reads, search, inference, receipt lookup, or writes; verify cross-scope requests, historical-cache erasure bypasses, and policy-generation races before result delivery are denied or safely retried.

## 2. Memory operations

- [x] 2.1 Implement record and proposal acceptance through coordinator commits; verify lost-response retries create one mutation, changed payloads reject reused keys, and stale bases return conflicts.
- [x] 2.2 Implement bounded recall and context assembly with revision/version/status/coverage metadata; verify limits, cancellation, top-k incompleteness, optional-vector absence, and unsupported tokenizer handling.
- [x] 2.3 Implement explain with evidence expansion and ancestry-aware support; verify exact citations, independent support, scope filtering, and distinct diagnostics for raw-source pruning, retraction, and explicit forget.
- [x] 2.4 Implement revise transitions for correction, supersession, dispute, and retraction; verify valid-time history remains queryable and revision does not silently perform erasure.
- [x] 2.5 Implement read-only resume from task checkpoints; verify intended steps, attempts, observations, verified outcomes, and uncertain external effects stay distinct after restart.
- [x] 2.6 Implement forget delegation and durable progress receipts; verify suppression, index invalidation, retry identity, and truthful reporting of incomplete physical deletion.

## 3. Conformance and vertical slice

- [x] 3.1 Run equivalent command fixtures through direct core calls, CLI, and stdio MCP; verify identical semantic results, conflicts, bounds, and claim statuses under the same authorized revision.
- [x] 3.2 Demonstrate record, recall, explain, revise, and resume on one small local task with a forced lost response and timeout; verify evidence-grounded bounded context and no repeated logical mutation or automatic external action.
