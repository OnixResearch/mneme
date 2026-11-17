# Tasks

The experiment is scoped to a measured adoption decision. Integration into recall, release-time authorization, fallback and computation-artifact retention are not built: the decision is NO-GO, so no backend is enabled.

## 1. Bind the experiment

- [x] 1.1 Register `add-optional-inet-compute` only in `docs/experiments.json` with optional completion scope; required plan, owners and gates are unchanged.
- [x] 1.2 Build Noble `62bc0109` from its flake (`packages.noble`, check phase disabled: its `live_slot_capture_legacy` test stats `$HOME`, which the build sandbox lacks) and bind the executable's path and SHA-256, the revision-3 net contract and its lowering, rule and representation revisions.
- [x] 1.3 Freeze the score `7*x + 3*y` over `0..=1_000_000`, its Noble-extracted graph, the limits, the three workload sizes and the decision rule; commit the request, source and graph as `fixtures/inet/`.

## 2. Build the adapter

- [x] 2.1 Implement the independent `i128` score and modulo-2^64 oracles and the direct Rust arm; tests cover the I64 boundaries and the `2^53` pair.
- [x] 2.2 Implement request validation and artifact admission: a request naming another source, a changed source, graph or executable, and graphs outside the admitted profile are refused; tests cover each.
- [x] 2.3 Run Noble as a separate process with a cleared environment and a private HOME, bounded output, a deadline and cancellation that stop the whole process group; a test shows a deadline returns promptly while a background child holds the output pipe.
- [x] 2.4 Read Noble's reports strictly: a complete readback is one normal row per input, in order, from the expected graph and evaluator; Noble's reject codes separate an invalid net computation from a refused input. Tests cover missing, repeated, reordered and extra rows, a wrong graph or evaluator, malformed values and the exit-code classes.

## 3. Measure and decide

- [x] 3.1 Measure first and repeated attempts of every arm on 4, 256 and 8,192 identical rows, timing each attempt until its scores exist, with failed attempts kept in the summaries; record the harness build, scratch cleanup and unavailable metrics.
- [x] 3.2 Run the overflow and `2^53` controls through both Noble evaluators and the seven failure probes, each reporting its own outcome and boundary.
- [x] 3.3 Run the measurement with the pinned executable and record the results, the retained report and the NO-GO decision in `docs/benchmarks.md`.
