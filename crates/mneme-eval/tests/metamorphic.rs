//! Oracle-free metamorphic and Ternary Logic Partitioning (TLP) verification tests
//! plus negative fault-injection self-tests.

use mneme_eval::suites::metamorphic::{
    DEFAULT_CODE_INCREMENTAL_SEEDS, DEFAULT_CODE_TRIVIA_SEEDS, DEFAULT_DATALOG_FEDERATION_SEEDS,
    DEFAULT_DATALOG_PERMUTATION_SEEDS, DEFAULT_DATALOG_TLP_SEEDS, DEFAULT_RECALL_COMMUTATION_SEEDS,
    DEFAULT_RECALL_MONOTONIC_SEEDS, DEFAULT_RECALL_NONINTERFERENCE_SEEDS, FaultInjection,
    codeindex, datalog, recall,
};

const MIN_TOTAL_SEEDS: u64 = 100;
const FAULT_SELF_TEST_SEEDS: u64 = 2;

#[test]
fn mr1_recall_foreign_scope_non_interference() -> Result<(), String> {
    let report = recall::verify_foreign_scope_non_interference(
        DEFAULT_RECALL_NONINTERFERENCE_SEEDS,
        FaultInjection::None,
    )?;
    assert_eq!(report.seeds_run, DEFAULT_RECALL_NONINTERFERENCE_SEEDS);
    Ok(())
}

#[test]
fn mr2_recall_commit_order_commutation() -> Result<(), String> {
    let report = recall::verify_commit_order_commutation(
        DEFAULT_RECALL_COMMUTATION_SEEDS,
        FaultInjection::None,
    )?;
    assert_eq!(report.seeds_run, DEFAULT_RECALL_COMMUTATION_SEEDS);
    Ok(())
}

#[test]
fn mr3_recall_monotonic_boost_and_retraction() -> Result<(), String> {
    let report = recall::verify_monotonic_boost_and_retraction(
        DEFAULT_RECALL_MONOTONIC_SEEDS,
        FaultInjection::None,
    )?;
    assert_eq!(report.seeds_run, DEFAULT_RECALL_MONOTONIC_SEEDS);
    Ok(())
}

#[test]
fn mr4_datalog_permutation_and_alpha_renaming() -> Result<(), String> {
    let report = datalog::verify_permutation_and_alpha_renaming(
        DEFAULT_DATALOG_PERMUTATION_SEEDS,
        FaultInjection::None,
    )?;
    assert_eq!(report.seeds_run, DEFAULT_DATALOG_PERMUTATION_SEEDS);
    Ok(())
}

#[test]
fn mr5_datalog_ternary_logic_partitioning() -> Result<(), String> {
    let report = datalog::verify_ternary_logic_partitioning(
        DEFAULT_DATALOG_TLP_SEEDS,
        FaultInjection::None,
    )?;
    assert_eq!(report.seeds_run, DEFAULT_DATALOG_TLP_SEEDS);
    Ok(())
}

#[test]
fn mr6_datalog_federation_sharding_invariance() -> Result<(), String> {
    let report = datalog::verify_federation_sharding_invariance(
        DEFAULT_DATALOG_FEDERATION_SEEDS,
        FaultInjection::None,
    )?;
    assert_eq!(report.seeds_run, DEFAULT_DATALOG_FEDERATION_SEEDS);
    Ok(())
}

#[test]
fn mr7_code_index_incremental_full_confluence() -> Result<(), String> {
    let report = codeindex::verify_incremental_full_confluence(
        DEFAULT_CODE_INCREMENTAL_SEEDS,
        FaultInjection::None,
    )?;
    assert_eq!(report.seeds_run, DEFAULT_CODE_INCREMENTAL_SEEDS);
    Ok(())
}

#[test]
fn mr8_code_index_trivia_invariance() -> Result<(), String> {
    let report =
        codeindex::verify_trivia_invariance(DEFAULT_CODE_TRIVIA_SEEDS, FaultInjection::None)?;
    assert_eq!(report.seeds_run, DEFAULT_CODE_TRIVIA_SEEDS);
    Ok(())
}

#[test]
fn seed_budget_exceeds_hundred_workspaces() {
    let total = DEFAULT_RECALL_NONINTERFERENCE_SEEDS
        + DEFAULT_RECALL_COMMUTATION_SEEDS
        + DEFAULT_RECALL_MONOTONIC_SEEDS
        + DEFAULT_DATALOG_PERMUTATION_SEEDS
        + DEFAULT_DATALOG_TLP_SEEDS
        + DEFAULT_DATALOG_FEDERATION_SEEDS
        + DEFAULT_CODE_INCREMENTAL_SEEDS
        + DEFAULT_CODE_TRIVIA_SEEDS;
    assert!(
        total >= MIN_TOTAL_SEEDS,
        "total metamorphic seed budget {total} must be >= {MIN_TOTAL_SEEDS}"
    );
}

fn assert_fault_caught(
    outcome: Result<mneme_eval::suites::metamorphic::RelationReport, String>,
    expected_prefix: &str,
) {
    assert!(
        outcome.is_err(),
        "expected fault to trigger {expected_prefix} violation, but passed: {outcome:?}"
    );
    if let Err(message) = outcome {
        assert!(
            message.contains(expected_prefix),
            "expected {expected_prefix} violation error, got: {message}"
        );
    }
}

#[test]
fn fault_injection_catches_scope_filter_leak() {
    let outcome = recall::verify_foreign_scope_non_interference(
        FAULT_SELF_TEST_SEEDS,
        FaultInjection::ScopeFilterLeak,
    );
    assert_fault_caught(outcome, "MR1");
}

#[test]
fn fault_injection_catches_batch_drop_commutation_defect() {
    let outcome =
        recall::verify_commit_order_commutation(FAULT_SELF_TEST_SEEDS, FaultInjection::BatchDrop);
    assert_fault_caught(outcome, "MR2");
}

#[test]
fn fault_injection_catches_recall_tombstone_bypass() {
    let outcome = recall::verify_monotonic_boost_and_retraction(
        FAULT_SELF_TEST_SEEDS,
        FaultInjection::TombstoneBypass,
    );
    assert_fault_caught(outcome, "MR3");
}

#[test]
fn fault_injection_catches_freejoin_column_order_swap() {
    let outcome = datalog::verify_permutation_and_alpha_renaming(
        FAULT_SELF_TEST_SEEDS,
        FaultInjection::JoinColumnSwap,
    );
    assert_fault_caught(outcome, "MR4");
}

#[test]
fn fault_injection_catches_tlp_boundary_drop() {
    let outcome = datalog::verify_ternary_logic_partitioning(
        FAULT_SELF_TEST_SEEDS,
        FaultInjection::TlpBoundaryDrop,
    );
    assert_fault_caught(outcome, "MR5");
}

#[test]
fn fault_injection_catches_federation_shard_drop() {
    let outcome = datalog::verify_federation_sharding_invariance(
        FAULT_SELF_TEST_SEEDS,
        FaultInjection::FederationShardDrop,
    );
    assert_fault_caught(outcome, "MR6");
}

#[test]
fn fault_injection_catches_code_index_tombstone_defect() {
    let outcome = codeindex::verify_incremental_full_confluence(
        FAULT_SELF_TEST_SEEDS,
        FaultInjection::TombstoneBypass,
    );
    assert_fault_caught(outcome, "MR7");
}

#[test]
fn fault_injection_catches_code_index_call_graph_loss() {
    let outcome =
        codeindex::verify_trivia_invariance(FAULT_SELF_TEST_SEEDS, FaultInjection::BatchDrop);
    assert_fault_caught(outcome, "MR8");
}
