# Version project direction and export bounded decision context

## Why

[Issue #21](https://github.com/OnixResearch/mneme/issues/21) asks a returning
session to recover one selected objective, applicable decisions, evidence and
next unresolved obligation without replaying every episode. Direction is
versioned memory, not a scheduler, another decision store or acceptance authority.

## What Changes

- Immutable direction revisions retain objectives, interpretation, change reasons,
  exact decision/assumption/alternative/evidence/method/work references, unresolved
  questions, proposed work and parked work.
- Immutable native attempt bindings retain the direction, decisions, assumptions,
  original workspace and separate work/candidate/policy/verifier subjects used.
- A shared read-only context service exposes reproducible manifests through the
  native Direction tab, `mneme direction` and `mneme_direction_context` MCP.
- Context preserves canonical support, ancestry, applicability and lifecycle
  separately from exposure/ranking. Current correction, access, withdrawal and
  forgetting fences apply before reuse and export.
- Explicit local-operator answers resolve only the exact question and handoff
  scope. A forged entity property cannot impersonate the canonical human writer.
- Declared local Cairn context preserves captured owner identities and authority
  classes, optional absence and portable text omission without network discovery
  or a new policy evaluator.

## Capabilities

### New Capabilities

- `project-direction-context`: exact direction history, native attempt bindings,
  bounded read-only context, scoped human handoffs and declared local context.

### Modified Capabilities

None. Existing evidence, work, acceptance and delegation owners remain owners.

## Impact

Application code lives in `mneme-notes::direction`,
`mneme-desktop::model::direction`, the native Direction panel and CLI/MCP
adapters. ResearchDesk remains the sole investigation/decision record owner;
direction consumes its canonical engine envelope and typed `research-inputs`,
preserving captured native ADR metadata as project information. Engine source,
kernel decisions, Rats and engine pins are not changed by this package.

The `direction/context` evaluation suite and a real CLI/MCP process regression
are source-delivered. Execution, native visual proof, integration, required-plan
registration and qualification are parent-owned and pending. This package is
active, not an archived or verified baseline. No live Kiln/Lattice handoff,
model/context-quality improvement, matched-budget result or external acceptance
is claimed.

## Dependencies

- [Agent memory API](../../specs/agent-memory-api/spec.md).
- [Versioned work projection](../../specs/versioned-work-projection/spec.md).
- [Candidate verification](../../specs/candidate-slice-local-verification/spec.md).
- [Evidence memory](../../specs/evidence-memory/spec.md) and
  [retention](../../specs/memory-retention/spec.md).
- [Typed MCP tools](../../specs/typed-mcp-tools/spec.md).
- [ResearchDesk #20](https://github.com/OnixResearch/mneme/issues/20),
  [Kiln #62](https://github.com/OnixResearch/kiln/issues/62) and the native
  [Cairn context contract](https://github.com/OnixResearch/cairn/blob/main/docs/agent-guidance-context.md).
