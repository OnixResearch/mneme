# Roadmap and dependency plan

Eighty-two changes (sixty-eight product capabilities and fourteen tooling
capabilities) are implemented and archived. Phase 20 remains active.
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
| [add-hover-preview](../openspec/changes/archive/2026-11-15-add-hover-preview/proposal.md) | `hover-preview` | `add-rendered-editing`, `add-structured-views` | 14 |
| [add-keyboard-access](../openspec/changes/archive/2026-11-15-add-keyboard-access/proposal.md) | `keyboard-access` | `add-desktop-reach` | 14 |
| [add-graph-filters](../openspec/changes/archive/2026-11-15-add-graph-filters/proposal.md) | `graph-filters` | `add-structured-views` | 14 |
| [add-theme-files](../openspec/changes/archive/2026-11-15-add-theme-files/proposal.md) | `theme-files` | `add-desktop-visual-system` | 14 |
| [add-bookmarks](../openspec/changes/archive/2026-11-15-add-bookmarks/proposal.md) | `bookmarks` | `add-note-navigation`, `add-note-management` | 14 |
| [add-aliases-and-mentions](../openspec/changes/archive/2026-11-15-add-aliases-and-mentions/proposal.md) | `aliases-and-mentions` | `add-markdown-notes`, `add-vault-index`, `add-note-navigation` | 14 |
| [add-note-templates](../openspec/changes/archive/2026-11-15-add-note-templates/proposal.md) | `note-templates` | `add-note-navigation`, `add-rendered-editing` | 14 |
| [add-daily-notes](../openspec/changes/archive/2026-11-15-add-daily-notes/proposal.md) | `daily-notes` | `add-note-templates` | 14 |
| [add-vault-tasks](../openspec/changes/archive/2026-11-15-add-vault-tasks/proposal.md) | `vault-tasks` | `add-structured-views`, `add-rendered-editing` | 14 |
| [add-export-publish](../openspec/changes/archive/2026-11-15-add-export-publish/proposal.md) | `export-publish` | `add-image-attachments`, `add-folder-vaults`, `add-markdown-notes` | 14 |
| [add-web-clipper](../openspec/changes/archive/2026-11-15-add-web-clipper/proposal.md) | `web-clipper` |  | 14 |
| [add-note-assistant](../openspec/changes/archive/2026-11-15-add-note-assistant/proposal.md) | `note-assistant` | `connect-bounded-model-extractor` | 14 |
| [add-version-history](../openspec/changes/archive/2026-11-15-add-version-history/proposal.md) | `version-history` | `fix-draft-custody`, `add-editor-essentials`, `add-rendered-editing` | 14 |
| [add-graph-import](../openspec/changes/archive/2026-11-15-add-graph-import/proposal.md) | `graph-import` | `add-notes-vault`, `add-markdown-notes`, `add-structured-views` | 14 |
| [add-canvas](../openspec/changes/archive/2026-11-15-add-canvas/proposal.md) | `canvas` | `add-folder-vaults`, `add-note-navigation` | 14 |
| [add-search-operators](../openspec/changes/archive/2026-11-15-add-search-operators/proposal.md) | `search-operators` | `add-vault-index`, `add-note-management`, `add-folder-vaults`, `fix-draft-custody` | 14 |
| [add-rich-rendering](../openspec/changes/archive/2026-11-15-add-rich-rendering/proposal.md) | `rich-rendering` | `add-rendered-editing`, `add-asciidoc-documents` | 14 |
| [add-keys-and-spelling](../openspec/changes/archive/2026-11-15-add-keys-and-spelling/proposal.md) | `keys-and-spelling` | `add-editor-essentials`, `add-keyboard-access` | 14 |
| [add-richer-views](../openspec/changes/archive/2026-11-15-add-richer-views/proposal.md) | `richer-views` | `add-structured-views`, `add-image-attachments`, `add-rendered-editing` | 14 |
| [add-record-exchange](../openspec/changes/archive/2026-11-15-add-record-exchange/proposal.md) | `record-exchange` | `add-vault-sync`, `add-authenticated-import` | 14 |
| [add-android-companion](../openspec/changes/archive/2026-11-15-add-android-companion/proposal.md) | `android-companion` | `add-folder-vaults`, `add-vault-sync`, `add-notes-first-surface` | 14 |
| [add-block-references](../openspec/changes/archive/2026-11-15-add-block-references/proposal.md) | `block-references` | `add-rendered-editing`, `add-vault-index` | 14 |
| [add-phone-reading](../openspec/changes/archive/2026-11-15-add-phone-reading/proposal.md) | `phone-reading` | `add-android-companion`, `add-rendered-editing`, `add-rich-rendering` | 14 |
| [add-plugin-host](../openspec/changes/archive/2026-11-15-add-plugin-host/proposal.md) | `plugin-host` | `add-workspace-ui`, `add-note-navigation`, `add-structured-views` | 14 |
| [add-comment-records](../openspec/changes/archive/2026-11-15-add-comment-records/proposal.md) | `comment-records` | `add-authenticated-import`, `add-vault-sync`, `add-record-exchange`, `add-workspace-ui`, `add-agent-memory-api` | 14 |
| [project-admitted-baselines-and-native-gates](../openspec/changes/archive/2026-11-16-project-admitted-baselines-and-native-gates/proposal.md) | `admitted-work-assurance` (tooling) | `project-versioned-openspec-work`, `verify-candidate-work-slices` | 15 |
| [qualify-qwen-reader-candidate](../openspec/changes/archive/2026-11-16-qualify-qwen-reader-candidate/proposal.md) | `reader-candidate-qualification` (tooling) | `evaluate-hidden-answer-models`, `connect-bounded-model-extractor` | 15 |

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

