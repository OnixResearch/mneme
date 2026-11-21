# Packaging

The Nix package builds the `mneme` CLI and the `mneme-desktop` shell with the
pinned toolchain on Linux and macOS. Windows is not a supported platform.

## Linux

```bash
nix build .#desktop
nix profile add 'git+ssh://git@github.com/OnixResearch/mneme?ref=main#default'
```

The package installs `bin/mneme`, `bin/mneme-desktop` and
`share/applications/mneme.desktop`, so launchers list the shell. Its window's
application id, `mneme`, matches the entry.

Voice notes' recognizer is a separate output, `.#voice-recognizer`: a
`recognizer.json` naming whisper.cpp from the flake's nixpkgs and the
`ggml-base.en` and Silero VAD models fetched by hash, to copy into
`~/.config/mneme/`. The default package does not include the 149 MB of
models; see [voice notes](voice-notes.md#the-recognizer).

## macOS

On an Apple Silicon or Intel Mac with Nix:

```bash
nix build .#desktop
open result/Applications/Mneme.app
nix profile add 'git+ssh://git@github.com/OnixResearch/mneme?ref=main#default'
```

The package adds `Applications/Mneme.app` beside the binaries. Its
`Contents/Info.plist` is
[`packaging/macos/Info.plist`](../packaging/macos/Info.plist): bundle
identifier `org.onixresearch.mneme`, high-resolution capable, macOS 11 or later.
Its `Contents/MacOS/mneme-desktop` links to the package's own binary, as
nixpkgs links other bundled applications, so the bundle works while its store
path exists: run it from the profile (`~/.nix-profile/Applications/Mneme.app`)
or from a `result` link rather than copying it elsewhere. Started from Finder,
the shell opens its default workspace, `~/.local/share/mneme` unless
`MNEME_WORKSPACE` or `XDG_DATA_HOME` says otherwise.

What is verified and what is not:

- The `macos-bundle` flake check runs on every system. It checks that the
  property list is well formed and names the binary the package installs, the
  application package type and the identifier; on macOS it also runs the
  bundle's executable. The `ui/reach` acceptance suite checks the bundle's
  executable against the desktop crate's binary name.
- On 2026-11-15 the package was built and run on an Apple Silicon Mac (macOS
  26.5.2, Determinate Nix 2.34.8) from `main` at `f2adc85`: `nix build
  .#desktop` built `Applications/Mneme.app` (the release build took 1 minute
  49 seconds), `open result/Applications/Mneme.app` started the shell as a
  foreground ARM64 application with bundle identifier `org.onixresearch.mneme`
  and one 1360 × 888 window on screen, and the standard quit event closed it.
  The first start created its default workspace in `~/.local/share/mneme`.
- `nix flake check` on that Mac found one Darwin failure, now worked around:
  the pinned Octet flake names nixpkgs' removed `darwin.apple_sdk` frameworks,
  so its checks, its app and the development shell's Octet tool could not
  evaluate on macOS. Mneme's flake now provides `checks.octet`,
  `checks.octet-all`, `apps.octet` and the shell's `cargo-octet` on Linux
  only; the Octet gates run on Linux, and Octet itself still needs the fix.
  `nix flake check --no-build --all-systems` evaluates every output for
  every system. The loop-control check passed on the Mac; the Rust test
  check compiled but ran out of disk there (the Mac had about 6 GB free), so
  the Rust suite was not verified there that day. `rust-checks` now builds
  without incremental caches and with line tables only, which cuts its disk
  use.
- On 2026-11-16 the complete `nix flake check` passed on the same Mac
  (aarch64-darwin, macOS 26.5.2, Determinate Nix 2.34.8, 17 GB free at the
  start) for the tree of commit `9395b5a`: `rust-checks`, `macos-bundle`,
  `documentation`, `desktop-help`, `rust-format`, `loop-control` and
  `cli-reasoning`, plus the evaluated apps, packages, formatter and
  development shell, in 661 seconds. The first run, on `caa0cb9`, failed one
  acceptance case on Darwin only: macOS assesses a newly written executable on
  its first exec (127 to 219 ms measured, about 5 ms afterwards), so the
  Prolog worker's 100 ms timeout case stopped its stub engine before the stub
  recorded its pid. The suite now runs each stub once before its timed case,
  as an installed engine would have run. No Intel Mac was available, so
  x86_64-darwin is evaluated but not built or run.
- This repository's verification runs on x86_64 Linux; macOS is checked by
  hand as above, not on every change. GitHub Actions runs the Specifications
  gate on pull requests and pushes; [hosted verification](hosted-verification.md)
  names the full-gate condition and the macOS omission.
- The bundle is not signed or notarized. A bundle built on the Mac that runs
  it is not quarantined; giving a built bundle to someone else needs a
  Developer ID signature and notarization, which this package does not do.
- The bundle has no icon, so Finder shows the generic application icon.
