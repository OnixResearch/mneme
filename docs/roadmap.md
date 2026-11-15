# Roadmap and dependency plan

The admitted plan is complete: all forty-eight changes (thirty-seven product
capabilities and eleven tooling capabilities) are implemented and archived.
The eleven issue-driven changes were archived on 2026-11-14. The measured
semantic reader arm was identical to lexical retrieval, so semantic retrieval
remains opt-in; all 28 bounded model-extractor calls were malformed, so
deterministic consolidation remains the default. The #17 manifest-reuse
optimization was rejected after a ZFS p95 regression of 18.3% against the
frozen 10% limit. The workload driver and streaming history bound are in place,
but retained-state commit/snapshot cost still grows; no performance improvement
is claimed. Ranking measurements are in
[Retrieval benchmarks](benchmarks.md). Phase numbers describe implementation order, not
dates, effort estimates or completed milestones, and a tooling capability never
counts as planned product scope. The machine-readable dependency inventory is
[plan.json](plan.json).

## Change dependencies

| Change | Capability | Required changes | Phase |
| --- | --- | --- | --- |
| [add-preserves-record-model](../openspec/changes/archive/2026-11-10-add-preserves-record-model/proposal.md) | `typed-records` | None | 0 |
| [add-memory-evaluation](../openspec/changes/archive/2026-11-11-add-memory-evaluation/proposal.md) | `memory-evaluation` | None; suites activate with each implementation | 0 |
| [add-canonical-workspace](../openspec/changes/archive/2026-11-10-add-canonical-workspace/proposal.md) | `workspace-transactions` | `add-preserves-record-model` | 1 |
| [add-evidence-memory](../openspec/changes/archive/2026-11-10-add-evidence-memory/proposal.md) | `evidence-memory` | `add-preserves-record-model`, `add-canonical-workspace` | 1 |
| [add-retention-and-retraction](../openspec/changes/archive/2026-11-10-add-retention-and-retraction/proposal.md) | `memory-retention` | `add-canonical-workspace`, `add-evidence-memory` | 1 |
| [add-asciidoc-documents](../openspec/changes/archive/2026-11-10-add-asciidoc-documents/proposal.md) | `document-authoring` | `add-preserves-record-model`, `add-canonical-workspace` | 1 |
| [add-datalog-views](../openspec/changes/archive/2026-11-10-add-datalog-views/proposal.md) | `datalog-views` | `add-canonical-workspace`, `add-evidence-memory` | 2 |
| [add-hybrid-recall](../openspec/changes/archive/2026-11-10-add-hybrid-recall/proposal.md) | `memory-retrieval` | `add-evidence-memory`, `add-datalog-views` | 2 |
| [add-agent-memory-api](../openspec/changes/archive/2026-11-10-add-agent-memory-api/proposal.md) | `agent-memory-api` | `add-evidence-memory`, `add-hybrid-recall`, `add-retention-and-retraction` | 3 |
| [add-workspace-ui](../openspec/changes/archive/2026-11-11-add-workspace-ui/proposal.md) | `workspace-interface` | `add-asciidoc-documents`, `add-datalog-views`, `add-hybrid-recall` | 3 |
| [add-memory-consolidation](../openspec/changes/archive/2026-11-11-add-memory-consolidation/proposal.md) | `memory-consolidation` | `add-evidence-memory`, `add-hybrid-recall`, `add-retention-and-retraction` | 4 |
| [add-prolog-reasoning](../openspec/changes/archive/2026-11-11-add-prolog-reasoning/proposal.md) | `prolog-reasoning` | `add-datalog-views`, `add-agent-memory-api` | 5 |
| [add-notes-vault](../openspec/changes/archive/2026-11-11-add-notes-vault/proposal.md) | `notes-vault` | `add-workspace-ui`, `add-asciidoc-documents` | 6 |
| [add-note-management](../openspec/changes/archive/2026-11-11-add-note-management/proposal.md) | `note-management` | `add-notes-vault`, `add-asciidoc-documents` | 6 |
| [add-desktop-visual-system](../openspec/changes/archive/2026-11-11-add-desktop-visual-system/proposal.md) | `desktop-visual-system` | `add-workspace-ui`, `add-notes-vault`, `add-note-management` | 6 |
| [add-desktop-launcher](../openspec/changes/archive/2026-11-11-add-desktop-launcher/proposal.md) | `desktop-launcher` | `add-notes-vault`, `add-desktop-visual-system` | 6 |
| [add-octet-lint-gate](../openspec/changes/archive/2026-11-11-add-octet-lint-gate/proposal.md) | `octet-lint-gate` (tooling) | `add-preserves-record-model` | 6 |
| [expand-octet-full-workspace](../openspec/changes/archive/2026-11-11-expand-octet-full-workspace/proposal.md) | `octet-workspace-gate` (tooling) | `add-octet-lint-gate` | 6 |
| [add-octet-all-lint-ratchet](../openspec/changes/archive/2026-11-11-add-octet-all-lint-ratchet/proposal.md) | `octet-all-lint-ratchet` (tooling) | `expand-octet-full-workspace` | 6 |
| [add-verified-decision-kernel](../openspec/changes/archive/2026-11-12-add-verified-decision-kernel/proposal.md) | `verified-decision-kernel` (tooling) | `add-canonical-workspace`, `add-evidence-memory`, `add-retention-and-retraction`, `add-memory-evaluation` | 7 |
| [add-external-retrieval-benchmarks](../openspec/changes/archive/2026-11-13-add-external-retrieval-benchmarks/proposal.md) | `external-retrieval-benchmarks` (tooling) | `add-canonical-workspace`, `add-evidence-memory`, `add-hybrid-recall`, `add-memory-evaluation` | 8 |
| [add-weighted-lexical-ranking](../openspec/changes/archive/2026-11-13-add-weighted-lexical-ranking/proposal.md) | `lexical-relevance` | `add-canonical-workspace`, `add-evidence-memory`, `add-retention-and-retraction`, `add-hybrid-recall`, `add-external-retrieval-benchmarks` | 9 |
| [add-beir-retrieval-benchmarks](../openspec/changes/archive/2026-11-13-add-beir-retrieval-benchmarks/proposal.md) | `beir-retrieval-benchmarks` (tooling) | `add-external-retrieval-benchmarks`, `add-weighted-lexical-ranking` | 10 |
| [add-weighted-rank-fusion](../openspec/changes/archive/2026-11-13-add-weighted-rank-fusion/proposal.md) | `auxiliary-rank-fusion` | `add-hybrid-recall`, `add-weighted-lexical-ranking`, `add-external-retrieval-benchmarks` | 10 |
| [add-image-attachments](../openspec/changes/archive/2026-11-13-add-image-attachments/proposal.md) | `image-attachments` | `add-canonical-workspace`, `add-evidence-memory`, `add-retention-and-retraction`, `add-asciidoc-documents`, `add-agent-memory-api`, `add-notes-vault` | 10 |
| [extract-headless-engine](../openspec/changes/archive/2026-11-13-extract-headless-engine/proposal.md) | `headless-engine-extraction` (tooling) | `add-verified-decision-kernel`, `add-agent-memory-api`, `add-image-attachments`, `add-weighted-rank-fusion` | 11 |
| [project-versioned-openspec-work](../openspec/changes/archive/2026-11-14-project-versioned-openspec-work/proposal.md) | `versioned-work-projection` (tooling) | `extract-headless-engine` | 12 |
| [verify-candidate-work-slices](../openspec/changes/archive/2026-11-14-verify-candidate-work-slices/proposal.md) | `candidate-slice-local-verification` (tooling) | `project-versioned-openspec-work` | 12 |
| [add-authenticated-import](../openspec/changes/archive/2026-11-14-add-authenticated-import/proposal.md) | `authenticated-import` | `add-evidence-memory`, `add-retention-and-retraction`, `extract-headless-engine` | 12 |
| [add-bounded-query-modes](../openspec/changes/archive/2026-11-14-add-bounded-query-modes/proposal.md) | `bounded-query-modes` | `add-prolog-reasoning`, `add-agent-memory-api`, `extract-headless-engine` | 12 |
| [add-branching-memory-scenarios](../openspec/changes/archive/2026-11-14-add-branching-memory-scenarios/proposal.md) | `branching-memory-scenarios` | `add-memory-evaluation`, `fix-draft-custody` | 12 |
| [fix-draft-custody](../openspec/changes/archive/2026-11-14-fix-draft-custody/proposal.md) | `draft-custody` | `add-workspace-ui`, `add-retention-and-retraction`, `extract-headless-engine` | 12 |
| [add-typed-mcp-tools](../openspec/changes/archive/2026-11-14-add-typed-mcp-tools/proposal.md) | `typed-mcp-tools` | `add-agent-memory-api`, `add-image-attachments`, `extract-headless-engine` | 12 |
| [evaluate-hidden-answer-models](../openspec/changes/archive/2026-11-14-evaluate-hidden-answer-models/proposal.md) | `hidden-answer-evaluation` (tooling) | `add-memory-evaluation`, `extract-headless-engine` | 12 |
| [add-semantic-retrieval](../openspec/changes/archive/2026-11-14-add-semantic-retrieval/proposal.md) | `semantic-retrieval` | `add-hybrid-recall`, `add-weighted-rank-fusion`, `evaluate-hidden-answer-models` | 12 |
| [connect-bounded-model-extractor](../openspec/changes/archive/2026-11-14-connect-bounded-model-extractor/proposal.md) | `bounded-model-extraction` | `add-memory-consolidation`, `evaluate-hidden-answer-models` | 12 |
| [scale-retained-workloads](../openspec/changes/archive/2026-11-14-scale-retained-workloads/proposal.md) | `sustained-workload-scaling` (tooling) | `add-canonical-workspace`, `add-memory-evaluation`, `extract-headless-engine` | 12 |
| [add-vault-index](../openspec/changes/archive/2026-11-14-add-vault-index/proposal.md) | `vault-index` | `add-notes-vault`, `add-note-management`, `extract-headless-engine` | 13 |
| [add-editor-essentials](../openspec/changes/archive/2026-11-14-add-editor-essentials/proposal.md) | `note-editing` | `add-vault-index`, `add-asciidoc-documents`, `fix-draft-custody` | 13 |
| [add-markdown-notes](../openspec/changes/archive/2026-11-14-add-markdown-notes/proposal.md) | `markdown-notes` | `add-editor-essentials`, `add-vault-index`, `add-asciidoc-documents` | 13 |
| [add-folder-vaults](../openspec/changes/archive/2026-11-14-add-folder-vaults/proposal.md) | `folder-vaults` | `add-markdown-notes`, `add-vault-index`, `fix-draft-custody` | 13 |
| [add-note-navigation](../openspec/changes/archive/2026-11-14-add-note-navigation/proposal.md) | `note-navigation` | `add-vault-index`, `add-markdown-notes`, `add-folder-vaults` | 13 |
| [add-notes-first-surface](../openspec/changes/archive/2026-11-14-add-notes-first-surface/proposal.md) | `notes-first-surface` | `add-note-navigation`, `add-memory-consolidation`, `add-agent-memory-api` | 13 |
| [add-structured-views](../openspec/changes/archive/2026-11-14-add-structured-views/proposal.md) | `structured-views` | `add-note-navigation`, `add-markdown-notes`, `add-vault-index` | 13 |
| [add-vault-sync](../openspec/changes/archive/2026-11-14-add-vault-sync/proposal.md) | `vault-sync` | `add-folder-vaults`, `add-notes-first-surface` | 13 |
| [add-desktop-reach](../openspec/changes/archive/2026-11-14-add-desktop-reach/proposal.md) | `desktop-reach` | `add-desktop-visual-system`, `add-desktop-launcher` | 13 |
| [add-rendered-editing](../openspec/changes/archive/2026-11-14-add-rendered-editing/proposal.md) | `rendered-editing` | `add-editor-essentials`, `add-markdown-notes` | 14 |
| [add-paste-and-drop](../openspec/changes/archive/2026-11-14-add-paste-and-drop/proposal.md) | `paste-and-drop` | `add-image-attachments`, `add-rendered-editing` | 14 |

