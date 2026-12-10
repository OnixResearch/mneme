# Why

Even after hosting `mneme-core` as an `origin/molten` System Extension, Mneme still carries three large, duplicated subsystems that `origin/molten` already provides natively with stronger formal guarantees:

1. **Fragmented sync (`mneme-sync` + `mneme exchange` + folder-sync split):** Today, file-sync tools (Syncthing/git) replicate Markdown note bodies while claims, evidence, decisions, history, and pinned images stay trapped per device unless users manually run `mneme exchange` or `mneme sync pull` (`docs/sync.md`). Meanwhile `origin/molten` already implements `world_distribution`, `dag_sync`, `content_replication`, `content_store_adapter` (including direct LAN streaming and object storage), and `retention` tombstones/remote clearance — with Mneme's exact non-destructive conflict model (*"Competing admitted successors remain an explicit conflict set. Arrival order never selects a claim."*).
2. **Polling instead of reactive state:** `mneme-desktop` polls folders every 6 seconds and agents poll `mneme_watch_poll`, whereas `origin/molten` ships a Synit/SAM dataspace (`assertions`, `retractions`, `Observe` patterns) and Goblins vats (revocable proxies, transactional actormaps).
3. **Bespoke `wasmi` plugin host:** `mneme-desktop` embeds a custom `wasmi` interpreter with 3 hand-rolled host functions (`input`, `output`, `read_note`), whereas `origin/molten` ships a full `wasmtime` Component Model actor runtime (`src/wasm`, `src/componentrpc`, `src/spacewasm`) with verified bundles, closed effect profiles, and epoch interruption.

Adopting these three native `origin/molten` layers — guarded by **ciphertext-only replication + key-tree-punctured cryptographic erasure** so Molten's immutable blobs/DAGs can never violate Mneme's hard-forgetting law — unifies multi-device sync, makes UI/agent notifications real-time, and deletes tens of thousands of lines of duplicated runtime code.

# What Changes

- **Cryptographic erasure & protected-form bridge (`brittonr/aspen` `origin/molten` + `mneme-core`):** Ensure only scope-encrypted ciphertext blobs + signed erasure-barrier heads ever enter Molten's `dag_sync` / `content_replication` / `world_distribution`. Bind Mneme's key-tree puncturing (`mneme-retention`) to Molten's `protected_form` verification and `retention` remote clearance so forgotten sources are cryptographically unreadable immediately and physically unpinned/scrubbed across replicas.
- **Unified multi-device & fleet sync (`mneme-core` + `mneme`):** Replace `mneme-sync` (custom Iroh P2P + RBSR) and manual `mneme exchange` / chunked media exchange with automatic background sync over Molten's `world_distribution` + `dag_sync` + `content_replication`, syncing notes, claims, evidence, decisions, comments, and chunked voice/ink media seamlessly across Desktop, Android, and fleet hosts.
- **Reactive Synit/SAM dataspace integration (`mneme-core` + `mneme`):** Publish workspace revision heads, Inbox proposals, conflict sets, DBSP IVM deltas, and Regime Drift alerts as SAM dataspace assertions/retractions; switch `mneme-desktop` and agent watches from polling to `Observe` subscriptions.
- **Wasm Component Actor plugin migration (`mneme`):** Replace Mneme's custom `wasmi` plugin host with Molten's `wasm_component` actor runtime (closed effect profile granting strictly `notes.read`, `proposals.write`, `palette.command`, `view.layout`, `import.files` via typed component imports).

# Kill Gate & Non-Claims

- **Pre-registered adoption gate:**
  - **Zero plaintext & zero resurrection:** Automated inspection proves `0` plaintext note/claim/media bytes exist in Molten blobs or DAG envelopes; forgetting a record on Device A followed by sync from stale Device B or object-storage restore yields `0` resurrected records, `0` leaked counts, and verified remote clearance receipts.
  - **Unified sync UX:** Notes, claims, decisions, comments, and `<= 256 MiB` chunked media converge automatically between Desktop and Android with zero manual `mneme exchange` commands; concurrent edits surface as explicit Inbox conflict sets (never silent overwrite).
  - **Reactive latency:** Live Inbox proposals, Regime Drift alerts, and peer-synced note updates reach `mneme-desktop` and subscribed agents in `< 100 ms` via SAM `Observe` with zero 6-second polling loop.
  - **Plugin parity & deletion:** All existing Mneme plugin capabilities run under Molten's Wasm Component Actor host with bounded fuel/epoch/memory enforcement, and `mneme-sync` + `wasmi` dependencies are removed.
- **Non-claims:** Does not introduce live character-by-character CRDT co-editing; Mneme remains single-writer per device with explicit conflict-set admission.
