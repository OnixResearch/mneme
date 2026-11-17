# Why

Some repeated, pure computations over eligible memory candidates may be useful experiments for an interaction-net representation. Mneme needs a narrow way to compare such a backend with ordinary Rust without transferring source authority, evidence identity, retention policy, or effects into a graph reducer. No Mneme workload has demonstrated that interaction nets improve performance.

The implemented experiment is a finite integer score over two precomputed inputs per candidate. Its library API binds caller-provided snapshot authority and rechecks it before release; the explicit CLI command runs synthetic measurements only. Candidate selection, feature extraction, sorting, evidence interpretation, and writes remain ordinary host operations. It uses Noble's selected I64-net contract without adding another logic engine or campaign controller.

# What Changes

- Define an explicitly selected, optional `inet-compute` consumer and a versioned admission/result contract in `mneme-eval`.
- Limit the first profile to a finite acyclic program with two I64 inputs, one I64 output, constants, and wrapping add/subtract/multiply.
- Bind each invocation to a checked program, authorized immutable snapshot, ordered candidate/input mapping, current eligibility generations, and explicit limits.
- Require complete results, artifact identity checks, a separate mathematical oracle, explicit whole-batch fallback, and truthful terminal outcomes. Replay and persistent computation-artifact retention are not implemented.
- Preserve host-owned fact IDs, provenance, independent support, effects, and source truth. Net duplication does not create independent evidence; net erasure does not perform forgetting.
- Compare identical work against direct Rust and compatible checked backends, retaining costs and losses before a continue/stop decision.

# Capabilities

## New Capabilities

- `inet-compute`: optional bounded pure-I64 execution over eligible snapshot inputs, with host-owned authority and reproducible correctness and cost evidence.

## Modified Capabilities

None. Required baseline contracts remain unchanged. This proposal does not add interaction nets to baseline completion or make required work depend on this experiment.

# Impact

Mneme's application repository owns this optional `mneme-eval` consumer, synthetic fixture, and CLI measurement entry point. The Noble executable remains a separate pinned process. Headless engine libraries and kernel proofs remain in the separately pinned private [OnixResearch/mneme-core engine](https://github.com/OnixResearch/mneme-core); this change does not edit that engine or change its pin.

The versioned request is deserialized directly into Rust `i64`; Noble's separate `noble-ngraph-vectors/0` file carries canonical decimal I64 values and result rows are parsed as exact I64 strings. No floating-point or JavaScript-number conversion occurs. The Rats/Ratcore and native Iced UI boundary is unchanged.

Register this change in [the optional experiment inventory](../../../docs/experiments.json) with `completionScope: optional`. Keep [the required plan](../../../docs/plan.json), its owners, and all verification gates unchanged. Documentation and completion checks validate both scopes; required completion excludes only a registered optional path whose inventory and artifacts validate. Required work cannot depend on optional work, and optional source/profile edits continue to invalidate repository-wide completion evidence.

The pinned executable and concrete synthetic comparison are implemented. No universal graph-to-net/runtime correspondence, actual Mneme workload, cold OS-page-cache measurement, LLVM arm, or persistent replay contract is claimed. The upstream source decision remains **NO-GO for runtime adoption** because Noble's packed evaluator is materially faster; Mneme keeps this consumer optional and explicitly invoked.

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

- [Noble #37](https://github.com/OnixResearch/noble-lang/issues/37) is closed and provides the selected [`ngraph-net-i64/3` contract](https://github.com/OnixResearch/noble-lang/blob/62bc01091fea653e2f9e6df7572e7989944c71c6/docs/i64-net-contract-v3.md) and bounded checked producer at source commit `62bc01091fea653e2f9e6df7572e7989944c71c6`. The graph input profile is `ngraph-i64/0`; Mneme uses only the two-input/one-output wrapping Add/Sub/Mul subset.
- [Noble #124](https://github.com/OnixResearch/noble-lang/issues/124) is closed with model-only schedule-independence and interaction-count evidence. Its own recorded boundary makes no Rust/runtime correspondence claim.
- For the current consumer evidence binding, use the `inets` revision vendored by the selected Noble source, [`98bbb01070664e4462a35efa5d62de6f27143572`](https://github.com/OnixResearch/inets/tree/98bbb01070664e4462a35efa5d62de6f27143572). The earlier Mneme issue citation `01bd554a` and moving `inets` HEAD `e11edc0` are different revisions, not substitutes. A later change must bind its exact source, theorem identities and hypotheses, representation/rules, and executable bridge.
- Compiler Lab [#176](https://github.com/brittonr/compiler-lab/issues/176) and [#172](https://github.com/brittonr/compiler-lab/issues/172) are not integrated into this standalone consumer; the local report labels their metrics/LLVM arm unavailable rather than claiming equivalence.
- [Lattice #14](https://github.com/OnixResearch/lattice/issues/14) owns an optional pure-worker profile over its existing bounded operation-pack route. Local execution does not require a second campaign scheduler.
- Compiler Lab [#168](https://github.com/brittonr/compiler-lab/issues/168) and [#169](https://github.com/brittonr/compiler-lab/issues/169) own the separate Vine/IVM comparison and parallel failure qualification. That broader profile is neither this narrow I64 contract nor an implicit product runtime/fallback.

The producer can be exercised, but the model proof and concrete controls do not provide a universal executable-refinement claim. The upstream NO-GO runtime decision stands; this app change is a synthetic experiment, not a product backend adoption. See the [optional experiment overview](../../../docs/inets.md), [reuse assessment](../../../docs/reuse.md), [architecture](../../../docs/architecture.md), and [Rats contract](../../../docs/rats-integration.md) for repository boundaries.
