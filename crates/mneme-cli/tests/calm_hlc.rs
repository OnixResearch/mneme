//! End-to-end CLI tests for CALM stratification, read-only Datalog commands,
//! and multi-vault `--attach` HLC causal cuts.
#![allow(clippy::expect_used)] // test fixtures fail at the assertion point, not a production path

type FixtureResult<T> = Result<T, Box<dyn std::error::Error>>;

fn run_mneme(args: &[&str]) -> std::io::Result<std::process::Output> {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()
}

fn value_dict(entries: Vec<(&str, mneme_core::Value)>) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary(
        entries
            .into_iter()
            .map(|(k, v)| (mneme_core::Symbol::from(k), v)),
    )
}

struct EntitySeed<'a> {
    key: &'a str,
    entity_type: &'a str,
    label: &'a str,
}

fn seed_entity(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    seed: EntitySeed<'_>,
    id_byte: u8,
) -> FixtureResult<mneme_core::WorkspaceRevisionId> {
    let config = || {
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        )
    };
    let mut ws = if root.exists() {
        mneme_store::Workspace::open(root, config())?
    } else {
        mneme_store::Workspace::create(root, config())?
    };
    let base = ws.current_revision()?;
    let outcome = ws.commit(mneme_store::CommitCommand {
        base,
        actor: "calm-hlc-cli-test".to_owned(),
        scope: scope.clone(),
        idempotency_key: seed.key.to_owned(),
        records: vec![mneme_store::RecordDraft {
            schema_version: 2,
            kind: mneme_core::RecordKind::Entity,
            record_id: mneme_core::RecordId::from_bytes([id_byte; 16]),
            revision_id: mneme_core::RevisionId::from_bytes([id_byte.wrapping_add(1); 16]),
            predecessor: None,
            scope: scope.clone(),
            payload: mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("entity-type"),
                    mneme_core::Value::symbol(seed.entity_type),
                ),
                (
                    mneme_core::Symbol::from("label"),
                    mneme_core::Value::string(seed.label),
                ),
                (
                    mneme_core::Symbol::from("properties"),
                    mneme_core::Value::dictionary([]),
                ),
            ]),
        }],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;
    let committed = ws.current_revision()?;
    assert_eq!(
        committed, outcome.revision,
        "seed commit outcome must report the workspace head revision"
    );
    assert_ne!(
        committed, base,
        "seed commit must advance the workspace revision"
    );
    Ok(committed)
}

fn value_variable(name: &str) -> mneme_core::Value {
    value_dict(vec![
        ("kind", mneme_core::Value::symbol("variable")),
        ("name", mneme_core::Value::string(name)),
    ])
}

fn value_constant(val: mneme_core::Value) -> mneme_core::Value {
    value_dict(vec![
        ("kind", mneme_core::Value::symbol("constant")),
        ("value", val),
    ])
}

fn value_atom(pred: &str, terms: Vec<mneme_core::Value>) -> mneme_core::Value {
    value_dict(vec![
        ("predicate", mneme_core::Value::string(pred)),
        ("terms", mneme_core::Value::sequence(terms)),
    ])
}

fn value_literal(kind: &str, atom_val: mneme_core::Value) -> mneme_core::Value {
    value_dict(vec![
        ("kind", mneme_core::Value::symbol(kind)),
        ("atom", atom_val),
    ])
}

