# Desktop UI evaluation

Status: 2026-11-12. `add-workspace-ui`, `add-notes-vault`,
`add-note-management`, `add-desktop-visual-system`, and `add-desktop-launcher`
are implemented, their `ui/*`, `ui/notes`, `ui/note-management`, `ui/visual`,
and `ui/launcher` acceptance suites pass, and all are archived. This document
records the evaluated foundation, all implemented slices, and the remaining
explicit limitations (notably the pinned Iced release's lack of a native
accessibility tree).

## Foundation choice

The user-selected foundation is Ratcore and the native `iced-widgets` family
from `brittonr/rats`, pinned to revision
`6be26efd727611b10232fb6657653ea2b15ff651`. The application uses the Iced
family already selected by those widgets rather than importing a second GUI
runtime. `crates/mneme-desktop` depends on both libraries and contains a
native Iced application; `cargo run -p mneme-desktop -- --workspace ...`
opens a real window. This is desktop evidence, not browser or mobile evidence.

The integration follows `docs/rats-integration.md`:

- Ratcore accepts typed projections and explicit intents; it does not access
  SQLite or the network.
- The Mneme adapter owns canonical IDs, revision and generation checks, and
  command construction.
- Projection component IDs are labelled as projection identities. They are
  never presented as canonical record IDs.
- No default network service, Node service, or JavaScript frontend is used.
  Persistent edits pass through the workspace transaction coordinator and the
  document coordinator; the UI does not write the database directly.

### Nix source pin

The Rats source is private and its Cargo workspace uses workspace inheritance.
A hermetic Git URL dependency cannot resolve that inheritance through Cargo's
Git checkout, and a Nix source build has no network. Mneme therefore keeps the
reviewed Rats source as a pinned `builtins.fetchTree` source with an explicit
Git revision and NAR hash. Nix package/check derivations copy that source to
`vendor/rats` in the unpacked build tree before Cargo runs, and
`Cargo.toml` excludes that vendored tree from the Mneme workspace. The ignored
local `vendor/rats` symlink used for development points at the same reviewed
checkout; it is not committed.

`nix build --no-link .#default` built the native desktop package after this
wiring (`mneme-0.1.0`, 2026-11-11). The source pin is still a private-source
dependency: a fresh machine needs read access to `brittonr/rats`, and the
pinned source must be reviewed again before changing its revision.

## Implemented local slice

| Task | Implemented behavior | Executable evidence | Result |
| --- | --- | --- | --- |
| 1.1 | Native Rust/Nix consumer, Rats and Iced source family, source preview, no default network or direct database write | `nix build --no-link .#default`; `rats_theme_and_iced_headless_render_are_available_to_mneme`; source boundary audit in this document | passed for the local slice |
| 1.2 | Drafts persisted outside the workspace, revision-bound source, sanitized source preview, diagnostics, restart recovery | `draft_survives_restart_without_becoming_committed_source`; `invalid_draft_keeps_diagnostics_and_committed_state` | passed |
| 1.3 | Typed property controls, explicit binding/source edits, property delete, no silent unsupported coercion | `property_edit_preserves_source_and_revalidates_stale_selection`; `binding_change_is_an_explicit_source_edit_not_a_property_edit`; `unsupported_values_are_read_only_and_render_as_typed_data` | passed |
| 1.4 | Persistent idempotency key per draft, conflict presentation, external working-file protection, post-commit fault recovery | `save_is_idempotent_for_the_same_draft_intent_and_conflicts_on_external_edit`; `external_working_edit_is_recoverable_and_does_not_replace_committed_source`; `accepted_revision_survives_post_commit_fault` | passed for the local slice |
| 1.5 | Snapshot-to-Rats projection, distinct component/canonical IDs, stale revision and generation revalidation before intents | `generation_change_invalidates_a_live_projection_selection`; model tests assert the `ui-test` projection identity; `edit_property` and binding handlers reject stale selections | passed |

The preview is deliberately escaped: source is rendered as text, not interpreted
HTML or Markdown extensions. Diagnostics use bounded line/column messages.
Unsupported Preserves values (bytes, maps, sets, records, sequences, symbols)
remain visible typed values but have no edit control; no fallback JSON
coercion exists.

### Draft storage and recovery

Drafts live under the workspace's `.mneme-ui/drafts/` directory, outside the
committed workspace content, named `<document record id, lowercase hex>.json`.
The directory is registered with the store as a retention participant
(`{ name: "mneme-desktop-drafts", storage_role: "document-keyed-files",
supports_invalidation/supports_purge/checks_generation: true,
inventory_locator: ".mneme-ui/drafts" }`) whenever a workspace opens, so
retention plans one `participant-file` location per affected document and
forgetting a document purges its persisted draft.
`forget_drops_the_retained_draft_and_every_snippet` asserts that the file is gone
after a forget.

