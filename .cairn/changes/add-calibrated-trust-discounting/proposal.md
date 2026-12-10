# Why

Not all evidence producers in a Mneme workspace are equally reliable: a deterministic compiler check or Lean kernel verifier has near-perfect calibration, whereas an ungrounded LLM synthesizer or heuristic extractor may exhibit systematic overconfidence. Treating every producer's reported confidence at face value allows poorly calibrated agents to swamp high-reliability oracles during belief fusion.

Proper scoring rules (Brier score and log-loss) measure empirical calibration over historical `OracleVerdict` and `Retracted`/`Superseded` outcomes, and Subjective Logic's trust discounting operator (`⊗`) provides a mathematically sound, simplex-preserving mechanism to attenuate an agent's asserted opinion by its empirically earned trust opinion.

# What Changes

- **Proper-scoring calibration ledger (`mneme-core`):** Track per-producer historical predictions against resolved ground-truth outcomes (`OracleVerdict` pass/fail and `Retracted`/`Superseded` lifecycle transitions) using exact fixed-point Brier score and quantized log-loss accumulators.
- **Subjective Logic trust discounting (`⊗`) (`mneme-core`):** Implement exact fixed-point trust discounting $\omega_A^X = \omega_A^B \otimes \omega_B^X$ in `mneme-memory` (with pure kernel decision/arithmetic invariants) guaranteeing simplex preservation ($b + d + u = 1$) and monotonicity with respect to producer trust.
- **Lineage-aware calibration updates (`mneme-core`):** Use `read_set` lineage from `add-read-set-lineage-independence` so derived echoes do not double-count calibration credit or penalty for the same underlying prediction.
- **CLI inspection (`mneme`):** Add `mneme memory calibration` to inspect per-producer Brier score, log-loss, sample count, derived trust opinion, and discounting factor in human-readable and JSON formats.
