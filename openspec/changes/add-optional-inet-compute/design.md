# Context

Mneme's application repository owns its consumer interfaces, specifications, fixtures, and evaluation integration. The headless backend libraries and kernel proofs are in the independently pinned private `OnixResearch/mneme-core` engine; its storage and service adapters are effectful, and only `mneme-kernel` is dependency-free. This proposal defines one optional experiment and does not establish that graph reduction is faster than direct Rust or that a structural validator proves numerical execution.

The required work inventory remains [plan.json](../../../docs/plan.json). This change is registered separately in [experiments.json](../../../docs/experiments.json) with `completionScope: optional`. Documentation and completion validation cover both inventories, but only a cleanly validated optional registration may be excluded from required completion. The default controller does not select or complete optional work, and optional source changes still invalidate source-bound evidence.

# Goals / Non-Goals

## Goals

- Compare one identical pure numerical function across independently admitted representations.
- Keep source, scope, provenance, retention, and effects in Mneme's host/engine boundary.
- Make incomplete execution, evidence gaps, cost, and unsuccessful experiments observable.
- Support exact replay only when current authorization and the governing retention policy permit it.

## Non-Goals

- Replacing Datalog, Prolog, the canonical store, Rats, Lattice, Kiln, OMP, or the current engine ownership model.
- Arbitrary rule execution, facts or guards inside nets, recursive inference, negation, control branches, floating point, higher-order values, or labelled superposition.
- Sorting, joins, feature extraction, live clocks, authorization, model calls, filesystem access, or external actions inside a reducer.
- Multicore, GPU/device execution, a new generic compiler laboratory, or an asserted performance improvement.
- Adding a local backend copy or runtime to this application repository as a workaround for Noble's missing executable producer.

# Decisions

## 1. Reuse the selected upstream contract and preserve ownership

