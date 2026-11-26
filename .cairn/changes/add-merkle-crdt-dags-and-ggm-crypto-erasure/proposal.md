# Why

Two fundamental local-first limitations remain in `mneme-core@f3b2653` even after RBSR, HLC, and local chunk GC (`theory-distributed` #2 & #4):

1. **Single-parent linear history deadlocks multi-device offline editing:** `RecordEnvelope.predecessor: Option<RevisionId>` (`mneme-core/src/wire.rs:132-141`) and `Manifest.parent: Option<WorkspaceRevisionId>` (`catalog.rs:22-27`) permit at most one parent. Consequently, `mneme-sync/src/node.rs:608-616` aborts delta sync on any concurrent local commit, `portability/ingest.rs:553-556` rewrites incoming `predecessor` links (erasing remote causal parentage), and `mneme-memory/src/exchange.rs:894-913` rejects concurrent offline edits with `Error::RecordConflict`.
2. **Plaintext storage breaks Right-to-be-Forgotten across immutable backups & offline peers:** `mneme-store/src/payload.rs:1-66` writes blobs and `.mneme` archives in plaintext; `mneme-retention/src/lib.rs:704-716` explicitly concedes local `unlink()` cannot erase forgotten data from immutable `.mneme` backups, ZFS/btrfs/APFS CoW snapshots, SSD blocks, relays, or offline peers.

**Research Basis:** N. Conway et al., *Logic and Lattices for Distributed Programming (`Bloom^L`)* (ACM SoCC 2012); H. Sanjuán et al., *Merkle-CRDTs* (2020; Shapiro et al., SSS 2011); D. Boneh & R. J. Lipton, *A Revocable Backup System* (USENIX Security 1996); M. D. Green & I. Miers, *Forward Secure Asynchronous Messaging from Puncturable Encryption* (IEEE S&P 2015); J. Reardon et al., *SoK: Secure Data Deletion* (IEEE S&P 2013).

# What Changes

- **Bloom^L + Merkle-CRDT Multi-Parent DAGs:** Generalize `RecordEnvelope` (schema v2, v1 backward-compatible) and `Manifest` to canonical sorted `parents: BTreeSet<RevisionId>`, extend `record_membership` to maximal frontiers, and add Lean 4–proved `mneme_kernel::lattice` projecting concurrent offline edits (`|frontier| > 1`) into `Lifecycle::Disputed` (never LWW silent overwrite or auto-promotion) until an explicit `Decision` merge revision cites all frontier parents. Upgrade `mneme-sync` to bidirectional topological Merkle-CRDT sync.
- **GGM Puncturable Cryptographic Erasure (`MNENC01\0`):** Add opt-in per-scope (default-on for `confidential` scopes) encrypted blob framing backed by a 32-depth BLAKE3 **GGM Puncturable Symmetric Key Tree** (`keytree/<scope>.db`, excluded from immutable backups) + XChaCha20-Poly1305 AEAD. `Forget(selector)` punctures `key_slot` ($\le 1\text{ KiB}$ sibling keys, zeroize ancestor, zero re-encryption of surviving records) and syncs a signed `KeyPunctureBarrier`.
