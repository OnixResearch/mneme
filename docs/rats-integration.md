# Rats UI integration

The user selected **[brittonr/rats](https://github.com/brittonr/rats)** as Mneme's
UI foundation. This replaces the earlier open toolkit selection. Use its
**Ratcore plus native Iced widgets** path for the Rust desktop application.

## Inspected source and dependency contract

Reviewed source revision:
[`6be26efd727611b10232fb6657653ea2b15ff651`](https://github.com/brittonr/rats/tree/6be26efd727611b10232fb6657653ea2b15ff651),
2026-11-10. The repository is private. Its workspace is Rust edition 2024 with an
MIT root license; review the actual selected dependency licenses as part of the
consumer build. The relevant library is a preview and is not published to
crates.io. Mneme consumes it as a pinned source rather than inventing a
published package: `flake.nix` fetches `ssh://git@github.com/brittonr/rats.git`
at that revision with `builtins.fetchTree` and a NAR hash, copies it to
`vendor/rats` inside each build tree, and `Cargo.toml` excludes `vendor` from
the workspace. Local Cargo work needs a checkout at the same revision there; see
[development.md](../development.md#the-pinned-rats-source).

| Source | Role in Mneme |
| --- | --- |
| `ratcore/` | Renderer-neutral deterministic interaction state and projections |
| `iced/crates/iced-widgets` | Reusable native components and adapters |
| `iced/crates/iced-showcase` | Reference shell and evidence harness; not Mneme's application |
| `subwayrat/` | Optional terminal component reference; a TUI does not fulfill the desktop requirement |
| `meteorite/` | Dioxus reference; not the selected native desktop path |

The inspected workspace uses an Iced 0.15-dev fork, with the lockfile resolving
`1296490` to **`12964902550c35bd984d7628d646cd8190a92af6`**. The application
keeps Rats' exact Iced source URL, revision selector, and compatible feature
choices, so the application and `iced-widgets` share one Iced type family;
`Cargo.lock` pins the full commit and `crates/mneme-desktop` is the real consumer.
It builds with the pinned Rust 1.99.1 toolchain in Nix and the local shell.

The inspected Iced dependency uses `https://github.com/ibaryshnikov/iced`,
`rev = "1296490"`, `default-features = false`, and the `advanced`, `fira-sans`,
`tiny-skia`, `thread-pool`, `wayland`, and `x11` features. Its `iced_runtime`
dependency uses the same source and revision. Preserve this family when adding
direct application dependencies; the committed Cargo lock pins the full commit.

Both Mneme workspaces patch that source to
[`brittonr/iced@92cf9ec`](https://github.com/brittonr/iced/commit/92cf9ec9f01d1e8db51757d2fc508c2277be8641)
(branch `mneme/canvas-transform`): `1296490` plus the upstream fix
[iced-rs/iced@76b32d4](https://github.com/iced-rs/iced/commit/76b32d4906c0023ade37192a16570f9eb100e2b6).
Without it, the tiny-skia renderer drew canvas paths and text as
`translate · scale` and transformed canvas clips twice, so at a scale factor
`s ≠ 1` a canvas `t` logical pixels from the window origin drew `(s − 1)·t`
physical pixels up and left of its layout: ink, the link graph, canvas boards,
formulas, diagrams and page highlights were all affected on HiDPI screens.
Manifests keep naming the `ibaryshnikov/iced` revision, so the application and
`iced-widgets` still share one type family; the `[patch]` swaps that source in
every crate that uses it. Rats itself still resolves the unpatched fork and
should move to `brittonr/iced` too. `shell::ink::tests::
strokes_render_where_they_were_drawn_on_a_fractional_scale_display` renders at
scale 1.75 and fails on the unpatched renderer.

The Rats dependency and its Nix source/vendor integration are in place.
Evaluating `ratsSrc` needs the user's authorized private Git access; credentials
must stay out of manifests, lockfiles, build outputs, and the Nix store. The
development shell itself does not add the Rats flake input, and no Rats source
is copied into this repository.

## State and command ownership

Rats' [downstream authority contract][authority] matches the Mneme architecture:

1. The Mneme core supplies an authorized immutable snapshot with stable entity
   IDs, revision, scope, and current authorization/erasure generation.
2. A Mneme frontend adapter projects that snapshot into Ratcore/widget state.
   Projection IDs and canonical Mneme IDs remain distinct types/domains.
3. Widgets emit typed interaction intents. The application resolves those
   intents against current identities, revision, permissions, and capabilities.
4. Mneme's validated command coordinator is the final mutation/effect owner.
   Stale or erased selections produce a visible conflict/unavailable outcome.

Do not persist a second canonical document or entity database in Rats. Reusable
Rats components must not import Mneme core/storage types, authorize effects, poll
the store, or repair canonical state. Mneme owns file/database access, task
execution, clipboard policy, clocks, drafts, and persistence. UI preferences and
recoverable draft metadata remain separate from committed workspace records.

## Reuse and application work

The inspected `iced-widgets` exports include tabs, tree, listbox, menu, dialog,
input, date/time input, theme, snapshot, headless, and semantics support. Use the
relevant public components and Ratcore contracts before duplicating them.

Rats explicitly defers a shared public document/view/edit/history API in its
[editor evaluation][editor]. Mneme must therefore implement its own AsciiDoc
document model, source/preview coordination, graph/evidence views, and domain
commands through application-owned adapters. A showcase is not a ready-made
knowledge workspace. Compose or extend app-local Rust widgets where a required
surface has no reusable component; do not replace the selected Rats foundation
with an unrelated UI toolkit to avoid that work.

Build and test against pinned public exports. If a reusable Rats improvement is
necessary, isolate it and keep downstream-specific policy in Mneme. Record the
required revision/patch and its evidence before updating the dependency.

## Native environment and evidence

Rats' inspected native evidence covers Linux x86_64 X11 and Wayland paths.
Its docs do not claim macOS or Windows desktop support. Mneme must produce its
own application evidence; upstream receipts do not validate Mneme's integration.
Rats also marks normalized portability receipts stale after its Iced fork
upgrade; existing smoke evidence is not a blanket current portability receipt.

The Nix shell supplies Linux X11/Wayland loading libraries and Xvfb for headless
X11 testing, and sets the loader path on entry. The installed package wraps
`mneme-desktop` with the same runtime library paths, because build inputs alone
are insufficient for libraries loaded dynamically; the `mneme` binary needs no
wrapper. The desktop also has a `--render-shell DIR` mode that renders the shell
headlessly and prints its region evidence, which is the display-free check.

Iced embeds one regular Fira Sans face. Its text renderer shapes plain Latin
text with a single face and no fallback. Observed on a host without system
fonts: bold and monospaced text is not drawn, and italic text stops the
process in the shaper (`no default font found`), because no registered face
has the requested slant. `mneme_desktop::design::typeface` therefore reads the
registered faces once and requests a bold, italic or monospaced face only when
one exists; otherwise the text is drawn with the body face, which is the
embedded face when the generic sans-serif family resolves to nothing. Text
keeps its content and loses its weight or slant. The Nix checks run without
system fonts and exercise that path.

Rats documents that the selected Iced release does not provide a native
accessibility API. Semantic snapshots and headless tests are not native screen
reader evidence. Mneme's required keyboard, labels, visible focus, focus return,
and non-color status scenarios must be tested in the actual application. Report
native assistive-technology limitations explicitly without pretending that an
upstream semantic test establishes OS accessibility support.

## Required integration evidence

- A pinned `ratcore`/`iced-widgets` consumer compiles under the selected Rust/Nix
  toolchain with one compatible Iced dependency family
  (`packages.default` and `rust-checks` build `mneme-desktop`).
- Snapshot-to-view and intent-to-command tests reject stale revision, changed
  scope/erasure generation, and mismatched identity-domain inputs.
- The real UI edits/saves/reopens source, preserves invalid/conflicting drafts,
  navigates evidence, and invalidates cached content after explicit forget.
- Application keyboard/focus/status tests and a native or supported Xvfb render
  smoke check exercise production widgets. Unsupported host evidence stays absent.
- The installed Nix application launches without depending on a development
  checkout or inheriting the shell's accidental library environment.

[authority]: https://github.com/brittonr/rats/blob/6be26efd727611b10232fb6657653ea2b15ff651/docs/downstream-application-authority.md
[editor]: https://github.com/brittonr/rats/blob/6be26efd727611b10232fb6657653ea2b15ff651/docs/editor-document-view-evaluation.md

## Primary source review

- [Workspace README](https://github.com/brittonr/rats/blob/6be26efd727611b10232fb6657653ea2b15ff651/README.md)
- [Agent/downstream ownership rules](https://github.com/brittonr/rats/blob/6be26efd727611b10232fb6657653ea2b15ff651/AGENTS.md)
- [Workspace manifest](https://github.com/brittonr/rats/blob/6be26efd727611b10232fb6657653ea2b15ff651/Cargo.toml)
- [Dependency lock](https://github.com/brittonr/rats/blob/6be26efd727611b10232fb6657653ea2b15ff651/Cargo.lock)
- [Iced widget library](https://github.com/brittonr/rats/blob/6be26efd727611b10232fb6657653ea2b15ff651/iced/crates/iced-widgets/src/lib.rs)
- [Native renderer evidence and limits](https://github.com/brittonr/rats/blob/6be26efd727611b10232fb6657653ea2b15ff651/docs/iced-native-renderer.md)
- [Root license](https://github.com/brittonr/rats/blob/6be26efd727611b10232fb6657653ea2b15ff651/LICENSE)

## Android Phase A

`crates/mneme-android` is an isolated Cargo workspace and a Gradle-free ARM64
NativeActivity. It uses the same pinned Iced fork as the desktop shell, winit's
Android NativeActivity event loop, Iced's tiny-skia renderer and a wgpu surface
blit. `tools/build-mneme-android.sh` packages the `.so` with `aapt2`, `jar`,
`zipalign` and `apksigner`; it does not use Gradle, Java UI code, or `dx`.

The checked host toolchain is Rust 1.99.1, NDK 29.0.14206865 (API 24 linker),
Android SDK platform/build-tools 35, and JDK 21. The Nix-pinned Rust compiler
does not include Android `rust-std`; install the matching target component for
the exact pinned release before building:

```sh
env -u NIX_CONFIG nix shell \
  github:NixOS/nixpkgs/ac588ef1c914865dad517b337ea0eb9694a4021c#rustup \
  -c rustup target add --toolchain 1.99.1 aarch64-linux-android
```

Then, from the repository root, the full build/install/focus check is:

```sh
export ANDROID_HOME="$HOME/.cache/rats-android-sdk"
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/29.0.14206865"
export JAVA_HOME=/nix/store/v6wbpgyray6ysrs5d554wjzxgg6pamns-openjdk-21.0.12.1+1
NIX_CONFIG=$'min-free = 0\nmax-free = 0\nauto-optimise-store = false' \
  nix develop --no-write-lock-file -c bash -c '
    export CARGO_TARGET_DIR=$HOME/.cache/mneme-wt-android-target CARGO_INCREMENTAL=0
    export PATH=$HOME/.rustup/toolchains/1.99.1-x86_64-unknown-linux-gnu/bin:$PATH
    export ANDROID_HOME=$HOME/.cache/rats-android-sdk
    export ANDROID_NDK_HOME=$ANDROID_HOME/ndk/29.0.14206865
    export JAVA_HOME=/nix/store/v6wbpgyray6ysrs5d554wjzxgg6pamns-openjdk-21.0.12.1+1
    bash tools/build-mneme-android.sh --verify --device 53011FDKD000TX
  '
```

The demo opens `AndroidApp::internal_data_path()/vault` in app-private storage, creates one
synthetic `Welcome to Mneme.md` only if it is absent, imports it through
`mneme-desktop::notes::Vault::ensure_folder`/`sync_folder`, and renders the note
list with `mneme-desktop::design` tokens. This proves local folder-vault read
and rendering only; it is not yet the Syncthing path, nor does it implement
search, capture or Inbox review.

`arboard` is the desktop-only dependency that cannot compile for Android: its
Android target has no clipboard backend. It is now a non-Android target
dependency; the Android `read_clipboard` implementation returns `None`; the
shell's Iced window clipboard is the separate route for text paste. Iced/winit,
Rats widgets, `mneme-notes`, Mneme's pinned engine
crates, bundled SQLite, `tempfile`/`rustix`, fontdb/cosmic-text and tiny-skia
compile in the Android application graph when winit's `android-native-activity`
and `android-activity`'s `native-activity` features are enabled by the Android
app. Mneme has no separate `rfd`/native file-dialog dependency. The desktop
shell's font adapter uses Iced's embedded Fira Sans face and tolerates missing
styled system faces.

For a Syncthing folder, the planned permission boundary is Android's Storage
Access Framework: the user selects an existing synced folder through
`ACTION_OPEN_DOCUMENT_TREE`, and Mneme retains only the persistable URI grant.
No broad storage permission (`MANAGE_EXTERNAL_STORAGE`) is planned. The current
folder-vault API takes a filesystem `Path`, not a document URI, so the Android
shell still needs an SAF document-tree adapter (or a bounded private staging
and publish adapter) before it can read and write that synced folder. Do not
reconfigure Syncthing or grant the app storage access without the phone owner’s
approval.

### Phase B shell extraction plan

The current `mneme-desktop/src/lib.rs` already has six root children:
`design`, `keys`, `model`, `notes`, `preview` and `typeface`. To add a public
`shell` without exceeding the crate-root fan-out limit, move the physical
`keys.rs` and `model.rs` modules under a new `application` parent and preserve
their existing public paths with `pub use application::{keys, model};`. The
root then has six children: `application`, `design`, `notes`, `preview`,
`shell` and `typeface`.

Move the body of `src/main.rs` to `src/shell/mod.rs`, along with its existing
`commands`, `editing`, `navigation`, `reads`, `views` and `tests` children
(including the nested test fixtures). The `shell` directory will contain its
root plus six children, within the same limit. Turn the desktop `src/main.rs`
into a thin call to the library's desktop runner; expose a narrow
state/message/update/view API from `mneme_desktop::shell` for the Android
NativeActivity to drive. Keep command, rendering and test implementation
details private. The Android event loop stays in `mneme-android`, but both
frontends consume the same application state, update function and view.
