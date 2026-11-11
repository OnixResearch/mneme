# Why

An accumulating record of episodes is useful evidence but is difficult to review and repeatedly retrieve. Durable summaries, entity facts, and procedural lessons can make that record more useful only if interpretation remains distinguishable from observation. Consolidation therefore needs reviewable, source-linked proposals, not an untracked rewrite of memory based on a partial search result.

# What Changes

- Define bounded consolidation over pinned, authorized source revisions and explicit input batches.
- Produce typed proposals for summaries, assertion revisions, conflict annotations, and procedural lessons.
- Preserve source ancestry, separate valid and recorded time, and retain independent support.
- Route acceptance through ordinary validated transactions with base-revision, source, rule/policy, and retention checks.
- Record incomplete scans, retries, and model/extractor versions without treating a failed run as complete review.
- Keep original evidence and operational procedures unchanged until a separately accepted command applies the proposal.

# Capabilities

## New Capabilities

- `memory-consolidation`: Evidence-preserving generation and review of durable memory proposals from bounded source batches.

## Modified Capabilities

None. This is a new capability; no baseline implementation exists.

# Impact

The Rust core will gain a consolidation job boundary and proposal review data. Extraction may use deterministic transformations or an optional model adapter; neither establishes source truth. The UI and agent API can inspect, accept, revise, or reject proposals through normal commands. This change does not train model weights, erase sources, execute learned procedures, or introduce background acceptance by default.

# Dependencies

- [Evidence memory](../archive/2026-11-10-add-evidence-memory/proposal.md): episodes, assertion status, temporal fields, source revisions, and derivation ancestry.
- [Memory retrieval](../archive/2026-11-10-add-hybrid-recall/proposal.md): bounded candidate collection with explicit coverage and non-exhaustiveness.
- [Retention and retraction](../archive/2026-11-10-add-retention-and-retraction/proposal.md): eligible source policy, deletion barriers, and replay suppression.
- [Canonical workspace](../archive/2026-11-10-add-canonical-workspace/proposal.md): compare-and-swap acceptance and idempotent transactions.
- [Shared architecture](../../../docs/architecture.md): interpretation, authority, and local-first boundaries.