Saving publishes the working file only after the external-edit and generation
checks. A failed validation keeps the draft and committed source separate. A
lost response or a fault after the ledger commit is recovered through
`Workspace::replay_outcome` with the draft's request fingerprint: the stored
outcome is accepted only when the fingerprint matches, so the accepted revision
is retained instead of resubmitted and a different request under the same key is
a conflict. When the committed base moved under an unsaved draft, the shell
offers rebase, discard, or save-as-a-copy rather than an overwrite
(`a_draft_behind_an_unrelated_commit_rebases_instead_of_stranding`,
`a_draft_that_conflicts_can_be_discarded_or_saved_as_a_copy`).

The source editor also exposes **Find drafts**. This action runs
`WorkspaceController::available_drafts()` through the existing background
command lifecycle and stores its bounded result in shell state; rendering only
reads that cache and does not inspect the filesystem. Each candidate shows its
document ID, session (or `legacy`), version, artifact kind, and a short plain
text source preview. Incomplete inventories and diagnostics are shown rather
than presenting a partial list as complete. **Recover this exact version** is
an explicit user action routed through
`WorkspaceController::recover_draft(candidate)`. It is available only for
persisted final versions; interrupted temporaries and quarantined artifacts are
displayed for diagnosis, not recoverable as source. The current draft must be
saved or discarded before selecting another. If newer source input arrives
while recovery is running, the returned controller is not adopted and the
typed editor text remains authoritative. Reopening the already-open document
uses its existing controller's refresh path, preserving that window's session
lease instead of opening a duplicate controller.

Focused shell regressions: `shell_lists_and_explicitly_recovers_a_selected_draft_version`
and `late_draft_recovery_does_not_replace_text_typed_while_it_runs`. These
tests are source changes only in this integration slice; verification is owned
by the integration parent.

## Interaction verification

### Pinned image attachments

Open a note, enter a **Local PNG/JPEG path** and optional **Caption**, then
choose **Attach image**. Import commits the exact image bytes separately and
appends `image::mneme-image:SOURCE/REVISION[caption]` to the latest unsaved
draft. Typing during import is preserved. Save explicitly to commit the note;
the background refresh/rebase handles the image import's new workspace revision.
The compact layout stacks the path above the caption/button row.

Native preview decodes outside the view function and uses Iced RGBA image
handles, at most eight distinct images and 64 MiB of cached pixels per note.
Images preserve aspect ratio without a fixed empty-height band; long pins wrap
inside the source pane. Escaped brackets/backslashes in captions have the same
meaning in native and HTML preview. A stale document, scope or eligibility
generation cannot receive an old image delivery. A generation change clears
pixels; unavailable images retain their caption and an **Image unavailable**
marker, never a filesystem or network fallback.

Verification used the actual release window under Xvfb at 1200×900 and
720×867: attach, type, save, restart after renaming the external PNG, and
forget while pixels were cached. CLI/MCP historical reads withheld the
forgotten pin. An independently retained reference to the same bytes remained
visible, and retention correctly reported shared bytes rather than complete
physical cleanup. The host's native accessibility connection was unavailable;
this is Linux/X11 visual evidence, not screen-reader, browser or mobile evidence.

The implementation does not perform OCR, generated captioning, semantic image
retrieval or visual question answering. Captions remain authored text; a note's
image macro is not a typed evidence-ancestry edge.

`crates/mneme-desktop/tests/headless.rs` renders a real Iced widget tree with
the pinned Rats theme through `iced_widgets::headless::HeadlessSurface`, without
a display server, and checks non-white pixels and a content digest. The source
preview itself is the `text` widget over `preview_label`, so hostile
`<script>`, HTML, and URL text remains plain text. The external smoke test
launched the compiled binary under `Xvfb` against a real temporary workspace and
`xwininfo` reported a mapped window titled `Mneme`; the process was then
stopped. That observation was manual and left no script or artifact, so the
executable evidence for the shell is the headless render test and the `ui/*`
suites. The smoke unsets the host `WAYLAND_DISPLAY` so winit selects the Xvfb
X11 display rather than the user's Wayland session.

## Revision, scope, and erasure invalidation (task 2.1)

`ViewMetadata` is the shared identity of an authorized view: workspace
revision, scope, eligibility/erasure generation, serialized-record schema
version, rule version, and index version. `DocumentState` and
`WorkspaceProjection` expose the same fields, and the desktop status line shows
them. A direct document view uses `PRODUCTION_SCHEMA_VERSION`,
`rule_version = "none"`, and `index_version = "direct-workspace"` because it
reads canonical records directly rather than a stored rule/index projection.

Scope is checked before any document bytes are returned. Opening a document
whose document record or pinned source revision belongs to a different scope
returns `Denied`; projection rows are filtered to the authorized scope.
`WorkspaceController::view_metadata()` reports the fresh current metadata
without using the cached state.

The controller caches three panel values with the view: the committed source
preview, bounded projected rows, and bounded plain-text source snippets.
`refresh()` invalidates rows and snippets, reloads the document through the
scoped loader, and rebuilds the cache only on success. If a forgotten source or
document, a scope denial, or another current-authorization failure prevents the
reload, it clears the source, rows, snippets, diagnostics, path, title, and
entity, marks the view `UNAVAILABLE`, and exposes only the reason. The preview
renderer refuses to include the draft or source in that state, the editor and
property panels are not rendered, and draft/save/property actions are rejected.
The native application also polls fresh view metadata every two seconds and
performs the same invalidation when the revision or erasure generation changes;
the explicit Refresh action remains available.

