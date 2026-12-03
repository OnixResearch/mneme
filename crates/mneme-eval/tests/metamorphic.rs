//! Oracle-free metamorphic and Ternary Logic Partitioning (TLP) verification tests
//! plus negative fault-injection self-tests.

const MIN_TOTAL_SEEDS: u64 = 100;
const FAULT_SELF_TEST_SEEDS: u64 = 2;

#[test]
fn mr1_recall_foreign_scope_non_interference() -> Result<(), String> {
    let report = mneme_eval::suites::metamorphic::recall::verify_foreign_scope_non_interference(
        mneme_eval::suites::metamorphic::budgets::DEFAULT_RECALL_NONINTERFERENCE_SEEDS,
        mneme_eval::suites::metamorphic::FaultInjection::None,
    )?;
    assert_eq!(
        report.seeds_run,
        mneme_eval::suites::metamorphic::budgets::DEFAULT_RECALL_NONINTERFERENCE_SEEDS
    );
    Ok(())
}

#[test]
fn mr2_recall_commit_order_commutation() -> Result<(), String> {
    let report = mneme_eval::suites::metamorphic::recall::verify_commit_order_commutation(
        mneme_eval::suites::metamorphic::budgets::DEFAULT_RECALL_COMMUTATION_SEEDS,
        mneme_eval::suites::metamorphic::FaultInjection::None,
    )?;
    assert_eq!(
        report.seeds_run,
        mneme_eval::suites::metamorphic::budgets::DEFAULT_RECALL_COMMUTATION_SEEDS
    );
    Ok(())
}

#[test]
fn mr3_recall_monotonic_boost_and_retraction() -> Result<(), String> {
    let report = mneme_eval::suites::metamorphic::recall::verify_monotonic_boost_and_retraction(
        mneme_eval::suites::metamorphic::budgets::DEFAULT_RECALL_MONOTONIC_SEEDS,
        mneme_eval::suites::metamorphic::FaultInjection::None,
    )?;
    assert_eq!(
        report.seeds_run,
        mneme_eval::suites::metamorphic::budgets::DEFAULT_RECALL_MONOTONIC_SEEDS
    );
    Ok(())
}

#[test]
fn mr4_datalog_permutation_and_alpha_renaming() -> Result<(), String> {
    let report = mneme_eval::suites::metamorphic::datalog::verify_permutation_and_alpha_renaming(
        mneme_eval::suites::metamorphic::budgets::DEFAULT_DATALOG_PERMUTATION_SEEDS,
        mneme_eval::suites::metamorphic::FaultInjection::None,
    )?;
    assert_eq!(
        report.seeds_run,
        mneme_eval::suites::metamorphic::budgets::DEFAULT_DATALOG_PERMUTATION_SEEDS
    );
    Ok(())
}

#[test]
fn mr5_datalog_ternary_logic_partitioning() -> Result<(), String> {
    let report = mneme_eval::suites::metamorphic::datalog::verify_ternary_logic_partitioning(
        mneme_eval::suites::metamorphic::budgets::DEFAULT_DATALOG_TLP_SEEDS,
        mneme_eval::suites::metamorphic::FaultInjection::None,
    )?;
    assert_eq!(
        report.seeds_run,
        mneme_eval::suites::metamorphic::budgets::DEFAULT_DATALOG_TLP_SEEDS
    );
    Ok(())
}

#[test]
fn mr6_datalog_federation_sharding_invariance() -> Result<(), String> {
    let report = mneme_eval::suites::metamorphic::datalog::verify_federation_sharding_invariance(
        mneme_eval::suites::metamorphic::budgets::DEFAULT_DATALOG_FEDERATION_SEEDS,
        mneme_eval::suites::metamorphic::FaultInjection::None,
    )?;
    assert_eq!(
        report.seeds_run,
        mneme_eval::suites::metamorphic::budgets::DEFAULT_DATALOG_FEDERATION_SEEDS
    );
    Ok(())
}

#[test]
fn mr7_code_index_incremental_full_confluence() -> Result<(), String> {
    let report = mneme_eval::suites::metamorphic::codeindex::verify_incremental_full_confluence(
        mneme_eval::suites::metamorphic::budgets::DEFAULT_CODE_INCREMENTAL_SEEDS,
        mneme_eval::suites::metamorphic::FaultInjection::None,
    )?;
    assert_eq!(
        report.seeds_run,
        mneme_eval::suites::metamorphic::budgets::DEFAULT_CODE_INCREMENTAL_SEEDS
    );
    Ok(())
}

