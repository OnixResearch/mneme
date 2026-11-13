# Design: verified decision kernel

## Context

Mneme's shells (store, memory, retention, documents, Datalog, recall, Prolog,
evaluation) each made the same kinds of decision inline. The audit of
2026-11-12 found the same decision made differently in different places and
several decision tables with a wrong or missing row. AGENTS.md already asks for
a deterministic functional core with an imperative shell; this change makes the
core a separate crate and proves it.

## Decisions

### One dependency-free crate in the extraction subset

`mneme-kernel` is `no_std`, has no dependencies and forbids `unsafe`. Its
functions take facts as plain structs of booleans, small enums, `u64`s and
two-word digests, and return an enum or a boolean. Loops are index loops over
slices with an accumulated flag. There are no iterators, closures, early
returns inside loops, formatting, or bindings named like a module; the crate
documentation lists these rules, and the gate enforces them indirectly because
a violation breaks the translation or its Lean build. `Debug` is derived only
under a default feature that the extraction switches off.

### Digests cross the boundary as two machine words

A 32-byte digest becomes `Digest { hi: u128, lo: u128 }` through
`u128::from_be_bytes` on each half in `mneme-core`. The conversion is injective
and outside the proved code; it is part of the trusted base.

### Proofs are about the translation, bound byte for byte

Charon and Aeneas translate the crate to `proofs/kernel/MnemeKernel.lean`. The
file is checked in and never edited. The gate regenerates it and compares
bytes, so a theorem can never silently describe an older kernel. Theorems live
in `proofs/kernel/MnemeKernelProofs/`, one file per kernel module, and are
listed in `proofs/kernel/inventory.json` with the kernel functions they are
about. The gate requires every public theorem to be listed, every listed
theorem to exist, and every public kernel function to be a subject.

### Two pins, as in the sibling Noble project

The extractor is Aeneas revision `505b6ca3` with its pinned Charon and Rust
nightly. The Lean side builds against Aeneas Lean library revision `1238879f`
on Lean 4.35.0, with Mathlib at the revision that library pins. The same pair
is in use in OnixResearch's Noble repository; no Mneme code is copied from it.

### The gate is a development gate

Building the Aeneas library and Mathlib is too slow and too large for the
product build, and Lake fetches them from the network. The gate is therefore a
script (`scripts/verify-kernel-proofs.mjs`, `just proofs`) run in the
development shell, not a `nix flake check`. The completion controller records
its result with the other gates.

## Trusted base and non-claims

- Trusted: rustc's meaning of the kernel source, Charon and Aeneas, the Aeneas
  Lean library's model of scalars, slices and loops, Lean's kernel, Mathlib
  lemmas used, the digest conversion.
- Not claimed: that a shell passes true facts to the kernel or performs the
  decided effect; those remain covered by tests, fault injection and the
  reproductions recorded with the audit.

## Alternatives considered

- Verus or Kani annotations on the shells: closer to the effectful code, but
  the shells depend on SQLite and the filesystem, which neither tool models.
- A hand-written Lean model: easy to prove and free to drift from the code.
- Property tests only: what the repository had; they sample the table.
