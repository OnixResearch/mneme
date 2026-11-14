# Why

Some repeated, pure computations over eligible memory candidates may be useful experiments for an interaction-net representation. Mneme needs a narrow way to compare such a backend with ordinary Rust without transferring source authority, evidence identity, retention policy, or effects into a graph reducer. No Mneme workload has demonstrated that interaction nets improve performance.

The first experiment is a finite integer scoring or feature-transform kernel over two precomputed inputs per candidate. Candidate selection, feature extraction, sorting, evidence interpretation, and writes remain ordinary host operations. The experiment consumes Noble's selected I64-net contract and Compiler Lab's existing comparison work; it does not add another logic engine or campaign controller.

# What Changes

- Define an explicitly selected, optional `inet-compute` capability with versioned admission and result contracts.
- Limit the first profile to a finite acyclic program with two I64 inputs, one I64 output, constants, and wrapping add/subtract/multiply.
- Bind each invocation to a checked program, authorized immutable snapshot, ordered candidate/input mapping, current eligibility generations, and explicit limits.
- Require complete results, independent semantic evidence appropriate to the declared policy, and truthful failure, fallback, replay, and retention behavior.
- Preserve host-owned fact IDs, provenance, independent support, effects, and source truth. Net duplication does not create independent evidence; net erasure does not perform forgetting.
- Compare identical work against direct Rust and compatible checked backends, retaining costs and losses before a continue/stop decision.

# Capabilities

## New Capabilities

- `inet-compute`: optional bounded pure-I64 execution over eligible snapshot inputs, with host-owned authority and reproducible correctness and cost evidence.

## Modified Capabilities

None. Required baseline contracts remain unchanged. This proposal does not add interaction nets to baseline completion or make required work depend on this experiment.

# Impact

Mneme's application repository owns the desktop, CLI, evaluation fixtures, consumer specifications, and acceptance integration. Headless engine libraries and kernel proofs belong to the separately pinned private [OnixResearch/mneme-core engine](https://github.com/OnixResearch/mneme-core); any future implementation must follow that boundary rather than duplicate backend code in the application repository. The engine has effectful storage/service adapters; only `mneme-kernel` is the dependency-free decision core. This planning package does not edit the engine, change its pin, add runtime code, or add an executable net.

The proposed computation uses the existing versioned `mneme-core` Preserves/tagged-JSON transport for exact I64 values. It introduces no unversioned JSON-number exchange. The Rats/Ratcore and native Iced UI boundary is unchanged.

Register this change in [the optional experiment inventory](../../../docs/experiments.json) with `completionScope: optional`. Keep [the required plan](../../../docs/plan.json), its owners, and all verification gates unchanged. Documentation and completion checks validate both scopes; required completion excludes only a registered optional path whose inventory and artifacts validate. Required work cannot depend on optional work, and optional source/profile edits continue to invalidate repository-wide completion evidence.

This proposal supplies intended behavior and unchecked implementation tasks only. There is no qualified net producer, Mneme runtime, proof of end-to-end correspondence, benchmark result, production adoption decision, GPU integration, or speedup claim.

Implementation and review tracking: [Mneme #5](https://github.com/OnixResearch/mneme/issues/5).

# Dependencies

## Mneme prerequisites

The optional inventory records these exact direct prerequisites:

- [add-hybrid-recall](../archive/2026-11-10-add-hybrid-recall/proposal.md): authorized candidate selection, feature/ranking policy versions, stable ties, and completeness metadata.
- [add-retention-and-retraction](../archive/2026-11-10-add-retention-and-retraction/proposal.md): current eligibility, independent support withdrawal, managed-copy cleanup, and replay suppression.
- [add-agent-memory-api](../archive/2026-11-10-add-agent-memory-api/proposal.md): one Rust invocation boundary, capability/error metadata, typed transport, and current access checks.
- [add-memory-evaluation](../archive/2026-11-11-add-memory-evaluation/proposal.md): synthetic fixtures, independently checked observations, and truthful evaluation reporting.

`add-preserves-record-model`, `add-canonical-workspace`, `add-evidence-memory`, and `add-datalog-views` are transitive prerequisites through those changes. No required change depends on `add-optional-inet-compute`. A standalone synthetic harness is not a substitute for snapshot, retention, API, or product integration and is not part of this planning slice.

## External work and evidence gates

- [Noble #37](https://github.com/OnixResearch/noble-lang/issues/37) owns the selected [`ngraph-net-i64/3` contract](https://github.com/OnixResearch/noble-lang/blob/8698dca070e2d89e0bc23ea4050fc79b9fa230b6/docs/i64-net-contract-v3.md), reviewed at Noble source commit `8698dca070e2d89e0bc23ea4050fc79b9fa230b6`, and its sequential bounded producer, source correspondence, arithmetic semantics, and readback. The graph input profile is `ngraph-i64/0`; the Lafont agent family is `num`, `op2`, `op1`, `dup`, and `era`. Although revision 3 also permits equality and broader ordered output shapes, Mneme's first profile remains the narrower two-input/one-output wrapping Add/Sub/Mul subset. The contract is not an executable qualified backend. Producer execution, correspondence evidence, and the required correctness/measurement results remain blockers.
- [Noble #124](https://github.com/OnixResearch/noble-lang/issues/124) owns refinement of that producer to the shared interaction-net results or an explicit simulation. Mneme must not invent a parallel rule system if this evidence is absent.
- For the current consumer evidence binding, use the `inets` revision vendored by the selected Noble source, [`98bbb01070664e4462a35efa5d62de6f27143572`](https://github.com/OnixResearch/inets/tree/98bbb01070664e4462a35efa5d62de6f27143572). The earlier Mneme issue citation `01bd554a` and moving `inets` HEAD `e11edc0` are different revisions, not substitutes. A later change must bind its exact source, theorem identities and hypotheses, representation/rules, and executable bridge.
- [Compiler Lab #176](https://github.com/brittonr/compiler-lab/issues/176) owns the retained common graph comparison and Mneme consumer fixture; [#172](https://github.com/brittonr/compiler-lab/issues/172) owns cost/scaling conventions. Reuse their interfaces rather than create another benchmark system. [#177](https://github.com/brittonr/compiler-lab/issues/177) is a later optional specialization of the actual retained net into LLVM.
- [Lattice #14](https://github.com/OnixResearch/lattice/issues/14) owns an optional pure-worker profile over its existing bounded operation-pack route. Local execution does not require a second campaign scheduler.
- Compiler Lab [#168](https://github.com/brittonr/compiler-lab/issues/168) and [#169](https://github.com/brittonr/compiler-lab/issues/169) own the separate Vine/IVM comparison and parallel failure qualification. That broader profile is neither this narrow I64 contract nor an implicit product runtime/fallback.

The producer is currently unqualified and Noble #37's acceptance remains unmet. A document, formal model, structurally valid net, passing specification check, or issue status cannot qualify the executable. This change remains blocked until those external producer/refinement gates are met. See the [optional experiment overview](../../../docs/inets.md), [reuse assessment](../../../docs/reuse.md), [architecture](../../../docs/architecture.md), and [Rats contract](../../../docs/rats-integration.md) for repository boundaries.
