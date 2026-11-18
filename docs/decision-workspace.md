# Research decisions and exact passages

Source-only implementation for [issue #20](https://github.com/OnixResearch/mneme/issues/20).
The selected [active change](../openspec/changes/add-decision-workspace/proposal.md)
remains unarchived pending parent verification. No qualification result is claimed
by this document.

## Native use

- **Research** (Alt+8): bounded question page and details. Alt+Shift+Left/Right
  selects a question; Alt+Enter opens it. The page says which revision/scope,
  support revision and generation it shows, and what was omitted.
- **Edit investigation** (Alt+Shift+E): structured JSON over the versioned
  application profile. Ctrl+S commits; conflicts retain the proposed text.
  Explicit reconciliation checks that current retained decisions/attempts remain.
  Append a decision with `supersedes` rather than rewriting the earlier one.
- Click a rendered paragraph/code part to show its source, or use Ctrl+E for
  the whole source. Select text and **Attach passage to research/work…**
  (Alt+Shift+C), choose an investigation/item ID and interpretation, then
  **Attach** (Alt+Shift+A). Drafts must be committed before citing.
- **Copy citation** (Alt+Shift+Y) revalidates the source and returns a durable
  `mneme-passage:` URI plus exact quote/representation/metadata. Opening a saved
  passage shows retained source with the exact highlighted UTF-8 range.
- Alt+Shift+Enter cycles evidence; Alt+Left/Escape returns to the investigation.
  Ctrl+K offers every research button action, including saved-passage stepping,
  reopening, relation choice, page changes, native receipt capture and explicit
  proposal reconciliation/discard. Ctrl+Tab traverses text inputs/editors;
  buttons are not focusable in this Iced release.

Status and focus are textual/visible; no screen-reader support is claimed.
The source URL can be copied separately for explicit external opening. A citation
to captured Markdown never claims to preserve live HTML, all images or assets.

## Shared CLI/library boundary

The workspace must already exist. Commands take a root followed by
`--scope project:cedar` (or another admitted scope) and optional `--actor`.

```sh
mneme workspace init /tmp/research-vault
mneme research prepare /tmp/research-vault --scope project:cedar \
  --question 'Which storage design should we retain?' > /tmp/research-edit.json
# Edit proposal in that retained file; keep id/base/expected/generation/key.
mneme research put /tmp/research-vault /tmp/research-edit.json --scope project:cedar
mneme research list /tmp/research-vault --scope project:cedar --limit 20
mneme research show /tmp/research-vault INVESTIGATION_ID --scope project:cedar --limit 32
mneme research show /tmp/research-vault INVESTIGATION_ID --scope project:cedar --revision WORKSPACE_REVISION
```

`prepare_research`, `save_research`, `research_list`, `research_projection`,
`select_passage`, `attach_passage`, `copy_passage`, `open_passage` and
`export_citation` are methods on `mneme_desktop::notes::Vault`; contracts live in
`model::research::{types,passage,native}`. Direction/continuation consumers use
the same projection, not a duplicate decision store.

`Select` JSON has `document`, `view`, `view_generation`, `workspace_revision`,
`generation`, `start` and `end` (half-open UTF-8 bytes). `research select ROOT
REQUEST.json` returns the fenced Selection. `research copy ROOT SELECTION.json
--view VIEW --view-generation N` prints a revalidated citation. `research attach
ROOT --edit EDIT.json --selection SELECTION.json --view VIEW --view-generation N
--target investigation --relation organization` commits the attachment. Prepare
the investigation and select the source at the same workspace revision.
`research open ROOT 'mneme-passage:...'` reopens old retained bytes even after
the note changes. Add the same `--scope` to each command.

## Native owners

Use `research project-adr ROOT --investigation ID --executable /absolute/cairn
--store /absolute/native-store --document ADR_ID --scope project:cedar` to capture
the actual owner status. Only `adr status` is invoked. The captured lifecycle,
conflict/publication observations and source receipt remain read-only. Repeat
capture for a changed owner revision; Mneme does not claim its earlier captured
state is still current. Mneme has no native accept/update/publish command.

NativeWork references an exact retained source/document record revision.
Projection shows those owner bytes (64 KiB bound) separately from the authored
cue. A local readiness cue cannot turn an unavailable candidate observation into
verified work. Native owner policy, source correctness, role authentication and
external trust remain the owner's responsibility.

## Report pilot

```sh
mneme research manifest-pilot /tmp/research-vault --scope project:cedar \
  --readme /path/to/retained/README.md
# Add --result-artifact /path/to/actual/retained/result only when it exists.
```

This imports the report, not a run. Missing original source/result manifests,
environment and samples remain disclosed. It never fabricates historical timing.

## Parent-owned smoke and qualification

These commands were **not run by ResearchDesk**. Run inside the pinned Nix shell
after integrating the exact selected engine revision:

```sh
cargo test --locked -p mneme-eval suites::research::tests::synthetic_acceptance -- --nocapture
cargo test --locked -p mneme-desktop unicode_byte_cursors_select_the_exact_repeated_passage -- --nocapture
cargo test --locked -p mneme-desktop reconciled_proposal_cannot_be_discarded_by_an_attachment -- --nocapture
cargo test --locked -p mneme-cli --test cli research_cli_and_native_library_agree_on_revision_scope_and_retained_passage -- --nocapture
node scripts/openspec.mjs validate add-decision-workspace --strict
```

`ui/research` is registered in the fixture manifest and suite registry. The parent
must register `decision-workspace` and its nine cases in the global plan/required
capabilities before the full acceptance/docs gates and eventual archive. Native
qualification must run the actual window: clip synthetic HTML, select the second
repeated Unicode passage in source and rendered-part source, attach/copy/reopen,
edit/rename/restart, then exercise stale/forget fences and keyboard evidence-return.
Capture an actual Cairn status at a parent-owned synthetic ADR store and verify
accepted source artifacts remain owner-immutable. No model/OCR runtime is needed
for this slice. Physical/native proof and original historical benchmark recovery
remain distinct from the deterministic suite.
