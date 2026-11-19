# Context

Lattice `661499d` qualified an opt-in pure interaction-net worker profile on its existing `bounded_process` route against the published Noble `2677ec88ddb1600d42bbea8d14409c45e39edc95` (`docs/pure-inet-worker-profile.md`, change `qualify-pure-inet-worker-profile`). A complete evaluation publishes `lattice.pure-inet-result.v1` with `evaluation: "complete"`, `authoritative: true`, a canonical decimal `result`, and a `binding` object naming the program, inputs, producer revision, net contract and rule table, plus an optional opaque `consumer_binding` (64 lowercase hexadecimal digits) copied from the invocation arguments. Lattice's own `admit_for_consumer` only compares that string; `r[lattice.pure_inet_profile.ownership]` leaves the binding, its meaning and every later check to the consumer. Its task 3.5 stays open until Mneme binds snapshot, schema, authorization and erasure generations and rejects stale use.

Mneme already has every fact the binding needs. The store exposes the genesis revision (workspace identity), the committed revision and the eligibility generation, read together by `Workspace::status`; every erasure barrier, including a retention forget, advances that generation. A local API session carries a principal and an exact scope set. Recall caches are keyed by revision, scope, authorization and eligibility generation for the same reason.

# Goals / Non-Goals

## Goals

- Bind a request to Mneme's snapshot, schema, authorization and erasure state and to the exact computation, with a BLAKE3 identity Lattice carries unchanged.
- Refuse an otherwise valid result once any of those bindings is superseded, naming each one.
- Refuse diagnostics, crossed or substituted computations, non-canonical results and results that disagree with an independent oracle.

## Non-Goals

- Enabling a backend, calling the adapter from recall, ranking or memory operations, or revisiting the `inet-compute` NO-GO.
- Running Lattice or Noble from Mneme, scheduling, retries, caching or replay of results.
- Retaining computation artifacts; the record holds identities and two features, not memory content.
- Changing the private engine or its pin.

# Decisions

## 1. A functional core with a thin shell

`consumer::decision::admit(record, document, current)` is a pure decision. The shell, `consumer::workspace`, reads the workspace (`status`, `genesis_revision`, `snapshot_at` pinned to the observed generation) and the caller's authorization, and calls it. `workspace::prepare` reads revision, generation and records as one pinned snapshot, so a barrier that advances in between fails the read instead of mixing states. Fixed identifiers live in `consumer::contract` and the record and its identity in `consumer::request`, so each public surface stays small. The `inet` module's own public surface stays the same size: the measurement's internal score-source constant, which nothing outside the module names, becomes private.

## 2. What each binding means

| Binding | Bound value | Superseded when |
| --- | --- | --- |
| Snapshot | genesis revision and committed revision | the current committed revision differs (a different genesis is `foreign-workspace`) |
| Schema | `mneme.inet-snapshot-features/1` and `lattice.pure-inet-result.v1` | this build applies a different feature or result schema |
| Authorization | principal and exact sorted scope set | the principal or scope set differs, narrowed or widened |
| Erasure | eligibility generation | any barrier advanced it |

Equality is deliberately conservative. A newer revision may not have changed the features, but proving that would need dependency tracking this experiment does not build; the result is recomputed instead, which is Lattice's fresh-recomputation path.

## 3. Identity

`consumer_binding = BLAKE3-derive-key("mneme.inet-consumer-binding.v1", compact JSON {"bindings", "computation"})`, in declared field order, 64 lowercase hex: exactly Lattice's identity form. The checked-in record fixture's identity was derived independently with `b3sum --derive-key` and the test compares both.

## 4. Order of checks

Record format, version and identity first (`corrupt-record`); then the document: schema (`unsupported-result-schema`), required types (`malformed-document`), complete and authoritative with a result (`not-authoritative`), the consumer binding (`foreign-binding`), the program, inputs, producer, contract and rule table (`crossed-computation`), a canonical decimal string result (`non-canonical-result`) equal to the `i128` oracle (`incorrect-result`); then the workspace (`foreign-workspace`) and finally the four bindings (`superseded`, listing snapshot, schema, authorization, erasure in that order). `superseded` therefore always means an otherwise valid result. An unreadable state is `state-unavailable` and admits nothing. A `Refusal` serializes as its reason: a unit reason as its kebab-case name, `{"crossed-computation": "<lattice binding field>"}` and `{"superseded": [...]}`.

## 5. Features

`x` counts the snapshot's records in authorized scopes and `y` the source revisions among them. Out-of-scope records never reach extraction. A feature above `1_000_000` is refused, never clamped, so the frozen score cannot wrap.

## 6. Lattice-facing artifacts

The program artifact is `contract::SCORE_PROGRAM`, byte-identical to `fixtures/inet/score.ngraph` and inside Lattice's canonical subset; the input artifact is Noble's `noble-ngraph-vectors/0` with one row. `BindingRecord::lattice_arguments(&Invocation)` returns the exact `arguments.json` object with the profile ceilings.

## 7. Fixtures

`fixtures/inet/consumer/` holds a binding record and two documents. The documents follow the field set of Lattice `661499d` `src/inet/worker/document.rs` (`build`) for a complete and an exhausted evaluation; their invocation, executable, profile, output-contract and graph identities and counters are synthetic, because no Lattice run produced them. The workspace tests build a real scratch workspace, commit, advance a barrier and forget a source through the retention engine.

# Risks / Trade-offs

- Admission is a point-in-time check. A caller must use the admitted score under the state it was checked against; a barrier that lands after admission is caught by the next admission, not retroactively.
- The schema binding is this build's declared schemas. Schema supersession is therefore exercised by admitting under a successor schema, which models an upgraded Mneme reading an older record.
- Mneme does not check the producer's graph identity, counters or semantic interaction count; those are Lattice's qualification.

# Migration Plan

None. The module is additive and optional; removing it leaves the baseline intact.
