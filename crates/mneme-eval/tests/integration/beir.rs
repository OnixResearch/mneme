//! End-to-end BEIR-format retrieval runs against a miniature shared corpus.
#![allow(unknown_lints, no_unwrap)] // test/fixture code fails by panic
#![allow(clippy::unwrap_used, clippy::expect_used)]

fn options(limit: Option<usize>) -> mneme_eval::benchmark::Options {
    mneme_eval::benchmark::Options {
        dataset_revision: "scifact-local-test@1".to_owned(),
        retrievers: mneme_eval::benchmark::Retriever::ALL.to_vec(),
        limit,
        ranked_depth: 0,
        generated_at: "2026-11-13T00:00:00Z".to_owned(),
    }
}

fn write_lines(path: &std::path::Path, lines: &[serde_json::Value]) {
    let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
    std::fs::write(path, text).unwrap();
}

fn document(id: &str, title: &str, text: &str) -> serde_json::Value {
    serde_json::json!({ "_id": id, "title": title, "text": text })
}

fn query(id: &str, text: &str) -> serde_json::Value {
    serde_json::json!({ "_id": id, "text": text })
}

/// Three judged queries share a corpus; two identical queries have different labels.
fn dataset_dir(root: &std::path::Path) -> std::path::PathBuf {
    let task = root.join("SciFact");
    std::fs::create_dir_all(task.join("qrels")).unwrap();
    write_lines(
        &task.join("corpus.jsonl"),
        &[
            document("d-high", "helium", "helium"),
            document("d-distractor", "garden", "garden"),
            document("d-low", "neon", "neon"),
        ],
    );
    write_lines(
        &task.join("queries.jsonl"),
        &[
            query("q2", "helium"),
            query("q-unjudged", "unlabelled query"),
            query("q1", "garden"),
            query("q3", "garden"),
        ],
    );
    std::fs::write(
        task.join("qrels/test.tsv"),
        "query-id\tcorpus-id\tscore\nq2\td-high\t2\nq2\td-low\t1\nq1\td-distractor\t1\nq3\td-high\t1\n",
    )
    .unwrap();
    task
}

fn run(
    task: &std::path::Path,
    limit: Option<usize>,
) -> Result<mneme_eval::benchmark::Report, String> {
    mneme_eval::benchmark::beir::run(task, "test", &options(limit), &mut |_, _| {})
}

#[test]
fn ranks_the_full_shared_corpus_in_query_order_and_scores_graded_qrels() {
    let directory = tempfile::tempdir().unwrap();
    let task = dataset_dir(directory.path());
    let report = run(&task, None).unwrap();

    assert!(report.complete, "{:?}", report.incomplete_reasons);
    assert_eq!(report.dataset_queries, 3);
    assert_eq!(report.queries.len(), 3);
    assert_eq!(report.queries[0].id, "q2");
    assert_eq!(report.queries[1].id, "q1");
    assert_eq!(report.inputs.len(), 3);
    for input in &report.inputs {
        let bytes = std::fs::read(&input.path).unwrap();
        assert_eq!(
            input.sha256,
            mneme_core::ContentDigest::of_source_bytes_with(
                &bytes,
                mneme_core::HashAlgorithm::Sha256,
            )
            .to_hex()
        );
    }
    let expected_ids = ["d-distractor", "d-high", "d-low"]
        .map(|id| id.to_owned())
        .to_vec();
    for result in report.queries[0].results.values() {
        assert!(result.ranked.iter().all(|id| expected_ids.contains(id)));
    }
    for retriever in ["bm25-split-space", "bm25-mneme-terms"] {
        let result = &report.queries[0].results[retriever];
        assert_eq!(result.returned, expected_ids.len());
        let mut ranked = result.ranked.clone();
        ranked.sort();
        assert_eq!(ranked, expected_ids);
        assert_eq!(result.ranked.first().map(String::as_str), Some("d-high"));
        assert!((result.metrics["ndcg@1"] - 1.0).abs() < 1e-12);
        assert!((result.metrics["recall@1"] - 0.5).abs() < 1e-12);
        assert!((result.metrics["rcap@1"] - 1.0).abs() < 1e-12);
        let graded = 2.5 / (2.0 + 1.0 / 3.0_f64.log2());
        assert!((result.metrics["ndcg@10"] - graded).abs() < 1e-12);
    }
    for (retriever, first) in &report.queries[1].results {
        let differently_judged = &report.queries[2].results[retriever];
        assert_eq!(first.ranked, differently_judged.ranked);
        assert_eq!(
            differently_judged.ranked.first().map(String::as_str),
            Some("d-distractor")
        );
        assert_eq!(first.metrics["ndcg@1"], 1.0);
        assert_eq!(differently_judged.metrics["ndcg@1"], 0.0);
    }
}

