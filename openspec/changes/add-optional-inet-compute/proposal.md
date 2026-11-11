# Why

Some repeated, pure computations over eligible memory candidates may be useful experiments for an interaction-net representation. Mneme needs a narrow way to compare such a backend with ordinary Rust without transferring source authority, evidence identity, retention policy, or effects into a graph reducer. No Mneme workload has yet demonstrated that interaction nets improve performance.

The first experiment is a finite integer scoring or feature-transform kernel over two precomputed inputs per candidate. Candidate selection, feature extraction, sorting, evidence interpretation, and writes remain ordinary host operations. This creates a concrete consumer for existing numerical-net work without introducing another logic engine or campaign controller.

# What Changes

- Define an explicitly selected, optional `inet-compute` capability with versioned admission and result contracts.
- Admit a finite acyclic program containing two I64 inputs, one I64 output, constants, and exact wrapping add/subtract/multiply. Keep the initial contract within the shared upstream comparison profile.
- Bind each invocation to a checked program, authorized immutable snapshot, ordered candidate/input mapping, current eligibility generations, and explicit limits.
- Require complete results, independent semantic evidence appropriate to the declared policy, and truthful failure, fallback, replay, and retention behavior.
- Preserve host-owned fact IDs, provenance, independent support, effects, and source truth. Net duplication does not create independent evidence; net erasure does not perform forgetting.
- Evaluate the same frozen computation against direct Rust and compatible checked backends, retaining all costs and losses before a continue/stop decision.

# Capabilities

## New Capabilities

- `inet-compute`: Optional bounded pure-I64 execution over eligible snapshot inputs, with host-owned authority and reproducible correctness and cost evidence.

## Modified Capabilities

None. The twelve existing baseline capability contracts remain unchanged. This proposal does not add interaction nets to their completion criteria or make a baseline feature depend on this experiment.

# Impact

The product remains Rust, built with the pinned Nix toolchain. A small optional core adapter and a synthetic experiment harness can be added after their prerequisites exist. The existing API exposes explicit availability and execution metadata when the experiment is selected. The Rats/Ratcore and native Iced UI boundary remains unchanged; any later display consumes the same application-owned result metadata.

Register this change in [the optional experiment inventory](../../../docs/experiments.json), with `completionScope: optional`. Keep [the baseline plan](../../../docs/plan.json) and its twelve obligations unchanged. Documentation validation covers both inventories; the default implementation loop and completion receipt select only the baseline inventory. An explicitly selected experiment gets its own progress and evidence and cannot claim the whole product is complete.

This change contains intended behavior and unchecked implementation tasks. It supplies no executable net backend, benchmark result, proof, production adoption decision, GPU integration, or speedup claim.

Implementation and review tracking: [Mneme #5](https://github.com/OnixResearch/mneme/issues/5).

# Dependencies

## Mneme prerequisites

The optional inventory records these exact direct dependencies:

- [add-hybrid-recall](../add-hybrid-recall/proposal.md): authorized candidate selection, feature/ranking policy versions, stable ties, and completeness metadata.
- [add-retention-and-retraction](../add-retention-and-retraction/proposal.md): current eligibility, independent support withdrawal, managed-copy cleanup, and replay suppression.
- [add-agent-memory-api](../add-agent-memory-api/proposal.md): one Rust invocation boundary, capability/error metadata, typed transport, and current access checks.
- [add-memory-evaluation](../add-memory-evaluation/proposal.md): synthetic fixtures, independently checked observations, and truthful evaluation reporting.

`add-preserves-record-model`, `add-canonical-workspace`, `add-evidence-memory`, and `add-datalog-views` are prerequisites through those changes. No baseline dependency points back to `add-optional-inet-compute`. A standalone synthetic harness may be developed before the full product, but it does not satisfy snapshot, retention, API, or product-integration tasks.

## External work and evidence gates

- [Noble #37](https://github.com/OnixResearch/noble-lang/issues/37) owns the versioned numerical-net contract, sequential safe Rust reducer, bounds, and graph/net/readback obligations. Its unresolved contract and executable fixtures are an execution blocker for that backend, not evidence of an implemented adapter. Mneme must inspect and pin the eventual compatible revision and applicable source terms.
- [compiler-lab #176](https://github.com/brittonr/compiler-lab/issues/176) owns the retained common numerical-graph comparison. Reuse its two-I64-input/one-I64-output profile and evidence format where implemented; retain Mneme-specific snapshot and eligibility checks here.
- [compiler-lab #172](https://github.com/brittonr/compiler-lab/issues/172) supplies the cost and measurement conventions. Its external Vine/IVM runtime lane is not an implicit product dependency.
- [compiler-lab #177](https://github.com/brittonr/compiler-lab/issues/177) is an optional later comparison of the actual retained net specialized to LLVM. It does not block the initial sequential pilot, and recompiling the source graph does not satisfy its net-to-LLVM claim.

External issue status is not an executable gate. Each run binds actual source revisions, admitted artifacts, supported semantic relations, checker/runtime identities, and observed outcomes. Missing prerequisites remain explicit blockers. The [reuse assessment](../../../docs/reuse.md), [architecture](../../../docs/architecture.md), and [Rats contract](../../../docs/rats-integration.md) continue to govern integration.
