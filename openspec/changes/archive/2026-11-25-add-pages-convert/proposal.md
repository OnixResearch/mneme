# Convert retained PDFs into searchable AsciiDoc and EPUB 3

## Why

[#88](https://github.com/OnixResearch/mneme/issues/88) requires retained PDFs in a Mneme workspace to be convertible into:
1. A searchable, filable AsciiDoc (`.adoc`) companion `document` + `source-revision` so `mneme-recall`, heading outlines, anchors, and relation extraction operate over full document text.
2. An optional EPUB 3 (`.epub`, `application/epub+zip`) export derived from the same structured intermediate representation.

All while preserving Mneme's core invariants: the original PDF remains untouched as a canonical `retained` `source-revision`, and every derived `.adoc` / `.epub` records `acquisition: derived(source, backend, backend-version)` and `derived-from` pointing to the exact upstream PDF `source-revision`.

## What Changes

- Add `mneme pages convert <ROOT> --scope <SCOPE> --source <SOURCE_REV_ID>` with `--format adoc|epub|both`, `--backend auto|arxiv-html|pdftotext|ocria-nano|unlimited-ocr`, `--out <DIR>`, `--allow-network`, `--source-url`, `--title`, `--path`, and `--retain-epub`.
- Add optional `--convert adoc|epub|both` on `mneme pages import` (default off).
- Add `mneme_doc::Documents::save_derived_source` in `mneme-core` so derived `.adoc` documents commit atomically as `document` + `source-revision` with `acquisition: derived(source, backend, backend-version)` and `derived-from`.
- Implement deterministic IR -> AsciiDoc and IR -> EPUB 3 emitters (stored `mimetype`, `META-INF/container.xml`, `OEBPS/content.opf`, `OEBPS/nav.xhtml`, `OEBPS/style.css`, chapter XHTML5) with fixed timestamps for reproducible output.
- Implement bounded, fail-closed backend cascade (`arxiv-html` opt-in with `--allow-network` preserving `<math>` TeX, local `pdftotext`/`pdfinfo` preferring PDF `/Title` metadata, and explicit fail-closed diagnostics for scanned/empty PDFs or unconfigured OCR backends).

## Capabilities

### New Capabilities

- `pages-convert`: deterministic PDF-to-AsciiDoc and PDF-to-EPUB 3 conversion with `derived` acquisition provenance.

### Modified Capabilities

None.

## Impact

- `mneme-core` (`mneme-doc`): adds `Documents::save_derived_source`.
- `mneme` (`mneme-cli`): adds `mneme pages convert`, `--convert` on `mneme pages import`, IR/AsciiDoc/EPUB 3 builders, and fixture/CLI/recall tests.
- No kernel decision in `mneme-kernel` is affected.

## Dependencies

- `add-derived-acquisition`: `derived(source, backend, backend-version)` on `source-revision` records.
- `add-handwriting-pages`: retained PDF page originals and bounded Poppler tool execution.
