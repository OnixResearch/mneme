# daily-notes Specification

## Purpose

Provide an idempotent journal workflow that creates a note for the host's local date, navigates among existing daily notes, and resolves links named for journal dates.

## Requirements

### Requirement: Open today's journal note idempotently

The desktop SHALL open the local-date Markdown path under the configured vault-relative journal folder, creating it from `templates/Daily.md` when present or a plain date heading otherwise. Repeated opens SHALL resolve to the same note.

#### Scenario: The local date has no note yet
- **WHEN** the user opens today's note twice
- **THEN** one path is created and the second open selects the same note without replacing its content

### Requirement: Navigate among existing daily notes

The desktop SHALL move to the nearest existing daily note before or after the open daily note, or before or after today's date when the open note is not daily, skipping dates without notes.

#### Scenario: Journal notes have gaps
- **WHEN** the user selects previous or next
- **THEN** the nearest existing note on that side opens without creating missing dates

### Requirement: Configure safe daily paths per vault

The desktop SHALL store a safe vault-relative journal folder and date-path format in the vault's `daily` preferences section, defaulting to `journal` and `YYYY-MM-DD`.

#### Scenario: A user changes daily settings
- **WHEN** the user saves a folder and a format containing `YYYY`, `MM` and `DD`
- **THEN** the new path is used in that vault and unsafe paths or incomplete formats are refused

### Requirement: Decode the host's local civil date and time

The desktop SHALL derive local date and time from the host TZif zone, using 64-bit v2+ transitions and a footer rule after the transition table when supported; if no zone can be read it SHALL use UTC and report the fallback once.

#### Scenario: The named zone is unavailable
- **WHEN** neither the configured `TZ` file nor `/etc/localtime` can be decoded
- **THEN** the daily command uses UTC and reports the fallback in the status line

### Requirement: Resolve date-only journal links

The notes index SHALL resolve a date-only wiki link such as `[[2026-11-15]]` to the matching daily note.

#### Scenario: A note links to a journal date
- **WHEN** the vault contains the matching date-named note
- **THEN** the date-only wiki link resolves to that note
