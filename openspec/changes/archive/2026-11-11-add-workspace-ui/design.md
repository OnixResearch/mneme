# Workspace interface design

## Context

The workspace contains authored prose, typed records, evidence, and derived views with different editing rules. A person's changes must use the same validation and commit path as an agent's changes. Query results describe a pinned data revision, while current authorization and erasure policy continue to restrict what can be displayed.

The initial shell is a single local workspace window backed by the Rust core. The user selected **brittonr/rats**: use Ratcore and the native `iced-widgets` library at the revision in the [Rats integration contract](../../../../docs/rats-integration.md). A JavaScript/TypeScript frontend and a terminal-only replacement are outside this desktop requirement. Mneme supplies isolated safe preview, keyboard/label/focus behavior, and direct access to the common API without a default network service.

Rats is a component foundation, not the canonical application state owner. Mneme supplies fresh authorized snapshots to a frontend adapter; Ratcore/widgets return typed intents; Mneme reattaches current canonical IDs, revision, scope and capabilities before command validation. Equal backing strings do not merge identity domains. Do not shadow-persist or authorize canonical state in Rats. Use the same pinned Iced source/revision family as `iced-widgets` and verify a real consumer build. AsciiDoc document/view/history behavior is application-owned because Rats has not published that shared API.

## Goals / Non-Goals

### Goals

- Make source editing, typed properties, search, tables, graphs, and supporting evidence understandable in one workspace.
- Make drafts, conflicts, claim status, incomplete coverage, and historical views explicit.
- Preserve source bytes and validated commit semantics across every editing surface.
- Deliver useful stages without waiting for embeddings, Prolog, or every memory capability.

### Non-Goals

- Rich block editing or automatic AST-to-source round trips.
- Shared real-time cursors, CRDT text editing, public publishing, or a remotely hosted workspace.
- Generic inverse updates to arbitrary Datalog query results.
- Executing external agent actions from a task checkpoint or treating a graph as a complete map by default.

## Decisions

### 1. Start with source, preview, and properties

The main document view has a source editor, a sanitized preview, and a typed property inspector. The editor owns a recoverable draft with a candidate/base revision; the preview identifies that draft or the exact committed revision it renders. Dirty state, validation diagnostics, and commit outcomes remain visible. A draft preview never silently replaces committed results in other panels.

Entity metadata is edited through schema-driven controls. The literal `entity-id` binding is displayed separately from properties and changed by a deliberate binding operation. Generated metadata in a preview is read-only. A property-only operation changes structured records without rewriting source bytes. Unsupported typed values can be inspected with an explicit typed representation; the UI must not coerce them into arbitrary strings to make a form editable.

Alternative: start with a rich block editor. Deferred because source fidelity and include ownership are not established by a semantic AsciiDoc AST.

### 2. Route every write through a persistent user intent

A save or property edit creates a command with the current base revision and a stable idempotency key for that user intent. Reconnecting or retrying reuses the key. The UI does not write the database or publish working files directly. A stale-base conflict preserves the local draft and shows the committed change so the user can create an explicit new edit. Blind retry with a new base is forbidden.

External file edits appear as import candidates and conflict diagnostics. Error messages distinguish invalid input, stale base, denied scope, unavailable sources, and recoverable publication failure. A command that already committed retains its accepted revision even when working-file publication is pending, failed, or divergent; the UI shows both states and never describes that outcome as an uncommitted edit or a rollback. Pre-commit validation failures instead preserve the prior accepted revision. Autosave may save local drafts; accepting a workspace revision still uses the ordinary authorized commit path and configured policy.

Alternative: optimistic client edits followed by last-write-wins synchronization. Rejected because it can silently discard source or entity changes.

### 3. Keep data revision and current access policy separate

Each view has a data revision, authorized scope, schema/rule/index versions, and current authorization/erasure generation. Related committed panels share a selected revision. If a panel cannot refresh atomically with the others, its different revision is explicit and actions requiring a consistent snapshot are disabled until resolved.

Old query results are not permission to display erased or newly inaccessible data. Generation changes invalidate cached rows, snippets, graph details, and preview artifacts; the UI asks the core for currently permitted results before rendering them again. Open historical views obey the same suppression gate and show unavailable evidence without substituting current text.