## Phase 0: settle contracts and establish the harness

The [reuse assessment](reuse.md) was reviewed against actual source revisions.
The smallest mapping between Mneme records and the compatible existing
memory/identity cores was assessed per capability and the semantic mismatches
were recorded instead of forcing a dependency; no upstream source was imported.

This phase defined the first versioned Preserves schema, stable IDs, source
references, lifecycle states, time bounds, scope and JSON mapping, and set up
synthetic fixture loading and result reporting. The query envelope was fixed
before multiple adapters started inventing incompatible result shapes.

**Exit evidence:** lossless transport vectors, rejected malformed/cross-scope
references, deterministic encoding checks, and an explicit reuse/adapt/build
decision for each selected core. The evaluation harness can record a failing or
unimplemented capability without reporting it as passing.

## Phase 1: durable evidence and source documents

This phase implemented serialized commands, revision manifests, immutable blobs,
source import, assertion/support lifecycle and retention barriers. It integrated
source-first AsciiDoc editing and the document importer, keeping working-file
publication separate from query visibility.

**Exit evidence:** concurrent stale writers cannot lose updates; interruption at
each commit/publication boundary recovers coherently; citations remain pinned to
exact bytes; retraction distinguishes independent support; forgetting blocks
historical reads and replay before cleanup reports physical completion.

