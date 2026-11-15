# Tasks: add-web-clipper

## 1. Pure import

- [x] 1.1 Add bounded HTML tokenization, readability extraction and Markdown
  conversion; verify headings, lists, links, image links, entities, omitted
  chrome, malformed markup and hostile relative links with unit tests.
- [x] 1.2 Expose a reusable HTML + final URL import function that creates
  `source` and `captured` properties; verify metadata and unsafe URL refusal.

## 2. Desktop fetch and note creation

- [x] 2.1 Load an optional configuration-directory fetcher and invoke it only
  through the pinned bounded JSON worker seam; verify request size/deadline,
  malformed and oversized output, invalid URLs, non-HTML and HTTP errors.
- [x] 2.2 Add the explicit palette URL form and create exactly one new note
  from each successful capture; verify a missing fetcher reports its
  configuration path without dispatching a command.

## 3. Acceptance and records

- [x] 3.1 Register `ui/clip`, five synthetic acceptance cases and the
  `web-clipper` required capability; all five cases passed in the required
  acceptance run.
- [x] 3.2 Formatting, Clippy, Rust tests, the Octet strict profile, strict
  OpenSpec validation and the synthetic X display check passed. `npm run check`
  was run; its documentation step is blocked by integrator-owned plan
  and docs reconciliation (including other active changes).
