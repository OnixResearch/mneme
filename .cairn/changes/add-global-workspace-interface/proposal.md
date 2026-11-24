# Why

Fast-weight and recurrent neural memory architectures (RWKV-7, Mamba-2/3, Titans/TTT, MemT-1.0 delta-rule state) provide low-latency, constant-memory online state tracking, but are inherently lossy, opaque, and susceptible to collateral interference when updating or retracting individual facts.

Mneme provides the complementary slow, inspectable, source-attributed, time-scoped, retractable half of a Complementary Learning Systems / Global Workspace loop:

- **Fast tier (external recurrent model or agent loop):** detects uncertainty or prediction error ("surprise") and tracks transient working state.
- **Slow authoritative tier (`mneme`):** stores durable claims linked to sources, time, scope, and revision, enforces explicit retraction cascades and deletion barriers, and lets humans inspect and review the exact same memory the agent recalls.

Rather than encoding durable facts into un-retractable fast weights or permitting silent belief promotion (`#71`), an external fast loop needs two strictly opt-in, bounded ports against Mneme:
1. A **narrow Global-Workspace read port** for epistemic queries under hard item and serialized-byte budgets (`<= K`, `<= B`), guaranteeing zero retracted or superseded claims leaked and attaching explicit conflict and recent-retraction flags.
2. A **provisional consolidation write port** accepting external candidate discoveries strictly as `provisional` (`proposed`) assertions with full provenance (`source_digest`, `session_id`, `surprise_score`, `evidence_refs`) and an explicit `propose -> validate -> promote | reject` lifecycle.

# What Changes

- Add an opt-in Global-Workspace read port (`mneme memory workspace-query` and Rust library API `mneme_cli::globalworkspace::workspace_query`) emitting compact deterministic `mneme.global-workspace-bundle.v1` JSON strictly bounded by `--max-items` and `--max-bytes`, backed by Mneme's committed belief view, conflict detector, retention suppressions, and deterministic lexical recall.
- Add an opt-in provisional consolidation write & review port (`mneme memory propose-consolidation`, `mneme memory review-consolidation`, and Rust library API `mneme_cli::globalworkspace::{propose_consolidation, review_consolidation}`) supporting explicit `propose -> validate -> promote | reject` without automatic belief promotion (`#71`).
- Document the interface contract, non-claims (durable external memory & truth-maintenance interface only; zero consciousness/sentience claims), `#17` snapshot/commit boundaries, `#71` review boundaries, and evaluation hooks for `OnixResearch/memory-lab#25` and `OnixResearch/environment-lab#14` in [docs/global-workspace-interface.md](../../../docs/global-workspace-interface.md).
- Preserve default lexical recall, `mneme-kernel` proofs, and `#17` snapshot/commit scaling completely untouched.
