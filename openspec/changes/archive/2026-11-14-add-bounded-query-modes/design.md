# Bounded query mode design

## Contract and authority

The public query operation is `reason.query` on the existing version-1 shared
agent API. It accepts a declared mode and a typed goal/rule program. The service
supplies the authenticated actor, authorized session, one committed
revision/scope, current eligibility generation, immutable input image, enabled
profile, and worker control. The caller cannot select an engine, image digest,
rule order identity, process environment, or authorization context.

`mneme memory prove --mode` command constructs the same `ApiCommand` and
calls the same `ApiService`; callers may mark a named goal variable with
repeated `--local VARIABLE` flags, while unmarked goal variables remain
outputs. MCP callers use the generic `mneme_command` with
the same tagged `reason.query` document; there is no second Prolog endpoint.
Ordinary memory commands continue to work when Prolog is disabled. Capability
discovery names all four modes while reporting that the adapter is unavailable.

Search is read-only. It cannot call Datalog during execution, mutate canonical
facts, install rules, execute tools, or write plans. Returned plan/fact changes
remain proposals. `PlanRegistry` stays the separate acceptance boundary and
must revalidate its current preconditions and evidence as before.

## Mode semantics

- **GroundTest** requires a ground goal. `true` requires a qualifying proof;
  `false` requires complete search and complete input coverage; any incomplete
  image or execution yields `Unknown` rather than an absence proof.
- **FindOne** returns the first binding that satisfies the entire goal. It does
  not stop at a successful intermediate generator, and finding a result does
  not mean the search was exhaustive.
- **Enumerate** retains ordered derivation rows. Its cap is on rows, so two
  derivations with the same binding remain two results, but neither is counted
  as additional independent evidence.
- **Collect** preserves first-occurrence order while deduplicating exact output
  binding tuples. Duplicate rows do not spend the unique-binding cap. An
  exactly-full result is exhaustive only when the worker reports exhaustion;
  another row beyond the cap makes the result partial.

Goal variables are declared exactly once as `Output` or `Local`; only output
variables are serialized. Ground-test goals and assumptions remain ground.
Rule variables have separate clause scope, must be valid named variables, and
must satisfy the existing range/repetition checks. The worker refuses an
unbound candidate before emitting a response row.

## Protocol and update behavior

The host derives a version-1 protocol identity from the full request, profile,
ordered rule manifest, input row order, and immutable image. The worker header,
every binding row, and terminal observation carry the request digest; the
header also carries each component digest and the selected mode. A response is
admitted only when all frames match the host-derived identity, variables match
the declared output map, values parse losslessly into finite typed terms, and
the terminal observation is valid for the mode. A crossed request or missing
header cannot contribute even a partial answer.

`GroundTest`, `FindOne`, `Enumerate`, and `Collect` have distinct typed result
records, but share the same top-level status, completion, exhaustiveness,
coverage, limits, context, certification, and identity fields. A typed API
response does not stringify Preserves values or recompute identities in the
transport.

The Scryer process starts from a generated program and one frozen image. The
worker has a cleared environment, temporary working directory, fresh process
group, and nonblocking stdout/stderr pipes. The host drains both pipes while
the process runs, retaining at most their combined output budget. Enumeration
counts complete rows; collection counts distinct canonical row frames. Wall
time and output bounds continue to constrain duplicate-heavy collection.
Cancellation is checked before process completion; an observed child exit is
handled before deadline checks; while the worker still runs, timeout precedes
output/solution-limit checks. Termination signals and reaps the process group
before returning; each request is disposable and cannot reuse worker state.

The profile advertises time, output, solution, rule-count, and finite-term
bounds only. No memory limit is claimed or advertised. Scryer output is never
treated as a proof certificate; every answer remains uncertified until host
proof instrumentation exists.

## Alternatives

- Plain text `Name=Term` rows without request-bound framing were rejected:
  request/profile/rule/image/order identity and terminal truth would be
  caller-unverifiable.
- Treating `FindOne` as a cut at the first generator was rejected because it
  can hide a later candidate satisfying a subsequent eligibility condition.
- Counting duplicate derivations against `Collect`'s result cap was rejected;
  it would make the cap depend on derivation multiplicity rather than the
  advertised unique binding set.
- Adding a separate MCP Prolog tool or bypassing `ApiService` was rejected
  because it would create another authorization and result-mapping boundary.
- Advertising an unenforced memory/work limit was rejected. The current worker
  exposes only bounds actually enforced by its process and response path.
