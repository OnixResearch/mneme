//! Machine-readable and human report gates, metrics, budgets, and latency.
// Octet structural exception: domain-qualified names and macro-only imports are intentional

fn failed_report() -> crate::summary::Report {
    let cases = vec![crate::summary::CaseOutcome::failed(
        "reader-answer",
        "reader answered WAL; expected SQLite",
    )];
    let suite =
        crate::summary::SuiteOutcome::from_cases("evaluation/harness", "memory-evaluation", cases);
    let totals = crate::summary::Totals {
        failed: 1,
        ..crate::summary::Totals::default()
    };
    let capability = crate::summary::CapabilityOutcome {
        capability: "memory-evaluation".to_owned(),
        change: "add-memory-evaluation".to_owned(),
        status: crate::summary::Status::Failed,
        suites: vec!["evaluation/harness".to_owned()],
        detail: Some("suite evaluation/harness is failed".to_owned()),
    };
    crate::summary::Report {
        format: crate::summary::REPORT_FORMAT.to_owned(),
        version: crate::summary::REPORT_VERSION,
        fixture_schema_version: 1,
        generated_at: None,
        capabilities: vec![capability.clone()],
        suites: vec![suite],
        totals,
        satisfied: false,
        reasons: vec!["memory-evaluation: failed".to_owned()],
        correctness_gates: vec![crate::summary::GateResult {
            name: "capability:memory-evaluation".to_owned(),
            status: crate::summary::Status::Failed,
            detail: capability.detail,
        }],
        quality_metrics: Vec::new(),
        budgets: Vec::new(),
        latency: Vec::new(),
    }
}

fn incomplete_report() -> crate::summary::Report {
    crate::summary::Report {
        format: crate::summary::REPORT_FORMAT.to_owned(),
        version: crate::summary::REPORT_VERSION,
        fixture_schema_version: 1,
        generated_at: None,
        capabilities: vec![crate::summary::CapabilityOutcome {
            capability: "memory-evaluation".to_owned(),
            change: "add-memory-evaluation".to_owned(),
            status: crate::summary::Status::Unimplemented,
            suites: vec!["evaluation/reporting".to_owned()],
            detail: Some("suite evaluation/render is unimplemented".to_owned()),
        }],
        suites: vec![crate::summary::SuiteOutcome::unimplemented(
            "evaluation/reporting",
            "memory-evaluation",
            "no implemented runner",
        )],
        totals: crate::summary::Totals::default(),
        satisfied: false,
        reasons: vec!["memory-evaluation: unimplemented".to_owned()],
        correctness_gates: vec![crate::summary::GateResult {
            name: "capability:memory-evaluation".to_owned(),
            status: crate::summary::Status::Unimplemented,
            detail: Some("suite evaluation/render is unimplemented".to_owned()),
        }],
        quality_metrics: Vec::new(),
        budgets: Vec::new(),
        latency: Vec::new(),
    }
}

fn passing_report() -> crate::summary::Report {
    let suite = crate::summary::SuiteOutcome::from_cases(
        "evaluation/reporting",
        "memory-evaluation",
        vec![crate::summary::CaseOutcome::passed("gate")],
    );
    crate::summary::Report {
        format: crate::summary::REPORT_FORMAT.to_owned(),
        version: crate::summary::REPORT_VERSION,
        fixture_schema_version: 1,
        generated_at: None,
        capabilities: vec![crate::summary::CapabilityOutcome {
            capability: "memory-evaluation".to_owned(),
            change: "add-memory-evaluation".to_owned(),
            status: crate::summary::Status::Passed,
            suites: vec!["evaluation/reporting".to_owned()],
            detail: None,
        }],
        suites: vec![suite],
        totals: crate::summary::Totals {
            passed: 1,
            ..crate::summary::Totals::default()
        },
        satisfied: true,
        reasons: Vec::new(),
        correctness_gates: vec![crate::summary::GateResult {
            name: "capability:memory-evaluation".to_owned(),
            status: crate::summary::Status::Passed,
            detail: None,
        }],
        quality_metrics: Vec::new(),
        budgets: Vec::new(),
        latency: Vec::new(),
    }
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "machine-and-human-report-retain-gates-failures-metrics" => report_retains(),
        "incomplete-run-is-not-a-passing-milestone" => incomplete_not_pass(),
        "single-latency-sample-withholds-percentiles" => single_latency(),
        "sampled-latency-reports-sample-count" => sampled_latency(),
        "exceeded-budget-blocks-satisfaction" => exceeded_budget(),
        other => Err(format!("unknown evaluation/render expectation {other:?}")),
    }
}

