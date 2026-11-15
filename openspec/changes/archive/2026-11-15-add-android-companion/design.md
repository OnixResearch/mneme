# Design: Android companion

## Context

The desktop shell lived in the `mneme-desktop` binary. Folder vaults keep their
workspace in the folder's hidden `.mneme` directory, and the workspace takes an
advisory file lock for every commit. Android's shared storage is a FUSE file
system: it lists and reads files for an app with all-files access, but a lock
request fails with `ENOSYS`, so a workspace there could never commit. Document
providers behind the Storage Access Framework hand out content URIs, which
SQLite cannot open as a database file.

## Decisions

### 1. One library, two presentations

The desktop shell's state, update and view move to `mneme_desktop::shell::desktop`
with their modules (`commands`, `editing`, `navigation`, `reads`, `views`,
`tests`); `main.rs` only calls `shell::run_desktop`. The phone uses
`shell::mobile`, a one-pane presentation in the same library. It owns routes
and form state only; listing, search, capture, the Inbox, proposal decisions and
conflict settlement call the same `notes::Vault`, `model::WorkspaceController`
and review code as the desktop. `typeface` moves under `design` so the library
root keeps six modules.

### 2. Routes and Back

The phone shows one route at a time: Access, List, Note, Details, Search,
Capture, Inbox and Proposal. Opening a route pushes the current one; the in-app
Back button and Android's system Back pop it. List is the root.

### 3. Storage: all-files access and a private workspace

The app opens a folder by path, `/sdcard/Sync/Mneme` unless the user enters
another, with Android's all-files access (`MANAGE_EXTERNAL_STORAGE`). Without
it, the Access route explains why it is needed and opens the system grant page
for this app only. Obsidian's Android app uses the same permission for vaults it
edits in place.

The workspace does not live in the folder. The engine's
`WorkingTree::External` records the folder's absolute path in the workspace's
`working-tree` marker, and `Workspace::create_for_external_folder` creates the
ledger, blobs and lock under the app's private storage
(`files/workspaces/<digest of the folder path>`), where locks work. Notes are
read and published in the folder as with an in-folder vault, and hidden paths
there, including `.stfolder` and `.stversions`, stay out of the working tree.
The sync tool sees only note files, so no ignore pattern is needed on the phone.

The Storage Access Framework was rejected for now: SQLite needs a real path,
and a private mirror that copies notes between a document tree and app storage
would be a second synchronization layer with its own conflicts.

### 4. Packaging

`tools/build-mneme-android.sh` builds `crates/mneme-android` (its own Cargo
workspace) for `aarch64-linux-android` with the NDK's API 24 linker, then runs
`aapt2`, `jar`, `zipalign` and `apksigner` from build-tools 35; `--install` and
`--verify` install it with `adb` and check the activity starts. `arboard` is
desktop-only; on Android the clipboard file reader reports nothing.

## Risks and limits

- All-files access is broad; the app opens only the configured folder and its
  own storage.
- A note opens as its source text; the phone does not render Markdown or
  AsciiDoc yet.
- Only arm64 is built, the APK is debug-signed, and sync is whatever tool the
  owner runs; the app never configures it.
