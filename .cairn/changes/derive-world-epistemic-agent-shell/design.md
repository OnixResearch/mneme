# Design: Wave 13 — Functional Epistemic Memory, Deterministic Compositor & Op-Braked Agents

## Functional Derivation Contract

```text
epistemic_agent_turn = H_mind_shell(
    mneme_head_rev_blake3,          # head-rev pinned columnar Datalog + hybrid recall
    molten_ucan_pinned_fence,       # SAM dataspace + UCAN authority
    tile_sim_workspace_state,       # deterministic resize / DEC 2026 / hermit state
    animus_attempt_lineage,         # bound child lineage + subject qualification
    datalog_op_brakes_verdict       # dynamic Datalog action REPL + skill-cache probation
) -> (new_vault_rev, blast_radius_diff, platonic_sparks, tile_state_digest, op_brake_receipt)
```

## Three Converging Layers

1. **Derived Standing Views & Epistemic Diffs (`mneme-core` + `mneme`)**:
   - Columnar `u32`-interned Datalog (`mneme-datalog`) maintains persistent standing views pinned strictly to `head_rev` (`5f1b20b`), with physical purge (`mneme-retention`) guaranteeing zero stale projection drift.
   - `mneme-cli` computes read-only counterfactual blast-radius, `why-not`, epistemic timelapse, and Vein Platonic sparks (`f167952e`) as deterministic derived views of every commit.
2. **Deterministic Workspace & Compositor Replay (`tile`)**:
   - `tile-sim` and `tile-hermit` replay layout, resize (`af24ee71`), theme tokens (`62304f46`), and terminal frames under canonical lowercase BLAKE3 digest contracts (`fe95c427`).
3. **Op-Braked & Probation-Guarded Agent Derivations (`animus`)**:
   - Dynamic Datalog action REPL + verified op brakes (`8da63849`) evaluate every tool/action transition against Mneme's standing Datalog views and Basalt's execution brakes (`OP_BRAKE_GUARD=ENFORCED`).
   - Guarded skill-cache silent-shift probation (`a01348d1`) invalidates cached skills whenever underlying environment or vault hashes shift, preventing silent behavioral drift.
