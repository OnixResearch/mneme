# Add daily notes

## Why

Issue [#25](https://github.com/OnixResearch/mneme/issues/25) asks Mneme to
provide the journal workflow common to local-first note apps: open or create
today's note, navigate between existing daily notes and link to a date.

## What Changes

- Add palette and `Ctrl+Alt+D` commands to open today's Markdown note under a
  configurable journal folder, creating it from `templates/Daily.md` or a
  plain date heading when absent.
- Add previous/next daily-note commands that skip missing dates.
- Store the folder and date-path format in the per-vault `daily` preferences
  section, defaulting to `journal` and `YYYY-MM-DD`.
- Resolve a date-only wiki link such as `[[2026-11-15]]` to the matching
  journal note.
- Determine local date and time with a pure TZif/calendar decoder; report UTC
  fallback once if the system time zone cannot be read.

## Capabilities

### New Capabilities

- `daily-notes`: journal note creation, date navigation and settings.

### Modified Capabilities

None.

## Impact

`mneme-notes` contains pure calendar and TZif decoding; the desktop notes
boundary reads system time-zone files and the shell integrates settings and
commands. `ui/daily` covers actual vault paths, link resolution and date
navigation. This change depends on templates and does not change the engine.

## Dependencies

- [Note templates](../2026-11-15-add-note-templates/proposal.md) supplies `Daily.md` and
  variable filling.
- [Issue #25](https://github.com/OnixResearch/mneme/issues/25).