| Task | Implemented behavior | Executable evidence | Result |
| --- | --- | --- | --- |
| 2.1 | Shared revision/scope/schema/rule/index/generation metadata; scoped document/source loading; cache invalidation and unavailable presentation | `opening_a_document_outside_the_view_scope_is_denied`; `erasure_invalidates_cached_preview_rows_and_snippets`; `generation_change_invalidates_a_live_projection_selection`; `view_metadata` assertions | passed |

The erasure scenario uses the real retention coordinator to forget the
document's source, then verifies that the previously cached preview, rows, and
snippets no longer contain the source text, that the generation advanced, and
that a new draft is denied. This is current-authorization invalidation, not a
claim that a later panel can safely migrate a historical cache.

## Bounded entity table (task 2.2)

The workspace view includes a bounded entity table over the current authorized
scope. Columns are the sorted union of authored entity property symbols plus a
computed `Bound documents` column. Row identity remains the canonical entity
ID, with the projection/component ID carried separately; the UI displays both
the label and canonical ID.

`TableQuery` accepts a filter, one typed sort, an offset, and a page size.
Filters are bounded to 128 Unicode scalar values and searched case-insensitively
over the row label and rendered cell text. Page size is bounded to 50 rows
(default 10). Sorting uses the preserved typed `Value`, with canonical IDs as a
deterministic tie-break, rather than lexical display order. Every page reports
the exact filtered `total_matching`, its offset/size, and
`OrderingCoverage::LoadedPage`; the coverage label always says that ordering
covers loaded rows only, even when the page contains every matching row.

Authored scalar cells carry an explicit `TableCellMapping { entity, property }`.
The UI parses edited text back through the existing typed value (string, boolean,
arbitrary decimal integer, or double) and calls `WorkspaceController::edit_table_cell`,
which revalidates the page metadata and routes through `Documents::edit_entity_property`.
No cell writes the database directly. Unsupported values, absent properties, and
computed cells have no mapping. The computed `Bound documents` value is derived
from document-to-entity bindings and is displayed read-only with an explanation
to edit the bound documents or authored properties; selecting it never enables
mutation.

The table panel provides a filter input, sortable column headers with non-color
arrow markers, Previous/Next page controls, stable row/cell selection, a typed
cell editor for authored mappings, and read-only explanations for computed or
unsupported cells. A page from a stale revision/generation is rejected by the
table command path, and the document revalidation timer reloads the table after
revision or erasure changes.

| Task | Implemented behavior | Executable evidence | Result |
| --- | --- | --- | --- |
| 2.2 | Bounded filter/sort/paging; stable row identity; typed authored-cell mapping; computed read-only cells; page-local ordering label | `table_pages_sort_the_full_result_and_label_that_coverage`; `table_computed_cells_are_read_only_and_authored_cells_use_explicit_mapping`; `table_panel_renders_bounded_rows_and_computed_cells`; typed integer parsing assertion | passed |

Known table limits: columns are not user-selectable, grouping is not
implemented, and a table page cannot be used after its revision/generation
changes. The computed `Bound documents` cell has an explanatory route rather
than a dedicated document inspector, which belongs with the later evidence
panels.

## Bounded entity graph (task 2.3)

The graph is a bounded, entity-only traversal of canonical `Relation` records
from the document-bound root entity. `GraphQuery` carries a root, node limit,
edge limit, and depth limit; defaults are 25 nodes, 50 edges, and depth 3, with
hard caps of 100 nodes, 200 edges, and depth 8. Breadth-first traversal is
stable by canonical relation ID. Nodes and edges use separate projection IDs
from their canonical record IDs.

Each edge carries available provenance: relation record ID, immutable revision,
recorded time/order, scope, relation type, properties, and an explicit
explanation that it is a canonical relation record rather than a derived-rule
claim. Relations whose endpoints are not both in-scope entities are counted as
omitted rather than shown. Each node carries its authored properties, bound
document IDs, and associated assertion/evidence IDs; the node inspector shows
these and marks absent linked records as "none in this bounded view".

Coverage reports node/edge/depth truncation flags and the declared limits. Its
label always states that omitted nodes and edges are not evidence of absence,
including when the traversal is within limits. The native panel lists stable
node and edge buttons, opens node/edge details, and displays the coverage and
scope/revision metadata.

| Task | Implemented behavior | Executable evidence | Result |
| --- | --- | --- | --- |
| 2.3 | Bounded BFS graph, stable node/edge IDs, canonical edge provenance, node entity/evidence details, node/edge/depth coverage and non-existence disclaimer | `graph_bounds_nodes_and_depth_without_claiming_absent_edges`; `graph_panel_renders_nodes_edges_and_coverage` | passed |

