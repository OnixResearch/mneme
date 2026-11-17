use super::*;

const GRAPH: &str = "ngraph-ir/0 ngraph-i64/0\nsubject extracted 1 closure 2\nslot input i64\nslot input i64\n%0 = input 0\n%1 = input 1\n%2 = const i64 7\n%3 = i64.mul %0 %2\n%4 = const i64 3\n%5 = i64.mul %1 %4\n%6 = i64.add %3 %5\nout %6\n";

fn request() -> Request {
    let snapshot = SnapshotBinding {
        snapshot_id: "snapshot-1".to_owned(),
        revision: "revision-1".to_owned(),
        scope: "user:test".to_owned(),
        principal: "principal:test".to_owned(),
        projection_revision: "projection/1".to_owned(),
        feature_policy_revision: "features/1".to_owned(),
        ranking_policy_revision: "score-7x-3y-safe-domain/1".to_owned(),
        access_generation: 4,
        eligibility_generation: 5,
        barrier_generation: 6,
    };
    let (revision, scope) = (snapshot.revision.clone(), snapshot.scope.clone());
    let candidate = |id: &str, index: usize, x, y| CandidateInput {
        candidate_id: id.to_owned(),
        source_revision_ids: vec![format!("source:{id}")],
        support_ids: vec![format!("support:{id}")],
        snapshot_revision: revision.clone(),
        scope: scope.clone(),
        input_index: index,
        output_index: 0,
        x,
        y,
    };
    Request {
        format: REQUEST_FORMAT.to_owned(),
        version: SCHEMA_VERSION,
        request_id: "test-request".to_owned(),
        program: ProgramBinding {
            profile: "inet-score-7x3-i64/1".to_owned(),
            source_file: "score.noble".to_owned(),
            source_sha256: check::hash_bytes(SCORE_SOURCE.as_bytes()),
            graph_file: "score.ngraph".to_owned(),
            graph_sha256: check::hash_bytes(GRAPH.as_bytes()),
            graph_id_blake3: "0".repeat(64),
            program_revision: "mneme-score-7x3/1".to_owned(),
        },
        snapshot,
        candidates: vec![candidate("tie-b", 0, 3, 0), candidate("tie-a", 1, 0, 7)],
        backend: BackendBinding {
            noble_source_revision: NOBLE_SOURCE_REVISION.to_owned(),
            binary_sha256: format!("sha256:{}", "1".repeat(64)),
            net_contract_revision: NET_CONTRACT_REVISION.to_owned(),
            lowering_revision: LOWERING_REVISION.to_owned(),
            rule_revision: RULE_REVISION.to_owned(),
            representation_revision: REPRESENTATION_REVISION.to_owned(),
            toolchain: "rustc 1.92.0".to_owned(),
            build_artifact_path: "/scratch/noble".to_owned(),
        },
        ranking: RankingPolicy {
            revision: "score-7x-3y-safe-domain/1".to_owned(),
            minimum_feature: 0,
            maximum_feature: 1_000_000,
            tie_break: "candidate-id-ascending".to_owned(),
        },
        retrieval_coverage: "fixture-complete".to_owned(),
        limits: Limits {
            maximum_rows: 8192,
            maximum_source_bytes: 1024,
            maximum_graph_bytes: 16_384,
            maximum_input_bytes: 16_777_216,
            maximum_output_bytes: 16_777_216,
            timeout_millis: 30_000,
            interaction_fuel: 2_097_152,
            maximum_binary_bytes: 536_870_912,
        },
        top_k: 2,
        allow_rust_fallback: false,
    }
}

#[test]
fn safe_score_domain_and_ties_are_host_owned() {
    let request = request();
    assert_eq!(ranking_score(3, 0, &request.ranking).ok(), Some(21));
    assert_eq!(ranking_score(0, 7, &request.ranking).ok(), Some(21));
    assert_eq!(
        ranking_score(1_000_000, 1_000_000, &request.ranking).ok(),
        Some(10_000_000)
    );
    assert!(ranking_score(-1, 0, &request.ranking).is_err());
    assert!(ranking_score(0, 1_000_001, &request.ranking).is_err());
    let ranked = super::benchmark::rank_results(&request, &[21, 21], "sha256:test");
    assert_eq!(ranked[0].candidate_id, "tie-a");
    assert_eq!(ranked[1].candidate_id, "tie-b");
    assert_eq!(ranked[0].support_ids, vec!["support:tie-a"]);
    assert_eq!(ranked[1].support_ids, vec!["support:tie-b"]);
}

