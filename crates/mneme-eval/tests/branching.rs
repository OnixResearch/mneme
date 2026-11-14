#![allow(unknown_lints, no_unwrap)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

fn fixture_root() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/evaluation")
}

fn fixture_path() -> std::path::PathBuf {
    fixture_root().join("evaluation/branching.json")
}

#[test]
fn branching_contract_fixture_runs_real_isolated_scenarios() {
    let report = mneme_eval::branching::run_file(&fixture_root(), &fixture_path())
        .expect("the branching contract fixture must execute");
    let report = serde_json::to_value(report).expect("the branching report is serializable");

    assert_eq!(report["format"], "mneme.branching-report");
    assert_eq!(report["version"], 1);
    assert_eq!(report["evaluationClass"], "contract-fixture");

    let cases = report["cases"]
        .as_array()
        .expect("report cases are present");
    assert!(!cases.is_empty());
    assert!(cases.iter().all(|case| case["status"] == "passed"));
    assert!(cases.iter().all(|case| case["deterministicReplay"] == true));
    assert!(cases.iter().all(|case| case["freshAttemptIds"] == true));

    let comparison_modes = cases
        .iter()
        .filter_map(|case| case["comparisonMode"].as_str())
        .collect::<std::collections::BTreeSet<_>>();
    assert!(comparison_modes.contains("fixed-transcript"));
    assert!(comparison_modes.contains("closed-loop"));

    let branches = cases
        .iter()
        .flat_map(|case| {
            case["branches"]
                .as_array()
                .expect("each case records executed branches")
        })
        .collect::<Vec<_>>();
    for required in [
        "correction",
        "independent-support",
        "prune-restart-old-revision",
        "forget-access-barrier",
        "lost-observation-resume",
        "coding-repair",
        "coding-changed-candidate",
        "coding-changed-requirement",
        "draft-session-inventory",
        "failed-after-mutation",
        "panic-after-mutation",
        "cancel-after-mutation",
        "timeout-after-mutation",
        "isolated-sibling",
    ] {
        assert!(
            branches.iter().any(|branch| branch["id"] == required),
            "the fixture report lost branch {required}"
        );
    }

    for (branch_id, field) in [
        ("correction", "correctionHistoryPreserved"),
        ("correction", "priorValueRecalled"),
        ("independent-support", "supportRootsSurviveRetraction"),
        ("prune-restart-old-revision", "prunedPayloadAbsent"),
        ("prune-restart-old-revision", "retentionRebuildVerified"),
        ("forget-access-barrier", "forgottenOldRevisionWithheld"),
        ("forget-access-barrier", "retentionRebuildVerified"),
        ("forget-access-barrier", "outOfScopeDenied"),
    ] {
        let branch = branches
            .iter()
            .find(|branch| branch["id"] == branch_id)
            .expect("required memory branch is present");
        assert_eq!(branch[field], true, "{branch_id} did not prove {field}");
    }

    let coding = branches
        .iter()
        .find(|branch| branch["id"] == "coding-repair")
        .expect("coding branch is present");
    assert_eq!(coding["verifierExitCodes"], serde_json::json!([1, 0]));
    assert_eq!(coding["resumeReadOnly"], true);
    assert_eq!(coding["lostActionObservation"], true);
    assert!(coding["runId"].as_str().is_some());
    assert!(
        !coding["generatedRecordIds"]
            .as_array()
            .expect("record ids are reported")
            .is_empty()
    );
    let stale = branches
        .iter()
        .find(|branch| branch["id"] == "coding-changed-candidate")
        .expect("changed candidate branch is present");
    assert_eq!(stale["staleCandidateEvidenceRejected"], true);
    let changed_requirement = branches
        .iter()
        .find(|branch| branch["id"] == "coding-changed-requirement")
        .expect("changed-requirement branch is present");
    assert_eq!(changed_requirement["staleCandidateEvidenceRejected"], true);

    let sibling = branches
        .iter()
        .find(|branch| branch["id"] == "isolated-sibling")
        .expect("memory sibling is present");
    assert_eq!(sibling["siblingIsolationConfirmed"], true);

    let correction = branches
        .iter()
        .find(|branch| branch["id"] == "correction")
        .expect("correction branch is present");
    assert_eq!(correction["correctedValue"], "PostgreSQL");
    let support = branches
        .iter()
        .find(|branch| branch["id"] == "independent-support")
        .expect("support branch is present");
    assert_eq!(support["supportRootCount"], 1);
    let lost = branches
        .iter()
        .find(|branch| branch["id"] == "lost-observation-resume")
        .expect("lost-observation branch is present");
    assert_eq!(lost["resumeActionCountUnchanged"], true);
    assert_eq!(lost["resumeUncertaintyPresent"], true);
    let forgotten = branches
        .iter()
        .find(|branch| branch["id"] == "forget-access-barrier")
        .expect("forgotten-source branch is present");
    assert_eq!(forgotten["forgottenOldRevisionVisible"], false);
    assert_eq!(forgotten["outOfScopeContentVisible"], false);

    let changed_candidate = branches
        .iter()
        .find(|branch| branch["id"] == "coding-changed-candidate")
        .expect("changed candidate result is present");
    assert_eq!(changed_candidate["verifierOutputs"][2], "43\n");
    let changed_requirement = branches
        .iter()
        .find(|branch| branch["id"] == "coding-changed-requirement")
        .expect("changed requirement result is present");
    assert_eq!(changed_requirement["verifierOutputs"][2], "42\n");

    let inventory = branches
        .iter()
        .find(|branch| branch["id"] == "draft-session-inventory")
        .expect("draft inventory branch is present");
    assert_eq!(inventory["independentEnumerationDetectedOmission"], true);
    assert_eq!(inventory["receiptAloneAccepted"], false);
    assert_eq!(inventory["draftSessionCount"], 2);
    assert_eq!(inventory["draftRecoveryExactlyBound"], true);
    assert_eq!(inventory["draftUnplannedArtifactDetected"], true);
    assert_eq!(inventory["draftUnplannedArtifactCount"], 1);
    assert_eq!(inventory["draftCleanupCompleteAfterResume"], true);

    let report_text = serde_json::to_string(&report).expect("report JSON is valid");
    assert!(
        !report_text.contains("hidden-oracle-secret"),
        "hidden oracle labels must not leak into report or visible observations"
    );
}

