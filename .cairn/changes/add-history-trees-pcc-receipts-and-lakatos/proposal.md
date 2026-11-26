# Why

Three cross-cutting audits (`theory-distributed`, `theory-verification`, `theory-epistemology`) uncovered major transparency, receipt-authenticity, and scientific-reproducibility gaps across `mneme-core@f3b2653` and `mneme@eca4290`:

1. **$O(N)$ linear revision chain with no anti-equivocation proof (`mneme-store/src/catalog.rs:22-27`, `verify.rs:700-799`, `mneme-sync/src/protocol.rs:152-160`, `mneme-api/src/federation/protocol.rs:175-180`):** Peers exchange bare `(head_revision, sequence)`. A Byzantine peer can rewrite earlier history at a higher `seq` or serve split views to Peers A and B without detection unless peers download all $O(N)$ manifests.
2. **Broken & unauthenticated kernel proof receipt seam (`mneme-core/scripts/verify-kernel-proofs.mjs:255-268` vs `mneme/crates/mneme-cli/src/codecmd/oracle.rs:291-389`):** `verify-kernel-proofs.mjs` omits `verdict`/`ok`/`status`, causing `oracle.rs:356-372` to reject real `just-proofs` output, while `oracle.rs` blindly accepts forged unsigned `{"ok": true}` JSON with zero source-hash or cryptographic binding. Proof checking also trusts the full Lean 4 elaborator/Lake TCB rather than a standalone minimal kernel checker.
3. **Environment-free, staleness-blind `oracle_verdict` records & no degenerating-shift detector (`docs/oracle-verdicts.md:14, 57-58`, `codecmd/oracle.rs:761-890`):** Verdict metadata sits in untyped `Entity.properties` without `flake_lock_digest`, `subject_digest`, or `command_spec_digest`, so Datalog cannot flag stale verdicts after code edits or detect Lakatosian degenerating shifts (green CI achieved via growing skips/waivers/baselines).

**Research Basis:** S. A. Crosby & D. S. Wallach, *Efficient Data Structures for Tamper-Evident Logging* (USENIX Security 2009); G. C. Necula, *Proof-Carrying Code* (POPL 1997); I. Lakatos, *Methodology of Scientific Research Programmes* (1970/1978); R. D. Peng (Science 2011); S. Torres-Arias et al., *in-toto* (USENIX Security 2019).

# What Changes

- Persist a BLAKE3 **Crosby–Wallach Merkle History Tree** in SQLite (`history_tree_nodes`, $O(\log N)$ per commit), attach signed `SignedTreeHead` + $O(\log N)$ `ConsistencyProof` / `InclusionProof` to `mneme-sync` and `irpc` federation, and gossip self-verifying `EquivocationProof`s on fork detection.
- Upgrade `verify-kernel-proofs.mjs` to emit signed **Proof-Carrying Receipts (`mneme-kernel-proof-receipt/v2`)** with `verdict: "passed"`, source BLAKE3 Merkle root, and standalone minimal-TCB `lean4export`/`lean4checker` verification, and enforce signature + source-hash binding in `codecmd/oracle.rs` (plus signed erasure compliance receipts).
- Promote `ReproducibilityReceipt` / `OracleVerdict` to a typed Preserves record projected into Datalog + ship a Lakatosian `mneme.research-programme` rule bundle deriving `stale_verdict` and `problemshift_status` (`Progressive` | `Degenerating` | `HardCoreBreach`).
