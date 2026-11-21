# Hosted verification

[`verification.yml`](../.github/workflows/verification.yml) runs the
repository's verification on GitHub Actions. It hosts the existing completion
controller; it does not define a second gate set.

## What runs

| Event | Job | Gate |
| --- | --- | --- |
| Pull request to `main` | Specifications | `npm run check`, the controller's `specifications` argv |
| Push to `main` | Specifications | the same command |
| Push or manual dispatch on `main`, with `MNEME_RATS_DEPLOY_KEY` set and Specifications passing | Ten completion gates | `nix develop --command node scripts/loop-state.mjs verify` |

The full job invokes the same controller as the local loop. The controller runs
its ten fixed gates in order: `specifications`, `format`, `clippy`, `tests`,
`doctests`, `headless-engine-checks`, `kernel-proofs`, `acceptance`,
`nix-package` and `nix-checks`. Their argv and ordering come from
[`scripts/loop-state.mjs`](../scripts/loop-state.mjs) and are recorded in
[`implementation-state.json`](implementation-state.json). Any required gate
that fails fails the job; a skipped or unrun gate is never reported as passed.

## The documented subset

`specifications` is the only gate that always runs. The controller's fixed
ten-gate sequence cannot complete without read-only access to the private
`brittonr/rats` repository:

- the desktop crate consumes `ratcore` and `iced-widgets` through the
  gitignored `vendor/rats` path dependency;
- the flake fetches the pinned Rats revision with `builtins.fetchTree` and
  copies it to `vendor/rats` for the package and Octet checks;
- `format`, `clippy`, `tests`, `doctests`, `acceptance`, `nix-package` and
  `nix-checks` all resolve that workspace member;
- the other two, `headless-engine-checks` and `kernel-proofs`, read the public
  engine rather than Rats, but the controller reaches them only after the
  earlier application gates in its fixed order. The workflow runs either that
  controller or the independent `specifications` gate, not a third, hand-copied
  order.

The workflow's `GITHUB_TOKEN` is scoped to `OnixResearch/mneme` and cannot read
`brittonr/rats`; no deploy key is configured in the repository today. Without
that key the workflow reports only `specifications`; the other nine names are
listed here as omitted, not as passed.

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
   grant it write access. The workflow reads it only in the full job, which is
   restricted to pushes and manual runs on `main`.

The next push to `main` after the secret exists runs the full job once the
Specifications job passes. Removing the secret returns the workflow to the
specifications subset.

Branch protection is repository administration and is not changed by this
workflow. An administrator may require the Specifications job on pull requests.
The full job is skipped when the secret is absent, so it should be required only
while the key exists.

## Public OnixResearch inputs

`mneme-core`, `octet`, `cairn`, `valence`, `onix-artifact` and `bounded-exec`
are public, but their pins use SSH URLs. Hosted runners have no SSH identity for
those repositories, so the full job rewrites the whole `OnixResearch` SSH
namespace in the runner's global Git config:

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
five flake-lock inputs resolve to HTTPS and that `brittonr/rats` still resolves
to SSH. The Specifications-only lane never evaluates Crane or Octet, so it is
unchanged and remains available without a secret. The engine's own workflow
needs the same rewrite; it lives in the engine repository, and this app does
not change that pin.

Nix is installed by the pinned `cachix/install-nix-action` revision, which
installs Nix 2.36.0. That fetcher runs Git for Git inputs, so the same rewrites
and `GIT_SSH_COMMAND` apply. Nix's own access token from the install action is
used only by Nix's GitHub archive fetcher for rate limits; Nix does not pass it
to Git, so the Git inputs are fetched over anonymous HTTPS. No token or key is
written into a URL or a log.

If the transports were changed in the repository instead, the required edits
would be: the three SSH URLs in `flake.nix` (`octet`, `mnemeCore`, and the
`ratsSrc` fetch), a regenerated `flake.lock`, the eleven `mneme-core` entries in
`Cargo.toml` and their `Cargo.lock` sources, and `CORE_REPO_URL` in
`scripts/verify-core-dependency.mjs`, which currently requires the exact SSH
spelling. `ratsSrc` must remain SSH while Rats is private, and the engine's
`bounded-exec` Cargo pin is outside this repository. The runner-local rewrite
covers both for a hosted run and avoids touching those pins.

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
