//! Deterministic offline end-to-end tests for `mneme code index`,
//! `mneme code import-clones`, `mneme code ingest-oracle`, and
//! `examples/code-analysis-rules.json`.
#![allow(clippy::expect_used)] // Test fixtures fail by panic at the fixture boundary, never in production code.

fn run_mneme(args: &[&str]) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    Ok(std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()?)
}

fn run_git(repo: &std::path::Path, args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()?;
    assert!(
        out.status.success(),
        "git {} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn init_git_repo(repo: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    run_git(repo, &["init"])?;
    run_git(repo, &["config", "user.name", "Mneme Test"])?;
    run_git(repo, &["config", "user.email", "test@mneme.local"])?;
    Ok(())
}

fn write_file(path: &std::path::Path, content: &str) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, content)?;
    Ok(())
}

fn open_ws(root: &std::path::Path) -> Result<mneme_store::Workspace, Box<dyn std::error::Error>> {
    Ok(mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )?)
}

struct Relation<'a>(&'a str);

fn query_bundle(
    vault_str: &str,
    scope: impl AsRef<str>,
    rules: &std::path::Path,
    relation: Relation<'_>,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let scope = scope.as_ref();
    let out = run_mneme(&[
        "memory",
        "query",
        vault_str,
        "--scope",
        scope,
        "--rules",
        rules.to_str().ok_or("utf8 rules path")?,
        "--relation",
        relation.0,
        "--limit",
        "500",
    ])?;
    assert!(
        out.status.success(),
        "memory query {} failed: {}",
        relation.0,
        String::from_utf8_lossy(&out.stderr)
    );
    let result: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    assert!(
        result.is_object(),
        "memory query output must be a JSON object"
    );
    Ok(result)
}

fn prop_str<'a>(env: &'a mneme_core::RecordEnvelope, key: &str) -> Option<&'a str> {
    env.payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
        .and_then(|d| d.get(&mneme_core::Value::symbol(key)))
        .and_then(mneme_core::Value::as_string)
}

struct IndexedEntity<'a> {
    record: &'a mneme_core::RecordEnvelope,
    etype: &'a str,
    label: &'a str,
}

fn entity_facts(
    records: &[mneme_core::RecordEnvelope],
) -> Result<Vec<IndexedEntity<'_>>, &'static str> {
    records
        .iter()
        .filter(|record| record.kind == mneme_core::RecordKind::Entity)
        .map(|record| {
            let etype = record
                .payload
                .get("entity-type")
                .and_then(mneme_core::Value::as_symbol)
                .ok_or("indexed entity has no entity-type symbol")?
                .as_str();
            let label = record
                .payload
                .get("label")
                .and_then(mneme_core::Value::as_string)
                .ok_or("indexed entity has no label text")?;
            assert_ne!(label, "ignored.rs", ".gitignore file must not be indexed");
            assert_ne!(
                label, "must_not_be_indexed",
                ".gitignore symbol must not be indexed"
            );
            Ok(IndexedEntity {
                record,
                etype,
                label,
            })
        })
        .collect()
}

fn indexed_symbol_kind(etype: &str) -> bool {
    matches!(
        etype,
        "module" | "fn" | "struct" | "trait" | "enum" | "type" | "test"
    )
}

fn relation_types(
    records: &[mneme_core::RecordEnvelope],
) -> Result<std::collections::BTreeSet<&str>, &'static str> {
    records
        .iter()
        .filter(|record| record.kind == mneme_core::RecordKind::Relation)
        .map(|record| {
            record
                .payload
                .get("relation-type")
                .and_then(mneme_core::Value::as_symbol)
                .map(mneme_core::Symbol::as_str)
                .ok_or("indexed relation has no relation-type symbol")
        })
        .collect()
}

fn prop_sym<'a>(env: &'a mneme_core::RecordEnvelope, key: &str) -> Option<&'a str> {
    env.payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
        .and_then(|d| d.get(&mneme_core::Value::symbol(key)))
        .and_then(mneme_core::Value::as_symbol)
        .map(mneme_core::Symbol::as_str)
}

fn record_id_hex_from_tagged_val(
    val: &serde_json::Value,
) -> Result<String, Box<dyn std::error::Error>> {
    Ok(val["fields"][0]["v"]
        .as_str()
        .ok_or("record-id hex")?
        .to_owned())
}

