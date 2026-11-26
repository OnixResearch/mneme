# Design: Heterogeneous PPR (`Mode::GraphPpr`), Conformal Risk Control, & ACT-R/FSRS Salience

## 1. `Mode::GraphPpr` (`mneme-core/crates/mneme-recall/src/ppr.rs`)
- Build an ephemeral heterogeneous graph strictly inside the pinned `CachedIndex` + `mneme_memory::View` snapshot from eligible accepted `Relation`s (excluding `proposed`/`rejected`), `Entity -> Assertion`, eligible `Supports` `Assertion -> SourceRevision`, and `Episode -> SourceRevision`.
- Seed $v$ deterministically from host-provided entity IDs or top-$M$ BM25F matches weighted by $s_0(u)/\ln(e + \deg(u))$ (zero LLM calls).
- Run deterministic power iteration ($\alpha = 0.5$, $T \le 20$) or canonical-`RecordId`-ordered ACL push charging every edge traversal to `WorkBudget`, then project $\pi(c)$ directly onto existing indexed `assertion:{id}` / `source:{id}:{rev}` candidates and fuse via `fuse()` — zero `StructuredRow` displacement, preserving exact `SourceSpan` quotes and `MediaCitation`s.

## 2. Conformal Risk Control (`mneme-eval/src/benchmark/conformal.rs` + `mneme-recall`)
- Calibrate $\hat{\lambda} = \inf\{\lambda : \frac{n}{n+1}\hat{R}_n(\lambda) + \frac{B}{n+1} \le \alpha\}$ over **pre-RRF normalized scores** (never post-RRF rank reciprocals) for both recall-coverage CRC and unanswerable abstention CRC, emitting a content-addressed `CalibrationProfile`.
- Filter candidates below $1 - \hat{\lambda}$ before `pack()`, recording dropped items in `Response::omissions` as `"below-conformal-threshold"` while strictly keeping `exhaustive = false` and `absence_established = false` (statistical abstention $\neq$ factual absence). Surface optional `abstention_signal` on `WorkspaceBundle`.

## 3. Snapshot-Pure `RankingPolicy::SalienceActR` (`globalworkspace/query.rs`)
- Compute $B(c, t_{\text{at}}) = \ln(\sum_j \max((t_{\text{at}} - t_{ij})/\Delta_0, \epsilon)^{-0.5})$ strictly read-only from committed timestamps $\le t_{\text{at}}$: `Acceptance` decision, **ancestry-root-deduplicated** supporting `Evidence` (anti-echo-chamber!), and referencing `Episode`s.
- Fuse bounded prior $\phi(c, t_{\text{at}}) \in (0, 1)$ into ranking priority only (never filtering eligibility or deleting claims) and expose `salience_activation` + `independent_event_count` on `WorkspaceClaimItem`.

## Verification Plan
- `entity_seeded_comparison.rs`: citable evidence reaches $\ge 0.65$ at `(8, 4096)` and $\ge 0.30$ at `(4, 1024)` (vs `0.000` Datalog / `0.189` lexical), 0 ULP drift from forgotten/other-scope records.
- CRC across 100 50/50 calibration/test splits of BEIR/LMEB/LongMemEval_S (incl. all 30 `_abs` queries): empirical test risk $\le \alpha + O(1/\sqrt{n_{\text{test}}})$, $\ge 25\%$ fewer wasted context bytes, and `absence_established == false` when abstaining.
- `SalienceActR`: bit-exact time-travel determinism, 0.0 drift from 50 same-root derivative copies, beats LIFO on 100-claim priming nDCG@5.