fn report_retains() -> Result<(), String> {
    let report = failed_report().with_metrics(
        vec![crate::summary::QualityMetric {
            name: "recall-at-k".to_owned(),
            value: 0.75,
            unit: "ratio".to_owned(),
            samples: 4,
        }],
        vec![
            crate::summary::BudgetUsage {
                name: "context".to_owned(),
                used: 2048,
                limit: 4096,
                unit: "bytes".to_owned(),
            },
            crate::summary::BudgetUsage {
                name: "cost".to_owned(),
                used: 1200,
                limit: 2000,
                unit: "micro-usd".to_owned(),
            },
        ],
        vec![crate::summary::Latency::from_samples(
            "read",
            &[10, 20, 30, 40],
        )],
    );
    let json = serde_json::to_value(&report).map_err(|error| error.to_string())?;
    if let Some(value) = assert_report_render(report, json) {
        return value;
    }
    Ok(())
}

fn assert_report_render(
    report: crate::Report,
    json: serde_json::Value,
) -> Option<Result<(), String>> {
    if json["satisfied"] != false
        || json["quality_metrics"][0]["value"] != 0.75
        || json["budgets"][0]["used"] != 2048
        || json["budgets"][1]["used"] != 1200
        || json["budgets"][1]["unit"] != "micro-usd"
        || json["latency"][0]["samples"] != 4
        || json["latency"][0]["p50_ms"] != 20
        || json["latency"][0]["p95_ms"] != 40
    {
        return Some(Err(format!("machine report lost observations: {json}")));
    }
    if !json["correctness_gates"].as_array().is_some_and(|gates| {
        gates.iter().any(|gate| {
            gate["name"] == "capability:memory-evaluation" && gate["status"] == "failed"
        })
    }) {
        return Some(Err(
            "machine report lost the failed correctness gate".to_owned()
        ));
    }
    if !json["suites"][0]["cases"][0]["detail"]
        .as_str()
        .is_some_and(|detail| detail.contains("expected SQLite"))
    {
        return Some(Err("machine report lost the per-case failure".to_owned()));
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
            return Some(Err(format!("human report lacks {required:?}: {human}")));
        }
    }
    if human.contains("result: satisfied") {
        return Some(Err("failed report rendered as satisfied".to_owned()));
    }
    None
}

fn incomplete_not_pass() -> Result<(), String> {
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

fn single_latency() -> Result<(), String> {
    let latency = crate::summary::Latency::from_samples("read", &[7]);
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

fn sampled_latency() -> Result<(), String> {
    const SAMPLE_COUNT: usize = 4;
    const TOTAL_MS: u64 = 100;
    const P50_MS: u64 = 20;
    const P95_MS: u64 = 40;
    let samples = [10, 20, 30, 40];
    let latency = crate::summary::Latency::from_samples("read", &samples);
    if latency.samples != SAMPLE_COUNT
        || latency.total_ms != TOTAL_MS
        || latency.p50_ms != Some(P50_MS)
        || latency.p95_ms != Some(P95_MS)
    {
        return Err(format!("sampled latency summary is wrong: {latency:?}"));
    }
    let report = passing_report().with_metrics(Vec::new(), Vec::new(), vec![latency]);
    let human = report.render_human();
    if !human.contains("n=4") || !human.contains("p50=20ms") || !human.contains("p95=40ms") {
        return Err("sampled latency count/percentiles missing".to_owned());
    }
    Ok(())
}

fn exceeded_budget() -> Result<(), String> {
    let report = passing_report().with_metrics(
        Vec::new(),
        vec![crate::summary::BudgetUsage {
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
        || !report.correctness_gates.iter().any(|gate| {
            gate.name == "budget:context" && gate.status == crate::summary::Status::Failed
        })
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

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn load_and_run(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        let cases = crate::suites::load_cases(&fixture.path, &fixture.entry.suite)?;
        outcomes.reserve(cases.len());
        for case in cases {
            outcomes.push(crate::suites::finish(&case, run_case(&case)));
        }
    }
    Ok(crate::summary::SuiteOutcome::from_cases(
        "evaluation/reporting",
        "memory-evaluation",
        outcomes,
    ))
}

/// Report gates, metrics, budgets, latency, and honesty suite.
pub fn render(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(root, fixtures)
}
