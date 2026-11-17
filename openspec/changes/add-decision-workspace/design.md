# Decision workspace design

## Authority

`mneme_desktop::model::research` is the shared application boundary. A version-1
`Investigation` is a canonical Entity with `entity-type = research-investigation`
and a strict JSON string in properties/research. `research-inputs` contains real
typed engine references, not only IDs inside JSON. Identity, history, access,
retention, commit admission and evidence eligibility stay in the pinned engine.
No local choice is an accepted assertion or accepted ADR.

One record carries question, current interpretation, unresolved questions,
alternatives, assumptions pinned to engine claims, attempts with setup/source/
artifact references and actual outcome or explicit missing-artifact disclosure,
attributed choices and native work references. Choices carry option, local or
proposed class, maker, rationale, effective scope, authority/policy, decisive
assumptions, supporting claims, subsequent work and supersession. Historical
choices, completed attempts and native receipts are immutable; changes of mind
append successors. Rejected options and their reasons are retained.

Organizational, prerequisite, support/challenge, provenance, supersession and
produced-by-attempt edges remain distinct. Prerequisite/provenance/supersession
cycles refuse. Production edges point to attempts. Evidential links must name
the engine evidence for the target's actual claim and correct relation;
organizational links cannot borrow evidential authority.

## Shared commands and projection

`prepare_research`, `save_research`, `research_list` and `research_projection`
are shared by native UI, CLI and continuation-context consumers. An Edit keeps
base workspace, expected record revision, eligibility generation and stable
operation key. A refused edit remains the caller's proposed text; reconciliation
is explicit, not silent last-write-wins. Engine replay handles lost responses.

Projection identifies the selected workflow revision separately from current
evidence revision/scope/generation. Current access applies even to historical
workflow text. A forgotten or inaccessible dependency withholds the entire
authored projection rather than leaking a paraphrase from retained JSON.
Passage copy/export always rereads exact retained source under current fences.

Engine explanations supply actual lifecycle, evidence availability and relation,
withdrawal, eligible alternative derivations, ancestry roots, independence and
truncation. Impact reports decisive-assumption/reference changes, withdrawal,
conflicting observations, pruned/uninspectable sources and unknown coverage
separately. Eligible independent support survives withdrawal; no blanket
descendant-false operation exists. Omitted support remains unresolved.

Bounds: 256 KiB investigation, 128 items, 256 links, 8192 bytes per ordinary
text value, 1–32 support/work entries per projection, 32 explanation nodes and
2048 excerpt bytes per claim. Native source reports are read-only exact retained
UTF-8 documents/sources, at most 64 KiB each. Owner artifacts show their own
obligations, candidates, fences, observations and lifecycle; cues never replace
them. Reports are captured observations, not a new attestation of current owner
state or a substitute for native verification.

## Cairn

Only fixed `adr status --store ... --document-id ...` arguments can be invoked.
The operator supplies absolute paths. The bounded worker seam limits output to
16 KiB and wall time to ten seconds. The actual
`cairn.adr-status-receipt.v1` lifecycle is an object; its status and complete
lifecycle/conflict/publication data are retained with document/state/content
identities and an exact receipt citation. The receipt must identify the requested
ADR. Ordinary graph/JSON edits cannot add or alter these projections. Mneme has
no accept/update/publish/supersede native command. Native approvers remain the
only ADR acceptance owners.

## Passages

A citation binds document/revision, workspace revision, exact source/revision,
source digest, half-open UTF-8 byte range, quote digest and captured representation.
Engine spans have inclusive ends; conversion is explicit. Paths, screen cells,
layout wrapping and block IDs are not citation identity. Opening verifies the
historical document/source binding and both digests, then highlights that exact
range in the read-only retained source. It never falls back to newest text.

The whole-source editor uses an identity map. A clicked rendered part shows its
source through the existing part editor; its supplied line start is converted to
bytes and the entire displayed slice is checked against committed bytes before
selection. The pinned Iced/cosmic-text cursor columns are UTF-8 byte offsets,
not character counts. Every literal run of another rendered map must be checked;
generated, reordered, discontinuous or unsupported mappings produce an explicit
refusal. Repeated text is selected by coordinates, never `find(quote)` in the
product path. Draft/unavailable source must be committed or recovered first.

Selections retain view identity, view generation, workspace revision, eligibility
generation and scope. The source/part views have independent selection slots.
Attachment reuses CAS/idempotency, leaves quotation and interpretation separate,
and does not create an accepted empirical assertion. Source reads are limited to
4 MiB; quotations to 16 KiB. Recorded URL/capture time come from the exact
captured source. A separate, validated action copies the live URL for external
opening; the retained source never implies live HTML/assets preservation.

## Native interaction

Alt+8 opens the question list. Alt+Shift+Left/Right select a question and
Alt+Enter opens it. Alt+Shift+C selects captured source, Alt+Shift+Y copies a
validated citation, Alt+Shift+A attaches, Alt+Shift+E edits, Ctrl+S commits a
structured proposal, and Alt+Shift+Enter cycles exact evidence. Alt+Left/Escape
returns from evidence to the originating investigation/result focus. Every
nonfocusable button action also exists in the keyboard-operated command palette;
Ctrl+Tab traverses the inputs/editors. Status, scope, bounds and focus borders
remain textual/visible without relying on color. This does not claim OS
screen-reader support in the pinned Iced release.

## Pilot and verification custody

`manifest_reuse_pilot` imports a supplied retained README and optional real result
artifact. It labels the reported 18.3% ZFS p95 regression against the 10% limit
as a retained report; absent original source/results/environment remain missing.
It executes no benchmark and cannot reconstruct an original run.

`ui/research` uses synthetic fixtures over real storage, not a claimed model or
historical benchmark run. Native Unicode selection and installed-CLI/library
parity have targeted tests. All builds, test/lint/format runs, physical/native
qualification, real Cairn capture, global registration and final archive belong
to the parent. Their results are deliberately not asserted by this source-only
worker handoff.
