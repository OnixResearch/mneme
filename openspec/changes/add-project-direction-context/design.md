# Direction memory and bounded context design

## Ownership and reuse

The application owns a pure direction vocabulary and the library/UI/CLI/MCP
projection. The exact selected Mneme engine owns record revisions, snapshots,
scope, retention, canonical belief applicability, explanation ancestry and
coordinator retries. Existing OpenSpec/Kiln/candidate-verifier/native Cairn
owners retain their work and authority. No engine or reference-project source is
copied, no kernel rule is reimplemented and no new workflow database is created.

ResearchDesk's `research-investigation` entity is read in the same engine view.
Its typed `research-inputs` are checked before its authored JSON/ADR projection
can be selected, including nested direction/research and source-linked episode/checkpoint dependencies. A changed or
ineligible dependency withholds the authored projection rather than returning a
stale paraphrase. Raw native ADR identity and captured lifecycle stay data;
direction does not manufacture a current external ADR status or locally accept it.

## Stored application records

Version-1 entities have types `mneme-project-direction-v1`,
`mneme-direction-binding-v1` and `mneme-direction-answer-v1`. Strict JSON is in
the `direction-json` property. Real pinned engine references in the dependency
set make source custody visible to the engine; JSON identity strings alone are
not the provenance boundary.

Profiles retain objective, interpretation, change reason, role-tagged exact
record/revision/envelope-digest pins, questions and an optional standing
delegation reference. Proposed work, parked work, failed attempts, unknown
outcomes and obligations have different roles. Questions name a choice, options,
recommendation, meanwhile work and exact validity pins.

Every edit carries expected record pin, workspace base, eligibility generation
and a stable operation key. The coordinator owns CAS and persistent idempotency.
Deterministic record/revision keys use encoded tuples, not ambiguous separator
concatenation. Retried old requests can return their original receipt after a
later direction edit while current access/withdrawal still applies. A changed
payload under the same key conflicts. Refusals do not mutate the caller's form.

Bindings are immutable by native attempt owner/ID. They retain original direction,
decision and assumption pins, native work and attempt versions, original
workspace, optional exact candidate/policy/verifier tuple and the recorded open
work observation. Revising direction cannot rewrite those historical inputs.
Current comparisons are supplied separately; they do not attest live host state.

## Independent freshness axes

Planning revision, workspace revision, exact decisions, assumptions, native work,
candidate, policy and verifier are compared separately. A material known change
recommends adjust; superseded/unavailable premises recommend stop; no known
relevant change recommends continue with unknown axes still requiring owner
admission. A comparison for another work owner/ID leaves this work unknown.

`same` means identity equality, not a passing proof or approval. `changed`,
`superseded`, `unavailable` and `unknown` remain distinct. Verification is always
reported as unknown here; its owning admitted observations remain authoritative.

## Selection and evidence

Assembly selects a direction and problem at an explicit effective time. Exact
profile references, engine explanation/checkpoint facts and authorized lexical
recall share one committed view and current generation. Unknown attempts retain
their episode kind and never acquire a synthetic completed outcome. No read path
recovers a working file, runs a stored plan, starts a campaign, accepts a belief
or repeats an external action.

Policy `mneme.direction-context/1` orders unresolved obligations/unknown outcomes
first, then decisions/assumptions/alternatives/evidence, then history/checkpoints,
then other eligible references. Exposure only breaks ordering inside a priority.
Exact pins break ties. Canonical lifecycle, current applicability, independent
support, shared ancestry, roots, evidence ranges and derivation alternatives come
from the engine. Repetition and paraphrase never change them. A quote retains its
source revision and native inclusive UTF-8 span; a claim is not a quote.

Current corrections, suppression, withdrawal, scope and exact dependencies are
rechecked. Inaccessible identities are withheld in omissions. Internal direction
and answer entities are not reintroduced through fuzzy recall after their
dedicated current-fenced fields were withheld. A cached manifest supplies only
its query recipe; its old text, claimed generation and support never authorize
delivery. Export reruns assembly and rechecks the fence before creating a new
local file; existing files are never overwritten.

## Bounds, manifest identity and cost units

Profiles have a 64 KiB JSON bound, 128 references, 32 questions and bounded text.
Selection admits 1–128 items, 1–262144 selected-text UTF-8 bytes and 1–4096
application record/explanation visits. Whole-item omission preserves exact text;
there is no approximate-token claim. Preparation has a separate 262144-byte
selected-text bound. Impact entries are separately limited by the item limit;
answer preparation is capped at 128 entries/262144 JSON bytes. The entire compact
manifest and exported local file each have a 2 MiB ceiling.

The manifest binds query/policy, workspace revision/manifest digest, scope,
eligibility generation, direction/source pins, selected record envelope digests,
native comparison subjects, limits, omissions, coverage, answer-scan coverage and
execution. Recall index/mode versions, revision, index coverage and observed work
remain explicit. Semantic identity excludes host elapsed time but includes
selection/coverage facts. Equal completed semantic inputs have equal identity.

Counters are not interchangeable: final selected text bytes/items, compact JSON
bytes, application retrieval visits/preparation bytes/reranked items and engine
recall work/time are separate. Backend history/index/belief/access-check
preparation is unmeasured (`null`), never zero-filled or inferred free. Pretty
printing and JSON-RPC framing are outside the compact semantic-byte unit.
Truncation cannot establish absence of blockers/counterevidence; absence is always
false for this selected-context projection.

## Human handoff and authority

The host's existing local human channels are `desktop-user` and `local-operator`.
The answer mutation is not an agent MCP tool. A retained answer is accepted as a
human handoff fact only when the engine's introducing commit actor matches that
human channel; a generic agent entity with a forged `actor` property cannot
resolve a question. Host session files still own principal enrollment: a scope
label or JSON field is not authentication.

An answer applies to an exact question/validity and handoff scope. Unrelated
planning edits do not repeat it; changed options, dependencies or scope do not
inherit it. Conflicting valid answers keep the choice unresolved, never resolve
by hash/exposure. Incomplete answer scans report unknown coverage and issue no
repeated preference cue. Handoff answers/cues grant no Kiln claim, fence, approval,
external permission, acceptance waiver or lifecycle transition. Standing policy
references remain read-only inputs to the actual delegation owner.

## Declared local Cairn context

Only explicitly declared UTF-8 local files are read through a no-follow capability
root. URLs, absolute/traversing/symlink/glob/expansion paths, unsupported formats
and oversized/nonregular files are refused or explicitly unavailable. Required
absence makes the result invalid; optional absence is visible and nonblocking.
No ambient fallback, implicit directory discovery, network traversal or declared
command execution exists.

Ordinary files are project facts and inline prose is advisory. Separately captured
owner projections preserve owner-reported policy/ADR class, exact native ID,
revision and identity plus an independently checked local SHA-256 file pin.
Those classes are not enforced by Mneme and cannot be set by ordinary file
declarations. The result explicitly is not a checked Cairn configuration or
policy/acceptance receipt; native BLAKE3/state identities are not replaced by the
local SHA-256. Portable entries exclude text and absolute checkout paths and
retain relative identities/classes/status; strict decoding refuses extra text.

## Verification state

Eight synthetic engine-backed acceptance cases and a real CLI/MCP process test
are implemented in source. They have not been run in this worker. Parent owns
formatting, compilation, tests/lints, native screenshots/input, final engine
integration, global plan/required-case registration and archive. Physical input
and Paddle runtime availability do not provide evidence for this feature. Live
Kiln/Lattice/Memory Lab consumers, current external Cairn state and controlled
context-quality outcomes remain unqualified rather than fabricated.