#[test]
fn full_and_incremental_git_diff_indexing_tombstones_and_datalog_bundle()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir().expect("tempdir");
    let vault = tmp.path().join("vault");
    let repo = tmp.path().join("sample-repo");
    std::fs::create_dir_all(&repo).expect("create repo dir");
    init_git_repo(&repo)?;

    let vault_str = vault.to_str().expect("utf8 vault");
    let repo_str = repo.to_str().expect("utf8 repo");

    // 1. Initialize Mneme workspace
    let init = run_mneme(&["workspace", "init", vault_str])?;
    assert!(
        init.status.success(),
        "workspace init failed: {}",
        String::from_utf8_lossy(&init.stderr)
    );

    // 2. Populate multi-language fixture repository + .gitignore + untracked ignored file
    write_file(&repo.join(".gitignore"), "ignored.rs\n")?;
    write_file(
        &repo.join("ignored.rs"),
        "pub fn must_not_be_indexed() {}\n",
    )?;
    write_file(
        &repo.join("src/lib.rs"),
        r#"mod a;
mod b;
mod c;
mod dead;

pub trait Engine {
    fn step(&self);
}

pub struct Worker;

impl Engine for Worker {
    fn step(&self) {}
}

pub enum State {
    Ready,
    Done,
}

pub type WorkerId = u64;

pub fn entry_api() {
    a::caller_a();
}

pub fn untested_api() {}

#[test]
fn test_entry() {
    entry_api();
}
"#,
    )?;
    write_file(
        &repo.join("src/a.rs"),
        r#"use crate::b;

pub fn caller_a() {
    b::shared_fn();
}
"#,
    )?;
    write_file(
        &repo.join("src/b.rs"),
        r#"use crate::a;

pub fn shared_fn() {}
"#,
    )?;
    write_file(
        &repo.join("src/c.rs"),
        r#"use crate::a;

pub fn transitive_caller() {
    a::caller_a();
}
"#,
    )?;
    write_file(
        &repo.join("src/dead.rs"),
        r#"pub fn removed_fn() {}
"#,
    )?;
    write_file(
        &repo.join("web/app.ts"),
        r#"import { fmt } from './util';

export interface Greeter {
    greet(): string;
}

export class ConsoleGreeter implements Greeter {
    greet(): string {
        return fmt();
    }
}

export type Greeting = string;
export enum Mode { Fast, Safe }
export function run_app() {
    return fmt();
}
"#,
    )?;
    write_file(
        &repo.join("web/util.js"),
        r#"export function fmt() {
    return "ok";
}
"#,
    )?;
    write_file(
        &repo.join("py/mod_a.py"),
        r#"def public_py_fn():
    return _private_py_helper()

def _private_py_helper():
    return 1

def test_public_py():
    return public_py_fn()
"#,
    )?;
    write_file(
        &repo.join("nix/default.nix"),
        r#"{ pkgs ? import <nixpkgs> {} }:
{
  mkTool = name: pkgs.writeText name "ok";
}
"#,
    )?;

    run_git(&repo, &["add", "."])?;
    run_git(&repo, &["commit", "-m", "rev1"])?;
    let rev1 = run_git(&repo, &["rev-parse", "HEAD"])?;

    // Import a document mentioning `shared_fn` (live) and `removed_fn` (will be deleted in rev2).
    std::fs::create_dir_all(vault.join("working")).expect("working dir");
    write_file(
        &vault.join("working/arch.adoc"),
        "= Architecture\n\nCalls `shared_fn` and legacy `removed_fn`.\n",
    )?;
    let doc_imp = run_mneme(&[
        "document",
        "import",
        vault_str,
        "arch.adoc",
        "--scope",
        "project:code",
        "--actor",
        "doc-author",
        "--idempotency-key",
        "import-arch",
    ])?;
    assert!(
        doc_imp.status.success(),
        "document import failed: {}",
        String::from_utf8_lossy(&doc_imp.stderr)
    );

    // 3. Full initial index at rev1
    let idx1 = run_mneme(&[
        "code",
        "index",
        vault_str,
        repo_str,
        "--scope",
        "project:code",
        "--repo",
        "sample-repo",
    ])?;
    assert!(
        idx1.status.success(),
        "code index rev1 failed: {}",
        String::from_utf8_lossy(&idx1.stderr)
    );
    let idx1_json: serde_json::Value = serde_json::from_slice(&idx1.stdout).expect("idx1 json");
    assert_eq!(idx1_json["committed"], true);
    assert_eq!(idx1_json["incremental"], false);
    assert_eq!(idx1_json["gitRev"], rev1);

    // Verify exact byte spans and languages in workspace snapshot
    let ws1 = open_ws(&vault)?;
    let snap1 = ws1.snapshot().expect("snap1");
    let sources_by_rev: std::collections::BTreeMap<
        (mneme_core::RecordId, mneme_core::RevisionId),
        Vec<u8>,
    > = snap1
        .records
        .iter()
        .filter(|rec| rec.kind == mneme_core::RecordKind::SourceRevision)
        .filter_map(|rec| {
            let content = mneme_core::SourceContent::from_value(
                rec.payload.get("content").expect("content"),
                &mneme_core::Path::root(),
            )
            .expect("source content");
            let mneme_core::SourceContent::Retained(ret) = content else {
                return None;
            };
            let bytes = mneme_store::payload::read(&vault, ret.digest()).expect("read blob");
            Some(((rec.record_id, rec.revision_id), bytes))
        })
        .collect();

    let entities = entity_facts(&snap1.records).expect("indexed entity metadata");
    let entity_kinds: std::collections::BTreeSet<&str> =
        entities.iter().map(|entity| entity.etype).collect();
    let file_ids_by_path: std::collections::BTreeMap<&str, String> = entities
        .iter()
        .filter(|entity| entity.etype == "file")
        .map(|entity| (entity.label, entity.record.record_id.to_hex()))
        .collect();
    let symbol_ids_by_label: std::collections::BTreeMap<&str, String> = entities
        .iter()
        .filter(|entity| indexed_symbol_kind(entity.etype))
        .map(|entity| (entity.label, entity.record.record_id.to_hex()))
        .collect();
    let relation_types = relation_types(&snap1.records).expect("indexed relation metadata");

    for entity in &entities {
        if indexed_symbol_kind(entity.etype) {
            let rec = entity.record;
            let span_val = rec
                .payload
                .get("properties")
                .and_then(mneme_core::Value::as_dictionary)
                .and_then(|d| d.get(&mneme_core::Value::symbol("span")))
                .expect("symbol span");
            let span = mneme_core::SourceSpan::from_value(span_val, &mneme_core::Path::root())
                .expect("valid span");
            let src_ref_val = rec
                .payload
                .get("properties")
                .and_then(mneme_core::Value::as_dictionary)
                .and_then(|d| d.get(&mneme_core::Value::symbol("source")))
                .expect("symbol source pin");
            let src_ref = mneme_core::Reference::from_value(src_ref_val, &mneme_core::Path::root())
                .expect("valid source ref");
            let mneme_core::Reference::Pinned {
                target: sid,
                revision: srev,
                ..
            } = src_ref
            else {
                unreachable!("expected pinned source ref, got {src_ref:?}");
            };
            let bytes = sources_by_rev
                .get(&(sid, srev))
                .expect("pinned source bytes present");
            let start = usize::try_from(span.start()).expect("start usize");
            let end = usize::try_from(span.end()).expect("end usize");
            let slice = std::str::from_utf8(&bytes[start..=end]).expect("utf8 span");
            let short_name = prop_str(rec, "name").expect("name property");
            assert!(
                slice.contains(short_name),
                "span slice {slice:?} must contain symbol name {short_name:?}"
            );
        }
    }

    for expected_kind in [
        "file", "module", "fn", "struct", "trait", "enum", "type", "test",
    ] {
        assert!(
            entity_kinds.contains(expected_kind),
            "missing entity kind {expected_kind}"
        );
    }
    for expected_rel in [
        "defines",
        "imports",
        "calls",
        "implements",
        "tests",
        "in_file",
    ] {
        assert!(
            relation_types.contains(expected_rel),
            "missing relation type {expected_rel}"
        );
    }
    assert!(symbol_ids_by_label.contains_key("run_app"));
    assert!(symbol_ids_by_label.contains_key("fmt"));
    assert!(symbol_ids_by_label.contains_key("public_py_fn"));
    assert!(symbol_ids_by_label.contains_key("mkTool"));
    assert!(symbol_ids_by_label.contains_key("removed_fn"));
    assert!(file_ids_by_path.contains_key("src/dead.rs"));

    // 4. Idempotent replay at rev1 (incremental and --full)
    let replay_inc = run_mneme(&[
        "code",
        "index",
        vault_str,
        repo_str,
        "--scope",
        "project:code",
        "--repo",
        "sample-repo",
    ])?;
    assert!(replay_inc.status.success());
    let replay_inc_json: serde_json::Value =
        serde_json::from_slice(&replay_inc.stdout).expect("replay json");
    assert_eq!(replay_inc_json["committed"], false);
    assert_eq!(replay_inc_json["incremental"], true);

    let replay_full = run_mneme(&[
        "code",
        "index",
        vault_str,
        repo_str,
        "--scope",
        "project:code",
        "--repo",
        "sample-repo",
        "--full",
    ])?;
    assert!(replay_full.status.success());
    let replay_full_json: serde_json::Value =
        serde_json::from_slice(&replay_full.stdout).expect("replay full json");
    assert_eq!(replay_full_json["committed"], false);
    assert_eq!(replay_full_json["recordsWritten"], 0);

    // 5. Incremental git diff rev1..rev2: delete src/dead.rs and modify src/c.rs
    std::fs::remove_file(repo.join("src/dead.rs")).expect("remove dead.rs");
    write_file(
        &repo.join("src/lib.rs"),
        r#"mod a;
mod b;
mod c;

pub trait Engine {
    fn step(&self);
}

pub struct Worker;

impl Engine for Worker {
    fn step(&self) {}
}

pub enum State {
    Ready,
    Done,
}

pub type WorkerId = u64;

pub fn entry_api() {
    a::caller_a();
}

pub fn untested_api() {}

#[test]
fn test_entry() {
    entry_api();
}
"#,
    )?;
    write_file(
        &repo.join("src/c.rs"),
        r#"use crate::a;

pub fn transitive_caller() {
    a::caller_a();
}

pub fn newly_added_fn() {}
"#,
    )?;
    run_git(&repo, &["add", "-A"])?;
    run_git(&repo, &["commit", "-m", "rev2"])?;
    let rev2 = run_git(&repo, &["rev-parse", "HEAD"])?;

    let idx2 = run_mneme(&[
        "code",
        "index",
        vault_str,
        repo_str,
        "--scope",
        "project:code",
        "--repo",
        "sample-repo",
    ])?;
    assert!(
        idx2.status.success(),
        "incremental index rev2 failed: {}",
        String::from_utf8_lossy(&idx2.stderr)
    );
    let idx2_json: serde_json::Value = serde_json::from_slice(&idx2.stdout).expect("idx2 json");
    assert_eq!(idx2_json["committed"], true);
    assert_eq!(idx2_json["incremental"], true);
    assert_eq!(idx2_json["prevRev"], rev1);
    assert_eq!(idx2_json["gitRev"], rev2);
    assert_eq!(idx2_json["filesDeleted"], 1);
    assert!(idx2_json["tombstonedRecords"].as_u64().unwrap_or(0) >= 3);

    // Verify src/dead.rs and removed_fn are tombstoned from current snapshot
    let ws2 = open_ws(&vault)?;
    let snap2 = ws2.snapshot().expect("snap2");
    let live_labels: std::collections::BTreeSet<String> = snap2
        .records
        .iter()
        .filter(|r| {
            r.kind == mneme_core::RecordKind::Entity
                && r.payload
                    .get("entity-type")
                    .and_then(mneme_core::Value::as_symbol)
                    .map(mneme_core::Symbol::as_str)
                    != Some("symbol_ref")
        })
        .filter_map(|r| {
            r.payload
                .get("label")
                .and_then(mneme_core::Value::as_string)
                .map(str::to_owned)
        })
        .collect();
    assert!(!live_labels.contains("src/dead.rs"));
    assert!(!live_labels.contains("removed_fn"));
    assert!(live_labels.contains("newly_added_fn"));

    // 6. Run standing Datalog bundle `examples/code-analysis-rules.json` via CLI
    let rules_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/code-analysis-rules.json");

    // 6a. blast_radius(Symbol, Caller)
    let blast = query_bundle(
        vault_str,
        "project:code",
        &rules_path,
        Relation("blast_radius"),
    )?;
    assert_eq!(blast["status"], "complete");
    assert_eq!(blast["exhaustive"], true);
    let blast_pairs: std::collections::BTreeSet<(String, String)> = blast["rows"]
        .as_array()
        .expect("blast rows")
        .iter()
        .map(|row| -> Result<(String, String), Box<dyn std::error::Error>> {
            Ok((
                record_id_hex_from_tagged_val(&row["values"][0])?,
                record_id_hex_from_tagged_val(&row["values"][1])?,
            ))
        })
        .collect::<Result<std::collections::BTreeSet<(String, String)>, Box<dyn std::error::Error>>>(
        )?;
    let shared_fn_id = symbol_ids_by_label
        .get("shared_fn")
        .expect("shared_fn id")
        .clone();
    let caller_a_id = symbol_ids_by_label
        .get("caller_a")
        .expect("caller_a id")
        .clone();
    let transitive_caller_id = symbol_ids_by_label
        .get("transitive_caller")
        .expect("transitive_caller id")
        .clone();
    let entry_api_id = symbol_ids_by_label
        .get("entry_api")
        .expect("entry_api id")
        .clone();
    let test_entry_id = symbol_ids_by_label
        .get("test_entry")
        .expect("test_entry id")
        .clone();
    assert!(blast_pairs.contains(&(shared_fn_id.clone(), caller_a_id.clone())));
    assert!(blast_pairs.contains(&(shared_fn_id.clone(), transitive_caller_id)));
    assert!(blast_pairs.contains(&(shared_fn_id, entry_api_id.clone())));
    assert!(blast_pairs.contains(&(entry_api_id.clone(), test_entry_id)));

    // 6b. untested_public_api(Fn)
    let untested = query_bundle(
        vault_str,
        "project:code",
        &rules_path,
        Relation("untested_public_api"),
    )?;
    assert_eq!(untested["status"], "complete");
    assert_eq!(untested["exhaustive"], true);
    let untested_ids: std::collections::BTreeSet<String> = untested["rows"]
        .as_array()
        .expect("untested rows")
        .iter()
        .map(|row| record_id_hex_from_tagged_val(&row["values"][0]))
        .collect::<Result<std::collections::BTreeSet<String>, Box<dyn std::error::Error>>>()?;
    let untested_api_id = symbol_ids_by_label
        .get("untested_api")
        .expect("untested_api id")
        .clone();
    assert!(untested_ids.contains(&untested_api_id));
    assert!(!untested_ids.contains(&entry_api_id));
    assert!(
        !untested_ids.contains(
            symbol_ids_by_label
                .get("public_py_fn")
                .expect("public_py_fn id")
        )
    );

    // 6c. dependency_cycle(ModA, ModB)
    let cycles = query_bundle(
        vault_str,
        "project:code",
        &rules_path,
        Relation("dependency_cycle"),
    )?;
    assert_eq!(cycles["status"], "complete");
    assert_eq!(cycles["exhaustive"], true);
    let cycle_pairs: std::collections::BTreeSet<(String, String)> = cycles["rows"]
        .as_array()
        .expect("cycle rows")
        .iter()
        .map(|row| -> Result<(String, String), Box<dyn std::error::Error>> {
            Ok((
                record_id_hex_from_tagged_val(&row["values"][0])?,
                record_id_hex_from_tagged_val(&row["values"][1])?,
            ))
        })
        .collect::<Result<std::collections::BTreeSet<(String, String)>, Box<dyn std::error::Error>>>(
        )?;
    let file_a_id = file_ids_by_path.get("src/a.rs").expect("a.rs id").clone();
    let file_b_id = file_ids_by_path.get("src/b.rs").expect("b.rs id").clone();
    let file_c_id = file_ids_by_path.get("src/c.rs").expect("c.rs id").clone();
    assert!(cycle_pairs.contains(&(file_a_id.clone(), file_b_id.clone())));
    assert!(cycle_pairs.contains(&(file_b_id, file_a_id)));
    assert!(
        !cycle_pairs
            .iter()
            .any(|(x, y)| x == &file_c_id || y == &file_c_id)
    );

    // 6d. stale_doc_ref(Doc, Ref)
    let stale = query_bundle(
        vault_str,
        "project:code",
        &rules_path,
        Relation("stale_doc_ref"),
    )?;
    assert_eq!(stale["status"], "complete");
    assert_eq!(stale["exhaustive"], true);
    let stale_rows = stale["rows"].as_array().expect("stale rows");
    assert_eq!(stale_rows.len(), 1, "only removed_fn ref must be stale");
    let stale_ref_hex = record_id_hex_from_tagged_val(&stale_rows[0]["values"][1])?;
    let stale_ref_rec = snap2
        .records
        .iter()
        .find(|r| r.record_id.to_hex() == stale_ref_hex)
        .expect("stale ref entity");
    assert_eq!(
        stale_ref_rec
            .payload
            .get("label")
            .and_then(mneme_core::Value::as_string),
        Some("removed_fn")
    );
    Ok(())
}

