# Tasks: add-verified-decision-kernel

## 1. Kernel

- [x] 1.1 Add `crates/mneme-kernel` with the decision modules, written in the Charon/Aeneas subset, and behavioural tests for every decision table and boundary.
- [x] 1.2 Take commit admission, idempotent replay, publication, purge, cleanup accounting and restore gating in `mneme-store` from the kernel.
- [x] 1.3 Take scope isolation and lifecycle decisions in `mneme-memory`, and cleanup accounting in `mneme-retention`, from the kernel.
- [x] 1.4 Take completeness, absence, budget and excerpt decisions in `mneme-datalog`, `mneme-recall`, `mneme-doc` and `mneme-prolog`, and acceptance status in `mneme-eval`, from the kernel.

## 2. Proofs

- [x] 2.1 Translate the kernel with the pinned Charon and Aeneas and check the translation in under `proofs/kernel`.
- [x] 2.2 Prove the required properties of every public kernel function in Lean, with no escape hatch and only the standard axioms.
- [x] 2.3 Add the theorem inventory and the gate script that binds translation, inventory, build and axiom audit.

## 3. Tooling and verification

- [x] 3.1 Expose the pinned extractor, Lean release and Scryer engine in the development shell and add `just proofs`.
- [x] 3.2 Run the gate and the complete workspace gates; record commands, tool identities and results; document the trusted base and the non-claims.
- [x] 3.3 Bring the `octet-lint-gate` baseline in line with the shipped workspace gate: whole workspace, all targets, the `octet` check, no baseline in the strict check.
