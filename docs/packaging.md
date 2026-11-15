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
- The macOS package derivation evaluates. It has not been built or run on Mac
  hardware in this repository's verification, which runs on x86_64 Linux.
- The bundle is not signed or notarized. A bundle built on the Mac that runs
  it is not quarantined; giving a built bundle to someone else needs a
  Developer ID signature and notarization, which this package does not do.
- The bundle has no icon, so Finder shows the generic application icon.
