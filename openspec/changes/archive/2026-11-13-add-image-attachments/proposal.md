# Add retained image attachments

## Why

Mneme retains arbitrary source bytes, but notes currently replace image macros
with alt text or suppress them. A useful image attachment must retain original
bytes, display locally, remain revision-bound and obey the same visibility and
forget rules as text.

## What Changes

- Import bounded PNG/JPEG images as canonical source revisions, validating
  actual format and dimensions rather than trusting a filename or MIME label.
- Embed a pinned image reference in AsciiDoc notes and render it in the native
  desktop and restricted HTML preview without fetching external resources.
- Keep authored captions searchable as note text, explicitly distinct from
  machine-generated interpretations or evidence of image contents.
- Expose bounded, authorized image reads to CLI and agent/MCP consumers.
- Reject malformed, oversized, unsupported and cross-scope image references;
  withhold forgotten/pruned images even in historical previews and caches.

## Capabilities

### New Capabilities

- `image-attachments`: revision-bound local image import, display and access.

### Modified Capabilities

None. Existing document and memory requirements continue to apply.

## Impact

Prerequisites: `add-canonical-workspace`, `add-evidence-memory`,
`add-retention-and-retraction`, `add-asciidoc-documents`,
`add-agent-memory-api`, `add-notes-vault`.
No OCR, image embeddings, automatic captions, remote model, or cloud upload is
implied. Those need their own measured model and provenance contracts.
