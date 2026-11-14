# sustained-workload-scaling Specification

## Purpose
How retained-workload operation cost is measured reproducibly and how history materialization refuses explicitly at its bound before decoding beyond it.

## Requirements

### Requirement: Independently runnable sustained workload

The repository SHALL provide a pinned Rust workload driver covering single-record commits and mixed source, episode, claim, acceptance, correction, checkpoint, recall, explanation, consolidation, forgetting and cleanup operations. Live membership, retained history, source volume and scope count MUST be independently declared. Identical replay and conflicting content MUST have independently checked outcomes.

#### Scenario: A mixed operation changes earlier meaning

- **WHEN** a mixed trace appends, corrects, resumes or forgets memory
- **THEN** its oracle checks exact retained identities, lifecycle and source support rather than accepting process exit alone.

### Requirement: Measured ownership and resource distinctions

Reports MUST retain raw latency samples and failures, exact configuration/source/lock/runtime identities, and explicit cache ownership and storage-medium observations. A new process or private handle MUST NOT be described as a cold kernel cache. Unmeasured allocation, I/O or database counters MUST remain explicitly unmeasured.

#### Scenario: A measurement has unavailable counters

- **WHEN** the runtime cannot observe allocator counts or SQLite VM work
- **THEN** the report identifies that absence rather than emitting zero or inferred measurements.

### Requirement: Predeclared performance qualification

An optimization SHALL be judged against target workloads and budgets recorded before candidate measurement. Comparisons MUST preserve unfavorable runs, startup, memory, cleanup and tail-latency tradeoffs. Performance results MUST NOT waive identity, eligibility, publication/recovery or source-bound verification obligations.

#### Scenario: A faster candidate violates a retained identity

- **WHEN** a candidate improves latency but fails an independent state or integrity check
- **THEN** it is not qualified for adoption.

#### Scenario: A median improvement exceeds the tail budget

- **WHEN** an optimization improves median latency but fails its predeclared tail-latency budget
- **THEN** the complete comparison remains retained, the candidate is not adopted, and the performance-improvement obligation remains unmet.
