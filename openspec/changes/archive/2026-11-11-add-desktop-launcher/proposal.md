# Add the desktop launcher UX

## Why

`nix run .#default` currently builds a package whose main program is the CLI,
the desktop requires a `--workspace` argument, and a fresh checkout has no
workspace to point at. A first run therefore ends in a usage message instead of
a usable notes window. The launcher should work like a real desktop
application: one command, a sensible data location, a created workspace, and
clear CLI help.

## What Changes

- Make `nix run .` launch the desktop through a flake app; add `.#desktop` and
  `.#cli` app aliases. Keep the package available as `packages.default` and
  `packages.desktop`.
- Resolve a default workspace when `--workspace` is absent:
  `$MNEME_WORKSPACE`, then `$XDG_DATA_HOME/mneme`, then
  `~/.local/share/mneme`, then `./mneme`.
- Initialize a missing or empty workspace on launch. Refuse a non-empty
  directory without a ledger instead of writing into unrelated files.
- Make `--scope` default to `user:default` and accept `--flag=value` forms.
- Add `--help`, `--version`, and actionable errors for unknown or incomplete
  arguments before the GUI starts.
- Show the workspace path and a first-run creation prompt in the empty state.
- Add a Nix check that runs the packaged desktop's help and version paths.

## Capabilities

### New Capabilities

- `desktop-launcher`: Zero-configuration desktop startup, workspace bootstrap,
  app aliases, and CLI help for the packaged application.

### Modified Capabilities

None. Desktop behavior after launch is unchanged except that a workspace may be
created when absent.

## Impact

Changes are confined to the desktop argument parser/bootstrap, the vault
bootstrap helper, flake apps/checks, and documentation. No storage format,
scope semantics, or document behavior changes. A non-empty directory is never
initialized over.

## Dependencies

- [add-notes-vault](../2026-11-11-add-notes-vault/proposal.md) supplies
  the vault and note creation.
- [add-desktop-visual-system](../2026-11-11-add-desktop-visual-system/proposal.md)
  supplies the shell that the launcher opens.
