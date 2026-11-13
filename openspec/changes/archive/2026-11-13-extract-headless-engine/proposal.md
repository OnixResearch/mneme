# Extract the headless memory engine

## Why

The user selected the entire headless engine, not just record types or pure
decisions, for extraction into private `OnixResearch/mneme-core`. Backend
consumers should not need Mneme's desktop dependencies or a sibling checkout.

## What Changes

- Preserve the backend's Git history and move its eleven Rust libraries,
  tests, kernel translation, proof inventory and Lean proofs into the new repo.
- Make the engine independently buildable and verifiable with the existing
  pinned Rust, Nix, Octet and proof tools, without Rats or Iced.
- Keep the CLI, desktop and application evaluation harness in Mneme. Pin all
  engine dependencies to one exact private Git revision and remove the local
  backend source copies.
- Keep all application acceptance behavior and engine Rust/lint/proof gates;
  a repository split must not silently reduce verification coverage.
- Publish the extracted repository privately. Do not push the original Mneme
  repository or infer a public license grant.

## Capabilities

### New Capabilities

- `headless-engine-extraction`: source ownership, reproducible dependency
  identity and verification across the engine/application repositories.

### Modified Capabilities

- `verified-decision-kernel`: the engine repository owns kernel source and
  proofs; Mneme verifies the same upstream revision it compiles.

## Impact

Prerequisites: `add-verified-decision-kernel`, `add-agent-memory-api`,
`add-image-attachments`, `add-weighted-rank-fusion`.
This is assurance/build tooling, not a new runtime memory capability. Public
crate names, APIs, record formats, database state and retrieval behavior remain
unchanged. The application still evaluates all nineteen product capabilities.
