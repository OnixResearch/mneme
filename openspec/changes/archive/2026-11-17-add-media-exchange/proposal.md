# Exchange recordings and other large originals between devices

## Why

Record exchange carries a source only inside its signed bundle, at most
1 MiB each within 2 MiB, so a voice note of more than about half a minute,
or a scanned page, cannot reach another device, and neither can the text
recognized from it ([#50](https://github.com/OnixResearch/mneme/issues/50),
[mneme-core#5](https://github.com/OnixResearch/mneme-core/issues/5)). The
engine at mneme-core `ee92849` signs a manifest of such originals in a
version 2 bundle and receives their chunks one at a time, verified, outside
the canonical store; the application has to carry the chunks and show what
is still arriving.

## What Changes

- **Export.** `mneme exchange export` writes each original the bundle names
  but does not carry beside it, as chunks under the device's directory:
  `assets/<digest>/<index>.chunk`, before the bundle, and reports them.
- **Import.** `mneme exchange import` offers every chunk the peer's
  directory holds to the workspace, which keeps those that match the signed
  manifest, then imports the bundle: an original whose chunks are all here
  arrives with its recognized text and every record that needs it. A chunk
  that does not match is reported; the import reports what waits, what was
  refused and every pending original's progress.
- **Arriving originals.** The desktop shows an original still arriving as
  arriving, with the parts held of its total, and never plays it or offers
  its text until it is whole.
- **Forgetting.** A recording forgotten on its device is refused on arrival
  and its parts removed, also when an older bundle is delivered late.
- **Compatibility.** An export whose sources all fit stays a version 1
  bundle.

## Capabilities

### New Capabilities

- `media-exchange`: carry originals too large for a signed bundle beside it,
  verified chunk by chunk, and show them arriving until whole.

### Modified Capabilities

None. Record exchange keeps its behavior for bundles that carry everything.

## Impact

- **CLI:** `mneme exchange export` writes asset chunks; `mneme exchange
  import` receives them and reports chunks, waiting records, refused
  assets and pending originals.
- **Desktop:** `model::media::Original::Arriving`, read from the engine's
  pending transfers for the vault's own scope; the Media tab's original
  line; `mneme audio transcript` reports an arriving original.
- **Evaluation:** the `ui/media-exchange` suite with five cases, run through
  the real `mneme exchange` commands between two vaults.
- **Engine pin:** mneme-core `9f17d7e` (asset manifests, chunk transfer,
  deferred import, transfer cleanup). `export_workspace` now returns the
  bundle with its assets; the exchange and comment suites read the bundle.
- **Not in this change:** a network transport, peer requests for one
  original (the engine's `grant_asset` is not yet used), progress beyond
  chunk counts, and the Android companion.

## Dependencies

- [add-record-exchange](../2026-11-15-add-record-exchange/proposal.md)
  supplies trust, scopes, barriers and the folder transport.
- [add-voice-notes](../2026-11-17-add-voice-notes/proposal.md)
  supplies the recordings and transcripts that travel.
- [add-recognized-text-review](../2026-11-17-add-recognized-text-review/proposal.md)
  supplies the Media tab's originals.
- [add-retention-and-retraction](../2026-11-10-add-retention-and-retraction/proposal.md)
  supplies the forgetting that a transfer must respect.
