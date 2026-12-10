# Requirement-to-kernel-to-proof traceability pilot

Bounded consumer pilot for [issue #18](https://github.com/OnixResearch/mneme/issues/18),
wiring eight concrete scenario obligations from
[`openspec/specs/verified-decision-kernel/spec.md`](../openspec/specs/verified-decision-kernel/spec.md)
to parsed Rust kernel items, declared helper dependencies, inventoried Lean
theorems, the generated Lean translation, and retained proof-gate receipts for
the exact pinned `OnixResearch/mneme-core` engine revision
(`921ec40a67ec509ccc0414698b3b7be54f30716a`).

## Scope and claim boundary

This pilot consumes:

- Native OpenSpec obligation identity and version hashing from Mneme `#1`
  ([`projection.rs`](../crates/mneme-cli/src/implementationcmd/projection.rs)),
  preserving `openspec/specs/verified-decision-kernel/spec.md` unchanged.
- Versioned Rust item-anchor configuration and structural-linkage schema
  boundaries from Cairn `#2` (`cairn.rust-item-configuration.v1`,
  `cairn.content-bound-trace-index.v2`, `rust_item_v1`) and Octet `#30`
  (`octet-structural-linkage-profiles/v1`, `cairn-structural-trace-v2`,
  `disposition = "structural_linkage"`, `command_execution_allowed = false`).
- The pinned `mneme-core` proof inventory (`proofs/kernel/inventory.json`),
  Lean proof sources (`proofs/kernel/MnemeKernelProofs/*.lean`), generated
  translation (`proofs/kernel/MnemeKernel.lean`), RFC 6962 kernel source-tree
  BLAKE3 Merkle root, and signed `mneme-kernel-proof-receipt/v2` verification
  contract.

Explicit non-claims (enforced in the receipt and query output):

- Structural linkage records content-bound references only; it never satisfies
  `formal_proof` clauses or substitutes for executing `just proofs`.
- A passing `nix flake check` alone is not reported as kernel-proof success;
  unavailable proof-gate tools or missing proof receipts remain explicitly
  `unavailable` / `missing` (`status = "incomplete"`).
- A scenario link sets `implies_parent_coverage = false` and never implies full
  coverage of its parent requirement.
- Linkage does not establish natural-language prose-to-code correspondence,
  Charon/Aeneas extraction soundness, Lean kernel soundness, digest-to-word
  shell conversion, shell I/O correctness, or whole-program correctness.

## Selected obligations

Eight obligations are declared in
[`.cairn/traceability/pilot-manifest.json`](../.cairn/traceability/pilot-manifest.json)
(six complete Rust-item-to-theorem chains and two explicitly bounded partial
gate-level chains):

| Pilot ID | Chain kind | Kernel item (`mneme-core@921ec40a`) | Declared helper dependencies | Inventoried Lean theorems |
| --- | --- | --- | --- | --- |
| `mneme.kernel.admission.idempotent_replay` | `complete` | `admission/fn:decide_commit#0` (`admission.rs`) | `admission/fn:same_request#0`, `hashing/fn:digest_eq#0` | `decide_commit_stored`, `decide_commit_replay`, `decide_commit_conflict_of_distinct_fingerprints`, `decide_commit_total` |
| `mneme.kernel.publish.preserve_changed_content` | `complete` | `publish/fn:decide_publication#0` (`publish.rs`) | `hashing/fn:digest_eq#0`, `hashing/fn:optional_digest_eq#0` | `decide_publication_replace_iff`, `decide_publication_diverged_iff`, `decide_publication_total` |
| `mneme.kernel.verdict.refuse_empty_evidence` | `complete` | `verdict/fn:acceptance_satisfied#0` (`verdict.rs`) | `verdict/fn:aggregate#0`, `verdict/fn:merge#0`, `verdict/fn:severity#0` | `acceptance_not_satisfied_when_empty`, `acceptance_satisfied_iff`, `aggregate_empty`, `aggregate_total` |
| `mneme.kernel.completeness.absence_requires_complete` | `complete` | `completeness/fn:absence_established#0` (`completeness.rs`) | `completeness/fn:answer_complete#0` | `absence_established_iff`, `absence_implies_complete`, `absence_established_total` |
| `mneme.kernel.claim.retraction_terminal` | `complete` | `claim/fn:transition_allowed#0` (`claim.rs`) | `claim/fn:revision_admissible#0` | `retracted_is_terminal`, `transition_allowed_total` |
| `mneme.kernel.admission.shell_needs_decision` | `complete` | `admission/fn:decide_commit#0` (`admission.rs`) | `admission/fn:same_request#0`, `hashing/fn:digest_eq#0` | `decide_commit_fresh`, `decide_commit_proceed`, `decide_commit_total` |
| `mneme.kernel.inventory.unlisted_theorem_rejected` | `partial` | none (gate-enforced by `scripts/verify-kernel-proofs.mjs`) | none | none (enforced over `proofs/kernel/inventory.json`) |
| `mneme.kernel.gate.reproducible_pass` | `partial` | none (gate-enforced by `scripts/verify-core-dependency.mjs`) | none | none (requires live `just proofs` on `x86_64-linux`) |

## Artifacts and commands

Pilot artifacts:

- [`.cairn/traceability/rust-config.json`](../.cairn/traceability/rust-config.json):
  `cairn.rust-item-configuration.v1` matching `mneme-kernel`'s extraction build
  (`target = "x86_64-unknown-linux-gnu"`, `features = []`,
  `declared_features = ["debug"]`).
- [`.cairn/traceability/pilot-manifest.json`](../.cairn/traceability/pilot-manifest.json):
  selected obligations, Cairn/Octet/proof-gate profiles, and non-claims.
- [`.cairn/traceability/pilot-receipt.json`](../.cairn/traceability/pilot-receipt.json):
  deterministic content-bound receipt (`41,643` bytes, no host-local paths).
- [`scripts/verify-traceability-pilot.mjs`](../scripts/verify-traceability-pilot.mjs):
  deterministic receipt generator, live verifier, single-obligation query CLI,
  and decision-workspace view emitter.
- [`scripts/test-traceability-pilot.mjs`](../scripts/test-traceability-pilot.mjs):
  automated positive, mutation, freshness, substitution, historical-only, and
  consumer-consistency test suite.

Verification, query, and decision-workspace commands:

```sh
# Regenerate the deterministic receipt from the pinned engine source
node scripts/verify-traceability-pilot.mjs generate --format human

# Verify structural bindings against the live spec and pinned mneme-core
node scripts/verify-traceability-pilot.mjs verify --format human

# Require a live Ed25519-signed mneme-kernel-proof-receipt/v2 (fails closed if absent)
node scripts/verify-traceability-pilot.mjs verify --require-proof-receipt \
  --proof-receipt /path/to/kernel-proof-receipt.json --format human

# Inspect one obligation (pilot ID or native OpenSpec ID)
node scripts/verify-traceability-pilot.mjs query mneme.kernel.admission.idempotent_replay --format human

# Emit the read-only decision-workspace (#20) projection
node scripts/verify-traceability-pilot.mjs decision-view --format human

# Run the automated verification and mutation/freshness invalidation suite
node --test scripts/test-traceability-pilot.mjs
```

## Decision-workspace integration (`#20`)

The decision workspace ([decision-workspace.md](decision-workspace.md)) consumes
the read-only projection emitted by `decision-view`
(`mneme.decision-workspace-traceability-view.v1`). Both `query` and
`decision-view` evaluate through the same `verifyPilotReceipt` engine, so human
navigation, CLI queries, and workspace evidence views report identical
`outcome` (`current`, `stale`, `missing`, `unsupported`, `incomplete`),
`structural_status`, `proof_status`, `changed_roles`, and `reasons`.

When no retained `mneme-kernel-proof-receipt/v2` is attached, or for the two
explicitly partial gate-level chains, every entry sets
`claims_structural_proof_coverage = false` so the decision workspace cannot
claim structural proof coverage from structural linkage alone.

## Mutation and freshness invalidation results

All 12 tests in [`scripts/test-traceability-pilot.mjs`](../scripts/test-traceability-pilot.mjs)
pass (`2.68 s` total wall time):

| Case | Mutated / tested role | Observed outcome |
| --- | --- | --- |
| Native `#1` identity match | `openspec/specs/verified-decision-kernel/spec.md` | Exact match with `projection.rs` `identity_sha256` and `version_sha256` |
| Positive signed receipt | Complete chains + signed `v2` receipt | Complete chains resolve `current`; partial chains remain `incomplete`; byte-identical replay |
| Spec text mutation | `requirement_spec` | `stale`; `verify`, `query`, and `decision-view` agree |
| Kernel item body mutation | `rust_item`, `kernel_source_tree` | `stale` with `source_match = "item_body_changed"` |
| Formatting/comment-only edit | `rust_item` | Preserves `normalized_item_blake3`, invalidates exact-source receipt as `formatting_only`, records old binding in `history[]` (`historical_only = true`) |
| Helper/dependency mutation | `declared_dependency` | Invalidates caller (`decide_commit`) even though caller tokens are unchanged |
| Proof inventory / Lean source | `proof_inventory`, `lean_proof_source` | `stale` on statement drift or forbidden `sorry` |
| Lean translation drift | `lean_translation`, `proof_receipt` | `stale` on 1-byte `MnemeKernel.lean` edit |
| Parser config / gate enforcer | `rust_configuration`, `gate_enforcer` | `stale` on target change or `verify-kernel-proofs.mjs` edit |
| Substituted / wrong-candidate / bad-axiom / bad-sig receipt | `proof_receipt`, `candidate_pin`, `kernel_source_tree` | Fails closed even when theorem/function counts and names match |
| Missing / unsupported / historical-only / tampered digests | `receipt_file`, `receipt_schema`, `octet_profile`, `historical_only_record`, `receipt_integrity` | Rejected; `formal_proof` tier promotion refused; history never becomes current evidence |
| Live pinned `mneme-core@921ec40a` check | All 8 obligations + core Merkle root cross-check | `structural = current` (6 complete, 2 partial), `proof = missing`, Merkle root matches `mneme-core/scripts/verify-kernel-proofs.mjs` byte-for-byte |

## Measured pilot cost

Measured on `x86_64-linux` against `mneme-core@921ec40a` (445 inventoried
theorems over 148 public kernel functions):

- **Receipt size:** `41,643` bytes for 8 obligations (deterministic across
  repeated runs).
- **Verification duration (direct `--core-root`):** `256–298 ms` wall time
  (including RFC 6962 BLAKE3 Merkle root over all 27 kernel Rust files,
  `MnemeKernel.lean`, and `inventory.json`).
- **Verification duration (with `nix eval .#lib.mnemeCoreSource` + NAR hash check):**
  `550 ms` warm wall time.
- **Full mutation test suite (`12` tests):** `2.68 s`.
- **Unnecessary invalidation observed:** Formatting-only or comment-only edits
  to a kernel `.rs` file still invalidate the exact-source receipt
  (`source_file_blake3` and `kernel_source_tree_blake3`), as required by
  content-bound freshness; separating `normalized_item_blake3` makes it
  explicit in diagnostics that the parsed Rust item token stream did not change.

## Upstream friction

`Upstream Friction: cairn: host binary on PATH (/nix/store/x37qabfj71nzk5661f3x735nni4m96qk-cairn-0.1.0/bin/cairn) predates OnixResearch/cairn#2 (lacks rust_item_v1 / cairn.content-bound-trace-index.v2); octet: mneme flake.nix pins OnixResearch/octet at 2bdd581980eef7f6ec8363ffa20ab9f3c798c9ee (predates OnixResearch/octet#30 PR #46 structural_linkage / requirements check); mneme-core: crates/mneme-kernel/src/*.rs has no inline // r[impl ...] markers required for native cairn traceability export, and charon/aeneas/lean are absent from default PATH outside mneme-core's dev shell.`

None of those unavailable upstream primitives were faked: the pilot verifier
probes `cairn`, `cargo-octet`, and the `mneme-core` proof gate at runtime and
reports each as `unavailable` until the host/flake pins and kernel markers are
updated.

## Recommendation

Keep traceability scoped to this bounded 8-obligation `verified-decision-kernel`
pilot for now. Do not expand across all 148 kernel functions or non-kernel
capabilities until three concrete prerequisites land:

1. Bump `flake.nix`'s `octet` pin past PR `#46` (`170ef067` or newer) and
   deploy a post-`cairn#2` `cairn` binary so native `cairn traceability export`
   and `cargo octet requirements check` run end-to-end.
2. Decide in `OnixResearch/mneme-core` whether `crates/mneme-kernel/src/*.rs`
   should carry inline `// r[impl ...]` markers (or whether Cairn should accept
   an external locator manifest for cross-repo Rust dependencies).
3. Retain a CI-signed `mneme-kernel-proof-receipt/v2` artifact per pinned
   `mneme-core` release so `verify --require-proof-receipt` can resolve the six
   complete chains from `incomplete` to `current` without re-running Lean on
   every consumer check.