#[test]
fn vein_clones_stay_proposed_derive_cross_repo_clone_and_oracles_ingest()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir().expect("tempdir");
    let vault = tmp.path().join("vault");
    let repo = tmp.path().join("repo-a");
    std::fs::create_dir_all(&repo).expect("repo dir");
    init_git_repo(&repo)?;
    write_file(&repo.join("src/lib.rs"), "pub fn parse_hdr() {}\n")?;
    run_git(&repo, &["add", "."])?;
    run_git(&repo, &["commit", "-m", "init"])?;
    let rev = run_git(&repo, &["rev-parse", "HEAD"])?;

    let vault_str = vault.to_str().expect("utf8 vault");
    let repo_str = repo.to_str().expect("utf8 repo");
    assert!(
        run_mneme(&["workspace", "init", vault_str])?
            .status
            .success()
    );
    assert!(
        run_mneme(&[
            "code",
            "index",
            vault_str,
            repo_str,
            "--scope",
            "project:code",
            "--repo",
            "repo-a",
        ])?
        .status
        .success()
    );

    // 1. Import vein clone JSON with one cross-repo match and one same-repo match
    let vein_path = tmp.path().join("vein.json");
    let vein_json = serde_json::json!({
        "files_indexed": 3,
        "files_skipped_parse_error": 0,
        "units_indexed": 3,
        "matches": [
            {
                "kind": "function",
                "jaccard": 0.80,
                "containment": 0.90,
                "shared_shingles": 14,
                "exact_ast_match": "near-clone",
                "left": {
                    "repo": "repo-a",
                    "path": "src/lib.rs",
                    "kind": "function",
                    "symbol": "parse_hdr",
                    "start_line": 1,
                    "end_line": 1,
                    "line_count": 1,
                    "token_count": 50,
                    "blake3": "1111111111111111"
                },
                "right": {
                    "repo": "repo-b",
                    "path": "src/parser.rs",
                    "kind": "function",
                    "symbol": "read_hdr",
                    "start_line": 10,
                    "end_line": 20,
                    "line_count": 11,
                    "token_count": 50,
                    "blake3": "2222222222222222"
                }
            },
            {
                "kind": "function",
                "jaccard": 0.70,
                "containment": 0.75,
                "shared_shingles": 11,
                "exact_ast_match": "near-clone",
                "left": {
                    "repo": "repo-a",
                    "path": "src/lib.rs",
                    "kind": "function",
                    "symbol": "parse_hdr",
                    "start_line": 1,
                    "end_line": 1,
                    "line_count": 1,
                    "token_count": 50,
                    "blake3": "1111111111111111"
                },
                "right": {
                    "repo": "repo-a",
                    "path": "src/other.rs",
                    "kind": "function",
                    "symbol": "dup_hdr",
                    "start_line": 5,
                    "end_line": 15,
                    "line_count": 11,
                    "token_count": 48,
                    "blake3": "3333333333333333"
                }
            }
        ],
        "repeated_types": []
    });
    std::fs::write(&vein_path, serde_json::to_vec(&vein_json).expect("json")).expect("write vein");

    let imp = run_mneme(&[
        "code",
        "import-clones",
        vault_str,
        vein_path.to_str().expect("vein path"),
        "--scope",
        "project:code",
    ])?;
    assert!(
        imp.status.success(),
        "import-clones failed: {}",
        String::from_utf8_lossy(&imp.stderr)
    );
    let imp_json: serde_json::Value = serde_json::from_slice(&imp.stdout).expect("imp json");
    assert_eq!(imp_json["proposedCloneRelations"], 2);
    assert_eq!(imp_json["proposals"], 2);

    // Non-promotion check: every ast_clone_of relation and Proposal must remain `proposed`,
    // and zero accepted assertions exist.
    let ws = open_ws(&vault)?;
    let snap = ws.snapshot().expect("snap");
    let mut clone_rel_count = 0_usize;
    let mut proposal_count = 0_usize;
    for rec in &snap.records {
        if rec.kind == mneme_core::RecordKind::Relation
            && rec
                .payload
                .get("relation-type")
                .and_then(mneme_core::Value::as_symbol)
                .map(mneme_core::Symbol::as_str)
                == Some("ast_clone_of")
        {
            clone_rel_count += 1;
            assert_eq!(prop_sym(rec, "status"), Some("proposed"));
        } else if rec.kind == mneme_core::RecordKind::Proposal {
            proposal_count += 1;
            let status = rec
                .payload
                .get("status")
                .and_then(mneme_core::Value::as_symbol)
                .map(mneme_core::Symbol::as_str);
            assert_eq!(status, Some("proposed"));
        } else {
            assert_ne!(
                rec.kind,
                mneme_core::RecordKind::Assertion,
                "mined clone must never create an assertion"
            );
        }
    }
    assert_eq!(clone_rel_count, 2);
    assert_eq!(proposal_count, 2);

    // Verify `cross_repo_clone` derives ONLY the cross-repo pair (repo-a <-> repo-b)
    let rules_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/code-analysis-rules.json");
    let clones = query_bundle(
        vault_str,
        "project:code",
        &rules_path,
        Relation("cross_repo_clone"),
    )?;
    assert_eq!(clones["status"], "complete");
    assert_eq!(clones["exhaustive"], true);
    assert_eq!(clones["rows"].as_array().expect("rows").len(), 1);

    // 2. Ingest cargo test --message-format=json + cargo-octet JSON + just proofs JSON
    let cargo_json_path = tmp.path().join("cargo-test.ndjson");
    let cargo_ndjson = concat!(
        "{\"reason\":\"compiler-message\",\"message\":{\"code\":{\"code\":\"E0425\"},\"level\":\"warning\",\"message\":\"unused variable\",\"spans\":[{\"file_name\":\"src/lib.rs\",\"byte_start\":0,\"byte_end\":10,\"line_start\":1,\"column_start\":1,\"is_primary\":true}]}}\n",
        "{\"reason\":\"build-finished\",\"success\":true}\n"
    );
    std::fs::write(&cargo_json_path, cargo_ndjson).expect("write cargo ndjson");
    let ing_cargo = run_mneme(&[
        "code",
        "ingest-oracle",
        vault_str,
        cargo_json_path.to_str().expect("cargo path"),
        "--scope",
        "project:code",
        "--repo",
        "repo-a",
        "--git-rev",
        &rev,
    ])?;
    assert!(
        ing_cargo.status.success(),
        "ingest cargo failed: {}",
        String::from_utf8_lossy(&ing_cargo.stderr)
    );
    let ing_cargo_json: serde_json::Value =
        serde_json::from_slice(&ing_cargo.stdout).expect("cargo out");
    assert_eq!(ing_cargo_json["verdictsIngested"], 2);

    let octet_json_path = tmp.path().join("octet.json");
    let octet_json = serde_json::json!({
        "metadata": { "tool_name": "cargo-octet" },
        "findings": [
            {
                "lint": "raw_bool_parameter",
                "severity": "warning",
                "file": "src/lib.rs",
                "line": 1,
                "column": 1,
                "message": "sample finding"
            }
        ]
    });
    std::fs::write(
        &octet_json_path,
        serde_json::to_vec(&octet_json).expect("octet"),
    )
    .expect("write octet");
    let ing_octet = run_mneme(&[
        "code",
        "ingest-oracle",
        vault_str,
        octet_json_path.to_str().expect("octet path"),
        "--scope",
        "project:code",
        "--repo",
        "repo-a",
        "--git-rev",
        &rev,
    ])?;
    assert!(ing_octet.status.success());

    let proofs_json_path = tmp.path().join("proofs.json");
    let proofs_json = serde_json::json!({
        "tool": "just-proofs",
        "verdict": "passed",
        "axioms_ok": true,
        "summary": "all 13 Lean proof files verified"
    });
    std::fs::write(
        &proofs_json_path,
        serde_json::to_vec(&proofs_json).expect("proofs"),
    )
    .expect("write proofs");
    let ing_proofs = run_mneme(&[
        "code",
        "ingest-oracle",
        vault_str,
        proofs_json_path.to_str().expect("proofs path"),
        "--scope",
        "project:code",
        "--git-rev",
        &rev,
    ])?;
    assert!(ing_proofs.status.success());

    let ws_after = open_ws(&vault)?;
    let snap_after = ws_after.snapshot().expect("snap after oracles");
    let verdict_episodes = snap_after
        .records
        .iter()
        .filter(|r| {
            r.kind == mneme_core::RecordKind::Episode
                && r.payload
                    .get("episode-type")
                    .and_then(mneme_core::Value::as_symbol)
                    .map(mneme_core::Symbol::as_str)
                    == Some("oracle_verdict")
        })
        .count();
    assert_eq!(verdict_episodes, 5);
    let verdict_links = snap_after
        .records
        .iter()
        .filter(|r| {
            r.kind == mneme_core::RecordKind::Relation
                && r.payload
                    .get("relation-type")
                    .and_then(mneme_core::Value::as_symbol)
                    .map(mneme_core::Symbol::as_str)
                    == Some("oracle_verdict")
        })
        .count();
    assert_eq!(verdict_links, 2);
    Ok(())
}

