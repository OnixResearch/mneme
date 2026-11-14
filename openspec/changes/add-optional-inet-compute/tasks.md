# Tasks

All tasks describe future implementation and verification. Documentation review, an external contract document, an issue status, or a specification check does not complete a runtime task. This experiment remains optional and does not alter required plan ownership or completion gates. All tasks remain unchecked while Noble's executable producer and refinement evidence are unavailable.

## 1. Register scope and freeze the experiment

- [ ] 1.1 Register `add-optional-inet-compute` only in `docs/experiments.json` with the direct prerequisites; exercise documentation and completion checks against the live required plan and gates, verify blocked optional work remains excluded, and prove required owners cannot be removed, made optional, or made dependent on this experiment.
- [ ] 1.2 Inspect and bind Noble's selected `ngraph-net-i64/3` contract, exact vendored inets revision, source terms, and dependency closure; record executable evidence or the precise Noble #37/#124 blocker. Do not substitute an earlier contract, an abstract model, or issue status for a qualified producer.
- [ ] 1.3 Freeze a two-I64-input/one-I64-output graph, feature policy, input domain, arithmetic semantics, evidence policy, resource limits, retention policy, and predeclared continue/stop criteria; verify an altered graph, profile, input, or workload requires a distinct experiment identity.
- [ ] 1.4 Design disabled/enabled capability and explicit fallback metadata at the correct engine/API boundary; verify unavailable, unsupported, required-backend, and permitted-fallback requests through consumer fixtures without changing required recall behavior or duplicating engine code.

## 2. Build the host and numerical admission boundary

- [ ] 2.1 Implement an independent mathematical wrapping-I64 oracle and optimized direct-Rust reference in the future implementation scope; verify minimum/maximum values, carry/overflow, asymmetric subtraction, shared values, ordered batch results, and lossless full-width transport without calling the net evaluator from the oracle.
- [ ] 2.2 Implement scoped immutable input-image construction and bounded candidate-to-slot mapping; verify mixed revisions, excluded candidates, stale feature policies, malformed IDs, and unavailable current eligibility are rejected before numerical work or hidden-data disclosure.
- [ ] 2.3 Implement versioned whole-artifact admission and required semantic-evidence checks for the selected revision-3 contract; verify wrong principal ports, operand order, constants, output boundary, hidden unsupported components, source-to-graph/graph-to-net gaps, and stale checker/rule identities cannot satisfy the selected policy.
- [ ] 2.4 After Noble #37 provides a qualified executable producer and Noble #124's refinement gate passes, implement only the adapter to that admitted sequential reducer under the private engine ownership and pin; verify real numeric active-pair and shared `(x-y)*(x-y)` fixtures, correct source `y-x`, no host effects, and exact full-width outputs against the independent oracle.
- [ ] 2.5 Implement host ranking-range validation and stable sorting; verify wraparound-correct but out-of-domain scoring is refused, equal scores use the declared stable tie-break, and scores never change support counts or truth status.

## 3. Enforce bounds and truthful outcomes

- [ ] 3.1 Bound decoding, admission, construction, batch size, agents/queue, reductions, allocations, scratch/output bytes, and cleanup with precharge accounting; verify below/at/above limits and record unavailable resource controls explicitly.
- [ ] 3.2 Implement cancellation/deadline containment and cleanup quarantine outside the coordinator lock; verify interrupted construction/reduction/readback, failed cleanup, and restart cannot block unrelated commands, reuse contaminated state, or publish partial success.
- [ ] 3.3 Implement complete-batch result validation and typed detailed outcomes; verify missing/duplicate/reordered results, stuck nets, stale arena outputs, exhausted budgets, and serialization failures return no publishable compute result.
- [ ] 3.4 Implement explicitly permitted whole-batch Rust fallback under the same function and eligible context; verify the original net failure and actual backend remain visible, required-backend requests do not fall back, and successful scoring does not upgrade retrieval coverage.

## 4. Preserve evidence and retention through release and replay

- [ ] 4.1 Bind candidate, source, fact, and support identities outside net topology; verify reordered internal nodes and `DUP` preserve original lineage, while independently supported equal-valued inputs retain distinct support identities.
- [ ] 4.2 Revalidate current scope and eligibility before delivery, cache reuse, and replay; verify mid-run forget, authorization withdrawal, changed source revision, and unavailable suppression state withhold affected outputs and trigger a coherent rerun or explicit failure.
- [ ] 4.3 Integrate retraction and source-byte-pruning behavior; verify independent support may survive, duplicate-only support cannot survive withdrawal, unavailable bytes never produce quotes, and `ERA` never commits a retention transition.
- [ ] 4.4 Only after Mneme #11 supplies a complete computation-artifact retention role, inventory protected inputs, source-derived net constants, result caches, receipts, logs, bundles, and crash remnants under that service; verify forget, failed cleanup, old-snapshot rebuild, and process restart cannot resurrect targeted payloads or conceal cleanup limitations. Until then, persist no experimental input, output, cache, or net artifact.
- [ ] 4.5 Implement version-bound receipts and fresh replay or a verified reset contract; verify changed graph/net/rules/checker/feature/input identities reject incompatible reuse, interrupted attempts stay incomplete, and erased replay inputs remain unavailable without reconstructed payloads.

## 5. Evaluate the admitted integration and publish a decision

- [ ] 5.1 After the executable prerequisite is met, run the conformance suite under the pinned Rust/Nix environment, including seeded wrong outputs and evidence gaps; retain actual commands, artifacts, and outcomes, and verify unavailable backend or proof obligations remain failures/blockers rather than passing fixtures.
- [ ] 5.2 Integrate matched sequential comparison with Compiler Lab #176/#172 where available; verify frozen inputs/output semantics and separately measured checking, construction/reset, reduction, readback, cleanup, whole-process cost, and baseline host costs with all unsuccessful cases retained.
- [ ] 5.3 Measure cold and repeated use against optimized direct Rust and compatible graph/LLVM paths on declared workload sizes; verify normalized-net reuse, constant/no-op replacements, changed workloads, omitted executions, and cherry-picked samples fail performed-work controls.
- [ ] 5.4 Publish retained report and predeclared continue/stop decision; verify it distinguishes concrete tests from universal claims, logical parallelism from wall-clock speedup, and synthetic fixtures from measured Mneme workloads. Treat Compiler Lab #177 as an optional later arm, never a prerequisite for this decision or required completion.
