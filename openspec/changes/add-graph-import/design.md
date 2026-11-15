# Design: add-graph-import

## Context

The vault already commits individual notes through the document coordinator, indexes Markdown front matter and wiki links, and renders `mneme-view` table blocks. Imports need a deterministic converter, a bounded folder walk and an explicit record of work that remains as written or is not imported.

## Goals

- Import Logseq pages and dated journals with resolved namespace links, page properties, working tags and an honest list of retained block syntax.
- Import Notion Markdown pages and CSV databases with cleaned IDs, usable local links, row properties and a table view.
- Show the result by opening a report note committed to the same vault.
- Bound file discovery, CSV parsing and report size; refuse malformed CSV rather than guessing.

## Non-goals

- Importing Logseq block identity, embeds, queries or arbitrary macros into Mneme behavior.
- Importing Notion rich-text blocks, images or attachments into native objects.
- Reproducing every extension of YAML, Markdown, CSV, Logseq or Notion.

## Decisions

### 1. Pure conversion and effect boundary

`mneme-notes::vault::imports` accepts relative UTF-8 file records and returns converted notes plus a report. `notes::import` alone walks the folder and commits each converted note through the existing `Vault` document-import path. A failed commit is retained in the report; it does not stop later notes from being attempted. The report is committed last and opened in the desktop.

### 2. Logseq properties and paths

Files in `pages/` map to logical paths without the `pages/` prefix. A namespace such as `team/plan.md` stays a folder path `team/plan.md`, so `[[team/plan]]` resolves. The first block's `key:: value` lines become Markdown front matter. Later and bullet-prefixed property lines become entries in the `logseq_block_properties` front-matter list, prefixed with their one-based source line number; they remain note properties without pretending block scope exists in Mneme. Journal names must be `YYYY_MM_DD.md` with month 1–12 and day 1–31 and map to `journal/YYYY-MM-DD.md`. Block references and `{{...}}` macros remain unchanged and every occurrence is reported.

### 3. Notion pages and links

A trailing space and exactly 32 hexadecimal digits are removed from page and directory names. A simple Markdown link with a path and optional `#heading` target, without nested or escaped bracket/parenthesis delimiters, is rewritten to `[[clean/path#heading|label]]` only when its destination names one imported page. External links, image links, links with unsupported delimiters and unresolved links remain byte-for-byte text and are reported. CSV page names receive the same ID cleanup.

### 4. CSV rows and views

The reader supports UTF-8 CSV records with comma separators, quoted fields, doubled quotes, embedded commas and line breaks, CRLF or LF record endings, and an optional UTF-8 BOM. It rejects bare CR, quotes in unquoted fields, bytes after a closing quote, invalid UTF-8, and ragged database rows. It limits a CSV to 8 MiB, 5,000 data rows, 64 columns (the vault's indexed-property limit) and 64 KiB per field. Each row is a separate Markdown note with every CSV column in front matter. Column names are trimmed, unsupported punctuation becomes `-`, and duplicates receive numeric suffixes; changed names are listed in the report. Cell values are double-quoted and escape backslash, quote, CR, LF and tab so the vault property reader recovers the original value. A malformed or over-limit CSV is listed as not imported while valid pages and databases continue. Row files live below `databases/<database>/rows/`; the sibling database view queries that folder and uses the existing 500-row maximum.

### 5. Bounds and reporting

Discovery follows no symlinks, descends at most 16 directories, reads at most 10,000 files and 64 MiB total, and caps individual input files at 8 MiB. A Logseq page exceeding the vault's 64 indexed-property limit is listed instead of being imported with truncated properties. Unsupported files, invalid UTF-8, invalid journal names, retained constructs and commit failures appear in the report. The report is a normal note under `imports/` and opens after the command finishes. Imports refuse before committing when the report itself cannot fit in a note.
