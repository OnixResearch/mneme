# Add rich rendering

## Why

Mneme's rendered view showed formulas, footnotes, diagrams and code as source, even though it already opened Markdown and AsciiDoc notes in a rendered reader. This leaves ordinary technical notes hard to read and makes footnote navigation impossible.

## What Changes

- Highlight lexical tokens in common fenced/source-block languages while retaining plain source for unknown languages.
- Lay out a bounded TeX subset with Iced, number and cross-link Markdown and AsciiDoc footnotes, and draw supported Mermaid flowcharts and sequence diagrams.
- Preserve every unsupported or malformed construct as visible source with a reason.
- Add a required `ui/rich` acceptance suite covering both formats and deterministic formula-cost accounting.

## Capabilities

- `rich-rendering`: bounded, native rendering of code, math, footnotes and supported Mermaid diagrams.

## Impact

The desktop preview parser and shell views change. No engine, dependency, vault-data, settings, or network behavior changes. The acceptance fixtures, capability map and native OpenSpec records bind the behavior to production parser paths.

## Dependencies

- Issue [#24](https://github.com/OnixResearch/mneme/issues/24).
- [Rendered editing](../archive/2026-11-14-add-rendered-editing/proposal.md) supplies the reader surface and part scroll state.
- [AsciiDoc documents](../archive/2026-11-10-add-asciidoc-documents/proposal.md) supplies the existing source-block and inline-macro parser.
