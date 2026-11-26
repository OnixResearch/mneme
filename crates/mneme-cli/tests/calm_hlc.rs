//! End-to-end CLI tests for CALM stratification, read-only Datalog commands,
//! and multi-vault `--attach` HLC causal cuts.
#![allow(clippy::expect_used)]

fn run_mneme(args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()
        .expect("run mneme binary")
}

fn value_dict(entries: Vec<(&str, mneme_core::Value)>) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary(
        entries
            .into_iter()
            .map(|(k, v)| (mneme_core::Symbol::from(k), v)),
    )
}

fn seed_entity(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    key: &str,
    id_byte: u8,
    entity_type: &str,
    label: &str,
) -> mneme_core::WorkspaceRevisionId {
    let config = || {
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        )
    };
    let mut ws = if root.exists() {
        mneme_store::Workspace::open(root, config()).expect("open workspace")
    } else {
        mneme_store::Workspace::create(root, config()).expect("create workspace")
    };
    let base = ws.current_revision().expect("base rev");
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "calm-hlc-cli-test".to_owned(),
        scope: scope.clone(),
        idempotency_key: key.to_owned(),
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
                    mneme_core::Value::symbol(entity_type),
                ),
                (
                    mneme_core::Symbol::from("label"),
                    mneme_core::Value::string(label),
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
    })
    .expect("commit entity");
    ws.current_revision().expect("current rev")
}

fn negated_rule_bundle() -> mneme_core::Value {
    let var = |name: &str| {
        value_dict(vec![
            ("kind", mneme_core::Value::symbol("variable")),
            ("name", mneme_core::Value::string(name)),
        ])
    };
    let constant = |val: mneme_core::Value| {
        value_dict(vec![
            ("kind", mneme_core::Value::symbol("constant")),
            ("value", val),
        ])
    };
    let atom = |pred: &str, terms: Vec<mneme_core::Value>| {
        value_dict(vec![
            ("predicate", mneme_core::Value::string(pred)),
            ("terms", mneme_core::Value::sequence(terms)),
        ])
    };
    let literal = |kind: &str, atom_val: mneme_core::Value| {
        value_dict(vec![
            ("kind", mneme_core::Value::symbol(kind)),
            ("atom", atom_val),
        ])
    };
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
                ("head", atom("unmatched_paper", vec![var("Label")])),
                (
                    "body",
                    mneme_core::Value::sequence(vec![
                        literal(
                            "positive",
                            atom(
                                "vault_entity",
                                vec![
                                    constant(mneme_core::Value::string("primary")),
                                    var("E"),
                                    constant(mneme_core::Value::symbol("paper")),
                                    var("Label"),
                                ],
                            ),
                        ),
                        literal(
                            "negative",
                            atom(
                                "vault_entity",
                                vec![
                                    constant(mneme_core::Value::string("primary")),
                                    var("E"),
                                    constant(mneme_core::Value::symbol("paper")),
                                    var("Label"),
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
fn unsealed_federated_negation_refuses_absence_and_single_vault_allows_it() {
    let temp = tempfile::tempdir().expect("tempdir");
    let primary = temp.path().join("primary");
    let attached = temp.path().join("attached");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");

    let primary_rev = seed_entity(&primary, &scope, "p1", 0x11, "paper", "calm-paper");
    let attached_rev = seed_entity(&attached, &scope, "a1", 0x21, "paper", "attached-paper");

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
    ]);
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
    ]);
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
}

#[cfg(unix)]
#[test]
fn memory_query_and_explain_missing_work_on_strict_read_only_vault() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().expect("tempdir");
    let vault = temp.path().join("readonly-vault");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");
    let _rev = seed_entity(&vault, &scope, "ro-1", 0x31, "paper", "immutable-paper");

    let rules_path = temp.path().join("ro-rules.json");
    std::fs::write(
        &rules_path,
        serde_json::to_string_pretty(&mneme_core::encode_document(&negated_rule_bundle()))
            .expect("encode bundle"),
    )
    .expect("write rules");

    // Lock down vault directory and files to strictly read-only (0555 dirs / 0444 files).
    fn set_readonly_tree(path: &std::path::Path, dir_mode: u32, file_mode: u32) {
        for entry in std::fs::read_dir(path).expect("read dir") {
            let entry = entry.expect("entry");
            let entry_path = entry.path();
            if entry_path.is_dir() {
                set_readonly_tree(&entry_path, dir_mode, file_mode);
            } else {
                std::fs::set_permissions(&entry_path, std::fs::Permissions::from_mode(file_mode))
                    .expect("chmod file");
            }
        }
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(dir_mode))
            .expect("chmod dir");
    }

    set_readonly_tree(&vault, 0o555, 0o444);

    let query_out = run_mneme(&[
        "memory",
        "query",
        vault.to_str().expect("vault utf8"),
        "--scope",
        "project:cedar",
        "--rules",
        rules_path.to_str().expect("rules utf8"),
        "--relation",
        "unmatched_paper",
    ]);
    let explain_out = run_mneme(&[
        "memory",
        "explain-missing",
        vault.to_str().expect("vault utf8"),
        "--scope",
        "project:cedar",
        "--rules",
        rules_path.to_str().expect("rules utf8"),
        "--atom",
        "unmatched_paper(\"immutable-paper\")",
    ]);

    // Restore writable permissions so tempdir cleanup succeeds even if assertions fail.
    set_readonly_tree(&vault, 0o755, 0o644);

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
}

#[test]
fn attach_without_pin_resolves_hlc_cut_and_respects_explicit_revision_pin() {
    let temp = tempfile::tempdir().expect("tempdir");
    let primary = temp.path().join("primary");
    let remote = temp.path().join("remote");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");

    let primary_rev = seed_entity(&primary, &scope, "p1", 0x41, "paper", "hlc-primary");
    let remote_rev1 = seed_entity(&remote, &scope, "r1", 0x42, "paper", "hlc-remote-v1");
    let remote_rev2 = seed_entity(&remote, &scope, "r2", 0x43, "paper", "hlc-remote-v2");

    let rules_path = temp.path().join("pos-rules.json");
    let var = |name: &str| {
        value_dict(vec![
            ("kind", mneme_core::Value::symbol("variable")),
            ("name", mneme_core::Value::string(name)),
        ])
    };
    let constant = |val: mneme_core::Value| {
        value_dict(vec![
            ("kind", mneme_core::Value::symbol("constant")),
            ("value", val),
        ])
    };
    let atom = |pred: &str, terms: Vec<mneme_core::Value>| {
        value_dict(vec![
            ("predicate", mneme_core::Value::string(pred)),
            ("terms", mneme_core::Value::sequence(terms)),
        ])
    };
    let literal = |kind: &str, atom_val: mneme_core::Value| {
        value_dict(vec![
            ("kind", mneme_core::Value::symbol(kind)),
            ("atom", atom_val),
        ])
    };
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
                ("head", atom("remote_paper", vec![var("Label")])),
                (
                    "body",
                    mneme_core::Value::sequence(vec![literal(
                        "positive",
                        atom(
                            "vault_entity",
                            vec![
                                constant(mneme_core::Value::string("notes")),
                                var("E"),
                                constant(mneme_core::Value::symbol("paper")),
                                var("Label"),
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
    ]);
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
    ]);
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
}
