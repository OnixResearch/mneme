# Change: Derive-the-World Wave 13 — Functional Epistemic Memory, Deterministic Compositor & Op-Braked Agents

## Why

Deriving code, builds, and OS images is only half the universe; human & autonomous agent workflows live in **knowledge graphs, terminal/window workspaces, and agent action loops**. Remote commits across `mneme-core`, `mneme`, `tile`, and `animus` now contain all the pieces to make the mind & shell layer purely functional:

1. **`OnixResearch/mneme-core` (`8f486ad`, `5f1b20b`, `dadafe8`, `795ad38`) & `OnixResearch/mneme` (`a1f0dae1`, `f167952e`, `251ffeb7`, `e618d5a1`)**:
   - Columnar `u32`-interned Datalog engine with magic-sets demand and persistent standing views (`mneme-datalog`: `columnar_eval.rs`, `interner.rs`, `magic.rs`, `maintained.rs`).
   - Head-rev pinned metadata projections, writer/reader version gates, physical projection purge (`mneme-retention`), and Molten system-extension descriptors + UCAN authority + pinned fence + SAM dataspace (`crates/mneme-api/src/molten/*`).
   - Vein Platonic sparks (`251ffeb7`), counterfactual blast-radius + `why-not` + epistemic timelapse (`e618d5a1`), and living atlas-notes (`ee683187`, `f167952e`).
2. **`brittonr/tile` (`fe95c427`, `af24ee71`, `62304f46`)**:
   - Deterministic resize engine, `DEC 2026` framing, multi-client arbiter (`af24ee71`), `tile-sim`, `tile-hermit`, `tile-preserves`, and 11 digest validators + 5 Nickel Digest contracts verified by Vein Lean 4 (`63/63` compiler-lab 3-axiom theorems, `fe95c427`).
3. **`OnixResearch/animus` (`9c37d15d`, `a01348d1`, `8da63849`, `cdd45909`, `8d6f67d3`)**:
   - Attempt-bound child lineage (`cdd45909`), complete-profile qualification evidence attached to exact agent subjects (`8d6f67d3`), dynamic Datalog action REPL + verified op brakes (`8da63849`), and guarded skill-cache silent-shift probation + hybrid reflex loop (`a01348d1`).

## What Changes

Unify Mneme's derived epistemic views, Tile's deterministic workspace simulations, and Animus's op-braked agent turns into Wave 13:
- Every Mneme vault commit derives its columnar Datalog standing views and hybrid recall indexes functionally, purges obsolete views via `mneme-retention`, and computes derived counterfactual blast-radius + Vein Platonic sparks on every upstream diff.
- `tile-sim` + `tile-hermit` produce reproducible workspace/terminal transition receipts verified against canonical lowercase BLAKE3 digests.
- `animus` agent turns run as content-addressed `attempt_lineage` derivations gated by dynamic Datalog op-brakes (`OP_BRAKE_GUARD=ENFORCED`) and guarded skill-cache silent-shift probation so skills cannot silently drift across rebases.

## Impact

- Upstream dependencies in `mneme`: `add-columnar-interned-datalog`, `add-molten-system-extension-host`, `add-persistent-hybrid-recall`, `adopt-molten-fabric-sync-dataspace-and-wasm`, `evaluate-molten-prolly-world-storage-convergence`.
- Downstream consumers: `OnixResearch/kiln` (`derive-world-epistemic-agent-shell`, `derive-world-wave13-epistemic-agents.ncl`), `OnixResearch/mneme-core`, `brittonr/tile`, `OnixResearch/animus`.
