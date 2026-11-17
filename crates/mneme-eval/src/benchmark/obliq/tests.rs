use super::*;

const REVISION: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn fixture() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("temporary dataset");
    let task = root.path().join("analogues/math");
    std::fs::create_dir_all(task.join("corpus")).expect("corpus directory");
    std::fs::create_dir_all(task.join("queries+qrels")).expect("query directory");
    std::fs::write(
        task.join("corpus/corpus.jsonl"),
        concat!(
            "{\"_id\":\"excluded\",\"text\":\"query proof query proof query proof query proof excluded source text\"}\n",
            "{\"_id\":\"irrelevant\",\"text\":\"unrelated words in a source document with enough text for a stable excerpt\"}\n",
            "{\"_id\":\"gold-two\",\"text\":\"query proof strategy candidate has enough source text for a full excerpt\"}\n",
            "{\"_id\":\"gold-one\",\"text\":\"query abstract pattern candidate has enough source text for a full excerpt\"}\n"
        ),
    )
    .expect("corpus file");
    std::fs::write(
        task.join("queries+qrels/queries.jsonl"),
        "{\"_id\":\"q1\",\"text\":\"query proof\"}\n",
    )
    .expect("query file");
    std::fs::write(
        task.join("queries+qrels/qrels.tsv"),
        "query-id\tcorpus-id\tscore\nq1\tirrelevant\t0\nq1\tgold-two\t2\nq1\tgold-one\t1\n",
    )
    .expect("gold qrels");
    std::fs::write(
        task.join("queries+qrels/qrels_pool.tsv"),
        "query-id\tcorpus-id\tscore\nq1\tirrelevant\t2\nq1\tgold-two\t0\nq1\tgold-one\t1\n",
    )
    .expect("pooled qrels");
    std::fs::write(
        task.join("queries+qrels/per_query_excluded_ids.json"),
        "{\"q1\":[\"excluded\"]}\n",
    )
    .expect("exclusions");
    root
}

fn options(revision: &str, retrievers: Vec<super::super::Retriever>) -> super::super::Options {
    super::super::Options {
        dataset_revision: revision.to_owned(),
        retrievers,
        limit: None,
        ranked_depth: 2,
        generated_at: "2026-11-16T00:00:00Z".to_owned(),
    }
}

fn load(root: &std::path::Path, condition: Judgements, scope: CorpusScope) -> loader::TaskData {
    loader::load(root, Task::Math, condition, scope, REVISION).expect("valid fixture")
}

fn run_fixture(
    data_dir: &std::path::Path,
    task: Task,
    judgements: Judgements,
    corpus_scope: CorpusScope,
    options: &super::super::Options,
) -> Result<super::super::Report, String> {
    super::run(
        RunRequest {
            data_dir,
            task,
            judgements,
            corpus_scope,
            options,
        },
        &mut |_, _| {},
    )
}

#[test]
fn exclusions_are_applied_before_truncation_and_metrics_match_by_hand() {
    let ids = ["excluded", "irrelevant", "gold-two", "gold-one"];
    let order = [0, 1, 2, 3];
    let excluded = [String::from("excluded")];
    let filtered = ranking::without_excluded(&order, &ids, &excluded);
    assert_eq!(filtered, [1, 2, 3]);
    let labels = [
        ("irrelevant".to_owned(), 0),
        ("gold-two".to_owned(), 2),
        ("gold-one".to_owned(), 1),
    ]
    .into_iter()
    .collect();
    let judgements = super::super::metrics::Judgements::new(&labels);
    let metrics =
        super::super::metrics::score_ranking(&filtered, &ids, Some(&judgements), &[1, 2, 10]);
    assert_eq!(metrics["recall@1"], 0.0);
    assert_eq!(metrics["recall@2"], 0.5);
    assert_eq!(metrics["recall@10"], 1.0);
    let expected_ndcg = (2.0 / 3.0_f64.log2() + 1.0 / 2.0) / (2.0 + 1.0 / 3.0_f64.log2());
    assert!((metrics["ndcg@10"] - expected_ndcg).abs() < 1e-12);
    let result = super::super::result(
        super::super::Ranking {
            order: &filtered,
            status: "complete",
            reason: None,
            micros: 0,
        },
        &ids,
        2,
        required_metrics(super::super::metrics::score_ranking(
            &filtered,
            &ids,
            Some(&judgements),
            &K_VALUES,
        )),
    );
    assert_eq!(result.returned, 3);
    assert_eq!(result.ranked, ["irrelevant", "gold-two"]);
}

