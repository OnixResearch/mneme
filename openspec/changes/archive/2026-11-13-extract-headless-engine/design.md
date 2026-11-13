# Headless engine ownership

## Boundary

The engine owns `mneme-kernel`, `mneme-core`, `mneme-store`, `mneme-memory`,
`mneme-consolidation`, `mneme-prolog`, `mneme-retention`, `mneme-doc`,
`mneme-datalog`, `mneme-recall` and `mneme-api`. This includes storage and
effectful headless services; only `mneme-kernel` is dependency-free `no_std`.
Calling the whole repository a pure/no_std core would be incorrect.

Mneme retains `mneme-desktop`, `mneme-cli` and `mneme-eval`. The evaluation
harness depends on the desktop and exercises the real CLI/MCP/application
contract. Moving it into the engine would create a dependency cycle or require
an unrelated harness redesign. Product fixtures and specifications remain with
that application acceptance contract.

## History and source custody

Source: `OnixResearch/mneme` at
`b77325d65aa2904f45234d1d9029081988a9b981`. A fresh `--no-local` clone was
filtered by path, retaining the eleven crate directories, `proofs/kernel`,
the proof verifier and build/tooling inputs. Filtering retained 75 commits;
all 128 files under the crate and proof trees were identical in blob identity,
mode and path before standalone build adaptation. Filtering rewrites commit
IDs; it preserves relevant history, not the original commit identities.

The verified standalone revision is
`9056ed23267c132d349f54a937ffefad6b327265`, published privately with Nix source
hash `sha256-V156FhXOP6T4jiJevsYLjaMzIwO1qr0QZyk8sWhGfsI=`. Its independent
checks pass 616 Rust tests, strict Octet with zero findings, all-lint with the
same 1,228 engine identities, and 128 kernel theorems over 47 functions.

The root Cargo/Nix/justfile configuration is adapted for an independent
eleven-library workspace. No runtime logic or Lean theorem is intentionally
changed. The source has no root license grant; the extracted repository stays
private and does not invent redistribution rights.

## One compiled engine revision

Cargo and Nix must select one exact engine commit. Normal consumers fetch the
private repository with their own credentials; neither a sibling checkout nor
an ignored mutable source symlink is the authority. Nix resolves authenticated
private source before sandbox builds and vendors that exact source without
placing SSH credentials in derivations. Local backend directories are removed
after the extracted source is preserved and independently verified.

## Verification ownership

The engine retains all eleven crates' tests, strict Octet, the complete lint
catalog with its reviewed baseline, and the original kernel proof gate. Each
repository owns the lint findings for its workspace; relocating source does
not justify accepting a new lint family. The proof gate continues to regenerate
the translation, compare exact bytes, build every inventoried theorem and
audit axioms with the existing pinned tools.

Mneme's completion controller verifies the exact engine dependency and runs
its engine checks and proof gate as well as all remaining application checks.
Proof execution needs a writable source/cache context; immutable Nix-store
sources must not be modified, and successful evidence from another revision
must not be substituted. Application acceptance and a real CLI/MCP smoke
provide the cross-repository behavior check. A library build alone does not.

## Verified cutover

The consumer pins engine revision `9056ed23267c132d349f54a937ffefad6b327265`
in Cargo and Nix. Its regenerated all-lint baseline contains exactly the
original 1,099 application identities; together with 1,228 engine identities,
the split preserves the original 2,327. Both strict lint profiles are clean.
The engine passes 616 Rust tests; the application passes 269 Rust tests and all
227 acceptance cases across nineteen product capabilities. Both repositories'
x86_64-linux Nix checks passed, including the real application package.

The default proof helper was exercised without a sibling checkout or prepared
Lake cache. It copied and hash-checked the locked engine source, fetched the
manifest-pinned dependencies and passed all 128 theorems over 47 functions
with an identical translation and only the allowed standard axioms. A clean
checkout at exactly that revision may optionally supply its `.lake` cache;
it is not an implicit dependency or a replacement proof subject.

The packaged CLI reopened a pre-extraction synthetic workspace and reproduced
its preview and image bytes exactly. Real MCP returned the same image and
refused cross-scope access. The wrapped desktop rendered both themes outside
the development shell. Runtime APIs, source/test/proof bytes and data formats
were not changed. Other platforms and native screen-reader behavior were not
verified by this extraction.