#[test]
fn wrapping_oracle_preserves_full_width_i64() {
    assert_eq!(
        wrapping_oracle(i64::MAX, 1),
        (i64::MIN, i64::MAX - 1, i64::MAX)
    );
    assert_eq!(
        wrapping_oracle(i64::MIN, 1),
        (i64::MIN + 1, i64::MAX, i64::MIN)
    );
    assert_eq!(
        wrapping_oracle(1, i64::MIN),
        (i64::MIN + 1, i64::MIN + 1, i64::MIN)
    );
    assert_eq!(wrapping_oracle(i64::MAX, i64::MAX), (-2, 0, 1));
    assert_eq!(wrapping_oracle(i64::MIN, i64::MIN), (0, 0, 0));
}

#[test]
fn graph_profile_rejects_non_admitted_operations() {
    let parsed = check::graph_summary(GRAPH.as_bytes());
    assert!(parsed.is_ok());
    let unsupported = GRAPH.replace("i64.add", "i64.eq");
    assert!(check::graph_summary(unsupported.as_bytes()).is_err());
    let wrong_order = GRAPH.replace("%6 = i64.add %3 %5", "%6 = i64.add %6 %5");
    assert!(check::graph_summary(wrong_order.as_bytes()).is_err());
}

#[test]
fn source_and_graph_artifact_substitution_is_rejected() {
    let directory = tempfile::tempdir();
    assert!(directory.is_ok());
    let Ok(directory) = directory else { return };
    let source_path = directory.path().join("score.noble");
    let graph_path = directory.path().join("score.ngraph");
    let request = request();
    assert!(std::fs::write(&source_path, SCORE_SOURCE).is_ok());
    assert!(std::fs::write(&graph_path, GRAPH).is_ok());
    assert!(check::admit(&request, directory.path()).is_ok());
    assert!(std::fs::write(&graph_path, GRAPH.replace("const i64 7", "const i64 8")).is_ok());
    assert!(check::admit(&request, directory.path()).is_err());
}

#[test]
fn executable_substitution_is_reported_with_the_observed_digest() {
    let directory = tempfile::tempdir();
    assert!(directory.is_ok());
    let Ok(directory) = directory else { return };
    write_request_assets(directory.path());
    let binary = directory.path().join("noble");
    assert!(std::fs::write(&binary, b"substituted executable").is_ok());
    let mut request = request();
    request.backend.binary_sha256 = check::hash_bytes(b"different executable");
    let canonical = binary.canonicalize();
    assert!(canonical.is_ok());
    let Ok(canonical) = canonical else { return };
    request.backend.build_artifact_path = canonical.to_string_lossy().into_owned();
    let authority = FixedAuthority(request.snapshot.clone());
    let report = execute(&request, directory.path(), &binary, &authority, None);
    assert_eq!(report.outcome, Outcome::Invalid);
    assert_ne!(report.noble_binary_sha256, request.backend.binary_sha256);
    assert!(report.results.is_empty());
}

#[test]
fn request_rejects_row_mapping_and_scope_drift() {
    let mut request = request();
    assert!(check::validate_request(&request).is_ok());
    request.candidates[1].input_index = 0;
    assert!(check::validate_request(&request).is_err());
    request.candidates[1].input_index = 1;
    request.candidates[1].scope = "user:other".to_owned();
    assert!(check::validate_request(&request).is_err());
}

#[test]
fn experiment_identity_binds_program_graph_inputs_and_workload_rows() {
    let request = request();
    let identity = benchmark::encode_request_digest(&request);
    assert!(identity.is_ok());
    let Ok(identity) = identity else { return };
    let mut changed_input = request.clone();
    changed_input.candidates[0].x += 1;
    assert_ne!(
        benchmark::encode_request_digest(&changed_input).ok(),
        Some(identity.clone())
    );
    let mut changed_graph = request.clone();
    changed_graph.program.graph_sha256 = check::hash_bytes(b"different graph");
    assert_ne!(
        benchmark::encode_request_digest(&changed_graph).ok(),
        Some(identity.clone())
    );
    let mut changed_profile = request.clone();
    changed_profile.program.profile.push_str("-changed");
    assert_ne!(
        benchmark::encode_request_digest(&changed_profile).ok(),
        Some(identity.clone())
    );
    let mut changed_rows = request;
    let mut extra = changed_rows.candidates[0].clone();
    extra.candidate_id = "extra-row".to_owned();
    extra.input_index = changed_rows.candidates.len();
    extra.source_revision_ids = vec!["source:extra-row".to_owned()];
    extra.support_ids = vec!["support:extra-row".to_owned()];
    changed_rows.candidates.push(extra);
    assert_ne!(
        benchmark::encode_request_digest(&changed_rows).ok(),
        Some(identity)
    );
}

