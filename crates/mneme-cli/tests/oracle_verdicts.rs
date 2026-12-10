//! `mneme memory export-oracle-verdicts`: the read-only JSONL training export
//! of labeled `(hypothesis, bridge, verdict)` tuples over the oracle-verdict
//! fixture, its scope isolation, its exclusion of forgotten artifacts, its
//! authoritative-provenance rule, receipt validation, and derived-label
//! isolation.
#![cfg_attr(dylint_lib = "octet", feature(register_tool), register_tool(octet))]

const SCOPE: &str = "project:oracle-lab";

type TestResult = Result<(), Box<dyn std::error::Error>>;
type TupleKey = (String, String, String, String);

fn invalid(message: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, message.to_owned())
}

fn run(args: &[&str]) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    Ok(std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()?)
}

fn succeed(args: &[&str]) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    let output = run(args)?;
    assert!(
        output.status.success(),
        "mneme {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(output)
}

fn report(args: &[&str]) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    Ok(serde_json::from_slice(&succeed(args)?.stdout)?)
}

fn text(path: &std::path::Path) -> Result<&str, Box<dyn std::error::Error>> {
    path.to_str()
        .ok_or_else(|| "path is not valid UTF-8".into())
}

fn id(number: u128) -> String {
    format!("{number:032x}")
}

/// The repeating unit of a synthetic digest body.
struct Unit<'a>(&'a str);

fn digest(algorithm: &str, unit: Unit<'_>) -> String {
    let mut digits = String::new();
    while digits.len() < 64 {
        digits.push_str(unit.0);
    }
    let digits = digits.get(..64).unwrap_or_default();
    format!("{algorithm}:{digits}")
}

fn field<'a>(
    value: &'a serde_json::Value,
    path: &str,
) -> Result<&'a str, Box<dyn std::error::Error>> {
    value
        .pointer(path)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| invalid(&format!("missing string at {path}")).into())
}

fn head(root: &std::path::Path) -> Result<String, Box<dyn std::error::Error>> {
    let status = report(&["workspace", "status", text(root)?])?;
    Ok(field(&status, "/revision")?.to_owned())
}

fn repository() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A workspace seeded from `fixtures/oracle-verdicts/workspace-command.json`.
fn seeded(dir: &std::path::Path) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let root = dir.join("workspace");
    let genesis = report(&["workspace", "init", text(&root)?])?["revision"].clone();
    let mut command: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(
        repository().join("fixtures/oracle-verdicts/workspace-command.json"),
    )?)?;
    command["baseRevision"] = genesis;
    commit(&root, dir, "seed", &command)?;
    Ok(root)
}

fn commit(
    root: &std::path::Path,
    dir: &std::path::Path,
    name: &str,
    command: &serde_json::Value,
) -> Result<(), Box<dyn std::error::Error>> {
    let file = dir.join(format!("{name}.json"));
    std::fs::write(&file, command.to_string())?;
    succeed(&["workspace", "commit", text(root)?, text(&file)?])?;
    Ok(())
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
    let entries = pairs
        .iter()
        .map(|(key, value)| (*key, string(value)))
        .collect::<Vec<_>>();
    dictionary(&entries)
}

fn typed_properties(entries: &[(&str, serde_json::Value)]) -> serde_json::Value {
    dictionary(entries)
}

/// The reference kind a local, pinned, or unresolved ref names.
#[derive(Clone, Copy)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum RefKind {
    Entity,
    SourceRevision,
}

impl RefKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Entity => "entity",
            Self::SourceRevision => "source-revision",
        }
    }
}

fn local_ref(target: &str, kind: RefKind) -> serde_json::Value {
    named(
        "local-ref",
        vec![
            named("record-id", vec![string(target)]),
            symbol(kind.as_str()),
        ],
    )
}

/// The revision a pinned ref names.
struct Revision<'a>(&'a str);

fn pinned_ref(target: &str, revision: Revision<'_>, kind: RefKind) -> serde_json::Value {
    named(
        "pinned-ref",
        vec![
            named("record-id", vec![string(target)]),
            named("revision-id", vec![string(revision.0)]),
            symbol(kind.as_str()),
        ],
    )
}

/// Why an unresolved ref cannot resolve.
struct Reason<'a>(&'a str);

