# Add phone reading

## Why

The Android companion ([#37](https://github.com/OnixResearch/mneme/issues/37))
opened a note as its source text: Markdown syntax, tables as pipes, formulas
and diagrams as code. Reading is what the companion is used for most, and the
desktop already parses and renders every block. On the phone, dragging did
not scroll either, so a long note or list could not be read past the screen.

## What Changes

- The phone's note page renders the note with the desktop's block renderer,
  now in the library (`preview::view`), with a Source toggle.
- Tapping a wiki link, block link or `((uuid))` opens that note on the phone,
  and Back returns through the notes the links left.
- On Android a drag scrolls what is under the finger, and a tap still clicks.

## Capabilities

### New Capabilities

- `phone-reading`: rendered notes, link navigation and drag scrolling on the
  phone.

### Modified Capabilities

None.

## Impact

The desktop's rich renderer moves from `shell/desktop/views/rich.rs` into
`mneme_desktop::preview::view`, generic over a `Messages` trait that both
shells implement; the Android runner turns touch drags into scrolling. The
change builds on `add-android-companion`, `add-rendered-editing` and
`add-rich-rendering`, is app-only and adds no crates.
