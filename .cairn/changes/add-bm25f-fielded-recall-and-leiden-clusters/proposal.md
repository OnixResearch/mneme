# Why

Retrieval & graph audit (`theory-retrieval`) diagnosed two self-inflicted quality bottlenecks already visible in Mneme's own code and benchmarks:

1. **Flat lexical concatenation & `LEXICAL_B = 0.25` workaround (`mneme-core/crates/mneme-recall/src/engine.rs:1578-1581`, `lookup.rs:227-455`):** `engine.rs:1578` explicitly notes that `LEXICAL_B` was lowered to `0.25` because short `path-hint` pseudo-docs (`lookup.rs:338-411`) competed with full notes — splitting one source into two competing documents (burning two `max_items` slots and skewing corpus $N$/`avdl`). Mneme's own benchmark table (`mneme/docs/benchmarks.md:265-275`) measures the penalty: `mneme-lexical` (`b=0.25`) trails `bm25-mneme-terms` (`b=0.75`) by `-0.010` (LongMemEval_S), `-0.016` (REALTALK), `-0.025` (TMD), and `-0.042` (MemBench). Meanwhile `lookup.rs:797-804` ignores headings and `#136` camelCase code symbols, and `beir.rs:159` collapses `(title, text)`.
2. **Brittle connected-components clustering in `#108` Cluster Graph Explorer (`mneme/crates/mneme-desktop/src/model/cluster.rs:56-65, 1236-1348`):** Default `ClusterGrouping::Component` uses plain Union-Find with identical weight `1` for `Proposed` and `Accepted` edges (`1283-1289`). A single unreviewed `Proposed` `lexically_similar` edge collapses distinct topics into one giant component (`cluster_count == 1`).

**Research Basis:** S. Robertson, H. Zaragoza, & M. Taylor, *Simple BM25 Extension to Multiple Weighted Fields* (CIKM 2004); N. Craswell et al. (SIGIR 2005); V. A. Traag, L. Waltman, & N. J. van Eck, *From Louvain to Leiden: guaranteeing well-connected communities* (Scientific Reports 9, 5233, 2019).

# What Changes

- Upgrade `mneme-recall` to versioned `mneme-lexical-bm25f-v3` with 4 typed fields (`TitleOrLabel`, `HeadingOrSymbol`, `BodyOrValue`, `Metadata`), merging `source.path-hint` into its owning `source:{id}:{rev}` candidate, adding deterministic camelCase/snake_case sub-tokenization for `#136` code symbols, and wiring BEIR's `(title, text)` directly into `TitleOrLabel`/`BodyOrValue`.
- Add `ClusterGrouping::Community` in `mneme-desktop/src/model/leiden.rs` implementing deterministic Constant-Potts-Model (CPM) Leiden community detection with guaranteed internally-connected communities and epistemic edge weights (`Accepted = 1.0`, `Proposed = 0.0` in `AllActive` so proposed bridges never merge accepted communities!).