fn unresolved_ref(target: &str, kind: RefKind, reason: Reason<'_>) -> serde_json::Value {
    named(
        "unresolved-ref",
        vec![
            named("record-id", vec![string(target)]),
            symbol(kind.as_str()),
            string(reason.0),
        ],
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

/// A human label for a seeded entity, a typed role beside the ids.
struct Label<'a>(&'a str);

fn entity_with(
    number: u128,
    scope: (&str, &str),
    entity_type: &str,
    label: Label<'_>,
    properties: serde_json::Value,
) -> serde_json::Value {
    record(
        "entity",
        number,
        scope,
        dictionary(&[
            ("entity-type", symbol(entity_type)),
            ("label", string(label.0)),
            ("properties", properties),
        ]),
    )
}

fn entity(
    number: u128,
    scope: (&str, &str),
    entity_type: &str,
    label: Label<'_>,
    props: &[(&str, &str)],
) -> serde_json::Value {
    entity_with(number, scope, entity_type, label, properties(props))
}

/// The newest revision of a record and the revision it supersedes.
struct RevisionChange {
    revision: u128,
    predecessor: u128,
}

/// Reuse a record's envelope with a new revision that names `predecessor`.
fn revised_record(mut record: serde_json::Value, change: RevisionChange) -> serde_json::Value {
    record["fields"][3] = named("revision-id", vec![string(&id(change.revision))]);
    record["fields"][4] = named("revision-id", vec![string(&id(change.predecessor))]);
    record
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

/// The idempotency key of a seeded workspace command.
struct IdempotencyKey<'a>(&'a str);

fn command(
    base: &str,
    (class, local): (&str, &str),
    key: IdempotencyKey<'_>,
    records: Vec<serde_json::Value>,
) -> serde_json::Value {
    serde_json::json!({
        "format": "mneme.workspace-command",
        "version": 1,
        "baseRevision": base,
        "actor": "oracle-lab-author",
        "scope": { "class": class, "local": local },
        "idempotencyKey": key.0,
        "records": records,
    })
}

/// Export one scope to stdout, returning the tuples and the stderr summary.
fn export(
    root: &std::path::Path,
    scope: &str,
) -> Result<(Vec<serde_json::Value>, serde_json::Value), Box<dyn std::error::Error>> {
    let output = succeed(&[
        "memory",
        "export-oracle-verdicts",
        text(root)?,
        "--scope",
        scope,
    ])?;
    let stdout = String::from_utf8(output.stdout)?;
    let mut tuples = Vec::with_capacity(stdout.lines().count());
    for line in stdout.lines() {
        tuples.push(serde_json::from_str(line)?);
    }
    let summary = serde_json::from_slice(&output.stderr)?;
    Ok((tuples, summary))
}

fn ids(values: &serde_json::Value) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let array = values.as_array().ok_or_else(|| invalid("array"))?;
    let ids = array
        .iter()
        .map(|value| -> Result<String, Box<dyn std::error::Error>> {
            let text = value["id"].as_str().ok_or_else(|| invalid("id"))?;
            Ok(text.to_owned())
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ids)
}

/// `(hypothesis, verdict, bridge, label)` of every tuple, in export order.
fn keys(tuples: &[serde_json::Value]) -> Result<Vec<TupleKey>, Box<dyn std::error::Error>> {
    let keys = tuples
        .iter()
        .map(|tuple| -> Result<TupleKey, Box<dyn std::error::Error>> {
            Ok((
                field(tuple, "/hypothesis/id")?.to_owned(),
                field(tuple, "/verdict/id")?.to_owned(),
                field(tuple, "/bridge/id")?.to_owned(),
                field(tuple, "/label")?.to_owned(),
            ))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(keys)
}

fn fixture_keys() -> Vec<TupleKey> {
    [
        (1, 0x28, 0x101, "falsified"),
        (2, 0x29, 0x103, "verified"),
        (2, 0x2e, 0x2e, "verified"),
        (3, 0x2a, 0x104, "inconclusive"),
        (5, 0x2d, 0x105, "falsified"),
    ]
    .into_iter()
    .map(|(hypothesis, verdict, bridge, label)| {
        (id(hypothesis), id(verdict), id(bridge), label.to_owned())
    })
    .collect()
}

fn withheld<'a>(
    summary: &'a serde_json::Value,
    bridge: &str,
) -> Result<&'a serde_json::Value, Box<dyn std::error::Error>> {
    let items = summary["withheld"]
        .as_array()
        .ok_or_else(|| invalid("withheld array"))?;
    items
        .iter()
        .find(|item| item["bridge"] == bridge)
        .ok_or_else(|| invalid("withheld bridge").into())
}

/// The latest record time in the workspace's current snapshot.
///
/// `--as-of` is derived from the workspace's own recorded times, so the test
/// takes no reading from the ambient clock.
fn latest_recorded_at(root: &std::path::Path) -> Result<String, Box<dyn std::error::Error>> {
    let snapshot = report(&["workspace", "snapshot", text(root)?])?;
    let records = snapshot["records"]
        .as_array()
        .ok_or_else(|| invalid("snapshot records"))?;
    let mut latest: Option<mneme_core::Timestamp> = None;
    for record in records {
        let at = record["recordedAt"]
            .as_str()
            .ok_or_else(|| invalid("recordedAt"))?;
        let at = mneme_core::Timestamp::parse(at)?;
        latest = Some(latest.map_or(at, |current| current.max(at)));
    }
    let latest = latest.ok_or_else(|| invalid("no recorded times"))?;
    Ok(latest.to_rfc3339())
}

#[test]
fn oracle_verdict_export_emits_exact_deterministic_tuples() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = seeded(temp.path())?;
    let (tuples, summary) = export(&root, SCOPE)?;
    assert_eq!(keys(&tuples)?, fixture_keys());
    assert_eq!(summary["schema"], "mneme.oracle-verdict-export.v1");
    assert_eq!(summary["tuples"], 5);
    assert_eq!(summary["withheld"], serde_json::json!([]));
    assert_eq!(summary["withheldCount"], 0);
    assert_eq!(summary["workspaceRevision"], head(&root)?.as_str());
    let typed_v7 = &tuples[2];
    assert_eq!(typed_v7["verdict"]["id"], id(0x2e));
    assert_eq!(typed_v7["verdict"]["oracle_kind"], "lean-proof");
    assert_eq!(
        typed_v7["verdict"]["artifact_digest"],
        digest("blake3", Unit("b2"))
    );
    assert_eq!(typed_v7["verdict"]["status"], "accepted");
    assert_eq!(typed_v7["bridge"]["id"], id(0x2e));
    assert_eq!(typed_v7["bridge"]["relation_type"], "verifies");
    assert_eq!(typed_v7["bridge"]["status"], "accepted");

    // `falsified_under(H, C)`: exactly (H1, C30) and (H5, C31).
    let mut falsified_under = Vec::with_capacity(tuples.len());
    for tuple in &tuples {
        for context in ids(&tuple["derived"]["falsified_under"])? {
            falsified_under.push((field(tuple, "/hypothesis/id")?.to_owned(), context));
        }
    }
    assert_eq!(falsified_under, vec![(id(1), id(0x1e)), (id(5), id(0x1f))]);

    // `open_hypothesis`: only the inconclusive H3 among verdict-bearing ones.
    let mut open = Vec::with_capacity(tuples.len());
    for tuple in &tuples {
        if tuple["derived"]["open_hypothesis"] == true {
            open.push(field(tuple, "/hypothesis/label")?.to_owned());
        }
    }
    assert_eq!(open, vec!["Cache eviction is neutral for retrieval"]);

    // `unblocked_retest_candidate(H, B, X)`: X2 already retested H1.
    let mut candidates = Vec::with_capacity(tuples.len());
    for tuple in &tuples {
        let items = tuple["derived"]["unblocked_retest_candidate"]
            .as_array()
            .ok_or_else(|| invalid("candidates"))?;
        for candidate in items {
            candidates.push((
                field(tuple, "/hypothesis/id")?.to_owned(),
                field(candidate, "/blocker/id")?.to_owned(),
                field(candidate, "/unblocker/id")?.to_owned(),
            ));
        }
    }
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
        .ok_or_else(|| invalid("verdict revision"))?;
    assert!(
        first["provenance"]["revision_ids"]
            .as_array()
            .ok_or_else(|| invalid("revision ids"))?
            .contains(&revision)
    );
    assert_eq!(
        verdict,
        serde_json::json!({
            "id": id(0x28),
            "label": "Verdict 1",
            "oracle_kind": "counterexample-search",
            "artifact_digest": digest("sha256", Unit("a1")),
            "outcome": "falsified",
            "boundary_conditions": "context length >= 1M tokens",
            "status": "unreviewed",
        })
    );
    assert_eq!(first["bridge"]["relation_type"], "falsifies");
    assert_eq!(first["bridge"]["status"], "accepted");
    assert_eq!(ids(&first["boundary_condition"])?, vec![id(0x1e)]);
    assert_eq!(ids(&first["denied_because"])?, vec![id(10), id(12)]);
    assert_eq!(ids(&first["retested_with"])?, vec![id(0x15)]);
    assert_eq!(first["precondition"][0]["mechanism"]["id"], id(0x32));
    assert_eq!(first["precondition"][0]["context"]["id"], id(0x1e));
    assert_eq!(first["failure_mode"][0]["failure_mode"]["id"], id(0x33));
    assert_eq!(first["mitigation"][0]["unblocker"]["id"], id(0x14));
    let edges = first["mitigates"]
        .as_array()
        .ok_or_else(|| invalid("mitigates"))?;
    let mut mitigates = Vec::with_capacity(edges.len());
    for edge in edges {
        mitigates.push(field(edge, "/unblocker/id")?.to_owned());
    }
    assert_eq!(mitigates, vec![id(0x14), id(0x15)]);
    let cited = first["provenance"]["record_ids"]
        .as_array()
        .ok_or_else(|| invalid("record ids"))?;
    for record in [1, 0x28, 0x101, 0x102, 0x107, 0x109, 0x10c, 0x110] {
        assert!(cited.contains(&id(record).into()), "{record:x} not cited");
    }
    assert_eq!(
        cited.len(),
        first["provenance"]["revision_ids"]
            .as_array()
            .map_or(0, Vec::len)
    );

    // Byte-identical on a second run, and `--output` writes the same lines to
    // a new file only.
    let first_run = succeed(&[
        "memory",
        "export-oracle-verdicts",
        text(&root)?,
        "--scope",
        SCOPE,
    ])?;
    let second_run = succeed(&[
        "memory",
        "export-oracle-verdicts",
        text(&root)?,
        "--scope",
        SCOPE,
    ])?;
    assert_eq!(first_run.stdout, second_run.stdout);
    let file = temp.path().join("verdicts.jsonl");
    let written = report(&[
        "memory",
        "export-oracle-verdicts",
        text(&root)?,
        "--scope",
        SCOPE,
        "--output",
        text(&file)?,
    ])?;
    assert_eq!(written["tuples"], 5);
    assert_eq!(std::fs::read(&file)?, first_run.stdout);
    let overwrite = run(&[
        "memory",
        "export-oracle-verdicts",
        text(&root)?,
        "--scope",
        SCOPE,
        "--output",
        text(&file)?,
    ])?;
    assert!(
        !overwrite.status.success(),
        "an existing output must be refused"
    );

    let limited = succeed(&[
        "memory",
        "export-oracle-verdicts",
        text(&root)?,
        "--scope",
        SCOPE,
        "--limit",
        "2",
    ])?;
    let summary: serde_json::Value = serde_json::from_slice(&limited.stderr)?;
    assert_eq!(summary["truncated"], true);
    assert_eq!(String::from_utf8_lossy(&limited.stdout).lines().count(), 2);
    Ok(())
}

#[test]
fn oracle_verdict_export_reads_only_its_scope_and_withholds_invalid_verdicts() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = seeded(temp.path())?;
    let other = ("project", "other-lab");
    let hypothesis = || local_ref(&id(0x301), RefKind::Entity);
    let valid = digest("sha256", Unit("d"));
    let valid_other = digest("sha256", Unit("e"));
    commit(
        &root,
        temp.path(),
        "other",
        &command(
            &head(&root)?,
            other,
            IdempotencyKey("other-lab-seed"),
            vec![
                entity(0x301, other, "hypothesis", Label("Private hypothesis"), &[]),
                entity(
                    0x302,
                    other,
                    "oracle_verdict",
                    Label("Private verdict"),
                    &[
                        ("oracle_kind", "lean-proof"),
                        ("artifact_digest", valid.as_str()),
                        ("outcome", "verified"),
                        ("boundary_conditions", "none"),
                    ],
                ),
                entity(
                    0x303,
                    other,
                    "oracle_verdict",
                    Label("Mislabelled verdict"),
                    &[
                        ("oracle_kind", "lean-proof"),
                        ("artifact_digest", valid_other.as_str()),
                        ("outcome", "verified"),
                    ],
                ),
                relation(
                    0x304,
                    other,
                    "verifies",
                    local_ref(&id(0x302), RefKind::Entity),
                    hypothesis(),
                ),
                relation(
                    0x305,
                    other,
                    "falsifies",
                    local_ref(&id(0x303), RefKind::Entity),
                    hypothesis(),
                ),
            ],
        ),
    )?;

    let (tuples, summary) = export(&root, SCOPE)?;
    assert_eq!(keys(&tuples)?, fixture_keys(), "another scope leaked in");
    assert_eq!(summary["withheld"], serde_json::json!([]));

    let (other_tuples, other_summary) = export(&root, "project:other-lab")?;
    assert_eq!(
        keys(&other_tuples)?,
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
    assert_eq!(other_summary["withheldCount"], 1);
    assert!(
        other_tuples
            .iter()
            .all(|tuple| tuple["scope"] == "project:other-lab")
    );
    Ok(())
}

