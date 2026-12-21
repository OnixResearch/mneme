# Hosted verification

[`verification.yml`](../.github/workflows/verification.yml) runs the
repository's verification on GitHub Actions. It hosts the existing completion
controller; it does not define a second gate set.

## What runs

| Event | Job | Gate |
| --- | --- | --- |
| Pull request or push to `main`, or manual dispatch | Specifications | `node scripts/check-planning.mjs`, the controller's `specifications` argv |
| Same events, no deploy key needed | PR fast checks | `node scripts/verify-core-dependency.mjs verify`, Node tooling tests, and Rats-free Nix format, loop-control, and `mneme-notes` Rust tests |
| Same events, with `MNEME_RATS_DEPLOY_KEY` available | Headless Rust fast lane | Scoped Rust format, Clippy, tests, and strict Octet checks |
| Push or manual dispatch on `main`, with `MNEME_RATS_DEPLOY_KEY` set and Specifications passing | Ten completion gates | `nix develop --command node scripts/loop-state.mjs verify` |

The pin check reads the root Cargo manifest and lock, the Android Cargo lock,
and the Nix flake and lock. It runs before Nix is installed and does not fetch
the engine, change a pin, or require credentials.

The full job invokes the same controller as the local loop. The controller runs
its ten fixed gates in order: `specifications`, `format`, `clippy`, `tests`,
`doctests`, `headless-engine-checks`, `kernel-proofs`, `acceptance`,
`nix-package` and `nix-checks`. Their argv and ordering come from
[`scripts/loop-state.mjs`](../scripts/loop-state.mjs) and are recorded in
[`implementation-state.json`](implementation-state.json). Any required gate
that fails fails the job; a skipped or unrun gate is never reported as passed.

## The documented subset

`specifications` is the only controller gate run independently on every event.
The PR fast checks are not a completion verdict. The fixed ten-gate sequence
cannot complete without read-only access to the private
`brittonr/rats` repository:

- the desktop crate consumes `ratcore` and `iced-widgets` through the
  gitignored `vendor/rats` path dependency;
- the flake fetches the pinned Rats revision with `builtins.fetchTree` and
  copies it to `vendor/rats` for the package and Octet checks;
- `format`, `clippy`, `tests`, `doctests`, `acceptance`, `nix-package` and
  `nix-checks` all resolve that workspace member;
- the other two, `headless-engine-checks` and `kernel-proofs`, read the public
  engine rather than Rats, but the controller reaches them only after the
  earlier application gates in its fixed order. The independent Specifications
  job and fast lanes do not stand in for that sequence.

The workflow's `GITHUB_TOKEN` is scoped to `OnixResearch/mneme` and cannot read
`brittonr/rats`. Without a deploy key, the Rats-dependent jobs are omitted,
not passed; Specifications and PR fast checks still run.

### Notes tests without a Rats key

`checks.x86_64-linux.notes-tests` builds the real `mneme-notes` sources and
fixtures with `rust-toolchain.toml`. The check projects a single-member Cargo
workspace with the root workspace inheritance intact; `cargo test -p` in the
original workspace would still resolve Rats. Crane vendors only the dependency
closure rooted at `mneme-notes` from the committed `Cargo.lock`, using crates.io
and the pinned public engine. Cargo can prune optional edges from other
workspace members offline, but the resulting lock must not add a package or
edge or change a checksum. The check then runs
`cargo test --locked --offline --all-features -p mneme-notes`. Nix may download
public inputs and dependencies before running Cargo. No private checkout or
package stubs are needed. This does not test desktop, CLI, eval, or the engine's
own test suite.

To reproduce the Nix portion of the PR fast checks on x86_64 Linux, run from a
disposable `git archive` export of the revision being verified. Set up the
public HTTPS rewrites below in a temporary `GIT_CONFIG_GLOBAL`, as in the
workflow, then run:

```sh
unset MNEME_RATS_DEPLOY_KEY SSH_AUTH_SOCK
export GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0 GIT_SSH_COMMAND=false
test ! -e vendor/rats && nix build --no-link --no-update-lock-file --print-build-logs \
  path:.#checks.x86_64-linux.rust-format \
  path:.#checks.x86_64-linux.loop-control \
  path:.#checks.x86_64-linux.notes-tests
```

