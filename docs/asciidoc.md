# AsciiDoc source and preview

Mneme treats exact AsciiDoc source bytes as authoritative. The Rust document
adapter stores each accepted source revision as an immutable `SourceRevision`
blob and references it from a stable `Document` identity. It does not claim a
lossless syntax tree or general Asciidoctor compatibility.

## Supported source subset

The bounded native processor accepts UTF-8 source and preserves the original
line endings, whitespace, and trailing spaces byte-for-byte.

- Document title `= Title` and header attributes `:name: value`.
- A literal `:entity-id: <opaque-id>` header attribute. Duplicate, conditional,
  unset, substituted, non-literal, malformed, missing, or unauthorized bindings
  reject the import candidate. Exactly one header declaration is accepted.
- Headings from `= ` through `====== `.
- Paragraphs.
- Simple unordered (`* `) and ordered (`. `) lists.
- Listing blocks delimited by `----` or `....`, rendered as escaped preformatted
  text.
- Explicit anchors `[[id]]`, `[[id,label]]`, `[#id]`, and `[#id,label]`.
  Heading IDs are not generated implicitly.
- Include directives `include::path[]` and `include::path[opts=optional]`.
  Other include attributes are not interpreted.
- Safe local links: `link:#anchor[text]`, `xref:anchor[text]`, and ordinary
  escaped prose. External link targets are never made automatically navigable.
- Images are reported as unfetched external assets; their alt text is displayed.

## Explicitly unsupported or escaped

No raw HTML, script, event handler, inline passthrough, raw passthrough block,
style, custom macro, table, or conditional directive executes. The processor
escapes the bytes, adds a source-local diagnostic, and continues where possible.
Unsupported constructs do not gain trust merely because the input is local.
Unknown include attributes, remote or absolute includes, path escapes, cycles,
missing required inputs, and exceeded resource limits reject the candidate.
Missing optional inputs produce a non-fatal `include-optional-missing`
diagnostic.

The preview emits only a fixed set of HTML tags and escapes every source text
value. It performs no network fetch, shell execution, or registered extension
call. A generated entity metadata panel is marked
`data-projection="entity-metadata"` and is never treated as authored source or
independent evidence.

## Includes, preview, and cache identity

Include resolution runs against committed documents through an allowed logical
path root. Default policy allows the workspace-relative root, a depth of 8, 64
inputs, 4 MiB of source, and 1 second of resolution. Each accepted root document
stores a dictionary of canonical included paths to pinned source revisions.
Historical previews use that pinned closure rather than current working files or
newer include revisions. Current source availability overlays are still applied:
pruned, erased, forgotten, missing, or unauthorized inputs produce diagnostics
without substituted text.

A preview artifact identifies its document revision, workspace revision,
eligibility generation, source digest when available, include closure,
configuration version/fingerprint, and processor version. Cache lookup requires
an exact key over document revision, generation, configuration fingerprint,
processor version, and included source revisions. Any change misses the old
entry and requires a rebuild.

## Evidence and extraction

Anchors are `DocumentAnchor` records carrying the document, pinned source
revision, inclusive byte span, anchor name, optional label, and display line and
column. Extraction returns revision-bound `ExtractionCandidate` values; it does
not accept assertions. Each candidate carries its origin source pin and exact
byte span. Repeated includes of one source paragraph produce one candidate with
multiple occurrence mappings; the copies are not independent corroboration.
Generated metadata and rendered HTML are excluded from extraction. Evidence can
cite a document's `SourceRevision` directly with a validated span; later source
revisions do not move the pinned citation.

## Markdown notes

A note whose path ends in `.md` or `.markdown`, in any letter case, is
Markdown; the same exact-bytes, revision and preview rules apply. The engine
module is `mneme_doc::markdown` and the desktop reading view is
`mneme_desktop::preview::parse_in`.

- Front matter is the block between a first line `---` and the next `---` or
  `...` line, read as `key: value` lines. `title:` sets the title and
  `entity-id:` the literal binding, validated like `:entity-id:`; other keys
  are kept and not interpreted. Binding a note rewrites only that line, adding
  front matter when there is none.
- Without a front matter title, the first `# ` heading outside fenced code is
  the title; a title given to the import still wins.
- There are no includes or anchors: `include::` lines are text and `[[...]]`
  is a wiki link whose target may contain commas.
- Recognized blocks: ATX headings, paragraphs with hard breaks (two trailing
  spaces or a backslash), `-`, `*`, `+` and numbered lists nested by
  indentation with `[ ]`/`[x]` boxes, fenced code with ```` ``` ```` or `~~~`,
  block quotes and `> [!kind]` callouts, pipe tables with a separator row,
  thematic breaks, and an image alone on its line. HTML comments are hidden.
- Recognized inline spans: `**strong**`, `*emphasis*` (an underscore inside a
  word is text), `` `code` ``, links such as `[label](https://example.com)`
  (a relative note path in parentheses is percent-decoded and resolved like a
  wiki link), `[[wiki links]]`, autolinks, bare URLs and backslash escapes.
- A wiki link may name a heading: `[[Note#Heading]]` opens the note at that
  heading and `[[#Heading]]` moves within the note. A line that is exactly
  `![[Note]]` or `![[Note#Heading]]` embeds that note, or the section under
  that heading, in the reading view, one level deep.
- Tags are the `tags:` list of the front matter and `#tag` words in prose
  outside code; a tag needs one character that is not a digit. AsciiDoc notes
  take their tags from a `:tags:` attribute entry.
- Every front matter field is a note property (`name: value`, `name: [a, b]`
  or `name:` followed by `- item` lines); AsciiDoc properties are the
  `:name: value` entries of the header. A fenced block whose language is
  `mneme-view` is a table or board view: `layout: table|board`, `from:
  all|#tag|folder`, `where: name = value` (also `!=`, `~`, `exists`,
  `missing`), `columns:`, `sort: name` or `-name`, `limit:`, and for a board
  `group:` and `lanes:`.
- Raw HTML is escaped, links keep only `http`, `https`, `mailto` or
  scheme-less targets, and images are never fetched; an attached image is
  written as `![caption](mneme-image:…)` and shown from its pinned source.
- Not read: setext headings, reference links, HTML blocks, footnotes and lazy
  continuation of quotes; such lines render as text and stay exact in the
  source.
