## Authority and boundaries

The projection reads the existing `docs/plan.json`, active or archived OpenSpec package files, baseline specs, and the current local verification-profile definition. It does not migrate OpenSpec to Cairn, create another scheduler, or mutate the plan. The plan's primary capability and lifecycle status remain the admitted inventory owners.

An implementation-slice map uses the versioned `mneme.openspec-slice-map` envelope. Every task maps to one or more exact requirement/scenario IDs and one profile. A work version covers the task line, task-file digest, package/spec digest set, mapping digest, parent capability/kind, prerequisites, and profile digest. A change to any bound source produces a different identity. Repeated discovery of unchanged source serializes the same identities in deterministic order.

Prerequisites name exact `change#task` identities. Missing or undeclared mappings, duplicate identities, cycles, unsupported schemas, ambiguous active/archive sources, and invalid archives fail closed with bounded diagnostics. A dependent task remains blocked until its explicitly named prerequisite has an externally trusted receipt for the expected work version. Phase, alphabetic order, checked task boxes, archived checkboxes, or edited progress files do not supply such a receipt.

All currently admitted product and tooling capabilities remain in the projection as historical baseline or selected work. Archived baseline entries carry their source/task/obligation digests but do not become new runnable work. Optional experiments remain outside the required plan. Current inventory counts are derived from repository inputs rather than a historical twelve-change constant.

## Handoff and limits

The local output is a Mneme projection contract example, not a `kiln.implementation-work.v1` item. Kiln's closed `WorkSourceKind` has no OpenSpec source and Kiln #44 has no OpenSpec intake. The projection therefore records a blocked handoff instead of translating OpenSpec text into GitHub or Cairn authority. The upstream intake/adapter change must be separately admitted before this projection can be consumed.

The following is a field-by-field *consumer mapping*, not a serialized Kiln work item. It uses Kiln's actual `ImplementationWork` fields and reviewed bounds from the pinned [Kiln work contract](https://github.com/OnixResearch/kiln/blob/40a0ffc5a6b23a24737f9bb02137f6268a58bedb/crates/kiln-core/src/implementation/mod.rs). A field marked operator-owned or blocked is deliberately not synthesized by Mneme.

| Kiln `ImplementationWork` field | OpenSpec projection source / disposition |
| --- | --- |
| `schema` | Target constant `kiln.implementation-work.v1`; naming this target does not make the projection an admitted item. |
| `revision` | Blocked: Kiln's monotonic admission sequence is not derived from a file timestamp or task line. |
| `actor` | Operator/enrollment-owned; no actor identity is inferred from repository text. |
| `repository`, `project` | Candidate repository identity is visible, but Kiln enrollment and canonical project identity still require its intake. |
| `base` | Candidate inventory records an exact base commit; it is not by itself a Kiln `ExternalRef` or frozen attempt base. |
| `title`, `requested_outcome` | Display candidates may use the exact selected change/task text and mapped obligation statements; these remain unadmitted source text. |
| `acceptance` | Exact projected requirement/scenario IDs and statement text; Kiln bounds are 1–64 unique obligations, IDs ≤128 bytes, statements ≤4096 bytes. No local checkbox or gate result is an acceptance receipt. |
| `dependencies` | Projection prerequisite work versions are SHA-256; Kiln dependencies are admitted `ContentId`s. No conversion or accepted dependency identity is available. |
| `permitted_paths`, `permitted_effects` | Operator-reviewed policy; the set of files read for projection is not an authorization scope. Kiln bounds are 64 paths and 16 effects. |
| `verification_profile` | Mneme profile is SHA-256 over its exact source-bound JSON; Kiln requires its admitted profile `ContentId`. No identity translation is assumed. |
| `budget`, `terminal_policy`, `priority` | Operator/admission policy, not inferred from task order, plan status, or task text. Kiln caps attempts at 10 and minutes per attempt at 1440. |
| `aliases` (`SourceRef`) | Blocked: aliases are required, but `WorkSourceKind` accepts only `GitHubIssue` and `CairnTask`; an OpenSpec task cannot be represented without an upstream source-kind/intake change. Kiln caps aliases at 16. |

Kiln's existing `CandidateVerification` contract is separately versioned as `kiln.implementation-verification.v1` and consumes an actual `CiFact` plus the exact handoff, work identity/revision, attempt/fence, candidate/tree/base, and verification-profile identities ([verification contract](https://github.com/OnixResearch/kiln/blob/40a0ffc5a6b23a24737f9bb02137f6268a58bedb/crates/kiln-core/src/implementation/verification.rs), [`CiFact`/`CiCheck`](https://github.com/OnixResearch/kiln/blob/40a0ffc5a6b23a24737f9bb02137f6268a58bedb/crates/kiln-core/src/change_review.rs)). Kiln admits a receipt only for a terminal, successful, full, clean, trusted fact at the exact repository/revision, with 1–64 unique passing checks. Mneme's local observation is not such a fact or receipt: its gate names/log digests can be inputs to a future independent mapper, but local process execution cannot set canonical CI provenance, success, cleanliness, or Kiln acceptance.

Kiln #46 has no profile executor or accepted-evidence producer. Repository-local projection and checkboxes consequently never set acceptance or receipt fields. Local readiness only indicates that the exact selected slice has no unsatisfied prerequisite mapping and may be presented to an external intake.

Repository source is read under bounded file, count, and aggregate-byte limits. The projection is deterministic and read-only. It does not attest a host-owned candidate capture, prove a source tree is immutable, or replace the upstream coordinator's ownership of accepted evidence.
