//! Machine-readable and human report gates, metrics, budgets, and latency.

use std::path::Path;

use crate::HarnessError;
use crate::fixture::{Case, ResolvedFixture};
use crate::report::{
    BudgetUsage, CapabilityOutcome, CaseOutcome, GateResult, LatencySummary, QualityMetric,
    REPORT_FORMAT, REPORT_VERSION, Report, Status, SuiteOutcome, Totals,
};
use crate::suites::{finish, load_cases};

fn failed_report() -> Report {
    let cases = vec![CaseOutcome::failed(
        "reader-answer",
        "reader answered WAL; expected SQLite",
    )];
    let suite = SuiteOutcome::from_cases("evaluation/harness", "memory-evaluation", cases);
    let totals = Totals {
        failed: 1,
        ..Totals::default()
    };
    let capability = CapabilityOutcome {
        capability: "memory-evaluation".to_owned(),
        change: "add-memory-evaluation".to_owned(),
        status: Status::Failed,
        suites: vec!["evaluation/harness".to_owned()],
        detail: Some("suite evaluation/harness is failed".to_owned()),
    };
    Report {
        format: REPORT_FORMAT.to_owned(),
        version: REPORT_VERSION,
        fixture_schema_version: 1,
        generated_at: None,
        capabilities: vec![capability.clone()],
        suites: vec![suite],
        totals,
        satisfied: false,
        reasons: vec!["memory-evaluation: failed".to_owned()],
        correctness_gates: vec![GateResult {
            name: "capability:memory-evaluation".to_owned(),
            status: Status::Failed,
            detail: capability.detail,
        }],
        quality_metrics: Vec::new(),
        budgets: Vec::new(),
        latency: Vec::new(),
    }
}

fn incomplete_report() -> Report {
    Report {
        format: REPORT_FORMAT.to_owned(),
        version: REPORT_VERSION,
        fixture_schema_version: 1,
        generated_at: None,
        capabilities: vec![CapabilityOutcome {
            capability: "memory-evaluation".to_owned(),
            change: "add-memory-evaluation".to_owned(),
            status: Status::Unimplemented,
            suites: vec!["evaluation/reporting".to_owned()],
            detail: Some("suite evaluation/reporting is unimplemented".to_owned()),
        }],
        suites: vec![SuiteOutcome::unimplemented(
            "evaluation/reporting",
            "memory-evaluation",
            "no implemented runner",
        )],
        totals: Totals::default(),
        satisfied: false,
        reasons: vec!["memory-evaluation: unimplemented".to_owned()],
        correctness_gates: vec![GateResult {
            name: "capability:memory-evaluation".to_owned(),
            status: Status::Unimplemented,
            detail: Some("suite evaluation/reporting is unimplemented".to_owned()),
        }],
        quality_metrics: Vec::new(),
        budgets: Vec::new(),
        latency: Vec::new(),
    }
}

fn passing_report() -> Report {
    let suite = SuiteOutcome::from_cases(
        "evaluation/reporting",
        "memory-evaluation",
        vec![CaseOutcome::passed("gate")],
    );
    Report {
        format: REPORT_FORMAT.to_owned(),
        version: REPORT_VERSION,
        fixture_schema_version: 1,
        generated_at: None,
        capabilities: vec![CapabilityOutcome {
            capability: "memory-evaluation".to_owned(),
            change: "add-memory-evaluation".to_owned(),
            status: Status::Passed,
            suites: vec!["evaluation/reporting".to_owned()],
            detail: None,
        }],
        suites: vec![suite],
        totals: Totals {
            passed: 1,
            ..Totals::default()
        },
        satisfied: true,
        reasons: Vec::new(),
        correctness_gates: vec![GateResult {
            name: "capability:memory-evaluation".to_owned(),
            status: Status::Passed,
            detail: None,
        }],
        quality_metrics: Vec::new(),
        budgets: Vec::new(),
        latency: Vec::new(),
    }
}

