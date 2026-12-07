//! `mneme memory export-oracle-verdicts`: the read-only JSONL training export
//! of labeled `(hypothesis, bridge, verdict)` tuples over the oracle-verdict
//! fixture, its scope isolation, and its exclusion of forgotten artifacts.
#![allow(clippy::expect_used)] // test/fixture code fails by panic, not a production path

const SCOPE: &str = "project:oracle-lab";

fn run(args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()
        .expect("run mneme binary")
}

fn succeed(args: &[&str]) -> std::process::Output {
    let output = run(args);
    assert!(
        output.status.success(),
        "mneme {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn report(args: &[&str]) -> serde_json::Value {
    serde_json::from_slice(&succeed(args).stdout).expect("JSON report")
}

fn text(path: &std::path::Path) -> &str {
    path.to_str().expect("utf8 path")
}

fn id(number: u128) -> String {
    format!("{number:032x}")
}

fn head(root: &std::path::Path) -> String {
    report(&["workspace", "status", text(root)])["revision"]
        .as_str()
        .expect("revision")
        .to_owned()
}

fn repository() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A workspace seeded from `fixtures/oracle-verdicts/workspace-command.json`.
fn seeded(dir: &std::path::Path) -> std::path::PathBuf {
    let root = dir.join("workspace");
    let genesis = report(&["workspace", "init", text(&root)])["revision"].clone();
    let mut command: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            repository().join("fixtures/oracle-verdicts/workspace-command.json"),
        )
        .expect("fixture"),
    )
    .expect("fixture JSON");
    command["baseRevision"] = genesis;
    commit(&root, dir, "seed", &command);
    root
}

fn commit(root: &std::path::Path, dir: &std::path::Path, name: &str, command: &serde_json::Value) {
    let file = dir.join(format!("{name}.json"));
    std::fs::write(&file, command.to_string()).expect("command file");
    succeed(&["workspace", "commit", text(root), text(&file)]);
}

fn symbol(value: &str) -> serde_json::Value {
    serde_json::json!({ "t": "symbol", "v": value })
}

fn string(value: &str) -> serde_json::Value {
    serde_json::json!({ "t": "string", "v": value })
}

fn named(label: &str, fields: Vec<serde_json::Value>) -> serde_json::Value {
    serde_json::json!({ "t": "record", "label": symbol(label), "fields": fields })
}

fn dictionary(entries: &[(&str, serde_json::Value)]) -> serde_json::Value {
    serde_json::json!({
        "t": "dictionary",
        "entries": entries
            .iter()
            .map(|(key, value)| serde_json::json!({ "t": "entry", "key": symbol(key), "value": value }))
            .collect::<Vec<_>>(),
    })
}

fn properties(pairs: &[(&str, &str)]) -> serde_json::Value {
    dictionary(
        &pairs
            .iter()
            .map(|(key, value)| (*key, string(value)))
            .collect::<Vec<_>>(),
    )
}

fn local_ref(target: &str, kind: &str) -> serde_json::Value {
    named(
        "local-ref",
        vec![named("record-id", vec![string(target)]), symbol(kind)],
    )
}

/// One record in `(class, local)` with a fresh record and revision identity.
fn record(
    kind: &str,
    number: u128,
    (class, local): (&str, &str),
    payload: serde_json::Value,
) -> serde_json::Value {
    named(
        "mneme-record",
        vec![
            serde_json::json!({ "t": "int", "v": "1" }),
            symbol(kind),
            named("record-id", vec![string(&id(number))]),
            named("revision-id", vec![string(&id(number | 0xe000_0000))]),
            symbol("none"),
            named("scope", vec![symbol(class), string(local)]),
            named(
                "recorded-time",
                vec![
                    named("instant", vec![serde_json::json!({ "t": "int", "v": "1" })]),
                    serde_json::json!({ "t": "int", "v": "1" }),
                ],
            ),
            payload,
        ],
    )
}

fn entity(
    number: u128,
    scope: (&str, &str),
    entity_type: &str,
    label: &str,
    props: &[(&str, &str)],
) -> serde_json::Value {
    record(
        "entity",
        number,
        scope,
        dictionary(&[
            ("entity-type", symbol(entity_type)),
            ("label", string(label)),
            ("properties", properties(props)),
        ]),
    )
}

fn relation(
    number: u128,
    scope: (&str, &str),
    relation_type: &str,
    from: serde_json::Value,
    to: serde_json::Value,
) -> serde_json::Value {
    record(
        "relation",
        number,
        scope,
        dictionary(&[
            ("relation-type", symbol(relation_type)),
            ("from", from),
            ("to", to),
            ("properties", properties(&[("status", "proposed")])),
        ]),
    )
}