Known graph limits: this slice renders canonical entity relations, not optional
Datalog-derived edges; derived-edge explanations remain tied to the Datalog
evaluation surface. The node inspector lists associated evidence IDs but the
full claim/evidence inspector with spans is task 2.4.

## Claim and evidence inspector (task 2.4)

`WorkspaceController::claim_inspector` and `evidence_inspector` return a
`ClaimInspector` for one canonical claim or evidence target. The inspector uses
the pinned memory policy explanation; it does not promote a proposed claim or
invent display-only state. The explanation is bounded to 32 nodes and 2048
excerpt bytes, and the result records whether it was truncated.

The available inspector exposes:

- claim lifecycle, stance, origin, asserted-by, subject, predicate, value,
  record revision, and scope;
- valid time and recorded time/revision order as separate fields;
- decisions with kind, outcome, actor, and rationale;
- each evidence record's support/challenge relation, origin, exact source
  revision, byte span, availability, withdrawn/eligible state, and ancestry
  roots;
- exact UTF-8 excerpt bytes only when the source is retained; non-UTF-8 bytes
  are identified by byte count rather than replaced with invented text;
- deduplicated ancestry roots, independent-support count, and shared-ancestry
  flag;
- bounded derivation alternatives with rule ID/version, eligibility, and
  reasons.

Raw source pruning keeps the claim available while marking each evidence item
`pruned` and withholding its excerpt. Retraction remains an inspectable claim
with lifecycle `retracted` and retained evidence. Explicit forget of the source
or claim produces `ClaimInspector::Unavailable` with a reason and no claim or
source content. Assertion, evidence, source, decision, derivation, and ancestry
records are scope-checked before their details are returned.

The graph node inspector now offers buttons for associated claims and evidence;
the native claim panel shows the fields above, uses text labels (not color) for
withdrawn/eligible/truncated states, and renders exact excerpts as plain text.

| Task | Implemented behavior | Executable evidence | Result |
| --- | --- | --- | --- |
| 2.4 | Bounded claim/evidence inspection, separate valid/recorded time, exact source spans, deduplicated ancestry and corroboration, derivations, scope checks, pruning/retraction/forget states | `claim_inspector_reports_times_spans_and_deduplicated_ancestry`; `claim_inspector_distinguishes_source_pruning_and_explicit_forget`; `claim_inspector_shows_retraction_separately_from_missing_source`; `inspector_panel_renders_times_status_and_corroboration` | passed |

Known inspector limits: the view is claim-centric rather than a separate
historical-revision browser; excerpts are capped at 2048 bytes; and non-UTF-8
excerpts are reported by length rather than shown as raw bytes. The display
does not claim OS screen-reader coverage.

## Proposal inspection and decisions (task 3.1)

The claim/evidence inspector doubles as the proposal view for a proposed
assertion, matching the existing `proposal.inspect` API behavior. Opening the
view is read-only: it shows the proposed change (subject, predicate, value,
stance, origin, asserted-by), base/workspace revision, supporting evidence and
source availability, the affected entity, decisions, and validation findings
such as missing evidence, ineligible/withdrawn evidence, non-retained sources,
or truncated explanation context.

Accept and Reject are explicit controls with a rationale field. The controller
builds a decision record and the next assertion revision, then commits both
through `Memory::commit_at_base` at the inspected base revision. Decision and
revision IDs and the idempotency key are deterministic from the action, claim,
base revision, and actor. Accept produces lifecycle `accepted`; Reject produces
an inspectable lifecycle `retracted` claim with a retraction decision and
outcome `retracted`, so rejection is not confused with forgetting.

The command rejects a proposal whose inspected revision or erasure generation
has changed, leaving canonical state untouched and returning an actionable
conflict. Reopening the proposal is required. The UI keeps the proposal view on
conflict and reports the failure; on success it clears the stale inspector,
reloads table/graph panels, and displays the committed revision.

| Task | Implemented behavior | Executable evidence | Result |
| --- | --- | --- | --- |
| 3.1 | Read-only proposal inspection with changes, evidence, base revision, affected entity and validation; explicit deterministic accept/reject; stale proposal conflict without mutation | `proposal_inspection_does_not_mutate_and_accept_is_explicit`; `proposal_reject_is_explicit_and_retains_the_retracted_claim`; `stale_proposal_inspection_returns_an_actionable_conflict_without_mutation` | passed |

Known limits: this view treats a proposed assertion as the proposal, consistent
with the current `proposal.inspect` API; separate `Proposal` candidate records
are not surfaced as a distinct UI workflow. Accept/reject requires a rationale
field but allows an empty rationale with a default audit rationale.

## Checkpoint and resume context (task 3.2)

The workspace lists checkpoint records in the authorized scope and opens a
read-only `CheckpointInspection` on selection. The view shows goal, checkpoint
state, note, checkpoint revision, current revision, and whether the revision
changed since the checkpoint. Episodes are separated into planned/intent,
attempted, observed, outcomes, and other, with each entry's actor, occurred
time, recorded time/order, summary, source/related IDs, and verified flag.

