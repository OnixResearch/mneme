# Why

Epistemology audit (`theory-epistemology`) uncovered a live cyclic-withdrawal soundness bug and two belief-revision gaps in `mneme-core/crates/mneme-retention/src/lib.rs`:

1. **Self-supporting derivation cycles escape withdrawal (`mneme-retention/src/lib.rs:2403-2541`):** `compute_withdrawal` / `withdraw_assertions` computes a monotone *least* fixpoint seeded from `{sources}`. A mutually cyclic pair of derivations ($A \leftrightarrow B$) whose sole root source $S$ is withdrawn never enters `withdrawn`, diverging from read-time cycle rejection (`mneme-memory/src/beliefs.rs:1937-1946`) and remaining erroneously in `surviving_assertions` (`lib.rs:1330-1335, 1555-1574`). `withdraw_assertions` (`2518-2526`) also counts raw non-withdrawn `Supports` without verifying distinct surviving `RootIdentity` ancestry.
2. **No minimal-change kernel contraction or Levi-identity revision:** `plan_retraction` (`1244-1293`, `2543-2574`) marks *every* downstream derivation as invalidated even when an independent surviving proof exists, cannot contract a falsified derived conclusion $C$ back to a minimal base incision $\sigma(B \bot C)$, and offers no atomic `revise(φ)` plan pairing minimal contraction of conflicting premises with acceptance of $\varphi$.

**Research Basis:** C. E. Alchourrón, P. Gärdenfors, & D. Makinson (JSL 1985); S. O. Hansson, *Kernel Contraction* (Journal of Symbolic Logic 59(3), 1994; *A Textbook of Belief Dynamics*, 1999).

# What Changes

- Add Lean 4–proved `mneme_kernel::contraction` implementing well-founded groundedness reachability and Hansson finite-base kernel contraction ($B \div_\sigma \varphi = B \setminus \sigma(B \bot \varphi)$) satisfying Success, Inclusion, Core-Retainment, and Uniformity.
- Replace `compute_withdrawal` (`mneme-retention/src/lib.rs:2403-2541`) with a greatest-grounded-set (well-founded) reachability pass from surviving non-withdrawn `RootIdentity` leaves, closing the cyclic-withdrawal leak.
- Add `OperationKind::KernelContract` (`plan_kernel_contraction`) and `mneme memory revise --plan` computing bounded $\varphi$-kernels ($B \bot \varphi$) with deterministic epistemic-entrenchment incision $\sigma$ (cutting `ModelExtraction` / single-root premises before multi-root human-`Authored` premises) as an explicit reviewable `Plan` (zero silent mutation).