`add-hover-preview` (#28): Resting on a wiki link, a Links-tab entry or a graph note opens a card after a short delay.
The card shows the committed start of the note, or only the linked heading section, with a bounded size.
Missing, ambiguous and unavailable heading targets say why; moving between links restarts the delay without a storage read.

`add-keyboard-access` (#43): The command palette can move each board card, compare and settle conflicted notes, remove note properties, and open notes drawn in the graph.
Zoom, theme and sidebar mode are remembered in the user's configuration directory and restored when the window starts again.
A damaged settings file leaves the defaults in place, remains unchanged and is reported to the reader.

`add-graph-filters` (#34): Both graph scopes can filter by title or path words, `tag:name` and `path:text`, and can include or hide orphaned and archived notes.
Grouping colors notes by their first tag or folder, with a legend, without changing their layout.
The local graph reaches one, two or three links; its filter, switches, grouping and depth are kept per vault.

`add-theme-files` (#40): Theme files in the configuration directory can set the six palette roles for dark mode, light mode or both.
Mneme checks each supplied mode against its palette contrast rules, refuses invalid colors or unreadable combinations with the reason, and leaves the current theme unchanged.
The palette lists available theme files and Mneme's own theme, and each vault remembers its choice.

`add-bookmarks` (#29) keeps chosen notes, headings and sidebar searches in the Bookmarks section.
The palette bookmarks the open note, the heading containing the caret, or the current sidebar query and mode.
Readers can open, reorder and remove rows; saved searches run again against the current index.
Per-vault settings preserve bookmarks across restarts, and stable document IDs follow renamed notes while missing notes remain removable.

`add-aliases-and-mentions` (#27) resolves Markdown and AsciiDoc aliases in wiki links, switcher search and link completion while keeping duplicate names ambiguous.
The Links tab scans other committed notes for bounded whole-word mentions outside links and code, with source, line and excerpt.
A guarded Link action commits one selected occurrence and refuses draft or stale sources; renaming preserves links written through retained aliases.

`add-note-templates` (#26): Notes below `templates/` remain openable from the switcher and folder tree but stay out of ordinary note projections.
The palette creates notes from templates with filled title/date/time variables and preserved front matter, or inserts the filled body as one undoable edit.

`add-daily-notes` (#25): Open today's note with the local date, create it from `templates/Daily.md` when available, and use previous/next commands to move among existing dates without creating gaps.
Set a safe journal folder and date-path format per vault; date-only wiki links resolve to matching daily notes.
The shell reads the host TZif zone and reports a UTC fallback once when no zone can be decoded; `Ctrl+Alt+D` opens today's note.

`add-vault-tasks` (#32): A `layout: tasks` view lists checklist items from selected notes with their note, open or done status, and supported dates.
`group: agenda` organizes open tasks as overdue, today, upcoming, or undated by the local date; ticking the open note is undoable, while another note is committed only when it has no unsaved changes.

`add-export-publish` (#36): Users can export a committed note as self-contained HTML or bounded PDF from the desktop palette.
A folder or tag can produce an indexed static site with relative note links and copied pinned images.
Exports include only selected committed notes in the active vault scope; outside-set wiki targets remain plain text.
PDF export reports WinAnsi substitutions and notices for raster images and dynamic views it omits.

`add-web-clipper` (#45): A user can submit a page URL from the desktop palette through an operator-configured, bounded fetcher.
Mneme selects readable article content and saves it as a new Markdown note with the final URL and capture time.
Images remain links, and the HTML import function can also be called by another producer; no browser extension is included.

`add-note-assistant` (#41) adds an opt-in assistant for note search and writing.
Ask uses bounded note passages and lists sources, marking those cited by the answer.
Summaries and selection drafts appear as proposals; Insert creates one undoable unsaved edit, and Discard leaves the note unchanged.
The operator supplies the bounded worker profile; missing configuration and worker errors are reported.

`add-version-history` (#31) lists a note's retained commits with engine-sourced time, actor and size changes, and pages older versions on demand. Readers can compare an earlier source with the current text and restore it by saving a new revision. Unsaved edits block restore, and forgotten sources stay out of history and comparisons.

`add-graph-import` (#42): Imports Logseq pages and dated journals as Markdown notes, with namespace folders, usable links and page properties.
Converts Notion Markdown pages and CSV databases into cleaned notes, property-bearing rows and table views.
Opens a report note listing converted items, retained syntax, omissions and failed commits.

`add-canvas` (#35) reads and writes Obsidian-compatible JSON Canvas 1.0 files.
Folder-vault canvases stay beside notes; workspace canvases use Mneme's settings directory.
Users can create and open canvases, move and resize cards, connect cards with edges, and edit text.
Note cards open their notes; Mneme renames, archives and restores update matching file paths.

`add-search-operators` (#30): Search note titles, paths, tags, checklist tasks, and matching lines with bounded operators.
Page through vault results and see when a source or search bound prevents completeness.
Review literal replacements across notes before committing them in one revision.

`add-rich-rendering` (#24) adds lexical highlighting for common languages, linked Markdown and AsciiDoc footnotes, and Iced-rendered TeX and supported Mermaid diagrams.
Malformed or unsupported constructs remain visible with a reason, and the documented input limits bound the work.

`add-keys-and-spelling` (#44) marks misspelled words in source editors and offers bounded corrections and a per-vault user word list.
Optional Vim normal, insert and visual-line modes map supported motions and edits to source and rendered-part editors.
Window settings remap application shortcuts; conflicts with commands or text-widget chords are reported and ignored.

`add-richer-views` (#33): Readers edit ordinary property cells directly; editing the open note is one undoable source change, while edits to another note respect its draft guard.
Views now include list, gallery and fixed-month calendar layouts beside tables, boards and tasks. Gallery covers use pinned images and identify unavailable targets.
Vault settings can declare text, number, date, checkbox, list and link properties. A bounded formula language and relation rollups calculate values, and views explain when limits or evaluation errors leave results incomplete.

`add-record-exchange` (#39): Devices can export authored memory records as signed bundles in a user-managed shared folder. Each device trusts peers locally, imports claims as reviewable proposals, and retains decisions as records. Note references resolve by path and exact content digest; forget barriers are applied before records so older bundles cannot restore erased sources.

`add-android-companion` (#37) moves the desktop shell into the `mneme-desktop` library and adds a NativeActivity Android app built without Gradle. On a phone it opens a folder vault on shared storage, such as a Syncthing folder, with all-files access; lists, opens, searches and captures notes in a one-pane layout with Back; and opens the Inbox. Each folder's workspace lives in the app's private storage through the engine's external working tree, so the sync tool sees only note files.

`add-block-references` (#46) names a paragraph, heading or list item in the
note's own text (Obsidian's `^id`, Logseq's `id::`, AsciiDoc's `[#id]`) and
resolves `[[Note#^id]]`, `![[Note#^id]]` and Logseq's `((uuid))` through the
note index. **Copy block link** adds an id only when the block has none. In the
rendered view Markdown lists edit as outlines: Tab and Shift+Tab indent and
outdent an item with its children, Alt+Shift+Up and Down move it, a toggle
collapses it and Ctrl+. zooms into it.

`add-phone-reading` (#37) makes the Android companion show a note rendered
rather than as source (headings, links, lists, tables, highlighted code,
quotes and footnotes) through the desktop's renderer, now in the library.
Tapping a link opens that note and Back returns through the notes the links
left; dragging scrolls a long note or the list without tapping what it
started on.

`add-plugin-host` (#40) runs sandboxed plugins in the desktop window. A
plugin is a core WebAssembly module with a manifest, kept in the plugins
folder of Mneme's configuration directory and run by the wasmi interpreter
with fuel and memory limits and three host functions. The reader grants its
capabilities per vault in the Plugins panel, and changed code asks again.
Granted plugins add palette commands, lay out views and convert picked files;
their note edits wait in the Inbox and their imports wait for confirmation.

`add-comment-records` (#47) adds comments as records. A comment names its
note, the text revision it was written about and the actors it mentions;
replies and resolutions are later records, and an edited note marks older
comments. The Comments tab writes, replies and resolves; comments from other
devices or agents wait in the Inbox until accepted or dismissed. The record
exchange exports only the scopes a device names and refuses bundles in scopes
a peer is not trusted for. Mneme stays single-writer: no live co-editing.

## Phase 15: assurance follow-ups

`project-admitted-baselines-and-native-gates` (#1, #2): the work projection
records every archived change, baseline requirement and archived task as
source-digested history without creating ready work, and candidate profiles
gain two gates: the production desktop driven with real input in an Xvfb
vault, and the `.#default` package run from its store path in an empty
environment. A host without the display tools or Nix reports those gates
unavailable. Kiln and Lattice still own intake, trusted capture and
acceptance.

`qualify-qwen-reader-candidate` (#19): a Qwen3.8-27B reader and extractor
candidate is pinned by artifact, runtime, prompt, schema and decoding
identity, and a device-free report records it as `INCONCLUSIVE`. The owner
did not authorize a live run, so no Qwen outcome was observed and
deterministic consolidation remains the default.

`add-obliq-benchmark` (#48): `mneme eval benchmark obliq` measures latent-attribute
retrieval on OBLIQ-Bench tasks from a local dataset copy, with per-query
exclusions applied before scoring and gold and pooled judgments kept as
separate conditions. Five full-corpus runs are reported in
[benchmarks.md](benchmarks.md#obliq-bench-2026-11-17).

`add-recognized-text-review` (#50): vault search finds the recognized text of
a note's audio memos and pages at its time interval or page region, and the
Media tab plays a passage, outlines a region, compares alternatives and
corrects a passage in place, keeping the machine output it replaced. Media
still transferring between devices is shown since phase 17's media
exchange.

## Phase 16: voice notes

`add-voice-notes` (#51): audio is imported from a file or recorded on the
desktop as an original kept with its note before anything is recognized; an
interrupted recording is recovered. A configured whisper.cpp recognizer,
pinned by `packages.voice-recognizer`, transcribes it through durable
recognition jobs into recognized text located on the original, so search,
playback and corrections work as for any recognized text. Live dictation,
speaker separation and accelerated backends are later capabilities.

## Phase 17: media exchange

`add-media-exchange` (#50, mneme-core #5): record exchange carries
recordings and other originals too large for a signed bundle beside it, as
chunks the receiving vault verifies against the bundle's signed manifest and
keeps outside the vault until the whole original checks out. The Media tab
shows such an original as arriving; its transcript and recognition records
arrive with it, and forgetting reaches a transfer in flight. A network
transport and requests for a single original are later capabilities.

## Phase 18: decisions and direction

`add-decision-workspace` (#20): engineering investigations hold their
alternatives, retained attempts and attributed decisions with the exact claims
behind them, each claim's independent support and what a changed assumption
leaves standing; native Cairn ADRs are shown as their owner reports them.
Passages of retained notes are cited at their exact revision and byte range.
`add-project-direction-context` (#21): a project's direction is versioned
memory with exact attempt bindings, and a returning agent receives a bounded,
read-only context selected under current access, correction and forgetting
rules. Kiln's standing-policy decisions and live campaigns stay with Kiln.

## Phase 19: portable backup

[`add-portable-backup`](../openspec/changes/archive/2026-11-21-add-portable-backup/proposal.md)
(#60) moves one committed scope and its retained history, attachment bytes,
and memory records into a fresh workspace. Its omission report distinguishes
material excluded by scope, retention, or schema support. It does not merge
into an existing vault or synchronize a live database.

## Phase 20: capture qualification

Handwriting pages, editable ink, live dictation, Android capture and the
capture evaluation have distinct OpenSpec changes. Their checked tasks record
device-free evidence separately from native and real-model outcomes. These
changes are active; candidate packaging is not physical device qualification.

## Deferred decisions

The desktop foundation is fixed to [Rats Ratcore and Iced](rats-integration.md).
Exact storage layout, hashing/domain framing, schema language tooling, logic
engine, tokenizer, embedding model and packaging are implementation
decisions to resolve with small compatibility experiments. The public behavior
requirements should survive swapping those adapters. Memory exchange between
devices (designed in [sync](sync.md)), CRDT editing, multi-user service hosting,
a phone build ([mobile](mobile.md)) and a lossless rich block editor need new
proposals.
