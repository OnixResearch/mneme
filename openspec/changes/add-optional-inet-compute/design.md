# Context

Mneme's application repository owns its consumer interfaces, specifications, fixtures, and evaluation integration. The headless backend libraries and kernel proofs are in the independently pinned private `OnixResearch/mneme-core` engine; its storage and service adapters are effectful, and only `mneme-kernel` is dependency-free. This proposal defines one optional experiment and does not establish that graph reduction is faster than direct Rust or that a structural validator proves numerical execution.

The required work inventory remains [plan.json](../../../docs/plan.json). This change is registered separately in [experiments.json](../../../docs/experiments.json) with `completionScope: optional`. Documentation and completion validation cover both inventories, but only a cleanly validated optional registration may be excluded from required completion. The default controller does not select or complete optional work, and optional source changes still invalidate source-bound evidence.

# Goals / Non-Goals

## Goals

- Compare one identical pure numerical function across independently admitted representations.
- Keep source, scope, provenance, retention, and effects in Mneme's host/engine boundary.
- Make incomplete execution, evidence gaps, cost, and unsuccessful experiments observable.
- Keep the measured integration opt-in and avoid persisting request payloads, input vectors, graphs, or results by default.

## Non-Goals

- Replacing Datalog, Prolog, the canonical store, Rats, Lattice, Kiln, OMP, or the current engine ownership model.
- Arbitrary rule execution, facts or guards inside nets, recursive inference, negation, control branches, floating point, higher-order values, or labelled superposition.
- Sorting, joins, feature extraction, live clocks, authorization, model calls, filesystem access, or external actions inside a reducer.
- Multicore, GPU/device execution, a new generic compiler laboratory, or an asserted performance improvement.
- Embedding or reimplementing Noble's backend in this application repository, or enabling it for ordinary memory operations.

# Decisions

## 1. Reuse the selected upstream contract and preserve ownership