struct FixedAuthority(SnapshotBinding);

impl SnapshotAuthority for FixedAuthority {
    fn current(&self, expected: &SnapshotBinding) -> Result<SnapshotBinding, String> {
        if expected == &self.0 {
            Ok(self.0.clone())
        } else {
            Err("snapshot mismatch".to_owned())
        }
    }
}

struct ForgetBeforeRelease {
    snapshot: SnapshotBinding,
    calls: std::sync::atomic::AtomicUsize,
}

impl SnapshotAuthority for ForgetBeforeRelease {
    fn current(&self, expected: &SnapshotBinding) -> Result<SnapshotBinding, String> {
        if expected != &self.snapshot {
            return Err("initial snapshot mismatch".to_owned());
        }
        if self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            return Ok(self.snapshot.clone());
        }
        let mut changed = self.snapshot.clone();
        changed.barrier_generation += 1;
        Ok(changed)
    }
}

fn write_request_assets(directory: &std::path::Path) {
    assert!(std::fs::write(directory.join("score.noble"), SCORE_SOURCE).is_ok());
    assert!(std::fs::write(directory.join("score.ngraph"), GRAPH).is_ok());
}

#[test]
fn explicit_rust_fallback_is_visible_and_preserves_support() {
    let directory = tempfile::tempdir();
    assert!(directory.is_ok());
    let Ok(directory) = directory else { return };
    write_request_assets(directory.path());
    let mut request = request();
    request.allow_rust_fallback = true;
    let authority = FixedAuthority(request.snapshot.clone());
    let missing = directory.path().join("not-present");
    let report = execute(&request, directory.path(), &missing, &authority, None);
    assert_eq!(report.outcome, Outcome::Complete);
    assert_eq!(report.net_outcome, Some(Outcome::Unavailable));
    assert_eq!(report.actual_backend.as_deref(), Some("rust-fallback"));
    assert_eq!(report.results.len(), 2);
    assert!(
        report
            .results
            .iter()
            .all(|result| result.net_invocation_identity.is_none())
    );
    assert_eq!(report.results[0].candidate_id, "tie-a");
    assert_eq!(report.results[0].support_ids, vec!["support:tie-a"]);
    assert_eq!(report.retrieval_coverage, "fixture-complete");
}

#[test]
fn changed_forget_barrier_withholds_fallback_results() {
    let directory = tempfile::tempdir();
    assert!(directory.is_ok());
    let Ok(directory) = directory else { return };
    write_request_assets(directory.path());
    let mut request = request();
    request.allow_rust_fallback = true;
    let authority = ForgetBeforeRelease {
        snapshot: request.snapshot.clone(),
        calls: std::sync::atomic::AtomicUsize::new(0),
    };
    let missing = directory.path().join("not-present");
    let report = execute(&request, directory.path(), &missing, &authority, None);
    assert_eq!(report.outcome, Outcome::Refused);
    assert!(report.results.is_empty());
}

fn invocation(lines: &str) -> super::process::Invocation {
    super::process::Invocation {
        outcome: Outcome::Complete,
        stdout: lines.as_bytes().to_vec(),
        diagnostic_sha256: None,
        exit_code: Some(0),
    }
}

fn net_report(outputs: &[&str], row_order: &[usize]) -> String {
    let header = serde_json::json!({
        "schema": "noble-ngraph-report/v1", "command": "eval", "stage": "evaluation",
        "outcome": "normal", "code": null, "site": null, "guest_requests": 0,
        "graph": "graph-id", "snapshot": null, "backend": "net"
    });
    let mut text = format!("{}\n", header);
    for index in row_order {
        let row = serde_json::json!({
            "schema": "noble-ngraph-report/v1", "command": "eval", "stage": "evaluation",
            "outcome": "normal", "code": null, "site": null, "guest_requests": 0,
            "vector": index, "backend": "net", "outputs": [outputs[*index]],
            "interactions": 9, "peak_live_agents": 2, "final_wires": 0, "retained_bytes": 64
        });
        text.push_str(&row.to_string());
        text.push('\n');
    }
    text
}

