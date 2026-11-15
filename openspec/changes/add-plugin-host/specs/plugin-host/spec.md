# Plugin host

## ADDED Requirements

### Requirement: Plugins run sandboxed with granted capabilities

A plugin SHALL run as a WebAssembly component with fuel, memory and time
limits, SHALL reach only the capabilities its manifest requests and the reader
grants for the vault, and SHALL have no file, network or ambient clock access.

#### Scenario: An ungranted read

- **WHEN** a plugin without `notes.read` asks for a note
- **THEN** the host refuses the call and the plugin learns nothing about the note

### Requirement: Plugin changes are proposals

A plugin SHALL NOT commit anything; its changes SHALL arrive as Inbox proposals
carrying its identity, and its imports as a report the reader confirms.

#### Scenario: A plugin edits a note

- **WHEN** a plugin returns a change to a note
- **THEN** the change waits in the Inbox until the reader accepts it

### Requirement: Grants follow the plugin's code

A plugin SHALL be identified by its name and content digest, and a changed
digest or a revoked grant SHALL stop it from running until the reader grants
it again.

#### Scenario: An updated plugin

- **WHEN** a plugin's code changes
- **THEN** it does not run until the reader grants its capabilities again
