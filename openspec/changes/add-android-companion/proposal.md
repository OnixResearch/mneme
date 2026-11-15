# Android companion app

## Why

Issue [#37](https://github.com/OnixResearch/mneme/issues/37) asks for a phone companion that reads and searches a Mneme folder vault, captures notes, and reviews the Inbox. A separate Android implementation of the shell would drift from desktop behavior, while broad shared-storage permission would expose unrelated user files. Android therefore needs to reuse the desktop shell and receive access only to a folder the user explicitly selects.

## What Changes

- Put the shell's state, message/update handling and view behind the `mneme-desktop` library so the desktop binary and Android NativeActivity use the same application behavior.
- Add a Gradle-free Android APK using the repository's pinned Iced/Rats stack.
- Provide a phone-sized, one-pane path through the note list, open note and details, with a visible back action and Android Back handling.
- Support reading and searching a folder vault, capturing a new note into that vault, and reviewing its Inbox.
- Grant folder access through Android's Storage Access Framework (SAF), persist only the user-selected tree grant, and keep the existing folder-vault in-place storage contract. Syncthing remains separately configured and controlled by the owner.

## Capabilities

- `android-companion`: shared-shell Android access to a user-granted folder vault.

## Impact

The desktop shell becomes a public library entry point and keeps its existing desktop binary as a launcher. The Android platform shell is a NativeActivity APK, not a WebView or Gradle application. Folder access is limited to the persisted SAF tree grant; the app does not acquire general device-storage access or configure Syncthing. Existing `folder-vaults`, `vault-sync`, `note-navigation` and Inbox behavior remain authoritative for data and review semantics.

## Dependencies

- Issue [#37](https://github.com/OnixResearch/mneme/issues/37).
- [Folder vaults](../../specs/folder-vaults/spec.md) supplies in-place folder storage and note-file rules.
- [Vault sync](../../specs/vault-sync/spec.md) supplies external-edit, conflict-copy and Inbox semantics.
- [Note navigation](../../specs/note-navigation/spec.md) supplies note-list and note-opening behavior.
