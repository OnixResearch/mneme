# Add an engineering decision workspace and retained passage citations

## Why

[Issue #20](https://github.com/OnixResearch/mneme/issues/20) and its
[passage-citation comment](https://github.com/OnixResearch/mneme/issues/20#issuecomment-6899656988)
need one inspectable investigation, not a second evidence engine or ADR store.
The reader, clipper, committed revisions, evidence explanations and native work
owners already provide the underlying authorities.

## What Changes

- Add a bounded question/list/details workflow with alternatives, retained
  attempts/outcomes, explicit attributed local/proposed choices, assumptions,
  exact claims, work references, typed edges and change-impact explanations.
- Share one canonical record/command boundary between the native panel and
  `mneme research`; reuse engine scope, current retention, CAS and idempotency.
- Capture Cairn's actual read-only `adr status` receipts without implementing
  acceptance, dispatch or ADR editing. Inspect exact captured native work reports
  independently of user-authored planning cues.
- Select, attach, copy and reopen exact committed UTF-8 passages in the existing
  source editor or rendered-part source editor. Check source maps; never search
  for a quotation to guess its identity.
- Add synthetic production-store acceptance, native Unicode cursor coverage and
  CLI/library parity coverage. Keep qualification distinct from implementation.

## Capabilities

### New Capabilities

- `decision-workspace`: revisioned engineering investigations, change-impact
  navigation and exact retained passage citations.

### Modified Capabilities

None. Existing evidence, retention, document, web-clipper and work-projection
owners remain authoritative.

## Impact

Application Rust only: shared desktop model, native Iced panel, keyboard/palette
actions, CLI, fixtures and the selected active OpenSpec package. No Rats, engine,
kernel, transport or external owner-source changes. The integrator owns global
plan/capability registration, engine pin verification and final archive.

## Dependencies

- [add-workspace-ui](../2026-11-11-add-workspace-ui/proposal.md)
  supplies the workspace interface the investigation is shown in.
- [add-evidence-memory](../2026-11-10-add-evidence-memory/proposal.md)
  supplies claims, evidence and their support.
- [project-versioned-openspec-work](../2026-11-14-project-versioned-openspec-work/proposal.md)
  supplies the native work the investigation links to.
- [add-web-clipper](../2026-11-15-add-web-clipper/proposal.md)
  supplies captured articles to cite.
- [add-version-history](../2026-11-15-add-version-history/proposal.md)
  supplies the retained revisions a citation reopens.
- [add-rendered-editing](../2026-11-14-add-rendered-editing/proposal.md)
  supplies the rendered parts a passage is selected in.

Block-addressed evidence and external issue #18 producers are not prerequisites.
