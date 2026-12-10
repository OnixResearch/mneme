# Design: Mneme as an `origin/molten` System Extension

## 1. Alignment with Molten's Ownership Law

Following `brittonr/aspen` (`origin/molten:docs/distributed-system-fabric.md` and `docs/system-extension-runtime.md`):

- **Primitive layer:** `mneme-kernel` (Lean/Aeneas-verified pure `no_std` visibility, retention, and belief-admission laws) remains side-effect-free and directly testable from in-memory facts.
- **System-Extension tier (`mneme-memory-ext`):** Runs as a supervised native/materialized service owned by `molten_node_host::installed::Owner`, holding:
  - One warm `Workspace` + Wave 18 `MMZ2` Merkle LRU cache
  - One persistent columnar `mneme-datalog` standing store
  - One persistent erasure-fenced `mneme-recall` lexical + quantized vector index
  - One serialized commit coordinator enforcing `mneme-kernel` invariants
- **Application-Workload tier:** `mneme-desktop`, `mneme-android`, `mneme-cli`, `mneme agent mcp` (thin stdio-to-fabric Code Mode proxy), and Python/TS SDKs hold zero direct SQLite/blob handles and consume only admitted `mneme.*.v1` fabric ports.

## 2. Typed Fabric Ports (`fabric-port-descriptor-v1`)

Every port binds canonical Preserves input/output schemas, required Basalt/UCAN authority classes, resource/time budgets, determinism class, and explicit non-claims:

| Port ID | Operations | Authority Class | Notes |
| --- | --- | --- | --- |
| `mneme.recall.v1` | `recall`, `compile_context`, `explain`, `resume` | `read-only(scope)` | Fenced by `(revision, eligibility_generation, key_tree_stamp)` |
| `mneme.epistemic.v1` | `record` (proposed-only), `accept`, `revise`, `audit_warrant`, `lineage`, `calibration`, `regime_status`, `check_bounds`, `plan_experiments`, `causal_audit`, `decompose_disagreement`, `direction_context` | `propose(scope)` / `mutate(scope)` / `read-only(scope)` | Strict non-promotion enforced inside extension |
| `mneme.datalog.v1` | `query`, `blast_radius`, `repl_eval`, `reason_prolog` | `read-only(scope)` | Columnar + magic-sets + bounded work/RSS budgets |
| `mneme.doc.v1` | `open`, `save_draft`, `commit_doc`, `rename`, `history_page`, `import` | `read-only(scope)` / `mutate(scope)` | Preserves source-first folder-vault publication |
| `mneme.retention.v1` | `retract`, `forget`, `barrier_status`, `cleanup_resume` | `retain(scope)` | Advances `eligibility_generation`, punctures keys, emits barrier receipt |

## 3. Upstream Rising-Tide Seam in `brittonr/aspen` (`origin/molten`)

`origin/molten`'s current `node service-host` requires operator-signed `--preview-load` + packed Preserves `--admission` + explicit `--logical-tick` on every invocation. To support personal local-first desktops/phones without weakening cluster security:

- Add an explicit `LocalPersonalNode` profile in `brittonr/aspen` (`crates/molten-node-host`) that:
  1. Uses a host-local user-owned trust root (`0600`) to mint short-lived session-scoped UCAN credentials automatically for local UID peers (`SO_PEERCRED`).
  2. Runs a single-node deterministic logical-tick clock internally with zero Raft quorum wait.
  3. Upgrades seamlessly to full operator-signed cluster admission (`service-host-trust`) when a node joins a multi-host Molten fabric.

## 4. `checkpoint` and `recover` Supervision Semantics

- `checkpoint`: flushes pending WAL/standing-view metadata and returns a canonical Preserves checkpoint receipt binding `(workspace_head_digest, head_sequence, eligibility_generation, key_tree_stamp, schema_version)`.
- `recover`: validates the last checkpoint against live `ledger.sqlite3`, runs Mneme's O(1) startup recovery, verifies zero stale post-erasure index artifacts, and republishes `Owner::ready()` only after recovery passes fail-closed checks.
