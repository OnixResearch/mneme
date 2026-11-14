## Why

An implementation task needs candidate-bound local evidence that is independent of task checkboxes and archived application receipts. The CLI can execute exact repository profiles and retain bounded logs, but the trusted candidate-capture and accepted-evidence owners are upstream.

## What Changes

- Derive versioned bootstrap, slice, and full-product profiles from the admitted Mneme controller commands and source pins, retaining the explicit kernel-proof gate.
- Execute an externally pinned candidate inventory, profile, work projection, and selected work version in a clean candidate tree with bounded output, monotonic timeout, and operator cancellation.
- Retain a local-only observation and independently recheck its exact logs and current candidate/work/profile identities.
- Report candidate capture references as unverified and leave accepted/receipt fields empty until the host capture and Kiln executor integrations exist.

## Capabilities

### New Capabilities
- `candidate-slice-local-verification`: independently runnable local observations for exact projected work without treating them as trusted acceptance.

## Impact

Prerequisite: `project-versioned-openspec-work` supplies the versioned work and
obligation identities bound into each candidate observation.

Adds `mneme implementation profile|verify|check` interfaces and Rust profile/process/evidence modules in `mneme-cli`, candidate/profile contract fixtures built by its unit tests (real `/bin/sh` gates for failure, timeout, cancellation, drift, tampered evidence and blocked slices), and operator instructions in `docs/implementation-loop.md`. Kiln #46 still lacks the executor, and Lattice still lacks the host-owned candidate capture path; this package does not claim those capabilities.
