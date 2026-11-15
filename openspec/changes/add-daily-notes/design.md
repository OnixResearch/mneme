# Design: daily notes

## Context

Daily notes are ordinary Markdown notes whose relative path is derived from a
local civil date. The date/time boundary must work without a date-time crate
and without `unsafe`.

## Goals

- Make opening today idempotent and keep journal files in the selected vault.
- Navigate existing daily notes without manufacturing intermediate files.
- Keep calendar arithmetic testable and time-zone file I/O at the desktop
  boundary.

## Non-goals

- Network time-zone lookup, time-zone editing UI beyond the host's `TZ`,
  automatic creation of missing previous/next notes, or changing file-sync
  ownership.

## Decisions

- Per-vault preferences live in `Store` section `daily`. Defaults are folder
  `journal` and date format `YYYY-MM-DD`; the palette command edits both. The
  folder must be a safe vault-relative path. The format must contain each of
  `YYYY`, `MM` and `DD` once, and may use punctuation between them; it names
  Markdown files below the configured folder.
- `Open today's note` computes the host's local date and opens the same path on
  repeated use. A missing path is initialized from `templates/Daily.md` with
  template variables filled, or `# YYYY-MM-DD` when that template is absent.
  Previous/next select the nearest indexed date strictly before/after the open
  daily note, or today's date when the open note is not daily.
- The `daily` notes boundary reads `$TZ` as an optional `:Area/City` or
  `Area/City` name from `/etc/zoneinfo` or `/usr/share/zoneinfo`; otherwise it
  reads `/etc/localtime`. If none can be decoded, it returns UTC and the shell
  reports that fallback once in its status line.
- TZif v2+ transition timestamps use the 64-bit table. When the current instant
  is past the last table transition, a valid POSIX footer rule is used; absent
  or unsupported footer rules retain the table's last offset. Calendar
  conversion uses days-from-civil arithmetic and is pure/testable.
- A date-only wiki target `YYYY-MM-DD` resolves through the indexed note's
  filename/title path, so a journal file named for that date works in links and
  backlinks without a second daily-note link mechanism.
- The palette shortcut is `Ctrl+Alt+D`; previous and next remain palette
  commands.