#[test]
fn mr8_code_index_trivia_invariance() -> Result<(), String> {
    let report = mneme_eval::suites::metamorphic::codeindex::verify_trivia_invariance(
        mneme_eval::suites::metamorphic::budgets::DEFAULT_CODE_TRIVIA_SEEDS,
        mneme_eval::suites::metamorphic::FaultInjection::None,
    )?;
    assert_eq!(
        report.seeds_run,
        mneme_eval::suites::metamorphic::budgets::DEFAULT_CODE_TRIVIA_SEEDS
    );
    Ok(())
}

#[test]
fn seed_budget_exceeds_hundred_workspaces() {
    let total = mneme_eval::suites::metamorphic::budgets::DEFAULT_RECALL_NONINTERFERENCE_SEEDS
        + mneme_eval::suites::metamorphic::budgets::DEFAULT_RECALL_COMMUTATION_SEEDS
        + mneme_eval::suites::metamorphic::budgets::DEFAULT_RECALL_MONOTONIC_SEEDS
        + mneme_eval::suites::metamorphic::budgets::DEFAULT_DATALOG_PERMUTATION_SEEDS
        + mneme_eval::suites::metamorphic::budgets::DEFAULT_DATALOG_TLP_SEEDS
        + mneme_eval::suites::metamorphic::budgets::DEFAULT_DATALOG_FEDERATION_SEEDS
        + mneme_eval::suites::metamorphic::budgets::DEFAULT_CODE_INCREMENTAL_SEEDS
        + mneme_eval::suites::metamorphic::budgets::DEFAULT_CODE_TRIVIA_SEEDS;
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
    let outcome = mneme_eval::suites::metamorphic::recall::verify_foreign_scope_non_interference(
        FAULT_SELF_TEST_SEEDS,
        mneme_eval::suites::metamorphic::FaultInjection::ScopeFilterLeak,
    );
    assert_fault_caught(outcome, "MR1");
}

#[test]
fn fault_injection_catches_batch_drop_commutation_defect() {
    let outcome = mneme_eval::suites::metamorphic::recall::verify_commit_order_commutation(
        FAULT_SELF_TEST_SEEDS,
        mneme_eval::suites::metamorphic::FaultInjection::BatchDrop,
    );
    assert_fault_caught(outcome, "MR2");
}

#[test]
fn fault_injection_catches_recall_tombstone_bypass() {
    let outcome = mneme_eval::suites::metamorphic::recall::verify_monotonic_boost_and_retraction(
        FAULT_SELF_TEST_SEEDS,
        mneme_eval::suites::metamorphic::FaultInjection::TombstoneBypass,
    );
    assert_fault_caught(outcome, "MR3");
}

#[test]
fn fault_injection_catches_freejoin_column_order_swap() {
    let outcome = mneme_eval::suites::metamorphic::datalog::verify_permutation_and_alpha_renaming(
        FAULT_SELF_TEST_SEEDS,
        mneme_eval::suites::metamorphic::FaultInjection::JoinColumnSwap,
    );
    assert_fault_caught(outcome, "MR4");
}

#[test]
fn fault_injection_catches_tlp_boundary_drop() {
    let outcome = mneme_eval::suites::metamorphic::datalog::verify_ternary_logic_partitioning(
        FAULT_SELF_TEST_SEEDS,
        mneme_eval::suites::metamorphic::FaultInjection::TlpBoundaryDrop,
    );
    assert_fault_caught(outcome, "MR5");
}

#[test]
fn fault_injection_catches_federation_shard_drop() {
    let outcome = mneme_eval::suites::metamorphic::datalog::verify_federation_sharding_invariance(
        FAULT_SELF_TEST_SEEDS,
        mneme_eval::suites::metamorphic::FaultInjection::FederationShardDrop,
    );
    assert_fault_caught(outcome, "MR6");
}

#[test]
fn fault_injection_catches_code_index_tombstone_defect() {
    let outcome = mneme_eval::suites::metamorphic::codeindex::verify_incremental_full_confluence(
        FAULT_SELF_TEST_SEEDS,
        mneme_eval::suites::metamorphic::FaultInjection::TombstoneBypass,
    );
    assert_fault_caught(outcome, "MR7");
}

#[test]
fn fault_injection_catches_code_index_call_graph_loss() {
    let outcome = mneme_eval::suites::metamorphic::codeindex::verify_trivia_invariance(
        FAULT_SELF_TEST_SEEDS,
        mneme_eval::suites::metamorphic::FaultInjection::BatchDrop,
    );
    assert_fault_caught(outcome, "MR8");
}
