# Why

A central failure mode in LLM-assisted knowledge bases is **epistemic laundering**: an agent reads a `Proposed` hypothesis, a `Speculative` note, or a `RegimeDrifted` observation from its compiled context, rewrites it in authoritative prose, and commits it back to memory as an `Accepted` fact with high belief (`b = 0.95`) — without adding any new independent oracle verdict or empirical observation. Once laundered into memory, downstream agents treat the hallucinated upgrade as ground truth.

Just as thermodynamics forbids creating energy from nothing, an epistemic engine must enforce **Conservation of Epistemic Warrant**: a pure derived synthesis cannot exceed the epistemic posture of its weakest required premise (`posture(derived) <= min_premise_posture`) nor claim higher belief than the calibrated, lineage-collapsed fusion of its premises (`claimed_belief <= fused_premise_belief`) unless backed by a new independent `OracleVerdict` or explicit human promotion.

# What Changes

- **Pure Charon-subset Conservation of Epistemic Warrant kernel (`mneme-core`):** Implement a pure, total, Charon-compatible decision function in `crates/mneme-kernel` enforcing:
  1. `posture(derived) <= min_premise_posture` (with `RegimeDrifted` premises capping posture at `Speculative`/`Proposed`), and
  2. `claimed_belief <= fused_premise_belief` (using lineage-collapsed `N_eff` and calibrated trust discounting from upstream dependencies),
  returning `Admitted`, `Downgraded { capped_posture, capped_belief, reasons }`, or `Refused { reasons }`.
- **Post-generation anti-laundering gate (`mneme-core`):** Expose `audit_epistemic_warrant` in `mneme-memory` to check candidate LLM/agent writes against their `read_set` premises and any newly attached `OracleVerdict`s, downgrading or refusing laundered writes fail-closed.
- **Posture-tagged context compiler & CLI (`mneme`):** Emit explicit epistemic posture and regime-status tags per record in `mneme_compile_context`, wire the anti-laundering gate on agent write paths, and add `mneme agent audit-warrant` for auditing candidate or committed writes.
