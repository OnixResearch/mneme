# Design: add-export-publish

## Context

The rendered desktop preview already parses bounded AsciiDoc and Markdown
source into safe blocks. The vault index contains only notes returned by one
committed catalog read in the active scope. Pinned image loading checks both
scope and retention. The separate engine HTML preview expands documents for
its authoring workflow and does not rewrite note links into export pages.

## Goals

- Produce an offline HTML directory whose included wiki links resolve between
  page files and whose pinned image bytes are local.
- Produce a structurally valid PDF 1.4 for the supported text blocks, without
  new dependencies.
- Make folder and tag site selection explicit and ensure outside-set links
  stay text rather than pointing to private or missing pages.
- Read committed note content from a fresh scope-bound index and never read
  private memory records or resurrect forgotten sources.

## Non-goals

- A web server, cloud publishing integration, or generated JavaScript.
- Rendering dynamic vault views, general HTML, arbitrary local-file links, or
  external resources into the output.
- Embedding raster images in PDFs, shaping arbitrary Unicode fonts, or claiming
  that the bounded preview parser is a lossless source renderer.

## Decisions

### 1. One renderer, shell-owned files

The pure `mneme_desktop::preview::export` API consumes a `NoteIndex`, selected
IDs, and already-authorized pinned image bytes. It returns relative artifact
paths and bytes. The desktop shell obtains a fresh index, reads images through
the engine's scope-and-retention checked loader, and writes each file with
create-new semantics into an empty user-selected directory.

### 2. Site selection and links

A blank folder selector means the vault root; a non-empty path selects notes
under that folder; a value beginning with `#` selects that tag. Each note page
uses a stable title slug plus its record ID. Wiki links are rewritten only when
the target resolves unambiguously inside the selected ID set. Other wiki links
show their authored label as text. Each page embeds its stylesheet; retained
pinned images are copied to an `images/` subdirectory.

### 3. PDF subset and bounds

The deterministic writer emits uncompressed PDF 1.4 objects, a valid xref table,
Letter pages, Helvetica, Helvetica-Bold and Courier with WinAnsi encoding. It
supports wrapped text, headings, lists, quotes, admonitions, tables, rules and
fenced code from the app's preview parser. Unsupported WinAnsi characters are
replaced by `?` and counted by character. Images receive an omission notice
because this small writer does not embed raster data; dynamic vault views are
not expanded. Source, text-line and output-byte limits refuse oversized input
rather than returning a partial document.

### 4. Privacy boundary

Every export is built from a new `Vault::index()` for the current authorized
scope. A selected ID absent from that index or a source the index cannot read
is refused. Pinned images are loaded at that index revision with the same
scope and current forget barrier. The exporter never inspects private memory
records or unsaved editor text.
