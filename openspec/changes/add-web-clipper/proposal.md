# Add web clipping

## Why

Notes apps can save a readable web page as a local note. Mneme currently has no
way to bring a page into a vault
([#45](https://github.com/OnixResearch/mneme/issues/45)).

## What Changes

- Add an explicit palette command that asks an operator-configured fetcher for
  one page with fixed URL, body-size and wall-time bounds.
- Parse the returned HTML in pure Rust, keep readable article content as
  Markdown, resolve links and image links against the final URL, and discard
  page chrome and executable content.
- Commit each capture as a new Markdown note titled from the page, with `source`
  and `captured` front matter properties.
- Keep HTML import independent of fetching so other producers can reuse it.

## Capabilities

### New Capabilities

- `web-clipper`: explicit bounded fetching and web-page-to-note import.

### Modified Capabilities

None.

## Impact

App only: the pure `mneme-notes::linking::web` parser, the desktop's bounded
`mneme_recall::inference` worker seam and note-creation command, palette/form
UI, and the `ui/clip` synthetic acceptance suite. No HTTP client or engine
change is added.

## Dependencies

None.