Verified outcome IDs are shown separately. Attempts without a verified outcome
are listed as uncertain; the UI explicitly states that resume displays the
uncertainty but does not rerun the action. Opening a checkpoint performs no
commit, action, or external effect and the controller has no resume-execute
path.

| Task | Implemented behavior | Executable evidence | Result |
| --- | --- | --- | --- |
| 3.2 | Read-only checkpoint list/context; planned/attempted/observed/outcome/verified separation; revision-change warning; unresolved attempt warning; no execution on open | `checkpoint_resume_separates_states_and_never_executes_an_attempt`; `checkpoint_panel_renders_uncertain_attempts_without_execution` | passed |

Known checkpoint limits: there is intentionally no resume-execution control;
the UI reports preconditions and unresolved attempts for a person or agent to
verify separately. The checkpoint view does not automatically reconstruct an
external tool's environment.

## Recall execution, cancellation, and stale responses (task 3.3)

The native UI has an off-thread lexical recall panel with an explicit query,
Run, Cancel, and a 500 ms candidate-generation budget. `RecallRunner` opens its
own workspace handle; `RecallSession` assigns a monotonically increasing query
id and an `Arc<AtomicBool>` cancellation token. The recall request gives the
same token to the core `RecallService`, which can return complete, partial,
timeout, cancelled, or failed execution status.

Execution status is displayed separately from result coverage. The panel shows
the served revision, exhaustive flag, absence-established flag, truncation,
omission count, mode statuses, the evaluation instant, and ranked candidates. It
also shows the response's budget line (items, text bytes, excerpt bytes, work
used/allowed, and elapsed/allowed milliseconds). A ranked top-k result is labeled as
not enumerating all matching facts; a successful result does not become an
absence claim.

Cancellation is available while a query is active. Starting a new query
cancels the previous token, retains the previous outcome in the bounded
superseded list, and accepts only a response whose query id is still active.
A late response from a replaced query is stored as superseded with its own
status/coverage/revision and cannot replace the newer current view.

| Task | Implemented behavior | Executable evidence | Result |
| --- | --- | --- | --- |
| 3.3 | Async recall runner, bounded execution status, separate coverage, cancellation token, active-query acceptance, superseded response retention | `recall_session_suppresses_stale_responses_and_cancels_active_work`; `recall_panel_renders_timeout_and_coverage_separately` | passed |

Known limits: the current panel runs a lexical query with a fixed 500 ms budget
and shows the first five ranked candidates; query results are UI-session state,
not durable records. The background runner uses the local workspace and does
not provide network cancellation semantics.

## Keyboard navigation, labels, and focus return (task 3.4)

The shell wraps its whole view in a key layer (`mneme_desktop::keys::KeyLayer`)
that is offered every key press before any widget and claims the chords below.
A keyboard subscription is not enough: it only sees presses no widget captured,
and the pinned Iced text widgets capture every press that carries text, whatever
modifiers are held. Before the layer, `Alt+1` typed `1` into the focused filter
field and `Ctrl+2` typed `2` into the note, and neither shortcut ran. Escape is
shared, so the shell cancels or returns and a focused widget still releases its
focus. Text editor, property name, property value, table filter, graph filter,
and recall query have stable widget IDs. Shortcuts focus those controls or drive
panel actions:

- `Ctrl+1` editor, `Ctrl+2` property name, `Ctrl+3` property value,
  `Ctrl+4` table filter, `Ctrl+5` graph filter, `Ctrl+6` recall query;
- `Ctrl+Tab`/`Ctrl+Shift+Tab` focus next/previous focusable control;
- `Ctrl+S` save, `Ctrl+Shift+R` refresh, `Ctrl+Enter` run recall;
- `Alt+J`/`Alt+K` previous/next graph node, `Alt+C`/`Alt+V` previous/next table
  cell, `Alt+Enter` open the selected graph node’s claim/evidence,
  `Alt+A`/`Alt+R` explicit proposal accept/reject, `Alt+N`/`Alt+P` table pages;
- `Alt+Left` or `Escape` returns from a claim/evidence inspector to the
  originating graph result and focuses the graph filter.

The header displays the current keyboard focus textually, lists shortcuts, and
states that status cues are textual rather than color-only. Text fields and the
editor use native focus visuals. Table buttons include their column label and
read-only marker; property inputs have visible labels; graph nodes/edges and
proposal actions have explicit textual labels. Claim/evidence status,
withdrawn/eligible flags, unavailable states, validation issues, recall status,
coverage, and truncation all have text indicators.

The pinned Iced release exposes no native accessibility tree. Buttons are not
focusable widgets, so keyboard equivalents drive the same actions rather than
tabbing to each button; the focus status and shortcut guide make this explicit.
The app does not claim OS screen-reader support.

