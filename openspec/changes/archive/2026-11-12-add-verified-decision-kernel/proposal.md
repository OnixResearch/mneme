# Add a verified decision kernel

## Why

The 2026-11-12 audit reproduced defects whose root cause was a decision made
inline, differently in each shell: a retry answered with a stale-base error, a
working file replaced after a check that no longer held, an acceptance gate
satisfied by an empty requirement list, an "absent" answer from an incomplete
evaluation, a retracted assertion accepted again. Tests pinned some cases and
missed the rest.

Those decisions are small, total functions over facts the shell has already
read. Stating them once, in a crate that can be translated to Lean, lets the
repository prove the properties the specifications demand instead of sampling
them.

## What Changes

- Add `crates/mneme-kernel`: a dependency-free, `no_std`, panic-free crate of
  decision functions for commit admission and idempotent replay, working-file
  publication, physical purge, cleanup accounting, restore gating, scope
  isolation, assertion lifecycle, acceptance status, completeness and absence,
  budgets, excerpt windows, and byte-level syntax checks.
- Route the corresponding decisions in the store, memory, retention, document,
  Datalog, recall, Prolog and evaluation crates through the kernel.
- Add `proofs/kernel`: the Charon/Aeneas translation of the kernel and Lean
  theorems over it, with an inventory that names every theorem and its subject.
- Add `scripts/verify-kernel-proofs.mjs` and `just proofs`: regenerate the
  translation, require it to match the checked-in copy, refuse escape hatches,
  build the proofs, and audit every theorem's axioms.
- Provide the pinned extractor, Lean release and Scryer engine in the
  development shell.

## Capabilities

### New Capabilities

- `verified-decision-kernel`: the decision kernel, its translation, the proved
  properties, and the gate that keeps the three in step.

### Modified Capabilities

- `octet-lint-gate`: the baseline still described the first adoption (the
  `mneme-core` library, a check named `octet-core`), which the shipped
  workspace-wide gate replaced. This change adds a crate to that gate and a
  second assurance gate beside it, so it brings the baseline text in line with
  the gate that runs: whole workspace, all targets, the `octet` check, and no
  baseline in the strict check.

The product shells keep their specified behaviour; the audit remediation makes
them conform to the existing requirements.

## Impact

Prerequisites: `add-canonical-workspace`, `add-evidence-memory`,
`add-retention-and-retraction`, `add-memory-evaluation`.

One new workspace crate without external dependencies. One new Lean project
whose dependencies (the Aeneas Lean library and Mathlib) are fetched by Lake
and are not linked into the product. The proof gate needs the pinned Charon,
Aeneas and Lean tools; it is a development gate and is not part of the product
build.