#[test]
fn scip_json_import_adds_implements_and_calls_edges() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir().expect("tempdir");
    let vault = tmp.path().join("vault");
    let repo = tmp.path().join("scip-repo");
    std::fs::create_dir_all(&repo).expect("repo dir");
    init_git_repo(&repo)?;

    write_file(&repo.join("src/iface.rs"), "pub trait Runner {}\n")?;
    write_file(
        &repo.join("src/impls.rs"),
        "pub struct Job;\npub fn run_job() {}\n",
    )?;
    run_git(&repo, &["add", "."])?;
    run_git(&repo, &["commit", "-m", "scip"])?;

    let scip_path = tmp.path().join("scip.json");
    let scip_json = serde_json::json!({
        "documents": [
            {
                "relative_path": "src/iface.rs",
                "occurrences": [
                    { "range": [0, 10, 16], "symbol": "sym::Runner", "symbol_roles": 1 }
                ],
                "symbols": []
            },
            {
                "relative_path": "src/impls.rs",
                "occurrences": [
                    { "range": [0, 11, 14], "symbol": "sym::Job", "symbol_roles": 1 },
                    { "range": [1, 7, 14], "symbol": "sym::run_job", "symbol_roles": 1 },
                    { "range": [1, 18, 24], "symbol": "sym::Runner", "symbol_roles": 0 }
                ],
                "symbols": [
                    {
                        "symbol": "sym::Job",
                        "relationships": [
                            { "symbol": "sym::Runner", "is_implementation": true }
                        ]
                    }
                ]
            }
        ]
    });
    std::fs::write(
        &scip_path,
        serde_json::to_vec(&scip_json).expect("scip json"),
    )
    .expect("write scip");

    let vault_str = vault.to_str().expect("utf8 vault");
    let repo_str = repo.to_str().expect("utf8 repo");
    assert!(
        run_mneme(&["workspace", "init", vault_str])?
            .status
            .success()
    );
    let out = run_mneme(&[
        "code",
        "index",
        vault_str,
        repo_str,
        "--scope",
        "project:code",
        "--scip",
        scip_path.to_str().expect("scip path"),
    ])?;
    assert!(
        out.status.success(),
        "scip index failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let ws = open_ws(&vault)?;
    let snap = ws.snapshot().expect("snap");
    let has_impl = snap.records.iter().any(|r| {
        r.kind == mneme_core::RecordKind::Relation
            && r.payload
                .get("relation-type")
                .and_then(mneme_core::Value::as_symbol)
                .map(mneme_core::Symbol::as_str)
                == Some("implements")
    });
    assert!(has_impl, "SCIP relationship must emit implements relation");
    Ok(())
}

