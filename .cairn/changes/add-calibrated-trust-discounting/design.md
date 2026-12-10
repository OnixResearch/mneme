# Design: Calibrated Trust Discounting & Proper-Scoring Ledger

## Exact Fixed-Point Calibration Ledger

Each evidence producer (identified by canonical `ProducerId`, e.g., agent ID, tool/oracle name, or human author) maintains a deterministic calibration record derived from committed workspace history:

- **Resolved Outcomes:**
  - `OracleVerdict::Confirmed` / `Passed` $\implies$ outcome $y = 1$.
  - `OracleVerdict::Refuted` / `Failed` $\implies$ outcome $y = 0$.
  - Record lifecycle transition to `Retracted` (for factual error) or `Superseded` (by a contradicting accepted claim) $\implies$ outcome $y = 0$ for the retracted claim's forecast probability $p \in [0, 1]$.
- **Deduplication via `read_set`:** Predictions that merely echo an ancestor prediction without independent evidence are weighted by their `N_eff` contribution so a producer cannot inflate its calibration score by repeating trivial copies.
- **Exact Fixed-Point Proper Scores:**
  - Probabilities and scores use scaled integer fixed-point arithmetic (scale $S = 10^6$, `i128` accumulators) to avoid floating-point drift across platforms.
  - **Brier Score:** $\text{BS} = \frac{1}{N}\sum_{i=1}^N (p_i - y_i)^2 \in [0, 1]$, where $0$ is perfect calibration and $0.25$ is uninformative uniform guessing.
  - **Quantized Log-Loss:** $\text{LL} = -\frac{1}{N}\sum_{i=1}^N \left(y_i \ln(\hat{p}_i) + (1 - y_i)\ln(1 - \hat{p}_i)\right)$ with clamped $\hat{p}_i \in [\epsilon, 1-\epsilon]$ ($\epsilon = 10^{-4}$) evaluated via a deterministic lookup/piecewise-rational table in fixed-point arithmetic.

## Mapping Calibration to Trust Opinion

A producer's empirical calibration ledger maps monotonically to a Subjective Logic trust opinion $\omega_{\text{trust}} = (b_T, d_T, u_T, a_T)$ with prior weight $W_0$ (e.g., $W_0 = 2$ pseudo-observations so new producers start with high uncertainty $u_T$ rather than blind trust or distrust):

- Higher sample count $N$ reduces trust uncertainty $u_T = \frac{W_0}{N + W_0}$.
- Lower Brier score increases trust belief $b_T$ and reduces trust disbelief $d_T$, maintaining $b_T + d_T + u_T = 1$.

## Subjective Logic Trust Discounting (`⊗`)

Given producer trust opinion $\omega_T = (b_T, d_T, u_T, a_T)$ and producer's asserted opinion $\omega_X = (b_X, d_X, u_X, a_X)$:

$$\omega_T \otimes \omega_X = \begin{cases}
b = b_T \cdot b_X \\
d = b_T \cdot d_X \\
u = d_T + u_T + b_T \cdot u_X \\
a = a_X
\end{cases}$$

### Formal Invariants
1. **Simplex preservation:** $b + d + u = b_T(b_X + d_X + u_X) + d_T + u_T = b_T + d_T + u_T = 1$ (with exact integer rounding remainder folded deterministically into $u$ so belief is never rounded upward).
2. **Non-amplification:** $b \le b_X$ and $d \le d_X$ and $u \ge u_X$.
3. **Monotonicity:** If $b_{T_1} \le b_{T_2}$, then $(\omega_{T_1} \otimes \omega_X).b \le (\omega_{T_2} \otimes \omega_X).b$.
4. **Zero-trust collapse:** When $b_T = 0$, $\omega_T \otimes \omega_X = (0, 0, 1, a_X)$ (total vacuity).

## CLI Surface (`mneme memory calibration`)

`mneme memory calibration [--producer <id>] [--scope <scope>] [--json]` reports per-producer resolved outcome count, effective sample size `N_eff`, fixed-point Brier score, log-loss, and derived trust opinion `(b, d, u, a)`.