#[test]
fn duplicate_corpus_ids_are_refused() {
    let root = fixture();
    let path = root.path().join("analogues/math/corpus/corpus.jsonl");
    std::fs::write(
        &path,
        "{\"_id\":\"same\",\"text\":\"one\"}\n{\"_id\":\"same\",\"text\":\"two\"}\n",
    )
    .expect("replace corpus");
    let error = loader::load(
        root.path(),
        Task::Math,
        Judgements::Gold,
        CorpusScope::Full,
        REVISION,
    )
    .expect_err("duplicate ids must fail");
    assert!(error.contains("repeats corpus document id"));
}

#[test]
fn malformed_qrels_and_duplicate_judgements_are_refused() {
    let root = fixture();
    let path = root.path().join("analogues/math/queries+qrels/qrels.tsv");
    for body in [
        "query-id\tcorpus-id\tscore\nq1\tgold-two\n",
        "query-id\tcorpus-id\tscore\nq1\tmissing\t2\n",
        "query-id\tcorpus-id\tscore\nq1\tgold-two\tnot-a-number\n",
        "query-id\tcorpus-id\tscore\nq1\tgold-two\t-1\n",
        "query-id\tcorpus-id\tscore\nq1\tgold-two\t0\n",
        "query-id\tcorpus-id\tscore\nmissing-query\tgold-two\t2\n",
        "query-id\tcorpus-id\tscore\nq1\tgold-two\t2\nq1\tgold-two\t2\n",
        "query.id\tcorpus.id\tscore\nq1\tgold-two\t2\n",
    ] {
        std::fs::write(&path, body).expect("replace qrels");
        assert!(
            loader::load(
                root.path(),
                Task::Math,
                Judgements::Gold,
                CorpusScope::Full,
                REVISION,
            )
            .is_err(),
            "accepted malformed qrels: {body:?}"
        );
    }
}

#[test]
fn both_published_qrels_header_spellings_load() {
    let root = fixture();
    let path = root.path().join("analogues/math/queries+qrels/qrels.tsv");
    for header in ["query-id\tcorpus-id\tscore", "query_id\tcorpus_id\tscore"] {
        std::fs::write(&path, format!("{header}\nq1\tgold-one\t1\n")).expect("replace qrels");
        assert!(
            loader::load(
                root.path(),
                Task::Math,
                Judgements::Gold,
                CorpusScope::Full,
                REVISION,
            )
            .is_ok(),
            "refused the published header {header:?}"
        );
    }
}

