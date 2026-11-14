# Tasks

- [x] 1.1 Add the shared bounded JSON invocation API with pinned identities, operator-owned worker command, cancellation, monotonic wall deadline, output-byte cap, process reaping, named outcomes, and content-free usage/provenance.
- [x] 1.2 Add an opt-in `ModelExtractor` through existing consolidation jobs; keep deterministic generation the default and return explicit unavailable status instead of falsely attributing fallback output.
- [x] 1.3 Resolve host-selected entity handles, validate strict structured claims and exact source-relative spans/quotes, preserve uncertainty/valid time, and keep semantic support pending.
- [x] 1.4 Persist finite input/output/call/time reservations and measured attempt receipts; bind resume to complete job/model/input identity and refuse duplicate or unresolved replays.
- [x] 1.5 Recheck current source availability, eligibility, scope, base and committed identity before proposal commit; suppress forgotten/stale outputs and forbid late commits.
- [x] 1.6 Add regressions for current-API false model attribution, mid-source offsets, malformed/oversized responses, unsupported handles, instruction-bearing source, cancellation/timeouts, interrupted attempts, replay budgets, and pending unsupported claims.
- [x] 1.7 Run an actual pinned model invocation through the workspace proposal path and retain the exact runtime/input/usage receipt; label synthetic contract fixtures separately.
- [x] 1.8 Execute a controlled held-out no-consolidation/deterministic/model comparison with retrieval and review policy fixed, retaining costs, uncertainty, correction/conflict preservation and downstream effects.
- [x] 1.9 Update the consolidation evaluation report and register this OpenSpec delta; complete pinned Rust/Nix/OpenSpec and retention/acceptance gates before declaring the slice complete.