fn command(
    base: &str,
    (class, local): (&str, &str),
    key: &str,
    records: Vec<serde_json::Value>,
) -> serde_json::Value {
    serde_json::json!({
        "format": "mneme.workspace-command",
        "version": 1,
        "baseRevision": base,
        "actor": "oracle-lab-author",
        "scope": { "class": class, "local": local },
        "idempotencyKey": key,
        "records": records,
    })
}

/// Export one scope to stdout, returning the tuples and the stderr summary.
fn export(root: &std::path::Path, scope: &str) -> (Vec<serde_json::Value>, serde_json::Value) {
    let output = succeed(&[
        "memory",
        "export-oracle-verdicts",
        text(root),
        "--scope",
        scope,
    ]);
    let tuples = String::from_utf8(output.stdout)
        .expect("utf8 JSONL")
        .lines()
        .map(|line| serde_json::from_str(line).expect("one JSON object per line"))
        .collect();
    let summary = serde_json::from_slice(&output.stderr).expect("summary JSON");
    (tuples, summary)
}

fn ids(values: &serde_json::Value) -> Vec<String> {
    values
        .as_array()
        .expect("array")
        .iter()
        .map(|value| value["id"].as_str().expect("id").to_owned())
        .collect()
}

/// `(hypothesis, verdict, bridge, label)` of every tuple, in export order.
fn keys(tuples: &[serde_json::Value]) -> Vec<(String, String, String, String)> {
    tuples
        .iter()
        .map(|tuple| {
            let field = |path: &str| {
                tuple
                    .pointer(path)
                    .and_then(|v| v.as_str())
                    .expect(path)
                    .to_owned()
            };
            (
                field("/hypothesis/id"),
                field("/verdict/id"),
                field("/bridge/id"),
                field("/label"),
            )
        })
        .collect()
}

fn fixture_keys() -> Vec<(String, String, String, String)> {
    [
        (1, 0x28, 0x101, "falsified"),
        (2, 0x29, 0x103, "verified"),
        (3, 0x2a, 0x104, "inconclusive"),
        (5, 0x2d, 0x105, "falsified"),
    ]
    .into_iter()
    .map(|(hypothesis, verdict, bridge, label)| {
        (id(hypothesis), id(verdict), id(bridge), label.to_owned())
    })
    .collect()
}

