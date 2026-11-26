# Why

Distributed-systems audit (`theory-distributed`) found two live soundness/consistency gaps in `mneme-core@f3b2653` across P2P sync and multi-vault `irpc` federation:

1. **Incremental sync drops retention barriers (`mneme-store/src/portability/ingest.rs:119-128, 173-237`):** `install_portable_retention` is only invoked when `workspace.current_sequence()? == 0`, and `ingest_delta` never merges `PortableRetentionState` suppressions, prunings, or `eligibility_generation` barriers at all — allowing forgotten records to resurrect across peers. Meanwhile `RemoteDatalogResult` (`mneme-api/src/federation/protocol.rs:301-316`) can report `absence_established` across uncoordinated vaults without a cross-vault seal.
2. **Incomparable local clocks & torn causal cuts in multi-vault federation (`mneme-core/src/clock.rs:416-438`, `mneme-api/src/federation/client.rs:329-345`):** `RecordedTime` uses raw local wall-clock + local `sequence`; multi-vault `--attach` queries pin each remote vault independently at RPC arrival time, allowing torn causal cuts (observing derived claim `A1` on Vault B without its cause `S` on Vault A, or missing a causal retraction). `portability/ingest.rs:190-192` also orders delta revisions by local `sequence`.

**Research Basis:** J. M. Hellerstein & P. Alvaro, *Keeping CALM: When Distributed Consistency Is Easy* (CACM 63(9), 2020; Ameloot et al., PODS 2011); S. S. Kulkarni et al., *Logical Physical Clocks and Consistent Snapshots in Globally Distributed Databases* (OPODIS 2014).

# What Changes

- Add Lean 4–proved `mneme_kernel::calm` classifying distributed operations into **Stratum M** (monotonic, coordination-free: immutable record/proposal appends, signed `RevocationTombstone`s, inflationary `None < Withdrawn < Forgotten` suppression joins, positive federated Datalog) vs **Stratum B** (non-monotonic, barrier-gated via signed `CalmSeal`: `Decision` promotions, closed-world negated federated Datalog, shared-blob physical GC).
- Unconditionally merge inflationary `PortableRetentionState` *before* applying records on every `ingest_into` and `ingest_delta` (`portability/ingest.rs:119-237`), and refuse `absence_established` on federated negation unless all attached vaults satisfy the query's `CalmSeal`.
- Add Lean 4–proved `mneme_kernel::hlc` (`HybridTimestamp { physical_ns: i64, logical: u32 }`, 12 bytes, with fail-closed `ClockSkewExceeded` drift guard), persist `hlc_physical_ns` / `hlc_logical` on `revisions`, and thread `read_hlc` through multi-vault `--attach` / `irpc` federation for one-round-trip causally consistent global cuts.