For a negative control, in that export only, change `parse_wiki_target` in
`crates/mneme-notes/src/linking.rs` so `is_anchor` is `format == crate::Format::AsciiDoc && !raw.contains('|')`
(remove the comma check). Rebuild just `path:.#checks.x86_64-linux.notes-tests`
with the same flags. The check must fail at the existing
`linking::tests::wiki_links_skip_anchors_code_and_comments` assertion, not at
dependency resolution or compilation. Discard the altered export.

## Administrator setup for the full ten gates

1. Create a dedicated key with no passphrase:
   `ssh-keygen -t ed25519 -C mneme-github-actions-rats -f mneme-rats-deploy -N ''`.
2. In `brittonr/rats`, open **Settings → Deploy keys → Add deploy key**, paste
   `mneme-rats-deploy.pub`, and leave **Allow write access** unchecked. The
   workflow only fetches.
3. In `OnixResearch/mneme`, open **Settings → Secrets and variables → Actions
   → New repository secret**, name it `MNEME_RATS_DEPLOY_KEY`, and paste the
   private `mneme-rats-deploy` file's contents.
4. Do not add the private key to another repository or secret, commit it, or
   grant it write access. Only the two Rats-dependent jobs install the key;
   the full job is restricted to pushes and manual runs on `main`.

The next push to `main` after the secret exists runs the full job once the
Specifications job passes. Removing the secret returns the workflow to the
Rats-free subset.

Branch protection is repository administration and is not changed by this
workflow. An administrator may require the Specifications job on pull requests.
The full job is skipped when the secret is absent, so it should be required only
while the key exists.

## Public OnixResearch inputs

`mneme-core` is pinned over public HTTPS. For public inputs that still use
SSH URLs, such as `octet`, the hosted jobs that need Git fetches rewrite the
`OnixResearch` SSH namespace to HTTPS in the runner's global Git config:

```text
ssh://git@github.com/OnixResearch/      -> https://github.com/OnixResearch/
git+ssh://git@github.com/OnixResearch/  -> https://github.com/OnixResearch/
git@github.com:OnixResearch/            -> https://github.com/OnixResearch/
```

The rewrites do not touch `brittonr/rats`, which stays on SSH with the deploy
key. `CARGO_NET_GIT_FETCH_WITH_CLI=true` makes Cargo use Git for its Git
dependencies, so the rewrite applies there as well. The rules live in a
dedicated file passed as `GIT_CONFIG_GLOBAL`; the job ignores system Git
configuration and has no credential helper, so these public fetches do not
inherit credentials. The pinned revisions and NAR hashes stay in the committed
files and remain enforced, including by `scripts/verify-core-dependency.mjs`;
the workflow edits no manifest, lockfile or pin.

`bounded-exec` is not an input in this repository's `flake.lock`. The pinned
engine's Crane checks fetch it as a Cargo Git dependency at the engine lock's
revision, which is why the rewrite is by namespace rather than by an app
lockfile list. Before any gate runs, the full job asserts that this URL and the
other listed URL forms resolve to HTTPS and that `brittonr/rats` still resolves
to SSH. The Specifications job never evaluates Crane or Octet and remains
available without a secret.

Nix is installed by the pinned `cachix/install-nix-action` revision, which
installs Nix 2.36.0. That fetcher runs Git for Git inputs, so the same rewrites
and `GIT_SSH_COMMAND` apply. Nix's own access token from the install action is
used only by Nix's GitHub archive fetcher for rate limits; Nix does not pass it
to Git, so the Git inputs are fetched over anonymous HTTPS. No token or key is
written into a URL or a log.

## Delegated credentials

- The deploy key is written under `$RUNNER_TEMP` with mode 600, never printed,
  and removed by an `if: always()` step. `GIT_SSH_COMMAND` uses `-F /dev/null`,
  that key, `IdentitiesOnly=yes`, `BatchMode=yes`, and a `known_hosts` file
  holding GitHub's published ed25519, ECDSA and RSA host keys; host-key
  verification is strict.
- `actions/checkout` runs with `persist-credentials: false`, so no token is
  left in the checkout.
- The workflow has `permissions: contents: read` and writes no repository,
  release, issue or branch protection.

## Platform and candidate gates

Every job runs on `ubuntu-24.04` (x86_64 Linux). macOS is not run on Actions;
[packaging](packaging.md) records the manual macOS checks, and no hosted job
claims them. The candidate-only `native-ui` and `installed-package` gates are
not part of the completion controller and are not run here.

The full job is long: the last recorded local controller run took about 68
minutes with a warm Nix store, so the job allows up to 350 minutes. Cold Nix
builds take longer.
