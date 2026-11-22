//! Capture quality and product lifecycle evaluation over production vaults.
//!
//! Visible originals, private independent truth, operator-selected adapters,
//! frozen thresholds and observed attempts have different types. A worker is
//! never given the corpus manifest, truth, queries or correction targets.

mod corpus;
mod fixtures;
mod generate;
mod lifecycle;
mod product;
mod protocol;
mod runner;
mod schema;
mod scoring;

pub use fixtures::acceptance;
pub use generate::write_controls;
pub use lifecycle::{run_child, run_suites, worker};
pub use protocol::{Decision, decide, freeze};
pub use runner::{RunOptions, run};
pub use schema::*;

const VERSION: u32 = 1;
const SCORER: &str = "mneme.capture-scorer/3; Unicode lowercase whitespace words with ASCII edge punctuation trimmed except edge _- and a leading .; CER over the same normalized words joined by single spaces; one-row Levenshtein; nonoverlapping contiguous target occurrence misses; one-to-one location matching by overlap, then finer expected regions/stroke sets located by the smallest strictly larger recognized unit covering the overlap threshold of them (never time intervals); located-output precision over distinct recognized units and expected-region recall; region overlap mean over one-to-one pairs only; page-first inversion reading order over authored orders only; per-region whitespace-folded formula CER, against the closest part of a containing unit; finer correction targets corrected as the closest same-length token run inside their unit; plain-word truth queries, held when every lowercase word is a substring of the lowercase recognized text as production search matches, an unheld query a quality miss whose returned recall is still checked but whose finding, locating and selecting are not product checks";

fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}
