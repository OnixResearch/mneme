# Notes vault

## MODIFIED Requirements

### Requirement: Note creation through the document coordinator

The shell SHALL create notes by writing an exact AsciiDoc or Markdown working file, in the format the user picks or the vault's preferred format, and committing it through the existing document import path. It SHALL validate the title, refuse an existing working file or committed path, and report the failure without leaving a committed record.

#### Scenario: Created note is committed and opened

- **WHEN** the user creates a note with a valid unique title
- **THEN** a document record with that title and derived path is committed
- **AND** the shell opens the committed note

#### Scenario: The picked format names the file

- **WHEN** the user creates a note titled `Garden plan` as Markdown
- **THEN** the note is committed at `garden-plan.md` starting with `# Garden plan`

#### Scenario: Collision is refused

- **WHEN** the derived path already exists as a working file or committed document
- **THEN** creation fails with an actionable message
- **AND** no new document record is committed

#### Scenario: Invalid title is refused before writing

- **WHEN** the requested title is empty, too long, or contains control characters
- **THEN** creation fails before any working file or record is written