fn negated_rule_bundle() -> mneme_core::Value {
    value_dict(vec![
        ("id", mneme_core::Value::string("cli-calm-negation")),
        ("version", mneme_core::Value::string("1")),
        ("schema-version", mneme_core::Value::integer(3)),
        (
            "base-predicates",
            value_dict(vec![("vault_entity", mneme_core::Value::integer(4))]),
        ),
        (
            "complete-predicates",
            mneme_core::Value::sequence(vec![mneme_core::Value::string("vault_entity")]),
        ),
        (
            "rules",
            mneme_core::Value::sequence(vec![value_dict(vec![
                ("id", mneme_core::Value::string("unmatched-paper")),
                (
                    "head",
                    value_atom("unmatched_paper", vec![value_variable("Label")]),
                ),
                (
                    "body",
                    mneme_core::Value::sequence(vec![
                        value_literal(
                            "positive",
                            value_atom(
                                "vault_entity",
                                vec![
                                    value_constant(mneme_core::Value::string("primary")),
                                    value_variable("E"),
                                    value_constant(mneme_core::Value::symbol("paper")),
                                    value_variable("Label"),
                                ],
                            ),
                        ),
                        value_literal(
                            "negative",
                            value_atom(
                                "vault_entity",
                                vec![
                                    value_constant(mneme_core::Value::string("primary")),
                                    value_variable("E"),
                                    value_constant(mneme_core::Value::symbol("paper")),
                                    value_variable("Label"),
                                ],
                            ),
                        ),
                    ]),
                ),
            ])]),
        ),
    ])
}

