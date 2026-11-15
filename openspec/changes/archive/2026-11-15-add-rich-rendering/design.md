# Design: add-rich-rendering

## Context

The preview already parses a documented Markdown and AsciiDoc subset and the editor has a source highlighter. The editor highlighter tracks Markdown/AsciiDoc editing syntax one line at a time; it does not tokenize languages inside fenced/source blocks. The reader must keep using the original note source for edits and must not require an embedded browser or remote renderer.

## Goals

- Render supported constructs in the existing reader, in both note formats where they have syntax counterparts.
- Keep parsing and layout deterministic and bounded. Show the original construct and a reason for every malformed, oversized or unsupported input.
- Make footnote references and footnote entries navigable in both directions.
- Measure parser/layout work on a note with many formulas and keep a generous acceptance bound.

## Non-goals

- Full TeX, Markdown, AsciiDoc or Mermaid compatibility; code parsing or semantic language analysis; syntax themes configurable by users; diagram editing; HTML or JavaScript rendering; formula evaluation.
- Persisting any rendered result or changing source bytes.

## Decisions

### 1. Tokenize code with a local lexical subset

`preview::code` uses a bounded Rust scanner and returns byte ranges grouped as keywords, strings, comments or numbers. It supports Rust, Python, JavaScript/TypeScript, JSON/JSONC, TOML, YAML, shell, Markdown, C/C++ and Go aliases. It is lexical highlighting rather than a grammar parser; it recognizes common tokens and leaves unrecognized language names plain. The editor's existing highlighter remains dedicated to source-markup editing.

### 2. Lay out a small TeX subset as glyphs and rules

`preview::math` accepts Greek names alpha, beta, gamma, delta, epsilon, theta, lambda, mu, pi, rho, sigma, phi and omega (plus supported uppercase forms); common relation, arithmetic, set, arrow and calculus symbols; scripts; groups; `\\frac`, `\\sqrt`, `\\sum`, `\\int`, `\\left`/`\\right`, and text/operator-name commands. It composes glyph positions and horizontal fraction/root rules in logical pixels and the shell draws them on an Iced canvas. Unsupported commands and malformed groups keep their delimited source and a reason. Markdown `$...$` and `$$...$$` and AsciiDoc `stem:[...]`, `latexmath:[...]`, `[stem]` and `[latexmath]` blocks use the same layout core.

### 3. Number and navigate footnotes

Markdown single-line `[^label]: text` definitions and `[^label]` references are collected after parsing. AsciiDoc `footnote:[text]` creates an inline note. References receive stable display numbers in encounter order, and a final footnote list retains a source marker for the return jump. References jump to the rendered list; list anchors scroll back to the matching source reference, skipping the Markdown definition marker.

### 4. Parse and draw a bounded Mermaid subset

`preview::diagram` accepts Mermaid `flowchart`/`graph` TD/TB/LR headers, bracket, rounded and diamond node shapes, `-->`, `---`, `-.->` and `==>` edges with bounded labels, and `sequenceDiagram` participants, aliases, `->>`/`-->>` messages and notes. Deterministic layout coordinates are drawn by Iced canvas; other Mermaid kinds and malformed blocks remain source with the parser reason. This is not a general Mermaid implementation.

### 5. Bound inputs and measure formula work

The reader rejects full-preview parsing above 512 KiB and shows the source editor with its existing size notice. The pure parser returns a bounded 4,096-character source excerpt and reason when called directly above that limit. Code highlighting caps a source run at 512 KiB and 16,384 lines; math caps each formula at 4,096 bytes, 32,768 scanner steps, 1,024 syntax nodes, depth 32 and final dimensions 8,192 by 4,096 logical pixels; Mermaid caps source at 16 KiB, 128 lines, 64 items and 16 sequence participants. The `many-formulas-bounded-cost` case parses 96 copies of `Equation $x^2 + y^2 = z^2$.` and records 9,600 deterministic parser/layout steps, against a 200,000-step ceiling. This count is a reproducible work proxy, not a wall-clock performance claim.