#[test]
fn oracle_verdict_export_emits_exact_deterministic_tuples() {
    let temp = tempfile::tempdir().expect("temp");
    let root = seeded(temp.path());
    let (tuples, summary) = export(&root, SCOPE);
    assert_eq!(keys(&tuples), fixture_keys());
    assert_eq!(summary["schema"], "mneme.oracle-verdict-export.v1");
    assert_eq!(summary["tuples"], 4);
    assert_eq!(summary["withheld"], serde_json::json!([]));
    assert_eq!(summary["workspaceRevision"], head(&root).as_str());

    // `falsified_under(H, C)`: exactly (H1, C30) and (H5, C31).
    let falsified_under = tuples
        .iter()
        .flat_map(|tuple| {
            ids(&tuple["derived"]["falsified_under"])
                .into_iter()
                .map(|context| {
                    (
                        tuple["hypothesis"]["id"].as_str().expect("id").to_owned(),
                        context,
                    )
                })
        })
        .collect::<Vec<_>>();
    assert_eq!(falsified_under, vec![(id(1), id(0x1e)), (id(5), id(0x1f))]);

    // `open_hypothesis`: only the inconclusive H3 among verdict-bearing ones.
    let open = tuples
        .iter()
        .filter(|tuple| tuple["derived"]["open_hypothesis"] == true)
        .map(|tuple| tuple["hypothesis"]["label"].as_str().expect("label"))
        .collect::<Vec<_>>();
    assert_eq!(open, vec!["Cache eviction is neutral for retrieval"]);

    // `unblocked_retest_candidate(H, B, X)`: X2 already retested H1.
    let candidates = tuples
        .iter()
        .flat_map(|tuple| {
            tuple["derived"]["unblocked_retest_candidate"]
                .as_array()
                .expect("candidates")
                .iter()
                .map(|candidate| {
                    (
                        tuple["hypothesis"]["id"].as_str().expect("id").to_owned(),
                        candidate["blocker"]["id"]
                            .as_str()
                            .expect("blocker")
                            .to_owned(),
                        candidate["unblocker"]["id"]
                            .as_str()
                            .expect("unblocker")
                            .to_owned(),
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        candidates,
        vec![(id(1), id(10), id(20)), (id(5), id(11), id(22))]
    );

    let first = &tuples[0];
    assert_eq!(first["schema"], "mneme.oracle-verdict-export.v1");
    let mut verdict = first["verdict"].clone();
    let revision = verdict
        .as_object_mut()
        .and_then(|object| object.remove("revision"))
        .expect("verdict revision");
    assert!(
        first["provenance"]["revision_ids"]
            .as_array()
            .expect("revision ids")
            .contains(&revision)
    );
    assert_eq!(
        verdict,
        serde_json::json!({
            "id": id(0x28),
            "label": "Verdict 1",
            "oracle_kind": "counterexample-search",
            "artifact_digest": "sha256:a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1",
            "outcome": "falsified",
            "boundary_conditions": "context length >= 1M tokens",
            "status": "unreviewed",
        })
    );
    assert_eq!(first["bridge"]["relation_type"], "falsifies");
    assert_eq!(first["bridge"]["status"], "accepted");
    assert_eq!(ids(&first["boundary_condition"]), vec![id(0x1e)]);
    assert_eq!(ids(&first["denied_because"]), vec![id(10), id(12)]);
    assert_eq!(ids(&first["retested_with"]), vec![id(0x15)]);
    assert_eq!(
        first["precondition"][0]["mechanism"]["id"],
        id(0x32).as_str()
    );
    assert_eq!(first["precondition"][0]["context"]["id"], id(0x1e).as_str());
    assert_eq!(
        first["failure_mode"][0]["failure_mode"]["id"],
        id(0x33).as_str()
    );
    assert_eq!(first["mitigation"][0]["unblocker"]["id"], id(0x14).as_str());
    let mitigates = first["mitigates"]
        .as_array()
        .expect("mitigates")
        .iter()
        .map(|edge| {
            edge["unblocker"]["id"]
                .as_str()
                .expect("unblocker")
                .to_owned()
        })
        .collect::<Vec<_>>();
    assert_eq!(mitigates, vec![id(0x14), id(0x15)]);
    let cited = first["provenance"]["record_ids"]
        .as_array()
        .expect("record ids");
    for record in [1, 0x28, 0x101, 0x102, 0x107, 0x109, 0x10c, 0x110] {
        assert!(cited.contains(&id(record).into()), "{record:x} not cited");
    }
    assert_eq!(
        cited.len(),
        first["provenance"]["revision_ids"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default()
    );

    // Byte-identical on a second run, and `--output` writes the same lines to
    // a new file only.
    let first_run = succeed(&[
        "memory",
        "export-oracle-verdicts",
        text(&root),
        "--scope",
        SCOPE,
    ]);
    let second_run = succeed(&[
        "memory",
        "export-oracle-verdicts",
        text(&root),
        "--scope",
        SCOPE,
    ]);
    assert_eq!(first_run.stdout, second_run.stdout);
    let file = temp.path().join("verdicts.jsonl");
    let written = report(&[
        "memory",
        "export-oracle-verdicts",
        text(&root),
        "--scope",
        SCOPE,
        "--output",
        text(&file),
    ]);
    assert_eq!(written["tuples"], 4);
    assert_eq!(std::fs::read(&file).expect("output file"), first_run.stdout);
    let overwrite = run(&[
        "memory",
        "export-oracle-verdicts",
        text(&root),
        "--scope",
        SCOPE,
        "--output",
        text(&file),
    ]);
    assert!(
        !overwrite.status.success(),
        "an existing output must be refused"
    );

    let limited = succeed(&[
        "memory",
        "export-oracle-verdicts",
        text(&root),
        "--scope",
        SCOPE,
        "--limit",
        "2",
    ]);
    let summary: serde_json::Value = serde_json::from_slice(&limited.stderr).expect("summary");
    assert_eq!(summary["truncated"], true);
    assert_eq!(String::from_utf8_lossy(&limited.stdout).lines().count(), 2);
}

#[test]
fn oracle_verdict_export_reads_only_its_scope_and_withholds_invalid_verdicts() {
    let temp = tempfile::tempdir().expect("temp");
    let root = seeded(temp.path());
    let other = ("project", "other-lab");
    let hypothesis = || local_ref(&id(0x301), "entity");
    commit(
        &root,
        temp.path(),
        "other",
        &command(
            &head(&root),
            other,
            "other-lab-seed",
            vec![
                entity(0x301, other, "hypothesis", "Private hypothesis", &[]),
                entity(
                    0x302,
                    other,
                    "oracle_verdict",
                    "Private verdict",
                    &[
                        ("oracle_kind", "lean-proof"),
                        ("artifact_digest", "sha256:ff"),
                        ("outcome", "verified"),
                        ("boundary_conditions", "none"),
                    ],
                ),
                entity(
                    0x303,
                    other,
                    "oracle_verdict",
                    "Mislabelled verdict",
                    &[
                        ("oracle_kind", "lean-proof"),
                        ("artifact_digest", "sha256:ee"),
                        ("outcome", "verified"),
                    ],
                ),
                relation(
                    0x304,
                    other,
                    "verifies",
                    local_ref(&id(0x302), "entity"),
                    hypothesis(),
                ),
                relation(
                    0x305,
                    other,
                    "falsifies",
                    local_ref(&id(0x303), "entity"),
                    hypothesis(),
                ),
            ],
        ),
    );

    let (tuples, summary) = export(&root, SCOPE);
    assert_eq!(keys(&tuples), fixture_keys(), "another scope leaked in");
    assert_eq!(summary["withheld"], serde_json::json!([]));

    let (other_tuples, other_summary) = export(&root, "project:other-lab");
    assert_eq!(
        keys(&other_tuples),
        vec![(id(0x301), id(0x302), id(0x304), "verified".to_owned())]
    );
    assert_eq!(other_tuples[0]["verdict"]["status"], "unreviewed");
    assert_eq!(other_tuples[0]["bridge"]["status"], "proposed");
    assert_eq!(
        other_summary["withheld"],
        serde_json::json!([{
            "bridge": id(0x305),
            "verdict": id(0x303),
            "hypothesis": id(0x301),
            "reason": "verdict outcome disagrees with its bridge relation type",
        }])
    );
    assert!(
        other_tuples
            .iter()
            .all(|tuple| tuple["scope"] == "project:other-lab")
    );
}

#[test]
fn oracle_verdict_export_excludes_labels_whose_artifact_was_forgotten() {
    let temp = tempfile::tempdir().expect("temp");
    let root = seeded(temp.path());
    std::fs::create_dir_all(root.join("working/docs")).expect("working docs");
    std::fs::write(
        root.join("working/docs/artifact.adoc"),
        "= Oracle artifact\n\nCounterexample transcript for verdict 5.\n",
    )
    .expect("artifact");
    let imported = report(&[
        "document",
        "import",
        text(&root),
        "docs/artifact.adoc",
        "--scope",
        SCOPE,
        "--actor",
        "oracle-lab-author",
        "--idempotency-key",
        "artifact-import",
    ]);
    let source = imported["source"]
        .as_str()
        .expect("source record")
        .to_owned();
    let lab = ("project", "oracle-lab");
    commit(
        &root,
        temp.path(),
        "artifact-link",
        &command(
            &head(&root),
            lab,
            "artifact-link",
            vec![relation(
                0x200,
                lab,
                "artifact_source",
                local_ref(&id(0x2d), "entity"),
                local_ref(&source, "source-revision"),
            )],
        ),
    );
    let (linked, _) = export(&root, SCOPE);
    assert_eq!(keys(&linked), fixture_keys());
    let h5 = linked.last().expect("H5 tuple");
    assert_eq!(
        h5["provenance"]["artifact_sources"],
        serde_json::json!([source])
    );
    assert!(
        h5["provenance"]["record_ids"]
            .as_array()
            .expect("record ids")
            .contains(&id(0x200).into())
    );

    let forgotten = report(&[
        "memory",
        "retain",
        text(&root),
        "forget",
        "--scope",
        SCOPE,
        "--actor",
        "oracle-lab-author",
        "--idempotency-key",
        "forget-artifact",
        "--source",
        &source,
    ]);
    assert_eq!(forgotten["operationKind"], "forget");

    let (tuples, summary) = export(&root, SCOPE);
    assert_eq!(summary["eligibilityGeneration"], 2, "{summary}");
    let mut expected = fixture_keys();
    expected.pop();
    assert_eq!(
        keys(&tuples),
        expected,
        "a forgotten artifact's label was exported"
    );
    assert_eq!(
        summary["withheld"],
        serde_json::json!([{
            "bridge": id(0x105),
            "verdict": id(0x2d),
            "hypothesis": id(5),
            "reason": "verdict artifact source is no longer present (forgotten or erased)",
        }])
    );
    assert!(
        tuples
            .iter()
            .all(|tuple| tuple["eligibility_generation"] == 2)
    );
}
