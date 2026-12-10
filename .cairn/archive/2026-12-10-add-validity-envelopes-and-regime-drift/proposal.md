# Why

Empirical and engineering assertions are rarely unconditionally true across all environments: a benchmark latency claim, kernel invariant, or hardware assumption holds only within an operating regime (e.g., `kernel_version >= 6.12`, `gpu_arch == "sm_120"`, `commit_digest == <sha>`, `feature_flag in {"v2", "v3"}`). Today, Mneme records such scoping conditions only in free-text prose, so when live world-state facts change (a compiler upgrade, dependency bump, or hardware migration), stale assertions silently remain `Accepted` and continue to feed downstream reasoning.

Encoding machine-checkable `ValidityEnvelope` predicates bound to live workspace facts and evaluating them incrementally via an $O(\Delta)$ DBSP watch allows Mneme to detect regime drift the moment a world-state fact changes and surface `RegimeDrifted` assertions and verdicts automatically.

# What Changes

- **Typed `ValidityEnvelope` & `RegimePredicate` (`mneme-core`):** Define serializable, deterministic `ValidityEnvelope` constraints composed of `RegimePredicate` clauses (`Eq`, `Neq`, `Lte`, `Gte`, `InSet`, `MatchesDigest`) targeting named world-state keys/facts on assertions and `OracleVerdict` records.
- **$O(\Delta)$ DBSP `RegimeDriftWatch` (`mneme-core`):** Implement an incremental DBSP/IVM operator in `mneme-datalog` / `mneme-memory` that tracks live world-state fact updates against active `ValidityEnvelope` predicates in $O(\Delta)$ per commit, emitting `RegimeDrifted` status records with the exact violated predicate(s) and observed vs expected values.
- **CLI inspection (`mneme`):** Add `mneme memory regime-status` to list active validity envelopes, currently satisfied vs `RegimeDrifted` assertions/verdicts, and the exact world-state deltas that triggered drift.