#[test]
fn complete_net_output_requires_every_ordered_single_output_row() {
    let complete = invocation(&net_report(&["i64:21", "i64:21"], &[0, 1]));
    let parsed = benchmark::parse_net_output(&complete, 2, "graph-id");
    assert!(parsed.is_ok());
    if let Ok(parsed) = parsed {
        assert_eq!(parsed.scores, vec![21, 21]);
        assert_eq!(parsed.interactions, vec![9, 9]);
    }
    let missing = invocation(&net_report(&["i64:21", "i64:21"], &[0]));
    assert_eq!(
        benchmark::parse_net_output(&missing, 2, "graph-id")
            .err()
            .map(|e| e.outcome),
        Some(Outcome::Invalid)
    );
    let reversed = invocation(&net_report(&["i64:21", "i64:21"], &[1, 0]));
    assert_eq!(
        benchmark::parse_net_output(&reversed, 2, "graph-id")
            .err()
            .map(|e| e.outcome),
        Some(Outcome::Invalid)
    );
    let duplicate = invocation(&net_report(&["i64:21", "i64:21"], &[0, 0]));
    assert_eq!(
        benchmark::parse_net_output(&duplicate, 2, "graph-id")
            .err()
            .map(|e| e.outcome),
        Some(Outcome::Invalid)
    );
    let extra = invocation(&net_report(&["i64:21", "i64:21"], &[0, 1, 0]));
    assert_eq!(
        benchmark::parse_net_output(&extra, 2, "graph-id")
            .err()
            .map(|e| e.outcome),
        Some(Outcome::Invalid)
    );
    let wrong_graph = invocation(&net_report(&["i64:21", "i64:21"], &[0, 1]));
    assert_eq!(
        benchmark::parse_net_output(&wrong_graph, 2, "other-graph")
            .err()
            .map(|e| e.outcome),
        Some(Outcome::Invalid)
    );
    let two_outputs = serde_json::json!({
        "schema": "noble-ngraph-report/v1", "command": "eval", "stage": "evaluation",
        "outcome": "normal", "code": null, "site": null, "guest_requests": 0,
        "graph": "graph-id", "snapshot": null, "backend": "net"
    });
    let row = serde_json::json!({
        "schema": "noble-ngraph-report/v1", "command": "eval", "stage": "evaluation",
        "outcome": "normal", "code": null, "site": null, "guest_requests": 0,
        "vector": 0, "backend": "net", "outputs": ["i64:21", "i64:22"],
        "interactions": 9, "peak_live_agents": 2, "final_wires": 0, "retained_bytes": 64
    });
    let malformed = format!("{}\n{}\n", two_outputs, row);
    assert_eq!(
        benchmark::parse_net_output(&invocation(&malformed), 1, "graph-id")
            .err()
            .map(|e| e.outcome),
        Some(Outcome::Invalid)
    );
}

#[test]
fn full_width_net_outputs_keep_every_i64_bit() {
    let output = net_report(
        &["i64:9223372036854775807", "i64:-9223372036854775808"],
        &[0, 1],
    );
    let parsed = benchmark::parse_net_output(&invocation(&output), 2, "graph-id");
    assert!(parsed.is_ok());
    if let Ok(parsed) = parsed {
        assert_eq!(parsed.scores, vec![i64::MAX, i64::MIN]);
    }
}

#[test]
fn host_rejects_wrong_arithmetic_and_operand_order() {
    let request = request();
    assert!(benchmark::validate_scores(&request, &[21, 21]).is_ok());
    assert_eq!(
        benchmark::mathematical_scores(&request).ok(),
        Some(vec![21, 21])
    );
    assert!(benchmark::validate_scores(&request, &[9, 21]).is_err());
    assert!(benchmark::validate_scores(&request, &[22, 21]).is_err());
}

#[test]
fn shared_support_is_not_counted_as_independent_evidence() {
    let mut request = request();
    let shared = request.candidates[0].support_ids.clone();
    request.candidates[1].support_ids = shared;
    let results = benchmark::rank_results(&request, &[21, 21], "sha256:test");
    let distinct_supports: std::collections::BTreeSet<&str> = results
        .iter()
        .flat_map(|result| result.support_ids.iter().map(String::as_str))
        .collect();
    assert_eq!(distinct_supports.len(), 1);
    assert!(
        results
            .iter()
            .all(|result| result.support_ids == vec!["support:tie-b"])
    );
}
