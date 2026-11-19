# Optional interaction-net computation

Status: concluded, **NO-GO** (2026-11-16). [Mneme #5](https://github.com/OnixResearch/mneme/issues/5) asked whether a small pure integer score over memory candidates should run on an interaction-net backend. The measurement in [benchmarks.md](benchmarks.md#optional-interaction-net-experiment-2026-11-16) found Noble's net exact but slower than Noble's own packed evaluator on the same rows, and far slower than direct Rust. No backend is enabled; recall, ranking and memory operations never call the adapter.

## Scope

[plan.json](plan.json) is the required implementation inventory. [experiments.json](experiments.json) separately registers `add-optional-inet-compute` and `add-inet-result-admission` with `completionScope: optional`; they add no required obligation and no required change depends on them.

The adapter, `mneme_eval::inet`, and the command `mneme eval inet` live in the application. Noble runs as a separate pinned process; the private [mneme-core engine](https://github.com/OnixResearch/mneme-core) and its pin are unchanged. The consumer check for Lattice results, `mneme_eval::inet::consumer`, is described [below](#consumer-admission-of-lattice-results).

## What was measured

- One frozen score, `7*x + 3*y` over features in `0..=1_000_000`, and its Noble-extracted graph ([`fixtures/inet/`](../fixtures/inet/request.json)).
- Noble source `62bc01091fea653e2f9e6df7572e7989944c71c6`, contract `ngraph-net-i64/3`, run from its exact `/nix/store` path after a path and digest check.
- Direct Rust, Noble's packed evaluator and Noble's net on 4, 256 and 8,192 identical rows, each result checked against an independent `i128` oracle.
- Full-width controls whose sums, differences and products overflow, and the pair `2^53`, `2^53 + 1`, on both Noble evaluators.
- Failure probes at the Noble process boundary and at the adapter's own admission, each with its own outcome.

## Upstream context

[Noble #37](https://github.com/OnixResearch/noble-lang/issues/37) delivered the bounded, checked I64 net and recorded its own NO-GO for runtime adoption. [Noble #124](https://github.com/OnixResearch/noble-lang/issues/124) proved the revision-3 model; its recorded boundary makes no claim about the Rust runtime. The formal-reference binding is the `inets` revision Noble vendors, [`98bbb01070664e4462a35efa5d62de6f27143572`](https://github.com/OnixResearch/inets/tree/98bbb01070664e4462a35efa5d62de6f27143572). Finite controls do not prove a universal graph-to-net correspondence.

## Consumer admission of Lattice results

[Lattice #14](https://github.com/OnixResearch/lattice/issues/14) qualified an opt-in pure-net worker profile on Lattice's bounded process route against Noble `2677ec88ddb1600d42bbea8d14409c45e39edc95` (Lattice `661499d`, `docs/pure-inet-worker-profile.md`). Its result document, `lattice.pure-inet-result.v1`, echoes an opaque `consumer_binding` that Mneme owns. `mneme_eval::inet::consumer` binds a request to Mneme's state and refuses a returned result once that state is superseded ([OpenSpec change](../openspec/changes/archive/2026-11-19-add-inet-result-admission/proposal.md)).

- `workspace::prepare(&Workspace, &Authorization)` reads one pinned snapshot and returns a `request::BindingRecord` (`mneme.inet-consumer-binding` version 1) with the program artifact (`contract::SCORE_PROGRAM`, byte-identical to `fixtures/inet/score.ngraph`) and a one-row `noble-ngraph-vectors/0` input artifact. Features count authorized records (`x`) and the source revisions among them (`y`); other scopes never reach extraction.
- The record binds the workspace genesis and committed revision (snapshot), `mneme.inet-snapshot-features/1` and `lattice.pure-inet-result.v1` (schema), the principal and exact scope set (authorization), and the eligibility generation (erasure), plus the program and input BLAKE3 identities and lengths, both features, and the producer revision, `ngraph-net-i64/3` and `noble-net-i64-rules/3`.
- `consumer_binding` is BLAKE3 in key-derivation mode with context `mneme.inet-consumer-binding.v1` over the compact JSON `{"bindings", "computation"}`: 64 lowercase hex digits, Lattice's identity form. `BindingRecord::lattice_arguments(&Invocation)` returns the exact Lattice `arguments.json` object with the profile ceilings.
- `workspace::admit_current(&Workspace, &Authorization, &BindingRecord, &document)` returns the exact score or a typed `decision::Refusal`, which serializes as its stable reason. Record and document validity are checked first (`corrupt-record`, `unsupported-result-schema`, `malformed-document`, `not-authoritative`, `foreign-binding`, `{"crossed-computation": "<binding field>"}`, `non-canonical-result`, `incorrect-result` against the `i128` oracle); then `foreign-workspace`; then `{"superseded": [...]}` naming every stale binding in `snapshot`, `schema`, `authorization`, `erasure` order. An unreadable state is `state-unavailable`.

The tests in `crates/mneme-eval/src/inet/consumer/tests.rs` accept a bound result on a real scratch workspace and then refuse it after a new commit, a successor feature schema, a narrowed or widened scope set, an eligibility barrier and a retention forget. The documents in [`fixtures/inet/consumer/`](../fixtures/inet/consumer/lattice-result-complete.json) follow the field set Lattice `661499d` publishes; their invocation, executable, profile, graph and counter values are synthetic, because no Lattice run produced them.

Non-claims: no Lattice or Noble run was made from Mneme, no backend is enabled, and nothing in recall, ranking or memory calls the check. Admission is a point-in-time decision: a barrier that lands after admission is caught by the next admission, not retroactively. Mneme does not check the producer's graph identity, counters or interaction count.

## Not built

After the NO-GO, nothing integrates a backend: there is no fallback, result cache, replay or computation-artifact retention, and the consumer check above is called by no product path. A future proposal would need a new measured case, on a real Mneme workload, before revisiting this.

The [OpenSpec change](../openspec/changes/archive/2026-11-16-add-optional-inet-compute/proposal.md) records the scope, design, requirements and tasks.
