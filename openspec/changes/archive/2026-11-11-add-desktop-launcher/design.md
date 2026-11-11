# Design: desktop launcher UX

## Context

The desktop binary is packaged with the CLI in `packages.default`. Its argument
parser accepted only `--workspace`, `--scope`, `--document`, silently ignored
unknown flags, and always required a workspace. The flake had no `apps`, so
`nix run` selected the package main program (the CLI) and the desktop could not
be started without knowing its flags.

## Decisions

### Default workspace resolution

`default_workspace_path()` resolves, in order:

1. `MNEME_WORKSPACE` (explicit environment override);
2. `$XDG_DATA_HOME/mneme`;
3. `$HOME/.local/share/mneme`;
4. `./mneme` when no home or XDG location exists.

The pure function `workspace_path_for(explicit, xdg, home)` owns the ordering so
tests and the acceptance harness do not mutate process environment. An explicit
`--workspace` always wins.

### Workspace bootstrap

`Vault::ensure` checks for the ledger file. When it is missing, it calls
`Workspace::create`, which creates the directory or initializes an empty one.
`StoreError::UnsupportedLayout` is converted to a refusal that names the
directory and keeps existing files untouched. A present ledger takes the normal
open path, preserving corruption/layout errors.

First launch sets a message naming the created path and prompts for the first
note. The empty writing pane also shows the vault path, so the user can find
their data.

### Arguments

The parser accepts both `--flag value` and `--flag=value`, validates scope and
document IDs before starting the GUI, and prints usage to stderr with exit 2 for
unknown or incomplete arguments. `--help` and `--version` print to stdout and
exit 0 without initializing a window. The default scope becomes `user:default`,
which matches a personal notes vault rather than a project demo scope.

### Flake apps

`apps.default` and `apps.desktop` point at `mneme-desktop`; `apps.cli` points at
`mneme`. `packages.default` and `packages.desktop` are the same derivation, so
existing `nix build .#default` gates keep working while `nix run .` becomes the
desktop. A `desktop-help` check executes the packaged wrapper's help/version
paths, proving the app entry point is runnable without a display.

## Risks

- Automatically creating a data directory is a write on first run. It is
  limited to a missing or empty directory and refuses non-empty locations.
- `nix run` now opens a GUI; headless environments fail at window creation. The
  CLI remains available as `nix run .#cli` and as `packages.default`.
- A user with notes created under another scope sees an empty vault until they
  pass `--scope`. The default is documented and the header shows the active
  scope.
