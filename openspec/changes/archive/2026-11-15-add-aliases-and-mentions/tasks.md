# Tasks: add-aliases-and-mentions

## 1. Note identity and bounded scanning

- [x] 1.1 Resolve aliases from Markdown and AsciiDoc properties, preserve ambiguity for collisions, and include aliases in switcher and completion candidates; verify with resolver, ranking, completion and vault tests.
- [x] 1.2 Scan committed notes for case-insensitive whole-word mentions outside links and code; verify Markdown/AsciiDoc exclusions, bounds and coverage with core tests.
- [x] 1.3 Keep alias-targeted wiki links intact during rename; verify the rewrite and resolver together.

## 2. Desktop linking

- [x] 2.1 Show source note, line, excerpt and a Link action in the Links tab; verify rendered UI and shell update tests.
- [x] 2.2 Revalidate listed revision, source digest and occurrence text; refuse drafts and commit only the selected replacement through Vault; verify real-workspace tests.
- [x] 2.3 Refresh the note list after a successful committed mention link; verify shell update behavior.

## 3. Acceptance

- [x] 3.1 Register `ui/mentions` with alias collision, scan exclusion, one-occurrence rewrite, stale revision and draft refusal cases; verify the required acceptance runner.
- [x] 3.2 Validate this change and the repository documentation checks.
- [x] 3.3 Verify the Links tab and Link action under Xvfb.
