# Optional interaction-net computation

Status: concluded, **NO-GO** (2026-11-16). [Mneme #5](https://github.com/OnixResearch/mneme/issues/5) asked whether a small pure integer score over memory candidates should run on an interaction-net backend. The measurement in [benchmarks.md](benchmarks.md#optional-interaction-net-experiment-2026-11-16) found Noble's net exact but slower than Noble's own packed evaluator on the same rows, and far slower than direct Rust. No backend is enabled; recall, ranking and memory operations never call the adapter.

## Scope

[plan.json](plan.json) is the required implementation inventory. [experiments.json](experiments.json) separately registers `add-optional-inet-compute` with `completionScope: optional`; it adds no required obligation and no required change depends on it.

The adapter, `mneme_eval::inet`, and the command `mneme eval inet` live in the application. Noble runs as a separate pinned process; the private [mneme-core engine](https://github.com/OnixResearch/mneme-core) and its pin are unchanged.

## What was measured

- One frozen score, `7*x + 3*y` over features in `0..=1_000_000`, and its Noble-extracted graph ([`fixtures/inet/`](../fixtures/inet/request.json)).
- Noble source `62bc01091fea653e2f9e6df7572e7989944c71c6`, contract `ngraph-net-i64/3`, run from its exact `/nix/store` path after a path and digest check.
- Direct Rust, Noble's packed evaluator and Noble's net on 4, 256 and 8,192 identical rows, each result checked against an independent `i128` oracle.
- Full-width controls whose sums, differences and products overflow, and the pair `2^53`, `2^53 + 1`, on both Noble evaluators.
- Failure probes at the Noble process boundary and at the adapter's own admission, each with its own outcome.

## Upstream context

[Noble #37](https://github.com/OnixResearch/noble-lang/issues/37) delivered the bounded, checked I64 net and recorded its own NO-GO for runtime adoption. [Noble #124](https://github.com/OnixResearch/noble-lang/issues/124) proved the revision-3 model; its recorded boundary makes no claim about the Rust runtime. The formal-reference binding is the `inets` revision Noble vendors, [`98bbb01070664e4462a35efa5d62de6f27143572`](https://github.com/OnixResearch/inets/tree/98bbb01070664e4462a35efa5d62de6f27143572). Finite controls do not prove a universal graph-to-net correspondence.

## Not built

After the NO-GO, nothing integrates a backend: there is no release-time authorization recheck, fallback, result cache, replay or computation-artifact retention. A future proposal would need a new measured case, on a real Mneme workload, before revisiting this.

The [OpenSpec change](../openspec/changes/archive/2026-11-16-add-optional-inet-compute/proposal.md) records the scope, design, requirements and tasks.
