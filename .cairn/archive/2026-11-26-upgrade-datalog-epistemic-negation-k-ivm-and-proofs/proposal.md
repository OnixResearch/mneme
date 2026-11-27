# Why

Even after fixing Wave 1 soundness bugs and lifting core lattices to `mneme-kernel`, four deep logical & algorithmic limitations remain in Mneme's reasoning engines (`audit-logic` Section C2–C4, B2, B4):

1. **Boolean stratified negation conflates `Proposed` with `Accepted`:** `not p(X)` treats any `Proposed` fact identically to `Accepted`, suppressing `open_hypothesis` in `examples/oracle-verdict-rules.json` even when the only falsifying verdict is merely an unreviewed `Proposed` claim.
2. **DBSP IVM uses Boolean `ZSet<FactKey>` + binary joins (`ivm.rs:135-183, 931-1129`) instead of semiring-valued K-relations & Free Join:** `ReplSession::add_rule` runs `engine::evaluate_incremental` (Free Join) and then redundantly recomputes the same components in binary-join `ivm` (`repl.rs:368-380, 449-454`), losing WCOJ guarantees on cyclic rules during `advance_to_revision` and forcing full-pass provenance recomputation (`populate_refreshed_component_rows`). Meanwhile `engine.rs:1470-1500` runs naive (not semi-naive) fixpoint evaluation over Free Join tries on recursive rules like `blast_radius` / `dep_reach`.
3. **Flat truncated `supports` lists limit Why-Not & prevent certified Prolog proofs:** `FactData.supports` caps flat lists at `max_supports_per_fact`, forcing heuristic top-down Why-Not (`provenance.rs:883-934`), while `mneme-prolog` (`lib.rs:53-54, 1115-1120`) leaves all worker solutions `Uncertified` with empty `premises` and rejects guarded negation / aggregation.

# What Changes

- **Three-valued epistemic stratified negation** over `{Rejected, Proposed, Accepted}` (Kleene / alternating-fixpoint WFS semantics, or explicit `accepted_not` vs `any_not` stratified operators) so a `Proposed` falsification yields a `Proposed` `open_hypothesis` rather than silent absence, and a `Rejected` falsification yields `Accepted`.
- **Semiring-valued K-relation Z-sets & semi-naive Free Join:** Track per-epistemic-level multiplicities in DBSP IVM (`(FactKey, EpistemicStatus)`), unify `ReplSession` on one incremental engine with Free Join trie joins, and upgrade `engine.rs` recursive fixpoints from naive to semi-naive (`ΔR ⋈ S` per round).
- **Content-addressed justification hypergraph (ATMS minimal environments) & Certified Prolog proofs:** Store compact rule+premise+epistemic justification DAG nodes shared across Datalog & Prolog, enabling exact multi-conjunct Why-Not, $O(\Delta)$ provenance invalidation on `advance_to_revision`, and host-verified `Feature::CertifiedProofs` in `mneme-prolog` checked against the sealed `InputImage`.
