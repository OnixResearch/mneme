# Research decisions and exact passages

Implements [issue #20](https://github.com/OnixResearch/mneme/issues/20) as the
archived change [add-decision-workspace](../openspec/changes/archive/2026-11-18-add-decision-workspace/proposal.md),
with its baseline in [`openspec/specs/decision-workspace`](../openspec/specs/decision-workspace/spec.md).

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

## Verification

The archived [tasks](../openspec/changes/archive/2026-11-18-add-decision-workspace/tasks.md)
record what ran, including the native window, an actual Cairn status capture
and the evidence-return path. The targeted checks are:

```sh
cargo test --locked -p mneme-eval suites::research::tests::synthetic_acceptance -- --nocapture
cargo test --locked -p mneme-desktop unicode_byte_cursors_select_the_exact_repeated_passage -- --nocapture
cargo test --locked -p mneme-desktop reconciled_proposal_cannot_be_discarded_by_an_attachment -- --nocapture
cargo test --locked -p mneme-desktop a_draft_selection_never_becomes_a_citation_request -- --nocapture
cargo test --locked -p mneme-cli --test cli research_cli_and_native_library_agree_on_revision_scope_and_retained_passage -- --nocapture
```

`ui/research` and its nine cases are registered for `decision-workspace` in
[`acceptance/required-capabilities.json`](../acceptance/required-capabilities.json).
A citation request is refused while the selection holds unsaved text, and the
refusal is shown on the note's research toolbar. No model or OCR runtime is
involved. The original historical benchmark result behind the report pilot was
not recovered, so the pilot stays an inconclusive measurement.

## Provenance bindings to live code and receipts

Tracks [issue #77](https://github.com/OnixResearch/mneme/issues/77), extending
the engineering-decision workspace (`#20`) and versioned project direction
context (`#21`).

- **Related work (Aware):** Aware's local material-graph and live-artifact
  binding pattern (Rima Cao, 2026-10-30,
  [https://x.com/rrrima_/status/2116024387694702850](https://x.com/rrrima_/status/2116024387694702850))
  links claims and figures in research notes directly to live analysis code and
  outputs. External author claims are recorded as unverified related work;
  Mneme implements its own read-only, content-addressed verification contract.

### Binding manifest schema (`mneme.provenance-binding.v1`)

Decision notes, figures, claims, and result tables bind to indexed repository
code (`mneme code index`) and typed `ReproducibilityReceipt` episodes
(`mneme code ingest-oracle`) via a bounded JSON manifest:

```json
{
  "schema": "mneme.provenance-binding.v1",
  "noteId": "<optional 32-hex RecordId of the decision note>",
  "notePath": "docs/decision-workspace.md",
  "bindings": [
    {
      "id": "fig-join-plan-speedup",
      "kind": "figure",
      "anchor": "mneme-passage:... or #section-anchor",
      "code": {
        "repo": "mneme-core",
        "path": "crates/mneme-datalog/src/freejoin.rs",
        "symbol": "WeightedJoinPlan",
        "symbolKind": "struct",
        "expectedGitRev": "<pinned commit SHA>",
        "expectedContentDigest": "<pinned BLAKE3 source digest hex>"
      },
      "receipt": {
        "episodeId": "<optional 32-hex Episode RecordId>",
        "tool": "cargo-test",
        "target": "crates/mneme-datalog/src/freejoin.rs",
        "expectedReceiptDigest": "<pinned ReproducibilityReceipt::digest() hex>",
        "expectedSubjectDigest": "<pinned subject digest>",
        "expectedGitRev": "<pinned commit SHA>",
        "expectedFlakeLockDigest": "<pinned flake.lock digest>",
        "expectedOutcome": "passed"
      }
    }
  ]
}
```

### Read-only freshness verification

```sh
mneme code verify-bindings VAULT_ROOT BINDINGS.json \
  --scope project:cedar \
  --code-scope project:code \
  --repo-root /path/to/live/checkout \
  --strict
```

`mneme code verify-bindings` opens the workspace strictly read-only
(`Workspace::open_read_only`) and emits a deterministic
`mneme.provenance-binding-verification.v1` JSON report classifying every
binding as `intact`, `stale`, or `missing`:

- **Code checks:** verifies that the referenced repo/file/symbol entity exists
  in `--code-scope` and matches `expectedGitRev` and `expectedContentDigest`.
  When `--repo-root` is supplied, also compares live `git rev-parse HEAD` and
  live file BLAKE3 bytes (`ContentDigest::of_source_bytes`) without writing to
  either the repo or the vault.
- **Receipt checks:** resolves the referenced `Episode`'s typed
  `ReproducibilityReceipt` (`reproducibility-receipt` / `oracle-verdict`) and
  verifies `receiptDigest`, `subjectDigest`, `gitRev`, `flakeLockDigest`, and
  `outcome`.
- **Cross-binding staleness:** if both `code` and `receipt` are bound and the
  observed code `git-rev` advances past `receipt.git_rev`, the verifier emits
  `receipt_code_rev_mismatch` (`stale`) even before the manifest pins are
  manually updated.
- With `--strict`, the command exits with status `1` if any binding is `stale`
  or `missing`, making it safe to wire into CI or pre-review checks.