#[test]
fn a_limited_run_keeps_its_subset_and_is_incomplete() {
    let directory = tempfile::tempdir().unwrap();
    let task = dataset_dir(directory.path());
    let report = run(&task, Some(1)).unwrap();

    assert!(!report.complete);
    assert_eq!(report.dataset_queries, 3);
    assert_eq!(report.queries.len(), 1);
    assert_eq!(report.queries[0].id, "q2");
}

#[test]
fn duplicate_corpus_and_query_ids_are_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let task = dataset_dir(directory.path());
    write_lines(
        &task.join("corpus.jsonl"),
        &[
            document("d-high", "helium", "helium"),
            document("d-high", "other", "other"),
        ],
    );
    assert!(
        run(&task, None)
            .unwrap_err()
            .contains("repeats corpus document id")
    );

    let directory = tempfile::tempdir().unwrap();
    let task = dataset_dir(directory.path());
    write_lines(
        &task.join("queries.jsonl"),
        &[query("q2", "helium"), query("q2", "garden")],
    );
    assert!(run(&task, None).unwrap_err().contains("repeats query id"));
}

#[test]
fn malformed_files_and_missing_qrels_references_are_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let task = dataset_dir(directory.path());
    std::fs::write(task.join("qrels/test.tsv"), "query-id corpus-id score\n").unwrap();
    assert!(
        run(&task, None)
            .unwrap_err()
            .contains("invalid qrels header")
    );

    let directory = tempfile::tempdir().unwrap();
    let task = dataset_dir(directory.path());
    std::fs::write(
        task.join("qrels/test.tsv"),
        "query-id\tcorpus-id\tscore\nq-missing\td-high\t2\n",
    )
    .unwrap();
    assert!(
        run(&task, None)
            .unwrap_err()
            .contains("references missing query id")
    );

    let directory = tempfile::tempdir().unwrap();
    let task = dataset_dir(directory.path());
    std::fs::write(
        task.join("qrels/test.tsv"),
        "query-id\tcorpus-id\tscore\nq2\td-missing\t2\n",
    )
    .unwrap();
    assert!(
        run(&task, None)
            .unwrap_err()
            .contains("references missing corpus id")
    );
}

#[test]
fn conflicting_qrels_and_empty_relevant_sets_are_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let task = dataset_dir(directory.path());
    std::fs::write(
        task.join("qrels/test.tsv"),
        "query-id\tcorpus-id\tscore\nq2\td-high\t2\nq2\td-high\t1\nq1\td-distractor\t1\n",
    )
    .unwrap();
    assert!(
        run(&task, None)
            .unwrap_err()
            .contains("conflicts with an earlier qrel")
    );

    let directory = tempfile::tempdir().unwrap();
    let task = dataset_dir(directory.path());
    std::fs::write(
        task.join("qrels/test.tsv"),
        "query-id\tcorpus-id\tscore\nq2\td-high\t0\nq1\td-distractor\t1\n",
    )
    .unwrap();
    assert!(run(&task, None).unwrap_err().contains("empty relevant set"));
}

#[test]
fn negative_relevance_scores_are_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let task = dataset_dir(directory.path());
    std::fs::write(
        task.join("qrels/test.tsv"),
        "query-id\tcorpus-id\tscore\nq2\td-high\t-1\nq1\td-distractor\t1\n",
    )
    .unwrap();
    assert!(
        run(&task, None)
            .unwrap_err()
            .contains("negative relevance score")
    );
}
