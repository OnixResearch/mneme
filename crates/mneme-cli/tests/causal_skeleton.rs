//! Adversarial end-to-end CLI tests for `mneme.causal-skeleton` v2
//! (Structural Causal Models, Halpern-Pearl actual causality, and
//! Pearl-Bareinboim selection-diagram transportability).
#![allow(clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const HYPOTHESIS_H1: u128 = 0x01;
const HYPOTHESIS_H3: u128 = 0x03;
const HYPOTHESIS_H4: u128 = 0x04;
const HYPOTHESIS_H5: u128 = 0x05;
const BLOCKER_B1: u128 = 0x0a;
const BLOCKER_B2: u128 = 0x0b;
const INTERVENTION_X1: u128 = 0x14;
const INTERVENTION_X3: u128 = 0x16;
const CONDITION_C1: u128 = 0x1e;
const CONDITION_C2: u128 = 0x1f;

const HYPOTHESIS_H10: u128 = 0x1001;
const MECHANISM_M10: u128 = 0x1010;
const MECHANISM_M11: u128 = 0x1011;
const CONDITION_C10: u128 = 0x1020;
const CONDITION_C11: u128 = 0x1021;
const CONDITION_C_ENV: u128 = 0x1022;
const CONDITION_C_LOAD: u128 = 0x1024;
const CONDITION_C_NOISE: u128 = 0x1025;
const BLOCKER_B11: u128 = 0x1041;
const INTERVENTION_PARTIAL: u128 = 0x1050;
const INTERVENTION_CONFLICT: u128 = 0x1051;
const INTERVENTION_READY: u128 = 0x1053;
const VERDICT_VIOLATED: u128 = 0x1060;
const VERDICT_UNKNOWN: u128 = 0x1061;
const VERDICT_OMITTED: u128 = 0x1062;
const VERDICT_VALID: u128 = 0x1063;
const VERDICT_VERIFIED: u128 = 0x1064;
const TARGET_OK: u128 = 0x1070;
const TARGET_PRECOND_SHIFT: u128 = 0x1071;
const TARGET_TRANSITIVE_SHIFT: u128 = 0x1072;
const TARGET_FAILURE_SHIFT: u128 = 0x1073;
const TARGET_UNKNOWN: u128 = 0x1074;
const TARGET_ROPE_OK: u128 = 0x1076;

const DEFAULT_MAX_WORK: u64 = 100_000;

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repository root")
        .to_path_buf()
}

fn run_mneme(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()
        .expect("run mneme binary")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn id_hex(number: u128) -> String {
    format!("{number:032x}")
}

fn seed_workspace(fixture_rel: &str) -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("workspace");
    let root_text = root.to_str().expect("utf8 root");

    let init = run_mneme(&["workspace", "init", root_text]);
    assert!(init.status.success(), "{}", stderr(&init));
    let initialized: serde_json::Value = serde_json::from_str(&stdout(&init)).expect("init JSON");

    let mut command: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(repository().join(fixture_rel)).expect("fixture file"),
    )
    .expect("fixture JSON");
    command["baseRevision"] = initialized["revision"].clone();

    let command_path = temp.path().join("command.json");
    std::fs::write(&command_path, command.to_string()).expect("command file");
    let committed = run_mneme(&[
        "workspace",
        "commit",
        root_text,
        command_path.to_str().expect("utf8 command path"),
    ]);
    assert!(committed.status.success(), "{}", stderr(&committed));
    (temp, root)
}

fn query_v2(root: &Path, scope: &str, relation: &str) -> serde_json::Value {
    let rules = repository().join("examples/causal-skeleton-rules.json");
    let output = run_mneme(&[
        "memory",
        "query",
        root.to_str().expect("utf8 root"),
        "--scope",
        scope,
        "--rules",
        rules.to_str().expect("utf8 rules"),
        "--relation",
        relation,
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    let result: serde_json::Value = serde_json::from_str(&stdout(&output)).expect("query JSON");
    assert_eq!(result["status"], "complete", "{result}");
    assert_eq!(result["exhaustive"], true, "{result}");
    assert_eq!(result["truncated"], false, "{result}");
    assert_eq!(result["ruleBundle"]["id"], "mneme.causal-skeleton");
    assert_eq!(result["ruleBundle"]["version"], "2");
    let work = result["work"].as_u64().expect("work count");
    assert!(
        work <= DEFAULT_MAX_WORK,
        "work {work} exceeded default budget"
    );
    result
}

fn sorted_rows(result: &serde_json::Value) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = result["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| {
            row["values"]
                .as_array()
                .expect("values")
                .iter()
                .map(|value| {
                    value["v"]
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| value["fields"][0]["v"].as_str().expect("id").to_owned())
                })
                .collect()
        })
        .collect();
    rows.sort();
    rows
}

