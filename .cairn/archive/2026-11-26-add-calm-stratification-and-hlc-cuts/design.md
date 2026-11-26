# Design: CALM Monotonicity Stratification & Hybrid Logical Clock (HLC) Causal Cuts

## 1. `mneme_kernel::calm` (Lean 4 Verified)
- Classify every distributed Mneme transition into:
  - **Stratum M (Coordination-Free Monotonic):** appending immutable `SourceRevision`/`Entity`/`Relation`/`Proposed` `Assertion`s; merging signed `RevocationTombstone`s; inflationary suppression join (`None < Withdrawn < Forgotten`, `max(generation)` — lifting `custody.rs:211-234`); positive (negation-free) federated Datalog.
  - **Stratum B (Barrier-Gated Non-Monotonic):** `Decision` promotion (`Proposed -> Accepted` / `ConflictResolution`), closed-world negated federated Datalog (`absence_established`), and physical shared-blob GC. Requires an explicit signed `CalmSeal { scope, epoch_generation, frontier_heads, sigs }`.
- **Lean 4 theorems:** Every Stratum M join is inflationary, associative, commutative, and idempotent; unsealed Stratum B negated queries never emit `absence_established = true`.
- **Barrier-first sync ingestion (`portability/ingest.rs:119-237`):** Always merge `PortableRetentionState` suppressions/barriers *first* on both `ingest_into` (at any `sequence >= 0`) and `ingest_delta` before replaying records.

## 2. `mneme_kernel::hlc` & Causally Consistent Multi-Vault Cuts
- Pure `no_std` `HybridTimestamp { physical_ns: i64, logical: u32 }` implementing Kulkarni et al.'s `tick_local(pt)` and `receive(pt, remote)` with fail-closed drift guard (`|remote.physical_ns - pt| > max_skew_ns => Err(ClockSkewExceeded)`).
- **Lean 4 theorems:** Causal monotonicity ($e \to f \implies \text{hlc}(e) < \text{hlc}(f)$) and bounded physical drift.
- Add additive nullable `hlc_physical_ns` / `hlc_logical` columns to `revisions` (`coordinator/mod.rs:824-837`), attach sender `hlc` to all `mneme-sync` and `irpc` messages, and add `read_hlc: Option<HybridTimestamp>` to `FetchPinnedSnapshotRequest` and `EvaluateDatalogRequest`.
- On multi-vault `--attach` without manual `@<REVISION>` pins, the client mints one `read_hlc = local_hlc.tick()` and resolves each vault's latest revision with `commit.hlc <= read_hlc` (failing closed if an `eligibility_generation` barrier crossed `read_hlc`).

## Verification Plan
- `just proofs` passes with zero `sorry`s on `mneme_kernel::calm` and `mneme_kernel::hlc`.
- Multi-peer retention test: Peer A forgets record $r$ (`gen=2`) while Peer B appends disjoint `Proposed` record $q$; incremental `ingest_delta` converges both peers with $r$ suppressed (never resurrected) and $q$ retained; unsealed federated `not p(x)` refuses `absence_established`.
- 3-vault federation test with $\pm 500\text{ ms}$ injected clock skew across 1,000 trials: **0% torn causal cuts** and immediate `ClockSkewExceeded` on Byzantine future-clock injection.