#[test]
fn oracle_verdict_export_excludes_labels_whose_artifact_was_forgotten() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = seeded(temp.path())?;
    std::fs::create_dir_all(root.join("working/docs"))?;
    std::fs::write(
        root.join("working/docs/artifact.adoc"),
        "= Oracle artifact\n\nCounterexample transcript for verdict 5.\n",
    )?;
    let imported = report(&[
        "document",
        "import",
        text(&root)?,
        "docs/artifact.adoc",
        "--scope",
        SCOPE,
        "--actor",
        "oracle-lab-author",
        "--idempotency-key",
        "artifact-import",
    ])?;
    let source = imported["source"]
        .as_str()
        .ok_or_else(|| invalid("source record"))?
        .to_owned();
    let lab = ("project", "oracle-lab");
    commit(
        &root,
        temp.path(),
        "artifact-link",
        &command(
            &head(&root)?,
            lab,
            IdempotencyKey("artifact-link"),
            vec![relation(
                0x200,
                lab,
                "artifact_source",
                local_ref(&id(0x2d), RefKind::Entity),
                local_ref(&source, RefKind::SourceRevision),
            )],
        ),
    )?;
    let (linked, _) = export(&root, SCOPE)?;
    assert_eq!(keys(&linked)?, fixture_keys());
    let h5 = linked.last().ok_or_else(|| invalid("H5 tuple"))?;
    assert_eq!(
        h5["provenance"]["artifact_sources"],
        serde_json::json!([source])
    );
    assert!(
        h5["provenance"]["record_ids"]
            .as_array()
            .ok_or_else(|| invalid("record ids"))?
            .contains(&id(0x200).into())
    );

    let forgotten = report(&[
        "memory",
        "retain",
        text(&root)?,
        "forget",
        "--scope",
        SCOPE,
        "--actor",
        "oracle-lab-author",
        "--idempotency-key",
        "forget-artifact",
        "--source",
        &source,
    ])?;
    assert_eq!(forgotten["operationKind"], "forget");

    let (tuples, summary) = export(&root, SCOPE)?;
    assert_eq!(summary["eligibilityGeneration"], 2, "{summary}");
    let mut expected = fixture_keys();
    expected.pop();
    assert_eq!(
        keys(&tuples)?,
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
    assert_eq!(summary["withheldCount"], 1);
    assert!(
        tuples
            .iter()
            .all(|tuple| tuple["eligibility_generation"] == 2)
    );
    Ok(())
}

/// B3 + M11: a citation added after the verdict is authoritative even when the
/// historical view predates it, so forgetting still withholds the label; a
/// withheld `falsifies` bridge must not close the hypothesis.
#[test]
fn oracle_verdict_export_decides_forgetting_from_authoritative_provenance() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = seeded(temp.path())?;
    std::fs::create_dir_all(root.join("working/docs"))?;
    std::fs::write(
        root.join("working/docs/artifact.adoc"),
        "= Late oracle artifact\n\nCounterexample transcript added after verdict 5.\n",
    )?;
    let imported = report(&[
        "document",
        "import",
        text(&root)?,
        "docs/artifact.adoc",
        "--scope",
        SCOPE,
        "--actor",
        "oracle-lab-author",
        "--idempotency-key",
        "late-artifact-import",
    ])?;
    let source = imported["source"]
        .as_str()
        .ok_or_else(|| invalid("source record"))?
        .to_owned();
    let lab = ("project", "oracle-lab");
    let observer_digest = digest("blake3", Unit("6"));
    commit(
        &root,
        temp.path(),
        "h5-observer",
        &command(
            &head(&root)?,
            lab,
            IdempotencyKey("h5-observer"),
            vec![
                entity(
                    0x406,
                    lab,
                    "oracle_verdict",
                    Label("Observation receipt"),
                    &[
                        ("oracle_kind", "counterexample-search"),
                        ("artifact_digest", observer_digest.as_str()),
                        ("outcome", "inconclusive"),
                        ("boundary_conditions", "single sampled trace"),
                    ],
                ),
                relation(
                    0x416,
                    lab,
                    "inconclusive_for",
                    local_ref(&id(0x406), RefKind::Entity),
                    local_ref(&id(5), RefKind::Entity),
                ),
            ],
        ),
    )?;
    // The observer exists in every historical view; the citation below does not.
    let pre_citation = head(&root)?;
    let as_of = latest_recorded_at(&root)?;
    commit(
        &root,
        temp.path(),
        "artifact-link",
        &command(
            &head(&root)?,
            lab,
            IdempotencyKey("late-artifact-link"),
            vec![relation(
                0x200,
                lab,
                "artifact_source",
                local_ref(&id(0x2d), RefKind::Entity),
                local_ref(&source, RefKind::SourceRevision),
            )],
        ),
    )?;

    let expected = {
        let mut keys = fixture_keys();
        keys.push((id(5), id(0x406), id(0x416), "inconclusive".to_owned()));
        keys
    };
    let historical = succeed(&[
        "memory",
        "export-oracle-verdicts",
        text(&root)?,
        "--scope",
        SCOPE,
        "--revision",
        &pre_citation,
    ])?;
    let as_of_run = succeed(&[
        "memory",
        "export-oracle-verdicts",
        text(&root)?,
        "--scope",
        SCOPE,
        "--as-of",
        &as_of,
    ])?;
    for output in [&historical, &as_of_run] {
        let tuples = String::from_utf8(output.stdout.clone())?
            .lines()
            .map(serde_json::from_str)
            .collect::<Result<Vec<serde_json::Value>, _>>()?;
        let summary: serde_json::Value = serde_json::from_slice(&output.stderr)?;
        assert_eq!(keys(&tuples)?, expected);
        assert_eq!(summary["withheld"], serde_json::json!([]));
        let h5 = tuples
            .iter()
            .find(|tuple| tuple["hypothesis"]["id"] == id(5) && tuple["label"] == "falsified")
            .ok_or_else(|| invalid("H5 falsified tuple"))?;
        assert_eq!(
            h5["provenance"]["artifact_sources"],
            serde_json::json!([source])
        );
        assert!(
            h5["provenance"]["record_ids"]
                .as_array()
                .ok_or_else(|| invalid("record ids"))?
                .contains(&id(0x200).into())
        );
        assert_eq!(h5["derived"]["open_hypothesis"], false);
    }

    let forgotten = report(&[
        "memory",
        "retain",
        text(&root)?,
        "forget",
        "--scope",
        SCOPE,
        "--actor",
        "oracle-lab-author",
        "--idempotency-key",
        "forget-late-artifact",
        "--source",
        &source,
    ])?;
    assert_eq!(forgotten["operationKind"], "forget");

    for args in [
        vec!["--revision", pre_citation.as_str()],
        vec!["--as-of", as_of.as_str()],
    ] {
        let mut full = vec![
            "memory",
            "export-oracle-verdicts",
            text(&root)?,
            "--scope",
            SCOPE,
        ];
        full.extend(args);
        let output = succeed(&full)?;
        let tuples = String::from_utf8(output.stdout)?
            .lines()
            .map(serde_json::from_str)
            .collect::<Result<Vec<serde_json::Value>, _>>()?;
        let summary: serde_json::Value = serde_json::from_slice(&output.stderr)?;
        let mut surviving = expected.clone();
        surviving.retain(|(_, _, bridge, _)| bridge != &id(0x105));
        assert_eq!(
            keys(&tuples)?,
            surviving,
            "a forgotten artifact's label survived a historical filter"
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
        assert_eq!(summary["withheldCount"], 1);
        let observer = tuples
            .iter()
            .find(|tuple| tuple["bridge"]["id"] == id(0x416))
            .ok_or_else(|| invalid("observer tuple"))?;
        assert_eq!(
            observer["derived"]["open_hypothesis"], true,
            "a withheld falsifies bridge closed the hypothesis"
        );
    }
    Ok(())
}

