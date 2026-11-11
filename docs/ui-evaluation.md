# Desktop UI evaluation and local editing slice

Status: 2026-11-11. This document evaluates the foundation for
`add-workspace-ui` and records the implemented local editing slice. The change
is still active: tables, graphs, claim/evidence inspectors, proposals,
checkpoints, execution status, and complete accessibility behavior in tasks 2
and 3 are not implemented or verified.

## Foundation choice

The user-selected foundation is Ratcore and the native `iced-widgets` family
from `brittonr/rats`, pinned to revision
`6be26efd727611b10232fb6657653ea2b15ff651`. The application uses the Iced
family already selected by those widgets rather than importing a second GUI
runtime. `crates/mneme-desktop` depends on both libraries and contains a
native Iced application; `cargo run -p mneme-desktop -- --document-id ...`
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
committed workspace content, keyed by canonical document ID. Saving publishes
the working file only after the external-edit and generation checks. A failed
validation keeps the draft and committed source separate. A lost response or a
fault after the ledger commit is recovered by reading the committed outcome for
the draft's idempotency key; the accepted revision is retained instead of
resubmitting it.

## Interaction verification

`crates/mneme-desktop/tests/headless.rs` renders a real Iced widget tree with
the pinned Rats theme through `iced_widgets::headless::HeadlessSurface`, without
a display server, and checks non-white pixels and a content digest. The source
preview itself is the `text` widget over `preview_label`, so hostile
`<script>`, HTML, and URL text remains plain text. The external smoke test
launched the compiled binary under `Xvfb` against a real temporary workspace and
`xwininfo` reported a mapped window titled `Mneme — local workspace`. The smoke
process was then stopped; no interactive window remained.

## Known limitations and next work

- The application is verified on Linux with the Iced softbuffer/tiny-skia
  backend. It has no verified Windows, macOS, browser, or mobile evidence.
- Native Iced accessibility metadata is not available in this pinned fork; the
  source editor, keyboard focus, typed controls, and status text work, but the
  full "accessible without color or pointer" requirement remains unverified.
- Tables, bounded graph navigation, claim/evidence inspectors, proposal
  accept/reject, checkpoint/resume, execution coverage, historical cache
  invalidation, and complete public-screen effects are tasks 2 and 3. Do not
  claim `add-workspace-ui` complete until those tasks and their scenarios are
  implemented and evidenced.
- The post-commit recovery test uses the workspace's `AfterCommit` fault
  boundary with no external publication intent because this local slice has no
  publication-facing control. The desktop save path now consults the committed
  outcome by idempotency key on any post-commit error, including a publication
  failure, but a UI publication target is not part of this slice.
