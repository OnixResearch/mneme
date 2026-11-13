# Prolog engine evaluation

Status: 2026-11-12. This records the engine-choice decision and what the
implemented adapter does and does not provide. It is not a benchmark result.
Prolog support is optional and off unless an engine is configured: the dev shell
exports `MNEME_SCRYER_PROLOG` for the pinned Scryer 0.10.0, and `mneme memory
prove` refuses to run without it instead of choosing a default engine.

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
profile does not advertise is refused before a process starts. The product entry
point is `mneme_prolog::run_query(engine, metadata, image, request, control,
limits)`, which refuses a mismatched input image, starts the worker, parses
`Name=Term,Name=Term` solution lines, and returns
`ExecutionStatus::{Complete, Partial, Timeout, Cancelled, Failed}`; only a run
whose output ends with `mneme_prolog::COMPLETION_MARKER` is exhaustive. A
non-ground answer has no finite binding set: the script reports it on its own
marker line, and `run_query` returns `ExecutionStatus::Failed` with an
explanatory reason instead of a partial solution. `mneme memory prove` calls it.

## Allowlist and finite-term profile

The initial contract advertises an explicit predicate allowlist. Goals, rule
heads, and rule-body atoms outside that set fail with `DisallowedPredicate`;
file, process, network, consult/load, dynamic mutation, meta-call, and flag
predicates are explicitly forbidden. Input terms are the finite typed `Term`
subset: cyclic/rational terms are not representable, variables are invalid input,
and depth/collection/reference rules are checked.
`CapabilityMetadata::validate` also refuses an allow-list entry that is not a
safe atom (for example one containing a hyphen) or that names a forbidden or
reserved predicate. Encoding and solution serialization enforce an output-byte
budget. These checks are host-side and do not claim that the engine is
sandboxed.

## Bounded worker

`mneme_prolog::process::run_worker` runs each request in a fresh external process
with a temporary script and separate stdout/stderr files, a cleared environment
with an empty `PATH`, and its own process group. Host polling enforces wall-clock
and output limits; cooperative cancellation kills and reaps the whole group, and
reset discards the process and temporary directory. The group is signalled with
one `kill` system call rather than through a shell, so stopping a worker does not
depend on what the host's `/bin/sh` provides; a signal the kernel refuses is
named in the outcome reason. Output is read through a
bounded reader. Outcomes distinguish complete, partial (output budget), timeout,
cancelled, and failed; timeout leaves ordinary workspace operations available.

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

## Limits

- Every returned solution is uncertified: the engine supplies no premise
  certificate, so a solution can be inspected and proposed but never treated as a
  supported assertion.
- Guarded negation and aggregation are not in the advertised profile, so a
  negative conclusion remains `Unknown` even when the relation is complete.
- The adapter cannot detect effects a misconfigured engine performs outside the
  allowlist beyond running it in an isolated process group with a cleared
  environment.