#[test]
fn gold_pooled_revision_and_scope_have_separate_report_identities() {
    let root = fixture();
    let retrievers = vec![super::super::Retriever::Bm25SplitSpace];
    let gold = run_fixture(
        root.path(),
        Task::Math,
        Judgements::Gold,
        CorpusScope::Full,
        &options(REVISION, retrievers.clone()),
    )
    .expect("gold run");
    let pooled = run_fixture(
        root.path(),
        Task::Math,
        Judgements::Pooled,
        CorpusScope::Full,
        &options(REVISION, retrievers.clone()),
    )
    .expect("pooled run");
    assert_eq!(gold.condition.as_deref(), Some("gold"));
    assert_eq!(pooled.condition.as_deref(), Some("pooled"));
    assert_ne!(gold.preprocessing_sha256, pooled.preprocessing_sha256);
    assert_eq!(gold.exclusions_sha256, pooled.exclusions_sha256);
    assert_eq!(gold.corpus_scope.as_deref(), Some("full"));
    assert_eq!(gold.dataset_queries, 1);
    assert_eq!(gold.queries.len(), 1);
    assert_ne!(gold.inputs[2].sha256, pooled.inputs[2].sha256);
    assert_eq!(gold.candidate_input_sha256, pooled.candidate_input_sha256);
    let result = &gold.queries[0].results["bm25-split-space"];
    assert_eq!(result.returned, 3);
    assert_eq!(result.ranked.len(), 2);
    let other_revision = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let newer = run_fixture(
        root.path(),
        Task::Math,
        Judgements::Gold,
        CorpusScope::Full,
        &options(other_revision, retrievers.clone()),
    )
    .expect("different revision run");
    let reduced = run_fixture(
        root.path(),
        Task::Math,
        Judgements::Gold,
        CorpusScope::Reduced,
        &options(REVISION, retrievers),
    )
    .expect("reduced run");
    assert_ne!(
        gold.adapter.dataset_revision,
        newer.adapter.dataset_revision
    );
    assert_ne!(gold.candidate_input_sha256, newer.candidate_input_sha256);
    assert_eq!(reduced.corpus_scope.as_deref(), Some("reduced"));
    assert_ne!(gold.candidate_input_sha256, reduced.candidate_input_sha256);
}

#[test]
fn query_limit_keeps_the_full_dataset_denominator() {
    let root = fixture();
    let query_path = root
        .path()
        .join("analogues/math/queries+qrels/queries.jsonl");
    std::fs::write(
        &query_path,
        "{\"_id\":\"q1\",\"text\":\"query proof\"}\n{\"_id\":\"q2\",\"text\":\"abstract pattern\"}\n",
    )
    .expect("write two queries");
    let qrels_path = root.path().join("analogues/math/queries+qrels/qrels.tsv");
    std::fs::write(
        &qrels_path,
        "query-id\tcorpus-id\tscore\nq1\tgold-two\t2\nq2\tgold-one\t1\n",
    )
    .expect("write both query judgments");
    let mut run_options = options(REVISION, vec![super::super::Retriever::Bm25SplitSpace]);
    run_options.limit = Some(1);
    let report = run_fixture(
        root.path(),
        Task::Math,
        Judgements::Gold,
        CorpusScope::Full,
        &run_options,
    )
    .expect("limited run");
    assert_eq!(report.dataset_queries, 2);
    assert_eq!(report.queries.len(), 1);
    assert!(!report.complete);
}

#[test]
fn dataset_revision_requires_a_lowercase_commit_sha() {
    assert!(validate_revision(&"a".repeat(40)).is_ok());
    assert!(validate_revision(&"A".repeat(40)).is_err());
    assert!(validate_revision("not-a-commit").is_err());
}

#[test]
fn private_labels_do_not_change_candidate_indexes_or_rankings() {
    let root = fixture();
    let gold = load(root.path(), Judgements::Gold, CorpusScope::Full);
    let pooled = load(root.path(), Judgements::Pooled, CorpusScope::Full);
    let retrievers = [
        super::super::Retriever::Bm25SplitSpace,
        super::super::Retriever::MnemeLexical,
    ];
    let (first, first_ingest) = ranking::generate(&gold.corpus, &gold.queries, &retrievers);
    let (second, second_ingest) = ranking::generate(&pooled.corpus, &pooled.queries, &retrievers);
    assert_eq!(first_ingest.len(), 1);
    assert_eq!(second_ingest.len(), 1);
    assert_eq!(
        gold.candidate_input_sha256(REVISION, CorpusScope::Full, PREPROCESSING)
            .expect("gold candidate identity"),
        pooled
            .candidate_input_sha256(REVISION, CorpusScope::Full, PREPROCESSING)
            .expect("pooled candidate identity")
    );
    assert_eq!(first.len(), second.len());
    for (left, right) in first.iter().zip(second.iter()) {
        assert_eq!(left.retriever, right.retriever);
        assert_eq!(left.ranked.len(), right.ranked.len());
        for (left_result, right_result) in left.ranked.iter().zip(right.ranked.iter()) {
            assert_eq!(left_result.order, right_result.order);
            assert_eq!(left_result.status, right_result.status);
        }
    }
    let lexical = first
        .iter()
        .find(|set| set.retriever == super::super::Retriever::MnemeLexical)
        .expect("native lexical ranking");
    assert_eq!(lexical.ranked[0].status, "complete");
}

