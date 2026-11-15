# Design: add-android-companion

## Context

Mneme's desktop application already has the note-list, editor/reader, search, capture, workspace and Inbox behavior. The Android app must share that application state machine and rendering code rather than implement a second notes engine. Folder vaults keep Markdown and AsciiDoc files in place and keep the workspace under the vault's hidden `.mneme` directory. On Android, a SAF tree URI is a capability, not a POSIX path; it cannot safely be converted to an arbitrary filesystem path.

## Goals

- Have the desktop binary and Android activity use one library-owned application state, update path and view.
- Make the existing folder-vault operations reachable only through a folder the user selects and grants.
- Fit the list, note and details routes on a phone, with predictable in-app and system back behavior.
- Reuse existing search, note creation and Inbox decisions rather than creating mobile-only data semantics.
- Keep Syncthing setup and synchronization outside Mneme's authority.

## Non-goals

- A second mobile-only model, parser, index, search implementation or Inbox policy.
- General device file browsing, `MANAGE_EXTERNAL_STORAGE`, or access to folders other than the selected SAF tree.
- Configuring Syncthing, accounts, peers, folder sharing, or background synchronization.
- Full desktop layout or feature parity for every advanced editor, graph, canvas, assistant or administration panel.
- Replacing the folder-vault format or copying the vault into an app-private mirror.

## Decisions

### 1. The shared library owns the shell

Move the desktop shell's state, messages, update handling and view construction into a library module in `mneme-desktop`. The existing desktop executable becomes a thin launcher of that library entry point. The Android crate calls the same state/update/view implementation with a phone layout mode; it does not maintain a second state machine or reimplement note commands. Host-only integrations that Android cannot provide (such as desktop file dialogs or clipboard bindings) stay behind target-specific boundaries, while shared note behavior remains in the library.

The Android entry point remains native Iced/NativeActivity on the repository's pinned Iced/Rats fork. Packaging uses the documented Gradle-free NDK/Rust path.

### 2. SAF is the Android storage boundary

Android asks the user to select a folder with the Storage Access Framework and persists only the read/write permission returned for that tree. The selected URI stays opaque: the implementation must not infer or fabricate a filesystem path from it. The Android storage adapter must provide the folder-vault operations against that selected tree, including note enumeration, bounded reads, `.mneme` workspace access and safe publication of writes. Desktop keeps its native filesystem backend.

The adapter must preserve the existing folder-vault guarantees: notes remain in the selected folder, the workspace remains in `.mneme`, hidden files are not notes, writes and recovery follow the current publication rules, and external edits are observed by the existing sync path. It must not mirror the whole tree into app-private storage. If the selected document provider cannot supply a required operation or the grant is revoked, the app fails closed with a useful message before an unsafe or out-of-scope write; it does not silently switch to another vault or request broader access.

### 3. Phone navigation is one pane

A phone layout presents one primary route at a time: note list, open note, or details. The list owns search, capture and Inbox entry points. Opening a note replaces the list route; opening details replaces the note route. A visible in-app Back action and Android system Back return through the route history, and the list is the root route. The phone layout uses the same application data and messages as desktop, not simultaneous desktop sidebars or panes.

### 4. Existing behaviors define read, search, capture and review

The list uses the current folder-vault index and search implementation. Capture creates and commits a note through the current vault command path, so it is a normal note file governed by existing path, size and publication rules. Inbox review uses the existing proposal/activity and folder-sync conflict/merge representations and decisions. Mobile-specific presentation may be narrower, but it must not discard, auto-accept or reinterpret an item.

### 5. Syncthing remains owner-controlled

Mneme does not infer that an arbitrary selected folder is synced. The owner chooses a folder already available to the Android document provider and, separately, confirms whether it is configured in Syncthing with the desktop. Mneme writes only to the chosen vault; Syncthing performs any propagation according to its own configuration. The app does not alter Syncthing settings or claim a remote save succeeded merely because a local write succeeded. A cross-device acceptance run is valid only after the owner confirms the selected tree is the shared folder and the saved capture is observed on desktop after synchronization.

## Acceptance boundary

The implementation is complete when a Gradle-free APK installs and starts on a physical Android device, the user can grant and reopen a folder vault, and the one-pane UI can list/search notes, capture a note, open details and review Inbox items. The storage grant is limited to the selected tree. To claim the Syncthing acceptance path, the owner must confirm the folder-sharing precondition and the same committed capture must be observed in the desktop folder; absent that confirmation or observation, report the sync portion as unverified rather than successful.