| Task | Implemented behavior | Executable evidence | Result |
| --- | --- | --- | --- |
| 3.4 | Stable focus targets and shortcuts that work while a text field has focus, textual focus/status cues, labeled controls, graph/table keyboard selection, evidence return focus | `keyboard_shortcuts_cover_focus_save_recall_and_return`; `return_to_result_clears_evidence_and_sets_focus_target`; on the real widget tree: `an_alt_chord_is_a_shortcut_and_is_not_typed_into_a_focused_field`, `a_control_digit_chord_is_a_shortcut_and_is_not_typed_into_the_editor`, `a_plain_character_is_still_typed_and_is_not_a_shortcut`; existing headless panel render tests | passed |

Known limits: OS screen-reader/accessibility-tree support remains unsupported by
the pinned Iced release; keyboard operation is verified by shortcut mapping,
state transitions, key presses dispatched to the real widget tree, and rendering
tests rather than a native accessibility API.

## Notes vault shell (`add-notes-vault`)

Archived 2026-11-11 as `openspec/changes/archive/2026-11-11-add-notes-vault`.
The window is now a persistent three-pane notes shell instead of one scrolling
inspection page:

- **Sidebar:** scoped note list with active marker, draft marker, filter
  (`Ctrl+P`), note count/truncation label, new-note field (`Ctrl+N`) and create
  control. Notes are listed from `Documents::list_documents` in deterministic
  title/path/identity order.
- **Main pane:** path/revision breadcrumb, note title, save/refresh/source
  controls, and the rendered note; since `add-rendered-editing` a clicked part
  opens as its exact source in place and `Ctrl+E` switches to one editor over
  the whole source. The rendered view handles headings, paragraphs, lists,
  listing and quote blocks, admonitions, rules, inline emphasis/monospace, and
  links. Wiki links in it open the resolved committed note.
- **Context panel:** Links (outgoing resolution and committed backlinks with
  ambiguity/unresolved/scan-bound labels), Properties (typed properties,
  property editing, binding), and Memory (the existing bounded table, graph,
  claim/evidence inspector, checkpoint/resume, and recall panels).

The panes follow the width the window is given (`design::ShellLayout`). From
1,112 logical pixels the three panes stand side by side. Below that, a 220-pixel
notes list sits beside the main pane, the context panel moves under the main
pane, and the shortcut legend takes its own header line. The window asks for at
least 676 × 560, where the main pane keeps 420 pixels. Under a tiling
compositor a window gets a share of the screen instead of its requested
1360 × 860: on the 1462-pixel laptop screen of the first installation, half a
screen was 720 pixels, and the fixed three-pane row left the main pane about
30 pixels. `every_supported_window_width_leaves_a_usable_main_pane` checks the
widths; the real window was rendered at 720 × 867 and 1440 × 880 under Xvfb.
The window's application id and X11 class are `mneme`, matching the
`mneme.desktop` entry the package installs.

`--document` is optional; without it the first scoped note opens. Note creation
writes an exact working file and commits through `import_working_file`; the UI
still performs no direct database or blob write. Backlinks are derived from
committed sources only. Since `add-vault-index` they come from one per-revision
index of every note in the scope, under a 100,000-note index bound and a
512 KiB-per-note bound with explicit skip labels, instead of a 500-note scan.
Unresolved and ambiguous links are reported, never guessed.

Executed evidence:

- `ui/notes` acceptance suite (7 cases) in the strict acceptance run of
  2026-11-11, which then reported 180 total cases and `result: satisfied`. The
  counts are that day's point-in-time figures; the suite and its cases are the
  stable evidence.
- 8 vault/link integration tests, preview-parser tests, shell create/open/link/
  save-conflict tests, and a 1200×800 headless render of the shell.
- A manual Xvfb review of the compiled binary at 1400×950 (sidebar listing,
  rendered preview, 2 derived backlinks, a preview wiki-link click navigating
  from Ideas to Mneme kickoff, and the Memory tab rendering the existing
  panels). The review was manual and left no script, screenshot or check.

Known limits: wiki links and backlinks are presentation state rather than
canonical records; backlinks are recomputed per open note instead of a durable
index; the preview is the documented subset, not general AsciiDoc or a lossless
round trip; AsciiDoc `xref:` and `include::` navigation are not wired to the
link panel; delete remains a retention operation, not a UI control.

## Note management (`add-note-management`)

Archived 2026-11-11 as `openspec/changes/archive/2026-11-11-add-note-management`.

- **Note settings (Properties tab):** title and path fields, Rename, and Archive
  or Restore. Rename and archive are refused while the open note has a draft;
  the panel states the refusal and keeps the draft. When the AsciiDoc `= ...`
  source title differs from the note title, the panel says rename does not
  rewrite source bytes.
- **Sidebar:** archived notes are hidden by default; `Archived N` toggles them
  and hides them again. The filter input submits a content search on Enter and
  a Search button does the same. Hits show the strongest matching field, match
  count, a bounded snippet, and explicit bounded/incomplete and skipped-source
  labels.
- **Identity:** rename and archive are document moves; the note keeps its
  canonical document ID and exact source bytes. The working file is relocated,
  and an occupied destination working file or path is refused without
  overwriting.

Executed evidence:

