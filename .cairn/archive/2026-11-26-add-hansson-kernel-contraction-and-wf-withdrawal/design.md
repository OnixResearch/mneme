# Design: Hansson Kernel Contraction & Well-Founded Withdrawal

## 1. Well-Founded Groundedness (`mneme_kernel::contraction`)
- Model the finite support hypergraph as `(base_roots, support_edges)` where every base source carries a `RootIdentity`.
- **Greatest-Grounded-Set Withdrawal:** Seed `grounded = surviving_non_withdrawn_roots`; iteratively add any assertion/derivation that has at least one complete supporting hyperedge whose premises are all in `grounded`. Every node NOT in `grounded` at fixpoint is withdrawn. By construction, self-supporting cycles ($A \leftrightarrow B$) with no surviving grounded root are never added to `grounded` and are 100% withdrawn.

## 2. Hansson Kernel Contraction & Epistemic-Entrenchment Incision
- Compute the bounded $\varphi$-kernel set $B \bot \varphi$ (all inclusion-minimal subsets of base records entailing $\varphi$, bounded by `MAX_ANCESTRY_NODES`, failing closed `Truncated` if budget exceeded).
- Apply a deterministic **epistemic-entrenchment incision function** $\sigma$: from each minimal kernel $K \in B \bot \varphi$, select least-entrenched element(s) ordered strictly by:
  1. `Origin::ModelExtraction` before `Origin::Imported` before `Origin::Authored`,
  2. Fewer independent `RootIdentity` corroborations before more,
  3. Canonical `RecordId` tie-break.
- **Lean 4 proofs (`proofs/kernel/`):** Prove Inclusion ($B \div_\sigma \varphi \subseteq B$), Success ($\varphi \notin \mathrm{Cn}(B \div_\sigma \varphi)$ when $\varphi$ is not a tautology), Core-Retainment (every cut element belongs to some minimal kernel in $B \bot \varphi$), Uniformity, and cycle-free groundedness.
- **CLI / API (`OperationKind::KernelContract` & `mneme memory revise --plan`):** Produces an inspectable, reviewable `Plan` listing exact kernels found, incised premises, surviving independent derivations (not over-broadly invalidated!), and proposed new assertion under the Levi identity $B * \varphi = (B \div_\sigma \neg\varphi) + \varphi$. Never auto-commits without explicit apply/review.

## Verification Plan
- Lean 4 zero-`sorry` proofs in `mneme-core/proofs/kernel/` via `just proofs`.
- Cyclic-withdrawal regression test: root $S$ feeding $A \leftrightarrow B$ withdraws 100% of $\{A, B\}$ in `plan_support_retraction` and `plan_forget`.
- Minimal-change test: downstream conclusion $C$ with two independent proofs $\{S_1\}$ and $\{S_2\}$ remains surviving when only $S_1$ is retracted; contracting $C$ incises both kernels minimally respecting entrenchment order.
