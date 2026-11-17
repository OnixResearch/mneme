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
finds every chunk that was ready. A chunk file already holding the same bytes
is kept; anything else there, a damaged chunk of the right length included,
is replaced from the vault's bytes through a temporary file of its own. Chunk
files keep the default permissions so the peers that synchronize the folder
can read them, and an export refuses a link in place of `assets/` or of an
original's directory. Synchronize the folder with any file-copying tool:
chunks may arrive in any order, and an import takes whatever has arrived.

The export reports each original that travels beside its bundle:

```json
"assets": [{"source": "…", "digest": "…", "bytes": 1280044, "chunks": 2, "writtenChunks": 2}],
"removedAssets": ["…"]
```

`removedAssets` names the originals whose chunks the export removed because
the bundle's barriers forget them.

The receiving vault keeps the chunks it accepted under its workspace's
`transfers/<signer key id>/<original's digest>/`, never in the blob store,
until the original is published or refused. An import reads only the chunk
files the vault still needs: none of an original it holds, has forgotten or
has every chunk of. It reports, per bundle, the chunks it received or
rejected, the records waiting for an original and the originals refused, and,
for the vault, every original still arriving:

```json
"chunks": {"received": 1, "rejected": [{"asset": "…", "chunk": 0, "reason": "does not match its signed manifest"}]},
"waitingForAssets": 4,
"refusedAssets": [],
"pendingAssets": [{"issuer": "laptop", "source": "…", "digest": "…", "bytes": 2240044, "receivedChunks": 1, "chunks": 3}],
"transferBoundReached": false,
"releasedTransfers": 0,
"unsupportedBundles": [],
"skippedDevices": []
```

A chunk file is rejected, and left for its device to replace, when it does
not match its signed manifest, is not a regular file, is longer than its
chunk or cannot be read; the rest of the import goes on.

## Limits

| Bound | Value |
| --- | --- |
| Bundle | 2 MiB of signed JSON |
| Source inside a version 1 bundle | 1 MiB |
| Source inside a version 2 bundle | 64 KiB; larger sources travel as originals beside it |
| Original | 256 MiB, in 1 MiB chunks |
| Arriving chunks per vault | 1 GiB. A transfer starts only when its whole original fits beside the room every started transfer holds, so a started transfer always finishes; an original that does not fit waits, the import goes on and reports `transferBoundReached` |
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
vault's own scope are ever named as arriving. A record that needs an original
still arriving waits with it. An original derived from another, such as a
crop of a scan, is not received before the one it needs is here whole, so it
never takes room that one needs; an import offers originals in that order. An original whose bytes the vault already
holds for another source arrives without any chunks.

## Trust and forgetting

- Chunks are kept only for bundles a trusted device signed for scopes this
  device accepts from it. Each chunk must hash to the digest the bundle signed
  for its place, and the whole original to its own digest. An import removes
  the transfers of devices no longer trusted, and those none of a device's
  current bundles names, as when a bundle left the folder before its original
  arrived, and reports how many as `releasedTransfers`.
- A bundle's barriers are applied before any chunk is offered. A chunk of an
  original forgotten on its device is refused, what was received of it is
  removed, even when the bundle that named it is gone, and no later import,
  including of an older bundle, brings the original or its text back.
  Forgetting an original on this device also removes any transfer of the same
  bytes.
- A digest names bytes; it never grants them. The folder transport sends
  every original of the scopes a device shares.

## Compatibility

An export whose sources all fit its bundle is a version 1 bundle, as before.
An importer that reads only version 1 refuses a version 2 bundle as malformed
and stops its whole import, so upgrade every device that shares a folder
before exchanging originals beyond 1 MiB. This version names a bundle of a
later version under `unsupportedBundles` and skips every bundle of its
device, named under `skippedDevices`, until it is upgraded: the bundle it
cannot read may forget what the device's older bundles carry. Other devices'
bundles still import. Importing a bundle imported before
upgrading finds its records already present.

## Limitations

- Each export reads every chunk file it offers, to compare it with the
  vault's bytes.
- An import reads again the held chunks of an original whose chunks have all
  arrived, to check it whole before publishing it.
- Publishing an original holds it in memory.
- The Android companion neither exports nor imports.
- There is no network transport and no request for a single original.
