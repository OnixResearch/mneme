## 1. Shared library shell

- [x] 1.1 Move the desktop shell's state, update and view with its modules into `mneme_desktop::shell::desktop`, leave `main.rs` as a runner, and move `typeface` under `design`; verified by the desktop tests, clippy and the Octet gates.
- [x] 1.2 Add `shell::mobile`, the one-pane phone presentation over the library's vault, search, capture and review code; verified by its unit tests and `ui/companion`.

## 2. Storage

- [x] 2.1 Add the engine's external working tree and `Workspace::create_for_external_folder` (mneme-core `b6d5cc4`), with tests that the ledger and lock stay out of the folder and hidden paths stay out of the working tree.
- [x] 2.2 Add `notes::Vault::ensure_external_folder` and open each phone folder with a workspace under app storage keyed by the folder path; verified by `workspace-stays-outside-the-synced-folder`.
- [x] 2.3 Explain and request all-files access from the Access route, opening the system grant page for this app only.

## 3. Android app

- [x] 3.1 Add `crates/mneme-android` (NativeActivity on the pinned Iced fork) and `tools/build-mneme-android.sh`, which builds, signs, installs and starts the APK without Gradle; gate `arboard` to non-Android targets.
- [x] 3.2 Verify on a Pixel 9 Pro Fold with Syncthing-Fork sharing `/sdcard/Sync/Mneme` with the desktop's `~/Sync/Mneme`: the phone listed the two desktop notes, opened a note and its details, returned with Back, searched, opened the Inbox, and a capture saved on the phone appeared on the desktop and in the desktop app's note list.

## 4. Acceptance and records

- [x] 4.1 Register `ui/companion` with cases for Back through the phone routes, capture into the folder, the workspace outside the folder, and search with the Inbox; verified by the strict acceptance run.
- [x] 4.2 Validate this change with strict OpenSpec and pass the format, clippy, Rust test and Octet gates.
