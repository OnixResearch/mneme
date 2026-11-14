## Why

Kiln/Lattice need a stable, bounded account of Mneme's admitted implementation work. The repository has a changing plan, archived baseline capabilities, task checkboxes, specifications, and optional experiments; none of those local signals alone is acceptance authority.

## What Changes

- Add a versioned Rust projection for the complete admitted plan and OpenSpec packages, with deterministic source, task, specification, obligation, and profile identities.
- Map each active task explicitly to requirement/scenario identities, a verification profile, and exact task prerequisites; refuse ambiguous, cyclic, invalid, or unsupported source.
- Preserve archived capabilities as historical baseline and separate selected work from optional experiments.
- Keep repository task status, local readiness observations, and externally trusted acceptance distinct.

## Capabilities

### New Capabilities
- `versioned-work-projection`: deterministic, source-bound projection of Mneme's admitted work without granting acceptance authority.

## Impact

Prerequisite: `extract-headless-engine` establishes the exact application/engine
source and verification boundary projected by this tooling.

Adds an `mneme implementation project` interface and Rust projection modules in `mneme-cli`, contract fixtures built by its unit tests in temporary repositories (active, partial, archived, blocked, cyclic and changed-source plans), and operator notes in `docs/implementation-loop.md`. Kiln currently accepts only GitHub-issue and Cairn-task source kinds, so this package does not fabricate a Kiln source identity or claim an upstream intake.
