## 1. Harness contracts and first fixtures

- [x] 1.1 Assess memory-ir contracts, query/store policy, and evaluation cores against the root reuse inventory before duplicating code; verify the recorded reuse/adapt/build decisions include source revisions, semantic mismatches, and license-pending boundaries.
- [x] 1.2 Define versioned fixture, backend-adapter, run-manifest, and report schemas; verify an absent implementation is reported as unimplemented or skipped rather than passed.
- [ ] 1.3 Build small independently authored synthetic histories with stable IDs, exact bytes, time bounds, scopes, and expected evidence; verify deterministic loading and explicit unknown/unscored labels.

## 2. Correctness suites

- [ ] 2.1 Add schema and tagged transport conformance cases; verify valid round trips and deterministic rejection of malformed or incompatible values through the supported interfaces.
- [ ] 2.2 Add stale-writer, idempotent retry, and fault-injected publication/recovery cases; verify one logical commit per intent and no visible revision with missing required blobs.
- [ ] 2.3 Add document and evidence cases for exact spans, included-source ancestry, generated metadata, and safe preview; verify copied displays do not become independent evidence or executable instructions.
- [ ] 2.4 Add temporal corrections, contradictions, same-name scope isolation, raw pruning, support retraction, and explicit-forget cases; verify current and historical views, cache invalidation, restart, replay, and rebuild obey the current access/erasure generation.
- [ ] 2.5 Add bounded Datalog/retrieval cases for complete relations, top-k subsets, timeouts, cancellation, and partial results; verify unsupported absence claims fail the suite and resource envelopes remain truthful.

## 3. Quality, continuation, and reporting

- [ ] 3.1 Implement separate extraction, retrieval, and reading evaluation with oracle-evidence runs; verify a retrieval miss is distinguishable from a reader failure and citations are checked against actual supporting spans.
- [ ] 3.2 Add task-checkpoint and simulated-action interruption cases; verify resume never treats a plan or unknown attempt as success, reruns no action by itself, and task success requires independent postcondition evidence.
- [ ] 3.3 Implement controlled baseline and ablation runners plus optional pinned LongMemEval/V2 adapters; verify identical reader/context conditions, held-out histories, declared missing baselines, and documented external data-use constraints.
- [ ] 3.4 Produce machine-readable and human reports with correctness gates, per-case failures, quality metrics, budget/cost use, and sampled latency; verify incomplete runs and unimplemented capabilities cannot appear as passing milestones or claimed benchmark wins.
