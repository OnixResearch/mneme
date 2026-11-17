# Tasks: add-media-exchange

## 1. Engine

- [x] 1.1 Pin mneme-core `9f17d7e`, which signs asset manifests in version 2 bundles, receives verified chunks outside the store, defers and publishes originals with their dependents, and removes transfers on forgetting. Verify with the engine's tests and flake checks at that revision.
- [x] 1.2 Read the bundle from `export_workspace`'s export in the exchange and comment suites. Verify that both suites pass.

## 2. Transport

- [x] 2.1 Write each exported asset's chunks under the device's directory before the bundle, keeping a chunk file with the same bytes and replacing any other, removing the chunks of forgotten originals, and report them. Verify with the suite's arrival case.
- [x] 2.2 Offer each present chunk the workspace still wants before importing each bundle, report damaged or unusable chunk files, waiting records, refused originals and pending progress, and let an original that cannot start within the pending bound wait while every other original is received. Verify with the resumption and forgetting cases.

## 3. Desktop

- [x] 3.1 Show an original arriving for the vault's own scope as arriving, with parts held of its total, without playback or text; report it in `mneme audio transcript`. Verify with the arrival case.

## 4. Acceptance and records

- [x] 4.1 Register the `ui/media-exchange` suite (four cases) for `media-exchange`, driving the real `mneme exchange` commands of two devices, and move the recorded evaluation baselines to the new fixture manifest. Verify that strict acceptance passes.
- [x] 4.2 Document the layout, limits and states in `docs/media-exchange.md`, and record the change in the plan, roadmap, coverage and README.
