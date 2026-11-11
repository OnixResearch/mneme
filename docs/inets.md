# Optional interaction-net computation

Status: proposed experiment, with no qualified runtime or measured performance
result. [Mneme #5](https://github.com/OnixResearch/mneme/issues/5) tracks the
[OpenSpec change](../openspec/changes/add-optional-inet-compute/proposal.md),
capability `inet-compute`.

The experiment asks whether a small pure numerical computation is useful as an
optional backend over an authorized memory snapshot. Mneme still owns documents,
records, evidence, Datalog views, retrieval policy, retention and effects. Product
code and adapters remain Rust, builds use the pinned Nix environment, and the
desktop foundation remains [Rats](rats-integration.md).

## Completion scope

[plan.json](plan.json) remains the twelve-capability baseline and the default OMP
loop's work inventory. [experiments.json](experiments.json) registers this change
with explicit `completionScope: optional`. An unfinished registered experiment
does not prevent baseline completion, and baseline completion does not claim the
experiment is implemented or qualified. Optional activation of a baseline
capability, such as Prolog, does not move that capability into the experimental
inventory.

Both inventories receive strict artifact, dependency and lifecycle validation.
Only validated optional paths can be excluded from the baseline completion
audit. Unknown changes, invalid manifests, duplicate ownership and dependencies
from required work into optional work remain errors. Experimental source and
configuration changes still invalidate old completion evidence. The twelve
required capability owners and eight verification commands remain unchanged.

Selecting this experiment for implementation requires an explicit work selection
and its own requirements, evidence and decision; the default baseline loop does
not select it automatically. Its direct prerequisites are recall, retention,
the agent API and evaluation. Typed records, workspace and evidence are
transitive prerequisites. No baseline capability depends on it.

## First shared profile

Admit a finite acyclic program containing only `Input`, `Const`, `Add`, `Sub` and
`Mul`: exactly two signed I64 values in and one signed I64 value out. Arithmetic
wraps modulo 2^64. Preserve all bits using the versioned typed transport; any JSON
decimal-string exchange must be canonical, range-checked and versioned. Bare
JSON numbers must not silently round an I64 value.

The first synthetic ranking fixture is:

```text
score(x, y) = 7*x + 3*y
0 <= x, y <= 1_000_000
maximum score = 10_000_000
score(3, 0) = score(0, 7) = 21
```

The host rejects out-of-domain ranking inputs; it does not clamp them or silently
change the backend's wrapping semantics. Separate full-width controls test
overflow and values beyond binary64's exact integer range. Rust owns feature
extraction, candidate mapping, sorting and tie-breaking. This fixture validates
the boundary; it does not establish a useful performance advantage.

## Ownership and existing work

| Owner | Work to reuse | Mneme boundary |
| --- | --- | --- |
| [Noble #37](https://github.com/OnixResearch/noble-lang/issues/37) | Versioned net/rule contract, correspondence, sequential bounded reducer and readback | Consume an executable qualified profile; do not invent another rule system |
| [Compiler Lab #176](https://github.com/brittonr/compiler-lab/issues/176) and [#172](https://github.com/brittonr/compiler-lab/issues/172) | Common retained workload, independent comparisons and cost measurement | Supply application feature mapping, scope/retention fixtures and a predeclared adoption decision |
| [Compiler Lab #177](https://github.com/brittonr/compiler-lab/issues/177) | Later optional specialization of actual retained nets into LLVM | A direct graph-to-LLVM result is not evidence for this transformation |
| [Lattice #14](https://github.com/OnixResearch/lattice/issues/14) | Optional pure-worker profile on the existing `bounded_process` operation-pack route | Execute an admitted request and return bound observations; Mneme rechecks current eligibility before use |
| Kiln | Existing campaign claims, fencing, acceptance and publication | A pure compute invocation creates no new campaign owner |

The reviewed Noble [structural model](https://github.com/OnixResearch/noble-lang/blob/cad21b8f8092e9fcbcea0c4a0509c4572848092b/proofs/foundation/NobleFoundation/InteractionNet.lean)
and [arithmetic-orientation findings](https://github.com/OnixResearch/noble-lang/blob/cad21b8f8092e9fcbcea0c4a0509c4572848092b/proofs/foundation/NobleFoundation/InteractionNetOrientation.lean)
are not an executable qualified backend. Producer serialization, rules and
readback remain prerequisites. No worker CLI or flags are assumed.

External [Vine/IVM at cf0c3258](https://github.com/VineLang/vine/tree/cf0c325834d5bf4c8d43aa36f7fb76faf2496988)
is a separately admitted comparison, not a fallback or required product runtime.
[Compiler Lab #168](https://github.com/brittonr/compiler-lab/issues/168) and
[#169](https://github.com/brittonr/compiler-lab/issues/169) own that lane and its
parallel failure qualification. Its broader U64 profile does not silently
replace this two-input I64 contract. A broad host extrinsic library is not a
pure allowlist.

## Evidence and release rules

Every invocation binds the exact program/graph/net, rule, input and output
mapping, runtime/profile, snapshot, scope, relevant policy generations, limits
and attempt. Structural validity, process exit zero and numerical correctness
are separate claims. Complete outputs must pass all applicable checks before
Mneme publishes or caches them.

Duplicating a value preserves its source identity; `DUP` cannot create
independent corroboration. `ERA` removes unused computation and does not perform
forgetting. Current access, retraction and erasure barriers apply before result
release, cache use and replay. Derived constants, inputs, caches, logs and
retained experiment artifacts participate in the same retention policy when
they encode protected information.

Bound decoding, validation, lowering, reduction, allocation, readback, output
and cleanup. Partial, invalid, exhausted, cancelled and unknown outcomes cannot
be usable compute results. If Rust fallback is explicitly allowed, rescore the
whole eligible batch and identify both the original failure and actual backend.
Reconstruct consumed mutable nets for a fresh invocation; raw runtime pointers
or unfinished heaps are not portable checkpoints.

Compare the same frozen graph and inputs with an independent oracle and
optimized Rust before adding compatible graph/LLVM/net arms. Retain first-use
and repeated-use costs, including construction/reset, failures, readback and
cleanup. Record unavailable metrics and losses. Decide whether to continue or
stop against criteria declared before measurement. There is no speedup claim in
this proposal.

The [design](../openspec/changes/add-optional-inet-compute/design.md),
[requirements](../openspec/changes/add-optional-inet-compute/specs/inet-compute/spec.md)
and [tasks](../openspec/changes/add-optional-inet-compute/tasks.md) define the
acceptance contract. All runtime implementation tasks remain open.

## Deferred procedural memory

[Mneme #6](https://github.com/OnixResearch/mneme/issues/6) tracks a later decision
about immutable procedure versions and explicit bounded invocation. It depends
on #5's qualification decision and does not yet add another OpenSpec change.
Recall and resume remain data operations: retrieving a procedure cannot install
or execute it. Existing baseline requirements for separate procedure validation
and distinguishing plans from observed outcomes remain in force.
