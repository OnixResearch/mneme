{
  description = "Mneme: Rust workspace, command-line and desktop applications, development shell and checks";

  inputs = {
    # Pinned Octet checked path: lint runner, Dylint library, and its toolchain.
    # Octet remains a development/CI tool; it is not linked into Mneme.
    octet.url = "git+https://github.com/OnixResearch/octet?rev=8d6172241cde716c2c8549a0731c0f0a2c6f4f85";
    # Public engine source is fetched during flake evaluation and content-pinned
    # by flake.lock. Cargo uses the same immutable Git revision.
    mnemeCore = {
      url = "git+https://github.com/OnixResearch/mneme-core.git?rev=cf19c9034ed73dd5f23c5b9aa15147ba17fba67a";
      flake = false;
    };
    crane.url = "github:ipetkov/crane";
    # Update these revisions deliberately with the lockfile and verification.
    nixpkgs.url = "github:NixOS/nixpkgs/ac588ef1c914865dad517b337ea0eb9694a4021c";
    rust-overlay = {
      url = "github:oxalica/rust-overlay/89750a2ef1c6a44db9f4251b16c23deffdcfddff";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
      octet,
      crane,
      mnemeCore,
      ...
    }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
        "x86_64-darwin"
      ];
      forAllSystems = nixpkgs.lib.genAttrs systems;
      pkgsFor =
        system:
        import nixpkgs {
          inherit system;
          overlays = [ rust-overlay.overlays.default ];
        };
      toolchainFor = pkgs: pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
      ratsSrc = builtins.fetchTree {
        type = "git";
        url = "https://github.com/brittonr/rats.git";
        rev = "d5f195c4311b7a0fcb18e837553a21672f8149a7";
        narHash = "sha256-iVDcVtlDGxbKgzgwEoKJmPLB+d2B7RH+KlGDYcI+CXc=";
      };
      coreCargoSource = "git+https://github.com/OnixResearch/mneme-core.git?rev=${mnemeCore.rev}#${mnemeCore.rev}";
      coreGitCheckout =
        packages: derivation:
        if
          packages != [ ] && builtins.all (package: (package.source or "") == coreCargoSource) packages
        then
          derivation.overrideAttrs (_: {
            src = mnemeCore.outPath;
          })
        else
          derivation;

      perSystem = forAllSystems (
        system:
        let
          pkgs = pkgsFor system;
          rustToolchain = toolchainFor pkgs;
          craneLib = (crane.mkLib pkgs).overrideToolchain rustToolchain;
          # Rats' selected Iced backend loads these at runtime (tiny-skia/softbuffer).
          nativeUiLibraries = pkgs.lib.optionals pkgs.stdenv.isLinux [
            pkgs.libx11
            pkgs.libxcursor
            pkgs.libxi
            pkgs.libxkbcommon
            pkgs.libxrandr
            pkgs.wayland
          ];
          # Audio playback links ALSA on Linux.
          nativeAudioLibraries = pkgs.lib.optionals pkgs.stdenv.isLinux [ pkgs.alsa-lib ];
          # `.cargo/config.toml` selects `mold` on Linux (`-fuse-ld=mold`), so every
          # Linux sandbox derivation that runs Cargo needs `mold` on PATH.
          linuxLinkerInputs = pkgs.lib.optionals pkgs.stdenv.isLinux [ pkgs.mold ];
          cargoVendorDir = craneLib.vendorCargoDeps {
            cargoLock = ./Cargo.lock;
            overrideVendorGitCheckout = coreGitCheckout;
          };
          # Shared Crane arguments reused by `cargoArtifacts`, `packages.default`,
          # and `checks.rust-checks` so ~300 external dependencies plus pinned
          # `vendor/rats` compile once per lockfile/Rats revision.
          commonArgs = {
            pname = "mneme";
            version = "0.1.0";
            src = self;
            strictDeps = true;
            cargoLock = ./Cargo.lock;
            inherit cargoVendorDir;
            prePatch = ''
              rm -rf vendor/rats
              mkdir -p vendor
              cp -R ${ratsSrc} vendor/rats
            '';
            nativeBuildInputs = [ pkgs.pkg-config ] ++ linuxLinkerInputs;
            buildInputs = [
              pkgs.openssl
              pkgs.sqlite
            ]
            ++ nativeUiLibraries
            ++ nativeAudioLibraries;
          };
          cargoArtifacts = craneLib.buildDepsOnly (
            commonArgs
            // {
              cargoExtraArgs = "--locked --all-features";
              CARGO_PROFILE_DEV_DEBUG = "line-tables-only";
            }
          );
          package = craneLib.buildPackage (
            commonArgs
            // {
              inherit cargoArtifacts;
              nativeBuildInputs =
                commonArgs.nativeBuildInputs
                ++ [ pkgs.makeWrapper ]
                ++ pkgs.lib.optionals pkgs.stdenv.isLinux [ pkgs.desktop-file-utils ];
              doCheck = false;
              # Prolog reasoning is on by default: the CLI names the pinned,
              # conformance-tested Scryer engine unless the caller already set
              # MNEME_SCRYER_PROLOG. Another engine path selects that engine; an
              # empty value disables reasoning with the CLI's explicit refusal.
              postInstall = ''
                wrapProgram $out/bin/mneme \
                  --set-default MNEME_SCRYER_PROLOG "${pkgs.scryer-prolog}/bin/scryer-prolog"
              ''
              + pkgs.lib.optionalString pkgs.stdenv.isLinux ''
                wrapProgram $out/bin/mneme-desktop \
                  --prefix LD_LIBRARY_PATH : "${pkgs.lib.makeLibraryPath nativeUiLibraries}"
                # The launcher entry. Its basename and StartupWMClass match the
                # window's application id (mneme_desktop::APP_ID).
                mkdir -p $out/share/applications
                cat > $out/share/applications/mneme.desktop <<EOF
                [Desktop Entry]
                Type=Application
                Name=Mneme
                GenericName=Knowledge workspace
                Comment=Local knowledge workspace and durable agent memory
                Exec=$out/bin/mneme-desktop
                Terminal=false
                Categories=Office;
                Keywords=notes;knowledge;memory;
                StartupWMClass=mneme
                EOF
                desktop-file-validate $out/share/applications/mneme.desktop
              ''
              + pkgs.lib.optionalString pkgs.stdenv.isDarwin ''
                # The application bundle Finder, Launchpad and the Dock start.
                # Its executable is the package's own binary, as nixpkgs links
                # other bundled applications.
                contents=$out/Applications/Mneme.app/Contents
                mkdir -p $contents/MacOS
                ln -s $out/bin/mneme-desktop $contents/MacOS/mneme-desktop
                cp ${./packaging/macos/Info.plist} $contents/Info.plist
              '';
              meta = {
                description = "Local knowledge workspace and durable external agent memory";
                mainProgram = "mneme";
              };
            }
          );
        in
        {
          inherit
            pkgs
            rustToolchain
            craneLib
            nativeUiLibraries
            nativeAudioLibraries
            linuxLinkerInputs
            cargoVendorDir
            commonArgs
            cargoArtifacts
            package
            ;
        }
      );
    in
    {
      lib.mnemeCoreSource = mnemeCore.outPath;

      devShells = forAllSystems (
        system:
        let
          inherit (perSystem.${system})
            pkgs
            rustToolchain
            nativeUiLibraries
            nativeAudioLibraries
            linuxLinkerInputs
            ;
        in
        {
          default = pkgs.mkShell {
            packages =
              (with pkgs; [
                rustToolchain
                nodejs_22
                git
                jq
                ripgrep
                fd
                just
                nixfmt
                curl
                poppler-utils
                cargo-nextest
                sccache
                # The pinned engine for the optional bounded Prolog profile.
                scryer-prolog
              ])
              ++ linuxLinkerInputs
              # The pinned Octet flake names nixpkgs' removed
              # `darwin.apple_sdk` frameworks and does not evaluate on macOS,
              # so its tool and gates are Linux-only (see docs/packaging.md).
              ++ pkgs.lib.optionals pkgs.stdenv.isLinux [
                octet.packages.${system}.cargo-octet
                pkgs.xorg-server
                pkgs.xvfb-run
                pkgs.xdotool
              ];
            nativeBuildInputs = [ pkgs.pkg-config ] ++ linuxLinkerInputs;
            buildInputs = [
              pkgs.openssl
              pkgs.sqlite
            ]
            ++ nativeUiLibraries
            ++ nativeAudioLibraries;
            RUST_SRC_PATH = "${rustToolchain}/lib/rustlib/src/rust/library";
            OPENSPEC_TELEMETRY = "0";
            MNEME_SCRYER_PROLOG = "${pkgs.scryer-prolog}/bin/scryer-prolog";
            shellHook = pkgs.lib.optionalString pkgs.stdenv.isLinux ''
              export LD_LIBRARY_PATH="${pkgs.lib.makeLibraryPath nativeUiLibraries}''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
            '';
          };
        }
      );

      formatter = forAllSystems (system: perSystem.${system}.pkgs.nixfmt);

      packages = forAllSystems (
        system:
        let
          inherit (perSystem.${system}) pkgs package;
          # Voice notes' pinned recognizer: whisper.cpp from this nixpkgs and
          # hash-pinned models, as a recognizer.json to place in Mneme's
          # configuration directory. Kept out of the default package: the
          # models are 149 MB.
          whisperBaseEn = pkgs.fetchurl {
            name = "ggml-base.en.bin";
            url = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin";
            hash = "sha256-oDd5yG3zMjB19eeWyyzlAp8A7Ihp7uP9+4l6/jbG0AI=";
          };
          sileroVad = pkgs.fetchurl {
            name = "ggml-silero-v5.1.2.bin";
            url = "https://huggingface.co/ggml-org/whisper-vad/resolve/main/ggml-silero-v5.1.2.bin";
            hash = "sha256-KZQNmNQrkfvQXOSJ8+z3xy8KQvAn5IdZGaKPtMBOos8=";
          };
          voiceRecognizer = pkgs.writeTextDir "recognizer.json" (
            builtins.toJSON {
              whisper-cli = "${pkgs.whisper-cpp}/bin/whisper-cli";
              model = "${whisperBaseEn}";
              vad-model = "${sileroVad}";
              language = "en";
            }
          );
        in
        {
          default = package;
          desktop = package;
          voice-recognizer = voiceRecognizer;
        }
      );

      apps = forAllSystems (
        system:
        let
          package = self.packages.${system}.default;
        in
        {
          default = {
            type = "app";
            program = "${package}/bin/mneme-desktop";
            meta.description = "Mneme desktop notes (creates a workspace on first run)";
          };
          desktop = {
            type = "app";
            program = "${package}/bin/mneme-desktop";
            meta.description = "Mneme desktop notes";
          };
          cli = {
            type = "app";
            program = "${package}/bin/mneme";
            meta.description = "Mneme command line, MCP, and evaluation harness";
          };
        }
        # Octet's pinned flake does not evaluate on macOS (see the dev shell).
        // nixpkgs.lib.optionalAttrs (nixpkgs.lib.hasSuffix "linux" system) {
          octet = {
            type = "app";
            program = "${octet.packages.${system}.cargo-octet}/bin/cargo-octet";
            meta.description = "Pinned Octet lint runner";
          };
          octet-guard = {
            type = "app";
            program = "${octet.packages.${system}.cargo-octet-guard}/bin/cargo-octet";
            meta.description = "Lightweight zero-dylint Octet Tier-0 guard/seams/LSP binary";
          };
        }
      );

      checks = forAllSystems (
        system:
        let
          inherit (perSystem.${system})
            pkgs
            rustToolchain
            craneLib
            nativeUiLibraries
            nativeAudioLibraries
            linuxLinkerInputs
            cargoVendorDir
            commonArgs
            cargoArtifacts
            ;
          # Octet resolves the whole Cargo workspace, so the ignored Rats
          # vendor tree must exist before the runner starts.
          octetSrc = pkgs.runCommand "mneme-octet-source" { } ''
            mkdir -p "$out"
            cp -R ${self}/. "$out/"
            chmod -R u+w "$out"
            rm -rf "$out/vendor/rats"
            mkdir -p "$out/vendor"
            cp -R ${ratsSrc} "$out/vendor/rats"
          '';
          # Octet's mkConsumerCheck vendors Cargo Git sources through Crane's
          # builtins.fetchGit path during evaluation, never through sandbox SSH.
          octetWorkspace = octet.lib.mkConsumerCheck {
            inherit system;
            src = octetSrc;
            cargoExtraArgs = "--all-targets --all-features --ignore-rust-version --offline";
            cargoLock = ./Cargo.lock;
            nativeBuildInputs = linuxLinkerInputs;
            buildInputs = [
              pkgs.openssl
              pkgs.sqlite
            ]
            ++ nativeUiLibraries
            ++ nativeAudioLibraries;
          };
          # Fast Rats-free, zero-dylint Tier-0 guard over Nickel policy/workflows,
          # pure-core `mneme-notes`, and all workspace Rust error-severity rules.
          octetGuard =
            pkgs.runCommand "mneme-octet-guard-check"
              {
                nativeBuildInputs = [ octet.packages.${system}.cargo-octet-guard ];
              }
              ''
                cd ${self}
                cargo-octet guard .cairn workflows --fail-on-findings
                cargo-octet guard crates/mneme-notes/src --pure-core --fail-on-findings
                cargo-octet guard crates --fail-on-errors
                touch "$out"
              '';
          # Cargo resolves the entire workspace even for `cargo test -p`.
          # Keep the real notes manifest and its workspace inheritance, but
          # leave out other members and workspace-wide desktop patches.
          cargoToml = (pkgs.formats.toml { }).generate;
          rootManifest = builtins.fromTOML (builtins.readFile ./Cargo.toml);
          notesManifest = cargoToml "mneme-notes-Cargo.toml" {
            workspace = (builtins.removeAttrs rootManifest.workspace [ "default-members" ]) // {
              members = [ "crates/mneme-notes" ];
            };
            inherit (rootManifest) profile;
          };
          rootLock = builtins.fromTOML (builtins.readFile ./Cargo.lock);
          lockedByName = builtins.groupBy (package: package.name) rootLock.package;
          # Cargo lock edges name a package, with version and source qualifiers
          # when the name alone would be ambiguous.
          resolveLocked =
            reference:
            let
              parts = builtins.match "([^ ]+)( ([^ ]+))?( \\(([^)]+)\\))?" reference;
              name = builtins.elemAt parts 0;
              version = builtins.elemAt parts 2;
              source = builtins.elemAt parts 4;
              matches = builtins.filter (
                package:
                (version == null || package.version == version)
                && (source == null || (package.source or null) == source)
              ) (lockedByName.${name} or [ ]);
            in
            if parts != null && builtins.length matches == 1 then
              builtins.head matches
            else
              throw "cannot resolve notes Cargo.lock dependency: ${reference}";
          lockNode = package: {
            key = builtins.toJSON [
              package.name
              package.version
              (package.source or null)
            ];
            inherit package;
          };
          notesClosure = builtins.genericClosure {
            startSet = [ (lockNode (resolveLocked "mneme-notes")) ];
            operator = node: map (ref: lockNode (resolveLocked ref)) (node.package.dependencies or [ ]);
          };
          notesLock = {
            inherit (rootLock) version;
            package = map (
              { package, ... }:
              let
                source = package.source or null;
              in
              if
                (source == null && package.name == "mneme-notes")
                || source == "registry+https://github.com/rust-lang/crates.io-index"
                || source == coreCargoSource
              then
                package
              else
                throw "unexpected source in notes Cargo.lock closure: ${package.name}"
            ) notesClosure;
          };
          notesVendor = craneLib.vendorCargoDeps {
            cargoLockParsed = notesLock;
            overrideVendorGitCheckout = coreGitCheckout;
          };
          octetAll =
            pkgs.runCommand "mneme-octet-all-check"
              {
                nativeBuildInputs = [
                  pkgs.pkg-config
                  octet.packages.${system}.cargo-octet
                ]
                ++ linuxLinkerInputs;
                buildInputs = [
                  pkgs.openssl
                  pkgs.sqlite
                ]
                ++ nativeUiLibraries
                ++ nativeAudioLibraries;
              }
              ''
                cp -R ${octetSrc} source
                chmod -R u+w source
                cd source
                cp dylint-all.toml dylint.toml
                export HOME="$PWD/home"
                mkdir -p "$HOME"
                export CARGO_HOME="$PWD/.cargo-home"
                mkdir -p "$CARGO_HOME"
                cp ${cargoVendorDir}/config.toml "$CARGO_HOME/config.toml"
                ${octet.packages.${system}.cargo-octet}/bin/cargo-octet check \
                  --workspace --baseline octet-baseline.json \
                  -- --all-targets --all-features --ignore-rust-version --offline
                touch "$out"
              '';
        in
        {
          documentation =
            pkgs.runCommand "mneme-documentation-check" { nativeBuildInputs = [ pkgs.nodejs_22 ]; }
              ''
                cp -R ${self} source
                chmod -R u+w source
                cd source
                node scripts/check-docs.mjs
                node --test scripts/test-check-docs.mjs
                node scripts/check-repo-policy.mjs
                node --test scripts/test-repo-policy.mjs
                touch "$out"
              '';
          loop-control =
            pkgs.runCommand "mneme-loop-control-check"
              {
                nativeBuildInputs = [
                  pkgs.nodejs_22
                  pkgs.git
                  pkgs.bash
                ];
              }
              ''
                cp -R ${self} source
                chmod -R u+w source
                cd source
                node --test scripts/test-loop-state.mjs scripts/test-core-dependency.mjs scripts/test-candidate-gates.mjs
                touch "$out"
              '';
          desktop-help = pkgs.runCommand "mneme-desktop-help-check" { } ''
            export HOME="$TMPDIR/home"
            mkdir -p "$HOME"
            ${self.packages.${system}.default}/bin/mneme-desktop --help > help.txt
            grep -q "Usage: mneme-desktop" help.txt
            grep -q -- "--workspace <DIR>" help.txt
            ${self.packages.${system}.default}/bin/mneme-desktop --version > version.txt
            grep -q "mneme-desktop" version.txt
            touch "$out"
          '';
          # The macOS bundle's property list is well formed and names the
          # binary the package installs; on macOS the built bundle runs it.
          macos-bundle =
            pkgs.runCommand "mneme-macos-bundle-check" { nativeBuildInputs = [ pkgs.libxml2 ]; }
              (
                ''
                  plist=${./packaging/macos/Info.plist}
                  xmllint --noout "$plist"
                  value() {
                    xmllint --xpath "string(//dict/key[.='$1']/following-sibling::*[1])" "$plist"
                  }
                  test "$(value CFBundleExecutable)" = mneme-desktop
                  test "$(value CFBundlePackageType)" = APPL
                  test "$(value CFBundleIdentifier)" = org.onixresearch.mneme
                ''
                + pkgs.lib.optionalString pkgs.stdenv.isDarwin ''
                  bundle=${self.packages.${system}.default}/Applications/Mneme.app/Contents
                  test -x "$bundle/MacOS/$(value CFBundleExecutable)"
                  "$bundle/MacOS/mneme-desktop" --version | grep -q mneme-desktop
                ''
                + ''
                  touch "$out"
                ''
              );
          # The installed CLI reasons with the packaged engine when the caller sets
          # nothing, and an explicitly empty engine variable still disables it.
          cli-reasoning = pkgs.runCommand "mneme-cli-reasoning-check" { nativeBuildInputs = [ pkgs.jq ]; } ''
            export HOME="$TMPDIR/home"
            mkdir -p "$HOME"
            unset MNEME_SCRYER_PROLOG
            mneme=${self.packages.${system}.default}/bin/mneme
            "$mneme" workspace init workspace > /dev/null
            cat > program.json <<'EOF'
            {"format":"mneme.preserves-tagged-json","version":1,"value":{"t":"dictionary","entries":[{"t":"entry","key":{"t":"symbol","v":"rules"},"value":{"t":"sequence","items":[]}}]}}
            EOF
            query=(memory prove workspace --scope user:default
              --goal 'assertion("storage-engine", X, V)' --mode find-one --rules program.json)
            "$mneme" "''${query[@]}" > reply.json
            jq -e '.value.entries[] | select(.key.v == "status") | .value.v == "ok"' reply.json > /dev/null
            jq -e '.value.entries[] | select(.key.v == "data") | .value.entries[]
              | select(.key.v == "status") | .value.v == "complete"' reply.json > /dev/null
            if env MNEME_SCRYER_PROLOG= "$mneme" "''${query[@]}" > disabled.json 2> disabled.txt; then
              echo "an empty MNEME_SCRYER_PROLOG must disable reasoning" >&2
              exit 1
            fi
            grep -q "MNEME_SCRYER_PROLOG must name the Prolog engine executable" disabled.txt
            touch "$out"
          '';
          # Formatting is cheap and needs no dependency closure.
          rust-format =
            pkgs.runCommand "mneme-rust-format-check" { nativeBuildInputs = [ rustToolchain ]; }
              ''
                cp -R ${self} source
                chmod -R u+w source
                cd source
                cargo fmt -p mneme-notes -p mneme-app -p mneme-desktop -p mneme-eval -p mneme-cli -p mneme-tablet -- --check
                touch "$out"
              '';
          notes-tests =
            pkgs.runCommand "mneme-notes-tests"
              {
                nativeBuildInputs = [
                  rustToolchain
                  pkgs.python3
                ]
                ++ linuxLinkerInputs;
                CARGO_INCREMENTAL = "0";
              }
              ''
                export HOME="$TMPDIR/home"
                export CARGO_HOME="$HOME/.cargo"
                mkdir -p "$CARGO_HOME" crates
                cp ${notesVendor}/config.toml "$CARGO_HOME/config.toml"
                cp -R ${./crates/mneme-notes} crates/mneme-notes
                cp ${notesManifest} Cargo.toml
                cp ${cargoToml "mneme-notes-seed-Cargo.lock" notesLock} seed.lock
                cp seed.lock Cargo.lock
                chmod u+w Cargo.lock

                # A full-workspace lock can include optional edges activated
                # by other members. Let Cargo prune them offline, then reject
                # any added package, checksum change, or added dependency edge.
                cargo metadata --offline --all-features --format-version 1 > /dev/null
                python3 - <<'PY'
                import sys
                import tomllib

                def graph(path):
                    with open(path, "rb") as lockfile:
                        packages = tomllib.load(lockfile)["package"]
                    ids = [(p["name"], p["version"], p.get("source")) for p in packages]

                    def resolve(reference):
                        fields = tuple(reference.split(maxsplit=2))
                        (identity,) = (
                            (name, version, source) for name, version, source in ids
                            if (name, version, f"({source})")[:len(fields)] == fields
                        )
                        return identity

                    return {
                        key: (p.get("checksum"), {resolve(d) for d in p.get("dependencies", [])})
                        for key, p in zip(ids, packages)
                    }

                seed = graph("seed.lock")
                for key, (checksum, deps) in graph("Cargo.lock").items():
                    if key not in seed or checksum != seed[key][0] or not deps <= seed[key][1]:
                        sys.exit(f"notes dependency resolution differs from root Cargo.lock: {key}")
                PY
                cargo test --locked --offline --all-features -p mneme-notes
                touch "$out"
              '';
          # Clippy and the locked workspace tests reuse the shared Crane
          # `cargoArtifacts` dependency closure and compile the real application
          # sources, including subprocess CLI and evaluation fixtures.
          rust-checks = craneLib.mkCargoDerivation (
            commonArgs
            // {
              inherit cargoArtifacts;
              pnameSuffix = "-rust-checks";
              doCheck = true;
              doInstallCargoArtifacts = false;
              NEXTEST_SHOW_PROGRESS = "counter";
              nativeBuildInputs = commonArgs.nativeBuildInputs ++ [
                pkgs.cargo-nextest
                # Candidate-verification tests commit throwaway fixture repositories
                # and run the profile's real first gate, `npm run check`.
                pkgs.git
                pkgs.nodejs_22
                # The offline ingest and PDF tests invoke these real tools.
                pkgs.curl
                pkgs.poppler-utils
              ];
              MNEME_SCRYER_PROLOG = "${pkgs.scryer-prolog}/bin/scryer-prolog";
              # reqwest's platform verifier refuses to build a client without a
              # CA root store, even for the loopback S3 test endpoints, and the
              # build sandbox has no /etc/ssl.
              SSL_CERT_FILE = "${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt";
              CARGO_PROFILE_DEV_DEBUG = "line-tables-only";
              preBuild = ''
                export HOME="$TMPDIR/home"
                mkdir -p "$HOME"
              '';
              buildPhaseCargoCommand = ''
                cargoWithProfile clippy --offline --locked --workspace --all-targets --all-features -- -D warnings
              '';
              checkPhaseCargoCommand = ''
                cargo nextest run --offline --locked ''${CARGO_PROFILE:+--cargo-profile $CARGO_PROFILE} --workspace --all-targets --all-features --no-fail-fast
                cargoWithProfile test --offline --locked --workspace --doc --all-features
              '';
            }
          );
        }
        # Octet's pinned flake does not evaluate on macOS (see the dev shell).
        // pkgs.lib.optionalAttrs pkgs.stdenv.isLinux {
          octet = octetWorkspace;
          octet-all = octetAll;
          octet-guard = octetGuard;
        }
      );
    };
}
