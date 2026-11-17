# Why

Mneme issue [#5](https://github.com/OnixResearch/mneme/issues/5) asked whether a small pure integer computation over memory candidates should run on an interaction-net backend. Noble now has an executable revision-3 I64 net ([Noble #37](https://github.com/OnixResearch/noble-lang/issues/37), whose own source decision is NO-GO for runtime adoption). Mneme needs its own measured answer on its own frozen score before any backend could be adopted, and it must not let an experiment change required work or product behavior.

# What Changes

- Add an opt-in measurement adapter, `mneme_eval::inet`, and the command `mneme eval inet`.
- Freeze one synthetic score, `7*x + 3*y` over `0..=1_000_000`, its Noble-extracted graph and a pinned Noble executable in `fixtures/inet/`.
- Run identical rows through direct Rust, Noble's packed evaluator and Noble's net; check every result against an independent `i128` oracle; run full-width controls on both Noble evaluators and failure probes at the process and host-admission boundaries.
- Record the costs and the adoption decision. The decision is NO-GO: no backend is enabled, and recall, ranking and memory operations never call the adapter.

# Capabilities

## New Capabilities

- `inet-compute`: an optional, measurement-only comparison of Noble's interaction net with its packed evaluator and direct Rust, ending in a recorded adoption decision.

## Modified Capabilities

None. Required baseline contracts, owners and gates are unchanged.

# Impact

The adapter lives in the application's `mneme-eval` crate and runs the pinned Noble executable as a separate process; the private engine and its pin are unchanged. The experiment is registered in [the optional inventory](../../../../docs/experiments.json) and stays outside required completion. Its report and decision are in [`docs/benchmarks.md`](../../../../docs/benchmarks.md).

# Dependencies

- `add-memory-evaluation`: the adapter is an `mneme eval` command in the evaluation crate. It uses no recall, retention or agent API path.
- Noble source `62bc01091fea653e2f9e6df7572e7989944c71c6` and its revision-3 net contract `ngraph-net-i64/3`.
- No Mneme capability depends on this experiment.
