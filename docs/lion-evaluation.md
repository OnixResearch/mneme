# Lion evaluation candidate

Reviewed 2026-11-10. Source snapshot:
[`65ae02dd5bb0101dc3cfc191cd37e62fc0d0f3ab`](https://github.com/andrueandersoncs/lion/tree/65ae02dd5bb0101dc3cfc191cd37e62fc0d0f3ab).
Diagnostic probes used `@lionlang/core@0.3.0`, `effect@4.1.2`, and Node.js
`24.22.1`. These are observations of upstream Lion, not verification of a Mneme
adapter. The subsequent Rust implementation requirement makes Lion a semantics
and editor reference; its JavaScript runtime is not selected as a dependency.

## Proposed role

Lion combines a JSON Lisp with relations, facts, recursive rules, queries,
stratified negation, retraction, and `why` explanations. Its structured programs
are promising inputs for agent-generated queries and visual rule editing.
The logic implementation evaluates bottom-up using semi-naive computation.
See the [logic guide][guide] and [engine source][database].

Evaluate a Rust-compatible engine or native rule profile against the existing
[Datalog adapter contract](../openspec/changes/add-datalog-views/specs/datalog-views/spec.md),
using Lion's documented semantics and observed cases below as reference inputs.
Preserves remains the proposed canonical record format, AsciiDoc owns authored
prose, and the Rust workspace core owns revisions, evidence, scope and retention.
The earlier JavaScript worker/process proposal is superseded by the Rust product
requirement. Canonical mutations always use Mneme's validated coordinator.

## Observed boundaries

**Storage and updates.** `LogicDatabase` uses in-memory maps. The evaluator creates
an empty database per run unless a caller supplies one. Fact/rule mutations clear
the cached derived model, and the next query recomputes from base facts. Semi-naive
evaluation operates within that computation; it does not establish durable
incremental maintenance across workspace edits. [Database][database] · [Run API][run]

**Support and explanations.** The engine retains the first derivation for each
derived tuple. `why` therefore supplies an explanatory proof, not an exhaustive
inventory of independent supports. A Mneme adapter must distinguish completeness
of each supplied proof from enumeration of alternatives and preserve source
assertion IDs, rule versions, ancestry and unavailable-evidence states. Full
recomputation can preserve a conclusion after one support is removed, as the
probe below demonstrated. [Derivation implementation][database]

**Absence and types.** Negation establishes absence within loaded relations;
Mneme must supply the declared-complete extent, scope and revision. Top-k recall
cannot establish that extent. Facts must be ground JSON values. Equality binds a
direct variable from an evaluable side or compares values; nested logic variables
inside arrays/records are rejected. Deferred arithmetic computes after inputs are
bound, rather than solving arbitrary constraints backwards. Preserves symbols,
bytes, large integers, sets and non-string-keyed dictionaries need explicit
supported projections or conversion errors. [Compiler][compile] · [Engine][database]

**Programs versus data.** Arrays execute as expressions; strings resolve against
environment bindings, and unbound `?name` strings become logic variables. Host
functions can be supplied by the embedding application. Memory payloads must
therefore enter through explicit data mappings, not unrestricted `eval`. Register
versioned rule profiles with a capability allowlist and no ambient host effects.
[Expression and interoperability guide][guide]

## Recursion guard and diagnostic probes

The documented termination restriction rejects a deferred computation directly
in a recursive rule head. At the reviewed revision, the check does not reject
the equivalent computed value introduced through a body equality:

```json
["rule",
  ["grow", "?next"],
  ["grow", "?s"],
  ["=", "?next", ["string/concat", "?s", "a"]]
]
```

The [program check][database] and [binding compiler][compile] explain this gap.
Separate child processes ran the probes with a 128 MiB JavaScript heap limit,
explicit wall-clock timeouts, and only the required pure string/number functions
in the Lion environment. No filesystem or network capabilities were supplied.

| Probe | Observed outcome |
| --- | --- |
| Direct computed recursive head | Rejected with the intended `LogicError` |
| Body equality above, with a length-less-than-five filter | Accepted; derived `a`, `aa`, `aaa`, `aaaa`, `aaaaa` |
| Body equality without that filter | Rule registration accepted; query exceeded 1,500 ms and was terminated with `ETIMEDOUT` / `SIGKILL` |
| Two independent supports, then retract the first | Conclusion remained true; `why` changed from source A's single proof to source B's single proof |

The timeout is not a proof of infinite execution. The accepted finite probe does
establish that value-generating recursion passes the current restriction. Preserve
host-enforced bounds and turn these diagnostic cases into reproducible conformance
fixtures before enabling an adapter. The full upstream suite and a Mneme integration
were not run in this investigation.

## Fold Map and execution isolation

Fold Map preserves canonical JSON text with revisioned graph, outline, inspector
and result views. It is a useful candidate for a rule/program workbench. Its graph
describes program structure, and its structural JSON paths are not Mneme's durable
entity identities. Its JSON editing machinery also does not establish lossless
AsciiDoc or Preserves editing. [Editor documentation][editor]

The website examples terminate their evaluation worker after 1.5 seconds. The
reviewed Fold Map path calls `Effect.runPromise(run(...))` directly; its analysis
and layout workers do not establish equivalent evaluation containment. Neither
surface substitutes for Mneme's own bounded adapter contract.
[Website worker lifecycle][playground] · [Editor evaluation][editor-run]

## Pilot exit evidence

1. Load one authorized snapshot and recheck current erasure/access generations
   before publishing results.
2. Verify supported Preserves mappings, quoting, equality and rejection behavior.
3. Exercise complete and incomplete negative queries without inventing absence.
4. Track source/rule identities and independent supports through retraction and
   explicit forget, including cached and in-flight results.
5. Enforce time, memory, work and output limits; regress computed-value recursion.
6. Compare Rust-compatible candidates under the same fixtures, including a native
   Lion-inspired profile if justified, and record the selected profile, limitations
   and licensing/dependency boundaries before adoption.

[guide]: https://github.com/andrueandersoncs/lion/blob/65ae02dd5bb0101dc3cfc191cd37e62fc0d0f3ab/README.md#logic
[database]: https://github.com/andrueandersoncs/lion/blob/65ae02dd5bb0101dc3cfc191cd37e62fc0d0f3ab/packages/core/src/logic/database.ts
[run]: https://github.com/andrueandersoncs/lion/blob/65ae02dd5bb0101dc3cfc191cd37e62fc0d0f3ab/packages/core/src/evaluation/evaluate.ts
[compile]: https://github.com/andrueandersoncs/lion/blob/65ae02dd5bb0101dc3cfc191cd37e62fc0d0f3ab/packages/core/src/logic/compile.ts
[editor]: https://github.com/andrueandersoncs/lion/blob/65ae02dd5bb0101dc3cfc191cd37e62fc0d0f3ab/packages/repl/README.md
[playground]: https://github.com/andrueandersoncs/lion/blob/65ae02dd5bb0101dc3cfc191cd37e62fc0d0f3ab/docs/playground.js
[editor-run]: https://github.com/andrueandersoncs/lion/blob/65ae02dd5bb0101dc3cfc191cd37e62fc0d0f3ab/packages/repl/src/editor/use-editor.ts
