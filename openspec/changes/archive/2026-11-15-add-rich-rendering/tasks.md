## Tasks

- [x] 1.1 Add bounded tokenization, math parsing/layout and Mermaid parsing/layout; verified by the parser/unit tests in `cargo test --offline -q -p mneme-notes -p mneme-desktop -p mneme-eval` and a clean Octet strict profile.
- [x] 1.2 Integrate Markdown and AsciiDoc footnotes, math, diagrams and code highlighting in the rendered view; verified by `ui/rich` (19/19), including fallback/refusal cases, plus visual rendering and both footnote link directions on display `:87`.
- [x] 1.3 Register `ui/rich` cases for both formats, malformed input and many-formula cost; verified by `many-formulas-bounded-cost`: 9,600 measured steps for 96 formulas, below the 200,000-step ceiling.
- [x] 1.4 Run required Rust, acceptance, Octet and OpenSpec checks; `cargo fmt`, strict Clippy, Rust tests, `ui/rich` 19/19, OpenSpec validation and Octet strict status passed. Full acceptance had only the five permitted comparator-self-test fixture-digest failures. `npm run check`/`check:tooling` was attempted but its docs scope prerequisite is integration-owned `docs/plan.json`; Main directed ignoring that gate here.
