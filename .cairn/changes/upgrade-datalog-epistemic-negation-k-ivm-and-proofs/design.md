# Design: Epistemic 3-Valued Negation, K-Relation Semi-Naive Free Join IVM, & Proof-Carrying Justification Hypergraph

## 1. Three-Valued Epistemic Stratified Negation
- Extend `mneme_kernel::epistemic` with Kleene negation over `{Rejected, Proposed, Accepted}`:
  - `not(Accepted) = Rejected` (blocks rule)
  - `not(Proposed) = Proposed` (attenuates derived head to `Proposed` rather than suppressing!)
  - `not(Rejected) = Accepted` (does not block)
- Support both default epistemic negation and explicit `strict_not` (blocks on `Accepted | Proposed`) in rule JSON/AST, maintaining full backward compatibility for existing rule bundles.
- Add optional alternating-fixpoint Well-Founded Semantics (WFS) mode for bounded belief-revision cycles where stratified negation is insufficient.

## 2. Semiring-Valued K-Relation Z-Sets & Semi-Naive Free Join
- Upgrade `mneme-datalog/src/zset.rs` & `ivm.rs` from Boolean `ZSet<FactKey>` to K-relation multiplicities keyed by `(FactKey, EpistemicStatus)`, computing exact `EpistemicStatus::union` directly from positive-weight tiers in $O(1)$ without post-pass `populate_refreshed_component_rows`.
- Replace left-deep binary `delta_join` in `ivm.rs` with delta Free Join trie probes (`ΔR ⋈ S`), eliminating the redundant dual evaluation in `ReplSession::add_rule`.
- Upgrade `engine.rs:1470-1500` recursive fixpoint loops to semi-naive Free Join (`ΔR_k ⋈ S` per round) with strict deterministic ordering and honest `Budget::charge` accounting.

## 3. Justification Hypergraph & Certified Prolog Proofs
- Replace flat `FactData.supports` truncation with a bounded, content-addressed justification DAG (`NodeId -> { rule_id, premise_node_ids, epistemic, vault_alias }`) projecting back to `Vec<Derivation>` for API/CLI backward compatibility.
- Use the DAG for exact multi-conjunct Why-Not (`explain_missing`) and $O(\Delta)$ provenance invalidation during `ReplSession::advance_to_revision`.
- Wire `mneme-prolog` worker proof-trace emission + host-side certificate checking against the sealed `InputImage` (carrying `EpistemicStatus` per `SelectedRow`) to activate real `Feature::CertifiedProofs` instead of returning `Uncertified`.

## Verification Plan
- `oracle-verdict-rules.json` property tests: `Proposed` falsification yields `Proposed` `open_hypothesis`; `Rejected` falsification yields `Accepted` `open_hypothesis`; `Accepted` falsification blocks `open_hypothesis`.
- Equivalence tests: `ReplSession::advance_to_revision` == fresh `Service::build` on `rows`, `supports`, and `epistemic` across cyclic/recursive edits with mixed `Accepted`/`Proposed`/`Rejected` records.
- Work-unit benchmark: ≥5× work reduction on deep transitive closure (`code-analysis-rules.json` `blast_radius` / `dep_reach`) with semi-naive Free Join.
- Prolog certification test: every `Certified` solution's proof certificate verifies independently against the sealed `InputImage` and preserves `Proposed` tags without silent promotion.
