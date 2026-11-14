# Prolog engine evaluation

Status: 2026-11-13. This records the engine-choice decision and what the
implemented adapter does and does not provide. It is not a benchmark result.
Prolog support is optional and, since 2026-11-14, on by default in the Nix
package: the dev shell exports `MNEME_SCRYER_PROLOG` for the pinned Scryer
0.10.0, and the packaged `mneme` wrapper sets it to that engine unless the
caller already set it. An empty value turns reasoning off, and `mneme memory prove` refuses to run
without an engine instead of guessing one. The default exists because this
profile passed the conformance gates below; the `cli-reasoning` flake check
runs the installed CLI without the variable and with it empty.

## Candidates

Built from the repository's pinned nixpkgs:

```sh
nix build --no-link nixpkgs#scryer-prolog   # 0.10.0
nix build --no-link nixpkgs#swi-prolog      # 10.0.2
node scripts/prolog-engine-conformance.mjs \
  /nix/store/...-scryer-prolog-0.10.0/bin/scryer-prolog \
  /nix/store/...-swi-prolog-10.0.2/bin/swipl
```

The conformance script runs the same four probes against each engine with a
host-enforced process timeout and no persistent state.

| Probe | Scryer 0.10.0 | SWI 10.0.2 | Contract implication |
| --- | --- | --- | --- |
| Bounded positive query (`member/2`) | `a b c`, exit 0 | `a b c`, exit 0 | Both support finite positive enumeration. |
| Nontermination (`repeat, fail`) | SIGTERM at host deadline | SIGTERM at host deadline | Both are containable only through a process boundary; reset is host-owned. |
| Cyclic term (`X = f(X)`) | reports `cyclic` | reports `cyclic` | The host codec must reject cyclic/rational terms; engine output alone is not finite. |
| Provenance (`clause/2`) | `a-true`, `b-true` | `a-true`, `b-true` | Clause bodies are visible, but neither provides a complete inference/assumption certificate. |
| Effect surface | General-purpose engine | General-purpose engine | Host allowlists, not the engine, must exclude file/process/network/dynamic effects. |
| Deployment | 10.1 MiB unpacked | 34.5 MiB plus runtime deps | Both are deployable from the pinned cache; Scryer has the smaller initial surface. |

## Decision

Select **Scryer Prolog 0.10.0** for the first optional profile:

- positive, allowlisted goals and rules only;
- finite typed terms with a host codec that rejects cyclic, oversized, and
  unsupported values;
- host-owned process isolation, wall-clock/output/solution limits, and reset;
- requests use one pinned revision/scope/barrier context and preloaded Datalog
  inputs; no Datalog/Prolog callbacks;
- no negation, aggregation, dynamic mutation, meta-call, or effectful builtins;
- engine results remain **uncertified hypotheses** until host-side proof
  instrumentation is implemented. They cannot enter the supported-assertion
  acceptance path.

SWI 10.0.2 remains a comparison candidate but is not selected for the initial
profile: its larger built-in surface and optional tabling features require
separate conformance proof, which this evaluation did not establish.

Neither engine supplies the complete premise certificate required for supported
solutions, and both can construct cyclic terms. Those are explicit adapter
obligations, not properties granted by the engine. The engine-neutral types,
allowlists, worker isolation and proof/fallback fixtures are implemented, which
is what makes the profile usable; the certification gap is not closed, so every
solution stays uncertified.

## Engine-neutral contract

`mneme-prolog` defines the disabled-by-default capability metadata and the
engine-neutral request/result/proposal boundary:

- advertised profile identity, engine version/source revision, feature set,
  limits, and finite-term profile;
- positive goals, allowlisted rules, request-local assumptions, and explicit
  limits;
- status, exhaustiveness, input coverage, consumed limits, exact search context,
  premise availability, certification state, and assumptions;
- reviewable plan and fact-change proposals that search never executes;
- errors for unavailable capabilities, unadvertised features, invalid terms, and
  exceeded limits.

The capability metadata still starts disabled: a request that names a feature the
profile does not advertise is refused before a process starts. The product
entry point is `mneme_prolog::run_query(engine, metadata, image,
request, control, limits)`. It refuses a mismatched image or profile, derives a
protocol identity before starting the worker, and admits no binding until the
request-bound header and terminal observation have both been validated. The
output is not plain `Name=Term` text: each header, binding row, and terminal
frame is bound to a digest of the request, profile, ordered rule manifest,
input order, and immutable image. The result uses
`ExecutionStatus::{Complete, Partial, Timeout, Cancelled, Failed}`; only a
validated exhausted terminal observation proves exhaustive search. `mneme
memory prove` and the shared `reason.query` API operation use this same path.

## Explicit query modes and bindings

`QueryMode` is explicit in the engine-neutral request and API/CLI contract:

| Mode | Search meaning | Result / completion rule |
| --- | --- | --- |
| `GroundTest` | Test one ground goal. | `true` is established only after a qualifying derivation; `false` is reported only after complete, uncapped search over complete input; otherwise the truth value is unknown. |
| `FindOne` | Search the complete goal, including every body literal, for one qualifying binding. | Return the first qualifying solution, not the first partial join. Finding one stops normally but does not prove enumeration exhaustive. |
| `Enumerate` | Return ordered qualifying bindings, retaining derivations as distinct rows. | The solution limit applies to derivation rows. A terminal exhausted frame at exactly the limit is complete; evidence beyond the limit makes the result partial. |
| `Collect` | Return a bounded ordered set of distinct bindings. | Exact duplicate binding tuples are collapsed before the unique-binding cap and never count as independent evidence. A terminal exhausted frame at exactly the cap is complete; an additional distinct binding makes it partial. |

Goal variables are named and declared in the request as either `Output` or
`Local`. Every goal variable must have exactly one declaration; declarations
unused by the goal, duplicate declarations, invalid names, and anonymous or
undeclared variables are refused. Local variables participate in joins and
rule evaluation but never appear in binding readback. Rule variables are
validated in their own scope: head variables must be grounded by the body,
and repeated occurrences are required to avoid unbound output. Assumptions
remain ground. The groundness check occurs before printing each row, so an
engine's partially instantiated value cannot become a binding.

Each response carries mode, execution status, operation-completed state,
exhaustiveness, input coverage, consumed limits, pinned context, certification,
and protocol identity. The four typed result records are
`prolog-ground-test-result`, `prolog-find-one-result`,
`prolog-enumerate-result`, and `prolog-collect-result`; their finite term values
are encoded losslessly by the shared API rather than converted through JSON
strings. `reason.query` receives scope and the typed mode/query from its caller;
the API service supplies actor, authorized session, committed revision, image,
profile, and worker control. Querying does not alter canonical state or
`PlanRegistry` acceptance.

`mneme memory prove --mode` accepts `ground-test`, `find-one`, `enumerate`, or
`collect`. Goal variables are output bindings by default; repeat
`--local VARIABLE` to use a declared variable in the goal while excluding it
from readback. Duplicate or undeclared local names are refused. The command
uses the same `ApiCommand::ReasonQuery` service operation as the typed API and
MCP caller. Only the CLI configures an engine: the packaged default supplies the
pinned Scryer, while the agent API and MCP server report reasoning as
unavailable. No mode falls back to another engine or an ordinary memory query.

## Allowlist and finite-term profile

The initial contract advertises an explicit predicate allowlist. Goals, rule
heads, and rule-body atoms outside that set fail with `DisallowedPredicate`;
file, process, network, consult/load, dynamic mutation, meta-call, and flag
predicates are explicitly forbidden. Ground input and assumptions use the
finite typed `Term` subset: cyclic/rational terms and references outside the
profile are not representable, and depth/collection rules are checked. Named
variables are permitted only in goals and rules, where they must satisfy the
request declaration and rule-safety checks described above.
`CapabilityMetadata::validate` also refuses an allow-list entry that is not a
safe atom (for example one containing a hyphen) or that names a forbidden or
reserved predicate. Encoding and solution serialization enforce an output-byte
budget. These checks are host-side and do not claim that the engine is
sandboxed.

## Bounded worker

`mneme_prolog::process::run_worker` runs each request in a fresh external process
with a temporary script, nonblocking stdout and stderr pipes, a cleared
environment with an empty `PATH`, and its own process group. The host drains
both pipes during execution, retaining at most the combined output-byte budget;
excess output terminates the worker before an unbounded capture can accumulate.
The production loop counts complete derivation frames for `Enumerate`, and
distinct canonical binding frames for `Collect`; duplicate derivations do not
spend the collection cap. Cancellation is checked before worker completion;
observed child exit is handled before the deadline, and timeout is checked
before output and solution limits. On cancellation, timeout, or a live-worker
limit breach, the host signals the process group and reaps the child before
returning; reset discards
the process and temporary directory. The group is signalled with one `kill`
system call rather than through a shell, so stopping a worker does not depend on
what the host's `/bin/sh` provides; a signal the kernel refuses is named in the
outcome reason. Outcomes distinguish complete, partial (output/solution
budget), timeout, cancelled, and failed; timeout leaves ordinary workspace
operations available.

The worker trusts nothing from the request: it builds the input image itself from
the relations in `snapshot::InputImage` (`assertion/3` and `relation/2`, whose
names are fixed constants) and refuses an image whose digest does not match
`request.image_digest`.

## Conditional support and assumptions

`Solution` carries exact premises with ancestry roots, source availability,
assumptions, and certification state. `independent_support_count` deduplicates
repeated summaries by root. Certified solutions require non-empty premises with
complete ancestry and no hypothetical assumptions; any request-local assumption
keeps the solution uncertified. Pruned sources with a quote span are rejected;
pruned claim envelopes without a quote are disclosed through
`unavailable_premises`. Missing instrumentation must use an explicit
uncertified reason, and `validate_for_request` rechecks result context and
assumption declarations.

## Negative reasoning and aggregation