/// M10 + M11: malformed receipts never become labels, and an invalid
/// `verifies` bridge never closes a hypothesis.
#[test]
fn oracle_verdict_export_rejects_invalid_receipts() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = seeded(temp.path())?;
    let lab = ("project", "oracle-lab");
    let valid = digest("sha256", Unit("d"));
    let unknown_algorithm = digest("md5", Unit("a"));
    let hypothesis = || local_ref(&id(3), RefKind::Entity);
    commit(
        &root,
        temp.path(),
        "invalid-receipts",
        &command(
            &head(&root)?,
            lab,
            IdempotencyKey("invalid-receipts"),
            vec![
                entity(
                    0x401,
                    lab,
                    "oracle_verdict",
                    Label("Truncated digest"),
                    &[
                        ("oracle_kind", "counterexample-search"),
                        ("artifact_digest", "sha256:ff"),
                        ("outcome", "verified"),
                    ],
                ),
                relation(
                    0x411,
                    lab,
                    "verifies",
                    local_ref(&id(0x401), RefKind::Entity),
                    hypothesis(),
                ),
                entity(
                    0x402,
                    lab,
                    "oracle_verdict",
                    Label("Unknown algorithm"),
                    &[
                        ("oracle_kind", "lean-proof"),
                        ("artifact_digest", unknown_algorithm.as_str()),
                        ("outcome", "verified"),
                    ],
                ),
                relation(
                    0x412,
                    lab,
                    "verifies",
                    local_ref(&id(0x402), RefKind::Entity),
                    hypothesis(),
                ),
                entity_with(
                    0x403,
                    lab,
                    "oracle_verdict",
                    Label("Non-text kind"),
                    typed_properties(&[
                        ("oracle_kind", serde_json::json!({ "t": "int", "v": "7" })),
                        ("artifact_digest", string(valid.as_str())),
                        ("outcome", string("verified")),
                    ]),
                ),
                relation(
                    0x413,
                    lab,
                    "verifies",
                    local_ref(&id(0x403), RefKind::Entity),
                    hypothesis(),
                ),
                entity(
                    0x404,
                    lab,
                    "oracle_verdict",
                    Label("Non-source citation"),
                    &[
                        ("oracle_kind", "model-check"),
                        ("artifact_digest", valid.as_str()),
                        ("outcome", "inconclusive"),
                    ],
                ),
                relation(
                    0x414,
                    lab,
                    "inconclusive_for",
                    local_ref(&id(0x404), RefKind::Entity),
                    hypothesis(),
                ),
                relation(
                    0x424,
                    lab,
                    "artifact_source",
                    local_ref(&id(0x404), RefKind::Entity),
                    local_ref(&id(1), RefKind::Entity),
                ),
                entity_with(
                    0x405,
                    lab,
                    "oracle_verdict",
                    Label("Non-text digest"),
                    typed_properties(&[
                        ("oracle_kind", string("lean-proof")),
                        (
                            "artifact_digest",
                            serde_json::json!({ "t": "int", "v": "9" }),
                        ),
                        ("outcome", string("verified")),
                    ]),
                ),
                relation(
                    0x415,
                    lab,
                    "verifies",
                    local_ref(&id(0x405), RefKind::Entity),
                    hypothesis(),
                ),
            ],
        ),
    )?;

    let (tuples, summary) = export(&root, SCOPE)?;
    assert_eq!(keys(&tuples)?, fixture_keys());
    assert_eq!(summary["withheldCount"], 5);
    assert_eq!(
        withheld(&summary, &id(0x411))?["reason"],
        "verdict artifact_digest is not sha256:<64 lowercase hex> or blake3:<64 lowercase hex>"
    );
    assert_eq!(
        withheld(&summary, &id(0x412))?["reason"],
        "verdict artifact_digest is not sha256:<64 lowercase hex> or blake3:<64 lowercase hex>"
    );
    assert_eq!(
        withheld(&summary, &id(0x413))?["reason"],
        "verdict oracle_kind is not text"
    );
    assert_eq!(
        withheld(&summary, &id(0x414))?["reason"],
        "verdict artifact source is not a source-revision record in the export scope"
    );
    assert_eq!(
        withheld(&summary, &id(0x415))?["reason"],
        "verdict artifact_digest is not text"
    );
    let h3 = tuples
        .iter()
        .find(|tuple| tuple["hypothesis"]["id"] == id(3))
        .ok_or_else(|| invalid("H3 tuple"))?;
    assert_eq!(
        h3["derived"]["open_hypothesis"], true,
        "an invalid verifies bridge closed the hypothesis"
    );
    Ok(())
}

/// M9: a withheld bridge names only endpoints present in the requested scope.
#[test]
fn oracle_verdict_export_redacts_out_of_scope_bridge_endpoints() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = seeded(temp.path())?;
    let other = ("project", "other-lab");
    let lab = ("project", "oracle-lab");
    let other_digest = digest("sha256", Unit("d"));
    commit(
        &root,
        temp.path(),
        "other-endpoint",
        &command(
            &head(&root)?,
            other,
            IdempotencyKey("other-endpoint"),
            vec![entity(
                0x301,
                other,
                "oracle_verdict",
                Label("Private endpoint"),
                &[
                    ("oracle_kind", "lean-proof"),
                    ("artifact_digest", other_digest.as_str()),
                    ("outcome", "verified"),
                ],
            )],
        ),
    )?;
    commit(
        &root,
        temp.path(),
        "cross-scope-bridge",
        &command(
            &head(&root)?,
            lab,
            IdempotencyKey("cross-scope-bridge"),
            vec![relation(
                0x420,
                lab,
                "verifies",
                local_ref(&id(0x301), RefKind::Entity),
                local_ref(&id(1), RefKind::Entity),
            )],
        ),
    )?;

    let output = succeed(&[
        "memory",
        "export-oracle-verdicts",
        text(&root)?,
        "--scope",
        SCOPE,
    ])?;
    let stderr = String::from_utf8(output.stderr)?;
    assert!(
        !stderr.contains(&id(0x301)),
        "an out-of-scope endpoint leaked into diagnostics: {stderr}"
    );
    let summary: serde_json::Value = serde_json::from_str(&stderr)?;
    let item = withheld(&summary, &id(0x420))?;
    assert!(
        item["verdict"].is_null(),
        "out-of-scope verdict not redacted"
    );
    assert_eq!(item["hypothesis"], id(1));
    assert_eq!(
        item["reason"],
        "bridge does not start at a present oracle_verdict entity"
    );
    let tuples = String::from_utf8(output.stdout)?
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<Vec<serde_json::Value>, _>>()?;
    assert_eq!(keys(&tuples)?, fixture_keys());
    Ok(())
}

/// B3: a revision-pinned `artifact_source` is a real citation, not an absent
/// one: it exports while the cited revision is retained, and withholds the
/// verdict when the source is forgotten or the pinned revision is unknown.
#[test]
fn oracle_verdict_export_checks_revision_pinned_citations() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = seeded(temp.path())?;
    std::fs::create_dir_all(root.join("working/docs"))?;
    std::fs::write(
        root.join("working/docs/pinned.adoc"),
        "= Pinned oracle artifact\n\nCounterexample transcript for verdict 5.\n",
    )?;
    let imported = report(&[
        "document",
        "import",
        text(&root)?,
        "docs/pinned.adoc",
        "--scope",
        SCOPE,
        "--actor",
        "oracle-lab-author",
        "--idempotency-key",
        "pinned-artifact-import",
    ])?;
    let source = imported["source"]
        .as_str()
        .ok_or_else(|| invalid("source record"))?
        .to_owned();
    let source_revision = imported["sourceRevision"]
        .as_str()
        .ok_or_else(|| invalid("source revision"))?
        .to_owned();
    let lab = ("project", "oracle-lab");
    commit(
        &root,
        temp.path(),
        "pinned-artifact-link",
        &command(
            &head(&root)?,
            lab,
            IdempotencyKey("pinned-artifact-link"),
            vec![relation(
                0x210,
                lab,
                "artifact_source",
                local_ref(&id(0x2d), RefKind::Entity),
                pinned_ref(
                    &source,
                    Revision(source_revision.as_str()),
                    RefKind::SourceRevision,
                ),
            )],
        ),
    )?;

    let (tuples, summary) = export(&root, SCOPE)?;
    assert_eq!(
        keys(&tuples)?,
        fixture_keys(),
        "a pinned citation was dropped"
    );
    assert_eq!(summary["withheld"], serde_json::json!([]));
    let h5 = tuples.last().ok_or_else(|| invalid("H5 tuple"))?;
    assert_eq!(
        h5["provenance"]["artifact_sources"],
        serde_json::json!([source]),
        "a retained pinned citation is not reported"
    );
    assert!(
        h5["provenance"]["record_ids"]
            .as_array()
            .ok_or_else(|| invalid("record ids"))?
            .contains(&id(0x210).into())
    );

    // A second verdict cites the same source at its retained revision.
    commit(
        &root,
        temp.path(),
        "second-pinned-artifact-link",
        &command(
            &head(&root)?,
            lab,
            IdempotencyKey("second-pinned-artifact-link"),
            vec![relation(
                0x211,
                lab,
                "artifact_source",
                local_ref(&id(0x2a), RefKind::Entity),
                pinned_ref(
                    &source,
                    Revision(source_revision.as_str()),
                    RefKind::SourceRevision,
                ),
            )],
        ),
    )?;
    let (tuples, summary) = export(&root, SCOPE)?;
    assert_eq!(keys(&tuples)?, fixture_keys());
    assert_eq!(summary["withheld"], serde_json::json!([]));
    let h5 = tuples
        .iter()
        .find(|tuple| tuple["bridge"]["id"] == id(0x105))
        .ok_or_else(|| invalid("H5 tuple"))?;
    assert_eq!(
        h5["provenance"]["artifact_sources"],
        serde_json::json!([source])
    );
    let h3 = tuples
        .iter()
        .find(|tuple| tuple["bridge"]["id"] == id(0x104))
        .ok_or_else(|| invalid("H3 tuple"))?;
    assert_eq!(
        h3["provenance"]["artifact_sources"],
        serde_json::json!([source])
    );

    let forgotten = report(&[
        "memory",
        "retain",
        text(&root)?,
        "forget",
        "--scope",
        SCOPE,
        "--actor",
        "oracle-lab-author",
        "--idempotency-key",
        "forget-pinned-artifact",
        "--source",
        &source,
    ])?;
    assert_eq!(forgotten["operationKind"], "forget");

    let (tuples, summary) = export(&root, SCOPE)?;
    let mut expected = fixture_keys();
    expected.retain(|(_, _, bridge, _)| bridge != &id(0x104) && bridge != &id(0x105));
    assert_eq!(
        keys(&tuples)?,
        expected,
        "a forgotten pinned source's label survived"
    );
    assert_eq!(
        withheld(&summary, &id(0x105))?["reason"],
        "verdict artifact source is no longer present (forgotten or erased)"
    );
    assert_eq!(
        withheld(&summary, &id(0x104))?["reason"],
        "verdict artifact source is no longer present (forgotten or erased)"
    );
    assert_eq!(summary["withheldCount"], 2);
    Ok(())
}

