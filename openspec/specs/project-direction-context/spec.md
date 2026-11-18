# project-direction-context Specification

## Purpose
A project's direction is a versioned memory record: objective,
interpretation, exact references, open questions and the reason for each
change, with native attempts bound to the exact revision they used. A
returning agent receives a bounded, reproducible, read-only context manifest
selected from that direction under current access, correction and forgetting
rules, with its omissions and coverage stated. Recorded human answers resolve
only their own scoped question, and declared local Cairn context keeps its
owner's authority classes. The desktop, CLI and MCP share one query service.

## Requirements

### Requirement: Immutable project direction and exact attempt bindings

The application SHALL retain immutable direction revisions: objective,
interpretation, exact role-tagged references, questions, proposed/parked work and
change reason. Attempt bindings SHALL retain their original exact direction,
premises, workspace and subjects without becoming a workflow or competing
store. Writes SHALL use base/generation/CAS and coordinator idempotency;
refusal SHALL preserve proposed input.

#### Scenario: A direction changes after an attempt starts

- **WHEN** a direction receives a new explained revision after a native attempt was bound
- **THEN** exact historical revisions and original attempt inputs remain inspectable under current access, while identical retries return the original receipt and changed-content/stale-base writes conflict

### Requirement: Independent freshness and owner admission

Planning, workspace, decision, assumption, native-work, candidate, policy and
verifier freshness SHALL remain separate. Same identity MUST NOT imply a current
proof or accepted external outcome. Changed, superseded, unavailable and unknown
inputs SHALL have distinct honest results with explicit continue/adjust/stop
recommendations for affected recorded open work; actual admission remains owned
by the native contracts.

#### Scenario: Candidate changes without a decision change

- **WHEN** a candidate changes while the bound decision remains the same
- **THEN** candidate freshness is changed, decision freshness stays same and the old verification is not made current by unchanged planning

#### Scenario: A decision changes or is superseded without a candidate change

- **WHEN** a relevant direction decision changes or its owner supersedes it
- **THEN** the decision reports changed or superseded respectively, the unchanged candidate remains a separate same axis and unrelated eligible work is not invalidated by a global planning counter

### Requirement: Selected bounded read-only context

An explicitly selected problem/direction SHALL assemble current eligible
decisions, assumptions, alternatives, prior failures, exact evidence, unknown
outcomes and obligations through the existing authorized engine facilities and a
versioned policy. Assembly/inspection/resumption SHALL NOT execute stored plans,
accept assertions, repeat uncertain actions, expand campaigns or waive approvals.

#### Scenario: Interrupted action has no observed outcome

- **WHEN** a new session inspects a checkpoint containing an attempted action with unknown result and an earlier failed attempt
- **THEN** the selected objective, evidence and unresolved obligation are available without all episodes, the unknown stays unknown and no action or workspace mutation is performed

### Requirement: Reproducible manifests and honest limits

Every manifest SHALL bind workspace revision/digest, scope, eligibility
generation, pins, policy/query identity, exact envelope digests, limits,
supported budget units, execution and coverage/omissions. Stable completed
inputs SHALL produce stable selection. Selected text bytes, compact JSON bytes,
observed retrieval work and unmeasured preparation SHALL stay distinct:
unmeasured work MUST NOT become zero, and truncation MUST NOT establish
absence or completeness.

#### Scenario: Bounds omit a blocker or counterevidence

- **WHEN** item, byte, visit, impact or answer-preparation bounds omit relevant material
- **THEN** omissions and unknown coverage are explicit, absence remains unestablished and no familiarity/frequency score establishes that omitted material does not exist

### Requirement: Selection is not evidence strength or authority

Exposure, retrieval frequency, recency and usefulness signals MAY order eligible
material only. Canonical source/evidence identities, ancestry, independent
support, applicability, acceptance and authority SHALL be separate from selection
reasons. Copies/paraphrases from one source MUST NOT manufacture corroboration.

#### Scenario: Familiar unsupported assertion competes with a valid correction

- **WHEN** a repeatedly selected unsupported assertion competes with a less-exposed valid correction and a paraphrase of its source
- **THEN** exposure may change ordering but cannot change canonical support, roots, applicability or acceptance; truncation remains explicit and a withdrawn/corrected assertion cannot return through an old cache

#### Scenario: Independent support survives source withdrawal

- **WHEN** one of two genuinely independent eligible supports is withdrawn under its owner contract
- **THEN** the surviving claim retains only its independent surviving support and does not repeat the withdrawn evidence or treat copied evidence as another root

### Requirement: Equivalent current-fenced local interfaces

Native application, CLI and MCP SHALL use the same strict query and semantic
manifest service. Scope authorization SHALL precede MCP reads and be rechecked
before framing. Cached-context delivery SHALL rerun the query with current
correction, revision, withdrawal, forgetting, access and dependency rules.
Exports SHALL create only a bounded new local file with a fresh current fence.

#### Scenario: Another scope or stale manifest requests suppressed material

- **WHEN** a cache is delivered after correction/withdrawal/access change, or an agent requests an unauthorized scope or an approval-waiver flag
- **THEN** the old content cannot be resurrected, unauthorized/unknown inputs fail closed and equivalent eligible CLI/MCP/application queries retain equal semantic context and coverage

### Requirement: Scoped recorded human answers without new authority

Human handoffs SHALL name a choice, options, recommendation and meanwhile work
with exact actor, validity and scope. Only canonical enrolled local-human
commits resolve questions; forged actor labels MUST NOT. A resolved question
MUST NOT repeat within valid scope; changed scope/options/premises and
conflicting answers stay distinct. Incomplete coverage stays unknown without a
repeated cue. Standing delegation, claims, fences, approvals and lifecycle
authority stay with their owner.

#### Scenario: Answer remains valid across unrelated planning edits

- **WHEN** a human answers a question and an unrelated direction edit follows
- **THEN** the same valid scoped question is not repeated, while changed options/scope do not inherit that answer and conflicting answers are not resolved by digest order or exposure

#### Scenario: Agent labels its entity as a human answer

- **WHEN** an agent writes answer-shaped data with a forged human actor property or prompt flag
- **THEN** canonical commit attribution prevents it resolving the user's preference or granting acceptance/approval authority

### Requirement: Declared local Cairn context preserves owner classes

Requested Cairn-context projections SHALL read only declared safe local files
and inline guidance, preserve native ADR identity and the
policy-constraint/project-fact/advisory-guidance classes, and never make
recalled text policy. Required missing or unsupported inputs are explicit;
optional absence is nonblocking. Portable context keeps owner identity/omission
rules without raw text or absolute paths; Mneme identities never replace the
native digest or checked policy.

#### Scenario: Optional context is absent and required context is missing

- **WHEN** declared optional context is absent, then a required reference is made unavailable
- **THEN** optional absence is visible without invalidating the first result, the required-missing result is invalid, unsupported paths are refused and no absent text or owner acceptance is fabricated

#### Scenario: Context is relocated or a native projection changes

- **WHEN** equivalent declared context is read under another safe checkout, or a pinned owner projection changes
- **THEN** portable identity is checkout-independent, raw text is excluded and changed owner bytes cannot reuse the old pin or become enforced Mneme policy
