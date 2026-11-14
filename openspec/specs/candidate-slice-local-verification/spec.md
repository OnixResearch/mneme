# candidate-slice-local-verification Specification

## Purpose
How exact candidate work versions are verified locally under versioned profiles with bounded, retained, drift-checked evidence that never grants trusted acceptance.

## Requirements

### Requirement: Exact candidate profile identity
The CLI SHALL bind each local verification to the exact candidate commit/tree and bounded source inventory, selected projected slice/work version, task/specification/mapping identities, and profile source digest. The full-product profile SHALL contain every admitted gate, including the explicit kernel-proof job, and SHALL remain distinct from bootstrap and slice profiles.

#### Scenario: Full profile retains kernel proof
- **WHEN** the full-product profile is constructed from admitted controller source
- **THEN** it SHALL contain all ten current gates and SHALL bind `node scripts/verify-core-dependency.mjs proofs` as a separate job

#### Scenario: Changed candidate cannot reuse a local result
- **WHEN** candidate files, work projection, selected task, profile, or tracked source set changes
- **THEN** verification SHALL refuse or report source drift rather than reuse an earlier passing observation

### Requirement: Bounded local gate observation
The CLI SHALL execute only the exact caller-pinned profile, drain output under its bound, enforce a monotonic timeout and operator cancellation, kill and wait for the process before another gate starts, and retain hashed logs plus exit/signal/timing data. Nonzero exit codes SHALL remain negative outcomes.

#### Scenario: Gate failure remains a negative outcome
- **WHEN** a Rust gate exits with code 101 while its wrapper exits successfully
- **THEN** the local observation SHALL record the Rust gate failure and SHALL NOT report all gates as passed

#### Scenario: Timeout or cancellation terminates the worker
- **WHEN** a gate exceeds its deadline, output limit, or receives operator cancellation
- **THEN** the runner SHALL terminate the process group, wait for its worker, preserve a non-passing disposition, and not start the next gate until termination is confirmed

### Requirement: Local observations never manufacture acceptance
Repository task checkboxes, profile files, log hashes, and local reports SHALL NOT create a trusted acceptance receipt. Candidate capture provenance and accepted evidence SHALL remain explicitly unavailable until their external owners provide those authorities.

#### Scenario: Local report has no trusted acceptance
- **WHEN** every local gate passes and its logs recheck successfully
- **THEN** the result SHALL remain `local-observation-only`, `accepted=false`, and receipt-free

#### Scenario: Host capture or Kiln executor is unavailable
- **WHEN** the caller supplies only a local candidate inventory or local logs
- **THEN** Mneme SHALL report the capture reference as unverified and SHALL NOT claim Kiln/Lattice qualification
