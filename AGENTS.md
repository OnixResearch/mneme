# Working on Mneme

Mneme is a Rust workspace in `crates/` with OpenSpec product specifications in
`openspec/`. The headless engine (backend libraries and kernel proofs) lives in
[OnixResearch/mneme-core](https://github.com/OnixResearch/mneme-core); this
repository consumes one exact engine revision, moved only with
`just pin-core <rev>`. [`docs/plan.json`](docs/plan.json) records the planned
changes and their status. Enter `nix develop`, then run `just check`.