## Phase 2: the first useful memory slice

`mneme-datalog` implements a bounded native Rust rule profile, and `mneme-recall`
implements lexical plus optional structured and local trigram-vector retrieval.
Cozo was evaluated as a Rust engine candidate and is not a dependency; the
observed cases in the [Lion assessment](lion-evaluation.md) informed the rule
semantics, and Lion's JavaScript runtime stays outside the Rust product boundary.
Every build rebuilds from one committed snapshot. The CLI exercises the slice,
and the complete agent transport is phase 3.

**End-to-end acceptance scenario:**

1. Import [the synthetic document](../examples/project.adoc) and bind an entity ID.
2. Commit a source revision, episode and explicitly attributed assertion.
3. Derive a simple relation and recall it with its exact source citation.
4. Correct the assertion with a stale-write check; retain the historical record.
5. Add an independent support and retract one support; explain the result.
6. Forget the source; restart and rebuild indexes; verify it cannot reappear.
7. Repeat under another scope and confirm no content, count or explanation leak.

**Exit evidence:** reproducible fixtures and a baseline report for that scenario,
including partial/timeout behavior. No embeddings or Prolog are required.

## Phase 3: agent and human interfaces

The versioned CLI/MCP command contract and the native Rats/Iced desktop workspace
are implemented, and the UI changes are archived after their acceptance suites
passed. The documented cross-interface exit evidence is recorded in the
[coverage map](implementation-coverage.md) and the acceptance suites.

