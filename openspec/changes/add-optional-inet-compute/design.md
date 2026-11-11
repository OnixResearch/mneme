# Context

Mneme is a Rust/Nix specification and development scaffold. Its runtime, retrieval workload, and this backend are not implemented. This design defines one optional experiment; it does not establish that graph reduction is faster than compiled Rust or that a structural validator proves numerical execution.

The baseline remains the twelve changes in [plan.json](../../../docs/plan.json). This change belongs to [experiments.json](../../../docs/experiments.json), whose completion scope is optional. Documentation checks validate its artifacts and dependencies, while default loop selection and baseline completion remain unchanged. Selecting an experiment explicitly creates a separate obligation set; an unavailable dependency may block that experiment without blocking baseline completion.

# Goals / Non-Goals

## Goals

- Compare one identical pure numerical function across independently admitted representations.
- Keep source, scope, provenance, retention, and effects in Mneme's existing Rust boundary.
- Make incomplete execution, evidence gaps, cost, and unsuccessful experiments observable.
- Support exact replay when retention permits it, without granting old artifacts current authority.

## Non-Goals

- Replacing Datalog, Prolog, the canonical store, Rats, Lattice, Kiln, or OMP.
- Arbitrary rule execution, facts or guards inside nets, recursive inference, negation, control branches, floating point, higher-order values, or labelled superposition.
- Sorting, joins, feature extraction, live clocks, authorization, model calls, filesystem access, or external actions inside the reducer.
- Multicore, GPU/device execution, a new generic compiler laboratory, or an asserted performance improvement.

# Decisions

## 1. Reuse a small upstream contract and preserve ownership

