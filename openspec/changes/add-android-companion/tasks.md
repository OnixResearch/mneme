## Tasks

- [ ] 1.1 Move the desktop shell's state, messages, initialization, update and view into the `mneme-desktop` library; keep the desktop executable as a thin launcher and preserve one implementation of application behavior.
- [ ] 1.2 Gate host-only integrations by platform and cross-compile the shared shell and its reachable dependency graph for `aarch64-linux-android` using the pinned Iced/Rats stack.
- [ ] 1.3 Add the native Android activity entry point and Gradle-free APK packaging path; install and launch the APK on a physical Android device.
- [ ] 1.4 Add SAF tree selection, persisted read/write grant handling and an in-place Android folder-vault adapter. Preserve `.mneme` workspace, note-file, publication and refusal semantics; test missing and revoked grants and unsupported provider operations without widening access.
- [ ] 1.5 Add the one-pane list, note and details routes with visible/system Back navigation; wire existing vault listing, search, note capture and Inbox review through shared application state and commands.
- [ ] 1.6 Add focused acceptance coverage for shared-shell behavior, phone navigation, scoped folder access, search, capture, Inbox actions and failure/refusal states; run the repository's required Rust and OpenSpec gates in the integration branch.
- [ ] 1.7 Verify on a physical device that the APK opens a granted folder vault and lists its notes. For the Syncthing end-to-end acceptance, obtain owner confirmation that the selected folder is shared with desktop, capture a note, and observe that exact committed file on desktop after synchronization; otherwise report that external prerequisite as unverified without changing Syncthing settings.