The phase added the source editor, properties, tables, graph and explanation UI
using the selected Rats native Iced components. All interfaces use the same
command validation, query envelopes, retention barriers and conflict behavior.

**Exit evidence:** the same operation sequence through CLI, MCP and UI yields the
same logical revisions and scope decisions; failure and incomplete-result states
remain visible; an interrupted agent can resume from a cited checkpoint without
claiming an unobserved action succeeded.

## Phase 4: optional semantic recall and consolidation

The phase evaluated embeddings only against the existing lexical/structured
baseline and added evidence-linked summaries and reusable memory proposals with
explicit promotion, expiry and invalidation behavior.

**Exit evidence:** controlled ablations separate retrieval gains from reader
changes; copied summaries do not inflate independent support; source correction
and erasure propagate through consolidated outputs. Report regressions and cost.

## Phase 5: optional Prolog reasoning

The phase evaluated bounded engine adapters against the same snapshot/query
contract. Scryer and SWI were inspected independently; identical predicates,
termination behavior and tabling facilities were not assumed. No reasoning
engine obtains ambient filesystem, network, mutation or authorization
privileges.

**Exit evidence:** deterministic fixture explanations where promised, enforced
cancellation/resource bounds, explicit partial results, and proposals committed
only after ordinary command validation. Datalog and Prolog cannot form an
uncontrolled live feedback loop.

## Phase 12: issue-driven slices

The eleven issue-driven changes extend the archived product and tooling
baselines: authenticated imports; explicit bounded query modes; branching
evaluation scenarios; session-owned draft custody; typed MCP tools; optional
semantic retrieval and bounded model extraction; hidden-answer model
measurement; retained-workload measurement and history bounds; plus versioned
OpenSpec work projection and candidate-slice local verification. Their exact
dependency edges are listed in the table above and `plan.json`.

The 2026-11-14 campaign recorded 340 application Rust tests, warnings-denied
Clippy, scoped formatting, strict Octet clean, full-catalog Octet with 1,699
accepted identities in the same ten families, and strict acceptance with 243
cases passed and every required capability satisfied. The engine recorded 686
Rust tests, warnings-denied Clippy, strict Octet clean, full-catalog Octet with 1,474 accepted
identities and no new or stale findings, and 128 kernel theorems over 47
functions with identical translation and standard axioms only. These are the
reported campaign results; the final source-bound ten-gate controller result is
recorded separately by the integration owner and is not claimed here.

