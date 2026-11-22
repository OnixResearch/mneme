# Mobile assessment

Assessed 2026-11-14, before Mneme had a phone build. This document records what
a phone version would reuse, what it needs, and the order to build it in.

## Status (2026-11-15)

The Android companion (`add-android-companion`, #37) did the order of work
below. The desktop shell's state, update and view now live in the
`mneme-desktop` library (`shell::desktop`), and `shell::mobile` is the one-pane
phone presentation; `crates/mneme-android` runs it from a NativeActivity built
by `tools/build-mneme-android.sh`. On a Pixel 9 Pro Fold with Syncthing-Fork
sharing `/sdcard/Sync/Mneme` with a desktop, the phone listed, opened and
searched the desktop's notes and opened the Inbox, and a note captured on the
phone appeared on the desktop.

One finding changed the design: Android's shared storage refuses file locks
(`ENOSYS`), so a workspace cannot live in the folder there. The phone keeps
each folder's workspace in its own storage through the engine's external
working tree, and the sync tool sees only note files. Since `add-phone-reading`
a note opens rendered, links open notes and dragging scrolls. Still open:
formulas and diagrams do not draw at the phone's scale factor, notes are
read-only apart from capture, there are no touch selection handles, only
arm64 is built, and
iOS is untouched.

## Conclusion

Android is reachable with the toolkit Mneme already uses; iOS is not proven.
The first useful phone version is a companion for reading, quick capture,
search and the Inbox over a folder shared by a sync tool, not the full desktop.

## What carries over

- **The toolkit.** Mneme pins the iced fork `ibaryshnikov/iced` at `1296490`
  (0.15.0-dev), patched with the upstream canvas-transform fix described in
  [the Rats integration](rats-integration.md). The Rats project runs the same fork on an Android phone in
  `mobile/iced-showcase-mobile`: a `NativeActivity` library without Java or
  Kotlin, a winit event loop with the `android-native-activity` backend, the
  tiny-skia renderer drawing into a texture that wgpu presents, and touch
  events turned into pointer events. Plain iced 0.14 cannot do this; the fork
  can.
- **Sharing.** A phone opens a folder vault like any other device: Syncthing on
  Android carries the files, the phone keeps its own workspace, and conflicts
  come to the Inbox (see [sync](sync.md)).
- **The cores.** The note index, views, graph, link rewriting and conflict rules
  in `mneme-notes` are pure Rust with no platform code.

## What a phone version needs

1. **A library shell.** The shell's state, update and view functions live in
   the `mneme-desktop` binary. An Android entry point is a `cdylib`, so they
   must move into a library both can call.
2. **A phone layout.** The narrowest layout the shell supports is 676 logical
   pixels wide: a 220-pixel notes list beside a 420-pixel main pane. Phones
   are 360 to 430 logical pixels wide, so a phone needs one pane at a time —
   list, note, details — with a way back.
3. **Touch.** The Rats runner maps taps to clicks. Dragging to scroll was not
   verified there, and the editor has no touch selection handles or long-press
   menu.
4. **Engine portability.** `mneme-core` stores its workspace in SQLite and the
   file system; it has not been compiled for `aarch64-linux-android`. Prolog
   reasoning is optional and can stay off on a phone.
5. **Packaging.** An APK signed for installation, built the way the Rats shell
   builds one: the NDK linker, `aapt2`, `zipalign` and `apksigner`, without
   Gradle.

## iOS

winit supports iOS, but the iced fork has not been run there, no runner like
the Android one exists, and building needs Xcode on a Mac. iOS follows Android
once the library shell and the phone layout exist.

## Order of work

1. Move the shell into a library and add the one-pane phone layout, checked on
   the desktop in a narrow window.
2. Compile `mneme-core` and the shell for `aarch64-linux-android` and run the
   Rats-style runner on a phone with a read-only vault.
3. Capture and the Inbox on the phone, over a Syncthing folder.
