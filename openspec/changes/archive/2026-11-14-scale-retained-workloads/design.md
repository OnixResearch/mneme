## Context and decision

The issue's earlier membership row-copy defect is already repaired. The new driver varies live entities, additional revisions of one entity, source count/bytes and scopes independently, while keeping exact generation/source checks. The mixed trace uses actual source/episode/proposed-claim recording, acceptance, correction, checkpoints, recall, explanations, deterministic proposed consolidation, forgetting and cleanup resume. Ranked consolidation is deliberately reported partial, not promoted to exhaustive completion.

Baseline measurement preceded the selected optimization. A separate instrumented frozen-engine diagnostic measured prior-snapshot construction at 33.7–52.1 ms and manifest construction at 25.4–46.6 ms for 4,000 records; validation was below 0.7 ms, staging below 0.2 ms and initial blob presence verification below 3.5 ms. These diagnostic samples are not the uninstrumented A/B comparison.

The measured candidate used a commit-only `CommitSnapshot` to retain full-record digests checked against the same transaction's ledger rows and decoded envelopes or valid cached facts. It moved unchanged envelopes and reused those digests without changing canonical manifest encoding. This candidate was **rejected and removed** after the frozen comparison: ZFS p95 regressed by 18.3%, beyond the permitted 10%. Its complete source patch, executables, commands and all favorable/unfavorable samples are retained outside the repository. The existing manifest implementation remains in production; no manifest-reuse implementation is claimed.

The history loader admits at most 1,000,000 eligible retained revisions. It stops before loading an out-of-budget envelope and returns `HistoryLimitExceeded`, discarding the accumulated map. No higher constant, successful partial map, negative-absence inference or second history cache is introduced. A small-limit internal regression distinguishes early refusal from attempting to decode a deliberately absent over-budget payload, while the exact admitted boundary compares against independent per-record history reads.

## Frozen acceptance rule

Before candidate execution: at 4,000 live entities, 20 additional revisions, two 4 KiB sources, one scope and 40 measured warm-private single-record commits, require at least 10% median improvement with no more than 10% p95 regression. Run three alternating baseline/candidate pairs on tmpfs and persistent storage; retain all samples. Report open/first-read/shared-cache, memory, mixed-workload and cleanup tradeoffs. Correctness gates cannot be waived by speed. Independent sensitivity cells vary one dimension at a time.

## Measured decision

All 66 seed/measure/mixed process invocations completed successfully. Three alternating pairs per medium provided 120 warm-private single-record commit samples per arm and medium. Tmpfs median improved from 113.017 to 88.182 ms and p95 from 139.141 to 104.549 ms. ZFS median improved from 129.086 to 111.505 ms, but p95 increased from 152.351 to 180.195 ms. The candidate fails the predeclared adoption rule; neither a later subset nor a changed aggregation rule is substituted. Background load was observed, not controlled, so these measurements do not establish that the code alone caused the ZFS tail change.

The retained-history refusal is a separate correctness improvement. Issue #17's performance-improvement acceptance remains unmet; the new workload and negative result do not close that issue.

## Limits

The driver distinguishes a fresh process or private handle from a cold kernel block cache; it does not drop host caches. Allocator counts, per-phase bytes hashed/read and SQLite VM counters remain explicitly unmeasured unless a separate retained measurement supplies them. Peak Linux resident memory comes from VmHWM and is process-wide. Snapshot reconstruction, canonical manifest hashing and retained-state validation remain linear in retained state. This is not a constant-time commit claim.

## Verification and lifecycle

Retain exact driver/config/source/lock/runtime identities, source-bound commands and raw reports outside the repository's public benchmark corpus. The current source must pass engine tests, lints, proofs, application acceptance and completion gates before archive. Performance verdict and exact retained result locations are recorded in the benchmark documentation after both arms execute.
