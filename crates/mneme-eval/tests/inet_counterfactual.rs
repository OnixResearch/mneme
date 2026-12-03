//! Lafont strong-confluence verification, consumer supersession admission, and
//! pre-registered `#5` counterfactual provenance benchmark gate tests.
#![allow(unknown_lints, no_unwrap)] // test assertions panic on failure
#![allow(clippy::expect_used)]

#[test]
fn lafont_1000_schedule_strong_confluence_preserves_normal_form_and_fuel() {
    let dag = mneme_eval::inet::counterfactual::deterministic_provenance_dag(
        mneme_eval::inet::counterfactual::DagShape {
            node_count: 48,
            source_count: 12,
        },
        0x1a0f_0001_2026,
    )
    .expect("dag");
    let batch = mneme_eval::inet::counterfactual::deterministic_batch(
        12,
        mneme_eval::inet::counterfactual::BatchShape {
            scenario_count: 16,
            retractions_per_scenario: 2,
        },
        0x1a0f_0002_2026,
    )
    .expect("batch");
    let report = mneme_eval::inet::counterfactual::verify_lafont_confluence(
        &dag,
        &batch,
        mneme_eval::inet::counterfactual::ArenaConfig::standard(),
        1_000,
    )
    .expect("1000-schedule Lafont confluence");
    assert_eq!(report.schedules_tested, 1_000);
    assert_eq!(report.parity_mismatches, 0);
    assert!(report.interaction_fuel > 0);
    assert!(!report.normal_form_digest.is_empty());
    eprintln!(
        "Lafont confluence verified: schedules={}, K={}, fuel={}, digest={}",
        report.schedules_tested,
        report.scenario_count,
        report.interaction_fuel,
        &report.normal_form_digest[..16]
    );
}

#[test]
fn counterfactual_inet_matches_memoized_dag_on_500_node_dag_across_k_16_64_256() {
    let dag = mneme_eval::inet::counterfactual::deterministic_provenance_dag(
        mneme_eval::inet::counterfactual::DagShape {
            node_count: 500,
            source_count: 64,
        },
        0x05_c0de_2026,
    )
    .expect("500-node dag");
    let config = mneme_eval::inet::counterfactual::ArenaConfig::standard();
    for scenario_count in [16_u32, 64_u32, 256_u32] {
        let batch = mneme_eval::inet::counterfactual::deterministic_batch(
            64,
            mneme_eval::inet::counterfactual::BatchShape {
                scenario_count,
                retractions_per_scenario: 2,
            },
            0x05_ba7c_0000_u64.saturating_add(u64::from(scenario_count)),
        )
        .expect("batch");
        let oracle =
            mneme_eval::inet::counterfactual::evaluate_dag_oracle(&dag, &batch).expect("oracle");
        let memoized = mneme_eval::inet::counterfactual::evaluate_dag_memoized(&dag, &batch)
            .expect("memoized dag");
        let inet = mneme_eval::inet::counterfactual::evaluate_net(
            &dag,
            &batch,
            config,
            mneme_eval::inet::counterfactual::SchedulePolicy::Lifo,
        )
        .expect("inet counterfactual");
        assert_eq!(memoized, oracle);
        assert_eq!(inet.results, oracle);
        assert!(inet.interaction_fuel > 0);
    }
}

#[test]
fn counterfactual_admission_preserves_snapshot_schema_authorization_and_erasure_supersession() {
    let dag = mneme_eval::inet::counterfactual::deterministic_provenance_dag(
        mneme_eval::inet::counterfactual::DagShape {
            node_count: 16,
            source_count: 4,
        },
        7,
    )
    .expect("dag");
    let batch = mneme_eval::inet::counterfactual::deterministic_batch(
        4,
        mneme_eval::inet::counterfactual::BatchShape {
            scenario_count: 4,
            retractions_per_scenario: 1,
        },
        9,
    )
    .expect("batch");
    let eval = mneme_eval::inet::counterfactual::evaluate_net(
        &dag,
        &batch,
        mneme_eval::inet::counterfactual::ArenaConfig::standard(),
        mneme_eval::inet::counterfactual::SchedulePolicy::Lifo,
    )
    .expect("eval");

    let base = mneme_eval::inet::consumer::request::Bindings {
        snapshot: mneme_eval::inet::consumer::request::SnapshotBinding {
            workspace: "ws-alpha".to_owned(),
            revision: "rev-1".to_owned(),
        },
        schema: mneme_eval::inet::consumer::request::SchemaBinding::current(),
        authorization: mneme_eval::inet::consumer::request::AuthorizationBinding {
            principal: "agent".to_owned(),
            scopes: vec!["project:cedar".to_owned()],
        },
        erasure: mneme_eval::inet::consumer::request::ErasureBinding {
            eligibility_generation: 3,
        },
    };

    // Current bindings admit cleanly.
    let admitted = mneme_eval::inet::counterfactual::admit_batch(&base, &base, eval.clone())
        .expect("admitted");
    assert_eq!(admitted.snapshot_revision, "rev-1");
    assert_eq!(admitted.eligibility_generation, 3);

    // Every supersession axis refuses in declared order.
    let mut superseded_all = base.clone();
    superseded_all.snapshot.revision = "rev-2".to_owned();
    superseded_all.schema.features = "features/v2".to_owned();
    superseded_all.authorization.scopes = vec!["project:other".to_owned()];
    superseded_all.erasure.eligibility_generation = 4;
    let err = mneme_eval::inet::counterfactual::admit_batch(&base, &superseded_all, eval.clone())
        .expect_err("must refuse superseded");
    assert_eq!(
        err,
        mneme_eval::inet::consumer::decision::Refusal::Superseded(vec![
            mneme_eval::inet::consumer::decision::Supersession::Snapshot,
            mneme_eval::inet::consumer::decision::Supersession::Schema,
            mneme_eval::inet::consumer::decision::Supersession::Authorization,
            mneme_eval::inet::consumer::decision::Supersession::Erasure,
        ])
    );

    // Foreign workspace refuses.
    let mut foreign = base.clone();
    foreign.snapshot.workspace = "ws-beta".to_owned();
    let foreign_err = mneme_eval::inet::counterfactual::admit_batch(&base, &foreign, eval)
        .expect_err("must refuse foreign workspace");
    assert_eq!(
        foreign_err,
        mneme_eval::inet::consumer::decision::Refusal::ForeignWorkspace
    );
}

#[test]
fn counterfactual_benchmark_gate_reports_honest_500_node_measurements() {
    let report = mneme_eval::inet::counterfactual::run_benchmark_gate(
        mneme_eval::inet::counterfactual::DagShape {
            node_count: 500,
            source_count: 64,
        },
        &[16, 64, 256],
        5,
    )
    .expect("benchmark gate");
    assert_eq!(report.points.len(), 3);
    for point in &report.points {
        assert_eq!(point.parity_mismatches, 0);
        eprintln!(
            "GATE5_ROW node_count={} K={} dag_median_us={} inet_median_us={} speedup={:.4}x fuel={} peak_nodes={} passes={}",
            point.node_count,
            point.scenario_count,
            point.dag_median_us,
            point.inet_median_us,
            point.speedup,
            point.interaction_fuel,
            point.peak_live_nodes,
            point.passes_gate
        );
    }
    eprintln!("GATE5_VERDICT={:?}", report.verdict);
}