#[test]
fn unsealed_federated_negation_refuses_absence_and_single_vault_allows_it() -> FixtureResult<()> {
    let temp = tempfile::tempdir().expect("tempdir");
    let primary = temp.path().join("primary");
    let attached = temp.path().join("attached");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");

    let primary_rev = seed_entity(
        &primary,
        &scope,
        EntitySeed {
            key: "p1",
            entity_type: "paper",
            label: "calm-paper",
        },
        0x11,
    )?;
    let attached_rev = seed_entity(
        &attached,
        &scope,
        EntitySeed {
            key: "a1",
            entity_type: "paper",
            label: "attached-paper",
        },
        0x21,
    )?;

    let rules_path = temp.path().join("negated-rules.json");
    std::fs::write(
        &rules_path,
        serde_json::to_string_pretty(&mneme_core::encode_document(&negated_rule_bundle()))
            .expect("encode bundle"),
    )
    .expect("write rules");

    // 1. Single-vault local negation establishes closed-world absence (`absenceEstablished: true`).
    let single = run_mneme(&[
        "memory",
        "query",
        primary.to_str().expect("primary utf8"),
        "--scope",
        "project:cedar",
        "--rules",
        rules_path.to_str().expect("rules utf8"),
        "--relation",
        "unmatched_paper",
    ])?;
    assert!(
        single.status.success(),
        "single-vault query failed: {}",
        String::from_utf8_lossy(&single.stderr)
    );
    let single_json: serde_json::Value =
        serde_json::from_slice(&single.stdout).expect("single json");
    assert_eq!(single_json["status"], "complete");
    assert_eq!(single_json["rows"].as_array().expect("rows").len(), 0);
    assert_eq!(single_json["absenceEstablished"], true);

    // 2. Unsealed multi-vault `--attach` negation MUST refuse `absenceEstablished: true` (CALM Stratum B).
    let attach_arg = format!("notes={}", attached.display());
    let federated = run_mneme(&[
        "memory",
        "query",
        primary.to_str().expect("primary utf8"),
        "--scope",
        "project:cedar",
        "--rules",
        rules_path.to_str().expect("rules utf8"),
        "--relation",
        "unmatched_paper",
        "--attach",
        &attach_arg,
    ])?;
    assert!(
        federated.status.success(),
        "federated query failed: {}",
        String::from_utf8_lossy(&federated.stderr)
    );
    let fed_json: serde_json::Value =
        serde_json::from_slice(&federated.stdout).expect("federated json");
    assert_eq!(fed_json["status"], "complete");
    assert_eq!(fed_json["rows"].as_array().expect("rows").len(), 0);
    assert_eq!(fed_json["absenceEstablished"], false);
    assert!(fed_json["reason"].as_str().is_some());
    assert_eq!(
        fed_json["vaults"][0]["servedRevision"],
        primary_rev.to_hex()
    );
    assert_eq!(
        fed_json["vaults"][1]["servedRevision"],
        attached_rev.to_hex()
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn memory_query_and_explain_missing_work_on_strict_read_only_vault() -> FixtureResult<()> {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().expect("tempdir");
    let vault = temp.path().join("readonly-vault");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");
    let _rev = seed_entity(
        &vault,
        &scope,
        EntitySeed {
            key: "ro-1",
            entity_type: "paper",
            label: "immutable-paper",
        },
        0x31,
    )?;

    let rules_path = temp.path().join("ro-rules.json");
    std::fs::write(
        &rules_path,
        serde_json::to_string_pretty(&mneme_core::encode_document(&negated_rule_bundle()))
            .expect("encode bundle"),
    )
    .expect("write rules");

    // Lock down vault directory and files to strictly read-only (0555 dirs / 0444 files).
    fn set_readonly_tree(path: &std::path::Path, (dir_mode, file_mode): (u32, u32)) {
        let mut pending = vec![path.to_path_buf()];
        while let Some(dir) = pending.pop() {
            for entry in std::fs::read_dir(&dir).expect("read dir") {
                let entry = entry.expect("entry");
                let entry_path = entry.path();
                if entry_path.is_dir() {
                    pending.push(entry_path);
                } else {
                    std::fs::set_permissions(
                        &entry_path,
                        std::fs::Permissions::from_mode(file_mode),
                    )
                    .expect("chmod file");
                    let is_readonly = std::fs::metadata(&entry_path)
                        .expect("file metadata")
                        .permissions()
                        .readonly();
                    assert!(
                        is_readonly,
                        "file {} must be read-only",
                        entry_path.display()
                    );
                }
            }
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(dir_mode))
                .expect("chmod dir");
            let is_readonly = std::fs::metadata(&dir)
                .expect("dir metadata")
                .permissions()
                .readonly();
            assert!(is_readonly, "directory {} must be read-only", dir.display());
        }
    }

    set_readonly_tree(&vault, (0o555, 0o444));

    let outcomes = run_mneme(&[
        "memory",
        "query",
        vault.to_str().expect("vault utf8"),
        "--scope",
        "project:cedar",
        "--rules",
        rules_path.to_str().expect("rules utf8"),
        "--relation",
        "unmatched_paper",
    ])
    .and_then(|query_out| {
        run_mneme(&[
            "memory",
            "explain-missing",
            vault.to_str().expect("vault utf8"),
            "--scope",
            "project:cedar",
            "--rules",
            rules_path.to_str().expect("rules utf8"),
            "--atom",
            "unmatched_paper(\"immutable-paper\")",
        ])
        .map(|explain_out| (query_out, explain_out))
    });

    // Restore writable permissions before reporting command or assertion failures.
    set_readonly_tree(&vault, (0o755, 0o644));
    let (query_out, explain_out) = outcomes?;

    assert!(
        query_out.status.success(),
        "read-only memory query failed: {}",
        String::from_utf8_lossy(&query_out.stderr)
    );
    assert!(
        explain_out.status.success(),
        "read-only memory explain-missing failed: {}",
        String::from_utf8_lossy(&explain_out.stderr)
    );
    let explain_json: serde_json::Value =
        serde_json::from_slice(&explain_out.stdout).expect("explain json");
    assert_eq!(explain_json["status"], "missing");
    Ok(())
}

#[test]
fn attach_without_pin_resolves_hlc_cut_and_respects_explicit_revision_pin() -> FixtureResult<()> {
    let temp = tempfile::tempdir().expect("tempdir");
    let primary = temp.path().join("primary");
    let remote = temp.path().join("remote");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");

    let primary_rev = seed_entity(
        &primary,
        &scope,
        EntitySeed {
            key: "p1",
            entity_type: "paper",
            label: "hlc-primary",
        },
        0x41,
    )?;
    let remote_rev1 = seed_entity(
        &remote,
        &scope,
        EntitySeed {
            key: "r1",
            entity_type: "paper",
            label: "hlc-remote-v1",
        },
        0x42,
    )?;
    let remote_rev2 = seed_entity(
        &remote,
        &scope,
        EntitySeed {
            key: "r2",
            entity_type: "paper",
            label: "hlc-remote-v2",
        },
        0x43,
    )?;

    let rules_path = temp.path().join("pos-rules.json");
    let pos_bundle = value_dict(vec![
        ("id", mneme_core::Value::string("cli-hlc-positive")),
        ("version", mneme_core::Value::string("1")),
        ("schema-version", mneme_core::Value::integer(3)),
        (
            "base-predicates",
            value_dict(vec![("vault_entity", mneme_core::Value::integer(4))]),
        ),
        (
            "complete-predicates",
            mneme_core::Value::sequence(vec![mneme_core::Value::string("vault_entity")]),
        ),
        (
            "rules",
            mneme_core::Value::sequence(vec![value_dict(vec![
                ("id", mneme_core::Value::string("remote-paper")),
                (
                    "head",
                    value_atom("remote_paper", vec![value_variable("Label")]),
                ),
                (
                    "body",
                    mneme_core::Value::sequence(vec![value_literal(
                        "positive",
                        value_atom(
                            "vault_entity",
                            vec![
                                value_constant(mneme_core::Value::string("notes")),
                                value_variable("E"),
                                value_constant(mneme_core::Value::symbol("paper")),
                                value_variable("Label"),
                            ],
                        ),
                    )]),
                ),
            ])]),
        ),
    ]);
    std::fs::write(
        &rules_path,
        serde_json::to_string_pretty(&mneme_core::encode_document(&pos_bundle))
            .expect("encode bundle"),
    )
    .expect("write rules");

    // 1. Unpinned `--attach` mints one `read_hlc` and resolves both vaults to their latest revision <= read_hlc.
    let attach_unpinned = format!("notes={}", remote.display());
    let unpinned_out = run_mneme(&[
        "memory",
        "query",
        primary.to_str().expect("primary utf8"),
        "--scope",
        "project:cedar",
        "--rules",
        rules_path.to_str().expect("rules utf8"),
        "--relation",
        "remote_paper",
        "--attach",
        &attach_unpinned,
    ])?;
    assert!(
        unpinned_out.status.success(),
        "unpinned attach query failed: {}",
        String::from_utf8_lossy(&unpinned_out.stderr)
    );
    let unpinned_json: serde_json::Value =
        serde_json::from_slice(&unpinned_out.stdout).expect("unpinned json");
    assert_eq!(
        unpinned_json["vaults"][0]["servedRevision"],
        primary_rev.to_hex()
    );
    assert_eq!(
        unpinned_json["vaults"][1]["servedRevision"],
        remote_rev2.to_hex()
    );
    assert_eq!(unpinned_json["rows"].as_array().expect("rows").len(), 2);

    // 2. Explicit `@<REV>` pin overrides HLC resolution for that vault.
    let attach_pinned = format!("notes={}@{}", remote.display(), remote_rev1.to_hex());
    let pinned_out = run_mneme(&[
        "memory",
        "query",
        primary.to_str().expect("primary utf8"),
        "--scope",
        "project:cedar",
        "--rules",
        rules_path.to_str().expect("rules utf8"),
        "--relation",
        "remote_paper",
        "--attach",
        &attach_pinned,
    ])?;
    assert!(
        pinned_out.status.success(),
        "pinned attach query failed: {}",
        String::from_utf8_lossy(&pinned_out.stderr)
    );
    let pinned_json: serde_json::Value =
        serde_json::from_slice(&pinned_out.stdout).expect("pinned json");
    assert_eq!(
        pinned_json["vaults"][1]["servedRevision"],
        remote_rev1.to_hex()
    );
    assert_eq!(pinned_json["rows"].as_array().expect("rows").len(), 1);
    Ok(())
}
