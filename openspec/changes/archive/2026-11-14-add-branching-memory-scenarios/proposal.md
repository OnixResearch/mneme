# Change Proposal: add-branching-memory-scenarios

## Problem

Mneme's existing evaluation suites cover fixed examples and continuation
checkpoints, but they do not describe how an agent's visible observations,
world mutations, memory operations, and uncertain action outcomes interact over
isolated branches. Synthetic filenames or a fixed transcript cannot establish
that production memory APIs, local verifiers, or draft retention inventories
behave correctly after corrections, forgetting, restarts, or interrupted
actions.

## Decision

Add a bounded branch-tree contract fixture and a standalone callable runner in
`mneme-eval`. Each worker receives only its declared observations and world
inputs; hidden expectations remain in an independent oracle. Every branch starts
from its declared parent state in an isolated workspace and repository, and its
report contains observed API, filesystem, and verifier results. Deterministic
fixed-transcript memory trajectories remain distinct from a closed-loop local
coding task whose actual verifier is run before and after repair.

## Scope

Capability: `branching-memory-scenarios`. Prerequisites:
`add-memory-evaluation` supplies the evaluation contracts and `fix-draft-custody`
supplies the session-owned draft behavior exercised by independent branches.

The fixture exercises production correction and supporting-evidence revisions,
support retraction, pruning and forgetting across restarts and old revisions,
scope-denied reads, failure/panic/cancellation/timeout isolation, lost action
observations, read-only resume, and exact session/version draft recovery. The
draft scenario registers and uses the production draft participant APIs and
requires an independent filesystem walk before accepting cleanup evidence.

The runner emits `mneme.branching-report` as a contract fixture report. It does
not measure model quality, compare learned policies, or make a performance
claim. Parent integration wires the fixture and public CLI entry point into the
existing manifests and acceptance surface.
