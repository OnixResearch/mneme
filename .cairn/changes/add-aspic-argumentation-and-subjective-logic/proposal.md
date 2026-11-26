# Why

Both `theory-logic` and `theory-epistemology` independently flagged two dead epistemic primitives in `mneme-core@f3b2653`:

1. **`SupportRelation::Challenges` is stored yet silently discarded everywhere (`mneme-memory/src/model.rs:371-374`, `beliefs.rs:1232-1236, 2158-2160`, `mneme-datalog/src/engine.rs:891-895`):** Challenging evidence exerts zero logical defeat in `View::conflicts`, zero effect on `Corroboration`, and is invisible to Datalog. An assertion with 1 supporting source and 10 independent challenging sources reports identical corroboration to an unchallenged claim.
2. **Dead `confidence` field & flat $O(n^2)$ conflict detection (`fields.rs:743`, `beliefs.rs:52-56, 959-1028`, `globalworkspace/query.rs:292-347`):** `View::conflicts` runs a flat pairwise scan with zero defeat propagation along `DerivationView` chains (`beliefs.rs:106-112`), and neither `Explanation` nor `WorkspaceClaimItem` can distinguish *unknown/unverified* from *disproven* or *contested*.

**Research Basis:** P. M. Dung (AIJ 77(2), 1995); S. Modgil & H. Prakken, *The ASPIC+ Framework for Structured Argumentation* (Argument & Computation 5(1), 2014); A. Jøsang, *Subjective Logic* (Springer 2016 / AIJ 2001).

# What Changes

- Add Lean 4–proved `mneme_kernel::argumentation` computing Dung's unique polynomial-time **Grounded Labelling** (`IN` / `OUT` / `UNDEC`) over ASPIC+ rebuttals (overlapping incompatible assertions), undercuts (`SupportRelation::Challenges`), undermines (retracted/suppressed roots), and strict authority-only preferences (`ConflictResolution > Accepted > Proposed`, ties = `UNDEC`).
- Add Lean 4–proved `mneme_kernel::opinion` implementing Jøsang's **Subjective Logic** using exact fixed-point rational evidence counts `(r, s, w, a)` (zero IEEE-754 drift), fusing shared-`RootIdentity` evidence via **Averaging Fusion ($\underline{\diamond}$, anti-echo-chamber)** and disjoint `RootIdentity` clusters via **Cumulative Fusion ($\oplus$)**, plus **Trust Discounting ($\otimes$)**.
- Expose canonical `challenge(Assertion, Source)` in `mneme-datalog`, attach `ArgumentationVerdict` + read-only `opinion: { b, d, u, a, conflict }` to `Explanation`, `ConflictGroup`, and `WorkspaceClaimItem` (strictly preserving `#71` non-promotion).