/// A bridge that pins a verdict revision other than the one the export reads
/// must withhold: the rendered values cannot be attributed to the pinned
/// receipt.
#[test]
fn oracle_verdict_export_withholds_a_bridge_pinned_to_another_revision() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = seeded(temp.path())?;
    let lab = ("project", "oracle-lab");
    let first_revision = 0x311 | 0xe000_0000;
    let second_revision = 0x312 | 0xe000_0000;
    let first_digest = digest("sha256", Unit("f"));
    let second_digest = digest("sha256", Unit("9"));
    let verdict = |digest: &str| {
        entity(
            0x311,
            lab,
            "oracle_verdict",
            Label("Pinned verdict"),
            &[
                ("oracle_kind", "model-check"),
                ("artifact_digest", digest),
                ("outcome", "verified"),
            ],
        )
    };
    commit(
        &root,
        temp.path(),
        "pinned-bridge",
        &command(
            &head(&root)?,
            lab,
            IdempotencyKey("pinned-bridge"),
            vec![
                entity(
                    0x62,
                    lab,
                    "hypothesis",
                    Label("Pinned bridge hypothesis"),
                    &[],
                ),
                verdict(first_digest.as_str()),
                relation(
                    0x510,
                    lab,
                    "verifies",
                    pinned_ref(
                        &id(0x311),
                        Revision(id(first_revision).as_str()),
                        RefKind::Entity,
                    ),
                    local_ref(&id(0x62), RefKind::Entity),
                ),
            ],
        ),
    )?;

    let (tuples, summary) = export(&root, SCOPE)?;
    assert_eq!(summary["withheld"], serde_json::json!([]));
    let mut expected = fixture_keys();
    expected.push((id(0x62), id(0x311), id(0x510), "verified".to_owned()));
    assert_eq!(
        keys(&tuples)?,
        expected,
        "a bridge pinned to the visible revision was withheld"
    );
    let tuple = tuples
        .iter()
        .find(|tuple| tuple["bridge"]["id"] == id(0x510))
        .ok_or_else(|| invalid("pinned bridge tuple"))?;
    assert_eq!(tuple["verdict"]["revision"], id(first_revision));
    assert_eq!(tuple["verdict"]["artifact_digest"], first_digest);

    // A new verdict revision changes the values the export reads while the
    // bridge still pins the old receipt, so exact attribution is impossible.
    let revised = revised_record(
        verdict(second_digest.as_str()),
        RevisionChange {
            revision: second_revision,
            predecessor: first_revision,
        },
    );
    commit(
        &root,
        temp.path(),
        "revised-verdict",
        &command(
            &head(&root)?,
            lab,
            IdempotencyKey("revised-verdict"),
            vec![revised],
        ),
    )?;

    let (tuples, summary) = export(&root, SCOPE)?;
    assert_eq!(
        keys(&tuples)?,
        fixture_keys(),
        "a bridge pinned to another verdict revision was exported"
    );
    assert_eq!(
        withheld(&summary, &id(0x510))?["reason"],
        "bridge pins a revision other than the revision this export reads"
    );
    assert_eq!(summary["withheldCount"], 1);
    Ok(())
}

/// B3 admission gate: `workspace commit` refuses an `artifact_source` whose
/// `from` is a typed unresolved reference, so the exporter's fail-closed
/// withholding (unit-tested as `unresolved_provenance_citation_withholds` and
/// `unresolved_historical_citation_withholds`) cannot be reached through this
/// producer.
#[test]
fn unresolved_provenance_citations_are_refused_at_admission() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = seeded(temp.path())?;
    let lab = ("project", "oracle-lab");
    let verdict_digest = digest("sha256", Unit("e"));
    let file = temp.path().join("unresolved-admission.json");
    std::fs::write(
        &file,
        command(
            &head(&root)?,
            lab,
            IdempotencyKey("unresolved-admission"),
            vec![
                entity(
                    0x63,
                    lab,
                    "hypothesis",
                    Label("Unresolved admission hypothesis"),
                    &[],
                ),
                entity(
                    0x313,
                    lab,
                    "oracle_verdict",
                    Label("Unresolved admission verdict"),
                    &[
                        ("oracle_kind", "model-check"),
                        ("artifact_digest", verdict_digest.as_str()),
                        ("outcome", "verified"),
                    ],
                ),
                relation(
                    0x520,
                    lab,
                    "artifact_source",
                    unresolved_ref(
                        &id(0x313),
                        RefKind::Entity,
                        Reason("archive reference cannot be resolved"),
                    ),
                    local_ref(&id(0x63), RefKind::Entity),
                ),
            ],
        )
        .to_string(),
    )?;
    let output = run(&["workspace", "commit", text(&root)?, text(&file)?])?;
    assert!(
        !output.status.success(),
        "an unresolved provenance citation was admitted"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("does not permit a typed unresolved reference"),
        "unexpected admission error: {stderr}"
    );
    Ok(())
}

/// M11 + m5: an inconclusive tuple names the admitted bridge that closed its
/// hypothesis, including a closing bridge outside `--limit`.
#[test]
fn oracle_verdict_export_names_the_bridge_that_closed_a_hypothesis() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = seeded(temp.path())?;
    let lab = ("project", "oracle-lab");
    let inconclusive_digest = digest("sha256", Unit("c"));
    let falsified_digest = digest("blake3", Unit("b"));
    commit(
        &root,
        temp.path(),
        "closure",
        &command(
            &head(&root)?,
            lab,
            IdempotencyKey("closure"),
            vec![
                entity(0x60, lab, "hypothesis", Label("Closure hypothesis"), &[]),
                entity(
                    0x470,
                    lab,
                    "oracle_verdict",
                    Label("Inconclusive observation"),
                    &[
                        ("oracle_kind", "model-check"),
                        ("artifact_digest", inconclusive_digest.as_str()),
                        ("outcome", "inconclusive"),
                    ],
                ),
                entity(
                    0x471,
                    lab,
                    "oracle_verdict",
                    Label("Falsifying run"),
                    &[
                        ("oracle_kind", "counterexample-search"),
                        ("artifact_digest", falsified_digest.as_str()),
                        ("outcome", "falsified"),
                    ],
                ),
                relation(
                    0x480,
                    lab,
                    "inconclusive_for",
                    local_ref(&id(0x470), RefKind::Entity),
                    local_ref(&id(0x60), RefKind::Entity),
                ),
                relation(
                    0x481,
                    lab,
                    "falsifies",
                    local_ref(&id(0x471), RefKind::Entity),
                    local_ref(&id(0x60), RefKind::Entity),
                ),
            ],
        ),
    )?;

    let (tuples, summary) = export(&root, SCOPE)?;
    assert_eq!(summary["tuples"], 7);
    let observer = tuples
        .iter()
        .find(|tuple| tuple["bridge"]["id"] == id(0x480))
        .ok_or_else(|| invalid("observer tuple"))?;
    assert_eq!(observer["derived"]["open_hypothesis"], false);
    assert_eq!(
        observer["derived"]["closed_by"],
        serde_json::json!([{
            "bridge": id(0x481),
            "bridge_revision": id(0x481 | 0xe000_0000),
            "verdict": id(0x471),
            "verdict_revision": id(0x471 | 0xe000_0000),
        }])
    );
    assert!(
        observer["provenance"]["record_ids"]
            .as_array()
            .ok_or_else(|| invalid("record ids"))?
            .contains(&id(0x481).into()),
        "the closing bridge is not cited"
    );

    // The closing bridge sorts after the inconclusive one: with `--limit 6`
    // the falsifies tuple is not rendered, but its closure evidence remains.
    let limited = succeed(&[
        "memory",
        "export-oracle-verdicts",
        text(&root)?,
        "--scope",
        SCOPE,
        "--limit",
        "6",
    ])?;
    let summary: serde_json::Value = serde_json::from_slice(&limited.stderr)?;
    assert_eq!(summary["truncated"], true);
    let tuples = String::from_utf8(limited.stdout)?
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<Vec<serde_json::Value>, _>>()?;
    assert_eq!(tuples.len(), 6);
    assert!(
        tuples
            .iter()
            .all(|tuple| tuple["bridge"]["id"] != id(0x481)),
        "the truncated bridge was rendered"
    );
    let observer = tuples
        .iter()
        .find(|tuple| tuple["bridge"]["id"] == id(0x480))
        .ok_or_else(|| invalid("limited observer tuple"))?;
    assert_eq!(observer["derived"]["open_hypothesis"], false);
    assert_eq!(
        observer["derived"]["closed_by"][0]["bridge"],
        id(0x481),
        "closure evidence for a truncated bridge was retained"
    );
    Ok(())
}

