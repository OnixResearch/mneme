//! Default seed budget per metamorphic relation.
//!
//! The budgets are the suite's calibration contract: the combined run exceeds
//! 100 seeded workspaces while completing well under the 15-second verification
//! budget. They are re-exported from the parent module so the registered suite
//! paths stay stable.

pub const DEFAULT_RECALL_NONINTERFERENCE_SEEDS: u64 = 20;
pub const DEFAULT_RECALL_COMMUTATION_SEEDS: u64 = 16;
pub const DEFAULT_RECALL_MONOTONIC_SEEDS: u64 = 16;
pub const DEFAULT_DATALOG_PERMUTATION_SEEDS: u64 = 20;
pub const DEFAULT_DATALOG_TLP_SEEDS: u64 = 20;
pub const DEFAULT_DATALOG_FEDERATION_SEEDS: u64 = 12;
pub const DEFAULT_CODE_INCREMENTAL_SEEDS: u64 = 6;
pub const DEFAULT_CODE_TRIVIA_SEEDS: u64 = 6;
