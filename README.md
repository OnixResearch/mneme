# Mneme

**A shared knowledge workspace for people and durable external memory for agents.**

Mneme is an OnixResearch project combining editable documents, typed knowledge,
evidence, relational views, and bounded reasoning in one local workspace. A
person can read and correct the same memory that an agent recalls, with each
claim linked to its sources, time, scope, and revision.

## First use

1. Launch **Mneme** from your app launcher, or run `mneme-desktop`.
2. On first launch, before working in the new vault, choose **Open existing
   folder…**. You can also press **Ctrl+K**, type `Open existing folder`, and
   press **Enter**. Enter the full path to your Markdown folder. To reopen the
   folder later, use `mneme-desktop --folder "/absolute/path/to/notes"`. Mneme
   opens the files in place and keeps its workspace in the folder's `.mneme`
   directory.
3. To connect a trusted local agent, create a private `session.json` (mode `0600`)
   with the absolute path to that workspace and only the scope you intend to share:

   ```json
   {"principal":"local-agent","workspace_root":"/absolute/path/to/notes/.mneme","scopes":["user:default"]}
   ```

   Configure the client to launch `mneme agent mcp --session /absolute/path/to/session.json`
   over stdio. Only do this for a client you trust with that scope: the local
   session file supplies the scope allowlist, not a login or read-only restriction.
   See [typed MCP tools](docs/api-evaluation.md#typed-mcp-operation-tools).

<!-- BEGIN GENERATED:STATUS -->
**Status: capture qualification in progress.** [`docs/plan.json`](docs/plan.json) tracks 93 changes (76 product capabilities and 17 tooling capabilities), keeping the 88 implemented and archived changes separate from the 5 active capture changes. Engine pin: [`OnixResearch/mneme-core@fea44148`](https://github.com/OnixResearch/mneme-core) (updated via `just pin-core <rev>`).

Latest Wave 18 scaling measurements (2026-12-10, measured on `mneme-core@c04ed08d`; current engine pin is `mneme-core@fea44148`, [details](docs/benchmarks.md)):

| Metric | Wave 18 Observed | Qualification Caveat |
| --- | --- | --- |
| 10k / 100k `open_note` (ZFS p50 / p95) | `1.387 / 1.953 ms` / `3.455 / 6.082 ms` | `replayed_snapshot_reads = 0`; passes `p50_ratio <= 2×` (`load1 = 29.47–32.80`) |
| 10k / 100k `save` (ZFS p50 / p95) | `14.625 / 28.880 ms` / `72.449 / 255.881 ms` | 10k passes `p95 <= 50 ms`; isolated 100k `save(shared)` `4.260 ms`; loaded ZFS fsync failed 100k gate |
| 100k ZFS `ledger.sqlite3` footprint | `1.5 GiB` | ~2× smaller than Wave 17 via `MMZ2` zstd Merkle-map nodes |
| 4k warm single-record commit (`#17`) | tmpfs `2.275 / 3.524 ms` (-98.0% vs 113.0 ms); ZFS `12.821 / 63.516 ms` | Single-arm loaded-host run (`load1 = 41.04`); paired quiet-host A/B still required |

Wave 18 loaded-host `#169` gate (`load1 = 29.47–32.80`, dirty `vendor/rats`): `passed: false` (9/17 Pass, 5 Fail, 3 Diagnostic); `#169`, `#17`, `#173`, `#172`, and `#182` remain open pending a clean-`vendor/rats`, quiet-host (`load1 < 4.00`) qualification run.
<!-- END GENERATED:STATUS -->

This status does not claim that
every optional experiment improved results or that every declared performance
acceptance was met. The backend is owned by
[OnixResearch/mneme-core](https://github.com/OnixResearch/mneme-core), preserving
its history and pinning the application to one engine revision over public HTTPS
(`just pin-core <rev>`).
Lexical recall weights stems by rarity and remains the default
([results](docs/benchmarks.md)). The 2026-11-14 reader comparison found semantic
retrieval identical to lexical on the measured sets, so semantic mode remains
opt-in; the bounded model extractor produced malformed output in all 28 calls,
so deterministic consolidation remains the default. Wave 18 (`mneme-core@c04ed08d`)
reduced 4k warm single-record commits on tmpfs from `113.0 ms` to `2.28 ms`
(`-98.0%`) and 10k ZFS saves to `14.6 ms`, but a clean-`vendor/rats`, quiet-host
(`load1 < 4.00`) `#169` and paired `#17` A/B qualification run is still required
before closing the scaling gate. These measurements do not
establish broader model quality or formal quiet-host gate closure. The pure
decision kernel from `add-verified-decision-kernel` is what the shells call at
[the decision points below](#the-decision-kernel).

The application workspace owns `mneme-notes`, `mneme-desktop`, `mneme-tablet`,
`mneme-eval` and `mneme-cli`; `crates/mneme-android`, the phone app, is a separate Cargo
workspace over the same library. `mneme-notes` is the functional core of the notes experience (wiki
links, the per-revision vault index, backlinks, search, list windows, tags,
folders, note ranking, back-and-forward history and tabs, link rewrites on
rename, and the editor's undo history, find and replace, highlighting, outline,
link completion, checklists and autosave policy); it performs no I/O, reaches storage only
through its `CatalogSource` port, and the Octet profiles check it as a core
scope.
The engine repository owns twelve backend crates: `mneme-kernel` (pure,
`no_std` decisions), `mneme-core`, `mneme-store`, `mneme-memory`,
`mneme-retention`, `mneme-consolidation`, `mneme-prolog`, `mneme-doc`,
`mneme-datalog`, `mneme-recall`, `mneme-api`, and `mneme-sync`. Together they
implement the versioned record contract, the SQLite/blob workspace coordinator,
attributed evidence and belief policy, scoped retention with resumable cleanup,
source-first document authoring with bounded image preview, Datalog projections,
hybrid recall, consolidation, an optional Prolog adapter, the local agent
API/stdio MCP, the native Rats/Iced desktop shell, and the evaluation harness.
The `mneme` CLI records and inspects a durable workspace, explains claims,
plans and executes retention, imports and previews documents, runs bounded
Datalog, consolidation and Prolog queries, and runs the evaluation suites. See
the [coverage map](docs/implementation-coverage.md) for the obligations with
their current evidence, and the [progress log](docs/implementation-progress.md)
for the verification record and the open items listed below.

Open items are stated where the affected capability is described, and collected
here: scaling issues `#169`, `#17`, `#173`, `#172`, and `#182` remain open
pending an admitted quiet-host (`load1 < 4.00`), clean-`vendor/rats`
qualification run (Wave 18 measured `1.39 ms` / `3.46 ms` `open_note` p50 at
10k / 100k notes and `14.6 ms` `save` p50 at 10k notes on loaded ZFS); a view
holds at most 1,000,000 history entries; the vault
index holds at most 100,000 notes per scope and parses at most 512 KiB of each
note; opt-in fused recall
(lexical plus trigram vector) still ranks below lexical recall alone on
LongMemEval_S and held-out SciFact [retrieval benchmarks](docs/benchmarks.md#weighted-auxiliary-fusion);
the [optional I64 experiment](docs/benchmarks.md#optional-interaction-net-experiment-2026-11-16)
ended NO-GO for runtime adoption (#5), so versioned procedure invocation (#6)
still needs a new adoption decision; issues #3, #4 and #18 remain externally
blocked as recorded in the plan materials;
image support does not include OCR, automatic captions or visual retrieval;
the desktop stops a running page fetch or voice transcription, while every
other dispatched command runs to completion and a second command is refused
until the running one answers; native
screen-reader support is unavailable in the pinned Iced fork; and the kernel
proofs cover the translation of the kernel only, as
[the trusted base](#trusted-base-and-non-claims) records. Project direction
carries a standing delegation policy only as a reference: deciding under it,
live Kiln/Lattice campaign boundaries, current external Cairn state and Memory
Lab context comparisons belong to those owners and have not been run here.

The product is implemented in **Rust**, including the desktop UI, CLI, MCP
service, storage, and reasoning adapters. The UI uses
[brittonr/rats](https://github.com/brittonr/rats), with Ratcore and its native Iced
widgets. Node is development tooling only.

## Design overview

| Layer | Responsibility | Direction |
| --- | --- | --- |
| Documents | Human-authored prose, stable anchors, source references | AsciiDoc and Markdown source editor and bounded preview |
| Typed records | Entities, relations, episodes, assertions, evidence, checkpoints | Versioned Preserves application schema |
| Workspace | Commit revisions, coordinate writes, recover, export | Rust core; SQLite manifests and immutable blobs |
| Relational views | Backlinks, tables, graph traversal, derived relations | Rust Datalog adapter; Cozo candidate and Lion semantics reference |
| Recall | Find eligible evidence and build bounded context | Lexical plus structured retrieval; optional vectors |
| Reasoning | Explore bounded queries and produce explicit proposals | Optional bounded Prolog adapter over one pinned snapshot |
| Interfaces | Read and change one consistent workspace | Rust CLI, local stdio MCP, and Rats/Iced desktop UI |

One committed workspace revision is the authority for queries. Search indexes,
logic-engine databases and UI views are rebuildable projections; stored summaries
remain explicitly derived records with evidence lineage.
Recording a model's assertion does not make that assertion true or accepted.
Deletion and current access rules apply even to historical reads.

The design keeps original evidence under an explicit retention policy, records
independent support for derived conclusions, distinguishes unknown from false,
and makes incomplete retrieval visible. See the [architecture](docs/architecture.md)
for the update protocol and reasoning boundary.

## Read the design

- [Architecture and invariants](docs/architecture.md)
- [Roadmap and dependencies](docs/roadmap.md)
- [Existing OnixResearch cores and upstream reuse](docs/reuse.md)
- [Lion candidate evaluation and observed limits](docs/lion-evaluation.md)
- [Required Rats UI integration and source pin](docs/rats-integration.md)
- [Primary references and source review](docs/references.md)
- [Evaluation fixture, adapter, run, and report schemas](docs/evaluation-schema.md)
- [Retrieval benchmarks: protocol, reproduction and results](docs/benchmarks.md)
- [Decision-workspace interchange measurements](docs/interchange-evaluation.md)
- [Native Mermaid backend measurements](docs/mermaid-evaluation.md)
- [Sharing a vault between devices](docs/sync.md)
- [Packaging for Linux and macOS](docs/packaging.md)
- [Hosted verification gates](docs/hosted-verification.md)
- [Accessibility assessment](docs/accessibility.md) and [mobile assessment](docs/mobile.md)
- [Synthetic document and memory example](examples/README.md)
- [Contributor and agent guidance](AGENTS.md)

## OpenSpec changes

Each change includes a proposal, design, normative requirements and scenarios,
and an implementation task list. The 88 archived required baselines (plus 20
archived optional experiment baselines) are under
[`openspec/specs/`](openspec/specs/README.md); all changes and their archive
paths are recorded in [`docs/plan.json`](docs/plan.json) and
[`docs/experiments.json`](docs/experiments.json).

| Change | Capability |
| --- | --- |
| [add-preserves-record-model](openspec/changes/archive/2026-11-10-add-preserves-record-model/proposal.md) | Typed records, identity, schema evolution, JSON transport |
| [add-canonical-workspace](openspec/changes/archive/2026-11-10-add-canonical-workspace/proposal.md) | Committed snapshots, write coordination, recovery |
| [add-evidence-memory](openspec/changes/archive/2026-11-10-add-evidence-memory/proposal.md) | Sources, assertions, support, time, scope |
| [add-retention-and-retraction](openspec/changes/archive/2026-11-10-add-retention-and-retraction/proposal.md) | Retraction, forgetting, erasure, replay suppression |
| [add-datalog-views](openspec/changes/archive/2026-11-10-add-datalog-views/proposal.md) | Versioned rules, relational views, query completeness |
| [add-hybrid-recall](openspec/changes/archive/2026-11-10-add-hybrid-recall/proposal.md) | Scoped lexical, structured and optional local vector retrieval |
| [add-memory-consolidation](openspec/changes/archive/2026-11-11-add-memory-consolidation/proposal.md) | Evidence-linked summaries and reusable memory candidates |
| [add-prolog-reasoning](openspec/changes/archive/2026-11-11-add-prolog-reasoning/proposal.md) | Optional bounded reasoning and proposed plans |
| [add-asciidoc-documents](openspec/changes/archive/2026-11-10-add-asciidoc-documents/proposal.md) | Source ownership, anchors, includes, safe preview |
| [add-agent-memory-api](openspec/changes/archive/2026-11-10-add-agent-memory-api/proposal.md) | Record, recall, explain, revise, resume, forget |
| [add-workspace-ui](openspec/changes/archive/2026-11-11-add-workspace-ui/proposal.md) | Notes, properties, tables, graph, evidence inspection |
| [add-notes-vault](openspec/changes/archive/2026-11-11-add-notes-vault/proposal.md) | Vault sidebar, note creation, rendered preview, wiki backlinks |
| [add-note-management](openspec/changes/archive/2026-11-11-add-note-management/proposal.md) | Rename, reversible archive/restore, bounded content search |
| [add-desktop-visual-system](openspec/changes/archive/2026-11-11-add-desktop-visual-system/proposal.md) | Themes, component styles, layered shell, reading typography |
| [add-memory-evaluation](openspec/changes/archive/2026-11-11-add-memory-evaluation/proposal.md) | Correctness fixtures and controlled memory evaluation |
| [add-desktop-launcher](openspec/changes/archive/2026-11-11-add-desktop-launcher/proposal.md) | Zero-configuration startup, default workspace/scope, early help |
| [add-octet-lint-gate](openspec/changes/archive/2026-11-11-add-octet-lint-gate/proposal.md) | Pinned consumer lint gate over the core crate |
| [expand-octet-full-workspace](openspec/changes/archive/2026-11-11-expand-octet-full-workspace/proposal.md) | Required lint gate over the whole workspace |
| [add-octet-all-lint-ratchet](openspec/changes/archive/2026-11-11-add-octet-all-lint-ratchet/proposal.md) | Full-catalog lint profile with a committed baseline |
| [add-verified-decision-kernel](openspec/changes/archive/2026-11-12-add-verified-decision-kernel/proposal.md) | Pure decision functions extracted to Lean with Aeneas and proved there |
| [add-external-retrieval-benchmarks](openspec/changes/archive/2026-11-13-add-external-retrieval-benchmarks/proposal.md) | LongMemEval and LMEB retrieval runs through production recall, with a BM25 baseline |
| [add-weighted-lexical-ranking](openspec/changes/archive/2026-11-13-add-weighted-lexical-ranking/proposal.md) | Lexical recall weights stems by rarity with statistics from the readable index |
| [add-weighted-rank-fusion](openspec/changes/archive/2026-11-13-add-weighted-rank-fusion/proposal.md) | Lower trigram influence alongside lexical evidence, with zero-lexical rescue |
| [add-beir-retrieval-benchmarks](openspec/changes/archive/2026-11-13-add-beir-retrieval-benchmarks/proposal.md) | Shared-corpus BEIR evaluation with graded qrels and measured SciFact transfer |
| [add-image-attachments](openspec/changes/archive/2026-11-13-add-image-attachments/proposal.md) | Exact retained PNG/JPEG images in notes, native/HTML preview and scoped MCP reads |
| [extract-headless-engine](openspec/changes/archive/2026-11-13-extract-headless-engine/proposal.md) | Private standalone headless engine with pinned application integration and preserved verification |
| [project-versioned-openspec-work](openspec/changes/archive/2026-11-14-project-versioned-openspec-work/proposal.md) | Versioned, source-bound projection of OpenSpec work and obligations |
| [verify-candidate-work-slices](openspec/changes/archive/2026-11-14-verify-candidate-work-slices/proposal.md) | Bounded local verification of candidate work slices |
| [add-authenticated-import](openspec/changes/archive/2026-11-14-add-authenticated-import/proposal.md) | Authenticated, policy-admitted imports that remain proposed and replay-safe |
| [add-bounded-query-modes](openspec/changes/archive/2026-11-14-add-bounded-query-modes/proposal.md) | Explicit bounded Prolog query modes and truthful completeness |
| [add-branching-memory-scenarios](openspec/changes/archive/2026-11-14-add-branching-memory-scenarios/proposal.md) | Isolated branching-memory scenarios with hidden-answer scoring |
| [fix-draft-custody](openspec/changes/archive/2026-11-14-fix-draft-custody/proposal.md) | Session-owned draft recovery and forget-safe cleanup |
| [add-typed-mcp-tools](openspec/changes/archive/2026-11-14-add-typed-mcp-tools/proposal.md) | Typed MCP read tools sharing the API command/result contract |
| [evaluate-hidden-answer-models](openspec/changes/archive/2026-11-14-evaluate-hidden-answer-models/proposal.md) | Source-only, hidden-answer model evaluation with bounded accounting |
| [add-semantic-retrieval](openspec/changes/archive/2026-11-14-add-semantic-retrieval/proposal.md) | Optional semantic retrieval with explicit fallback and availability |
| [connect-bounded-model-extractor](openspec/changes/archive/2026-11-14-connect-bounded-model-extractor/proposal.md) | Bounded model extraction integrated with consolidation jobs |
| [scale-retained-workloads](openspec/changes/archive/2026-11-14-scale-retained-workloads/proposal.md) | Retained-workload measurement and streaming history bound |
| [add-vault-index](openspec/changes/archive/2026-11-14-add-vault-index/proposal.md) | Per-revision vault index: uncapped list, exhaustive backlinks and search at 10,000 notes |
| [add-editor-essentials](openspec/changes/archive/2026-11-14-add-editor-essentials/proposal.md) | Undo and redo, find and replace, highlighting, link completion, autosave, tables and checklists |
| [add-markdown-notes](openspec/changes/archive/2026-11-14-add-markdown-notes/proposal.md) | Markdown notes in the engine and the desktop: front matter, links, highlighting, reading view |
| [add-folder-vaults](openspec/changes/archive/2026-11-14-add-folder-vaults/proposal.md) | Folders of note files opened in place, external edits imported, Obsidian links by file name |
| [add-note-navigation](openspec/changes/archive/2026-11-14-add-note-navigation/proposal.md) | Quick switcher, command palette, back/forward, tabs, folders, tags, outline, heading links, embeds, relinking renames, deletion |
| [add-notes-first-surface](openspec/changes/archive/2026-11-14-add-notes-first-surface/proposal.md) | Plain-language note chrome with engine details on demand, a proposals inbox and agent activity |
| [add-structured-views](openspec/changes/archive/2026-11-14-add-structured-views/proposal.md) | Note properties from front matter and headers, table and board views, and the link graph |
| [add-vault-sync](openspec/changes/archive/2026-11-14-add-vault-sync/proposal.md) | Sharing a folder vault through a sync tool: conflict copies, unfinished merges, the workspace kept per device |
| [add-desktop-reach](openspec/changes/archive/2026-11-14-add-desktop-reach/proposal.md) | macOS application bundle, interface zoom, readable contrast, accessibility and mobile assessments |
| [add-rendered-editing](openspec/changes/archive/2026-11-14-add-rendered-editing/proposal.md) | Reading and writing a note in one rendered view, one part open as source at a time |
| [add-paste-and-drop](openspec/changes/archive/2026-11-14-add-paste-and-drop/proposal.md) | Attaching images and taking in note files by pasting and dropping them |
| [add-hover-preview](openspec/changes/archive/2026-11-15-add-hover-preview/proposal.md) | Previewing linked notes and heading sections in bounded cards after the pointer rests |
| [add-keyboard-access](openspec/changes/archive/2026-11-15-add-keyboard-access/proposal.md) | Reaching pointer-only note actions from the palette and remembering window settings between runs |
| [add-graph-filters](openspec/changes/archive/2026-11-15-add-graph-filters/proposal.md) | Filtering note graphs, coloring groups by tag or folder, and setting a local graph depth |
| [add-theme-files](openspec/changes/archive/2026-11-15-add-theme-files/proposal.md) | Restyling the window with contrast-checked theme files remembered per vault |
| [add-bookmarks](openspec/changes/archive/2026-11-15-add-bookmarks/proposal.md) | Keeping notes, headings and searches at hand with per-vault bookmarks |
| [add-aliases-and-mentions](openspec/changes/archive/2026-11-15-add-aliases-and-mentions/proposal.md) | Resolving note aliases and listing and linking unlinked mentions |
| [add-note-templates](openspec/changes/archive/2026-11-15-add-note-templates/proposal.md) | Creating and inserting reusable note templates with filled titles, dates and times |
| [add-daily-notes](openspec/changes/archive/2026-11-15-add-daily-notes/proposal.md) | Opening and navigating dated journal notes with per-vault paths and date links |
| [add-vault-tasks](openspec/changes/archive/2026-11-15-add-vault-tasks/proposal.md) | Listing tasks across selected notes and grouping open work into a local-date agenda |
| [add-export-publish](openspec/changes/archive/2026-11-15-add-export-publish/proposal.md) | Exporting committed notes as HTML or PDF and publishing folder- or tag-selected static sites |
| [add-web-clipper](openspec/changes/archive/2026-11-15-add-web-clipper/proposal.md) | Clipping bounded web pages into new Markdown notes with source and capture metadata |
| [add-note-assistant](openspec/changes/archive/2026-11-15-add-note-assistant/proposal.md) | Asking questions over a vault and inserting reviewed assistant drafts |
| [add-version-history](openspec/changes/archive/2026-11-15-add-version-history/proposal.md) | Browsing, comparing and restoring a note's committed version history |
| [add-graph-import](openspec/changes/archive/2026-11-15-add-graph-import/proposal.md) | Importing Logseq graphs and Notion exports with links, properties, database views and reports |
| [add-canvas](openspec/changes/archive/2026-11-15-add-canvas/proposal.md) | Creating Obsidian-compatible canvases with note, text, group and connected cards |
| [add-search-operators](openspec/changes/archive/2026-11-15-add-search-operators/proposal.md) | Searching vaults with bounded operators and reviewing one-revision replacements across notes |
| [add-rich-rendering](openspec/changes/archive/2026-11-15-add-rich-rendering/proposal.md) | Rendering TeX math, footnotes, diagrams and highlighted code in notes |
| [add-keys-and-spelling](openspec/changes/archive/2026-11-15-add-keys-and-spelling/proposal.md) | Spellcheck, Vim mode and remappable keyboard shortcuts |
| [add-richer-views](openspec/changes/archive/2026-11-15-add-richer-views/proposal.md) | Editing property cells and adding typed list, gallery, calendar, formula and relation views |
| [add-record-exchange](openspec/changes/archive/2026-11-15-add-record-exchange/proposal.md) | Exchanging signed memory records across devices with reviewable imports and forget barriers |
| [add-android-companion](openspec/changes/archive/2026-11-15-add-android-companion/proposal.md) | A Gradle-free Android app that reads, searches, captures into and reviews a synced folder vault |
| [add-block-references](openspec/changes/archive/2026-11-15-add-block-references/proposal.md) | Linking, embedding and naming blocks by id, and editing Markdown lists as outlines |
| [add-phone-reading](openspec/changes/archive/2026-11-15-add-phone-reading/proposal.md) | Rendering notes, following links and scrolling by dragging on the Android companion |
| [add-plugin-host](openspec/changes/archive/2026-11-15-add-plugin-host/proposal.md) | Sandboxed WebAssembly plugins with per-vault grants: palette commands, view layouts and importers |
| [add-comment-records](openspec/changes/archive/2026-11-15-add-comment-records/proposal.md) | Comments and mentions as records beside a note, reviewed in the Inbox and shared by scope |
| [add-recognized-text-review](openspec/changes/archive/2026-11-17-add-recognized-text-review/proposal.md) | Recognized text of a note's audio and pages searched at its location, played, outlined and corrected next to its original |
| [add-voice-notes](openspec/changes/archive/2026-11-17-add-voice-notes/proposal.md) | Audio imported and recorded as notes, kept before transcription and transcribed by a pinned local whisper.cpp through durable jobs |
| [add-media-exchange](openspec/changes/archive/2026-11-17-add-media-exchange/proposal.md) | Recordings and other originals too large for a signed bundle carried beside it as verified chunks, shown arriving until whole |
| [add-decision-workspace](openspec/changes/archive/2026-11-18-add-decision-workspace/proposal.md) | Engineering investigations with alternatives, retained attempts, attributed decisions and their exact support and impact, plus passage citations at exact retained revisions |
| [add-project-direction-context](openspec/changes/archive/2026-11-18-add-project-direction-context/proposal.md) | Versioned project direction with exact attempt bindings and a bounded, read-only, current-fenced context for agent handoffs |
| [add-portable-backup](openspec/changes/archive/2026-11-21-add-portable-backup/proposal.md) | Scoped backup of committed history, attachments and memory, and verified fresh restore |
| [project-admitted-baselines-and-native-gates](openspec/changes/archive/2026-11-16-project-admitted-baselines-and-native-gates/proposal.md) | Complete archived capability and baseline history, plus native desktop and installed-package candidate gates |
| [qualify-qwen-reader-candidate](openspec/changes/archive/2026-11-16-qualify-qwen-reader-candidate/proposal.md) | Device-free, identity-bound qualification report for a pinned Qwen reader/extractor candidate |
| [add-obliq-benchmark](openspec/changes/archive/2026-11-17-add-obliq-benchmark/proposal.md) | OBLIQ-Bench latent-attribute retrieval with per-query exclusions and separate gold and pooled judgments |
| [add-datalog-join-planning](openspec/changes/archive/2026-11-26-add-datalog-join-planning/proposal.md) | Deterministic indexed Datalog joins and cardinality-aware greedy rule body planning |
| [add-datalog-free-join](openspec/changes/archive/2026-11-26-add-datalog-free-join/proposal.md) | Worst-case optimal deterministic Free Join sorted-trie evaluator for cyclic Datalog queries |
| [add-datalog-provenance-semiring](openspec/changes/archive/2026-11-26-add-datalog-provenance-semiring/proposal.md) | Algebraic epistemic provenance semiring (`Accepted > Proposed > Rejected`) and bounded Why-Not explanations |
| [add-datalog-mcp-repl](openspec/changes/archive/2026-11-26-add-datalog-mcp-repl/proposal.md) | Session-scoped, read-only, revision-pinned Dynamic Datalog REPL over MCP |
| [add-dbsp-datalog-ivm](openspec/changes/archive/2026-11-26-add-dbsp-datalog-ivm/proposal.md) | DBSP Z-set incremental view maintenance across committed workspace revisions |
| [add-identifier-ingest](openspec/changes/archive/2026-11-26-add-identifier-ingest/proposal.md) | Bibliographic ingestion by arXiv ID or DOI with deterministic citekeys and optional retained PDFs |

Implemented baselines are
[`openspec/specs/typed-records`](openspec/specs/typed-records/spec.md),
[`openspec/specs/workspace-transactions`](openspec/specs/workspace-transactions/spec.md),
[`openspec/specs/portable-backup`](openspec/specs/portable-backup/spec.md),
[`openspec/specs/evidence-memory`](openspec/specs/evidence-memory/spec.md),
[`openspec/specs/memory-retention`](openspec/specs/memory-retention/spec.md),
[`openspec/specs/datalog-views`](openspec/specs/datalog-views/spec.md),
[`openspec/specs/memory-retrieval`](openspec/specs/memory-retrieval/spec.md),
[`openspec/specs/agent-memory-api`](openspec/specs/agent-memory-api/spec.md),
[`openspec/specs/document-authoring`](openspec/specs/document-authoring/spec.md),
[`openspec/specs/memory-evaluation`](openspec/specs/memory-evaluation/spec.md),
[`openspec/specs/memory-consolidation`](openspec/specs/memory-consolidation/spec.md),
[`openspec/specs/prolog-reasoning`](openspec/specs/prolog-reasoning/spec.md),
[`openspec/specs/workspace-interface`](openspec/specs/workspace-interface/spec.md),
[`openspec/specs/notes-vault`](openspec/specs/notes-vault/spec.md),
[`openspec/specs/note-management`](openspec/specs/note-management/spec.md),
[`openspec/specs/desktop-visual-system`](openspec/specs/desktop-visual-system/spec.md),
[`openspec/specs/desktop-launcher`](openspec/specs/desktop-launcher/spec.md),
[`openspec/specs/octet-lint-gate`](openspec/specs/octet-lint-gate/spec.md),
[`openspec/specs/octet-workspace-gate`](openspec/specs/octet-workspace-gate/spec.md),
[`openspec/specs/octet-all-lint-ratchet`](openspec/specs/octet-all-lint-ratchet/spec.md),
[`openspec/specs/verified-decision-kernel`](openspec/specs/verified-decision-kernel/spec.md),
[`openspec/specs/external-retrieval-benchmarks`](openspec/specs/external-retrieval-benchmarks/spec.md),
[`openspec/specs/lexical-relevance`](openspec/specs/lexical-relevance/spec.md),
[`openspec/specs/auxiliary-rank-fusion`](openspec/specs/auxiliary-rank-fusion/spec.md),
[`openspec/specs/beir-retrieval-benchmarks`](openspec/specs/beir-retrieval-benchmarks/spec.md),
[`openspec/specs/image-attachments`](openspec/specs/image-attachments/spec.md),
and
[`openspec/specs/headless-engine-extraction/spec.md`](openspec/specs/headless-engine-extraction/spec.md);
[`openspec/specs/authenticated-import/spec.md`](openspec/specs/authenticated-import/spec.md),
[`openspec/specs/bounded-query-modes/spec.md`](openspec/specs/bounded-query-modes/spec.md),
[`openspec/specs/branching-memory-scenarios/spec.md`](openspec/specs/branching-memory-scenarios/spec.md),
[`openspec/specs/draft-custody/spec.md`](openspec/specs/draft-custody/spec.md),
[`openspec/specs/typed-mcp-tools/spec.md`](openspec/specs/typed-mcp-tools/spec.md),
[`openspec/specs/hidden-answer-evaluation/spec.md`](openspec/specs/hidden-answer-evaluation/spec.md),
[`openspec/specs/semantic-retrieval/spec.md`](openspec/specs/semantic-retrieval/spec.md),
[`openspec/specs/bounded-model-extraction/spec.md`](openspec/specs/bounded-model-extraction/spec.md),
[`openspec/specs/sustained-workload-scaling/spec.md`](openspec/specs/sustained-workload-scaling/spec.md),
[`openspec/specs/vault-index/spec.md`](openspec/specs/vault-index/spec.md),
[`openspec/specs/note-editing/spec.md`](openspec/specs/note-editing/spec.md),
[`openspec/specs/markdown-notes/spec.md`](openspec/specs/markdown-notes/spec.md),
[`openspec/specs/folder-vaults/spec.md`](openspec/specs/folder-vaults/spec.md),
[`openspec/specs/note-navigation/spec.md`](openspec/specs/note-navigation/spec.md),
[`openspec/specs/notes-first-surface/spec.md`](openspec/specs/notes-first-surface/spec.md),
[`openspec/specs/structured-views/spec.md`](openspec/specs/structured-views/spec.md),
[`openspec/specs/vault-sync/spec.md`](openspec/specs/vault-sync/spec.md),
[`openspec/specs/desktop-reach/spec.md`](openspec/specs/desktop-reach/spec.md),
[`openspec/specs/rendered-editing/spec.md`](openspec/specs/rendered-editing/spec.md),
[`openspec/specs/paste-and-drop/spec.md`](openspec/specs/paste-and-drop/spec.md),
[`openspec/specs/hover-preview/spec.md`](openspec/specs/hover-preview/spec.md),
[`openspec/specs/keyboard-access/spec.md`](openspec/specs/keyboard-access/spec.md),
[`openspec/specs/graph-filters/spec.md`](openspec/specs/graph-filters/spec.md),
[`openspec/specs/theme-files/spec.md`](openspec/specs/theme-files/spec.md),
[`openspec/specs/bookmarks/spec.md`](openspec/specs/bookmarks/spec.md),
[`openspec/specs/aliases-and-mentions/spec.md`](openspec/specs/aliases-and-mentions/spec.md),
[`openspec/specs/note-templates/spec.md`](openspec/specs/note-templates/spec.md),
[`openspec/specs/daily-notes/spec.md`](openspec/specs/daily-notes/spec.md),
[`openspec/specs/vault-tasks/spec.md`](openspec/specs/vault-tasks/spec.md),
[`openspec/specs/export-publish/spec.md`](openspec/specs/export-publish/spec.md),
[`openspec/specs/web-clipper/spec.md`](openspec/specs/web-clipper/spec.md),
[`openspec/specs/note-assistant/spec.md`](openspec/specs/note-assistant/spec.md),
[`openspec/specs/version-history/spec.md`](openspec/specs/version-history/spec.md),
[`openspec/specs/graph-import/spec.md`](openspec/specs/graph-import/spec.md),
[`openspec/specs/canvas/spec.md`](openspec/specs/canvas/spec.md),
[`openspec/specs/search-operators/spec.md`](openspec/specs/search-operators/spec.md),
[`openspec/specs/rich-rendering/spec.md`](openspec/specs/rich-rendering/spec.md),
[`openspec/specs/keys-and-spelling/spec.md`](openspec/specs/keys-and-spelling/spec.md),
[`openspec/specs/richer-views/spec.md`](openspec/specs/richer-views/spec.md),
[`openspec/specs/record-exchange/spec.md`](openspec/specs/record-exchange/spec.md),
[`openspec/specs/android-companion/spec.md`](openspec/specs/android-companion/spec.md),
[`openspec/specs/block-references/spec.md`](openspec/specs/block-references/spec.md),
[`openspec/specs/phone-reading/spec.md`](openspec/specs/phone-reading/spec.md),
[`openspec/specs/plugin-host/spec.md`](openspec/specs/plugin-host/spec.md),
[`openspec/specs/comment-records/spec.md`](openspec/specs/comment-records/spec.md),
[`openspec/specs/admitted-work-assurance/spec.md`](openspec/specs/admitted-work-assurance/spec.md),
[`openspec/specs/reader-candidate-qualification/spec.md`](openspec/specs/reader-candidate-qualification/spec.md),
[`openspec/specs/obliq-benchmark/spec.md`](openspec/specs/obliq-benchmark/spec.md),
[`openspec/specs/versioned-work-projection/spec.md`](openspec/specs/versioned-work-projection/spec.md),
and
[`openspec/specs/candidate-slice-local-verification/spec.md`](openspec/specs/candidate-slice-local-verification/spec.md);
their proposals live under `openspec/changes/archive/`.

## Run the desktop

```bash
nix run .
nix run . -- --workspace /tmp/mneme-vault
nix run .#desktop -- --scope user:default
nix run .#cli -- --help
```

`nix run .` launches the desktop notes shell and creates a workspace on first
run. The default workspace is `$MNEME_WORKSPACE` when set, otherwise
`$XDG_DATA_HOME/mneme`, otherwise `~/.local/share/mneme`. The default scope is
`user:default`; `--document <record-id>` opens one note. A missing or empty
workspace directory is initialized, while a non-empty directory without a
ledger is refused rather than overwritten. `nix run .#cli` exposes the command
line, MCP server, and evaluation harness from the same package.

## Install

```bash
nix profile add 'git+ssh://git@github.com/OnixResearch/mneme?ref=main#default'
nix profile upgrade mneme
```

The package puts `mneme` and `mneme-desktop` on the profile's `PATH` and
installs `share/applications/mneme.desktop`, so the desktop shell appears in
application launchers. The window's application id is `mneme`, which matches
the entry. On macOS the package also installs `Applications/Mneme.app`; see
[packaging](docs/packaging.md) for what has and has not been verified there.
Windows is not supported. Evaluating the flake over its pinned SSH URLs needs
GitHub SSH access: the engine repositories are public, while Rats is private.
[Hosted verification](docs/hosted-verification.md) fetches the public inputs
over HTTPS without changing the pins.

The shell lays itself out for the width it is given: three panes side by side
from 1,112 logical pixels, and below that a narrower notes list beside the
main pane with the context pane under it. Half of a laptop screen under a
tiling compositor is in the second range. The window asks for at least
676 × 560. Ctrl+=, Ctrl+- and Ctrl+0 zoom the interface from 80% to 200%, as
far as the window still holds that layout.

## Android companion

`crates/mneme-android` is a NativeActivity app on the same `mneme-desktop`
library (`shell::mobile`): it opens a folder vault on shared storage, by
default `/sdcard/Sync/Mneme`, and lists, opens, searches and captures notes in
one pane with Back, and opens the Inbox. A note opens rendered by the
desktop's renderer, its links open the notes they name, and dragging scrolls;
formulas and diagrams do not draw on the phone yet. It needs Android's all-files access
for that folder and keeps the folder's workspace in its own storage, so a sync
tool such as Syncthing carries only the note files. Build, sign and install it
without Gradle, with the Android SDK (build-tools 35), NDK r29 and the
`aarch64-linux-android` Rust target installed:

```bash
ANDROID_HOME=... ANDROID_NDK_HOME=... JAVA_HOME=... \
  bash tools/build-mneme-android.sh --verify --device <adb-serial>
```

The [mobile assessment](docs/mobile.md) records what the phone build reuses
and what it does not do yet.

## Plugins

A plugin is a folder `<configuration directory>/plugins/<name>/` (by default
`~/.config/mneme/plugins/<name>/`) holding `manifest.json` and `plugin.wasm`, a
core WebAssembly module that imports only `input`, `output` and `read_note` from
module `mneme` and exports its `memory` and `mneme_run`. The manifest names the
plugin and asks for capabilities: `notes.read`, `proposals.write`,
`palette.command` with its commands, `view.layout` with a layout title, and
`import.files` with an importer title. Palette → **Plugins…** lists what is
installed and what each asks for; ticking capabilities and pressing **Grant**
lets a plugin run in this vault, with those capabilities, for its current code
only. A plugin's note edits wait in the Inbox and its imports wait for
**Create these notes**; nothing it returns commits by itself. Each call runs in
the wasmi interpreter with limited fuel and memory, off the UI thread; plugins
run on the desktop only. The
[design](openspec/changes/archive/2026-11-15-add-plugin-host/design.md) and
[baseline](openspec/specs/plugin-host/spec.md) give the requests, answers and
limits.

## Comments

The **Comments** tab beside a note lists its threads: write a comment (`@name`
mentions someone), reply under it and **Resolve** it. Comments are records,
so writing, replying and resolving never change the note; each comment pins
the text it was written about, and after an edit it says it is about an
earlier version. Comments from another device or from an agent wait in the
Inbox, marked when they mention you, until **Accept** shows them beside the
note or **Dismiss** keeps them out of sight; an accepted resolution resolves
the comment it names. An agent comments through the agent API's `record`
command, which takes only a proposed comment naming the agent itself.

Records travel between devices by scope with `mneme exchange`: a device exports
the scopes it names, and imports from a peer only the scopes it trusts that
peer for, refusing a bundle that carries any other scope and naming it.

```bash
mneme exchange trust --issuer laptop --public-key <hex> --scope user:default
mneme exchange export <workspace> <shared-folder> --device phone --scope user:default
mneme exchange import <workspace> <shared-folder> --device phone
```

The [design](openspec/changes/archive/2026-11-15-add-comment-records/design.md)
and [baseline](openspec/specs/comment-records/spec.md) give the records, the
review and the sharing rules.

## Measure retrieval

`mneme eval benchmark` scores recall on public retrieval benchmarks read from a
local copy of the data: each history, scene or shared corpus is committed to a
scratch workspace and ranked by production recall, next to a BM25 baseline on
the same documents.

```bash
mneme eval benchmark longmemeval --data longmemeval_s_cleaned.json \
  --dataset-revision <revision> --granularity session --report session.json
mneme eval benchmark lmeb --task-dir lmeb/Dialogue/LoCoMo \
  --dataset-revision <revision> --report locomo.json
mneme eval benchmark beir --data-dir beir/scifact --split test \
  --dataset-revision <revision> --report scifact.json
```

Lexical recall weights English stems by rarity. On LongMemEval_S sessions it
reaches 0.890 NDCG@10 against 0.900 for BM25 over the same terms (0.769 before
the weighting); on the six LMEB dialogue tasks it is within 0.042 of that BM25
or ahead of it (ConvoMem). [Retrieval benchmarks](docs/benchmarks.md) has the
pinned revisions, every table, the before-and-after comparison, the agreement
checks against the reference code, and the limits.

## Attach images

Open a note in the desktop, enter a **Local PNG/JPEG path** and optional
**Caption**, then choose **Attach image** and **Save**. The note stores a
revision-pinned `image::mneme-image:SOURCE/REVISION[caption]` reference; the
original bytes remain available after the external file moves. Imports are
limited to 8 MiB encoded and 16,777,216 pixels. Native and HTML previews obey
scope and current forget barriers, including for historical note revisions.

`mneme image import --help` and `mneme image read --help` describe the CLI.
Agents use the scoped MCP tool `mneme_image` to receive actual PNG/JPEG image
content. Captions are authored searchable text, not machine interpretations:
there is no OCR, automatic captioning or image embedding. See
[image usage and verification](docs/ui-evaluation.md#pinned-image-attachments)
and the [agent contract](docs/api-evaluation.md).

## Voice notes

The desktop's **Media** tab (Alt+7) records the default audio input or imports
a WAV, FLAC, MP3 or Ogg Vorbis file as a voice note: the original is kept with
its note before anything is recognized, and a recording interrupted by the
program stopping is offered for recovery. With a recognizer configured, each
original's **Transcribe** runs a local whisper.cpp in the background; the
transcript is recognized text, searched and played at its interval and
corrected in place. The flake pins a recognizer:

```bash
nix build .#voice-recognizer
mkdir -p ~/.config/mneme && cp result/recognizer.json ~/.config/mneme/
mneme audio import <workspace> memo.flac --scope user:default
mneme audio transcribe <workspace> mneme-audio:SOURCE/REVISION --scope user:default
```

[Voice notes](docs/voice-notes.md) gives the formats and limits, the
recognizer's settings and identity, measured results, licenses and known
limitations.

## Exchange media

`mneme exchange` also carries recordings and other originals too large for a
signed bundle: the export writes each original over 64 KiB, up to 256 MiB,
beside the bundle as 1 MiB chunks in the device's directory of the shared
folder. An import checks each chunk that has arrived against the digest the
bundle signed for it and keeps it outside the vault; the original, its
recognized text and their records come in together once the whole original
checks out. Until then the Media tab shows the original as arriving, with the
parts received. A damaged chunk is reported and waits to be replaced, and a
recording forgotten on its device is refused and what arrived of it removed.
Upgrade every device that shares the folder first: an older importer stops at
a bundle whose originals travel beside it.
[Media exchange](docs/media-exchange.md) gives the folder layout, limits,
states and known limitations.

## Back up a vault scope

`mneme workspace backup` saves the committed notes, retained history,
attachments, and memory records in one chosen scope. `mneme workspace
restore-backup` verifies the archive and creates a new workspace; it does not
overwrite a destination or copy live SQLite files. See [backup and
restore](docs/sync.md#scoped-vault-backup-and-restore) for commands, omissions,
and the handling of older backups after a forget.

## Investigate decisions

**Research** (Alt+8) holds engineering investigations: the question, the
alternatives considered, attempts including failed ones, attributed decisions
and the claims they rest on, with each claim's independent support and what a
changed assumption or withdrawn evidence leaves standing. Alt+Shift+Enter opens
a decision's exact evidence and Alt+Left returns to it. Select committed text
in a note and **Cite selected passage…** to cite its exact retained revision and
byte range; a selection that holds unsaved text is refused. Cairn ADRs are
captured as their owner reports them and never accepted here. `mneme research`
offers the same operations. [Decision workspace](docs/decision-workspace.md)
gives the commands, shortcuts and limits.

## Hand off project direction

The **Direction** tab and `mneme direction` record a project's direction as
versioned memory (objective, interpretation, exact references, open questions
and the reason for each change) and bind native attempts to the revision they
used. `mneme direction context`, and the MCP tool `mneme_direction_context`,
return a bounded read-only context for a returning agent, selected under the
current access, correction and forgetting rules, with its omissions stated.
[Direction context](docs/direction-context.md) gives the API, query and limits.

## Develop with Nix

The [Nix flake](flake.nix) and [lockfile](flake.lock) pin Nixpkgs and the Rust
overlay. [rust-toolchain.toml](rust-toolchain.toml) selects Rust **1.99.1** with
Cargo, Clippy, rustfmt, rust-analyzer, and Rust sources. The shell includes Node 22
for OpenSpec **1.17.0**, SQLite, OpenSSL, pkg-config, Git, and just.
The pinned [Octet](https://github.com/OnixResearch/octet) flake supplies
`cargo-octet` in the shell; it is a development/CI tool, not an application
dependency.

A Nix garbage collection removes the shell's pinned tools unless a root points
at them; [the development guide](development.md#keep-the-shells-tools-rooted)
shows the `nix build .#devShells.x86_64-linux.default --out-link <path>` command
that keeps them.

```bash
nix develop
just check
just rust-test
just acceptance-dev
just proofs
just specs
```

`just check` keeps the planning checks and adds Rust formatting and Clippy.
`just rust-test` runs the locked application workspace tests and doctests.
`just proofs` runs the kernel proof gate owned by the exact selected engine.
The completion workflow also verifies the engine's own Rust and lint gates;
shrinking the application workspace does not drop backend verification.
`just acceptance` is the strict behavioral gate: it runs every registered suite
against `acceptance/required-capabilities.json` and exits non-zero unless every
required product capability passes, so a failed, skipped, unimplemented or
missing required case fails the run. `just acceptance-dev` runs the same
harness with `--allow-incomplete`, which tolerates only unimplemented or
skipped suites: it still exits non-zero on a failing case and records the gaps
in the report.

GitHub Actions runs the Specifications gate on every pull request and push to
`main`. On `main`, a passing Specifications job is followed by the ten
completion gates through the same `node scripts/loop-state.mjs verify`
controller when a read-only Rats deploy key is configured.
[Hosted verification](docs/hosted-verification.md) names the documented subset,
the repository secret and the public input transports.

### Octet lint gate

```bash
cargo octet check
nix run .#octet -- check
nix build .#checks.x86_64-linux.octet
nix build .#checks.x86_64-linux.octet-all
```

Octet is pinned by revision in `flake.lock` and provides two required
`nix flake check` gates over the full workspace with
`--all-targets --all-features`:

- `octet` runs the consumer deny profile in `dylint.toml` and must stay clean.
- `octet-all` registers the full lint catalog (`dylint-all.toml`, 77 lints; the
  runner declares 18 of them allow-by-default, and the profile raises them) and
  compares the run against the committed `octet-baseline.json`. Findings are
  matched by stable identity: a finding absent from the baseline fails the
  check. The profile also raises `excessive_file_length_max` from the 300-line
  default to 5000, so long cohesive modules are not reported there.

`octet-baseline.json` is the ratchet's accepted-debt ledger, not a statement
that the catalog is clean; the recorded counts are updated by the integration
owner and are reported in the [progress log](docs/implementation-progress.md)
rather than duplicated here. Individual source sites also carry reasoned
`#[allow(...)]` attributes for a named lint; those waivers sit outside the
baseline. The gate standard is the one in
`openspec/specs/octet-all-lint-ratchet/spec.md`.

Octet is AGPL-3.0-or-later tooling used only as an external lint runner; its
source is not copied into Mneme.

The `mneme` binary can be exercised directly:

```bash
cargo run -p mneme-cli -- transport check fixtures/evaluation/typed-records/records/entity.json
cargo run -p mneme-cli -- record validate fixtures/evaluation/typed-records/records/entity.json
cargo run -p mneme-cli -- record digest fixtures/evaluation/typed-records/records/assertion-proposed.json
cargo run -p mneme-cli -- record show fixtures/evaluation/typed-records/records/assertion-proposed.json
cargo run -p mneme-cli -- workspace init /tmp/mneme-workspace
cargo run -p mneme-cli -- workspace status /tmp/mneme-workspace
cargo run -p mneme-cli -- workspace commit /tmp/mneme-workspace command.json
cargo run -p mneme-cli -- workspace snapshot /tmp/mneme-workspace
cargo run -p mneme-cli -- workspace recover /tmp/mneme-workspace
cargo run -p mneme-cli -- workspace publish /tmp/mneme-workspace
cargo run -p mneme-cli -- workspace barrier /tmp/mneme-workspace
cargo run -p mneme-cli -- workspace export-ledger /tmp/mneme-workspace --out ledger.pr
cargo run -p mneme-cli -- workspace restore /tmp/mneme-workspace --ledger ledger.pr
cargo run -p mneme-cli -- workspace backup /tmp/mneme-workspace --scope project:cedar --out vault.mneme-backup
cargo run -p mneme-cli -- workspace restore-backup /tmp/mneme-restored --archive vault.mneme-backup
cargo run -p mneme-cli -- memory explain /tmp/mneme-workspace <assertion-id>
cargo run -p mneme-cli -- memory beliefs /tmp/mneme-workspace --scope project:cedar --at 2026-11-10T00:00:00Z
cargo run -p mneme-cli -- memory query /tmp/mneme-workspace --scope project:cedar --rules rules.json --relation derived
cargo run -p mneme-cli -- memory consolidate /tmp/mneme-workspace --scope project:cedar --job-key job-1
cargo run -p mneme-cli -- memory prove /tmp/mneme-workspace --scope project:cedar --goal 'path(a, b)' --rules rules.json
cargo run -p mneme-cli -- memory retain /tmp/mneme-workspace prune --scope project:cedar --actor author --idempotency-key prune-1 --source <source-id> --dry-run
cargo run -p mneme-cli -- memory audit /tmp/mneme-workspace <operation-id>
cargo run -p mneme-cli -- document import /tmp/mneme-workspace examples/project.adoc --scope project:cedar --actor author --idempotency-key doc-1 --dry-run
cargo run -p mneme-cli -- document preview /tmp/mneme-workspace <document-id>
cargo run -p mneme-cli -- document bind /tmp/mneme-workspace <document-id> --entity <entity-id> --scope project:cedar --actor author --idempotency-key bind-1
cargo run -p mneme-cli -- eval list
cargo run -p mneme-cli -- eval run --allow-incomplete
cargo run -p mneme-desktop -- [--workspace DIR | --folder DIR] [--scope user:default] [--document <document-id>] [--render-shell DIR]
```

These commands implement typed-record transport/validation/content identity, the
durable commit/read/recovery path, attributed evidence/belief explanation,
scoped retention planning/cleanup and ledger export/restore, bounded Datalog
queries, consolidation jobs that commit proposals, bounded Prolog queries
against the engine named by `MNEME_SCRYER_PROLOG` (the packaged CLI defaults it
to the pinned Scryer 0.10.0), and source-first document import/binding/preview.
The desktop command opens the native notes shell: a vault sidebar with note
creation and quick filter that lists every note in the scope and renders only
the rows on screen, AsciiDoc or Markdown notes chosen by the file extension
(new notes take the picked or majority format), a rendered view of either
format where clicking a paragraph, heading, list, table or code block opens
its source in place (arrows move between parts, Escape renders them all, and
Ctrl+E switches to the whole source),
`[[wiki-link]]` resolution with exhaustive committed backlinks and content
search served from one per-revision index of the scope, an editor with AsciiDoc
and Markdown highlighting, undo and redo (Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y), find and replace
(Ctrl+F), `[[` link completion and autosave after a two-second pause, a
rendered view that shows tables, toggles checklist items and shows Markdown
`![[Note]]` embeds, images attached by pasting (Ctrl+V takes a clipboard image
or copied image files) or by dropping them on the window, dropped Markdown or
AsciiDoc files opened or imported as notes, a quick switcher (Ctrl+O), a command palette (Ctrl+K), back and
forward (Ctrl+Alt+Left/Right), up to eight tabs (Ctrl+W closes one), a folder
view and tag filter in the sidebar, an Outline tab, `[[Note#Heading]]` links
that open at the heading, renames that rewrite every inbound link in the same
revision, deletion that forgets a note after a confirmation, an Inbox of the
claims agents proposed (accept or reject each with an optional reason) and of
what other actors recorded, the copies a sync tool kept when two devices
changed one note (compare them, keep one version or both) and notes left with
git merge markers, note properties edited in the Properties tab,
`mneme-view` table and board views whose cards move between lanes, a link
graph (Graph), and a context panel with, under the Memory tab, bounded tables, graphs, claim/evidence inspection,
proposal decisions, checkpoint/resume context, and cancellable recall. Without
`--document`, the first note in the scope opens. `--folder DIR` opens a folder
of Markdown or AsciiDoc files (an Obsidian vault, for example) in place: the
workspace lives in `DIR/.mneme`, notes stay plain files in the folder, and
files added or changed by other editors are imported about every six seconds;
[sharing such a folder between devices](docs/sync.md) works through a file-sync
tool, with each device keeping its own workspace. `--render-shell DIR` renders
the shell headlessly, prints the region evidence and exits, which is how the
shell is checked without a display server.

The 2026-11-15 gap review against Obsidian, Logseq and Notion added: hover
cards for wiki links, Links-tab entries and graph notes; palette commands for
every pointer-only action and a window that remembers its zoom, theme and
sidebar; graph filters, tag or folder groups and a local graph depth;
contrast-checked theme files; bookmarks of notes, headings and searches; note
aliases and a list of unlinked mentions; templates under `templates/` and daily
notes (Ctrl+Alt+D); task lists and an agenda (`layout: tasks`,
`group: agenda`); HTML and PDF export of a note and static-site export of a
folder or tag; a web clipper and a note assistant that run only through an
operator-configured worker; each note's version history with comparison and
restore (the History tab); Logseq graph and Notion export import; JSON Canvas
boards; search operators (`tag:`, `path:`, `file:`, `line:`, `task:open`,
quoted phrases, `OR`, `-term` and a bounded regex subset) with a reviewed
replacement across notes in one revision; highlighted code, footnotes, TeX
math and Mermaid flowcharts and sequence diagrams in the rendered view;
spellchecking with a Hunspell dictionary, an optional Vim mode and remappable
shortcuts; editable table cells, typed properties, formulas, rollups and list,
gallery and calendar views; signed exchange of memory records between
devices with `mneme exchange`, carrying recordings and other large originals
beside them as verified chunks; an [Android companion](#android-companion)
over a synced folder; and block references: `[[Note#^id]]` links and embeds,
Logseq's `((uuid))`, **Copy block link**, and Markdown lists that indent,
move, collapse and zoom as outlines. Each feature's limits are listed in
[the coverage record](docs/implementation-coverage.md#open-items-and-limits).

Prolog is on by default in the Nix package: its `mneme` wrapper sets
`MNEME_SCRYER_PROLOG` to the pinned, conformance-tested Scryer 0.10.0 unless the
caller already set it. Set the variable to another executable to select that
engine, or to an empty value to turn reasoning off; without an engine the
command fails with an explicit message instead of falling back. A Cargo build
outside the development shell has no default engine. The agent API and MCP
server do not configure an engine, so `reason.query` there reports reasoning as
unavailable. The profile is positive, allowlisted and
uncertified; [the Prolog evaluation](docs/prolog-evaluation.md) records what
that means. Consolidation commits proposed assertions only; nothing on that
path accepts one.

Optional direnv integration is supplied by `.envrc`; enable it with `direnv allow`
if you use direnv. See the [development guide](development.md) for checks,
platform coverage, the application package, and the difference between planning
checks and behavioral acceptance.

## Run the implementation loop

Read [the loop guide](docs/implementation-loop.md), then launch your installed
`omp` from this checkout inside `nix develop`. Enter this in OMP:

```text
/loop 100 --until 'bash scripts/loop-stop.sh' Read and execute prompts/implement-mneme.md. Resume the next dependency-ready implementation slice from repository state.
```

The [full prompt](prompts/implement-mneme.md) covers the implemented capabilities,
Rust/Nix builds, acceptance evidence, and recovery between iterations. The stop
condition distinguishes verified completion from a recorded blocker. A repeat
budget ending does not imply completion.

## Work with the specifications

Inside the Nix shell, use `just specs`, `just planning` (`node scripts/check-planning.mjs`),
and `just status`. All specification validation runs directly on Node 22+ stdlib
in `scripts/openspec.mjs` with zero npm dependencies.

`node scripts/check-planning.mjs` runs OpenSpec strict validation plus local link,
capability, task, repository-policy, and tooling checks. It validates the design
artifacts, not a running system. No global OpenSpec installation, npm lockfile,
or generated assistant skill is required.

## The decision kernel

The engine repository's `crates/mneme-kernel` is a pure, total decision core: `no_std`, no
dependencies, no I/O, no clock and no ambient state. Shells gather facts and
take the decision from the kernel at these points instead of re-deriving it
inline:

| Decision | Kernel items | Shell caller |
| --- | --- | --- |
| Commit and replay | `admission::decide_commit`, `admission::decide_replay`, `admission::same_request` | store commit transaction, `Workspace::replay_outcome` |
| Publication | `publish::decide_publication`, `publish::should_attempt` | store publication, recovery, `publish_pending` |
| Purge | `purge::decide_working`, `purge::decide_blob` | store retention purge |
| Cleanup accounting | `cleanup::is_settled`, `needs_attempt`, `physically_complete`, `summarize` | store location states, retention receipts and resume |
| Restore | `restore::may_serve`, `restore::decide_ledger` | store open, read, commit, publish, export, ledger application |
| Scope | `isolation::reference_allowed`, `content_readable`, `revision_scope_allowed`, `record_visible`, `revision_scope_structural`, `blob_claim_allowed` | memory validation and views, recall, Datalog, store record validation |
| Lifecycle | `claim::transition_allowed`, `required_decision`, `kind_eq`, `decision_backs`, `revision_admissible` | memory validation and belief computation |
| Report aggregation | `verdict::severity`, `merge`, `case_status`, `aggregate`, `acceptance_satisfied` | evaluation report aggregation |
| Completeness | `completeness::answer_complete`, `absence_established`, `combine_coverage` | Datalog results, recall, Prolog negative guard |
| Budgets | `budget::charge`, `remaining`, `within` | Datalog, recall, document include and preview limits |
| Spans | `extent::excerpt_window`, `span_length`, `span_in_text`, `is_continuation`, `floor_boundary` | span arithmetic, memory explanations, recall quotes |
| Digests | `hashing::digest_eq`, `optional_digest_eq` | record, source and manifest digest equality |
| Text | `text::is_lower_hex`, `is_canonical_relative_path`, `is_safe_atom`, `path_step` | identifier and digest parsing, working paths, Prolog term rendering and request validation |

A kernel change is made in `mneme-core`, not in a duplicate local source tree.
It is not complete until the translation is regenerated and the proofs are
re-checked in that repository:

```bash
node scripts/verify-kernel-proofs.mjs --update   # rewrite proofs/kernel/MnemeKernel.lean
just proofs                                      # verify translation, inventory and axioms
```

The engine's `proofs/kernel` holds the Charon/Aeneas Lean translation
(`MnemeKernel.lean`, generated and never edited), thirteen proof files under
`MnemeKernelProofs/`, `inventory.json`, `lakefile.toml`, `lake-manifest.json`
and `lean-toolchain`. The gate re-runs the extraction from
`crates/mneme-kernel`, requires the result to be byte-identical to the committed
translation, refuses escape hatches, builds the proofs with the pinned Lean
toolchain, and requires every inventoried theorem to exist with exactly its
inventoried statement, every public kernel function to be the subject of a
theorem, and every theorem to depend only on Lean's three standard axioms. Its
last recorded result is `KERNEL-PROOFS: 128 theorems over 47 kernel functions;
translation identical; standard axioms only`.

Pins: Charon and Aeneas at revision `505b6ca35217e7be5c96c3e2f8045edfbdf47291`
(flake input `aeneas`), the Aeneas Lean library at
`1238879f9ea550512096e9bf8bd6fe7407b3eaef`, Lean 4.35.0, and the Mathlib
revision that library pins (`proofs/kernel/lake-manifest.json` in the engine).
The engine's dev shell
provides `charon`, `aeneas`, `lean` and `lake`, and sets
`MNEME_EXTRACTION_TOOLCHAIN_BIN` for Charon's own nightly. A fresh proof checkout
needs network access for Lake to fetch the dependencies at the committed
`lake-manifest.json` revisions; do not run `lake update` just to build them.
Mneme's `just proofs` checks its Cargo/Nix pins and source hash, copies the locked
source to a writable temporary tree, and runs the engine's verifier there.
An optional `MNEME_CORE_PROOF_CHECKOUT` can reuse an existing `.lake` cache only
when that checkout is clean and its HEAD equals the selected engine revision.
No sibling checkout is required or used implicitly.

### Trusted base and non-claims

The proofs cover the translation of the kernel only. They trust rustc's meaning
of the kernel source, Charon and Aeneas, the Aeneas Lean library's model of
scalars, slices and loops, Lean's kernel, the Mathlib lemmas used, and the
32-byte-digest to two-word conversion in `mneme-core`. They do **not** prove
that a shell passes true facts to the kernel or performs the effect the kernel
decided; that remains the responsibility of the shell's own tests.

## Boundaries

Before implementing overlapping memory policy, assess the existing OnixResearch
cores described in [reuse](docs/reuse.md). This repository introduces the
workspace and application boundary; it does not assume those cores are already
compatible or copy their source. Network collaboration, CRDT editing, a
lossless rich block editor and learned embeddings remain outside the current
implementation.

## License

Except where otherwise noted, Mneme is dual-licensed under the MIT License or
Apache License 2.0, at your option. See [LICENSE](LICENSE), [MIT](LICENSE-MIT),
and [Apache-2.0](LICENSE-APACHE). Separate dependencies and third-party material
keep their own license terms.
