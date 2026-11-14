## 1. Reproducible workload

- [x] 1.1 Build and run the pinned Rust microbenchmark and mixed memory trace with independent identity, history, evidence and outcome observations.
- [x] 1.2 Retain exact source/lock/config/runtime identities, raw failures and timing samples; distinguish storage media, fresh/warm handles and shared caches.

## 2. Bounded optimization

- [x] 2.1 Profile the baseline and freeze the target/performance rule before executing a candidate.
- [x] 2.2 Evaluate verified immutable full-record reuse against the frozen rule; remove the candidate if it fails. The measured candidate was rejected for ZFS p95 regression, not adopted.
- [x] 2.3 Enforce the existing history bound during streaming materialization and prove exact-boundary success versus predecode refusal.

## 3. Qualification

- [x] 3.1 Run alternating baseline/candidate comparisons and independent sensitivity cells; report tails, memory, startup and cleanup tradeoffs without discarding losses.
- [x] 3.2 Pass commit, publication, concurrent-read, cache-integrity, retention/recovery and full source-bound application/engine gates.
- [x] 3.3 Record measured acceptance or rejection, limitations and reproduction; archive only after applicable checks pass.

The original issue's performance-improvement acceptance remains open. Completing this measurement/history-bound change does not qualify the rejected optimization.