- A manual Xvfb review at 1400×950 (renamed Ideas to `Ideas renamed` and
  observed the title, sidebar entry, and document revision change with unchanged
  source; archived to `archive/ideas.adoc`, observed the `ARCHIVED` badge,
  hidden note, `Archived 1`, and Restore; submitted `kickoff` search, observed 3
  hits with snippets, and opened one). It left no script or artifact.
- `ui/note-management` acceptance suite (11 cases), shell tests for rename,
  draft refusal, archive/restore, and search-open, and document tests for
  title moves and empty-title refusal.

Known limits: rename does not rewrite the AsciiDoc source title line or inbound
wiki links; archive is a recoverable path convention, not a trash store; no
delete/forget control is exposed because retention lacks a document-record
selector. Content search is bounded substring matching, not ranked/semantic
recall, and only runs on submit.

## Desktop visual system (`add-desktop-visual-system`)

Archived 2026-11-11. The application now uses one visual language across all
panes:

- **Themes:** custom `Mneme Dark` and `Mneme Light` palettes, a header
  light/dark switch, canvas versus card surfaces, 1 px borders, and rounded
  cards. Theme switching changes presentation only.
- **Components:** primary accent actions (Save, Create, Rename, Run recall,
  Accept), secondary bordered actions (Preview, Refresh, Archive, Reject), quiet
  ghost/selectable controls (tabs, note rows, search, archived toggle), role
  badges (DRAFT/COMMITTED/ARCHIVED), focused input/editor borders, and thin
  scrollbars.
- **Layout:** brand/scope/status header and three cards. The Memory tab opens a
  full-width workbench in the main pane instead of squeezing bounded panels into
  the context column.
- **Reading view:** 28 px title, bold section hierarchy, body text, monospace
  listings on a raised surface, accent quote rule, and warning admonition
  surfaces.

Executed evidence: the workspace test run of 2026-11-11 (361 tests at that
point) including contrast, variant, both-theme render, and theme-state tests;
`ui/visual` acceptance cases `theme-tokens` and `shell-render-both-themes`; and a manual
Xvfb review in both themes that left no artifact.

Known limits: no icon assets, so markers are text; monospace uses the renderer's
fallback family; theme choice is not persisted; the accessibility tree
limitation is unchanged; the Memory workbench replaces the note pane while
selected.

## Desktop launcher (`add-desktop-launcher`)

Archived 2026-11-11. `nix run .` now opens the desktop notes shell with no
arguments:

- A missing default workspace is created at `$MNEME_WORKSPACE`,
  `$XDG_DATA_HOME/mneme`, or `~/.local/share/mneme`; a non-empty unrelated
  directory is refused without modification.
- The default scope is `user:default`.
- `--help` and `--version` print without a window; unknown or incomplete
  arguments exit 2 with usage.
- First run shows `Your vault is ready`, the vault path, and a note-creation
  prompt; creating the first note opens it in the writing pane.
- `nix run .#cli` keeps the CLI/MCP/evaluation harness reachable.

Executed evidence: launcher unit tests for argument parsing, help/version and
error exit codes; `ui/launcher` acceptance cases; the Nix `desktop-help` check
(`--help` and `--version` against the installed binary); and a manual
zero-argument Xvfb launch with a fresh XDG data directory that created the
ledger and a first note, which left no artifact.

Known limits: a GUI launch requires a display server (`--render-shell DIR` gives
the headless render path); theme/state preferences are not persisted; notes from
another scope need an explicit `--scope`.

## Background loading

Every workspace read and every command of the running window runs in a
background task, including opening the workspace at startup, which may run
recovery over all of it: the window shows its first frame with
"opening workspace …" and adopts the workspace when the task returns. Unit
tests and `--render-shell` run the same functions inline.

Reads (`reads.rs`) are the note listing, search, the revalidation probe, the
claim and evidence inspectors, the checkpoint inspector, and the resolution of
a draft link that the loaded links do not already answer. Each read carries a
generation. A newer request for the same panel, opening another note, Escape,
or a cache invalidation supersedes a running read, and a superseded result is
dropped. The claim and evidence inspectors fill one panel and share one
generation. While a read is pending, its panel says so in text
("searching …", "loading the claim inspector …"); the revalidation probe runs
every two seconds and shows nothing.

Commands (`commands.rs`) are the draft save, refresh, draft discard, rebase
and save-as-copy, property, binding, table-cell and proposal commits, and note
creation, rename, archive and restore. A command runs on a detached copy of the
open note's controller. At most one command is in flight. The header's Cancel
control, and Escape, stop a dispatched page fetch at its worker and a running
transcription; a command with no stop point, or one already past its transition
into its writes, is named as uncancellable and keeps the workspace. A second
command is refused with a message until the running one answers, and nothing is
queued; a late result from a superseded generation never clears a newer
command. The footer shows the running command ("saving the draft …").

When a command finishes:

- its outcome, success or failure, is reported in the panel that started it:
  the header, the note settings and draft controls, the table panel, or the
  proposal controls;