Alternative: cache solely by workspace revision. Rejected because a pinned historical snapshot could otherwise bypass a later forget operation or scope restriction.

### 4. Offer useful tables and graphs without pretending they are authoritative stores

Tables show selected typed columns and stable row/entity IDs. Filtering, sorting, pagination, and grouping name their result coverage and query revision. A sorted loaded page is labeled as such unless the query establishes global ordering. A cell is editable only when the schema and command API provide an explicit mapping to an authored property. Computed cells are read-only and link to their derivation or editable premises.

Graphs are bounded subgraphs with explicit node/edge/depth limits, scope, revision, and coverage. Selecting a node opens its entity and evidence; selecting a derived edge opens its explanation. Omitted nodes and edges are not presented as evidence of absence. Tables and graphs use the same core query envelopes as search.

Alternative: allow edits directly against every displayed relation. Rejected because a derived view generally has no unique valid inverse mutation.

### 5. Put evidence and claim state beside results

An inspector presents authored observations, proposed or accepted assertions, hypotheses, disputes, supersession, and retraction using text labels as well as visual cues. It distinguishes valid time from recorded time and can open exact retained source spans. Derivations show the rule version, premises, evaluation revision/scope, and independent support without counting copied summaries as new evidence.

A missing or erased source produces an explicit unavailable state. Raw-source pruning can leave a permitted retained claim with uninspectable evidence; retraction of an assertion/support and explicit forget are distinct states, not synonyms for a missing excerpt. Scope filtering is performed by the core before content reaches the UI, including tooltips and graph expansion. Retrieved prose is displayed as data; it cannot modify UI permissions or run custom code. Preview execution restrictions are inherited from document authoring.

### 6. Show proposals and task progress progressively

When available, proposal views show the proposed typed changes, supporting evidence, affected entities, base revision, and validation issues. Accept/reject actions use the shared command API; viewing a proposal does not accept it. Conflicts require a revised proposal or explicit rebase operation through the core.

Task views show goals, intended steps, attempts, observations, verified outcomes, and unresolved effects separately. Resume prepares a read-only context view. It does not execute the next plan step. Stale preconditions remain visible so an agent or person can decide how to verify the current environment.

Alternative: one undifferentiated chronological activity feed. Rejected because it obscures whether an action was merely proposed or actually completed.

### 7. Make incomplete results and navigation accessible

Search, table, graph, and explain panels show `complete`, `partial`, `timeout`, `cancelled`, or `failed` execution status separately from coverage. A successful top-k query still identifies its limited coverage. Cancellation is available for long operations, and late responses cannot replace a newer query's state.

Core interactions are keyboard operable with meaningful focus order and labels. Claim status, pending edits, conflicts, and partial results are never communicated by color alone. Opening evidence preserves a route back to the originating result and selected revision.

## Risks / Trade-offs

- Showing provenance and revisions can overwhelm a first-time user. Keep a concise status near each view and put detailed versions and ancestry in an inspector.
- Tables and graphs may be expensive. Enforce core limits and expose partial coverage instead of relying on browser rendering limits.
- Long-lived drafts can conflict with external edits. Preserve the draft and require explicit reconciliation rather than claiming automatic lossless merge.
- A displayed historical source may become unavailable after erasure. The UI must invalidate it promptly without retaining a bypassing local copy.
- Rats native widgets are preview libraries tied to a pinned Iced fork. Keep dependency families aligned and verify Mneme consumer behavior. The inspected Iced release has no native accessibility API; keyboard/label/focus tests do not establish OS screen-reader support.
- Linux runtime libraries loaded dynamically need an installed Nix wrapper, not only build inputs. Upstream X11/Wayland smoke evidence does not validate Mneme or grant untested platform support.

## Migration Plan

1. Deliver one local document source/preview/property view with recoverable drafts and real coordinator receipts.
2. Add scoped search, tables, and bounded graph navigation as their adapters land, displaying capability availability explicitly.
3. Add exact-source evidence and derivation panels, then proposal and task resume views.
4. Version persisted UI preferences and draft metadata separately from canonical workspace records. Clear incompatible view caches on core schema/index changes.
5. On authorization or erasure generation changes, invalidate affected UI state before redisplay; never migrate cached content into an authoritative record automatically.
