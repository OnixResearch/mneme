# Why

Agents need to recall exact names, related entities, prior episodes, and loosely described experiences within a small context budget. One ranking method does not cover those needs. Retrieval must also preserve who may see a memory, which revision supplied it, and whether a candidate set is incomplete. An empty ranked result must never silently become a factual negative.

# What Changes

- Add a scoped recall planner combining lexical search and structured queries, with optional vector candidates.
- Make the lexical/raw-episode path independently useful before embeddings exist.
- Pin every retrieval request and candidate to coherent workspace and index versions.
- Fuse and pack candidates with stable evidence references, ancestry deduplication, and explicit truncation.
- Separate execution status, index coverage, result exhaustiveness, and freshness in the response.
- Apply retraction, authorization, and erasure barriers before searching and again before returning results.

# Capabilities

## New Capabilities

- `memory-retrieval`: Authorized, versioned recall that combines exact and approximate candidates without treating search omissions as knowledge.

## Modified Capabilities

None. This is a new capability; no baseline implementation exists.

# Impact

The Rust query API will expose recall as a structured operation, with source references suitable for evidence views and agent context. Lexical and vector indexes remain rebuildable projections. Embedding choice and fusion policy remain replaceable, measurable design decisions. This change does not execute retrieved instructions or make retrieved assertions automatically authoritative.

# Dependencies

- [Evidence memory](../../archive/2026-11-10-add-evidence-memory/proposal.md): eligible records, source spans, assertion status, temporal validity, and evidence ancestry.
- [Datalog views](../../archive/2026-11-10-add-datalog-views/proposal.md): exact relation queries and their coverage contract; lexical baseline can land first.
- [Retention and retraction](../../archive/2026-11-10-add-retention-and-retraction/proposal.md): deletion barriers, invalidation, and replay suppression.
- [Canonical workspace](../../archive/2026-11-10-add-canonical-workspace/proposal.md): committed source revisions and publication identity.
- [Shared architecture](../../../../docs/architecture.md): scope, authority, and local-first boundaries.
