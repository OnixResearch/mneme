//! End-to-end runs of the retrieval benchmark adapters on miniature datasets in
//! each upstream format.
#![allow(unknown_lints, no_unwrap)] // test/fixture code fails by panic
#![allow(clippy::unwrap_used, clippy::expect_used)]

fn options(limit: Option<usize>) -> mneme_eval::benchmark::Options {
    mneme_eval::benchmark::Options {
        dataset_revision: "test@0".to_owned(),
        retrievers: mneme_eval::benchmark::Retriever::ALL.to_vec(),
        limit,
        ranked_depth: 0,
        generated_at: "2026-11-13T00:00:00Z".to_owned(),
    }
}

fn turn(role: &str, content: &str, has_answer: Option<bool>) -> serde_json::Value {
    let mut turn = serde_json::json!({ "role": role, "content": content });
    if let Some(label) = has_answer {
        turn["has_answer"] = serde_json::json!(label);
    }
    turn
}

/// Three questions: two answerable, one abstention.
fn longmemeval_file(directory: &std::path::Path) -> std::path::PathBuf {
    let haystack = serde_json::json!([
        [
            turn("user", "I adopted a greyhound named Comet", None),
            turn("assistant", "Lovely", None)
        ],
        [
            turn("user", "My sister moved to Lisbon in May", Some(true)),
            turn("assistant", "Exciting", None),
            turn("user", "She works at a bakery", Some(false))
        ],
        [turn("user", "The kettle is broken again", None)]
    ]);
    let question = |id: &str, kind: &str, text: &str| {
        serde_json::json!({
            "question_id": id,
            "question_type": kind,
            "question": text,
            "answer": "Lisbon",
            "question_date": "2023/06/01 (Thu) 10:00",
            "haystack_session_ids": ["s_1", "answer_x_1", "s_2"],
            "haystack_dates": ["2023/05/01", "2023/05/02", "2023/05/03"],
            "haystack_sessions": haystack,
            "answer_session_ids": ["answer_x_1"]
        })
    };
    let data = serde_json::json!([
        question("q1", "single-session-user", "Where did my sister move?"),
        question(
            "q2",
            "knowledge-update",
            "Which city did my sister move to in May?"
        ),
        question(
            "q3_abs",
            "single-session-user",
            "Where did my brother move?"
        )
    ]);
    let path = directory.join("longmemeval.json");
    std::fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    path
}

#[test]
fn longmemeval_ranks_every_question_and_averages_the_answerable_ones() {
    let directory = tempfile::tempdir().unwrap();
    let path = longmemeval_file(directory.path());
    let report = mneme_eval::benchmark::longmemeval::run(
        &path,
        mneme_eval::benchmark::longmemeval::Granularity::Session,
        &options(None),
        &mut |_, _| {},
    )
    .unwrap();
    assert!(report.complete, "{:?}", report.incomplete_reasons);
    assert_eq!(report.queries.len(), 3);
    assert_eq!(report.exclusions.get("abstention"), Some(&1));
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(
        report.inputs[0].sha256,
        mneme_core::ContentDigest::of_source_bytes_with(&bytes, mneme_core::HashAlgorithm::Sha256)
            .to_hex()
    );
    for summary in &report.retrievers {
        assert_eq!(summary.averaged, 2, "{}", summary.id);
    }
    let lexical = &report.queries[0].results["mneme-lexical"];
    assert_eq!(lexical.status, "complete");
    assert_eq!(
        lexical.ranked.first().map(String::as_str),
        Some("answer_x_1")
    );
    assert!((lexical.metrics["session/recall_all@1"] - 1.0).abs() < 1e-12);
}

#[test]
fn longmemeval_turns_are_scored_at_turn_and_session_level() {
    let directory = tempfile::tempdir().unwrap();
    let path = longmemeval_file(directory.path());
    let report = mneme_eval::benchmark::longmemeval::run(
        &path,
        mneme_eval::benchmark::longmemeval::Granularity::Turn,
        &options(None),
        &mut |_, _| {},
    )
    .unwrap();
    let bm25 = &report.queries[0].results["bm25-mneme-terms"];
    // User turns only; the unlabelled turn of the answer session is renamed.
    let mut ranked = bm25.ranked.clone();
    ranked.sort();
    assert_eq!(
        ranked,
        vec!["answer_x_1_1", "noans_x_1_3", "s_1_1", "s_2_1"]
    );
    assert!(bm25.metrics.contains_key("turn/ndcg_any@50"));
    assert!(bm25.metrics.contains_key("session/ndcg_any@50"));
}

#[test]
fn a_limited_run_is_incomplete() {
    let directory = tempfile::tempdir().unwrap();
    let path = longmemeval_file(directory.path());
    let report = mneme_eval::benchmark::longmemeval::run(
        &path,
        mneme_eval::benchmark::longmemeval::Granularity::Session,
        &options(Some(1)),
        &mut |_, _| {},
    )
    .unwrap();
    assert!(!report.complete);
    assert_eq!(report.queries.len(), 1);
    assert_eq!(report.dataset_queries, 3);
    assert!(
        report.incomplete_reasons[0].contains("1 of 3"),
        "{:?}",
        report.incomplete_reasons
    );
}

#[test]
fn identical_inputs_give_identical_rankings_and_metrics() {
    let directory = tempfile::tempdir().unwrap();
    let path = longmemeval_file(directory.path());
    let run = || {
        let mut report = mneme_eval::benchmark::longmemeval::run(
            &path,
            mneme_eval::benchmark::longmemeval::Granularity::Turn,
            &options(None),
            &mut |_, _| {},
        )
        .unwrap();
        for row in &mut report.queries {
            for result in row.results.values_mut() {
                result.micros = 0;
            }
        }
        report.queries
    };
    assert_eq!(run(), run());
}

