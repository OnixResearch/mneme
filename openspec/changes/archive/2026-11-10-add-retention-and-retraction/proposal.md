## Why

A durable memory workspace must be able to stop using withdrawn evidence and honor requests to forget it. Removing a source row is insufficient when its text, claims, vectors, explanations, or summaries remain in other stores, and replaying an older snapshot can recreate deleted information. At the same time, ordinary source-content pruning must not silently assert that a claim became false or erase unrelated independent support.

## What Changes

- Distinguish source-content pruning, assertion retraction, valid-time expiry, and explicit forget/erasure, with precise authorized selectors and visible outcomes.
- Commit an eligibility barrier before asynchronous cleanup so current, historical, cached, and in-flight queries cannot continue using targeted evidence after the barrier becomes effective.
- Invalidate dependent proof alternatives and semantic copies while preserving independently supported conclusions when the operation permits them.
- Track managed-store purge, unavailable external copies, failures, and replay suppression separately from logical withdrawal.
- Make retention execution resumable and idempotent, including restart, stale-worker, shared-blob, and backup-restore cases.

## Capabilities

### New Capabilities

- `memory-retention`: Scoped retention plans, withdrawal barriers, support invalidation, physical cleanup accounting, and suppression of forgotten data during replay and rebuild.

### Modified Capabilities

None. This is a new capability in an unimplemented repository.

## Impact

The Rust coordinator, immutable blob lifecycle, evidence eligibility, query publication, derived records, working-file publication, and rebuild jobs must all consult the same retention state. Datalog, lexical/vector indexes, caches, summaries, explanations, and task checkpoints must participate when those components exist. Interfaces expose what was withdrawn and what was physically removed without claiming control of inaccessible external copies or forensic erasure of storage media.

The proposal specifies future behavior; it introduces no runtime implementation or deletion operation.

## Dependencies

- Requires [`add-canonical-workspace`](../../archive/2026-11-10-add-canonical-workspace/proposal.md) for atomic ledger commits, current eligibility checks, and recovery.
- Requires [`add-evidence-memory`](../../archive/2026-11-10-add-evidence-memory/proposal.md) for source identity, assertion lifecycle, evidence ancestry, and alternative derivations.
- Coordinates with [`add-datalog-views`](../2026-11-10-add-datalog-views/proposal.md), [`add-hybrid-recall`](../2026-11-10-add-hybrid-recall/proposal.md), and [`add-memory-consolidation`](../2026-11-11-add-memory-consolidation/proposal.md) as those projections and derived copies are added; their absence does not block the initial direct-read retention path.
- Follows the [shared architecture](../../../../docs/architecture.md) and the [reuse assessment boundary](../../../../docs/reuse.md).