fn run_case(case: &Case) -> Result<(), String> {
    match case.expect.as_str() {
        "machine-and-human-report-retain-gates-failures-metrics" => {
            let report = failed_report().with_metrics(
                vec![QualityMetric {
                    name: "recall-at-k".to_owned(),
                    value: 0.75,
                    unit: "ratio".to_owned(),
                    samples: 4,
                }],
                vec![
                    BudgetUsage {
                        name: "context".to_owned(),
                        used: 2048,
                        limit: 4096,
                        unit: "bytes".to_owned(),
                    },
                    BudgetUsage {
                        name: "cost".to_owned(),
                        used: 1200,
                        limit: 2000,
                        unit: "micro-usd".to_owned(),
                    },
                ],
                vec![LatencySummary::from_samples("read", &[10, 20, 30, 40])],
            );
            let json = serde_json::to_value(&report).map_err(|error| error.to_string())?;
            if json["satisfied"] != false
                || json["quality_metrics"][0]["value"] != 0.75
                || json["budgets"][0]["used"] != 2048
                || json["budgets"][1]["used"] != 1200
                || json["budgets"][1]["unit"] != "micro-usd"
                || json["latency"][0]["samples"] != 4
                || json["latency"][0]["p50_ms"] != 20
                || json["latency"][0]["p95_ms"] != 40
            {
                return Err(format!("machine report lost observations: {json}"));
            }
            if !json["correctness_gates"].as_array().is_some_and(|gates| {
                gates.iter().any(|gate| {
                    gate["name"] == "capability:memory-evaluation" && gate["status"] == "failed"
                })
            }) {
                return Err("machine report lost the failed correctness gate".to_owned());
            }
            if !json["suites"][0]["cases"][0]["detail"]
                .as_str()
                .is_some_and(|detail| detail.contains("expected SQLite"))
            {
                return Err("machine report lost the per-case failure".to_owned());
            }
            let human = report.render_human();
            for required in [
                "reader-answer: failed",
                "expected SQLite",
                "quality metrics",
                "recall-at-k: 0.75 ratio (samples 4)",
                "budgets",
                "context: 2048/4096 bytes",
                "cost: 1200/2000 micro-usd",
                "n=4",
                "p50=20ms",
                "result: incomplete",
            ] {
                if !human.contains(required) {
                    return Err(format!("human report lacks {required:?}: {human}"));
                }
            }
            if human.contains("result: satisfied") {
                return Err("failed report rendered as satisfied".to_owned());
            }
            Ok(())
        }
        "incomplete-run-is-not-a-passing-milestone" => {
            let report = incomplete_report();
            let json = serde_json::to_value(&report).map_err(|error| error.to_string())?;
            if json["satisfied"] != false
                || json["capabilities"][0]["status"] != "unimplemented"
                || json["suites"][0]["status"] != "unimplemented"
            {
                return Err(format!("incomplete report claimed success: {json}"));
            }
            let human = report.render_human();
            if !human.contains("unimplemented") || !human.contains("result: incomplete") {
                return Err("human report hid the incomplete capability".to_owned());
            }
            if human.contains("result: satisfied") || human.contains("benchmark win") {
                return Err("incomplete run made a passing or winning claim".to_owned());
            }
            Ok(())
        }
        "single-latency-sample-withholds-percentiles" => {
            let latency = LatencySummary::from_samples("read", &[7]);
            if latency.samples != 1
                || latency.min_ms != Some(7)
                || latency.max_ms != Some(7)
                || latency.p50_ms.is_some()
                || latency.p95_ms.is_some()
            {
                return Err(format!("single sample produced percentiles: {latency:?}"));
            }
            let report = passing_report().with_metrics(Vec::new(), Vec::new(), vec![latency]);
            let human = report.render_human();
            if !human.contains("n=1") || !human.contains("percentiles withheld (n<2)") {
                return Err("single-sample latency was presented as a distribution".to_owned());
            }
            Ok(())
        }
        "sampled-latency-reports-sample-count" => {
            const SAMPLE_COUNT: usize = 4;
            const TOTAL_MS: u64 = 100;
            const P50_MS: u64 = 20;
            const P95_MS: u64 = 40;
            let samples = [10, 20, 30, 40];
            let latency = LatencySummary::from_samples("read", &samples);
            if latency.samples != SAMPLE_COUNT
                || latency.total_ms != TOTAL_MS
                || latency.p50_ms != Some(P50_MS)
                || latency.p95_ms != Some(P95_MS)
            {
                return Err(format!("sampled latency summary is wrong: {latency:?}"));
            }
            let report = passing_report().with_metrics(Vec::new(), Vec::new(), vec![latency]);
            let human = report.render_human();
            if !human.contains("n=4") || !human.contains("p50=20ms") || !human.contains("p95=40ms")
            {
                return Err("sampled latency count/percentiles missing".to_owned());
            }
            Ok(())
        }
        "exceeded-budget-blocks-satisfaction" => {
            let report = passing_report().with_metrics(
                Vec::new(),
                vec![BudgetUsage {
                    name: "context".to_owned(),
                    used: 5000,
                    limit: 4096,
                    unit: "bytes".to_owned(),
                }],
                Vec::new(),
            );
            if report.satisfied
                || !report
                    .reasons
                    .iter()
                    .any(|reason| reason.contains("budget context exceeded"))
                || !report
                    .correctness_gates
                    .iter()
                    .any(|gate| gate.name == "budget:context" && gate.status == Status::Failed)
            {
                return Err(format!(
                    "budget overrun did not block satisfaction: {report:?}"
                ));
            }
            let human = report.render_human();
            if !human.contains("context: 5000/4096 bytes (exceeded)")
                || !human.contains("result: incomplete")
            {
                return Err("human report hid the budget overrun".to_owned());
            }
            Ok(())
        }
        other => Err(format!(
            "unknown evaluation/reporting expectation {other:?}"
        )),
    }
}

fn load_and_run(_root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        for case in load_cases(&fixture.path, &fixture.entry.suite)? {
            outcomes.push(finish(&case, run_case(&case)));
        }
    }
    Ok(SuiteOutcome::from_cases(
        "evaluation/reporting",
        "memory-evaluation",
        outcomes,
    ))
}

/// Report gates, metrics, budgets, latency, and honesty suite.
pub fn reporting(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(root, fixtures)
}
