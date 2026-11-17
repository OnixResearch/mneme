# Design: add-media-exchange

## Context

Two devices exchange records through a shared folder: each writes signed,
immutable bundle files under its own directory, and each imports its
trusted peers' files, applying their forget barriers first. A bundle holds
at most 2 MiB and each source in it at most 1 MiB, so a recording of more
than about half a minute could not travel, and nor could its transcript or
the records that pin it.

mneme-core `ee92849` adds a version 2 bundle. An export whose sources do not
all fit leaves every source over 64 KiB out of the bundle, as an asset of
at most 256 MiB, and signs each asset's source revision, scope, digest,
length, media type, the digest of each 1 MiB chunk, and the bundle records
that depend on it. A receiver keeps each chunk that hashes to the digest
signed for its place under its own `transfers/` directory, outside the
canonical store; `import_records` defers a source whose chunks are not all
here, with everything that needs it, and publishes them on a later import
once the whole asset hashes to its digest.

## Goals and non-goals

Goals: carry such originals over the existing folder transport; resume
after loss, damage and restarts; show what is arriving; keep forgotten
media out; keep small exchanges unchanged.

Non-goals: a network transport, requests for one original, and the Android
companion, which neither exports nor imports.

## Decisions

### Chunks are files beside the bundle

An export writes each asset's chunks to `<device>/assets/<digest>/<index>.chunk`
before the bundle that names them, so a peer that sees the bundle finds
every chunk that was ready. A chunk file already there at its length is
kept; any other file there is replaced, since the workspace holds the
asset's bytes. Chunk files are plain bytes: what makes them trustworthy is
the digest the signed bundle gives each place, checked on arrival.

### An import offers everything that arrived, then imports

For each authenticated bundle, after every bundle's barriers are applied,
the import offers each chunk file present for the bundle's assets to the
workspace and then imports the bundle. Offering first means a transfer that
completes in this run is published in the same run. A chunk that does not
match its manifest is reported and left for the peer to replace; a chunk not
yet synchronized is waited for. Nothing about an incomplete transfer fails
the import: its records wait and are reported. A transfer starts only when
its whole original fits beside the room every started transfer holds within
the workspace's pending bound, so no started transfer waits for room another
holds; an original that cannot start waits, the import goes on, and it
reports the bound reached.

### Arriving is a state of the original

The Media tab reads an original's state from the snapshot first. An original
missing from it whose bytes the workspace is receiving for the vault's own
scope is shown as arriving, with the chunks held of its total; it has no
playback and no text, because its transcript and recognition records wait
with it. Pending transfers of other scopes are never named. A forgotten or
unknown original stays unavailable, as before.

### Forgetting wins over late chunks

Barriers are applied before any chunk is offered. A chunk of a forgotten
original is refused, the transfer's held chunks are removed, and the import
reports the asset refused; later imports, including of older bundles, keep
refusing it. Every import applies every bundle's barriers again, so applying
a barrier already applied changes nothing: before mneme-core `ee92849` a
barrier whose target never arrived failed the next import with an
idempotency conflict.

## Risks and trade-offs

- A chunk file damaged in the folder with its length intact is not rewritten
  by the next export; the receiver reports it, and deleting it lets the next
  export write it again.
- The receiver holds a whole asset in memory while publishing it, up to
  256 MiB, and publishes at most 512 MiB of assets per import.
- Every import offers every chunk present again, rereading and rehashing
  chunks already held, until their asset is published.

## Verification

- The engine's tests cover the manifest, chunk checks, deferral, restart,
  forgetting and cleanup.
- The `ui/media-exchange` suite runs the real `mneme exchange` commands of
  two devices between two vaults: an arriving recording shown as arriving
  and then played with the first device's passages; a damaged and a missing
  chunk reported, then resumed without duplicates; a recording forgotten in
  transfer refused and its text unsearchable; a small recording carried
  inside a version 1 bundle.
