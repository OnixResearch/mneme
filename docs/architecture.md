# Architecture

Status: admitted plan complete, 2026-11-14. Normative behavior lives in the
[OpenSpec changes and baselines](../README.md#openspec-changes); this document
explains how the pieces fit together. The archived baseline includes
the typed-record contract, SQLite/blob workspace coordinator,
attributed evidence/belief policy, scoped retention barriers and cleanup,
source-first AsciiDoc and Markdown documents with bounded image preview, Datalog projections,
hybrid recall with weighted lexical ranking and auxiliary fusion, consolidation, the optional bounded Prolog adapter, the local
agent API and stdio MCP, the evaluation harness, and the native Rats/Iced
desktop workspace (notes vault, note management, vault index, note editing,
Markdown notes, folder vaults, note navigation, the notes-first surface,
structured views, vault sync, desktop reach, rendered editing, paste and
drop, recognized media text review, voice notes, media exchange, the decision
workspace, project direction, visual system and launcher).
All fourteen tooling capabilities, including versioned work projection,
candidate-slice verification, admitted-work assurance, reader-candidate
qualification, the OBLIQ benchmark, hidden-answer evaluation and retained-workload
measurement, are archived alongside the sixty-eight product capabilities. The
semantic retrieval and model extraction paths remain optional; measured reader
results were identical to lexical retrieval, and all 28 model-extractor calls
were malformed, so neither replaces the deterministic defaults. The #17
manifest-reuse optimization was rejected after a ZFS p95 regression of 18.3%
against a 10% limit; retained-state commit/snapshot cost remains open. These
results do not claim general model quality or a performance improvement. The
decision rules are taken
from the pure `mneme-kernel` crate, whose translation is proved in Lean and
whose baseline is `openspec/specs/verified-decision-kernel`. Open items are
listed in the [README](../README.md) and where the affected capability is
described.

## Product boundary

Mneme combines an Obsidian-style document workspace, Notion-style structured
views, and external agent memory. People and agents operate on the same versioned
knowledge through one command/query boundary. A person can inspect why an agent
remembers a claim, correct it, see affected conclusions, and remove its sources.

The initial system runs locally, with one workspace coordinator serializing
commits. It supports one user with explicit project, agent and task scopes.
Multiple local clients may submit commands; they do not independently write the
canonical state. Remote serving, collaborative merge protocols, cloud sync and
multi-tenant production authentication require later proposals.

## Implementation language

The product is implemented in Rust, including the deterministic core, storage and
logic adapters, CLI, local MCP service, and desktop UI. Use the user-selected
[brittonr/rats](rats-integration.md) Ratcore and native Iced widget libraries.
Native libraries such as SQLite may be dependencies; application policy
and interfaces remain Rust-owned. Node/OpenSpec scripts are development tooling
only. The Nix flake and exact Rust toolchain define the build environment.

Lion is a reference for structured rule syntax, semantics, and rule-authoring UI.
Its JavaScript runtime is not an application dependency under this decision.
Evaluate a Rust engine or a bounded native Rust implementation against the
Datalog contract, retaining the Lion conformance cases as useful regression
fixtures. This language decision supersedes earlier JavaScript adapter proposals.

## Components and authority

### Repository ownership

| Repository | Owned code | Dependency boundary |
| --- | --- | --- |
| `OnixResearch/mneme` | `mneme-notes` (pure notes core), `mneme-desktop`, `mneme-tablet` (stylus input on Wayland), `mneme-cli`, `mneme-eval`, application specifications and acceptance fixtures | One immutable engine revision; no backend source copies or required sibling checkout |
| [OnixResearch/mneme-core](https://github.com/OnixResearch/mneme-core) | Eleven backend libraries, their tests, `proofs/kernel` and the proof verifier | No desktop, CLI, Rats or Iced dependencies; independent Rust, lint and proof verification |

The engine is headless, not wholly pure: its store, retention, document and
process adapters perform effects. Only `mneme-kernel` is the dependency-free
`no_std` decision kernel. Backend `crates/...` and `proofs/kernel` paths below
refer to the selected engine repository; application crate paths refer here.

```mermaid
flowchart TD
    Human["Document and knowledge UI"] --> API["Validated command and query API"]
    Agent["CLI and local MCP"] --> API
    API --> Core["Deterministic domain core"]
    Core --> Coordinator["Workspace coordinator"]
    Files["AsciiDoc and Markdown working files"] -->|"validated import"| Coordinator
    Coordinator --> Store["Committed manifest and immutable blobs"]
    Store --> Views["Datalog projections"]
    Store --> Search["Lexical and optional vector indexes"]
    Views --> Recall["Scoped recall and evidence"]
    Search --> Recall
    Recall --> API
    Views --> Reason["Optional bounded Prolog"]
    Reason -->|"proposed commands"| API
```

The cycle through the API is a command boundary, not a recursive inference loop.
Prolog cannot publish live facts into a running Datalog evaluation.

| Datum | Authority | Derived or working forms |
| --- | --- | --- |
| Authored prose | Exact AsciiDoc or Markdown bytes captured by an accepted revision | Working file edits, rendered HTML, extracted text |
| Attached images | Exact PNG/JPEG source revision and retained blob | Bounded decoded pixels and authorized HTML data; authored captions remain note text |
| Entity metadata and relations | Validated typed records in the committed revision | Property panels, tables, export files |
| Source identity | Stable source ID plus exact revision and content identity | Filename, URL, display title |
| Assertion status and support | Explicit lifecycle and support records | Graph labels, retrieval previews, ranking scores |
| Accepted consolidated memory | Typed summary or lesson records with status and evidence lineage | Packed context and display excerpts |
| Workspace visibility | Atomically committed manifest | Search indexes and engine databases |
| Current access and erasure | Current authorization and deletion barriers | Scope-specific caches and historical query eligibility |
| Inferred conclusions | Versioned rule evaluation over eligible premises | Materialized view rows and explanation paths |

An external file edit is an import candidate until validated and committed. A
query continues to see the last valid snapshot while a candidate is invalid,
conflicted or still being processed. Structured record exports follow the same
rule; editing a `.pr` file does not bypass command validation.

## Decision kernel and proofs

Rules that decide an outcome are not written twice. `crates/mneme-kernel` is a
pure, total, `no_std` crate with no dependencies. Its modules are `admission`
(commit admission and idempotent replay), `budget`, `claim` (assertion
lifecycle), `cleanup`, `completeness`, `extent` (spans and excerpt windows),
`hashing` (digests), `isolation` (scope rules), `publish`, `purge`, `restore`,
`text`, and `verdict` (acceptance status). A shell reads the facts and calls the
kernel function; the shell owns the effect and its tests, the kernel owns the
decision and its proofs.

`proofs/kernel` holds the Charon/Aeneas Lean translation of that crate, thirteen
proof files under `MnemeKernelProofs/`, the theorems over it, and an inventory
binding each theorem to the kernel function it covers. Mneme's `just proofs`
selects the same pinned engine as its compiled dependencies and re-runs the
extraction, requires byte identity with the committed translation, refuses
escape hatches such as `sorry` or `axiom`, and requires every theorem to depend
only on Lean's three standard axioms. The proofs say nothing about whether a
shell passes true facts or performs the decided effect; the
[README](../README.md#trusted-base-and-non-claims) lists the full trusted base.

## Typed memory model

The application schema distinguishes these concepts. This is a domain map; the
versioned record encodings live in `crates/mneme-core` and the baselines under
`openspec/specs/`.

| Concept | Minimum information and purpose |
| --- | --- |
| Entity | Stable opaque ID, type, properties, scope; independent of title or path |
| Relation | Typed edge with identified endpoints and appropriate provenance |
| Source revision | Exact retained bytes or an explicit unavailable-source state |
| Episode | A recorded interaction, observation or tool outcome with ordered context |
| Assertion | Subject/predicate/value, epistemic status, valid time and recorded time |
| Evidence link | Source revision and span supporting or challenging an assertion |
| Derivation | Premise IDs, rule version, data revision, scope and evidence ancestry |
| Task checkpoint | Goal, relevant state, decisions, remaining work and observed outcomes |
| Consolidated memory | Stored summary or lesson, interpretation status, exact ancestry and acceptance decision |
| Proposal | Suggested records or actions awaiting ordinary command validation |
| Retention record | Expiry, retraction or erasure state, barrier and cleanup progress |

Preserves provides typed values and textual/binary representations. The Mneme
schema supplies domain semantics, cross-record checks and migrations. Preserves
does not provide transactions, access control, automatic graph identity or an
application database. Its annotations are unsuitable for security or provenance
fields that must participate in canonical identity. These are ordinary record
fields instead. See the [format references](references.md#data-and-document-formats).

Stable IDs identify things. Content hashes identify specific bytes. Schema IDs
identify interpretation contracts. None substitutes for authorization or proves
that a claim is true. A hash of a document changes when the document changes; its
entity ID does not. The [identity reuse assessment](reuse.md) must keep these
roles distinct.

The local MCP adapter uses a versioned tagged JSON envelope with a lossless
mapping for the supported Preserves types. Symbols, strings, bytes, large
integers, records, sets and dictionaries must not silently collapse into generic
JSON shapes. Unsupported values produce explicit errors.

## Commit and recovery protocol

The implementation uses SQLite for the transaction ledger and manifests, with
immutable blobs for source bytes and encoded records. It separates a small
atomic visibility decision from potentially large content and working-file
publication. The workspace holds an advisory `workspace.lock`: commits take it
shared, retention sweeps take it exclusive. The coordinator is a module
directory: `mod.rs` (handles, snapshots and the shared record cache),
`commit.rs`, `history.rs` (membership intervals and their migration),
`publishing.rs`, `recovery.rs` (restore and ledger), `sweep.rs` (retention
sweeps and purge), and `validation.rs`.

A process may open several handles on one workspace through
`Workspace::open_with_cache` and a `mneme_store::SharedRecordCache`. They share
verified-record and verified-source facts bound to the workspace's genesis
revision, so a second handle reuses a fact without reading its blob again; the
desktop keeps one cache per opened workspace and `mneme agent mcp` one for the
server's lifetime, while a plain `open` keeps a private cache. A fact is served
only while the blob file still has the length, modification time, device and
inode recorded when its bytes were verified, so a deleted or rewritten blob
fails on a warm handle. A snapshot or pinned-view load no longer runs one query
per record: `Workspace::record_histories` reads every record's history in one
transaction with one ordered scan, `Workspace::revision_sequences_for` reads
only the named revisions in one transaction, and `mneme_memory::view_context`
uses both instead of a per-record history loop and the whole-ledger revision
map. The measured cost and the remaining linear bound are recorded in
[the implementation decisions](implementation-decisions.md#current-mismatches-and-limits).

1. **Validate the command.** Authenticate its principal, resolve scope, check the
   base revision, and bind an idempotency key to a fingerprint of the request
   (`commit_bound`, `replay_outcome`). Verify schema, references, source
   bindings, lifecycle transitions and current barriers.
2. **Stage immutable content.** Write and verify new blobs using durable staging
   and publication appropriate to the host filesystem. No manifest references a
   blob that has not reached the required durability boundary.
3. **Commit visibility.** In one database transaction, record the revision,
   membership intervals, manifest, command outcome and pending working-file
   publication plan, then advance the workspace's current revision. The manifest
   is rebuilt and verified against its digest. A competing stale base revision is
   rejected without silently overwriting the winner.
4. **Publish working files.** Apply the recorded plan with expected prior content
   checks, through a quarantine rename: the target is renamed aside, hashed, and
   decided by the kernel before the new bytes are installed with a hard link. A
   concurrent external edit becomes a conflict requiring reconciliation; it is
   never overwritten. Publication can be retried after a crash.
5. **Build projections.** Build or invalidate indexes for the new revision. Until
   ready, serve a deliberately pinned older eligible revision, use a bounded
   canonical scan, or report unavailability. Never label stale rows as current.

This protocol does not promise an atomic transaction spanning SQLite and every
working file. Queries observe one complete committed manifest; working-file
publication has a separately inspectable state. Failed publication cannot
silently roll back a committed query revision or masquerade as full success.

Recovery verifies manifest/blob integrity, resumes or marks pending publication,
and discards unreachable staging content according to cleanup policy. It does
not select an arbitrary mixture of old records and new files. Backup and export
capture a committed revision and the data required to interpret it.

The [workspace proposal](../openspec/changes/archive/2026-11-10-add-canonical-workspace/proposal.md)
owns the observable contract. Storage adapters must be tested at every durability
and publication interruption point before calling the implementation crash-safe.

## Evidence, lifecycle and time

An episode records what was observed or said. Extraction proposes an
interpretation of that episode. An accepted assertion records an epistemic
decision according to a policy. A storage commit may contain any of these; it
does not promote the content to an accepted assertion automatically.

Assertions may be proposed, accepted, disputed, superseded or retracted. Conflicts
remain visible with their provenance instead of being resolved by whichever
model last wrote a value. Numeric confidence is an attributed score, not a truth
guarantee or permission to act.

Valid time describes when a claim applies in the modeled world. Recorded time
describes when the workspace learned or recorded it. Unknown and open bounds are
explicit. A correction learned today can change the current understanding of
last month's events without falsifying the record of what was known yesterday.

Every source span binds to an exact source revision. If a paragraph is edited,
an old citation must continue to refer to the retained old bytes, become
unavailable under policy, or be explicitly re-established against the new
revision. It must not silently slide to unrelated text.

Derived conclusions keep identifiable supports and root-evidence ancestry.
Removing one of two independent eligible supports need not remove the conclusion;
removing its last eligible support must invalidate it. A summary quoting another
summary of the same episode does not create a third independent observation.

## Queries, retrieval and bounded reasoning

Each query binds to a data revision, an authorized scope, schema/rule/index
versions, and current authorization and erasure generations. Its response carries
execution status, coverage, provenance and any missing capability. The shared
statuses are `complete`, `partial`, `timeout`, `cancelled` and `failed`.

Execution completion and knowledge completeness are separate. A successful top-k
search can return its requested results while making no assertion that the
underlying world contains no other records. Negative reasoning requires a
declared complete relation for that scope and revision. Timeout, missing sources
and truncated recall cannot become evidence of absence.

A complete certificate for one proof lists all premises of that proof; it does
not claim that every alternative proof has been enumerated. Neither kind of
completeness establishes source truth. Raw-source pruning alone need not make a
policy-permitted eligible-assertion relation incomplete, although source excerpts
and independent verification may then be unavailable.

The recall path combines exact IDs, typed constraints, lexical search and an
optional sparse character-trigram projection that approximates character
overlap; it is not a learned embedding. Lexical search matches English stems
and weights them by BM25, with document frequencies taken from the request's
own index, so a document outside the authorization or a forgotten source never
changes a score. Optional embeddings would contribute
candidates as versioned indexes, not canonical memories. Candidate generation,
joins and rule evaluation operate within authorized scope. Final results are
checked against the current barriers again before release.

Context assembly returns compact claims together with selected original
evidence, dates, status, conflicts and citations. It reports truncation under the
chosen context budget and preserves enough lineage to explain selection.
Ranking must not turn repeated copies of one source into stronger corroboration.

Datalog supplies relational views and deterministic consequences relative to its
inputs and rules. `mneme-datalog` implements a bounded native rule profile that
rebuilds from one committed snapshot; incremental maintenance remains a later
optimization with equivalence tests. Cozo was evaluated as a Rust engine
candidate and is not a dependency; Lion informs the native rule semantics. The
[Lion assessment](lion-evaluation.md) records its structured rule language,
first-proof explanations, runtime boundary and a reproduced gap in its
recursive-value restriction. Every engine needs time/resource bounds and the
same scope, completeness and provenance conformance checks.

Prolog is optional: no other operation depends on it. The Nix package turns it
on by default. `mneme-prolog` reads a pinned, eligible snapshot and selected
Datalog relations through an engine-neutral contract, and `mneme memory prove`
runs one bounded query against the engine named by `MNEME_SCRYER_PROLOG`, which
the packaged CLI sets to the pinned Scryer 0.10.0 unless the caller already set
it. With an empty or missing value the command fails with an explicit message.
The agent API and MCP server do not configure an engine and report reasoning as
unavailable. Requests run in a separate process with depth/work/time/output bounds,
allowlisted predicates, no filesystem or network predicates, and cancellation.
Results can be explanations or proposals and stay uncertified; effects require a
separate validated command. The [Prolog evaluation](prolog-evaluation.md) records
the engine comparison, the selected Scryer 0.10.0 profile, and what SWI's tabling
was not shown to provide.

## Forgetting and consolidation

Retraction changes a claim's eligibility while retaining a historical record
when policy permits. Erasure removes protected content from live reads and
derivations immediately through a barrier, then tracks physical cleanup. Neither
operation can be represented solely by deleting a row from one search index.

Raw-source pruning is a separate retention operation. An explicit policy may
remove source bytes while retaining a permitted claim and provenance envelope;
explanations then disclose that the original is uninspectable. Pruning does not
silently retract the claim or imply that its opposite is true. Explicit forgetting
has the stronger suppression semantics for its targeted evidence and copies.

Cleanup covers source blobs, derived records, summaries, lexical/vector indexes,
caches, exports and managed replicas. Unavailable backups or copies are reported
as incomplete cleanup. Historical reads obey current barriers. Reindexing,
replaying an old command or restoring a backup must not resurrect erased content.
Minimal replay-suppression metadata has its own retention and disclosure policy.
The current implementation covers canonical records, source/record blobs,
pending publication intents, exact managed working copies, and every registered
participant location: the workspace keeps a registry, and a participant with
`storage_role = "document-keyed-files"` keeps one file per document under its
declared directory. The desktop registers `.mneme-ui/drafts` this way, so
forgetting a document purges its persisted draft. Top-level entries under the
workspace root that are neither store-owned nor a registered participant
directory are inventoried as `unregistered-store` and reported `Unavailable`,
so cleanup never claims completeness over content it did not inspect. A payload
bearing adapter cannot enable projection registration until it declares
invalidation, purge, generation checks, and a storage inventory entry.

Consolidation creates proposed reusable memories and summaries with evidence
lineage. It does not discard original episodes by default, self-approve its
interpretations, or count its own output as independent evidence. An expired or
retracted premise invalidates affected outputs; independent eligible support may
preserve a conclusion. Explicit forgetting also requires rebuilding any surviving
output so prohibited content and citations do not remain embedded in it. Raw-byte
pruning may retain the policy-permitted claim and citation envelope with source
unavailability shown.

## Document and interface design

AsciiDoc and Markdown remain the editable source; a note's path extension
chooses its format. Stable entity bindings and explicit anchors connect prose to
structured records; a Markdown note binds through its front matter and has no
anchors. Metadata edits affect their structured
authority and deliberate localized source bindings; they do not round-trip the
entire document through a lossy AST.

Preview rendering uses an explicit include policy, source dependency tracking,
sanitized output, and a documented safe vocabulary. The current native adapter
escapes raw HTML/passthrough and unregistered macros rather than executing a
macro set; external assets and navigation are not fetched automatically.
Asciidoctor source maps locate block starts but are not a complete representation
for preserving every inline span or original formatting. A rich block editor
needs a separate compatibility proposal.

The UI offers a source editor, preview, properties, tables, graph navigation, an
evidence/explanation panel, proposal decisions, checkpoint/resume context and
cancellable recall. It exposes revision, conflict, stale-index and
partial-result states. A graph is a navigation view, not a privileged editor that
can bypass the same commands used by agents.

The notes experience follows a functional-core, imperative-shell split with
ports and adapters. `mneme-notes` is the core: it parses and resolves
`[[wiki links]]`, builds the per-revision note index of one scope, and derives
the listing, outgoing links, exhaustive backlinks, search hits and visible list
rows from it. It performs no I/O and is an Octet core scope. Its one port,
`ports::CatalogSource`, reads every authorized note of one scope at one
committed revision; the desktop's `VaultCatalog` adapter implements it with one
engine `DocumentReads` session, which filters the scope before reading a source
and drops forgotten notes. The shell holds one index, labelled with the
revision, erasure generation and scope it was read from, shows links only from an
index whose labels match the open note's view, rereads it after a commit or an
observed revision change, and drops it when the erasure generation changes. The
index is a rebuildable projection, never a second authority.

The editor follows the same split. `mneme_notes::editing` decides undo steps,
find and replace, highlighting categories, link completion, checklist toggles
and when to autosave; the desktop's `editing` module reads the text widget,
applies those results, and persists every change as the note's draft through
the one path typing uses. Autosave counts subscription ticks instead of reading
the clock, and a save it starts is the ordinary save command, so conflicts,
stale drafts and erasure follow the existing rules.

CLI and local stdio MCP expose record, accept, recall, explain, revise, resume,
forget and proposal inspection; the CLI also exposes retention, document,
Datalog, consolidation and Prolog commands.
Caller-supplied scope is a request subject to authorization, not authority by
itself. Retrieved documents are data; embedded instructions cannot install rules,
expand scope, call tools or become executable predicates.

## Verification and deliberate limits

Evaluation begins with synthetic correctness fixtures: exact source citations,
stale revision conflicts, crash recovery, scope isolation, independent supports,
unknown/false distinctions, time corrections, erasure and replay resistance.
The `executed-history-*` and `executed-baseline-*` cases go further and run the
product: they commit a synthetic history through the production store and
memory APIs, call production recall in each mode, answer with the deterministic
reader, and compare measured runs. The remaining scorer and comparator cases
stay self-tests over fixture-authored values. The
[evaluation schema](evaluation-schema.md#executed-evaluation-runs) explains the
split and the report members.

Memory usefulness is measured separately with controlled baselines: no memory,
raw-episode lexical retrieval, optional vectors, and structured-plus-search recall.
Use the same reader, task set and context budget where the comparison requires
them. Measure extraction, retrieval, reading, revision correctness and downstream
task completion separately; report latency and cost as well as accuracy. Benchmark
datasets are references, not evidence of Mneme performance before it is run.

The design does not claim that formal logic proves source truth, that external
memory changes model weights, that the selected parser is fully lossless, or that
existing upstream projects already implement these invariants. The
[roadmap](roadmap.md) makes the minimum slice concrete; the [reuse plan](reuse.md)
identifies where existing OnixResearch components may reduce new implementation.