- the shell adopts the controller the command returns, including after a
  failure, so an erased note leaves the screen;
- text typed while the command ran stays in the editor and becomes the draft
  over the new revision; the decision is an edit counter, not a text comparison;
- a result for a note that is no longer open is only reported and does not
  replace the open note or its draft;
- a title that could not be created stays in the new-note field.

Cached panes are cleared whenever the shell learns of another erasure
generation, whichever path learns first: the revalidation probe, a command that
returns a controller at the new generation, or a note load. A refresh that fails
clears them too, because the current state could not be established.

One storage write stays on the UI thread: each edit persists the edited note's
own draft, which is bounded by that note and not by workspace size.

Tests: `background_note_load_stages_the_screen_until_its_result_arrives`,
`stale_background_result_keeps_the_newer_note_and_its_draft`,
`failed_background_load_reports_the_error_and_keeps_the_draft`,
`background_refresh_preserves_editor_text_and_cursor`,
`background_save_stages_the_pending_state_then_applies_the_new_revision`,
`text_typed_during_a_background_save_stays_a_draft`,
`typing_during_a_background_revalidation_refresh_stays`,
`a_second_command_is_refused_while_one_is_in_flight`,
`failed_background_save_reports_the_error_and_keeps_the_draft`,
`save_result_for_another_note_does_not_replace_the_open_note`,
`failed_command_for_another_note_reports_the_failure`,
`background_search_supersedes_an_older_query_and_escape_drops_a_pending_one`,
`a_superseded_inspector_read_is_ignored`,
`an_evidence_read_supersedes_a_pending_claim_read`,
`a_cancelled_note_list_read_is_dropped`,
`revalidation_without_changes_dispatches_nothing`,
`revalidation_while_a_command_runs_dispatches_nothing`,
`erased_open_note_leaves_the_screen_inline`,
`erased_open_note_leaves_the_screen_in_the_background`,
`a_read_in_flight_does_not_repopulate_a_pane_after_an_erasure_generation_change`,
`a_command_that_crosses_an_erasure_generation_clears_cached_content`,
`opening_a_note_across_an_erasure_generation_clears_recall_responses`,
`a_failed_refresh_clears_the_cached_panels_and_keeps_the_note`,
`refresh_reports_why_it_ran`,
`a_table_cell_commit_is_reported_in_the_table_panel`,
`a_failed_table_cell_commit_is_reported_in_the_table_panel`,
`a_failed_draft_action_is_reported_beside_the_draft_controls`,
`a_failed_rename_is_reported_in_the_note_settings`,
`a_failed_create_keeps_the_typed_title_and_a_created_title_is_cleared`,
`a_title_typed_during_a_background_create_is_not_cleared`,
`the_periodic_poll_is_silent_without_an_open_note`,
`the_window_starts_before_the_workspace_is_opened`, and
`a_workspace_that_cannot_be_opened_is_reported_after_a_background_start`.

The same paths were exercised in the native window under Xvfb with a release
build: a new workspace opened, a note was created from a typed title, text was
typed and saved, a second note was created, a content search returned the first
note, and a manual refresh ran. A save reached its final screen state within
0.7 s of the key press. An unoptimized build renders each frame in software in
about a second, so it is not a measure of this.

## Session-owned draft recovery verification

The issue-driven draft-custody candidate was exercised in two native Iced
windows over the same synthetic workspace. Each window left different unsaved
source in its own session/version artifact. After closing both windows and
restarting, **Find drafts** displayed both candidates with session, version,
artifact kind and text preview; discovery left both files byte-identical.
Selecting **Recover this exact version** for session A restored its exact text.
Saving committed those bytes to `working/draft-custody.adoc`, removed A's saved
artifact and preserved session B's artifact byte-for-byte. The fresh native
screen showed the committed source and its preview.

The synthetic workspace and screenshots are retained outside the repository at
`/tmp/mneme-draft-visual-20261113` and
`/tmp/mneme-draft-visual-evidence-20261113`; the final observation is
`restarted/saved-a-preserved-b.png`. These are runtime observations of the
candidate, not evidence that its application-wide completion gates have passed.

## Known limitations and next work

- The application is verified on Linux with the Iced softbuffer/tiny-skia
  backend. It has no verified Windows, macOS, browser, or mobile evidence.
- Native Iced accessibility metadata is not available in this pinned fork; the
  source editor, keyboard shortcuts, text fields, typed controls, and textual
  status cues work, but OS screen-reader support remains unsupported and is not
  claimed.
- Only a page fetch and a transcription have a stop point; every other command
  runs to completion rather than aborting a write, so cancelling it reports the
  command and keeps the workspace, and commands are refused rather than queued
  while one runs. Until the workspace has opened, the window accepts no
  workspace action.
- The post-commit recovery test uses the workspace's `AfterCommit` fault
  boundary without an external publication intent because this slice has no
  publication-facing control. The desktop save path asks `replay_outcome` for
  the committed outcome on any post-commit error, including a publication
  failure, and accepts it only when the request fingerprint matches.
