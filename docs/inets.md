# Optional interaction-net computation

Status: an optional, proposal-only experiment. Mneme has no qualified interaction-net runtime, producer adapter, or measured performance result. [Mneme #5](https://github.com/OnixResearch/mneme/issues/5) tracks the consumer contract; its implementation remains blocked on Noble's executable producer and independent refinement evidence.

The experiment asks whether bounded pure integer work over authorized candidates can be usefully represented as a net. Mneme retains ownership of records, identity, evidence, retrieval, authorization, retention, and effects. No plan or documentation change qualifies a backend or establishes speedup.

## Completion scope and engine ownership

[plan.json](plan.json) is the required implementation inventory. [experiments.json](experiments.json) separately registers `add-optional-inet-compute` with `completionScope: optional`. The default completion controller validates this package but excludes only a registered optional path whose inventory and artifacts pass validation. A blocked or unfinished experiment cannot add a required obligation or remove a required owner. Required work cannot depend on optional work, and unknown or ambiguous paths fail closed.

The application/consumer repository owns `mneme-desktop`, `mneme-cli`, `mneme-eval`, product specifications, and consumer acceptance fixtures. The headless backend libraries and kernel proofs are owned by the separate private [OnixResearch/mneme-core engine](https://github.com/OnixResearch/mneme-core); Mneme consumes one immutable engine revision selected by its Cargo and Nix pins. The engine is not wholly pure: storage and service adapters have effects, while `mneme-kernel` is the dependency-free decision core. This planning change neither edits the engine nor adds a duplicate backend implementation to the application repository. Any future runtime/API work must follow the engine ownership boundary and update its pin deliberately.

The experiment uses existing `mneme-core` typed transport for exact I64 values, including versioned Preserves/tagged-JSON encodings; it does not add an unversioned JSON-number exchange. Candidate selection, feature extraction, identity, provenance, ranking, stable ties, and output release remain host responsibilities.

## Selected upstream contract and blockers

Noble owns the numerical language and executable producer. Its selected contract is **revision 3**, [`ngraph-net-i64/3`](https://github.com/OnixResearch/noble-lang/blob/8698dca070e2d89e0bc23ea4050fc79b9fa230b6/docs/i64-net-contract-v3.md), in the reviewed Noble source at commit `8698dca070e2d89e0bc23ea4050fc79b9fa230b6`. The input graph is checked under Noble's `ngraph-i64/0` profile and a narrower net whitelist. The Lafont system declares `num`, `op2`, `op1`, `dup`, and `era`; its binary operations include wrapping `add`, `sub`, `mul`, and `eq`, with operand 1 minus operand 2 for subtraction. Noble's graph profile also permits equality and ordered/multiple output shapes. Mneme deliberately adopts only the narrower two-I64-input/one-I64-output Input/Const/Add/Sub/Mul subset; equality/Bool, other operations, and broader output shapes are refused. Mneme consumes this versioned contract and does not define alternate rewrite rules or treat a formal model, a well-formed net, or issue status as executable evidence.

The producer is not qualified. [Noble #37](https://github.com/OnixResearch/noble-lang/issues/37) was reopened; its correctness and measurement acceptance criteria remain unmet. Revision 3 specifies the lowering, boundedness, exact I64, readback, and identity contracts, but the executable producer and qualifying run/refinement evidence are absent. [Noble #124](https://github.com/OnixResearch/noble-lang/issues/124) owns refinement of the selected producer to the shared rewriting results or an explicit simulation. Until those producer/refinement gates pass, there is no Mneme net invocation, runtime fixture result, proof of correspondence, or benchmark to report.

For the consumer's current formal-reference binding, use the inets revision vendored by the selected Noble source, [`98bbb01070664e4462a35efa5d62de6f27143572`](https://github.com/OnixResearch/inets/tree/98bbb01070664e4462a35efa5d62de6f27143572). Do not silently substitute the older revision cited by earlier Mneme issue text (`01bd554a`) or moving upstream HEAD (`e11edc0`); these are distinct source revisions. A future pin change must bind the actual inets revision, rules/representation, theorem identities and hypotheses, and a bridge to the selected executable producer. Abstract confluence or normalization results do not prove extraction, source-to-net correspondence, Rust execution, ordered readback, resource bounds, or application behavior.

[Compiler Lab #176](https://github.com/brittonr/compiler-lab/issues/176) owns the shared retained graph comparison and Mneme consumer fixture; [#172](https://github.com/brittonr/compiler-lab/issues/172) owns cost/scaling conventions. Reuse those lanes rather than creating a second benchmark system. [#177](https://github.com/brittonr/compiler-lab/issues/177) is later optional specialization of the actual retained net into LLVM. The separate Vine/IVM lane remains with [#168](https://github.com/brittonr/compiler-lab/issues/168) and [#169](https://github.com/brittonr/compiler-lab/issues/169); its broader profile is not this I64 contract or an implicit fallback.

## First pure-I64 profile

The proposed profile admits a finite acyclic program with exactly two signed I64 inputs and one I64 output, constants, and wrapping `Add`, `Sub`, and `Mul` modulo $2^{64}$. It excludes effects, branches, recursion, floating point, higher-order values, arbitrary host calls, and unsupported net agents. The whole artifact must be checked before execution, including discarded components. Every input and output bit must survive the existing versioned typed transport exactly.

The synthetic ranking fixture is:

```text
score(x, y) = 7*x + 3*y
0 <= x, y <= 1_000_000
maximum score = 10_000_000
score(3, 0) = score(0, 7) = 21
```

The host rejects out-of-domain values rather than clamping them. Stable IDs, ordering, and ties remain host-owned. Full-width wrapping tests are separate from this bounded ranking policy. Synthetic fixtures are contract probes, not a real Mneme workload or performance result.

## Authorization, retention, and evidence

Each future invocation must bind the frozen program/profile, exact input bits and candidate mapping, authorized snapshot and scope, current eligibility generations, rules and producer revision, toolchain, limits, requested/actual backend, and complete outcome. A partial, stale, unsupported, timed-out, cancelled, exhausted, stuck, or unknown attempt is not a usable compute result. A fallback is usable only when explicitly permitted, and it must expose the net failure and actual Rust backend.

Recheck current authorization, retraction, and forget suppression before release, cache access, or replay. `DUP` preserves source ancestry and does not create independent evidence; `ERA` removes computation, not retained memory. The first runtime slice must persist no experimental inputs, outputs, result caches, or net artifacts. Persistent computation artifacts require a complete retention inventory, including crash remnants; implement that only after [Mneme #11](https://github.com/OnixResearch/mneme/issues/11) supplies the needed retention-role correction. Do not retain protected payloads in benchmark fixtures or receipts.

Compare the same frozen inputs and semantics against an independent mathematical expectation and optimized direct Rust, including construction/reset, readback, cleanup, failures, and host work. Freeze correctness, resource, and continue/stop criteria before measurement. Retain losses and unavailable metrics; logical parallelism is not measured speedup. No default enablement follows without a separately reviewed decision.

The [OpenSpec proposal](../openspec/changes/add-optional-inet-compute/proposal.md), [design](../openspec/changes/add-optional-inet-compute/design.md), [requirements](../openspec/changes/add-optional-inet-compute/specs/inet-compute/spec.md), and [unchecked tasks](../openspec/changes/add-optional-inet-compute/tasks.md) define this optional consumer contract. Registration does not close #5 or satisfy any runtime task.
