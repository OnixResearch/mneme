# Project admitted baselines and add native candidate gates

## Why

The work projection currently exposes slices only for packages that carry slice maps, so archived product capabilities can disappear from its historical view. The candidate verifier also lacks the real desktop/UI and installed-package checks needed to exercise the shipped application and its runtime environment.

## What Changes

- Project every admitted archived change, every current capability baseline spec, each requirement/scenario identity, and each archived task identity as source-digested history, without creating ready slices from completed work.
- Add candidate-profile gates that launch the production desktop in an Xvfb-backed synthetic folder vault and exercise note creation, keyboard/focus, persisted drafts, and save behavior with real input.
- Add an installed-package gate that builds `.#default`, records its Nix store path, and runs the installed CLI and desktop help with an `env -i` runtime environment.
- Report missing display tools as unavailable and retain existing bounded gate logs and source-bound profile behavior.

## Capabilities

### Modified Capabilities

- `versioned-work-projection`: complete archived capability and baseline history without invented work.
- `candidate-slice-local-verification`: native UI and installed-package gates in candidate profiles.

### Added Capabilities

- `admitted-work-assurance`: keep archived capability history complete while binding candidate UI and installed-package evidence to source-specific verification profiles.

## Impact

Changes the `mneme implementation project` projection schema and source-history identities, candidate verifier gate catalog, Nix development shell UI tools, and operator guidance. The new gates are required by slice and full-product candidate profiles but remain separate from `scripts/loop-state.mjs`'s repository-completion gates; the existing full-completion command set is unchanged. Kiln/Lattice acceptance authority and candidate capture remain out of scope.

## Dependencies

Builds on archived [`project-versioned-openspec-work`](../archive/2026-11-14-project-versioned-openspec-work/proposal.md) for stable OpenSpec work identity and [`verify-candidate-work-slices`](../archive/2026-11-14-verify-candidate-work-slices/proposal.md) for local candidate observations, bounded gate execution, and retained logs. Kiln/Lattice-owned intake, trusted capture, and acceptance remain external.
