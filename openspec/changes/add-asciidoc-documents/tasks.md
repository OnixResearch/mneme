## 1. Identity and source imports

- [ ] 1.1 Define versioned document, binding, and source-location records using typed-records; verify stable IDs survive moves and conflicting or substituted `entity-id` bindings are rejected.
- [ ] 1.2 Implement UTF-8 candidate imports with exact-byte snapshots and explicit diagnostics; verify whitespace, line endings, external edits, and malformed input against retained source fixtures.
- [ ] 1.3 Route save, move, and binding changes through the coordinator with base revisions and idempotency keys; verify pre-commit stale candidates conflict, post-commit recovery creates no new revision, and pending publication checks expected working bytes without overwriting external edits.

## 2. Processing and evidence

- [ ] 2.1 Implement a canonical-path include resolver with scope allowlists and explicit depth, byte, count, and time limits; verify cycles, missing sources, traversal, symlink escape, and remote includes fail safely.
- [ ] 2.2 Pin include closures and rendering configuration to preview artifacts; verify historical previews use retained dependencies, current access/erasure gates suppress unavailable inputs, and dependency or policy changes invalidate the affected cache.
- [ ] 2.3 Select and wrap a processor against a supported-syntax fixture matrix, then sanitize rendered HTML; verify passthrough scripts, event handlers, unsafe URLs, and custom macro attempts cannot execute or fetch resources.
- [ ] 2.4 Produce revision-bound UTF-8 source spans and include occurrence mappings; verify excerpts match exact retained bytes and unavailable mappings produce diagnostics instead of fabricated spans.

## 3. Editing integration

- [ ] 3.1 Expose draft preview and commit diagnostics through the shared API; verify draft identity and committed revision remain distinguishable after a failed import.
- [ ] 3.2 Implement structured-property edits and deliberate localized binding patches; verify property-only edits leave all document source bytes unchanged.
- [ ] 3.3 Integrate extraction proposals and render-cache invalidation with evidence consumers; verify repeated includes and generated metadata do not become independent evidence and processor-version changes trigger rebuilds.