The initial profile does not advertise `guarded-negation` or `aggregation`;
metadata validation rejects either feature and requests for them return
`UnsupportedFeature`. `evaluate_negative_guard` is the contract for a profile
that does: a negative conclusion is `Established` only when the input relation
is complete, the subgoal search completed and was ground, no pruned source bytes
were needed, and limits were not exhausted. Timeout, incomplete relations,
non-ground goals, pruned searches, or budget exhaustion always yield `Unknown`.
With the current profile the guard can only return `Unknown`.

## Plan acceptance

`PlanProposal` carries its base revision, scope, actions, preconditions,
assumptions, evidence, and expected effects. `PlanRegistry::accept` is a separate
compare-and-swap command that rechecks plan revision, base, preconditions, source
digests, forgotten evidence, pruned quotation requirements, and idempotency. It
records only an acceptance decision; no action is executed and no canonical
effect is applied. Repeated acceptance returns the prior outcome. Plan
acceptance is a crate-level command exercised by the crate tests and the
`prolog/proposals` suite; no CLI or API entry point exposes it, and
`proposal.inspect` inspects assertion proposals, not Prolog plans.

## Conformance suites

`prolog/bounds`, `prolog/cancellation`, and `prolog/proposals` exercise the
disabled and enabled boundaries. They cover baseline availability while Prolog
is disabled, predicate/term limits, mixed-revision images, denied cross-engine
callbacks, worker timeout/cancellation without blocking workspace operations,
plan acceptance conflicts and idempotency, transient output not being reinserted,
and rollback leaving canonical records and baseline operations usable.

The suites drive the adapter with a fake engine script, so they prove the
adapter's own contract: allowlists, term encoding, budgets, cancellation and
plan acceptance. The `prolog/bounds` cases that deny a cross-engine callback check
the allowlist, not an engine sandbox. The crate's real-engine tests in
`crates/mneme-prolog/tests/prolog.rs` (for example
`real_engine_worker_status_reflects_the_process`) drive the engine named by
`MNEME_SCRYER_PROLOG` and fail loudly when it is unset rather than passing
without an engine; the dev shell and the `rust-checks` Nix derivation set it.

### Focused real-Scryer smoke commands

Run these from the repository that owns each workspace, inside its pinned
`nix develop` environment. The environment must set
`MNEME_SCRYER_PROLOG` to the pinned Scryer 0.10.0 executable; the tests fail
when that variable is absent, so they cannot silently pass with a fake or
missing engine.

```sh
# /home/brittonr/git/OnixResearch/mneme-core
nix develop --command cargo test --offline \
  -p mneme-prolog --test prolog -- --test-threads=1
nix develop --command cargo test --offline \
  -p mneme-api --test api \
  reason_query_uses_authorized_immutable_api_path_and_serializes_identity -- --exact

# /home/brittonr/git/OnixResearch/mneme, after the parent advances its engine pin
nix develop --command cargo test --locked \
  -p mneme-cli --test cli \
  memory_prove_returns_the_advertised_real_engine_shape_for_every_mode -- --exact
nix develop --command cargo test --locked \
  -p mneme-cli --test cli \
  memory_prove_can_keep_a_local_goal_variable_out_of_readback -- --exact
```

The Prolog integration suite exercises ground truth, qualified `FindOne`,
two exact bindings, `Enumerate`, duplicate-aware `Collect`, exact/capped stop
truth, and finite typed readback against the selected engine. The API test
exercises the authorized immutable-image path against that engine; the CLI
smoke crosses all four modes through the same service. Run the app command only
after the parent updates the app's exact engine revision and lockfiles. These
commands are the hand-off recipe, not evidence that they have been run.

For baseline-red review, apply only
[`baseline-red-collect-cap.patch`](../openspec/changes/archive/2026-11-14-add-bounded-query-modes/baseline-red-collect-cap.patch)
to the clean engine base `a875fbc`, then run the focused worker test. It adds
only a regression test and uses the existing worker fixture helpers. The probe
targets the collection-cap gap: the earlier worker policy assigned
`usize::MAX` as the production solution limit to `Collect`, so a new distinct
binding could not trigger the unique-binding cap while a stream was still
running. If that baseline lacks the mode/API
types, compile failure is not evidence for this specific behavioral regression.
Do not count a failure caused by an unavailable pinned dependency or toolchain
as the expected red result. This is a source-bound regression check, not a
Scryer conformance result.

```sh
# From the engine base after applying the test-only patch above
nix develop --command cargo test --offline \
  -p mneme-prolog --lib \
  process::tests::collect_unique_limit_counts_distinct_bindings_during_production -- --exact
```

## Limits

- Every returned solution is uncertified: the engine supplies no premise
  certificate, so a solution can be inspected and proposed but never treated as a
  supported assertion.
- Guarded negation and aggregation are not in the advertised profile, so a
  negative conclusion remains `Unknown` even when the relation is complete.
- The adapter cannot detect effects a misconfigured engine performs outside the
  allowlist beyond running it in an isolated process group with a cleared
  environment.