[Noble #37](https://github.com/OnixResearch/noble-lang/issues/37) owns the versioned numerical-net contract and executable producer. The selected contract is **revision 3**, [`ngraph-net-i64/3`](https://github.com/OnixResearch/noble-lang/blob/8698dca070e2d89e0bc23ea4050fc79b9fa230b6/docs/i64-net-contract-v3.md), in Noble source commit `8698dca070e2d89e0bc23ea4050fc79b9fa230b6`. Its graph input is checked under `ngraph-i64/0` and a narrower net whitelist. It declares the `num`, `op2`, `op1`, `dup`, and `era` agents; `op2`/`op1` cover wrapping add/subtract/multiply and equality, with operand 1 minus operand 2 for subtraction. Noble's graph profile also permits equality and ordered/multiple outputs. Mneme adopts only the narrower two-I64-input/one-I64-output Input/Const/Add/Sub/Mul subset and refuses equality/Bool and broader output shapes. Revision 3 specifies lowering, boundedness, arithmetic, and readback, but is not an executable qualified backend; the actual producer and source correspondence/measurement evidence remain blockers. Mneme must not resurrect the superseded revision-2 OP2→OP1 dataflow model or invent a competing rewrite system.

The consumer's current formal-reference binding is the `inets` revision vendored by the selected Noble source, [`98bbb01070664e4462a35efa5d62de6f27143572`](https://github.com/OnixResearch/inets/tree/98bbb01070664e4462a35efa5d62de6f27143572). The old issue citation `01bd554a` and moving `inets` HEAD `e11edc0` identify different source revisions. They are not interchangeable evidence. Any future change of pin must bind the exact source, rule/representation, theorem identities and hypotheses, and the bridge to the producer/executable. [Noble #124](https://github.com/OnixResearch/noble-lang/issues/124) owns refinement to the shared rewriting results or an explicit simulation.

The application retains `mneme-desktop`, `mneme-cli`, `mneme-eval`, specifications, and consumer fixtures. The private engine owns backend libraries and kernel proofs. A future adapter must follow that ownership boundary and the immutable Cargo/Nix engine pin; this proposal neither edits that engine nor copies engine code into Mneme. The application product and the headless engine are both Rust, but headless does not mean effect-free.

The first consumer profile is finite acyclic Input/Const/wrapping Add/Sub/Mul, exactly two concrete I64 inputs and one I64 output. It deliberately does not inherit broader agent sets, interfaces, or execution features from other systems. A separately admitted Vine/IVM comparison stays owned by Compiler Lab #168/#169 and is not an implicit fallback.

## 2. Define an observable kernel before choosing its backend

The initial synthetic fixture uses `score(x, y) = 7*x + 3*y`, with two precomputed integer features each in `0..=1_000_000`. Its feature meanings, quantization, coefficients, signed ordering, and input ranges form a versioned host policy. The expression is overflow-free within the domain and has maximum score `10_000_000`; out-of-domain inputs are rejected, never clamped. Inputs `(3,0)` and `(0,7)` both score `21` and exercise stable host tie-breaking. Recency uses an explicit host-supplied reference time during feature extraction; no clock is read by the graph.

Backend conformance separately tests exact wrapping-I64 behavior over full-width values against an independent mathematical expectation. A ranking policy that requires ordinary bounded arithmetic validates or proves every intermediate range before execution. Correct wraparound is not permission to silently change ranking meaning. Values outside the selected profile are rejected without lossy casts or floating-point conversion.

Use the existing versioned `mneme-core` Preserves/tagged-JSON transport for exact integers. A signed I64 input retains every bit; a generic JSON number must not silently round a large value. Any decimal-string exchange must be canonical, versioned, and range-checked; it cannot create a parallel unversioned transport. The graph is frozen before choosing a backend. Host iteration applies that same two-input function to a bounded candidate batch; stable sorting and tie-breaking remain in the host. This boundary fixture alone is not a product adoption case.

## 3. Admit a checked program and immutable authorized input image

The host resolves one served committed revision, principal/scope, schema/projection versions, feature/ranking policy, and current authorization and eligibility generations. It selects eligible candidates before feature extraction or scoring. Candidates and evidence references belong to one context, and input coverage is recorded independently of numerical completion.

Each invocation binds program/graph identity, selected net/rule revision, ordered inputs and output boundary, candidate-to-slot mapping, exact feature bits, resource limits, and evidence policy. If a source program is extracted into a numerical graph, source-to-graph correspondence is separately evidenced; an origin digest or graph checker does not establish graph-to-net correspondence.

Validate the entire net before reduction, including discarded components. Required checks include allowed agents, payload bits, ports, reciprocal unique wiring, ordered boundaries, source operand use, and structural restrictions. Unsupported work cannot become eligible by pruning it away. Reversed `x-y` wiring must fail correspondence checking, while a correctly translated source `y-x` remains valid. Compiler-produced nets undergo the same admission as submitted artifacts.

No recalled document can install or modify a program. Program/policy registration follows the validated host configuration or command path. Run metadata declares which relations have universal validation, bounded checking, concrete differential evidence, or are unavailable. A policy requiring missing evidence refuses execution or adoption; sample agreement cannot fill a universal proof obligation.

## 4. Keep identity and provenance outside graph topology

Mneme owns entity, source-revision, fact, assertion, and evidence IDs. Each output slot maps to its input candidate and exact feature dependencies. Net node numbers, arena positions, rewritten topology, and sharing are backend details; neither compilation nor reduction creates or replaces canonical identity.

Duplicating a value preserves its existing ancestry. `DUP` cannot create independent observations, promote an assertion, or increase corroboration. Genuinely independent sources remain separately identified even if their numeric features are equal or computation is shared. A score is a ranking result, not truth probability, claim acceptance, or a proof of real-world accuracy.

The net receives only admitted numerical data and returns numerical outcomes. It has no handles to the database, command coordinator, user scope, filesystem, network, process launcher, or model provider. Lattice may call the optional operation within its bounded attempt; Kiln campaign authority and OMP candidate production remain outside it. Reduction order is not durable workflow order. Any external runner uses its separately admitted bounded-process boundary and a versioned request/result artifact, not an arbitrary shell or an assumed new CLI.

## 5. Bound phases and publish complete outcomes

A future adapter uses the upstream sequential bounded implementation only after it is qualified. It bounds decoding, validation, lowering, batch size, net agents and queues, reduction work, allocation, scratch memory, output, and cleanup. Charges are checked and made before allocation/work. A net heap limit alone does not bound host vectors, process memory, receipts, or output.

The adapter cannot hold the coordinator lock while reducing. It must use a verified cancellation/deadline mechanism or a containment boundary that can stop work. An attempt with unconfirmed cleanup is quarantined before reuse. Missing isolation is an unavailable backend, not permission to run unbounded work in the critical path.

The batch returns exactly one valid output per selected input pair in declared order, or no publishable compute result. It never reports a prefix, stale arena value, default zero, or partially decoded output as success. Shared outcome metadata distinguishes complete, unavailable, unsupported, malformed, stuck, exhausted, timeout, cancellation, and unknown termination. Numerical success cannot upgrade incomplete top-k retrieval coverage.

If the caller explicitly permits fallback, discard the failed attempt and rescore the whole selected eligible batch in ordinary Rust. Record the original failure and actual backend. A net-required request never silently falls back. Recheck barriers before release; a changed input context requires a new invocation.

## 6. Apply retention and retraction through current host policy

Before release, cache use, or replay, check current authorization and eligibility. A pinned older snapshot can remain usable only when current policy says it remains eligible; a request for current state cannot silently receive stale context. A relevant generation change requires revalidation of affected candidates and dependencies. Invalid output is withheld until a coherent rebuild or explicit invalidation.

Retraction invalidates affected support under the existing evidence model. Independent eligible support can preserve a claim after recomputation removes withdrawn support; replaying duplicated nodes cannot replace that support. Source-byte pruning retains its distinct policy: an eligible claim envelope may remain with byte unavailability disclosed and no invented quotation.

`ERA` removes unused computation only. It does not commit a deletion barrier, retract an assertion, erase inputs/results, or delete source copies. Explicit forget follows the existing retention service and durable suppression ledger. Derived features, caches, retained nets containing source-derived constants, receipts, failure logs, and experiment bundles are managed payloads when they encode protected information.

The first runtime slice must persist no experimental inputs, outputs, result caches, or net artifacts. The current retention inventory does not provide a complete computation-artifact role, including crash remnants. Persistence waits until Mneme #11 supplies that inventory correction; do not evade it with temporary files, receipts, logs, or benchmark bundles. Public synthetic fixtures avoid retaining real conversations.

## 7. Retain replayable evidence without overclaiming

A run receipt binds application/profile and program versions, snapshot and scope, eligibility generations, feature/input mapping, graph/net/rule identities, compiler/checker/runtime identities, numeric semantics, limits, requested/actual backend, complete outcome, and observed cost. Retain exact artifacts and inputs only when the governing retention policy permits them. An identity binding is neither a semantic theorem nor an authorization grant.

Caches, if ever admitted after retention support exists, bind all interpretation and context identities. Changed program, profile, rule revision, feature policy, input bits, scope, or checker invalidates incompatible evidence. A fresh run reconstructs consumed mutable state or uses a separately verified reset; a normalized net cannot count as another invocation.

After interruption, discard or quarantine unfinished reducer state and restart from admitted inputs and newly checked current eligibility. A durable request ID cannot make an incomplete calculation successful. If forgetting removes replay inputs, the receipt says replay inputs are unavailable and never reconstructs them from diagnostics.

## 8. Measure matched work and decide explicitly

Use [Compiler Lab #176](https://github.com/brittonr/compiler-lab/issues/176)'s retained common-workload protocol and [#172](https://github.com/brittonr/compiler-lab/issues/172)'s cost conventions. Do not build another generic benchmark framework. Mneme supplies feature mapping, authorized-snapshot fixtures, host boundaries, and an actual workload only when one exists.

Compare the same frozen graph and inputs against an independent mathematical expectation, optimized direct Rust with explicit wrapping arithmetic, and compatible graph/net arms. Compare optimization separately from representation. Compiler Lab #177's actual-net-to-LLVM comparison is later and optional; direct graph-to-LLVM does not establish net specialization.

Retain first-use and repeated-use measurements with declared artifact/instance lifetimes. Include checking, lowering, construction/reset, reduction, readback, cleanup, host feature/sort costs where measuring the product path, whole-process wall time, and unsuccessful runs. Record raw samples and pinned Nix/toolchain/backend/host identities, or mark unavailable metrics. Logical work/depth is distinct from measured speedup.

Predeclare correctness gates, workload sizes, resource limits, and the continue/stop rule before scoring. Include sequential, long-chain, balanced, shared/fanout, discarded-value, and asymmetric arithmetic fixtures. Constant replacements, omitted executions, reused normalized nets, hidden failures, or unrelated slow baselines cannot qualify as a win. No improvement or a regression is a valid stop/defer decision. Wider or parallel profiles require separate justification.

# Risks / Trade-offs

- Noble's selected contract document exists, but the executable producer and required refinement/correctness evidence do not; a documented blocker is honest, not a runtime qualification.
- Graph construction, allocation, and poor locality may dominate a small kernel. Batch size does not prove an interaction-net advantage.
- Derived numeric features can encode sensitive content. Retention applies even when the reducer never sees text.
- Structural checking, confluence, sample agreement, and hardware receipts prove different claims.
- Native/GPU/device comparisons have separate arithmetic, effect, ownership, and physical-execution contracts and are outside this profile.

# Migration Plan

Register and validate the optional change without altering required completion. Keep runtime disabled. A future host slice must first satisfy Noble #37/#124 and bind the selected inets/Noble revisions. Add an engine adapter only under the private engine ownership and pin; add consumer fixtures in Mneme. Do not persist experimental payloads until retention inventories computation artifacts and crash remnants. Run snapshot, retention, failure, and independent-correctness scenarios before any product experiment. Publish a continue/stop decision without fabricating unavailable evidence.

Rollback leaves the baseline and ordinary Rust/Datalog behavior unchanged. No canonical data format depends on net layout. Program, profile, or rule upgrades require fresh admission and invalidate incompatible evidence; future UI display continues to use the existing typed-intent and core-authority boundary.
