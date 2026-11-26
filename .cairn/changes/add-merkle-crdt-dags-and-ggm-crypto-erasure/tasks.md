# Tasks

## Phase 1 — `mneme_kernel::lattice` & Multi-Parent Merkle-CRDT DAGs
- [ ] Add Lean 4–proved `mneme_kernel::lattice` (ACI DAG-frontier + `Disputed` concurrent-edit projection + suppression dominance; `verify-kernel-proofs.mjs --update`, `just proofs`).
- [ ] Extend `RecordEnvelope` (v2, v1 backward-compatible), `Manifest`, and `record_membership` (`coordinator/mod.rs:905-915`) to `parents: BTreeSet<RevisionId>` maximal frontiers.
- [ ] Upgrade `mneme-sync` (`node.rs:583-667`) and `portability/ingest.rs` to bidirectional topological Merkle-CRDT sync without rewriting `parents`, and verify convergence across $K$-device `proptest` permutations.

## Phase 2 — GGM Puncturable Key Trees & `MNENC01\0` Cryptographic Erasure
- [ ] Implement BLAKE3 32-depth GGM puncturable key tree (`keytree/<scope>.db`, `zeroize` on puncture) and `MNENC01\0` XChaCha20-Poly1305 blob framing in `mneme-store/src/payload.rs` (compatible with FastCDC forget-domains and ciphertext `.obao4`/`iroh-blobs`).
- [ ] Wire `KeyPunctureBarrier` into `mneme-retention` `Forget` commits and `mneme-sync` / `exchange` protocols.

## Phase 3 — Verification
- [ ] Add immutable read-only `.mneme` backup cryptographic-erasure test (forgotten record fails closed, 100% surviving records decrypt & verify cleanly without re-encryption); verify all core & app gates pass.