fn store_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    )
}

fn record_id(number: u128) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes(number.to_be_bytes())
}

fn revision_id(number: u128) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes(number.to_be_bytes())
}

fn entity_draft(
    number: u128,
    scope: &mneme_core::ScopeId,
    entity_type: &str,
    label: Label<'_>,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: record_id(number),
        revision_id: revision_id(number | 0xe000_0000),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol(entity_type),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string(label.0),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary([]),
            ),
        ]),
    }
}

fn relation_draft(
    number: u128,
    scope: &mneme_core::ScopeId,
    relation_type: &str,
    from: mneme_core::Reference,
    to: mneme_core::Reference,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Relation,
        record_id: record_id(number),
        revision_id: revision_id(number | 0xe000_0000),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("relation-type"),
                mneme_core::Value::symbol(relation_type),
            ),
            (mneme_core::Symbol::from("from"), from.to_value()),
            (mneme_core::Symbol::from("to"), to.to_value()),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::symbol_dictionary([(
                    mneme_core::Symbol::from("status"),
                    mneme_core::Value::symbol("accepted"),
                )]),
            ),
        ]),
    }
}

fn query_rows(
    root: &std::path::Path,
    scope: &str,
    relation: &str,
) -> Result<Vec<Vec<String>>, Box<dyn std::error::Error>> {
    let rules = repository().join("examples/oracle-verdict-rules.json");
    let result = report(&[
        "memory",
        "query",
        text(root)?,
        "--scope",
        scope,
        "--rules",
        text(&rules)?,
        "--relation",
        relation,
    ])?;
    assert_eq!(result["status"], "complete", "{result}");
    assert_eq!(result["exhaustive"], true, "{result}");
    let mut rows = result["rows"]
        .as_array()
        .ok_or_else(|| invalid("query rows"))?
        .iter()
        .map(|row| -> Result<Vec<String>, Box<dyn std::error::Error>> {
            row["values"]
                .as_array()
                .ok_or_else(|| invalid("row values"))?
                .iter()
                .map(|value| -> Result<String, Box<dyn std::error::Error>> {
                    value["v"]
                        .as_str()
                        .or_else(|| value["fields"][0]["v"].as_str())
                        .map(str::to_owned)
                        .ok_or_else(|| invalid("row term").into())
                })
                .collect()
        })
        .collect::<Result<Vec<_>, _>>()?;
    rows.sort();
    Ok(rows)
}

fn sample_receipt(
    digest: &str,
    outcome: &str,
    git_rev: &str,
) -> mneme_core::ReproducibilityReceipt {
    mneme_core::ReproducibilityReceipt {
        subject_digest: digest.to_owned(),
        git_rev: git_rev.to_owned(),
        flake_lock_digest: format!("blake3:{}", "bb".repeat(32)),
        command_spec_digest: format!("blake3:{}", "cc".repeat(32)),
        seed_class: "deterministic".to_owned(),
        boundary_conditions: vec!["context length >= 1M tokens".to_owned()],
        outcome: outcome.to_owned(),
        metrics_digest: format!("blake3:{}", "dd".repeat(32)),
    }
}

