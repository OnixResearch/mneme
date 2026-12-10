# Tasks

## Engine (OnixResearch/mneme-core)
- [ ] Add optional `read_set: BTreeSet<RecordId>` and `context_digest: Option<ContentDigest>` fields to memory record/assertion provenance structs in `crates/mneme-memory` with backward-compatible serde defaults.
- [ ] Implement deterministic read-set DAG traversal, cycle-safe transitive root resolution, and exact fixed-point `N_eff` calculation in `crates/mneme-memory` (or `crates/mneme-kernel` pure helper).
- [ ] Integrate lineage-collapsed Subjective Logic fusion into belief aggregation so echo-chamber paraphrases descending from a single root collapse to `N_eff = 1` while preserving `b + d + u = 1`.
- [ ] Add unit and property tests covering single-root $k$-paraphrase collapse, diamond DAGs, mixed independent + derived evidence, cycle safety, and backward-compatible deserialization.

## App (OnixResearch/mneme)
- [ ] Pin the updated `mneme-core` revision with `just pin-core <rev>` and verify `just verify-core-pin`.
- [ ] Extend `mneme_compile_context` (MCP and CLI) to emit `context_read_set` (`record_ids` + `context_digest`).
- [ ] Accept optional `--read-set` / `read_set` on memory write, assertion, and promotion commands/MCP tools and persist it through `mneme-memory`.
- [ ] Surface `n_eff`, raw evidence count, and collapsed lineage root IDs in belief inspection JSON/CLI output, with end-to-end echo-chamber regression tests.