fn reference_target_hex(value: Option<&mneme_core::Value>) -> Option<String> {
    let reference = mneme_core::Reference::from_value(value?, &mneme_core::Path::root()).ok()?;
    match reference {
        mneme_core::Reference::Local { target, .. }
        | mneme_core::Reference::Pinned { target, .. } => Some(target.to_hex()),
        mneme_core::Reference::External { .. } | mneme_core::Reference::Unresolved { .. } => None,
    }
}

fn bfs_blast_radius(snap: &mneme_store::Snapshot) -> std::collections::BTreeSet<(String, String)> {
    let mut rev_adj: std::collections::BTreeMap<String, std::collections::BTreeSet<String>> =
        std::collections::BTreeMap::new();
    let mut nodes: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for rec in &snap.records {
        if rec.kind != mneme_core::RecordKind::Relation {
            continue;
        }
        let rel_type = rec
            .payload
            .get("relation-type")
            .and_then(mneme_core::Value::as_symbol)
            .map(mneme_core::Symbol::as_str);
        if rel_type != Some("calls") {
            continue;
        }
        let Some(from_hex) = reference_target_hex(rec.payload.get("from")) else {
            continue;
        };
        let Some(to_hex) = reference_target_hex(rec.payload.get("to")) else {
            continue;
        };
        rev_adj
            .entry(to_hex.clone())
            .or_default()
            .insert(from_hex.clone());
        nodes.insert(to_hex);
        nodes.insert(from_hex);
    }
    let mut pairs = std::collections::BTreeSet::new();
    for sym in &nodes {
        let mut seen = std::collections::BTreeSet::new();
        let mut queue = std::collections::VecDeque::from([sym.clone()]);
        while let Some(curr) = queue.pop_front() {
            if let Some(callers) = rev_adj.get(&curr) {
                for caller in callers {
                    if seen.insert(caller.clone()) {
                        pairs.insert((sym.clone(), caller.clone()));
                        queue.push_back(caller.clone());
                    }
                }
            }
        }
    }
    pairs
}

fn extract_blast_pairs(
    rows: &[serde_json::Value],
) -> Result<std::collections::BTreeSet<(String, String)>, Box<dyn std::error::Error>> {
    rows.iter()
        .map(|row| {
            Ok((
                record_id_hex_from_tagged_val(&row["values"][0])?,
                record_id_hex_from_tagged_val(&row["values"][1])?,
            ))
        })
        .collect()
}

fn mcp_call_line(
    stdin: &mut std::process::ChildStdin,
    stdout: &mut std::io::BufReader<std::process::ChildStdout>,
    id: u64,
    arguments: serde_json::Value,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    use std::io::{BufRead, Write};
    let req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": {
            "name": "mneme_datalog_repl",
            "arguments": arguments
        }
    });
    writeln!(stdin, "{}", serde_json::to_string(&req)?)?;
    stdin.flush()?;
    let mut line = String::new();
    let _ = stdout.read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

