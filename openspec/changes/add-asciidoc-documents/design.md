# AsciiDoc document design

## Context

AsciiDoc is the authored prose format. Structured records own entity metadata; immutable source blobs and committed manifests identify accepted document revisions. Working files remain editable outside Mneme, but unvalidated filesystem state cannot silently replace a committed query snapshot.

AsciiDoc provides document attributes, explicit anchors, and includes. These do not supply application-wide identity or a typed entity schema. The Asciidoctor source map exposes block source locations with limitations, and its asset catalog is not a complete source-level reference graph. An ordinary AST must therefore not be treated as a lossless editable syntax tree.

Official references:

- [Document attributes](https://docs.asciidoctor.org/asciidoc/latest/attributes/document-attributes/)
- [IDs](https://docs.asciidoctor.org/asciidoc/latest/attributes/id/)
- [Include directive](https://docs.asciidoctor.org/asciidoc/latest/directives/include/)
- [Source map limitations](https://docs.asciidoctor.org/asciidoctor/latest/api/sourcemap/)
- [Asset catalog](https://docs.asciidoctor.org/asciidoctor/latest/api/catalog-assets/)

## Goals / Non-Goals

### Goals

- Support faithful source editing and preview without rewriting unrelated prose.
- Give documents stable identity and an explicit, validated binding to entity records.
- Make includes, evidence spans, rendering configuration, and diagnostics reproducible at a revision.
- Preserve complete committed snapshots when imports or rendering fail, and distinguish accepted revisions from incomplete working-file publication.

### Non-Goals

- Lossless WYSIWYG or AST-based block editing.
- Making AsciiDoc attributes a second metadata database.
- Remote includes, arbitrary extension execution, publishing websites, or collaborative text merging.
- Treating every sentence or link as an accepted assertion automatically.

## Decisions

### 1. Preserve source bytes and separate document identity from entity binding

A document receives an opaque ID independent of path, title, or hash. An optional reserved header attribute, `:entity-id: <opaque-id>`, binds it to an existing authorized entity. The initial binding syntax is a literal value in the document header, without substitutions or conditionals. Duplicate, conflicting, malformed, or inaccessible bindings reject the import candidate. Documents may remain unbound; multiple documents can deliberately describe the same entity.

Renaming a file preserves the document ID through an explicit move operation. An externally observed rename requires a confirmed identity match or an import proposal; identical content alone is not sufficient to merge identities. Entity properties remain in structured records. A generated metadata panel is a view, and changing a property must not rewrite the document body. A deliberate binding edit is a localized source patch reviewed as part of the commit.

Alternative: use path or generated section IDs as identity. Rejected because renames and heading edits would change references. Alternative: duplicate entity properties in document attributes. Rejected because it creates conflicting authorities.

### 2. Import edits through the existing workspace coordinator

The document adapter captures exact supported source bytes, content hash, candidate base revision, and requested binding changes. The prototype accepts UTF-8 source while preserving its original supported line endings and whitespace; it reports unsupported input without normalization. Validation and preview may operate on a draft, clearly labeled with its candidate ID. Authoritative queries continue to use committed revisions.

Saving uses a compare-and-swap base revision and idempotency key. Publication follows the staging and recovery protocol owned by workspace transactions. Before manifest commitment, a resumed candidate must revalidate its base; a conflict leaves the prior committed revision authoritative. After manifest commitment, recovery preserves that accepted revision and resumes its pending working-file publication without a new commit or a stale-base rejection of the already accepted command. Publication verifies expected prior working bytes and reports divergence rather than overwriting external edits. Mutation results distinguish committed revision from publication state. A newly visible manifest cannot reference unstaged source bytes; later pruning or erasure can make retained sources explicitly unavailable under policy. Parse or include errors before commitment keep the last-known-good committed revision available.

Alternative: directly save editor text and immediately rebuild indexes. Rejected because the file and database are not one atomic transaction and an invalid edit would become visible prematurely.

### 3. Resolve includes as a bounded, pinned dependency closure

Include resolution is an application service, not unrestricted renderer filesystem access. The allowlist initially contains designated workspace document and asset roots. Resolve canonical paths and reject traversal, symlink escape, remote URI targets, cycles, and missing required inputs. Set explicit maximum depth, total expanded bytes, input count, and processing time. Errors identify the source directive without leaking paths outside the authorized scope.

A preview or accepted render names its root revision, included source revisions, configuration version, current authorization/erasure generation, and diagnostics. Rendering an older committed revision uses its retained closure, not today's working files, only while current policy permits those inputs. A pruned or forgotten include produces an unavailable-source diagnostic instead of a cache bypass. Access or erasure changes invalidate affected previews before redisplay. Included text belongs to the included source document; occurrence relationships identify where it was embedded. An include change invalidates affected previews and extracted projections. Conditional attributes are pinned rendering configuration, and extraction records which configured view it observed.

Alternative: let the renderer expand the live filesystem. Rejected because results would depend on unrecorded files, allowlist bypasses, and changing external state.

### 4. Render a restricted preview, then sanitize it

The preview has no network fetching, executable custom extensions, or arbitrary shell/file access. Custom macros must be implemented by an explicitly registered, versioned allowlist and obey the same resource policy. Sanitize the output HTML, including raw passthrough content, event handlers, scripts, dangerous URLs, and unsafe embedded elements. Local assets are served through authorized handles; navigation to an external link is an explicit host action and never an automatic fetch during rendering.

The renderer is an adapter behind a fixture suite; selecting Asciidoctor or a Rust processor requires checking the actual feature subset and source-location behavior. A renderer's safe-mode switch alone is not the preview security boundary.

Alternative: trust generated HTML because the input is local. Rejected because imported documents and tool-produced text can contain active content.

### 5. Anchor evidence to retained input, not rendered offsets

Evidence locations contain a document ID, exact source revision/hash, and validated UTF-8 byte range; line/column positions are derived for display. A rendered excerpt carries mappings to its original source documents where available. Explicit anchors assist navigation but do not replace revision-bound locations. When mapping is ambiguous or unavailable, show the document revision and diagnostic rather than inventing a precise span.

Extraction yields authored-statement observations or proposed assertions with source provenance. Rendered metadata is labeled as a projection and must not be re-extracted as independent supporting evidence. Included duplicates retain common ancestry. Unavailable or erased source revisions are reported as such rather than silently redirecting evidence to current text. Raw-source pruning can leave a permitted claim with uninspectable evidence; assertion retraction and explicit forget have distinct semantics supplied by retention, and an unavailable excerpt alone does not prove either occurred.

## Risks / Trade-offs

- Source-first editing is less immediately familiar than a rich block editor; it preserves source fidelity and allows a later editor to earn round-trip guarantees.
- Processor compatibility varies. A supported syntax matrix and fixtures are required before promising parity with another implementation.
- Pinning include closures consumes storage and complicates retention. The retention service must account for references without making deletion impossible.
- Byte spans become stale after edits; storing exact revisions makes old evidence meaningful while new revisions require fresh extraction.
- Filesystem watchers can miss events. Explicit import/reconciliation must supplement notifications and use coordinator conflict checks.

## Migration Plan

1. Introduce the document and binding records alongside the typed-record schema, with a schema version and no automatic migration of external attributes into entity properties.
2. Deliver one UTF-8 document import/save/preview path with exact-byte recovery before enabling includes.
3. Add the bounded include adapter and evidence mapping fixtures, then integrate property editing and extraction consumers.
4. Rebuild render caches and extracted projections after processor/configuration version changes. Preserve accepted source revisions; failed migrations leave the prior workspace revision readable.
5. Keep imported files untouched until the user commits an explicit source mutation. Provide diagnostics and export of retained bytes if a document cannot be migrated.
