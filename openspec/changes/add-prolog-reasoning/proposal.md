# Why

Some later tasks may benefit from goal-directed search, hypothetical assumptions, and bounded plan enumeration beyond the first Datalog views. Those uses should be evaluated without making an unbounded logic interpreter a dependency of ordinary memory. Results must remain conditional on their facts, assumptions, and rules, and proposed plans must not execute as a side effect of asking a question.

# What Changes

- Define an optional engine-neutral Prolog query and plan adapter over pinned canonical facts and selected immutable Datalog results.
- Require explicit capability discovery, versioned rule profiles, isolated execution, and bounded serialized terms.
- Separate complete search, partial solutions, timeout, cancellation, and unknown negative outcomes.
- Attach premise, rule, assumption, scope, and revision provenance to certifiable results; label uncertified candidates as hypotheses.
- Return plans and fact changes only as proposals through the ordinary agent-memory command API.
- Evaluate Scryer and SWI against the contract before selecting an engine; do not assume tabling or incremental features exist in either integration.

# Capabilities

## New Capabilities

- `prolog-reasoning`: Optional bounded goal and plan search with conditional support, read-only snapshot inputs, and explicit proposal outputs.

## Modified Capabilities

None. This is a new capability; no baseline implementation exists.

# Impact

The Rust core may later host an isolated optional adapter. The agent API gains capability metadata and query/plan proposal types only when the adapter is enabled. Recording, lexical recall, Datalog views, and workspace editing remain usable without it. This change neither selects a Prolog implementation nor promises formal verification, complete arbitrary search, or automated tool execution.

# Dependencies

- [Datalog views](../archive/2026-11-10-add-datalog-views/proposal.md): immutable selected relations with exact revision, scope, completeness, and provenance metadata.
- [Agent memory API](../archive/2026-11-10-add-agent-memory-api/proposal.md): capability discovery, bounded query transport, proposal acceptance, and error semantics.
- [Evidence memory](../archive/2026-11-10-add-evidence-memory/proposal.md): assertion status, premise identity, and conditional derivation records.
- [Retention and retraction](../archive/2026-11-10-add-retention-and-retraction/proposal.md): current source eligibility and erasure barriers for optional projections.
- [Canonical workspace](../archive/2026-11-10-add-canonical-workspace/proposal.md): acceptance through serialized revision-checked transactions.
- [Shared architecture](../../../docs/architecture.md): optional engine evaluation and one-way logic boundaries.
