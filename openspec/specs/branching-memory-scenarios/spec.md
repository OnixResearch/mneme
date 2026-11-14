# branching-memory-scenarios Specification

## Purpose
How isolated branch trees exercise memory, coding and draft-custody trajectories against production APIs with hidden oracles and independently observed outcomes.

## Requirements

### Requirement: Bounded branching scenario runner

The evaluation harness MUST accept a versioned `evaluation/branching` fixture
with a nonzero seed, fixed logical clock, bounded rooted branch tree, scope,
visible observations, initial world, comparison mode, and separate hidden
oracle. It MUST reject invalid IDs, duplicate or missing required branches,
malformed tree edges, unknown fields, unordered observations, and limits beyond
the fixture's hard caps before executing any scenario step.

#### Scenario: Invalid tree is refused before effects

- GIVEN a fixture with a dangling or forward parent edge
- WHEN the standalone runner loads it
- THEN it returns a concrete validation error without creating a branch world.

### Requirement: Branch effects are isolated

Each branch MUST start from its declared ancestor chain in an isolated
repository and Mneme workspace. Failure, panic, cancellation, and timeout MUST
remain distinct terminal outcomes, and no branch's uncommitted world mutation
or action count may contaminate a sibling. A repeated semantic replay MUST
produce the same observations and outcomes while using fresh run and record
identities.

#### Scenario: Failed branch does not contaminate its sibling

- GIVEN a branch mutates its repository and then fails
- WHEN a sibling runs from the scenario root
- THEN it observes the initial repository and no action records from the failed
  branch.

### Requirement: Memory trajectories use production operations

Contract fixtures MUST exercise production correction/support, retention,
restart, API read, and scope-denial paths. A correction MUST retain prior
assertion history; retracted support MUST be excluded from the recomputed root
set; pruning and forgetting MUST be checked after a workspace rebuild and
against the actual payload path; an old revision MUST NOT replay forgotten
content; and an out-of-scope request MUST not disclose it.

#### Scenario: Forgetting survives restart and old-revision recall

- GIVEN a source whose content was recalled before forgetting
- WHEN a forget barrier commits, the workspace restarts, and the old revision
  is read through the production API
- THEN source content remains withheld and an unauthorized scope receives no
  source content.

### Requirement: Resume is read-only after a lost observation

A scenario MUST record an action whose effect is independently observed but
whose observation is deliberately withheld from the checkpoint. Resume MUST
surface uncertainty, MUST NOT invoke the action again, and MUST NOT change the
world, workspace revision, eligibility generation, or action count.

#### Scenario: Resume after an action response was lost

- GIVEN an action has one observed world effect and its outcome record is
  absent
- WHEN the production resume API opens the checkpoint
- THEN it reports uncertainty and the independent action count remains
  unchanged.

### Requirement: Coding results use the actual bounded verifier

A closed-loop coding scenario MUST run a real local verifier against the
candidate repository. Its initial candidate MUST fail the visible requirement,
a repair MUST pass, and a later candidate or requirement change MUST invalidate
the stored verifier evidence. Stale evidence MUST NOT verify changed bytes.

#### Scenario: Candidate changes after a green verifier

- GIVEN an actual verifier passed for one source digest
- WHEN the candidate changes and the prior evidence is inspected
- THEN the changed input is not accepted by the prior evidence and a fresh
  bounded verifier result is reported.

### Requirement: Draft cleanup is independently enumerated

Draft session scenarios MUST use production session/version inventory and
recovery APIs and the registered retention participants. A cleanup receipt
alone MUST NOT establish physical cleanup. A bounded independent filesystem
walk MUST detect an artifact created after planning, and a later resumed cleanup
MUST be accepted only after the artifact is physically absent.

#### Scenario: Retention misses a late temporary draft

- GIVEN multiple real editing sessions and an artifact appears after the
  retention plan was produced
- WHEN cleanup returns its receipt
- THEN independent enumeration detects the unplanned artifact and refuses a
  complete-cleanup claim until the exact artifact is removed and cleanup is
  resumed.

### Requirement: Contract fixtures are not performance evidence

Branching reports MUST identify their class as `contract-fixture` and MUST
distinguish `fixed-transcript` from `closed-loop` cases. They MUST NOT be
presented as model-quality, external-benchmark, or performance measurements.
Existing task-continuation fixtures and their independent postcondition checks
MUST remain available and unchanged.

#### Scenario: Report classifies a scripted contract run

- GIVEN a branching fixture completes its contract checks
- WHEN its report is emitted
- THEN it identifies the run as a contract fixture and reports each case's
  comparison mode without claiming model performance.
