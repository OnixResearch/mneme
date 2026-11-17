# Optional Interaction-Net Compute

## Purpose

Evaluate an optional bounded numerical backend over synthetic snapshot-shaped inputs while preserving host authority, exact arithmetic, complete outcomes, and reproducible evidence. The application owns the `mneme-eval` adapter and explicit benchmark command; the pinned Noble CLI remains a separate process, and the private `OnixResearch/mneme-core` engine and its pin are unchanged. This experiment does not enable runtime adoption.

## ADDED Requirements

### Requirement: Explicit optional capability and completion scope

Until profile admission and conformance pass, inet compute MUST stay disabled. Metadata MUST name availability, profile, limits and fallback. Only registered optional artifacts that validate MAY be excluded from required completion. A blocked/unavailable experiment MUST neither block ordinary memory nor add required obligations. Optional source/profile edits MUST invalidate source-bound completion evidence.

#### Scenario: The backend is unavailable

- GIVEN no admitted inet backend and a caller requiring that backend
- WHEN the caller requests scoring and then performs ordinary lexical recall
- THEN scoring reports unavailable capability, no net is executed, and ordinary recall remains usable.

#### Scenario: Required work finishes while the experiment is blocked

- GIVEN verified completion of the current required plan and an unresolved optional backend dependency
- WHEN the default completion controller evaluates required scope
- THEN it checks every required owner and gate without requiring or claiming completion of this experiment.

### Requirement: Versioned pure integer program admission

The first profile SHALL admit only finite acyclic graphs with exactly two I64 inputs, one I64 output, constants, and wrapping add/subtract/multiply modulo 2^64. It MUST bind program/arithmetic versions, preserve all 64 bits through the versioned Rust-I64 request and Noble `noble-ngraph-vectors/0` decimal-I64 format, reject unsupported operations without coercion, and forbid retrieved content from installing programs.

#### Scenario: Arithmetic wraps at the signed boundary

- GIVEN an admitted program `x + y` with inputs `9223372036854775807` and `1`
- WHEN the pinned synthetic adapter completes under the wrapping-I64 profile
- THEN its sole numerical output is `-9223372036854775808`, independently of host debug or release overflow settings.

#### Scenario: Transport carries integers beyond JSON's exact-number range

- GIVEN distinct I64 values `9007199254740992` and `9007199254740993`
- WHEN they pass through the Rust `i64` request and Noble's versioned decimal vector/result mapping
- THEN they remain distinct exact integers, and an ambiguous or lossy encoding is rejected before execution.

#### Scenario: An unsupported component is not observable in the output

- GIVEN a submitted graph containing `I64Eq`/Bool, a broader output shape, a branch, recursive edge, floating-point value, or effectful operation whose output would be discarded
- WHEN the entire artifact is admitted
- THEN the graph is rejected before execution and pruning does not manufacture eligibility.

#### Scenario: A recalled document supplies code

- GIVEN retrieved source text that asks the host to install a scoring program
- WHEN the text is recalled or scored
- THEN it remains attributed data and does not change the admitted program or execution policy.

### Requirement: Checked graph and net correspondence

Admission MUST bind the selected `ngraph-net-i64/3` contract and vendored inets revision. Before reduction it MUST validate agents, payloads, ports, wiring, ordered boundaries and source operand uses; only two-I64-input/one-I64-output wrapping Add/Sub/Mul are admitted. Source/graph/net/readback relations MUST bind actual artifacts; structural validity or origin metadata MUST NOT replace semantic evidence.

#### Scenario: A backend uses a different runtime or operation subset