fn verify_repl_raised_and_ceiling_budgets(
    vault: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    use std::io::{BufRead, Write};
    let session_file = vault
        .parent()
        .ok_or("vault parent")?
        .join("repl-session.json");
    std::fs::write(
        &session_file,
        serde_json::to_string_pretty(&serde_json::json!({
            "principal": "code-repl-agent",
            "workspace_root": vault,
            "scopes": ["project:code"]
        }))?,
    )?;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(["agent", "mcp", "--full-catalog", "--session"])
        .arg(&session_file)
        .env_remove("MNEME_MCP_CODE_MODE")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    let mut stdin = child.stdin.take().ok_or("stdin")?;
    let mut stdout = std::io::BufReader::new(child.stdout.take().ok_or("stdout")?);

    writeln!(
        stdin,
        "{}",
        serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}})
    )?;
    stdin.flush()?;
    let mut init_line = String::new();
    let _ = stdout.read_line(&mut init_line)?;

    // 1. Values above the hard server ceiling must fail closed with `limit`.
    let over_ceiling = mcp_call_line(
        &mut stdin,
        &mut stdout,
        2,
        serde_json::json!({
            "contract_version": 1,
            "request_id": "over-ceiling",
            "scope": "project:code",
            "action": "open",
            "limits": { "max_work": 500_000_001 }
        }),
    )?;
    assert_eq!(over_ceiling["result"]["isError"], true, "{over_ceiling}");
    let over_text = over_ceiling["result"]["content"][0]["text"]
        .as_str()
        .ok_or("over text")?;
    assert!(over_text.contains("\"limit\""), "{over_text}");

    // 2. Default session cannot request limit > default max_result_rows (1,000).
    let def_open = mcp_call_line(
        &mut stdin,
        &mut stdout,
        3,
        serde_json::json!({
            "contract_version": 1,
            "request_id": "def-open",
            "scope": "project:code",
            "action": "open"
        }),
    )?;
    assert_eq!(def_open["result"]["isError"], false, "{def_open}");
    let def_json: serde_json::Value = serde_json::from_str(
        def_open["result"]["content"][0]["text"]
            .as_str()
            .ok_or("def text")?,
    )?;
    assert_eq!(def_json["limits"]["max_work"], 100_000);
    assert_eq!(def_json["limits"]["max_result_rows"], 1_000);
    assert_eq!(def_json["limits"]["max_recursion_depth"], 32);
    let def_sid = def_json["sessionId"].as_str().ok_or("def sid")?;
    let over_query = mcp_call_line(
        &mut stdin,
        &mut stdout,
        4,
        serde_json::json!({
            "contract_version": 1,
            "request_id": "over-query",
            "scope": "project:code",
            "action": "query_relation",
            "session_id": def_sid,
            "relation": "entity",
            "limit": 2_000
        }),
    )?;
    assert_eq!(over_query["result"]["isError"], true, "{over_query}");

    // 3. Raised session budgets accept values above CLI defaults (within ceilings),
    // report them in `open` and `status`, and return >1,000 derived rows exhaustively.
    let raised_open = mcp_call_line(
        &mut stdin,
        &mut stdout,
        5,
        serde_json::json!({
            "contract_version": 1,
            "request_id": "raised-open",
            "scope": "project:code",
            "action": "open",
            "limits": {
                "max_work": 5_000_000,
                "max_time_ms": 60_000,
                "max_result_rows": 4_000,
                "max_supports_per_fact": 1,
                "max_recursion_depth": 64,
                "max_total_work": 10_000_000,
                "max_total_rows": 20_000
            }
        }),
    )?;
    assert_eq!(raised_open["result"]["isError"], false, "{raised_open}");
    let raised_json: serde_json::Value = serde_json::from_str(
        raised_open["result"]["content"][0]["text"]
            .as_str()
            .ok_or("raised text")?,
    )?;
    assert_eq!(raised_json["limits"]["max_work"], 5_000_000);
    assert_eq!(raised_json["limits"]["max_result_rows"], 4_000);
    assert_eq!(raised_json["limits"]["max_supports_per_fact"], 1);
    assert_eq!(raised_json["limits"]["max_recursion_depth"], 64);
    assert_eq!(raised_json["limits"]["max_total_rows"], 20_000);
    let sid = raised_json["sessionId"].as_str().ok_or("sid")?;

    let status_resp = mcp_call_line(
        &mut stdin,
        &mut stdout,
        6,
        serde_json::json!({
            "contract_version": 1,
            "request_id": "status-raised",
            "scope": "project:code",
            "action": "status",
            "session_id": sid
        }),
    )?;
    assert_eq!(status_resp["result"]["isError"], false, "{status_resp}");
    let status_json: serde_json::Value = serde_json::from_str(
        status_resp["result"]["content"][0]["text"]
            .as_str()
            .ok_or("status text")?,
    )?;
    assert_eq!(status_json["limits"]["max_result_rows"], 4_000);
    assert_eq!(status_json["limits"]["max_recursion_depth"], 64);

    // Derive a 1,100+ row relation (`fn_in_same_scope` over 35+ indexed functions -> >1,000 rows)
    // to prove raised REPL limits actually lift the old 1,000-row ceiling end-to-end.
    let wide_rule = serde_json::json!({
        "id": "r-fn-pair",
        "head": {
            "predicate": "fn_pair",
            "terms": [
                { "kind": { "$symbol": "variable" }, "name": "A" },
                { "kind": { "$symbol": "variable" }, "name": "B" }
            ]
        },
        "body": [
            {
                "kind": { "$symbol": "positive" },
                "atom": {
                    "predicate": "entity",
                    "terms": [
                        { "kind": { "$symbol": "variable" }, "name": "A" },
                        { "kind": { "$symbol": "constant" }, "value": { "$symbol": "fn" } },
                        { "kind": { "$symbol": "variable" }, "name": "LA" }
                    ]
                }
            },
            {
                "kind": { "$symbol": "positive" },
                "atom": {
                    "predicate": "entity",
                    "terms": [
                        { "kind": { "$symbol": "variable" }, "name": "B" },
                        { "kind": { "$symbol": "constant" }, "value": { "$symbol": "fn" } },
                        { "kind": { "$symbol": "variable" }, "name": "LB" }
                    ]
                }
            }
        ]
    });
    let add_wide = mcp_call_line(
        &mut stdin,
        &mut stdout,
        7,
        serde_json::json!({
            "contract_version": 1,
            "request_id": "add-wide",
            "scope": "project:code",
            "action": "add_rule",
            "session_id": sid,
            "rule": wide_rule
        }),
    )?;
    assert_eq!(add_wide["result"]["isError"], false, "{add_wide}");

    let query = mcp_call_line(
        &mut stdin,
        &mut stdout,
        8,
        serde_json::json!({
            "contract_version": 1,
            "request_id": "query-wide",
            "scope": "project:code",
            "action": "query_relation",
            "session_id": sid,
            "relation": "fn_pair",
            "limit": 4_000
        }),
    )?;
    assert_eq!(query["result"]["isError"], false, "{query}");
    let q_json: serde_json::Value = serde_json::from_str(
        query["result"]["content"][0]["text"]
            .as_str()
            .ok_or("query text")?,
    )?;
    assert_eq!(q_json["result"]["status"], "complete");
    assert_eq!(q_json["result"]["exhaustive"], true);
    assert_eq!(q_json["result"]["truncated"], false);
    let rows = q_json["result"]["rows"].as_array().ok_or("rows")?;
    assert_eq!(
        rows.len(),
        3_025,
        "55 indexed functions must yield 55*55 = 3,025 pairs above the old 1,000-row REPL cap"
    );

    drop(stdin);
    let status = child.wait()?;
    assert!(status.success());
    Ok(())
}

#[test]
fn code_analysis_bundle_and_repl_budgets_handle_deep_chain_without_silent_truncation()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir().expect("tempdir");
    let vault = tmp.path().join("vault");
    let repo = tmp.path().join("deep-chain-repo");
    std::fs::create_dir_all(&repo)?;
    init_git_repo(&repo)?;

    // 35-function call chain (depth 34) + 20 top callers -> depth = 35 (> default 32)
    // and transitive blast_radius pairs = 35*34/2 + 20*35 = 1,295 (> default 1,000).
    let mut source = String::from("pub fn fn_00() {}\n");
    for idx in 1..35_usize {
        let prev = idx.saturating_sub(1);
        source.push_str(&format!("pub fn fn_{idx:02}() {{ fn_{prev:02}(); }}\n"));
    }
    for idx in 0..20_usize {
        source.push_str(&format!("pub fn caller_{idx:02}() {{ fn_34(); }}\n"));
    }
    write_file(&repo.join("src/lib.rs"), &source)?;
    run_git(&repo, &["add", "."])?;
    run_git(&repo, &["commit", "-m", "chain"])?;

    let vault_str = vault.to_str().ok_or("utf8 vault")?;
    let repo_str = repo.to_str().ok_or("utf8 repo")?;
    assert!(
        run_mneme(&["workspace", "init", vault_str])?
            .status
            .success()
    );
    let indexed = run_mneme(&[
        "code",
        "index",
        vault_str,
        repo_str,
        "--scope",
        "project:code",
        "--repo",
        "deep-chain-repo",
    ])?;
    assert!(
        indexed.status.success(),
        "index failed: {}",
        String::from_utf8_lossy(&indexed.stderr)
    );

    let ws = open_ws(&vault)?;
    let snap = ws.snapshot()?;
    let expected_pairs = bfs_blast_radius(&snap);
    assert_eq!(expected_pairs.len(), 1_295);

    let rules_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/code-analysis-rules.json");
    let rules_str = rules_path.to_str().ok_or("utf8 rules")?;

    // 1. Default CLI budgets must report non-exhaustive partial/timeout, never silent truncation.
    let default_out = run_mneme(&[
        "memory",
        "query",
        vault_str,
        "--scope",
        "project:code",
        "--rules",
        rules_str,
        "--relation",
        "blast_radius",
    ])?;
    assert!(default_out.status.success());
    let default_json: serde_json::Value = serde_json::from_slice(&default_out.stdout)?;
    assert_ne!(default_json["status"], "complete", "{default_json}");
    assert_eq!(default_json["exhaustive"], false, "{default_json}");

    // 2. Explicit raised CLI budgets must complete exhaustively and match BFS row-for-row.
    let raised_out = run_mneme(&[
        "memory",
        "query",
        vault_str,
        "--scope",
        "project:code",
        "--rules",
        rules_str,
        "--relation",
        "blast_radius",
        "--max-work",
        "500000",
        "--max-time-ms",
        "10000",
        "--max-result-rows",
        "2000",
        "--max-supports-per-fact",
        "1",
        "--max-recursion-depth",
        "64",
        "--limit",
        "2000",
    ])?;
    assert!(
        raised_out.status.success(),
        "raised query failed: {}",
        String::from_utf8_lossy(&raised_out.stderr)
    );
    let raised_json: serde_json::Value = serde_json::from_slice(&raised_out.stdout)?;
    assert_eq!(raised_json["status"], "complete");
    assert_eq!(raised_json["exhaustive"], true);
    assert_eq!(raised_json["truncated"], false);
    let raised_rows = raised_json["rows"].as_array().ok_or("raised rows")?;
    let cli_pairs = extract_blast_pairs(raised_rows)?;
    assert_eq!(cli_pairs, expected_pairs);

    // 3. Agent Datalog REPL handles raised budgets above CLI defaults and enforces hard ceilings.
    verify_repl_raised_and_ceiling_budgets(&vault)?;
    Ok(())
}