[Noble #37](https://github.com/OnixResearch/noble-lang/issues/37) owns the proposed sequential reducer and numerical semantics. At the reviewed planning state, arithmetic orientation, fanout, and source operand correspondence still require an explicit executable contract revision. Its proposed staged `OP2 -> OP1` arithmetic is not an implemented or proved dependency. Mneme must consume the selected version and its evidence, not invent competing net rules to bypass that prerequisite.

The first Mneme profile is the intersection used by [compiler-lab #176](https://github.com/brittonr/compiler-lab/issues/176): finite acyclic Input/Const/Add/Sub/Mul, exactly two concrete I64 inputs and one I64 output, wrapping modulo 2^64. Equality, Bool, Unit/pair interfaces, guards, and effects are outside this initial intersection even if an upstream profile later supports them.

Pin the admitted source/rule/schema revision and inspect exports, tests, source terms, and dependency closure before adding a dependency. The product adapter stays Rust and builds with the existing Nix and Rust pins. A separate external comparison process does not become a new product runtime. No source copy or library compatibility is assumed by this proposal.

## 2. Define an observable kernel before choosing its backend

The initial synthetic fixture uses `score(x, y) = 7*x + 3*y`, with two already computed integer features, each in `0..=1_000_000`. Its feature meanings, quantization, coefficients, signed ordering, and allowed input ranges form a versioned host policy. This expression is overflow-free within the domain, with a maximum score of `10_000_000`; out-of-domain inputs are rejected rather than clamped. Inputs `(3,0)` and `(0,7)` both score `21` and exercise stable tie-breaking. Recency uses an explicit host-supplied reference time during feature extraction; no clock is read by the graph.

Backend conformance still tests exact wrapping behavior over full-width I64 values with an independent bit-pattern oracle. A production ranking policy that intends ordinary bounded arithmetic validates a range proof for every intermediate expression or rejects out-of-range inputs before execution. Correct wraparound is not permission to silently change ranking meaning. Values outside the profile are rejected without lossy casts or floating-point conversion.

Use the existing typed-records lossless Preserves and tagged JSON mapping for transport. A signed 64-bit input must retain every bit; a bare JSON Number must not silently round a large value. If a versioned experiment exchange uses decimal strings, require a canonical signed integer encoding with explicit I64 range validation and bind that encoding version. Do not invent a parallel unversioned transport or new backend command-line flags.

The graph is frozen before selecting or scoring backends. Host iteration applies that same two-input function to a bounded ordered candidate batch. Stable sorting and tie-breaking remain in Rust. A small arithmetic kernel may lose badly to direct Rust; it is a useful boundary fixture, not by itself a product adoption case.

## 3. Admit a checked program and one immutable authorized input image

The host resolves one served committed revision, principal/scope, schema/projection versions, feature/ranking policy, and current authorization and eligibility generations. It selects eligible candidates before feature extraction or scoring. All candidates and evidence references belong to that context. It records input coverage independently from numerical execution completion.

The invocation binds program/graph identity, the admitted net and rule revision, ordered inputs and output boundary, candidate-to-slot mapping, exact feature bits, resource limits, and the evidence policy. If a source program was extracted into a numerical graph, its source-to-graph relation is a separately recorded boundary. An origin digest or successful graph checker does not establish graph-to-net correspondence.

Validate the entire net before reduction, including otherwise discarded components. Required checks cover allowed agents, payload bits, ports, reciprocal unique wiring, ordered boundaries, source operand uses, and admitted structural restrictions. A graph containing an unsupported operation cannot become eligible by pruning it away. Reversed `x-y` wiring must fail correspondence checking; a correctly translated source `y-x` must remain valid. Compiler-produced nets undergo the same admission as submitted artifacts.

No recalled document can install or modify a program. Program/policy registration follows the existing validated host configuration or command path. Run metadata declares whether required relations have universal validation, bounded checking, concrete differential evidence, or are unavailable. A policy requiring a missing relation refuses execution or adoption at that level. Sample agreement cannot fill a universal proof obligation.

## 4. Keep stable identity and provenance outside graph topology

Mneme owns entity, source revision, fact, assertion, and evidence IDs. Each output slot maps to its input candidate and exact feature dependencies. Net node numbers, arena positions, rewritten topology, and sharing are backend details; neither compilation nor reduction creates or replaces canonical identity.

Duplicating a value preserves its existing ancestry. `DUP` cannot create another independent observation, promote an assertion, or increase corroboration. Conversely, two genuinely independent supporting sources remain separately identified even if their numeric features happen to be equal or their computation is shared. Scores describe a ranking computation, not truth probability, an accepted claim, or a proof of real-world accuracy.

The net has no handles to the database, command coordinator, resources, user scope, filesystem, network, process launcher, or model provider. Only fixed-width numeric values cross the numerical boundary. Lattice may call the optional operation within a bounded attempt; Kiln's campaign authority and OMP's candidate-producing role remain outside it. Reduction order is not durable workflow order.

Any external experiment runner uses the separately admitted bounded-process boundary and a versioned request/result artifact. It does not expose an arbitrary shell or assume a new executable command contract before the producer publishes one. An optional external Vine/IVM comparison remains distinct from Noble's local sequential semantics and is not required for Mneme's first adapter.

## 5. Bound all phases and publish complete outcomes

Use the upstream sequential bounded implementation first. Bound input and artifact decoding, validation, lowering, batch size, net agents and queue capacity, reduction work, allocation, retained/scratch memory, output bytes, and cleanup. Charge before allocation or work; use checked non-wrapping accounting. A net heap limit alone is not a bound on host vectors, receipts, process memory, or output.

The adapter cannot hold the coordinator lock while reducing. It must yield to a verified cancellation/deadline mechanism or run behind a containment boundary that can stop it. A worker with unconfirmed cleanup is quarantined before reuse. Unsupported isolation is an unavailable backend, not permission to run unbounded work in the critical host path.

The compute batch returns exactly one valid output per selected input pair, in the declared order, or no publishable compute result. It never reports a prefix, stale arena value, default zero, or partially decoded value as success. The host maps detailed outcomes into the shared envelope: success is `complete`; a wall deadline is `timeout`; cancellation is `cancelled`; malformed, unsupported, stuck, or work/memory/output exhaustion is `failed` with a specific reason. This numerical status does not upgrade a non-exhaustive top-k retrieval to complete knowledge.

If the caller explicitly permits fallback, the host can discard the failed attempt and rescore the whole selected eligible batch with the same function in ordinary Rust. It records the original failure and actual backend. A net-required request never silently falls back. Barrier revalidation still applies, and a changed input context requires a new invocation rather than mixing contexts.

## 6. Apply retraction and forget through current host policy

Before release, cache use, or replay, the host checks current authorization and eligibility. An unrelated commit can coexist with a deliberately pinned and still eligible snapshot; a request for current state cannot silently receive an older context. A changed relevant generation requires revalidation of every affected candidate and dependency. Invalidated output is withheld, then the host either rebuilds from a coherent eligible snapshot or returns an explicit invalidation outcome.

Retraction invalidates dependent support according to the existing evidence model. One genuinely independent eligible support can preserve a claim, after recomputation removes withdrawn support. Replaying duplicated nodes cannot replace that support. Source-byte pruning follows its distinct policy: permitted claim envelopes may remain eligible with unavailable bytes disclosed and without invented quotations.

`ERA` only removes unused computation within the net. It does not commit a deletion barrier, retract an assertion, erase stored inputs/results, or delete source copies. Explicit forget uses the existing retention service and its durable suppression ledger. Derived features, result caches, retained nets containing source-derived constants, receipts, failure logs, and experiment bundles are managed payload locations when they can encode protected information. Their cleanup and remaining limitations are reported under that policy.

Do not invert graph rewrites to implement forgetting. Invalidate affected input images and derived results, rebuild from eligible inputs, and block publication if current suppression state is unavailable. Historical replay is not an exemption. Synthetic public benchmark inputs avoid retaining real conversations in repository artifacts.

## 7. Retain replayable evidence without overclaiming it

A run receipt binds the application/profile and program versions, snapshot and scope, eligibility generations, feature/input mapping, graph/net/rule identities, compiler/checker/runtime identities, numeric semantics, limits, requested and actual backend, complete outcome, and observed cost. Retain exact artifacts and inputs only when the governing retention policy permits them. An identity binding is not a semantic theorem or authorization grant.

Caches include all interpretation and context identities. Changed program, profile, rule revision, feature policy, input bits, scope, or required checker invalidates incompatible cached evidence. A fresh run reconstructs the consumed mutable net or uses a separately verified reset; an already normalized net cannot count as another invocation.

After interruption, discard or quarantine unfinished reducer state and restart from admitted artifacts and newly checked current eligibility. A durable request ID may identify the attempt, but it cannot make an incomplete calculation successful. If forgetting removes replay inputs, the receipt reports unavailable replay inputs and never reconstructs forbidden payloads from diagnostics.

## 8. Measure against the same computation and decide explicitly

Use [compiler-lab #176](https://github.com/brittonr/compiler-lab/issues/176)'s retained common-workload protocol and [#172](https://github.com/brittonr/compiler-lab/issues/172)'s cost conventions where available. Do not build another generic benchmark framework. Mneme supplies its feature mapping, authorized snapshot fixtures, host boundary, and actual workload when one exists.

Compare an optimized direct Rust implementation using explicit wrapping arithmetic, an independent mathematical oracle, compatible graph evaluators/direct LLVM, and the sequential net path on the same frozen graph and inputs. Compare any optimization candidate separately from representation choice. [Compiler-lab #177](https://github.com/brittonr/compiler-lab/issues/177)'s actual-net-to-LLVM arm is later and optional; direct graph-to-LLVM is not evidence for that transformation.

Retain first-use and repeated-use measurements with declared artifact/instance lifetimes. Include checking, lowering, construction/reset, reduction, readback, cleanup, host feature/sort costs where measuring the product path, and whole-process wall time. Record raw samples, pinned Nix/toolchain/backend/host identities, input sizes, failures, allocation and peak-memory observations, or mark unavailable metrics. A logical work/depth estimate is distinct from measured speedup.

Predeclare correctness gates, relevant workload sizes, latency/memory limits, and the continue/stop rule before scoring. Include tiny sequential, long-chain, balanced, shared/fanout, discarded-value, and asymmetric arithmetic fixtures. A fixed input reduced to a constant, fewer executions, a reused normalized net, omitted failed cases, or an unrelated slow baseline cannot qualify as a win. Identical machine code, no improvement, or a regression is a valid report. Wider or parallel profiles require separate justification.

# Risks / Trade-offs

- The upstream executable contract is unfinished. A documented blocker is acceptable; fake artifacts, hand-edited approvals, and substituted semantics are not.
- Graph construction, allocation, and poor locality may dominate a small arithmetic kernel. Batch size does not itself prove a net representation is competitive.
- Derived numerical features can still encode sensitive content. Minimal safe receipts and managed-copy retention apply even when the reducer never receives text.
- Retained proof or benchmark evidence is meaningful only for its actual endpoints and policy. Structural checking, confluence, sample agreement, and hardware receipts establish different claims.
- Native or GPU/device comparisons have separate arithmetic, effect, ownership, and physical-execution contracts. They are outside this profile.

# Migration Plan

Register the optional change without altering baseline completion. Start with synthetic fixtures, disabled capability discovery, and a Rust reference. Add the upstream adapter only after its selected contract is executable and admitted. Run the snapshot, retention, failure, and independent-correctness scenarios before a product experiment. Publish a continue/stop decision without fabricating unavailable runtime evidence.

Rollback disables the adapter and removes disposable inputs/caches through retention policy. Canonical records and ordinary Rust/Datalog operation remain usable. No canonical data format depends on net layout. Program, profile, or rule upgrades require fresh admission and invalidate incompatible evidence; any future exposure in Rats uses the unchanged typed-intent and core-authority contract.
