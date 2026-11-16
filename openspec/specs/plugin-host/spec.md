# plugin-host Specification

## Purpose
The plugin host runs sandboxed WebAssembly plugins in the desktop window with the capabilities the reader grants for each vault; their note edits wait in the Inbox and their imports wait for the reader to confirm them.

## Requirements

### Requirement: Plugins run sandboxed

A plugin SHALL run as a core WebAssembly module under the wasmi interpreter,
only on the desktop, with fuel, memory and growth limits on each call, on a
thread of its own started from a background task. Its module SHALL import only
`input`, `output` and `read_note` from module `mneme`; a module that imports
anything else SHALL NOT be loaded, so a plugin has no file, network or clock
access.

#### Scenario: A plugin past its limits

- **WHEN** a plugin loops past its fuel, grows past its memory or traps
- **THEN** the call stops and the reason is reported

#### Scenario: A module that imports the system

- **WHEN** a module imports a function outside the `mneme` interface
- **THEN** it is not loaded and the Plugins panel says why

### Requirement: Plugins reach only what the reader grants

A plugin SHALL reach only the capabilities its manifest requests and the
reader grants for the vault. `read_note` SHALL copy a committed source only
with `notes.read` and only when the name resolves to exactly one note of the
vault's index, and SHALL otherwise return -1 and copy nothing, the same for a
missing and a hidden note.

#### Scenario: An ungranted read

- **WHEN** a plugin without `notes.read` asks for a note
- **THEN** `read_note` returns -1, copies nothing, and the plugin's answer is
  the same as for a note that does not exist

### Requirement: Manifests and answers are checked

A manifest SHALL be refused when it names another host interface version, asks
for an unknown capability, or declares an extension point without its
capability or a capability without its extension point. An answer SHALL carry
edits only from a command with `proposals.write`, Markdown only from a layout,
which must return it, and created notes only from an import, within the count
and size limits; an answer with unknown fields SHALL be refused.

#### Scenario: A layout without its capability

- **WHEN** a manifest declares a layout without asking for `view.layout`
- **THEN** the manifest is refused

#### Scenario: A layout that proposes edits

- **WHEN** a layout answer proposes a note edit
- **THEN** the answer is refused, even when the plugin may propose edits

### Requirement: Plugin changes are proposals

A plugin SHALL NOT commit anything. Its edits SHALL wait in the Inbox with the
plugin's name and the note they change until the reader accepts or rejects
them; accepting SHALL commit the whole proposed text as the reader's own save,
and SHALL be refused while the note has a draft or after its committed source
changed since the edit was proposed. The notes an import converts SHALL be
listed for the reader and created only when the reader confirms them.

#### Scenario: An edit waits in the Inbox

- **WHEN** a plugin returns an edit to a note
- **THEN** the note is unchanged until the reader accepts the edit in the Inbox

#### Scenario: An edit proposed against an older text

- **WHEN** the reader accepts an edit after the note's committed source changed
- **THEN** the edit is refused and the note keeps its current text

#### Scenario: An import waits for confirmation

- **WHEN** a plugin returns notes from an import
- **THEN** no note is created until the reader confirms them

### Requirement: Grants follow the vault and the plugin's code

Grants SHALL be kept per vault in the vault's settings in Mneme's
configuration directory, never inside the vault, as the digest of the plugin's
manifest and module and the granted capabilities. A changed digest or a revoked
grant SHALL stop the plugin from running until the reader grants it again.

#### Scenario: Changed code

- **WHEN** a granted plugin's code changes
- **THEN** it does not run until the reader grants its capabilities again

### Requirement: Plugin views show the plugin's layout

A view block with `layout: plugin` and `plugin: <name>` SHALL select its rows as
a table does, send them to the plugin when it is granted `view.layout`, and show
the Markdown the plugin returns read-only with the window's renderer.

#### Scenario: A plugin view

- **WHEN** a note holds a view that names a granted layout plugin
- **THEN** the view shows the plugin's Markdown in its place

### Requirement: Imports pass names and text

An import SHALL pass the plugin the name and text of each file the reader
picked, never its path, within limits on the number and size of files, and
SHALL leave out a file that is not UTF-8 text, saying so.

#### Scenario: A file that is not text

- **WHEN** the reader picks a file that is not UTF-8 text
- **THEN** the plugin does not receive it and the review names it