#[test]
fn code_index_avoids_false_cross_file_call_edges_and_short_circuits_noop_incremental()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir().expect("tempdir");
    let vault = tmp.path().join("vault");
    let repo = tmp.path().join("precision-repo");
    std::fs::create_dir_all(&repo)?;
    init_git_repo(&repo)?;

    write_file(
        &repo.join("src/types.rs"),
        r#"pub struct ZeroizingTopicKeys;
impl ZeroizingTopicKeys {
    pub fn with_capacity(_n: usize) -> Self { Self }
}

pub struct Delivery;
impl Delivery {
    pub fn clone(&self) -> Self { Self }
}

pub struct Recording;
impl Recording {
    pub fn format(&self) {}
}

pub struct Cursor;
impl Cursor {
    pub fn expect(&self, _msg: &str) {}
}
"#,
    )?;
    write_file(&repo.join("src/helper.rs"), "pub fn legit_target() {}\n")?;
    write_file(
        &repo.join("src/lib.rs"),
        r#"mod helper;
mod types;

pub fn caller(opt: Option<u8>, text: String) {
    let _v: Vec<u8> = Vec::with_capacity(16);
    let _ = std::fmt::format(format_args!("x"));
    let _ = text.clone();
    let _ = text.format();
    let _ = opt.expect("present");
    helper::legit_target();
}

pub fn exact_type_caller() {
    let _ = types::ZeroizingTopicKeys::with_capacity(4);
}
"#,
    )?;

    run_git(&repo, &["add", "."])?;
    run_git(&repo, &["commit", "-m", "rev1"])?;
    let rev1 = run_git(&repo, &["rev-parse", "HEAD"])?;

    let vault_str = vault.to_str().ok_or("utf8 vault")?;
    let repo_str = repo.to_str().ok_or("utf8 repo")?;
    assert!(
        run_mneme(&["workspace", "init", vault_str])?
            .status
            .success()
    );

    let idx1 = run_mneme(&[
        "code",
        "index",
        vault_str,
        repo_str,
        "--scope",
        "project:code",
        "--repo",
        "precision-repo",
    ])?;
    assert!(
        idx1.status.success(),
        "initial index failed: {}",
        String::from_utf8_lossy(&idx1.stderr)
    );
    let idx1_json: serde_json::Value = serde_json::from_slice(&idx1.stdout)?;
    assert_eq!(idx1_json["committed"], true);
    let head_rev_hex = idx1_json["revision"]
        .as_str()
        .ok_or("head revision hex")?
        .to_owned();

    // Verify call-graph precision in indexed snapshot.
    let ws = open_ws(&vault)?;
    let snap = ws.snapshot()?;
    let entities = entity_facts(&snap.records)?;
    let id_to_label: std::collections::BTreeMap<String, &str> = entities
        .iter()
        .map(|e| (e.record.record_id.to_hex(), e.label))
        .collect();
    let label_to_id: std::collections::BTreeMap<&str, String> = entities
        .iter()
        .filter(|e| indexed_symbol_kind(e.etype))
        .map(|e| (e.label, e.record.record_id.to_hex()))
        .collect();

    let caller_id = label_to_id.get("caller").ok_or("caller id")?;
    let exact_caller_id = label_to_id
        .get("exact_type_caller")
        .ok_or("exact_type_caller id")?;
    let mut caller_targets = std::collections::BTreeSet::new();
    let mut exact_targets = std::collections::BTreeSet::new();
    for rec in &snap.records {
        if rec.kind != mneme_core::RecordKind::Relation {
            continue;
        }
        let rel_type = rec
            .payload
            .get("relation-type")
            .and_then(mneme_core::Value::as_symbol)
            .map(mneme_core::Symbol::as_str);
        if rel_type != Some("calls") {
            continue;
        }
        let Some(from_hex) = reference_target_hex(rec.payload.get("from")) else {
            continue;
        };
        let Some(to_hex) = reference_target_hex(rec.payload.get("to")) else {
            continue;
        };
        if &from_hex == caller_id
            && let Some(&label) = id_to_label.get(&to_hex)
        {
            caller_targets.insert(label);
        }
        if &from_hex == exact_caller_id
            && let Some(&label) = id_to_label.get(&to_hex)
        {
            exact_targets.insert(label);
        }
    }

    assert!(
        caller_targets.contains("legit_target"),
        "expected legit_target call edge, got {caller_targets:?}"
    );
    for forbidden in [
        "ZeroizingTopicKeys::with_capacity",
        "Delivery::clone",
        "Recording::format",
        "Cursor::expect",
    ] {
        assert!(
            !caller_targets.contains(forbidden),
            "caller must not have bogus edge to {forbidden}; got {caller_targets:?}"
        );
    }
    assert!(
        exact_targets.contains("ZeroizingTopicKeys::with_capacity"),
        "explicit qualified call must still resolve; got {exact_targets:?}"
    );

    // No-op incremental re-index must short-circuit with exact expected JSON summary.
    let noop = run_mneme(&[
        "code",
        "index",
        vault_str,
        repo_str,
        "--scope",
        "project:code",
        "--repo",
        "precision-repo",
    ])?;
    assert!(
        noop.status.success(),
        "noop re-index failed: {}",
        String::from_utf8_lossy(&noop.stderr)
    );
    let noop_json: serde_json::Value = serde_json::from_slice(&noop.stdout)?;
    assert_eq!(
        noop_json,
        serde_json::json!({
            "repo": "precision-repo",
            "scope": "project:code",
            "prevRev": rev1,
            "gitRev": rev1,
            "incremental": true,
            "dryRun": false,
            "committed": false,
            "baseRevision": head_rev_hex,
            "revision": head_rev_hex,
            "filesIndexed": 0,
            "filesDeleted": 0,
            "recordsWritten": 0,
            "tombstonedRecords": 0,
        })
    );

    // Dry-run no-op incremental re-index must also preserve dryRun: true in exact JSON summary.
    let noop_dry = run_mneme(&[
        "code",
        "index",
        vault_str,
        repo_str,
        "--scope",
        "project:code",
        "--repo",
        "precision-repo",
        "--dry-run",
    ])?;
    assert!(noop_dry.status.success());
    let noop_dry_json: serde_json::Value = serde_json::from_slice(&noop_dry.stdout)?;
    assert_eq!(
        noop_dry_json,
        serde_json::json!({
            "repo": "precision-repo",
            "scope": "project:code",
            "prevRev": rev1,
            "gitRev": rev1,
            "incremental": true,
            "dryRun": true,
            "committed": false,
            "baseRevision": head_rev_hex,
            "revision": head_rev_hex,
            "filesIndexed": 0,
            "filesDeleted": 0,
            "recordsWritten": 0,
            "tombstonedRecords": 0,
        })
    );
    Ok(())
}

fn collect_call_edges_by_label(
    records: &[mneme_core::RecordEnvelope],
) -> Result<
    std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    Box<dyn std::error::Error>,
> {
    let entities = entity_facts(records)?;
    let id_to_label: std::collections::BTreeMap<String, &str> = entities
        .iter()
        .map(|e| (e.record.record_id.to_hex(), e.label))
        .collect();
    let mut by_caller: std::collections::BTreeMap<String, std::collections::BTreeSet<String>> =
        std::collections::BTreeMap::new();
    for rec in records {
        if rec.kind != mneme_core::RecordKind::Relation {
            continue;
        }
        let rel_type = rec
            .payload
            .get("relation-type")
            .and_then(mneme_core::Value::as_symbol)
            .map(mneme_core::Symbol::as_str);
        if rel_type != Some("calls") {
            continue;
        }
        let Some(from_hex) = reference_target_hex(rec.payload.get("from")) else {
            continue;
        };
        let Some(to_hex) = reference_target_hex(rec.payload.get("to")) else {
            continue;
        };
        if let (Some(&from_label), Some(&to_label)) =
            (id_to_label.get(&from_hex), id_to_label.get(&to_hex))
        {
            by_caller
                .entry(from_label.to_owned())
                .or_default()
                .insert(to_label.to_owned());
        }
    }
    Ok(by_caller)
}

