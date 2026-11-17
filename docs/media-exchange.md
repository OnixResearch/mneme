# Media exchange

`mneme exchange` carries recordings and other originals too large for a
signed bundle beside it, as chunks in the shared folder. The receiving vault
checks each chunk against the digest the bundle signed for it, keeps the
chunks outside the vault, and brings in the original, the text recognized
from it and every record that needs it only once the whole original checks
out. Until then the Media tab shows the original as arriving.

The commands are the record exchange's:

```bash
mneme exchange trust --issuer laptop --public-key <hex> --scope user:default
mneme exchange export <workspace> <shared-folder> --device phone --scope user:default
mneme exchange import <workspace> <shared-folder> --device laptop
```

## The shared folder

```text
<shared-folder>/
  <device>/
    <bundle digest>.json            a signed bundle, version 1 or 2
    assets/
      <original's digest>/
        0.chunk  1.chunk  …         1 MiB each, the last shorter
```

An export writes the chunks before the bundle, so a peer that sees a bundle
finds every chunk that was ready. A chunk file already there at its length is
kept; anything else there is replaced from the vault's bytes. Synchronize the
folder with any file-copying tool: chunks may arrive in any order, and an
import takes whatever has arrived.

The export reports each original that travels beside its bundle:

```json
"assets": [{"source": "…", "digest": "…", "bytes": 1280044, "chunks": 2, "writtenChunks": 2}]
```

The receiving vault keeps the chunks it accepted under its workspace's
`transfers/<signer key id>/<original's digest>/`, never in the blob store,
until the original is published or refused. Each import reports, per bundle,
the chunks it received or rejected, the records waiting for an original and
the originals refused, and, for the vault, every original still arriving:

```json
"chunks": {"received": 1, "rejected": [{"asset": "…", "chunk": 0, "reason": "does not match its signed manifest"}]},
"waitingForAssets": 4,
"refusedAssets": [],
"pendingAssets": [{"issuer": "laptop", "source": "…", "digest": "…", "bytes": 2240044, "receivedChunks": 1, "chunks": 3}]
```

## Limits

| Bound | Value |
| --- | --- |
| Bundle | 2 MiB of signed JSON |
| Source inside a version 1 bundle | 1 MiB |
| Source inside a version 2 bundle | 64 KiB; larger sources travel as originals beside it |
| Original | 256 MiB, in 1 MiB chunks |
| Arriving chunks per vault | 1 GiB; a chunk beyond it fails the import |
| Published per import | 512 MiB of originals; the rest are published by the next import |
| Originals per bundle | 2,048 |

## What an original shows

| State | Media tab |
| --- | --- |
| Retained | Its line reads "original retained"; it plays, with its passages |
| Arriving | "arriving from another device: 1 of 3 parts"; no playback, no text |
| Unavailable | Not in this vault's scope, forgotten, or not arriving |

A recording's transcript and recognition records wait with it: text never
shows without the original it was recognized from. Only originals of the
vault's own scope are ever named as arriving.

## Trust and forgetting

- Chunks are kept only for bundles a trusted device signed for scopes this
  device accepts from it. Each chunk must hash to the digest the bundle signed
  for its place, and the whole original to its own digest.
- A bundle's barriers are applied before any chunk is offered. A chunk of an
  original forgotten on its device is refused, what was received of it is
  removed, and no later import, including of an older bundle, brings the
  original or its text back. Forgetting an original on this device also
  removes any transfer of the same bytes.
- A digest names bytes; it never grants them. The folder transport sends
  every original of the scopes a device shares.

## Compatibility

An export whose sources all fit its bundle is a version 1 bundle, as before.
A version 2 bundle is refused as an unsupported profile by an importer that
reads only version 1; upgrade both devices to exchange originals beyond
1 MiB. Importing a bundle imported before upgrading finds its records
already present.

## Limitations

- A chunk file damaged in the shared folder with its length intact is not
  rewritten by the next export; the import reports it, and deleting it lets
  the next export write it again.
- Each import reads and checks again the chunks of every original not yet
  published.
- Publishing an original holds it in memory.
- The Android companion neither exports nor imports.
- There is no network transport and no request for a single original.
