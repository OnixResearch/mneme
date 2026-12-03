# desktop-launcher Specification

## Purpose
Zero-configuration desktop startup, workspace bootstrap, app aliases, and CLI
help for the packaged application.

## Requirements

### Requirement: Zero-configuration desktop startup

`nix run .` SHALL launch the desktop notes shell. The desktop SHALL resolve a
workspace when `--workspace` is absent, initialize a missing or empty workspace,
and refuse a non-empty directory without a ledger without modifying it.

#### Scenario: First run creates a workspace

- **WHEN** the desktop starts with no workspace argument and the default data directory is missing
- **THEN** it creates the workspace and opens the notes shell
- **AND** the empty state names the created vault path and prompts for the first note

#### Scenario: First run opens an existing folder instead

- **WHEN** a user chooses **Open existing folder…** from the first-launch empty state or its command palette
- **THEN** the shell focuses a directory path input that can be submitted or cancelled using the keyboard
- **AND** a valid existing directory opens through the same in-place folder-vault path as `--folder`, without rewriting the imported note files
- **AND** cancellation or an invalid path leaves the active vault in place

#### Scenario: Non-empty unrelated directory is refused

- **WHEN** the default or explicit workspace is a non-empty directory without a ledger
- **THEN** startup reports a refusal naming the directory
- **AND** existing files are unchanged

### Requirement: Deterministic default workspace and scope

The launcher SHALL resolve the workspace in a stable order: explicit
`--workspace`, `$MNEME_WORKSPACE`, `$XDG_DATA_HOME/mneme`,
`~/.local/share/mneme`, then `./mneme`. The default scope SHALL be
`user:default`.

#### Scenario: Environment and XDG precedence

- **WHEN** no workspace argument is given and `MNEME_WORKSPACE` is set
- **THEN** that path wins over XDG and home defaults
- **WHEN** only XDG is set
- **THEN** `$XDG_DATA_HOME/mneme` is used

#### Scenario: Scope default is shown

- **WHEN** no scope argument is given
- **THEN** the shell shows `user:default` as the active scope

### Requirement: Early CLI help and errors

The launcher SHALL support `--help` and `--version` without opening a window,
accept `--flag=value`, and reject unknown or incomplete arguments before GUI
initialization with a non-zero exit and usage text.

#### Scenario: Help does not open a window

- **WHEN** the packaged desktop runs with `--help`
- **THEN** it prints usage and exits successfully

#### Scenario: Invalid argument fails early

- **WHEN** the desktop runs with an unknown flag or a flag missing its value
- **THEN** it prints an actionable error and usage
- **AND** no window is initialized

### Requirement: Flake app aliases

The flake SHALL expose `apps.default` and `apps.desktop` for the desktop and
`apps.cli` for the command line, while `packages.default` and
`packages.desktop` remain the same application package.

#### Scenario: Default app runs the desktop

- **WHEN** a user runs `nix run .`
- **THEN** the desktop entry point is executed

#### Scenario: CLI remains reachable

- **WHEN** a user runs `nix run .#cli -- --help`
- **THEN** the CLI help is printed
