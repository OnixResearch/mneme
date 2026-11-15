# Tasks: add-search-operators

## 1. Search core

- [x] 1.1 Parse AND terms, phrases, OR clauses, exclusions, fields, checklist state, and bounded regular expressions; verify parser, matcher, refusal, and paging unit tests with `cargo test --offline -q -p mneme-notes -p mneme-desktop -p mneme-eval` (all passed).
- [x] 1.2 Return paged matching lines and explicit skipped/bound reasons; verify the desktop line navigation and replacement review/commit paths with the production-backed `ui/search` acceptance suite (15/15 passed).

## 2. Desktop replacement

- [x] 2.1 Preview each affected note and line with before/after, refuse unsaved drafts, commit one revision, and publish folder files; verify with `replace-review-commits-one-folder-revision` and `replace-refuses-unsaved-draft` (both passed).

## 3. Acceptance and records

- [x] 3.1 Register `ui/search` and `search-operators` with one real-vault case per operator, paging, incompleteness, and replacement; verify the full acceptance run (all capabilities passed except the five permitted comparator manifest-digest cases).
- [x] 3.2 Run strict OpenSpec validation, Octet, npm checks, and the :81 visual check: strict validation passed; the Octet strict profile was clean, with no new full-catalog findings outside accepted families; the operator results and replacement review were visually verified. `npm run check` passed spec validation but its docs checker remains blocked by missing coverage rows for `add-search-operators` / `search-operators` and by the other active changes `add-hover-preview` and `add-optional-inet-compute`; the brief reserves those docs updates for the integrator.