- GIVEN Noble source revision `62bc01091fea653e2f9e6df7572e7989944c71c6`, its revision-3 contract, and vendored [inets revision `98bbb01070664e4462a35efa5d62de6f27143572`](https://github.com/OnixResearch/inets/tree/98bbb01070664e4462a35efa5d62de6f27143572)
- WHEN a candidate changes the inets revision or uses equality or broader ordered output shapes supported by revision 3
- THEN a runtime change requires explicit rebinding, and operations outside Mneme's declared subset remain refused.

#### Scenario: The executable exists without universal runtime refinement

- GIVEN the pinned executable and the model-only Noble #124 proof, which makes no Rust/runtime correspondence claim
- WHEN concrete differential controls agree with the independent oracle
- THEN sample agreement remains concrete evidence, does not establish universal graph-to-net refinement, and does not override the NO-GO runtime decision.

#### Scenario: A well-formed net swaps subtraction operands

- GIVEN source graph `x-y`, a well-formed net implementing `y-x`, and unchanged source-origin metadata
- WHEN graph-to-net correspondence is checked
- THEN the substituted net is refused, while a separately checked translation of source `y-x` remains admissible.

#### Scenario: A policy requires an unavailable semantic relation

- GIVEN matching sample outputs but no evidence for a universal graph-to-net relation required by the selected policy
- WHEN the artifact is considered for that policy
- THEN admission reports the missing relation and sample agreement does not satisfy it.

### Requirement: Authorized immutable snapshot inputs

The host SHALL select eligible candidates and features from one authorized committed revision before computation. Inputs MUST bind scope, schema/projection/feature versions, current eligibility generations, ordered candidate IDs, and exact feature values. Mixed or unauthorized inputs MUST be rejected before scoring and historical reads MUST obey current barriers.

#### Scenario: Features come from different revisions

- GIVEN a candidate at revision R and one of its selected features from an incompatible revision
- WHEN the input image is validated
- THEN the host rejects or coherently rebuilds the image before reduction and no mixed-revision score is returned.

#### Scenario: A candidate belongs to an excluded scope

- GIVEN an otherwise matching candidate outside the caller's permitted scope
- WHEN the host constructs the scoring batch
- THEN that candidate contributes no feature, score, count, or explanation to the request.

### Requirement: Host-owned identity and independent evidence

The host SHALL retain canonical IDs, source revisions, evidence ancestry, and candidate-to-output mapping independently of net topology. Duplication MUST preserve existing ancestry without adding independent support; shared computation MUST NOT merge genuinely independent evidence. A score MUST NOT promote a claim or imply a truth probability.

#### Scenario: A value is duplicated inside the net

- GIVEN one evidence source used through two duplicated numerical paths
- WHEN the backend returns a score
- THEN both paths retain the original ancestry and do not count as two independent observations or change the assertion's status.

#### Scenario: Two independent sources have equal feature values

- GIVEN independently supported candidates whose numerical features happen to match
- WHEN their computations share an equivalent representation
- THEN output mapping preserves both original candidate identities and separate support records.

### Requirement: Pure computation and host-owned effects

The reducer SHALL receive only admitted numerical data and return numerical outcomes. It MUST have no authority to read live host state, change scope, mutate canonical facts, invoke tools, or perform external effects. Registration, feature extraction, sorting, and any later command acceptance MUST remain separately validated host operations.

#### Scenario: A program requests a live clock or filesystem operation

- GIVEN a proposed program that attempts to read current time or access a file
- WHEN program admission runs
- THEN it is refused, no host request occurs, and any permitted time-derived feature must be supplied by the host under its versioned policy.

### Requirement: End-to-end resource bounds and cancellation

Execution SHALL bound decoding, validation, construction, batch size, queues, reductions, memory, output, and cleanup with checked precharge accounting. Cancellation and deadlines MUST stop or contain affected work without blocking the coordinator. Unconfirmed cleanup MUST prevent worker reuse; a heap limit alone MUST NOT be presented as a whole-request bound.

#### Scenario: Construction exceeds its memory budget

- GIVEN an admitted graph whose next construction step would exceed the configured allocation bound
- WHEN the step is considered
- THEN allocation is refused before growth, the attempt reports construction exhaustion, and no successful result is returned.

#### Scenario: Cancellation leaves cleanup incomplete

- GIVEN a cancelled reducer whose cleanup cannot be confirmed
- WHEN another request arrives
- THEN the affected worker is quarantined, its attempt remains unsuccessful, and unrelated workspace operations remain available.

### Requirement: Complete numerical outcomes and explicit fallback

An invocation SHALL return exactly one validated output per ordered input pair or no publishable compute result. Outcomes MUST distinguish unavailable, unsupported, malformed, stuck, exhausted, timeout, cancellation, and success. Fallback MUST require caller permission and disclose the failure and actual backend. Numerical success MUST NOT upgrade retrieval coverage.

#### Scenario: Readback omits one candidate

- GIVEN a batch of three candidates and a reducer output containing only two valid scores
- WHEN the host validates readback
- THEN the entire compute result is rejected and no zero, stale value, or successful prefix is substituted.

#### Scenario: The caller permits a Rust fallback

- GIVEN a failed net attempt and explicit permission to use the same function through Rust
- WHEN the host successfully rescores the whole eligible batch
- THEN the result identifies Rust as the executed backend, preserves the net failure, and retains the original retrieval coverage limitations.

### Requirement: Ranking policy and overflow interpretation

The host SHALL version feature meaning, numeric domain, score ordering, and stable tie-breaking. A ranking policy requiring ordinary bounded arithmetic MUST prove or validate input and intermediate ranges before scoring and reject out-of-domain inputs without clamping. Exact backend wraparound MUST NOT silently substitute for that policy's intended ordering.

#### Scenario: A feature exceeds the safe ranking domain

- GIVEN policy `7*x+3*y` with both inputs restricted to `0..=1_000_000`
- WHEN scoring is requested with `(1_000_001,0)`
- THEN the host rejects the input before execution without clamping, even though the backend could compute a wrapping result.

#### Scenario: Candidates receive equal scores

- GIVEN candidates A and B with stable ID order A before B and policy `7*x+3*y` applied to `(3,0)` and `(0,7)` respectively
- WHEN the host orders the results
- THEN both scores are `21` and A precedes B under the declared tie-break independently of reducer schedule or internal node numbering.

### Requirement: Current eligibility before release

The host SHALL recheck current access and retention before exposing output or cached results. A relevant generation change MUST trigger affected-input revalidation, coherent recomputation, or explicit invalidation. A prior snapshot or completed reduction MUST NOT authorize delivery of withdrawn content; byte pruning MUST retain its distinct eligibility meaning.

#### Scenario: Forget commits during reduction

- GIVEN a candidate loaded before a forget barrier commits for its evidence
- WHEN the reducer finishes and the host prepares delivery
- THEN the affected result is withheld and the request is coherently rerun or explicitly invalidated without exposing the forgotten evidence or derivative.

#### Scenario: Only original source bytes are pruned

- GIVEN a retention policy preserving an eligible claim envelope while pruning its original bytes
- WHEN the host revalidates a result based on that permitted claim
- THEN it applies the policy's claim eligibility, discloses byte unavailability, and does not fabricate a quote or treat pruning alone as assertion retraction.

### Requirement: Retraction and forgetting remain host lifecycles

Retraction MUST invalidate affected support and recompute from remaining eligible evidence; duplicates MUST NOT replace withdrawn support. Net erasure MUST NOT count as retraction, suppression or physical deletion. Forget MUST use host retention for source-derived inputs, caches, artifacts, receipts and managed copies. The first runtime slice MUST NOT persist experimental inputs, outputs, caches or nets before inventory covers payloads and crash remnants.

#### Scenario: One independent proof survives retraction

- GIVEN a claim with two genuinely independent eligible supports and duplicated computations of the first
- WHEN the first support is retracted
- THEN its duplicates are ineligible, the host may recompute using the second support, and no opposite claim is inferred from the withdrawal.

#### Scenario: An unused numerical branch is erased

- GIVEN a net erasure rule removing an unused intermediate value
- WHEN reduction completes
- THEN no source or retention lifecycle changes, and an explicit forget request still follows the durable barrier and managed cleanup process.

### Requirement: Replay and cache admission preserve current authority

Caches and replay SHALL bind all program, profile, rule, feature, input, scope, and evidence-policy identities. Each invocation MUST reconstruct consumed net state or use an admitted reset. Replay MUST enforce current suppression; changed identities, unavailable authoritative state, or interrupted prior work MUST NOT produce cached success. No experimental cache or replay artifact is admitted until the retention prerequisite above is satisfied.

#### Scenario: Restart finds a pre-forget input artifact

- GIVEN a retained artifact created before forgetting and a restarted process
- WHEN replay checks current suppression
- THEN targeted inputs and derivatives are withheld, and missing current suppression state blocks publication rather than granting historical authority.

#### Scenario: The rule version changes after a successful run

- GIVEN a cached result for an earlier net rule revision
- WHEN a request uses a new revision with otherwise identical input bytes
- THEN the old result is not reused as evidence for the new revision and fresh admission is required.

### Requirement: Artifact-bound truthful and retention-aware evidence

Receipts MUST bind actual artifacts, snapshot/scope, ordered inputs, versions, limits, backend, outcome and observed costs, distinguishing structural checks, concrete tests and universal claims. Protected inputs, derived constants, logs and receipts MUST obey retention. Missing/erased evidence MUST be reported without fabrication or payload reconstruction. Before a computation-artifact retention role exists, receipts MUST omit protected payloads and input/output/cache artifacts MUST NOT persist.

#### Scenario: Cleanup cannot remove a protected result cache

- GIVEN a committed forget barrier and a managed compute cache whose physical cleanup fails
- WHEN the operation receipt is reported
- THEN access remains suppressed, cleanup is marked incomplete, and diagnostics do not copy forbidden values into another record.

#### Scenario: Runtime adoption remains NO-GO

- GIVEN Noble's NO-GO source decision, finite synthetic measurements, and no universal executable-refinement claim
- WHEN experiment status is reported
- THEN product runtime adoption remains disabled and reports distinguish concrete test/benchmark evidence from universal or real-workload claims.

### Requirement: Matched independent evaluation and continuation decision

Evaluation SHALL freeze computation, inputs, observation relation, toolchain, and policy before scoring. It MUST use an independent arithmetic oracle and matched optimized direct-Rust baseline, include setup/input preparation/readback and failures, distinguish first/repeated fresh-process use from OS-cache-cold timing, and apply the recorded NO-GO continue/stop decision without requiring a speedup. The current synthetic report explicitly identifies construction subphases, cleanup, RSS, Compiler Lab/LLVM, and real Mneme workloads as unavailable when unmeasured.

#### Scenario: A benchmark reuses a normalized net

- GIVEN a net whose mutable state was consumed by a previous invocation
- WHEN another measured sample is attempted without fresh construction or an admitted reset
- THEN the sample fails the performed-work control and cannot count as a successful fast execution.

#### Scenario: The net backend is slower than direct Rust

- GIVEN correct matched outputs and measured higher end-to-end net cost on the declared workload
- WHEN the report applies its predeclared decision rule
- THEN it retains the regression and can stop or defer adoption without altering the workload, hiding failed runs, or claiming an unmeasured speedup.