/// A wildchat-shaped dataset: two scripted duplicates masked task-wide.
fn wildchat_fixture(exclusion: &str, qrels: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("temporary dataset");
    let task = root.path().join("descriptive/wildchat");
    std::fs::create_dir_all(task.join("corpus")).expect("corpus directory");
    std::fs::create_dir_all(task.join("queries+qrels")).expect("query directory");
    std::fs::write(
        task.join("corpus/corpus.jsonl"),
        concat!(
            "{\"_id\":\"scripted-a\",\"text\":\"format error format error format error repeated scripted traffic\"}\n",
            "{\"_id\":\"scripted-b\",\"text\":\"format error format error copied scripted traffic again\"}\n",
            "{\"_id\":\"kept-gold\",\"text\":\"the reply kept a broken format error and never corrected it\"}\n",
            "{\"_id\":\"kept-other\",\"text\":\"an ordinary conversation about gardening and weather\"}\n"
        ),
    )
    .expect("corpus file");
    std::fs::write(
        task.join("queries+qrels/queries.jsonl"),
        "{\"_id\":\"w1\",\"text\":\"format error\"}\n{\"_id\":\"w2\",\"text\":\"scripted traffic\"}\n",
    )
    .expect("query file");
    std::fs::write(task.join("queries+qrels/qrels.tsv"), qrels).expect("gold qrels");
    std::fs::write(task.join("queries+qrels/excluded_ids.json"), exclusion).expect("exclusions");
    root
}

const WILDCHAT_EXCLUSION: &str = "{\"task\":\"wildchat\",\"rule\":\"conversations with 100+ verbatim copies\",\"min_copies\":100,\"n_docs\":2,\"doc_ids\":[\"scripted-b\",\"scripted-a\"]}";
const WILDCHAT_QRELS: &str = "query-id\tcorpus-id\tscore\nw1\tkept-gold\t1\nw2\tkept-gold\t1\n";

#[test]
fn task_wide_exclusions_mask_every_query_and_refuse_inconsistent_files() {
    let root = wildchat_fixture(WILDCHAT_EXCLUSION, WILDCHAT_QRELS);
    let report = run_fixture(
        root.path(),
        Task::Wildchat,
        Judgements::Gold,
        CorpusScope::Full,
        &options(REVISION, vec![super::super::Retriever::Bm25SplitSpace]),
    )
    .expect("task-wide exclusions load");
    assert_eq!(report.queries.len(), 2);
    for row in &report.queries {
        let result = &row.results["bm25-split-space"];
        assert!(
            !result
                .ranked
                .iter()
                .any(|id| id == "scripted-a" || id == "scripted-b"),
            "{} kept a task-wide exclusion: {:?}",
            row.id,
            result.ranked
        );
    }
    let refusals = [
        (
            WILDCHAT_EXCLUSION.replace("\"n_docs\":2", "\"n_docs\":3"),
            WILDCHAT_QRELS.to_owned(),
            "declares 3 documents",
        ),
        (
            WILDCHAT_EXCLUSION.replace("\"task\":\"wildchat\"", "\"task\":\"math\""),
            WILDCHAT_QRELS.to_owned(),
            "not wildchat",
        ),
        (
            WILDCHAT_EXCLUSION.replace("scripted-b", "missing-doc"),
            WILDCHAT_QRELS.to_owned(),
            "unknown document id",
        ),
        (
            WILDCHAT_EXCLUSION.to_owned(),
            format!("{WILDCHAT_QRELS}w1\tscripted-a\t1\n"),
            "which the task-wide exclusions remove",
        ),
    ];
    for (exclusion, qrels, expected) in refusals {
        let root = wildchat_fixture(&exclusion, &qrels);
        let error = loader::load(
            root.path(),
            Task::Wildchat,
            Judgements::Gold,
            CorpusScope::Full,
            REVISION,
        )
        .expect_err("an inconsistent task-wide exclusion is refused");
        assert!(error.contains(expected), "{error}");
    }
}