#[test]
fn causal_skeleton_v2_preserves_v1_oracle_verdict_relations() {
    let (_temp, root) = seed_workspace("fixtures/oracle-verdicts/workspace-command.json");
    let scope = "project:oracle-lab";

    assert_eq!(
        sorted_rows(&query_v2(&root, scope, "falsified_under")),
        vec![
            vec![id_hex(HYPOTHESIS_H1), id_hex(CONDITION_C1)],
            vec![id_hex(HYPOTHESIS_H5), id_hex(CONDITION_C2)],
        ]
    );
    assert_eq!(
        sorted_rows(&query_v2(&root, scope, "open_hypothesis")),
        vec![
            vec![
                id_hex(HYPOTHESIS_H3),
                "Cache eviction is neutral for retrieval".to_owned(),
            ],
            vec![
                id_hex(HYPOTHESIS_H4),
                "Draft model transfers across tokenizers".to_owned(),
            ],
        ]
    );
    assert_eq!(
        sorted_rows(&query_v2(&root, scope, "unblocked_retest_candidate")),
        vec![
            vec![
                id_hex(HYPOTHESIS_H1),
                id_hex(BLOCKER_B1),
                id_hex(INTERVENTION_X1),
            ],
            vec![
                id_hex(HYPOTHESIS_H5),
                id_hex(BLOCKER_B2),
                id_hex(INTERVENTION_X3),
            ],
        ]
    );
}

#[test]
fn causal_skeleton_v2_enforces_conjunctive_blockers_and_conflict_free_interventions() {
    let (_temp, root) = seed_workspace("fixtures/oracle-verdicts/causal-skeleton-scenarios.json");
    let scope = "project:causal-lab";

    // Only Patch D (INTERVENTION_READY) mitigates both B10 and B11 with zero
    // precondition conflicts and no prior retested_with edge.
    assert_eq!(
        sorted_rows(&query_v2(&root, scope, "ready_retest_candidate")),
        vec![vec![id_hex(HYPOTHESIS_H10), id_hex(INTERVENTION_READY)]]
    );

    // Patch A mitigates B10 only -> exact remaining_blocker(H10, PatchA, B11).
    assert_eq!(
        sorted_rows(&query_v2(&root, scope, "remaining_blocker")),
        vec![vec![
            id_hex(HYPOTHESIS_H10),
            id_hex(INTERVENTION_PARTIAL),
            id_hex(BLOCKER_B11),
        ]]
    );

    // Patch B mitigates both blockers but invalidates C10 -> intervention_conflict.
    assert_eq!(
        sorted_rows(&query_v2(&root, scope, "intervention_conflict")),
        vec![vec![
            id_hex(HYPOTHESIS_H10),
            id_hex(INTERVENTION_CONFLICT),
            id_hex(CONDITION_C10),
        ]]
    );

    // Patch D enables C10 without conflicts or prior retest -> restores V_violated's precondition.
    assert_eq!(
        sorted_rows(&query_v2(
            &root,
            scope,
            "precondition_restoring_intervention"
        )),
        vec![vec![
            id_hex(VERDICT_VIOLATED),
            id_hex(HYPOTHESIS_H10),
            id_hex(INTERVENTION_READY),
            id_hex(CONDITION_C10),
        ]]
    );
}

#[test]
fn causal_skeleton_v2_separates_valid_refutation_from_untested_preconditions() {
    let (_temp, root) = seed_workspace("fixtures/oracle-verdicts/causal-skeleton-scenarios.json");
    let scope = "project:causal-lab";

    // V_violated (C10 violated), V_unknown (C11 unknown), and V_omitted (C11 missing)
    // are all classified under untested_precondition, while only V_valid (both C10 & C11
    // explicitly satisfied) is a valid_refutation.
    assert_eq!(
        sorted_rows(&query_v2(&root, scope, "untested_precondition")),
        vec![
            vec![
                id_hex(VERDICT_VIOLATED),
                id_hex(HYPOTHESIS_H10),
                id_hex(CONDITION_C10),
            ],
            vec![
                id_hex(VERDICT_UNKNOWN),
                id_hex(HYPOTHESIS_H10),
                id_hex(CONDITION_C11),
            ],
            vec![
                id_hex(VERDICT_OMITTED),
                id_hex(HYPOTHESIS_H10),
                id_hex(CONDITION_C11),
            ],
        ]
    );
    assert_eq!(
        sorted_rows(&query_v2(&root, scope, "valid_refutation")),
        vec![vec![id_hex(VERDICT_VALID), id_hex(HYPOTHESIS_H10)]]
    );
}