[Noble #37](https://github.com/OnixResearch/noble-lang/issues/37) is closed and delivered the bounded checked I64 backend and CLI. This experiment builds Noble source revision `62bc01091fea653e2f9e6df7572e7989944c71c6` from its flake and binds the resulting executable's exact store path and SHA-256. It consumes contract **revision 3**, [`ngraph-net-i64/3`](https://github.com/OnixResearch/noble-lang/blob/62bc01091fea653e2f9e6df7572e7989944c71c6/docs/i64-net-contract-v3.md), whose graph input is checked under `ngraph-i64/0`. Mneme admits only the narrower two-I64-input/one-I64-output Input/Const/wrapping Add/Sub/Mul subset; equality/Bool and broader output shapes are refused. Noble's source-decision receipt, [`net-decision.md`](../../../../verification/ngraph/net-decision.md), records **NO-GO for runtime adoption** because the packed evaluator is materially faster. Mneme therefore exposes only an explicitly invoked synthetic measurement command; no default recall or product operation selects the net.

The formal-reference binding is the `inets` revision vendored by Noble, [`98bbb01070664e4462a35efa5d62de6f27143572`](https://github.com/OnixResearch/inets/tree/98bbb01070664e4462a35efa5d62de6f27143572). Noble #124 is closed with a revision-3 model proof, whose recorded boundary explicitly makes no Rust/runtime correspondence claim. The executable is useful for concrete differential experiments, but exact pins and sample agreement do not prove a universal graph-to-net relation or override the NO-GO runtime decision. Any future source or rule change must rebind the exact source, rule/representation, theorem identities and hypotheses, and producer/executable evidence.

The application owns the consumer module in `mneme-eval`, its synthetic request fixture, and an explicitly requested `mneme inet --benchmark` CLI. Noble is built as a separate pinned process; the private `mneme-core` engine and its immutable pin are unchanged. The library execution API requires a caller-provided current-authority callback. The CLI intentionally exposes only generated synthetic measurements and does not turn fixture metadata into real workspace authorization. No ordinary recall or memory command calls this adapter.

The first consumer profile is finite acyclic Input/Const/wrapping Add/Sub/Mul, exactly two concrete I64 inputs and one I64 output. It deliberately does not inherit broader agent sets, interfaces, or execution features from other systems. A separately admitted Vine/IVM comparison stays owned by Compiler Lab #168/#169 and is not an implicit fallback.

## 2. Define an observable kernel before choosing its backend

The initial synthetic fixture uses `score(x, y) = 7*x + 3*y`, with two precomputed integer features each in `0..=1_000_000`. Its feature meanings, quantization, coefficients, signed ordering, and input ranges form a versioned host policy. The expression is overflow-free within the domain and has maximum score `10_000_000`; out-of-domain inputs are rejected, never clamped. Inputs `(3,0)` and `(0,7)` both score `21` and exercise stable host tie-breaking. Recency uses an explicit host-supplied reference time during feature extraction; no clock is read by the graph.

Backend conformance separately tests exact wrapping-I64 behavior over full-width values against an independent mathematical expectation. A ranking policy that requires ordinary bounded arithmetic validates or proves every intermediate range before execution. Correct wraparound is not permission to silently change ranking meaning. Values outside the selected profile are rejected without lossy casts or floating-point conversion.

The request schema decodes feature fields directly as Rust `i64`. The separate Noble vector file uses its versioned `noble-ngraph-vectors/0` header and canonical signed decimal integers; evaluation rows return one `i64:<decimal>` value each. The adapter never routes values through floating point or a JavaScript number, and the parser requires a complete exact I64 result. The graph is frozen before choosing a backend. Host iteration applies the same bounded two-input function and stable tie-breaking remains in the host. Full-width controls exercise boundary values independently of the safe ranking domain.

## 3. Admit a checked program and immutable authorized input image

The request schema binds one caller-declared snapshot, principal/scope, schema/projection versions, feature/ranking policy, and authorization/eligibility/barrier generations. The library API checks the caller's `SnapshotAuthority` before execution and again before releasing results; candidate/source/support IDs and row mappings must all belong to that binding. This slice does not query the Mneme workspace or select candidates from live storage: trusted host integration remains outside the measurement command.

Each request binds program/source/graph identity, Noble source and executable, net/lowering/rule/representation revisions, ordered inputs/output mapping, candidate-to-slot mapping, resource limits, and retrieval-coverage metadata. The adapter reruns Noble extraction and requires its exact bytes and graph identity to match the bound graph. This is concrete source-to-graph identity, not a proof that the extracted graph and net reducer are universally semantically equivalent.

Validate the complete admitted graph before reduction: only prior-node references, two input nodes, one output, I64 constants, and Add/Sub/Mul are accepted. The CLI producer applies Noble's checked lowering and execution path to that bound artifact. Wrong arithmetic, reordered rows, wrong output counts, and full-width wrapping/fanout controls are tested against an independent oracle. These finite controls do not discharge a universal graph-to-net proof, so the adapter remains experimental.

No recalled document can install or modify a program. Program/policy registration follows the validated host configuration or command path. Run metadata binds concrete artifacts and controls but does not label sample agreement as universal validation; the separate NO-GO decision remains authoritative.

## 4. Keep identity and provenance outside graph topology

Mneme owns entity, source-revision, fact, assertion, and evidence IDs. Each output slot maps to its input candidate and exact feature dependencies. Net node numbers, arena positions, rewritten topology, and sharing are backend details; neither compilation nor reduction creates or replaces canonical identity.

Duplicating a value preserves its existing ancestry. `DUP` cannot create independent observations, promote an assertion, or increase corroboration. Genuinely independent sources remain separately identified even if their numeric features are equal or computation is shared. A score is a ranking result, not truth probability, claim acceptance, or a proof of real-world accuracy.

The net receives only admitted numerical data and returns numerical outcomes. It has no handles to the database, command coordinator, user scope, filesystem, network, or model provider. This app does not integrate Lattice, Kiln, or OMP. The adapter launches only the pinned Noble executable with fixed arguments in a cleared environment and enforces process-time, input/output and binary-size limits; complete result parsing, host ranking, provenance mapping, and current-authority checks remain in Mneme. Reduction order is not durable workflow order.

## 5. Bound phases and publish complete outcomes

The adapter uses Noble's bounded sequential CLI but does not claim whole-process RSS or allocator accounting. It bounds request/source/graph/vector/output/binary bytes, candidate rows, per-row interaction fuel, and process time; request parsing and complete-output validation happen in the host. Measurements report process RSS, page-cache state, internal Noble phase timing, and temporary-directory deletion timing as unavailable.

The child process is isolated from the caller's in-process state, receives no inherited environment, and is killed/reaped on timeout or cancellation. No coordinator lock is held by the adapter. Each measurement invocation starts a fresh process; Noble reconstructs mutable evaluator state for the input rows. The experiment does not reuse a normalized net.

The batch returns exactly one valid output per selected input pair in declared order, or no publishable compute result. It never reports a prefix, stale arena value, default zero, or partially decoded output as success. Outcomes distinguish complete, unavailable, refused, unsupported, invalid, exhausted, timeout, cancellation, and unknown termination. Numerical success cannot upgrade retrieval coverage.

If the caller explicitly permits fallback, discard the failed attempt and rescore the whole selected eligible batch in ordinary Rust. Record the original failure and actual backend. A net-required request never silently falls back. The library API rechecks access/eligibility/barrier generations before release; a changed context withholds all scores. The synthetic CLI does not bypass this API with an asserted self-authorized execution path.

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

The app-local harness freezes one synthetic input generator and compares identical ordered rows across direct Rust, Noble's default compiled/packed graph evaluator, and Noble `--net`. No Compiler Lab #176/#172 integration or actual Mneme workload is claimed; Compiler Lab #177's LLVM arm remains unavailable.

Compare the same frozen graph and inputs against an independent modulo-2^64 `i128` oracle, optimized direct Rust, and the compatible packed/net graph arms. Controls exercise wrapping add/subtract/multiply, operand order, and a duplicated-input expression. `direct-rust` uses the optimized release build; the two Noble arms include fresh-process startup and complete readback. No LLVM path is exposed by this pinned CLI.

Record one first fresh-process attempt and repeated fresh-process attempts on each identical synthetic batch, raw rows, check/extraction time, binary/source/graph staging, input-vector preparation, complete-process wall time, failure outcomes, and the pinned executable/toolchain identities. The first process is not an OS-page-cache-cold measurement; reset and reduction are included in each process but not separately timed by Noble. Host sorting cost is reflected only in the direct-Rust arm. Those limits are explicit in the report, and the CLI does not persist the request payload or vector files.

The frozen run uses 4, 256, and 8192 synthetic rows plus full-width asymmetric/fanout controls and explicit failure probes. The stop decision was recorded upstream as NO-GO for runtime adoption; this measurement cannot promote it. No real Mneme workload, OS-cache-cold run, LLVM arm, or universal graph-to-net refinement is claimed. Constant replacements, omitted executions, reused normalized nets, hidden failures, or unrelated slow baselines cannot qualify as a win.

# Risks / Trade-offs

- A pinned executable and finite differential controls exist, but no universal graph-to-net/runtime correspondence is claimed; the upstream source decision remains NO-GO for runtime adoption.
- Graph construction, allocation, and poor locality may dominate a small kernel. Batch size does not prove an interaction-net advantage.
- Derived numeric features can encode sensitive content. Retention applies even when the reducer never sees text.
- Structural checking, confluence, sample agreement, and hardware receipts prove different claims.
- Native/GPU/device comparisons have separate arithmetic, effect, ownership, and physical-execution contracts and are outside this profile.

# Migration Plan

Keep this registration in `docs/experiments.json` with optional completion scope. Run only the explicitly selected synthetic benchmark; do not enable product runtime adoption. The adapter lives in the application-owned `mneme-eval` crate and does not change the private engine or pin. Do not persist experimental payloads until retention inventories computation artifacts and crash remnants. The report in `docs/benchmarks.md` retains the observed synthetic comparison, explicit unavailable metrics, and NO-GO runtime decision.

Rollback leaves the baseline and ordinary Rust/Datalog behavior unchanged. No canonical data format depends on net layout. Program, profile, or rule upgrades require fresh admission and invalidate incompatible evidence; future UI display continues to use the existing typed-intent and core-authority boundary.
