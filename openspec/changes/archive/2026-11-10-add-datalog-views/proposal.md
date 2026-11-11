# Why

People and agents need tables, dependency paths, and rule-derived views over the same accepted knowledge. A search index cannot establish a complete relation, and a rule result is only justified by its premises and the rules used. The workspace therefore needs a bounded relational projection that can be rebuilt from a committed revision and explained without becoming a second authority.

# What Changes

- Define a Datalog adapter over authorized, committed workspace snapshots and accepted evidence records.
- Version rule bundles, projection builds, relation coverage, and query results together.
- Permit negation only after the relevant relation is declared complete for the selected scope and revision.
- Return explicit execution, coverage, freshness, and provenance metadata; timeouts and row limits never imply absence.
- Recompute complete snapshots initially, preserving independent support after retraction and honoring retention barriers before publication.
- Evaluate Cozo as a candidate behind the contract. Do not select an engine or promise incremental maintenance in this proposal.

# Capabilities

## New Capabilities

- `datalog-views`: Bounded, explainable relational views with explicit snapshot, scope, completeness, and support semantics.

## Modified Capabilities

None. This is a new capability; no baseline implementation exists.

# Impact

The Rust core will gain a projection boundary and query envelope consumed by retrieval, tables, graph views, and the optional Prolog adapter. Projection data remains disposable. Rule registration is a validated operation rather than execution of text found in documents. This change adds no automatic fact acceptance and no Prolog dependency.

# Dependencies

- [Canonical workspace](../../archive/2026-11-10-add-canonical-workspace/proposal.md): committed snapshots, serialized publication, and revision identity.
- [Evidence memory](../../archive/2026-11-10-add-evidence-memory/proposal.md): assertion status, temporal fields, exact sources, and evidence ancestry.
- [Retention and retraction](../../archive/2026-11-10-add-retention-and-retraction/proposal.md): current eligibility and deletion barriers when projections are present.
- [Shared architecture](../../../../docs/architecture.md): authority and cross-engine constraints.