#[test]
fn causal_skeleton_v2_checks_selection_diagram_transportability() {
    let (_temp, root) = seed_workspace("fixtures/oracle-verdicts/causal-skeleton-scenarios.json");
    let scope = "project:causal-lab";

    // V_valid on M10 transports ONLY to T_ok (only irrelevant C_noise shifts).
    // Direct precondition shift (T_precond_shift), 2-hop transitive causal-path shift
    // (T_transitive_shift: C_env -> C_mid -> C10), failure-mode causal shift
    // (T_failure_shift: C_load -> F10), unknown state (T_unknown), and omitted
    // precondition (T_omitted) are all blocked.
    // V_verified on M11 transports ONLY to T_rope_ok (not T_rope_shift).
    assert_eq!(
        sorted_rows(&query_v2(&root, scope, "verdict_transports")),
        vec![
            vec![
                id_hex(VERDICT_VALID),
                id_hex(MECHANISM_M10),
                id_hex(TARGET_OK),
            ],
            vec![
                id_hex(VERDICT_VERIFIED),
                id_hex(MECHANISM_M11),
                id_hex(TARGET_ROPE_OK),
            ],
        ]
    );

    let s_nodes = sorted_rows(&query_v2(&root, scope, "active_s_node"));
    assert!(
        s_nodes.contains(&vec![
            id_hex(VERDICT_VALID),
            id_hex(TARGET_OK),
            id_hex(CONDITION_C_NOISE),
        ]),
        "expected irrelevant S-node C_noise for T_ok: {s_nodes:?}"
    );
    assert!(
        s_nodes.contains(&vec![
            id_hex(VERDICT_VALID),
            id_hex(TARGET_PRECOND_SHIFT),
            id_hex(CONDITION_C10),
        ]),
        "expected direct precondition S-node C10 for T_precond_shift: {s_nodes:?}"
    );
    assert!(
        s_nodes.contains(&vec![
            id_hex(VERDICT_VALID),
            id_hex(TARGET_TRANSITIVE_SHIFT),
            id_hex(CONDITION_C_ENV),
        ]),
        "expected transitive S-node C_env for T_transitive_shift: {s_nodes:?}"
    );
    assert!(
        s_nodes.contains(&vec![
            id_hex(VERDICT_VALID),
            id_hex(TARGET_FAILURE_SHIFT),
            id_hex(CONDITION_C_LOAD),
        ]),
        "expected failure-mode S-node C_load for T_failure_shift: {s_nodes:?}"
    );
    assert!(
        s_nodes.contains(&vec![
            id_hex(VERDICT_VALID),
            id_hex(TARGET_UNKNOWN),
            id_hex(CONDITION_C10),
        ]),
        "expected unknown-state S-node C10 for T_unknown: {s_nodes:?}"
    );
}

#[test]
fn causal_skeleton_v2_why_not_explains_blocked_retest_and_transport() {
    let (_temp, root) = seed_workspace("fixtures/oracle-verdicts/causal-skeleton-scenarios.json");
    let rules = repository().join("examples/causal-skeleton-rules.json");

    let retest_explain = run_mneme(&[
        "memory",
        "explain-missing",
        root.to_str().expect("utf8 root"),
        "--scope",
        "project:causal-lab",
        "--rules",
        rules.to_str().expect("utf8 rules"),
        "--relation",
        "ready_retest_candidate",
        "--term",
        &format!("record:{}", id_hex(HYPOTHESIS_H10)),
        "--term",
        &format!("record:{}", id_hex(INTERVENTION_CONFLICT)),
    ]);
    assert!(
        retest_explain.status.success(),
        "{}",
        stderr(&retest_explain)
    );
    let retest_json: serde_json::Value =
        serde_json::from_str(&stdout(&retest_explain)).expect("explain JSON");
    assert_eq!(retest_json["status"], "missing", "{retest_json}");
    assert_eq!(retest_json["buildStatus"], "complete", "{retest_json}");
    let retest_reasons = retest_json["reasons"].as_array().expect("reasons");
    assert!(!retest_reasons.is_empty(), "{retest_json}");

    let transport_explain = run_mneme(&[
        "memory",
        "explain-missing",
        root.to_str().expect("utf8 root"),
        "--scope",
        "project:causal-lab",
        "--rules",
        rules.to_str().expect("utf8 rules"),
        "--relation",
        "verdict_transports",
        "--term",
        &format!("record:{}", id_hex(VERDICT_VALID)),
        "--term",
        &format!("record:{}", id_hex(MECHANISM_M10)),
        "--term",
        &format!("record:{}", id_hex(TARGET_TRANSITIVE_SHIFT)),
    ]);
    assert!(
        transport_explain.status.success(),
        "{}",
        stderr(&transport_explain)
    );
    let transport_json: serde_json::Value =
        serde_json::from_str(&stdout(&transport_explain)).expect("explain JSON");
    assert_eq!(transport_json["status"], "missing", "{transport_json}");
    assert_eq!(
        transport_json["buildStatus"], "complete",
        "{transport_json}"
    );
    let transport_reasons = transport_json["reasons"].as_array().expect("reasons");
    assert!(!transport_reasons.is_empty(), "{transport_json}");
}
