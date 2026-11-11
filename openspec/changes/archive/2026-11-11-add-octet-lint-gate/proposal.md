# Add the Octet lint gate

## Why

OnixResearch builds Octet as the evidence-backed checked path for Rust systems
code. Mneme currently uses rustfmt, Clippy, and tests but does not consume
Octet, so its Tiger Style and closed-interface rules are not part of the
repository's verification. Adding Octet as a pinned development dependency
gives the workspace a real, reproducible lint gate before more domain code is
written.

## What Changes

- Pin the Octet flake as an input and expose its `cargo-octet` runner in the dev
  shell and as a flake app.
- Add the consumer-owned `dylint.toml` starter profile and
  `[workspace.metadata.octet]` runner policy, scoped initially to the pure
  `mneme-core` library.
- Add an `octet-core` flake check that runs the pinned Octet runner against that
  scope with the locked dependencies, so `nix flake check` verifies it.
- Fix the findings the starter profile reports in `mneme-core` rather than
  suppressing them, and keep every disabled lint explicit with its rollout
  reason in the config template.

## Capabilities

### New Capabilities

- `octet-lint-gate`: A pinned Octet runner, consumer configuration, and scoped
  flake check for the Rust workspace.

### Modified Capabilities

None. Source behavior is unchanged except for any lint-driven cleanup in the
selected scope.

## Impact

The flake gains a private SSH input pinned by revision; its own nixpkgs/rust
inputs remain independent so the existing Rust toolchain and package set do not
change. `dylint.toml` and workspace metadata are consumer-owned. The first gate
covers `mneme-core` only; extending scope is a later reviewed change. Octet is
a development/CI tool, not linked into the application.

## Dependencies

- [typed-records](../2026-11-10-add-preserves-record-model/proposal.md)
  owns the `mneme-core` library selected for the first scope.
