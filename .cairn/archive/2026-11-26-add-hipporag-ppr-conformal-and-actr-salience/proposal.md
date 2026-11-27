# Why

Retrieval audit (`theory-retrieval`) identified three major quality and calibration gaps across `mneme-recall` and `globalworkspace`:

1. **Multi-hop recall crashes citable evidence to `0.000` (`mneme-core/docs/entity-seeded-recall.md:7-10, 65, 103-156`, `mneme-recall/src/expansion/mod.rs:35-46`):** Current Datalog expansion lifts *evidence reached* (`0.189 -> 0.848`) but emits non-quotable `StructuredRow`s all scored `1.0`, displacing lexical claims/excerpts and poisoning `order_by_independence` (`engine.rs:1891-1921`).
2. **Zero calibrated abstention (`mneme-recall/src/engine.rs:1562-1571`, `globalworkspace/query.rs:292-304`, `longmemeval.rs:153-154`):** Every stopword match with `score > 0` packs into `max_items`/`max_bytes`, forcing all **30 LongMemEval_S abstention questions (`_abs`)** to be excluded today.
3. **LIFO-only working-memory priming (`globalworkspace/query.rs:347-358, 674-721`):** Empty priming queries assign `score = 1.0` to every claim, degenerating to pure LIFO where one trivial recent note evicts a foundational belief corroborated across 10 independent sessions; `surprise_score` (`consolidation.rs:22`) is stored and never read back.

**Research Basis:** B. J. Gutiérrez et al., *HippoRAG* (NeurIPS 2024) & *HippoRAG 2* (ICML 2025); R. Andersen, F. Chung, & K. Lang (FOCS 2006); A. N. Angelopoulos et al., *Conformal Risk Control* (ICLR 2024); J. R. Anderson & L. J. Schooler (Psych. Sci. 1991) / J. Ye et al., *FSRS* (KDD 2022).

# What Changes

- Add opt-in `Mode::GraphPpr` (`mneme-core/crates/mneme-recall/src/ppr.rs`) running deterministic Heterogeneous Personalized PageRank ($\alpha = 0.5$, bounded power iteration / ACL push) over eligible accepted `Entity`/`Assertion`/`Source`/`Episode` records and projecting $\pi(c)$ directly onto citable `assertion:{id}` / `source:{id}:{rev}` candidates (closing `mneme-core#7`).
- Add an offline Conformal Risk Control (CRC) calibrator (`mneme-eval/src/benchmark/conformal.rs`) emitting content-addressed `CalibrationProfile`s over pre-RRF normalized scores, plus opt-in `calibration` filtering in `mneme-recall` and `abstention_signal` in `WorkspaceBundle` (keeping `absence_established = false`).
- Add opt-in read-only `RankingPolicy::SalienceActR` in `globalworkspace` computing ACT-R/FSRS temporal salience purely from ancestry-root-deduplicated committed timestamps $\le \text{request.at}$ (zero mutable counters, zero silent forgetting).