fn write_lines(path: &std::path::Path, lines: &[serde_json::Value]) {
    let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
    std::fs::write(path, text).unwrap();
}

/// Two scenes sharing one corpus file, two subsets.
fn lmeb_task(root: &std::path::Path) -> std::path::PathBuf {
    let task = root.join("Mini");
    for subset in ["single_hop", "temporal"] {
        std::fs::create_dir_all(task.join(subset)).unwrap();
    }
    let document =
        |id: &str, text: &str| serde_json::json!({ "id": id, "title": "", "text": text });
    write_lines(
        &task.join("corpus.jsonl"),
        &[
            document("scene_0_t1", "Caroline went to a pottery class"),
            document("scene_0_t2", "Melanie painted a sunrise"),
            document("scene_1_t1", "Caroline adopted a puppy"),
        ],
    );
    write_lines(
        &task.join("candidates.jsonl"),
        &[
            serde_json::json!({ "scene_id": "scene_0", "candidate_doc_ids": ["scene_0_t1", "scene_0_t2"] }),
            serde_json::json!({ "scene_id": "scene_1", "candidate_doc_ids": ["scene_1_t1"] }),
        ],
    );
    write_lines(
        &task.join("single_hop/queries.jsonl"),
        &[
            serde_json::json!({ "id": "scene_0_q_0", "text": "What did Caroline do?" }),
            serde_json::json!({ "id": "scene_1_q_0", "text": "What did Caroline adopt?" }),
        ],
    );
    std::fs::write(
        task.join("single_hop/qrels.tsv"),
        "scene_0_q_0\tscene_0_t1\t1\nscene_1_q_0\tscene_1_t1\t1\n",
    )
    .unwrap();
    write_lines(
        &task.join("temporal/queries.jsonl"),
        &[serde_json::json!({ "id": "scene_0_q_1", "text": "When did Melanie paint?" })],
    );
    std::fs::write(task.join("temporal/qrels.tsv"), "").unwrap();
    task
}

#[test]
fn lmeb_ranks_only_the_scene_candidates() {
    let directory = tempfile::tempdir().unwrap();
    let task = lmeb_task(directory.path());
    let report = mneme_eval::benchmark::lmeb::run(&task, &options(None), &mut |_, _| {}).unwrap();
    assert_eq!(report.task.as_deref(), Some("Mini"));
    assert_eq!(report.queries.len(), 3);
    let first = &report.queries[0];
    assert_eq!(first.scene.as_deref(), Some("scene_0"));
    for result in first.results.values() {
        assert!(
            result.ranked.iter().all(|id| id.starts_with("scene_0_")),
            "{:?}",
            result.ranked
        );
    }
    let lexical = &first.results["mneme-lexical"];
    assert_eq!(
        lexical.ranked.first().map(String::as_str),
        Some("scene_0_t1")
    );
    assert!((lexical.metrics["ndcg@10"] - 1.0).abs() < 1e-12);
}

#[test]
fn lmeb_queries_without_a_relevant_label_are_kept_but_not_averaged() {
    let directory = tempfile::tempdir().unwrap();
    let task = lmeb_task(directory.path());
    let report = mneme_eval::benchmark::lmeb::run(&task, &options(None), &mut |_, _| {}).unwrap();
    let unlabelled = report
        .queries
        .iter()
        .find(|row| row.id == "scene_0_q_1")
        .unwrap();
    assert_eq!(unlabelled.excluded.as_deref(), Some("no-relevance"));
    let summary = &report.retrievers[0];
    assert_eq!(summary.averaged, 2);
    assert_eq!(
        summary.subsets.len(),
        1,
        "only single_hop has labelled queries"
    );
    assert_eq!(report.exclusions.get("no-relevance"), Some(&1));
}

#[test]
fn lmeb_reads_per_subset_corpora() {
    let directory = tempfile::tempdir().unwrap();
    let task = directory.path().join("PerSubset");
    let subset = task.join("only");
    std::fs::create_dir_all(&subset).unwrap();
    write_lines(
        &subset.join("corpus.jsonl"),
        &[serde_json::json!({ "id": "scene_0_d", "text": "the meeting moved to Friday" })],
    );
    write_lines(
        &subset.join("candidates.jsonl"),
        &[serde_json::json!({ "scene_id": "scene_0", "candidate_doc_ids": ["scene_0_d"] })],
    );
    write_lines(
        &subset.join("queries.jsonl"),
        &[serde_json::json!({ "id": "scene_0_q_0", "text": "When is the meeting?" })],
    );
    std::fs::write(subset.join("qrels.tsv"), "scene_0_q_0\tscene_0_d\t1\n").unwrap();
    let report = mneme_eval::benchmark::lmeb::run(&task, &options(None), &mut |_, _| {}).unwrap();
    assert!(report.complete, "{:?}", report.incomplete_reasons);
    assert_eq!(report.inputs.len(), 4);
    let lexical = &report.queries[0].results["mneme-lexical"];
    assert!((lexical.metrics["recall@1"] - 1.0).abs() < 1e-12);
}

#[test]
fn a_candidate_missing_from_the_corpus_is_refused() {
    let directory = tempfile::tempdir().unwrap();
    let task = lmeb_task(directory.path());
    write_lines(
        &task.join("candidates.jsonl"),
        &[serde_json::json!({ "scene_id": "scene_0", "candidate_doc_ids": ["scene_9_t1"] })],
    );
    let error = mneme_eval::benchmark::lmeb::run(&task, &options(None), &mut |_, _| {})
        .err()
        .unwrap();
    assert!(error.contains("scene_9_t1"), "{error}");
}
