# Android companion app

## Why

Obsidian, Logseq and Notion have phone apps; Mneme has none
([#37](https://github.com/OnixResearch/mneme/issues/37)). The
[mobile assessment](../../../../docs/mobile.md) records what a phone build reuses.
A phone app with its own note engine would drift from the desktop, so the phone
must run on the same library code and read the same folder vaults a sync tool
shares.

## What Changes

- Move the desktop shell's state, update and view from the binary into the
  `mneme-desktop` library (`shell::desktop`); the desktop binary becomes a thin
  runner.
- Add `shell::mobile`, a one-pane phone presentation in the same library: note
  list, note, details, search, quick capture and the Inbox, with an in-app Back
  action and Android system Back.
- Add `crates/mneme-android`, a NativeActivity entry point on the pinned Iced
  fork, and `tools/build-mneme-android.sh`, which builds and signs the APK
  without Gradle.
- Open a folder vault at a path on shared storage (by default
  `/sdcard/Sync/Mneme`) through Android's all-files access, explained on an
  access screen with a button to the system grant page.
- Keep each folder's workspace in the app's private storage, using the engine's
  external working tree, because shared storage has no advisory locks and a
  sync tool must never copy a workspace between devices.

## Capabilities

### New Capabilities

- `android-companion`: a Gradle-free Android app that reads, searches,
  captures into and reviews a synced folder vault with the desktop's library.

### Modified Capabilities

None.

## Impact

App: the shell move, `shell::mobile`, `notes::Vault::ensure_external_folder`,
the Android crate and build script, and the `ui/companion` acceptance suite.
Engine `b6d5cc4` adds `WorkingTree::External` and
`Workspace::create_for_external_folder`. The app never configures the sync
tool; [vault sync](../../../specs/vault-sync/spec.md) still decides how copies and
conflicts are reported.

## Dependencies

- `add-folder-vaults` supplies in-place folder notes.
- `add-vault-sync` supplies conflict copies and per-device workspaces.
- `add-notes-first-surface` supplies the Inbox.