/// A dataset whose excluded document is the best lexical match for its query,
/// so a ranking scored before its exclusions would push the answer down.
fn decoy_fixture() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("temporary dataset");
    let task = root.path().join("analogues/math");
    std::fs::create_dir_all(task.join("corpus")).expect("corpus directory");
    std::fs::create_dir_all(task.join("queries+qrels")).expect("query directory");
    std::fs::write(
        task.join("corpus/corpus.jsonl"),
        concat!(
            "{\"_id\":\"decoy\",\"text\":\"zebra zebra zebra zebra crossing\"}\n",
            "{\"_id\":\"answer\",\"text\":\"a zebra answer with other words\"}\n",
            "{\"_id\":\"filler-one\",\"text\":\"unrelated filler words here\"}\n",
            "{\"_id\":\"filler-two\",\"text\":\"more unrelated filler words\"}\n",
            "{\"_id\":\"filler-three\",\"text\":\"still more filler text\"}\n",
            "{\"_id\":\"filler-four\",\"text\":\"the last filler document\"}\n"
        ),
    )
    .expect("corpus file");
    std::fs::write(
        task.join("queries+qrels/queries.jsonl"),
        "{\"_id\":\"q1\",\"text\":\"zebra\"}\n",
    )
    .expect("query file");
    for name in ["qrels.tsv", "qrels_pool.tsv"] {
        std::fs::write(
            task.join("queries+qrels").join(name),
            "query-id\tcorpus-id\tscore\nq1\tanswer\t1\n",
        )
        .expect("qrels");
    }
    std::fs::write(
        task.join("queries+qrels/per_query_excluded_ids.json"),
        "{\"q1\":[\"decoy\"]}\n",
    )
    .expect("exclusions");
    root
}

#[test]
fn a_run_scores_each_ranking_after_its_exclusions() {
    let root = decoy_fixture();
    let report = run_fixture(
        root.path(),
        Task::Math,
        Judgements::Gold,
        CorpusScope::Full,
        &options(REVISION, vec![super::super::Retriever::Bm25SplitSpace]),
    )
    .expect("run");
    let result = &report.queries[0].results["bm25-split-space"];
    assert_eq!(result.returned, 5, "the decoy is not returned");
    assert_eq!(result.ranked.first().map(String::as_str), Some("answer"));
    assert_eq!(result.metrics["recall@10"], 1.0);
    assert!(
        (result.metrics["ndcg@10"] - 1.0).abs() < 1e-12,
        "scored after the decoy was removed, the answer is first"
    );
}

#[test]
fn a_repeated_query_in_the_exclusion_file_is_refused() {
    let root = fixture();
    std::fs::write(
        root.path()
            .join("analogues/math/queries+qrels/per_query_excluded_ids.json"),
        "{\"q1\":[\"excluded\"],\"q1\":[]}\n",
    )
    .expect("exclusions");
    let refused = loader::load(
        root.path(),
        Task::Math,
        Judgements::Gold,
        CorpusScope::Full,
        REVISION,
    );
    assert!(
        matches!(&refused, Err(error) if error.contains("listed twice")),
        "a repeated query key is refused"
    );
}