/// First-class schema v7 `oracle-verdict` records built via
/// `mneme_memory::build_oracle_verdict` export cleanly via
/// `mneme memory export-oracle-verdicts` and project directly into Datalog
/// `verdict/6`, `falsified_under`, `open_hypothesis`, and
/// `unblocked_retest_candidate` with zero legacy bridge relations.
#[test]
fn typed_v7_oracle_verdict_exports_and_projects_to_datalog_verdict_6() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("workspace");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "v7-lab")?;
    let scope_text = scope.to_string();
    let mut ws = mneme_store::Workspace::create(&root, store_config())?;

    let src_bytes = b"counterexample trace for sparse attention >= 1M tokens\n";
    let (src_draft, src_blob) = mneme_memory::build_source(
        record_id(0x70),
        revision_id(0xe000_0070),
        &scope,
        mneme_memory::SourceOptions {
            media_type: "text/plain",
            bytes: src_bytes,
            entity: Some(record_id(1)),
            path_hint: Some("artifacts/counterexample.txt"),
        },
    )?;
    let falsified_digest =
        mneme_core::format_artifact_digest(mneme_core::ContentDigest::of_source_bytes(src_bytes));
    let verified_digest = digest("blake3", Unit("22"));
    let inconclusive_digest = digest("sha256", Unit("33"));

    let v1 = mneme_memory::build_oracle_verdict(mneme_memory::OracleVerdictOptions {
        record_id: record_id(0x81),
        revision_id: revision_id(0xe000_0081),
        scope: &scope,
        oracle_kind: "counterexample-search",
        artifact_digest: &falsified_digest,
        outcome: mneme_core::OracleVerdictOutcome::Falsified,
        hypothesis: mneme_core::Reference::local(record_id(1), mneme_core::RecordKind::Entity),
        boundary_conditions: Some("context length >= 1M tokens"),
        artifact_sources: vec![mneme_core::Reference::pinned(
            record_id(0x70),
            revision_id(0xe000_0070),
            mneme_core::RecordKind::SourceRevision,
        )],
        receipt: Some(sample_receipt(&falsified_digest, "falsified", "rev-v7-a")),
        status: mneme_core::OracleVerdictStatus::Accepted,
    });
    let v2 = mneme_memory::build_oracle_verdict(mneme_memory::OracleVerdictOptions {
        record_id: record_id(0x82),
        revision_id: revision_id(0xe000_0082),
        scope: &scope,
        oracle_kind: "lean-proof",
        artifact_digest: &verified_digest,
        outcome: mneme_core::OracleVerdictOutcome::Verified,
        hypothesis: mneme_core::Reference::local(record_id(2), mneme_core::RecordKind::Entity),
        boundary_conditions: Some("bounded depth"),
        artifact_sources: Vec::new(),
        receipt: Some(sample_receipt(&verified_digest, "verified", "rev-v7-b")),
        status: mneme_core::OracleVerdictStatus::Accepted,
    });
    let v3 = mneme_memory::build_oracle_verdict(mneme_memory::OracleVerdictOptions {
        record_id: record_id(0x83),
        revision_id: revision_id(0xe000_0083),
        scope: &scope,
        oracle_kind: "lockbox-metric",
        artifact_digest: &inconclusive_digest,
        outcome: mneme_core::OracleVerdictOutcome::Inconclusive,
        hypothesis: mneme_core::Reference::local(record_id(3), mneme_core::RecordKind::Entity),
        boundary_conditions: Some("single seed"),
        artifact_sources: Vec::new(),
        receipt: None,
        status: mneme_core::OracleVerdictStatus::Proposed,
    });

    let base = ws.current_revision()?;
    let _ = ws.commit(mneme_store::CommitCommand {
        base,
        actor: "v7-author".to_owned(),
        scope: scope.clone(),
        idempotency_key: "v7-seed".to_owned(),
        records: vec![
            entity_draft(1, &scope, "hypothesis", Label("H1 sparse attention")),
            entity_draft(2, &scope, "hypothesis", Label("H2 rotary scaling")),
            entity_draft(3, &scope, "hypothesis", Label("H3 cache eviction")),
            entity_draft(4, &scope, "hypothesis", Label("H4 untested claim")),
            entity_draft(0x10, &scope, "blocker", Label("Needs 1 TB RAM")),
            entity_draft(0x20, &scope, "unblocker", Label("Streaming oracle")),
            entity_draft(
                0x30,
                &scope,
                "context",
                Label("context length >= 1M tokens"),
            ),
            src_draft,
            v1,
            v2,
            v3,
            relation_draft(
                0x101,
                &scope,
                "boundary_condition",
                mneme_core::Reference::local(
                    record_id(0x81),
                    mneme_core::RecordKind::OracleVerdict,
                ),
                mneme_core::Reference::local(record_id(0x30), mneme_core::RecordKind::Entity),
            ),
            relation_draft(
                0x102,
                &scope,
                "denied_because",
                mneme_core::Reference::local(record_id(1), mneme_core::RecordKind::Entity),
                mneme_core::Reference::local(record_id(0x10), mneme_core::RecordKind::Entity),
            ),
            relation_draft(
                0x103,
                &scope,
                "mitigates",
                mneme_core::Reference::local(record_id(0x20), mneme_core::RecordKind::Entity),
                mneme_core::Reference::local(record_id(0x10), mneme_core::RecordKind::Entity),
            ),
        ],
        source_blobs: vec![src_blob],
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;
    drop(ws);

    // 1. Export JSONL directly from schema v7 OracleVerdict records.
    let (tuples, summary) = export(&root, &scope_text)?;
    assert_eq!(summary["tuples"], 3);
    assert_eq!(summary["withheldCount"], 0);
    assert_eq!(
        keys(&tuples)?,
        vec![
            (id(1), id(0x81), id(0x81), "falsified".to_owned()),
            (id(2), id(0x82), id(0x82), "verified".to_owned()),
            (id(3), id(0x83), id(0x83), "inconclusive".to_owned()),
        ]
    );
    assert_eq!(tuples[0]["verdict"]["status"], "accepted");
    assert_eq!(tuples[0]["verdict"]["receipt"]["git_rev"], "rev-v7-a");
    assert_eq!(
        tuples[0]["provenance"]["artifact_sources"],
        serde_json::json!([id(0x70)])
    );
    assert_eq!(
        ids(&tuples[0]["derived"]["falsified_under"])?,
        vec![id(0x30)]
    );
    assert_eq!(tuples[0]["derived"]["open_hypothesis"], false);
    assert_eq!(tuples[2]["verdict"]["status"], "proposed");
    assert_eq!(tuples[2]["derived"]["open_hypothesis"], true);

    // 2. Datalog verdict/6 and derived oracle-verdict rules work purely on v7 records.
    let verdict_rows = query_rows(&root, &scope_text, "verdict")?;
    assert_eq!(
        verdict_rows,
        vec![
            vec![
                id(0x81),
                id(1),
                "falsified".to_owned(),
                falsified_digest,
                format!("blake3:{}", "bb".repeat(32)),
                "rev-v7-a".to_owned(),
            ],
            vec![
                id(0x82),
                id(2),
                "verified".to_owned(),
                verified_digest,
                format!("blake3:{}", "bb".repeat(32)),
                "rev-v7-b".to_owned(),
            ],
            vec![
                id(0x83),
                id(3),
                "inconclusive".to_owned(),
                inconclusive_digest,
                String::new(),
                String::new(),
            ],
        ]
    );
    assert_eq!(
        query_rows(&root, &scope_text, "falsified_under")?,
        vec![vec![id(1), id(0x30)]]
    );
    assert_eq!(
        query_rows(&root, &scope_text, "open_hypothesis")?,
        vec![
            vec![id(3), "H3 cache eviction".to_owned()],
            vec![id(4), "H4 untested claim".to_owned()],
        ]
    );
    assert_eq!(
        query_rows(&root, &scope_text, "unblocked_retest_candidate")?,
        vec![vec![id(1), id(0x10), id(0x20)]]
    );
    Ok(())
}

/// Retracting, rejecting, or superseding a schema v7 `oracle-verdict` via
/// replacement revision excludes it from Datalog `verdict/6`, re-opens its
/// hypothesis, and withholds it from `export-oracle-verdicts` (even at an
/// earlier `--revision`).
#[test]
fn typed_v7_oracle_verdict_retraction_and_suppression_exclude_from_export_and_datalog() -> TestResult
{
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("workspace");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "v7-retract")?;
    let scope_text = scope.to_string();
    let mut ws = mneme_store::Workspace::create(&root, store_config())?;

    let d1 = digest("blake3", Unit("a1"));
    let d2 = digest("blake3", Unit("a2"));
    let d3 = digest("blake3", Unit("a3"));
    let base1 = ws.current_revision()?;
    let _ = ws.commit(mneme_store::CommitCommand {
        base: base1,
        actor: "v7-author".to_owned(),
        scope: scope.clone(),
        idempotency_key: "v7-retract-seed".to_owned(),
        records: vec![
            entity_draft(1, &scope, "hypothesis", Label("H1 retractable")),
            mneme_memory::build_oracle_verdict(mneme_memory::OracleVerdictOptions {
                record_id: record_id(0x91),
                revision_id: revision_id(0xe000_0091),
                scope: &scope,
                oracle_kind: "lean-proof",
                artifact_digest: &d1,
                outcome: mneme_core::OracleVerdictOutcome::Verified,
                hypothesis: mneme_core::Reference::local(
                    record_id(1),
                    mneme_core::RecordKind::Entity,
                ),
                boundary_conditions: None,
                artifact_sources: Vec::new(),
                receipt: None,
                status: mneme_core::OracleVerdictStatus::Accepted,
            }),
            mneme_memory::build_oracle_verdict(mneme_memory::OracleVerdictOptions {
                record_id: record_id(0x92),
                revision_id: revision_id(0xe000_0092),
                scope: &scope,
                oracle_kind: "lockbox-metric",
                artifact_digest: &d2,
                outcome: mneme_core::OracleVerdictOutcome::Inconclusive,
                hypothesis: mneme_core::Reference::local(
                    record_id(1),
                    mneme_core::RecordKind::Entity,
                ),
                boundary_conditions: None,
                artifact_sources: Vec::new(),
                receipt: None,
                status: mneme_core::OracleVerdictStatus::Proposed,
            }),
            mneme_memory::build_oracle_verdict(mneme_memory::OracleVerdictOptions {
                record_id: record_id(0x93),
                revision_id: revision_id(0xe000_0093),
                scope: &scope,
                oracle_kind: "counterexample-search",
                artifact_digest: &d3,
                outcome: mneme_core::OracleVerdictOutcome::Falsified,
                hypothesis: mneme_core::Reference::local(
                    record_id(1),
                    mneme_core::RecordKind::Entity,
                ),
                boundary_conditions: None,
                artifact_sources: Vec::new(),
                receipt: None,
                status: mneme_core::OracleVerdictStatus::Rejected,
            }),
        ],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;
    let before_retract = ws.current_revision()?.to_hex();
    let snap = ws.snapshot()?;
    let prev_v1 = snap
        .records
        .iter()
        .find(|r| r.record_id == record_id(0x91))
        .ok_or_else(|| invalid("missing v1"))?
        .clone();
    drop(ws);

    // Before retraction: H1 is closed by accepted v1; rejected v3 is withheld.
    assert!(query_rows(&root, &scope_text, "open_hypothesis")?.is_empty());
    let (tuples_before, summary_before) = export(&root, &scope_text)?;
    assert_eq!(summary_before["tuples"], 2);
    assert_eq!(summary_before["withheldCount"], 1);
    assert_eq!(
        withheld(&summary_before, &id(0x93))?["reason"],
        "verdict was rejected"
    );
    let obs_before = tuples_before
        .iter()
        .find(|t| t["verdict"]["id"] == id(0x92))
        .ok_or_else(|| invalid("observer before"))?;
    assert_eq!(obs_before["derived"]["open_hypothesis"], false);

    // Retract v1 via replacement revision.
    let mut ws = mneme_store::Workspace::open(&root, store_config())?;
    let retracted = mneme_memory::build_oracle_verdict_revision(
        &prev_v1,
        revision_id(0xf000_0091),
        mneme_core::OracleVerdictStatus::Retracted,
    )?;
    let base2 = ws.current_revision()?;
    let _ = ws.commit(mneme_store::CommitCommand {
        base: base2,
        actor: "v7-author".to_owned(),
        scope,
        idempotency_key: "v7-retract-v1".to_owned(),
        records: vec![retracted],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;
    drop(ws);

    // After retraction: v1 disappears from verdict/6 and H1 re-opens.
    let verdict_rows = query_rows(&root, &scope_text, "verdict")?;
    assert_eq!(verdict_rows.len(), 1);
    assert_eq!(verdict_rows[0][0], id(0x92));
    assert_eq!(
        query_rows(&root, &scope_text, "open_hypothesis")?,
        vec![vec![id(1), "H1 retractable".to_owned()]]
    );

    // Both HEAD and historical `--revision` withhold the retracted verdict.
    for extra in [vec![], vec!["--revision", before_retract.as_str()]] {
        let mut cmd = vec![
            "memory",
            "export-oracle-verdicts",
            text(&root)?,
            "--scope",
            scope_text.as_str(),
        ];
        cmd.extend(extra);
        let output = succeed(&cmd)?;
        let tuples = String::from_utf8(output.stdout)?
            .lines()
            .map(serde_json::from_str)
            .collect::<Result<Vec<serde_json::Value>, _>>()?;
        let summary: serde_json::Value = serde_json::from_slice(&output.stderr)?;
        assert_eq!(
            keys(&tuples)?,
            vec![(id(1), id(0x92), id(0x92), "inconclusive".to_owned())]
        );
        assert_eq!(tuples[0]["derived"]["open_hypothesis"], true);
        assert_eq!(summary["withheldCount"], 2);
        assert_eq!(
            withheld(&summary, &id(0x91))?["reason"],
            "verdict was retracted"
        );
        assert_eq!(
            withheld(&summary, &id(0x93))?["reason"],
            "verdict was rejected"
        );
    }
    Ok(())
}

/// Forgetting a `SourceRevision` cited in a schema v7 `oracle-verdict`'s
/// `artifact-sources` propagates `Forget` to the dependent `OracleVerdict`,
/// removing it from Datalog `verdict/6`, re-opening its hypothesis, and
/// excluding/withholding it from both HEAD and historical `--revision`/`--as-of`
/// exports.
#[test]
fn typed_v7_oracle_verdict_forget_propagation_erases_verdict_from_export_and_datalog() -> TestResult
{
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("workspace");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "v7-forget")?;
    let scope_text = scope.to_string();
    let mut ws = mneme_store::Workspace::create(&root, store_config())?;

    let src_bytes = b"ephemeral proof log for forget propagation test\n";
    let (src_draft, src_blob) = mneme_memory::build_source(
        record_id(0x75),
        revision_id(0xe000_0075),
        &scope,
        mneme_memory::SourceOptions {
            media_type: "text/plain",
            bytes: src_bytes,
            entity: Some(record_id(1)),
            path_hint: Some("artifacts/proof.log"),
        },
    )?;
    let cited_digest =
        mneme_core::format_artifact_digest(mneme_core::ContentDigest::of_source_bytes(src_bytes));
    let obs_digest = digest("blake3", Unit("77"));

    let base = ws.current_revision()?;
    let _ = ws.commit(mneme_store::CommitCommand {
        base,
        actor: "v7-author".to_owned(),
        scope: scope.clone(),
        idempotency_key: "v7-forget-seed".to_owned(),
        records: vec![
            entity_draft(1, &scope, "hypothesis", Label("H1 forgettable")),
            src_draft,
            mneme_memory::build_oracle_verdict(mneme_memory::OracleVerdictOptions {
                record_id: record_id(0xa1),
                revision_id: revision_id(0xe000_00a1),
                scope: &scope,
                oracle_kind: "counterexample-search",
                artifact_digest: &cited_digest,
                outcome: mneme_core::OracleVerdictOutcome::Falsified,
                hypothesis: mneme_core::Reference::local(
                    record_id(1),
                    mneme_core::RecordKind::Entity,
                ),
                boundary_conditions: Some("single gpu"),
                artifact_sources: vec![mneme_core::Reference::pinned(
                    record_id(0x75),
                    revision_id(0xe000_0075),
                    mneme_core::RecordKind::SourceRevision,
                )],
                receipt: None,
                status: mneme_core::OracleVerdictStatus::Accepted,
            }),
            mneme_memory::build_oracle_verdict(mneme_memory::OracleVerdictOptions {
                record_id: record_id(0xa2),
                revision_id: revision_id(0xe000_00a2),
                scope: &scope,
                oracle_kind: "lockbox-metric",
                artifact_digest: &obs_digest,
                outcome: mneme_core::OracleVerdictOutcome::Inconclusive,
                hypothesis: mneme_core::Reference::local(
                    record_id(1),
                    mneme_core::RecordKind::Entity,
                ),
                boundary_conditions: None,
                artifact_sources: Vec::new(),
                receipt: None,
                status: mneme_core::OracleVerdictStatus::Proposed,
            }),
        ],
        source_blobs: vec![src_blob],
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;
    let pre_forget = ws.current_revision()?.to_hex();
    drop(ws);
    let as_of = latest_recorded_at(&root)?;

    // Before forget: both verdicts project and export; H1 is closed by 0xa1.
    assert_eq!(query_rows(&root, &scope_text, "verdict")?.len(), 2);
    assert!(query_rows(&root, &scope_text, "open_hypothesis")?.is_empty());

    // Forget the cited SourceRevision -> retention propagates Forget to 0xa1.
    let forgotten = report(&[
        "memory",
        "retain",
        text(&root)?,
        "forget",
        "--scope",
        &scope_text,
        "--actor",
        "v7-author",
        "--idempotency-key",
        "forget-v7-source",
        "--source",
        &id(0x75),
    ])?;
    assert_eq!(forgotten["operationKind"], "forget");

    // After forget: Datalog drops 0xa1 and H1 re-opens.
    let verdict_rows = query_rows(&root, &scope_text, "verdict")?;
    assert_eq!(verdict_rows.len(), 1);
    assert_eq!(verdict_rows[0][0], id(0xa2));
    assert_eq!(
        query_rows(&root, &scope_text, "open_hypothesis")?,
        vec![vec![id(1), "H1 forgettable".to_owned()]]
    );

    // HEAD export omits the forgotten verdict completely and marks H1 open.
    let (head_tuples, head_summary) = export(&root, &scope_text)?;
    assert_eq!(head_summary["eligibilityGeneration"], 2);
    assert_eq!(
        keys(&head_tuples)?,
        vec![(id(1), id(0xa2), id(0xa2), "inconclusive".to_owned())]
    );
    assert_eq!(head_tuples[0]["derived"]["open_hypothesis"], true);

    // Historical `--revision` and `--as-of` exports withhold 0xa1 as forgotten.
    for extra in [
        vec!["--revision", pre_forget.as_str()],
        vec!["--as-of", as_of.as_str()],
    ] {
        let mut cmd = vec![
            "memory",
            "export-oracle-verdicts",
            text(&root)?,
            "--scope",
            scope_text.as_str(),
        ];
        cmd.extend(extra);
        let output = succeed(&cmd)?;
        let tuples = String::from_utf8(output.stdout)?
            .lines()
            .map(serde_json::from_str)
            .collect::<Result<Vec<serde_json::Value>, _>>()?;
        let summary: serde_json::Value = serde_json::from_slice(&output.stderr)?;
        assert_eq!(summary["eligibilityGeneration"], 2);
        assert_eq!(
            keys(&tuples)?,
            vec![(id(1), id(0xa2), id(0xa2), "inconclusive".to_owned())]
        );
        assert_eq!(tuples[0]["derived"]["open_hypothesis"], true);
        if summary["withheldCount"] != 0 {
            assert_eq!(
                withheld(&summary, &id(0xa1))?["reason"],
                "verdict was forgotten by retention"
            );
        }
    }
    Ok(())
}

#[test]
fn export_oracle_verdicts_uses_scope_limited_reads_despite_corrupt_foreign_scope() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = seeded(dir.path())?;
    let pre_foreign_rev = head(&root)?;

    // Commit a retained source-revision payload in an unrelated foreign scope.
    let foreign_scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "foreign-corrupt")
            .map_err(invalid)?;
    let foreign_bytes = b"foreign scope source payload that will be corrupted";
    let (foreign_source, foreign_blob) = mneme_memory::build_source(
        mneme_core::RecordId::from_bytes([0xf1; 16]),
        mneme_core::RevisionId::from_bytes([0xf2; 16]),
        &foreign_scope,
        mneme_memory::SourceOptions {
            bytes: foreign_bytes,
            media_type: "text/plain; charset=utf-8",
            entity: None,
            path_hint: Some("foreign.txt"),
        },
    )
    .map_err(|error| invalid(&error.to_string()))?;
    {
        let mut ws = mneme_store::Workspace::open(
            &root,
            mneme_store::WorkspaceConfig {
                clock: Box::new(mneme_store::SystemClock),
                faults: Box::new(mneme_store::NoFaults),
            },
        )?;
        let base = ws.current_revision()?;
        ws.commit(mneme_store::CommitCommand {
            base,
            actor: "foreign-author".to_owned(),
            scope: foreign_scope.clone(),
            idempotency_key: "foreign-corrupt-source".to_owned(),
            records: vec![foreign_source],
            source_blobs: vec![foreign_blob],
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })?;
    }

    // Corrupt the foreign scope's retained source blob on disk.
    let foreign_blob_path = mneme_store::payload::blob_path(
        &root,
        mneme_core::ContentDigest::of_source_bytes(foreign_bytes),
    );
    std::fs::write(&foreign_blob_path, b"corrupted-foreign-payload")?;

    // Target scope export succeeds at HEAD despite corrupt foreign scope.
    let (head_tuples, head_summary) = export(&root, SCOPE)?;
    assert!(!head_tuples.is_empty(), "expected target scope tuples");
    assert_eq!(head_summary["scope"], SCOPE);

    // Historical `--revision` export for target scope also succeeds.
    let past_output = succeed(&[
        "memory",
        "export-oracle-verdicts",
        text(&root)?,
        "--scope",
        SCOPE,
        "--revision",
        pre_foreign_rev.as_str(),
    ])?;
    let past_tuples: Vec<serde_json::Value> = String::from_utf8(past_output.stdout)?
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(past_tuples.len(), head_tuples.len());

    // Exporting the corrupted foreign scope itself still fails closed.
    let foreign_output = run(&[
        "memory",
        "export-oracle-verdicts",
        text(&root)?,
        "--scope",
        "project:foreign-corrupt",
    ])?;
    assert!(
        !foreign_output.status.success(),
        "exporting a scope with a corrupted payload must fail closed"
    );
    Ok(())
}