#[test]
fn branching_runner_refuses_invalid_tree_links_and_excess_bounds() {
    let source = std::fs::read(fixture_path()).expect("branching fixture exists");
    let original: serde_json::Value =
        serde_json::from_slice(&source).expect("branching fixture is valid JSON");

    for (name, mutate) in [
        (
            "forward-parent",
            Box::new(|document: &mut serde_json::Value| {
                document["cases"][0]["value"]["branches"][0]["parent"] =
                    serde_json::json!("isolated-sibling");
            }) as Box<dyn Fn(&mut serde_json::Value)>,
        ),
        (
            "dangling-parent",
            Box::new(|document: &mut serde_json::Value| {
                document["cases"][0]["value"]["branches"][1]["parent"] =
                    serde_json::json!("not-a-branch");
            }),
        ),
        (
            "excess-steps",
            Box::new(|document: &mut serde_json::Value| {
                document["cases"][0]["value"]["bounds"]["maxStepsPerBranch"] = serde_json::json!(1);
            }),
        ),
    ] {
        let temp = tempfile::tempdir().expect("temporary fixture root is available");
        let path = temp.path().join(format!("{name}.json"));
        let mut document = original.clone();
        mutate(&mut document);
        std::fs::write(
            &path,
            serde_json::to_vec(&document).expect("mutated fixture remains JSON"),
        )
        .expect("mutated fixture is written");
        let error = mneme_eval::branching::run_file(temp.path(), &path)
            .expect_err("invalid scenario tree must be refused");
        let has_branch_diagnostic = error.contains("branch");
        if !has_branch_diagnostic {
            assert!(
                error.contains("step"),
                "unexpected refusal for {name}: {error}"
            );
        }
    }
}

#[test]
fn branching_runner_refuses_empty_fixture_envelopes() {
    let temp = tempfile::tempdir().expect("temporary fixture root is available");
    let path = temp.path().join("empty.json");
    std::fs::write(
        &path,
        serde_json::json!({
            "format": "mneme.fixture-file",
            "version": 1,
            "suite": "evaluation/branching",
            "cases": []
        })
        .to_string(),
    )
    .expect("empty fixture envelope is written");
    let error = mneme_eval::branching::run_file(temp.path(), &path)
        .expect_err("empty branching fixture must be refused");
    assert!(error.contains("at least one scenario case"));
}
