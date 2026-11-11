# Context

No runtime implementation exists. Prolog is an optional later experiment. Its value must be demonstrated on bounded goals or plans that are awkward in the initial relational views. The adapter contract is independent of a particular engine. [Scryer](https://github.com/mthom/scryer-prolog) and [SWI-Prolog](https://www.swi-prolog.org/) are evaluation candidates, not interchangeable feature bundles. In particular, this proposal makes no assumption that Scryer supplies SWI's tabling or incremental-tabling behavior.

# Goals / Non-Goals

## Goals

- Make optional goal-directed search operate on one immutable authorized snapshot.
- Bound execution and output while distinguishing a failed or incomplete search from a proven negative.
- Preserve all premises, explicit assumptions, and rule versions behind supported results.
- Return inspectable proposals without invoking tools or mutating accepted knowledge.

## Non-Goals

- Requiring Prolog for baseline memory, unrestricted user programs, or a guarantee of termination for arbitrary Prolog.
- An automatic fixed point across Datalog and Prolog, automatic plan execution, or direct canonical writes.
- Treating procedural success as proof of real-world truth or claiming formal verification of generated plans.

# Decisions

## 1. Assess reuse and candidates before implementing

Follow the [repository reuse boundaries](../../../../docs/reuse.md). Assess existing [OnixResearch/memory-ir](https://github.com/OnixResearch/memory-ir) planner/query/policy contracts before adding overlapping kernel behavior. Record compatible boundaries, mismatches, epoch/completeness obligations, and licensing restrictions. No source copying, import, license grant, or compatibility is implied.

Then evaluate Scryer and SWI against the same fixtures: host integration, deployability, process isolation, deadlines/cancellation, finite term serialization, rule restriction, supported proof instrumentation, and reset between requests. Engine-specific optimizations such as tabling require explicit capability tests and separate profile metadata. Neither engine is selected by this change.

Alternative: choose the engine used by a prototype application and inherit its behavior. Rejected because integration examples do not establish the bounded execution and provenance guarantees required here.

## 2. Negotiate an optional, versioned capability

When disabled, query and plan requests return a structured unavailable-capability result without affecting other operations. When enabled, metadata declares engine/version, adapter/profile version, supported goals and term types, rule bundle version, bounds, proof support, and any explicitly verified optional features.

The first profile should be small: finite typed inputs, allowlisted pure predicates, explicit temporary assumptions, and bounded positive solution enumeration. Negation, aggregation, meta-programming, and advanced search features are enabled only after their semantics pass conformance tests.

## 3. Load immutable inputs before starting search

Resolve one authorized workspace revision and the matching schema/rule versions. Load eligible canonical facts and only selected Datalog relations whose build context matches. Inputs carry their relation coverage and source derivations. A partial Datalog relation can support an identified positive premise but cannot supply a closed-world basis for negation.

Do not invoke Datalog during Prolog execution. The active input image is immutable; newly committed workspace revisions do not alter a running search. A current authorization/retention barrier is checked before loading and again before returning results.

Hypothetical assumptions are typed request-local inputs with distinct IDs. They cannot shadow an accepted fact without being identified as a conflicting assumption. Outputs name every assumption used and remain hypothetical even when the logical search succeeds.

## 4. Restrict effects and bound terms

Only validated rule bundles and permitted goals enter the engine. File/network/process operations, arbitrary foreign calls, dynamic code loading, and persistent database mutations are unavailable. The initial profile excludes unrestricted meta-call, cut, assert/retract, and engine extension directives unless a later profile explicitly supplies and verifies their semantics.

The host serializes only a defined finite term subset into typed application results. Depth, collection size, integer/string size, and total result bytes are bounded. Cyclic/rational terms, unexpected attributed variables, or unsupported values produce a typed serialization failure rather than host recursion or an invented value. Stable entity IDs remain explicit references, not engine object addresses.

Alternative: unrestricted consult of a retrieved `.pl` attachment. Rejected because retrieved content is data and because a source file can contain directives and effects beyond a pure query.

## 5. Contain execution outside the critical workspace path

Requests carry wall-clock, memory, solution-count, output-size, and applicable step/depth limits. Select a worker/process boundary or a demonstrably equivalent interruptible isolation mechanism. If an embedded engine can block without a reliable interrupt, it cannot occupy the workspace coordinator thread or share its critical lock.

On timeout or cancellation, terminate/reset the worker before reuse. A runaway query cannot block writes, recall, or another independent request. Any returned early solutions must have completed serialization and individual provenance checks. Otherwise return an empty qualified failure response. A row cap reached without demonstrated search exhaustion is partial even when the last returned row happens to be the final actual solution.

## 6. Separate search completion from negative reasoning

The result envelope uses `complete`, `partial`, `timeout`, `cancelled`, or `failed` execution status, plus search exhaustiveness, input coverage, limits, context identity, and provenance completeness. An interrupted search has unknown remaining solutions.

Negation-as-failure is allowed only for predicates whose declared inputs are complete at the selected scope/revision and whose subgoal search has completed under the supported profile. A subgoal timeout, pruning operation, or incomplete relation cannot make negation succeed. The first profile may simply reject negative goals until this behavior is demonstrated. An exhaustive empty solution set is a statement about the contracted goal and snapshot, not universal real-world falsity.

## 7. Certify conditional support, or label a hypothesis

A certifiable solution names every canonical premise and Datalog derivation used, rule IDs/versions, explicit assumption IDs, temporal parameters, evaluated revision/scope, and the relevant completion witnesses. Each supplied proof's premises must be complete even if enumerating all independent proofs is budgeted. Shared ancestry is deduplicated and independent supports are not collapsed.

If an engine yields a binding without adequate support instrumentation, it can be returned only as a clearly uncertified hypothesis and cannot enter the supported-assertion acceptance path. A supported conclusion remains conditional on source assertions and rules. Instrumentation does not turn an LLM-extracted premise into independently verified truth.

Source-byte availability is distinct from premise eligibility. A policy-retained assertion/provenance envelope may support a conditional result after its source bytes are pruned; the explanation marks those bytes unavailable and does not reconstruct quotations. Assertion retraction removes the affected support, while explicit forget suppresses targeted evidence and forbidden semantic copies and invalidates affected in-flight results.

## 8. Make plans and mutations explicit proposals

A plan result is a typed sequence of proposed actions with parameters, preconditions, assumptions, expected effects, evidence, and unresolved questions. Search does not run tools or apply effects. A fact-change result is similarly a proposed ordinary workspace operation.

Acceptance passes through the agent-memory API and coordinator using the proposal revision, expected base workspace revision, idempotency key, and current eligibility checks. Plan preconditions are re-evaluated against the current accepted context before any separate execution authorization; a stale plan is rejected or explicitly regenerated. This change supplies no automatic external-action executor.

## 9. Forbid automatic cross-engine feedback

Datalog never invokes Prolog, and Prolog receives only preselected immutable Datalog results. Prolog outputs cannot mutate either engine's active facts or trigger an automatic projection/query/acceptance cycle. An explicit accepted proposal can create a later canonical revision; the resulting authored/accepted state is handled by ordinary projection rules and retains its origin. That revision boundary is not an implicit recursive dependency between the engines.

# Risks / Trade-offs

- Some engines may not expose the necessary proof information or interruption behavior. Uncertified hypotheses and a smaller profile are valid outcomes; unsupported guarantees are not.
- Process isolation costs startup and serialization time. Correct cancellation and workspace responsiveness take priority until a faster equivalent is demonstrated.
- Prolog's operational behavior can affect completeness. Profile validation must account for pruning, meta-calls, nontermination, and non-ground negation rather than equate successful evaluation with exhaustive search.
- Provenance across selected Datalog results requires transitive support references, not merely the name of a derived predicate.
- Hypotheses and plans are easy for callers to mistake for accepted facts or executable commands. API and UI types must keep the distinction visible.
- Cross-spec contract: proposal acceptance and execution authorization are separate; retention barriers invalidate in-flight proofs, and API JSON mapping must preserve finite typed terms without lossy ID conversion.

# Migration Plan

There is no existing runtime data to migrate. Ship capability discovery with the feature disabled. Run the engine evaluation and select or reject a minimal positive-query profile. Add hypothetical and plan outputs only after provenance and acceptance gates pass; add negative reasoning only after coverage and completion gates pass. Engine/profile upgrades invalidate cached results and require revalidation of unaccepted proposals. Rollback disables the adapter and rebuilds its disposable input images; accepted workspace revisions remain readable without Prolog installed.
