# Implementation progress

The repository begins with the product specifications and build/bootstrap tooling.
The Mneme application is not yet implemented or verified complete.

## Setup baseline: 2026-11-10

- The product language is Rust. The selected UI foundation is `brittonr/rats`
  Ratcore and native Iced widgets at the revision in docs/rats-integration.md.
- The exact Rust 1.99.1 toolchain and authentic Nix input lock are present.
  The Linux shell includes the Rats native runtime libraries and Xvfb tooling.
- `npm run check` passed: twelve strict OpenSpec changes, documentation and
  lifecycle checks, and 23 setup/loop-control regression tests. The plan has
  113 requirements, 158 scenarios, and 133 unchecked product tasks.
- `nix flake check --all-systems --no-build --no-write-lock-file` evaluated the
  four declared shell/check platforms. This is not cross-platform build evidence.
- `nix flake check --no-write-lock-file --print-build-logs` built and passed the
  Linux documentation and loop-control derivations. These are planning/tooling
  checks; no Rust application package exists yet.
- `nix develop --command bash -euc 'just setup && just check'` passed using the
  pinned Node/Rust shell. Rust tools, Rust source availability, and all six native
  UI library/pkg-config lookups passed. Live `xvfb-run -a true` could not start in
  this execution environment: Xvfb could not open Unix listeners and a minimal
  AF_UNIX socket probe returned `EPERM`. Retest live GUI startup on the developer's
  Linux host; this is not evidence of an application rendering test.
- The current stop predicate returns 1, and full implementation verification
  correctly rejects the unimplemented plan. No completion receipt was created.

The next implementation work is the real Rust workspace, typed record/evaluation
scaffold, and first durable source/evidence slice described in the prompt.

## Resume point

Read the repository instructions, the implementation prompt, and the dependency
order in `docs/plan.json`. Inspect the current source before selecting the next
unfinished, dependency-ready task. Preserve the Rust implementation requirement
and the user-selected Rats UI foundation in docs/rats-integration.md.

## Evidence and handoff

Append the implemented capability, relevant files, commands and actual results,
remaining limitations, and next actionable task after each meaningful slice.
Keep application completion distinct from planning-tool and loop-control checks.

Use `node scripts/loop-state.mjs verify` to produce final verification evidence.
Use the controller's `block` command only for an evidenced external blocker,
including the concrete next action needed to resume. A blocker is not completion.
This progress log is mutable and does not itself establish completion.