#[test]
fn receiver_method_calls_do_not_bind_to_free_functions_and_keep_legit_edges()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir().expect("tempdir");
    let vault = tmp.path().join("vault");
    let repo = tmp.path().join("method-precision-repo");
    std::fs::create_dir_all(&repo)?;
    init_git_repo(&repo)?;

    write_file(
        &repo.join("src/free_hubs.rs"),
        r#"pub fn get() {}
pub fn take() {}
pub fn first() {}
pub fn all() {}
pub fn starts_with() {}
pub fn unique_helper() {}
"#,
    )?;
    write_file(
        &repo.join("src/other.rs"),
        r#"pub fn helper() {}

pub struct MyType;
impl MyType {
    pub fn build() -> Self {
        Self
    }
}
"#,
    )?;
    write_file(
        &repo.join("src/lib.rs"),
        r#"mod free_hubs;
mod other;

use std::collections::BTreeMap;

pub fn local_get() {}

pub fn method_caller(map: &BTreeMap<u8, u8>, opt: &mut Option<u8>, slice: &[u8], s: &str) {
    let _ = map.get(&1);
    let _ = map.local_get();
    let _ = opt.take();
    let _ = slice.first();
    let _ = slice.iter().all(|&x| x > 0);
    let _ = s.starts_with("a");
    free_hubs::unique_helper();
    other::helper();
    let _ = other::MyType::build();
}

pub fn bare_free_caller() {
    unique_helper();
    let _ = MyType::build();
}

pub struct Service;
impl Service {
    pub fn run(&self) {
        self.inner_helper();
    }

    fn inner_helper(&self) {}
}

pub struct OtherService;
impl OtherService {
    fn inner_helper(&self) {}
}
"#,
    )?;
    write_file(
        &repo.join("web/client.ts"),
        r#"export class TsWorker {
    run(s: string) {
        s.starts_with("a");
        this.ts_inner();
    }

    ts_inner() {}
}
"#,
    )?;
    write_file(
        &repo.join("py/client.py"),
        r#"class PyWorker:
    def run(self, d):
        d.get("k")
        self.py_inner()

    def py_inner(self):
        return 1
"#,
    )?;

    run_git(&repo, &["add", "."])?;
    run_git(&repo, &["commit", "-m", "rev1"])?;

    let vault_str = vault.to_str().ok_or("utf8 vault")?;
    let repo_str = repo.to_str().ok_or("utf8 repo")?;
    assert!(
        run_mneme(&["workspace", "init", vault_str])?
            .status
            .success()
    );
    let indexed = run_mneme(&[
        "code",
        "index",
        vault_str,
        repo_str,
        "--scope",
        "project:code",
        "--repo",
        "method-precision-repo",
    ])?;
    assert!(
        indexed.status.success(),
        "index failed: {}",
        String::from_utf8_lossy(&indexed.stderr)
    );

    let ws = open_ws(&vault)?;
    let snap = ws.snapshot()?;
    let calls = collect_call_edges_by_label(&snap.records)?;

    let method_caller_targets = calls
        .get("method_caller")
        .ok_or("missing method_caller edges")?;
    for forbidden in ["get", "local_get", "take", "first", "all", "starts_with"] {
        assert!(
            !method_caller_targets.contains(forbidden),
            "receiver method call must not link to free function {forbidden}; got {method_caller_targets:?}"
        );
    }
    for expected in ["unique_helper", "helper", "MyType::build"] {
        assert!(
            method_caller_targets.contains(expected),
            "expected legitimate call edge to {expected}; got {method_caller_targets:?}"
        );
    }

    let bare_targets = calls
        .get("bare_free_caller")
        .ok_or("missing bare_free_caller edges")?;
    assert!(
        bare_targets.contains("unique_helper"),
        "genuine bare free-function call must resolve; got {bare_targets:?}"
    );
    assert!(
        bare_targets.contains("MyType::build"),
        "qualified type call MyType::build() must resolve; got {bare_targets:?}"
    );

    let service_targets = calls
        .get("Service::run")
        .ok_or("missing Service::run edges")?;
    assert!(
        service_targets.contains("Service::inner_helper"),
        "intra-file self.inner_helper() must resolve to Service::inner_helper; got {service_targets:?}"
    );
    assert!(
        !service_targets.contains("OtherService::inner_helper"),
        "self.inner_helper() must not bind to OtherService::inner_helper; got {service_targets:?}"
    );

    let ts_targets = calls
        .get("TsWorker::run")
        .ok_or("missing TsWorker::run edges")?;
    assert!(
        ts_targets.contains("TsWorker::ts_inner"),
        "intra-file this.ts_inner() must resolve; got {ts_targets:?}"
    );
    assert!(
        !ts_targets.contains("starts_with"),
        "TS member call must not link to cross-file free fn starts_with; got {ts_targets:?}"
    );

    let py_targets = calls
        .get("PyWorker::run")
        .ok_or("missing PyWorker::run edges")?;
    assert!(
        py_targets.contains("PyWorker::py_inner"),
        "intra-file self.py_inner() must resolve; got {py_targets:?}"
    );
    assert!(
        !py_targets.contains("get"),
        "Python attribute call must not link to cross-file free fn get; got {py_targets:?}"
    );
    Ok(())
}

#[test]
fn code_index_handles_duplicate_digest_across_languages() -> Result<(), Box<dyn std::error::Error>>
{
    let tmp = tempfile::tempdir()?;
    let vault = tmp.path().join("vault");
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(&repo)?;
    init_git_repo(&repo)?;

    let vault_str = vault.to_str().ok_or("utf8 vault path")?;
    let repo_str = repo.to_str().ok_or("utf8 repo path")?;

    let init = run_mneme(&["workspace", "init", vault_str])?;
    assert!(
        init.status.success(),
        "mneme init failed: {}",
        String::from_utf8_lossy(&init.stderr)
    );

    // Two distinct languages sharing identical bytes (empty digest) in one commit.
    write_file(&repo.join("src/empty.rs"), "")?;
    write_file(&repo.join("scripts/empty.py"), "")?;
    write_file(&repo.join("src/lib.rs"), "pub fn ping() -> u32 { 1 }\n")?;
    run_git(&repo, &["add", "."])?;
    run_git(&repo, &["commit", "-m", "initial duplicate-digest commit"])?;

    let idx1 = run_mneme(&[
        "code",
        "index",
        vault_str,
        repo_str,
        "--scope",
        "project:dup",
        "--repo",
        "dup-repo",
    ])?;
    assert!(
        idx1.status.success(),
        "initial code index with duplicate-digest multi-language files failed: {}",
        String::from_utf8_lossy(&idx1.stderr)
    );

    // Incremental commit adding a third language with the same bound digest.
    write_file(&repo.join("web/empty.ts"), "")?;
    run_git(&repo, &["add", "."])?;
    run_git(
        &repo,
        &["commit", "-m", "incremental duplicate-digest file"],
    )?;

    let idx2 = run_mneme(&[
        "code",
        "index",
        vault_str,
        repo_str,
        "--scope",
        "project:dup",
        "--repo",
        "dup-repo",
    ])?;
    assert!(
        idx2.status.success(),
        "incremental code index reusing bound digest across languages failed: {}",
        String::from_utf8_lossy(&idx2.stderr)
    );

    let ws = open_ws(&vault)?;
    let snap = ws.snapshot()?;
    let file_paths: std::collections::BTreeSet<&str> = entity_facts(&snap.records)?
        .into_iter()
        .filter(|e| e.etype == "file")
        .filter_map(|e| prop_str(e.record, "path"))
        .collect();
    for expected in [
        "src/empty.rs",
        "scripts/empty.py",
        "web/empty.ts",
        "src/lib.rs",
    ] {
        assert!(
            file_paths.contains(expected),
            "expected indexed file {expected}; got {file_paths:?}"
        );
    }
    Ok(())
}
