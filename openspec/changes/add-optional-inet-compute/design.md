# Context

Noble [#37](https://github.com/OnixResearch/noble-lang/issues/37) delivered a bounded, checked I64 interaction net behind `noble ngraph eval GRAPH VECTORS --net`, and recorded its own decision as NO-GO for runtime adoption: its packed evaluator was faster. [Noble #124](https://github.com/OnixResearch/noble-lang/issues/124) proved the revision-3 model; its recorded boundary makes no claim about the Rust runtime. Mneme issue #5 needs a decision on Mneme's own frozen score, measured end to end, before any backend could be considered.

# Goals / Non-Goals

## Goals

- Compare one frozen pure score across direct Rust, Noble's packed evaluator and Noble's net on identical rows.
- Check every result against an independent oracle and keep failed attempts and losses visible.
- Record an adoption decision.

## Non-Goals

- Integrating a backend into recall, ranking or memory operations. After a NO-GO, release-time authorization, fallback, caching, replay and computation-artifact retention are not built.
- Embedding or reimplementing Noble, or changing the private engine.
- Claiming a universal graph-to-net correspondence, an OS-page-cache-cold measurement, an LLVM arm or a real Mneme workload.

# Decisions

## 1. Pin exact artifacts and run the store executable in place

The request binds Noble source `62bc01091fea653e2f9e6df7572e7989944c71c6`, the executable's canonical `/nix/store` path and SHA-256, the contract `ngraph-net-i64/3`, lowering `ngraph-net-i64-lowering/0`, rules `noble-net-i64-rules/3` and representation `noble-net-arena/1`, and the frozen source and graph digests. The executable is built from Noble's flake package with its check phase disabled: at this revision its `live_slot_capture_legacy` test stats `$HOME`, which the build sandbox lacks; the compiled binary is unaffected. The adapter checks the path, then the digest, before any run and the digest again after it, and runs the store path directly rather than a writable copy. It re-extracts the graph from the source with the pinned executable and requires exactly the bound bytes.

The formal-reference binding is the `inets` revision Noble vendors, [`98bbb01070664e4462a35efa5d62de6f27143572`](https://github.com/OnixResearch/inets/tree/98bbb01070664e4462a35efa5d62de6f27143572). Sample agreement here does not prove a universal relation.

## 2. Admit only the frozen profile

Admission accepts only the frozen score source and graphs of input, I64 constant and wrapping add, subtract and multiply nodes, canonical and sequential, referring only to earlier nodes, with exactly two inputs and one output. Features outside `0..=1_000_000` are refused before any arm runs, never clamped, so the score cannot wrap. Values travel as canonical decimal I64 in Noble's `noble-ngraph-vectors/0` file and come back as `i64:<decimal>`; nothing passes through floating point.

## 3. Bound and classify every process

Each Noble call starts a fresh process in its own process group with a cleared environment whose HOME and TMPDIR are a private directory in the run's scratch directory. Output is capped; a deadline or cancellation kills the whole group; reader threads are never joined while they may block, so a stopped call always returns. Noble exits 0 normal, 1 trap, 2 reject, 4 unsupported and 5 exhausted; for exit 2 the code on Noble's failure line separates a net that refused or broke an invariant (`E-NET-REFUSED`, `E-NET-INTERNAL-INVALID`: an invalid computation) from a refused input.

## 4. Time only the work that produces scores

An attempt is timed from its start until its scores exist; comparison with the oracle and hashing happen after the clock stops. The direct Rust arm runs in process (`first-call`, `repeated-call`); each Noble attempt starts a fresh process (`first-process`, `repeated-process`), so it includes process start, graph loading, evaluation and readback. Arm order rotates each repetition. Summaries keep the first attempt's outcome and count failed repeated attempts. The report records whether the harness was a release build, and the command fails on a debug build.

## 5. Controls and probes

Controls whose sums, differences and products overflow, and the pair `2^53`, `2^53 + 1`, run through both Noble evaluators against an exact modulo-2^64 oracle. Process probes (missing executable, one unit of fuel, a one-millisecond deadline, cancellation, a one-byte output cap) run the real net call; host-admission probes (an out-of-domain feature, an unsupported operation) exercise the adapter's own checks. Each probe reports the boundary it tests.

## 6. Decide

Noble's upstream decision was already NO-GO, and the experiment's plan was that this measurement could confirm or contest it but not promote it on its own. A backend would be worth adopting only if the net were complete, exact and cheaper than the packed evaluator on the same rows. It is complete and exact, but no faster at 4 rows, where process start dominates both, and 2.2 and 4.4 times the packed evaluator's cost at 256 and 8,192 rows in the retained run, and far slower than direct Rust: the decision stays NO-GO. The report and numbers are in `docs/benchmarks.md`.

# Risks / Trade-offs

- The workload is synthetic; a real Mneme workload is unavailable and recorded as such.
- Fresh-process timing includes process start, which dominates small batches for both Noble arms.
- Peak process RSS and per-phase Noble timings are not instrumented and are reported as unavailable.

# Migration Plan

None. The experiment adds an opt-in command and fixture; ordinary behavior and canonical data are unchanged. Removing it leaves the baseline intact.
