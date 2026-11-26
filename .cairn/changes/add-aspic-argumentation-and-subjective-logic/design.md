# Design: ASPIC+ Structured Argumentation & Subjective Logic Evidence Fusion

## 1. `mneme_kernel::argumentation` (Lean 4 Verified)
- Pure `no_std` function `grounded_labelling(args, defeats) -> Labelling { In, Out, Undec }` implementing the monotone characteristic function $F_{AF}$ least fixpoint in $\le |Ar|$ rounds.
- **Lean 4 theorems (`proofs/kernel/`):** Termination, uniqueness, conflict-freeness, admissibility, and permutation invariance.
- Compiled in `mneme-memory/src/beliefs.rs` (bounded by `MAX_ANCESTRY_NODES`):
  - **Rebuttal:** incompatible `(subject, predicate)` assertions overlapping in half-open `ValidTime`.
  - **Undercut:** retained `SupportRelation::Challenges` evidence targeting an assertion/derivation.
  - **Undermine:** `Retracted` / `Superseded` / `Forgotten` premise roots.
  - **Preferences ($\preceq$):** strictly from explicit authority (`ConflictResolution`/`Supersession` > `Accepted` > `Proposed`); ties yield symmetric defeat (`UNDEC`, fail-closed, never auto-promoting).
- Expose canonical `challenge(Assertion, Source)` extent in `mneme-datalog/src/engine.rs:893`.

## 2. `mneme_kernel::opinion` (Lean 4 Verified Fixed-Point Subjective Logic)
- Represent binomial opinion $\omega_x = (b_x, d_x, u_x, a_x)$ via exact integer/rational evidence counts `(r, s, w, a)` (with $W = 2$, $b = r/(r+s+W)$, $d = s/(r+s+W)$, $u = W/(r+s+W)$).
- **Lean 4 theorems:** Simplex preservation ($b+d+u = 1$), Cumulative Fusion ($\oplus$) commutativity/associativity, Averaging Fusion ($\underline{\diamond}$) idempotence, and Trust Discounting ($\otimes$) non-inflation.
- Partition `Supports` and `Challenges` by `RootIdentity` (`beliefs.rs:1780-1783`): fuse evidence sharing a `RootIdentity` via $\underline{\diamond}$ (preventing derivative-copy inflation), fuse disjoint `RootIdentity` clusters via $\oplus$, and surface read-only `opinion` on `Corroboration`, `Explanation`, and `WorkspaceClaimItem` (`globalworkspace/query.rs:330-346`).

## Verification Plan
- `just proofs` passes with zero `sorry`s on `mneme_kernel::argumentation` and `mneme_kernel::opinion`.
- Reinstatement test: `Accepted` `A1` supporting `C` undercut by `Challenges` `E_ch` turns both `UNDEC` (or `OUT` under `ConflictResolution`); retracting `E_ch` reinstates `A1` and `C` to `IN`.
- Fusion tests: $k$ derivative copies sharing one `RootIdentity` keep $u$ invariant; $k$ independent roots reduce $u = 2/(k+2)$; $m$ independent `Challenges` raise $d$ and `conflict` strictly above 0; 0-verdict `open_hypothesis` maps to exact vacuous $(0, 0, 1, a)$.
