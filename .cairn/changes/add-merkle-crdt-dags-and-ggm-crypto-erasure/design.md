# Design: Bloom^L Merkle-CRDT Multi-Parent DAGs & GGM Puncturable Cryptographic Erasure

## 1. Multi-Parent Merkle-CRDT DAGs (`mneme_kernel::lattice` + `mneme-store` + `mneme-sync`)
- Extend `RecordEnvelope` (v2, backward-compatibly decoding v1 `predecessor: Option<RevisionId>` as 0/1-element set) and `Manifest` to `parents: BTreeSet<RevisionId>`.
- Generalize `record_membership` (`coordinator/mod.rs:905-915`) from 1 active head per `record_id` to the active **maximal frontier** `(record_id, revision_id)` where no ingested revision cites `revision_id` in `parents`.
- **`mneme_kernel::lattice` (Lean 4 proved ACI):**
  - DAG node G-Set + maximal frontier;
  - If `|frontier(r)| > 1`, deterministically project merged view to `Lifecycle::Disputed` surfacing *all* concurrent frontier revisions (never LWW overwrite, never auto-promoting to `Accepted`) until an explicit `Decision` merge revision cites every frontier parent;
  - Inflationary suppression join (`None < Withdrawn < Forgotten`) dominates all DAG branches.
- Upgrade `mneme-sync/src/node.rs:583-667` to bidirectional topological Merkle-CRDT sync over RBSR without rewriting `parents`.

## 2. GGM Puncturable Symmetric Key Tree (`MNENC01\0` Cryptographic Erasure)
- Each encrypted scope holds a separate mutable `keytree/<scope>.db` (excluded from `blobs/` and `.mneme` backups), initialized with one 32-byte root seed $K_\epsilon$ covering $2^{32}$ leaf slots via BLAKE3 keyed-mode GGM binary tree ($\approx 2\,\mu\text{s}$ per leaf derivation).
- Stage blobs as `MNENC01\0 || key_slot || nonce || XChaCha20Poly1305(DEK, canonical_or_zstd_bytes, AAD = scope || plaintext_digest)`. Canonical `ContentDigest = BLAKE3(plaintext)` remains the authorized logical identity, while `iroh-blobs` / `.obao4` commit to the ciphertext frame (zero plaintext exposed to relays!). For FastCDC (`dedup.rs`), encrypt per-forget-domain chunk keys so shared chunks never leak forgotten documents.
- On `Forget(selector)`: atomically with `eligibility_generation`, **puncture** `key_slot` by replacing its ancestor with $\le 32$ sibling subtree keys ($\le 1\text{ KiB}$), `zeroize` + overwrite the ancestor key, and broadcast a signed `KeyPunctureBarrier(scope, key_slot, generation)`.

## Verification Plan
- `proptest` across random $K \in [2, 6]$-device offline partition/edit/forget schedules: all pairwise RBSR sync permutations converge to identical `frontier(r)`, identical `Disputed` surface, and zero silent promotion.
- Cryptographic erasure test: export an **immutable read-only** `.mneme` backup; run `Forget(source_id)` (puncturing `key_slot`) and sync only `KeyPunctureBarrier`; assert decrypting/restoring the forgotten record from the untouched immutable backup fails closed (`CryptographicallyErased`) while 100% of surviving records in the same backup still decrypt and pass `verify_workspace(Full)` with zero re-encryption.