Measurements are bounded conclusions, not general quality claims: semantic
retrieval matched lexical on the measured reader sets and remains opt-in; the
model extractor returned malformed output in all 28 measured calls and does not
replace deterministic consolidation. The #17 manifest-reuse candidate was
rejected because ZFS p95 regressed 18.3% against a frozen 10% limit. The workload
driver and history-bound refusal are implemented, but issue #17's performance
improvement acceptance remains unmet: commit/snapshot cost still grows with
retained state. Optional experiment #5 remains blocked on Noble #37; issues #3,
#4, #6 and #18 also have external dependency blockers and are not claimed as
implemented capabilities.

## Phase 13: a notes application at vault scale

`add-vault-index` is the first slice of making the desktop a notes application
that holds tens of thousands of notes. The pure `mneme-notes` core builds one
index per committed revision of the scope from one engine session and serves the
uncapped sidebar, exhaustive backlinks, link resolution and search from it; the
sidebar renders only the rows on screen; note opens take one engine session and
skip repeated startup recovery. At 1,000 notes a note switch fell from 20–30 s
to at most 0.3 s; at 10,000 notes a switch takes 0.4–0.64 s and a search at most
0.4 s over every note. Commit and snapshot cost still grow with retained records
(issue #17), which is what remains of a 10,000-note switch and of a 1.4 s save.

`add-editor-essentials` gives the source editor what notes users expect: undo
and redo by word, find and replace, AsciiDoc highlighting, `[[` completion from
the vault index and autosave after a two-second pause, with tables and
checklists in the preview. The logic is the pure `mneme_notes::editing` module;
every change still becomes a draft and every commit is the ordinary save.

`add-markdown-notes` makes Markdown a note format beside AsciiDoc, chosen by the
path's extension in the engine and the app. The engine reads front matter
titles and bindings and renders, extracts and binds Markdown without includes
or anchors; the app parses links, highlights, renders, creates and renames
Markdown notes in their own syntax, defaulting new notes to the vault's
majority format.

`add-folder-vaults` opens an existing folder of note files in place, with the
workspace in its hidden `.mneme` directory, imports files other editors add or
change about every six seconds, never reads back Mneme's own pending writes,
and resolves Obsidian links by file name, so an Obsidian vault opens as it is.

`add-note-navigation` adds a quick switcher and command palette, back and
forward, tabs, a folder view, tags, an outline, heading links and Markdown
embeds, rewrites every inbound link when a note is renamed in the same
revision as the move, and deletes a note by forgetting it after a confirmation.

`add-notes-first-surface` shows the note in plain words with engine details
one action away, and adds an inbox where a person reviews the claims agents
proposed and sees what other actors recorded.

`add-structured-views` reads note properties from front matter and AsciiDoc
headers, shows notes as tables and boards from `mneme-view` blocks, moves a
board card by committing its property, and draws the link graph.

`add-vault-sync` shares a folder vault between devices through a file-sync
tool: copies the tool keeps are compared and settled in the inbox, unfinished
git merges are listed, and the workspace stays on each device. The later
slices — memory exchange, three-way merge, direct transport — are designed in
[sync](sync.md).

`add-desktop-reach` packages the shell as a macOS application bundle, zooms
the interface, holds every text color to 4.5:1, and records the
[accessibility](accessibility.md) and [mobile](mobile.md) assessments.

## Phase 14: closing the gaps with Obsidian, Logseq and Notion

The 2026-11-15 gap review filed issues
[#22](https://github.com/OnixResearch/mneme/issues/22) to
[#47](https://github.com/OnixResearch/mneme/issues/47).
`add-rendered-editing` (#22) reads and writes a note in one rendered view: a
clicked part opens as source in place, edits go through the typing path, and
Ctrl+E switches to the whole source.

`add-paste-and-drop` (#23) attaches images pasted from the clipboard or
dropped on the window after the part holding the caret, as one undoable edit,
and opens or imports dropped note files.

## Deferred decisions

The desktop foundation is fixed to [Rats Ratcore and Iced](rats-integration.md).
Exact storage layout, hashing/domain framing, schema language tooling, logic
engine, tokenizer, embedding model and packaging are implementation
decisions to resolve with small compatibility experiments. The public behavior
requirements should survive swapping those adapters. Memory exchange between
devices (designed in [sync](sync.md)), CRDT editing, multi-user service hosting,
a phone build ([mobile](mobile.md)) and a lossless rich block editor need new
proposals.
