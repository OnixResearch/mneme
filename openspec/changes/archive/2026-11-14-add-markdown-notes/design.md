# Design: add-markdown-notes

## Context

The document engine (`mneme_doc` in `OnixResearch/mneme-core`) parsed every
source as AsciiDoc: the header gave the title and the literal `:entity-id:`
binding, `include::` lines were resolved, `[[id]]` lines were anchors, and the
preview and extraction followed AsciiDoc blocks. The app's link parser,
highlighter and reading view were AsciiDoc-only as well, and the desktop
created every note as `slug.adoc` starting with `= Title`.

## Goals

- Markdown notes that read, link, highlight, render, bind and extract as
  Markdown, everywhere a note is read, while AsciiDoc behavior stays the same.
- One rule for which format a note is in, applied identically by the engine
  and the app, with no per-note setting to drift.
- No new dependency: the engine and the reading view stay bounded, escaping
  parsers whose work grows linearly with the source.

## Non-goals

- Opening a folder of Markdown files in place, importing external edits and
  importing an Obsidian vault; they follow in `add-folder-vaults`.
- Full CommonMark or GitHub Flavored Markdown: setext headings, reference
  links, HTML blocks, footnotes and lazy continuation of quotes are not read.
- Converting a note between formats.

## Decisions

### 1. The path chooses the format

`.md` and `.markdown`, compared without letter case, are Markdown; every other
path is AsciiDoc. The engine's `mneme_doc::markdown::is_note_path` and the
app's `mneme_notes::Format::of_path` implement the same rule over the file
extension (a dot-file such as `.md` has no extension). A format stored per
note could disagree with the bytes; the extension travels with the file into
any folder or other editor. Because the bytes move unchanged on a rename, a
rename that would change the format is refused.

### 2. Engine: front matter, no includes or anchors

A Markdown source's front matter is the block between a first line `---` and
the next `---` or `...` line; an unclosed block is not front matter. `title:`
sets the title and `entity-id:` the literal binding, validated like the
AsciiDoc one (`binding-invalid`, `binding-conflict`); other keys are kept and
ignored. Without a front matter title, the first `# ` heading outside fenced
code is the title, and the import request's title, when given, still wins as it
does for AsciiDoc. Markdown has no include or anchor syntax, so include
resolution and anchor scanning are skipped and `[[...]]` stays a wiki link.
Extraction reads runs of text lines outside front matter, fences, headings,
tables, comments and rules. Binding a note rewrites, inserts or removes only
the front matter `entity-id` line, creating front matter when there is none,
and the patched source must parse to exactly the requested binding. The source
is stored as `text/markdown`.

The engine preview renders a restricted subset as HTML: headings, paragraphs,
lists with disabled checkboxes, quotes, pipe tables, fenced code and rules.
Everything is escaped; links keep only `http`, `https`, `mailto` or
scheme-less targets; images become `[image: alt]` text and are never fetched;
wiki links become spans. A delimiter with no closer is remembered so later
positions do not search again, keeping inline work linear. The processor
version becomes `mneme-doc/0.3` because cached previews of `.md` sources were
rendered as AsciiDoc.

### 3. App core: format-aware links and highlighting

`linking::wiki_links(source, format)` skips fenced code in Markdown, where a
comma belongs to the target and `----` is a rule, and keeps the AsciiDoc rules
for AsciiDoc. The vault index parses each note's links in its own format and
offers `preferred_format`, Markdown when more than half of the indexed notes
are Markdown. `highlight::LineState::start(format)` carries the format, so the
scanner needs no other input: Markdown front matter can only open on the first
line, a fence closes on a run of its own character at least as long, and
`#tag` words are attributes.

### 4. Desktop: reading view, creation, images

`preview::parse_in(format, source)` reads Markdown into the same blocks as
AsciiDoc, so the view, link clicks, checklist toggles and pinned images work
unchanged. Callouts (`> [!warning] Title`) map onto the admonition kinds with
the title in bold above the body. A checklist box is shown only where the
core toggle accepts the line, so every box can be ticked. Relative link
targets are percent-decoded before the index resolves them. The preview cache
key includes the format. New notes take the picked format or the vault's
preferred one and start with `# Title` or `= Title`. An attached image is
inserted as `![caption](mneme-image:…)` in a Markdown note, which the reading
view resolves to its pinned source like `image::` in AsciiDoc.

## Risks

- A Markdown source with non-Markdown syntax renders as text, never as markup;
  the source stays exact.
- Front matter is read as `key: value` lines, not YAML; nested values are kept
  but not interpreted until properties read them.
