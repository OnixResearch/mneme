//! Metamorphic relations for `mneme code index`:
//! 7. Incremental `git diff` vs `--full` Confluence
//! 8. Trivia (whitespace/comment) Invariance

const CODE_SCOPE: &str = "project:code";
const REPO_NAME: &str = "meta-repo";

#[derive(Clone, Copy, PartialEq, Eq)]
enum IndexMode {
    Incremental,
    Full,
}

/// Active code-graph snapshot extracted from a Mneme workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
struct CodeGraphSnapshot {
    /// Active symbol entities: `(entity_type, label, span_start, span_end, span_slice)`.
    symbols: std::collections::BTreeSet<(String, String, u64, u64, String)>,
    /// Active symbol entities ignoring byte offsets (used for trivia invariance):
    /// `(entity_type, label)`.
    symbol_names: std::collections::BTreeSet<(String, String)>,
    /// Active structural relations resolved by endpoint labels:
    /// `(relation_type, from_label, to_label)`.
    relations: std::collections::BTreeSet<(String, String, String)>,
}

static MNEME_BINARY: std::sync::LazyLock<Result<std::path::PathBuf, String>> =
    std::sync::LazyLock::new(|| resolve_process_binary(std::env::var));

/// Bind the process configuration at the CLI launch boundary.
fn resolve_process_binary(
    read: impl Fn(&'static str) -> Result<String, std::env::VarError>,
) -> Result<std::path::PathBuf, String> {
    let override_path = read("MNEME_BIN").ok().map(std::path::PathBuf::from);
    resolve_cli_binary(override_path, || read("CARGO").ok())
}

/// Locate (or build once if running `cargo test -p mneme-eval` standalone) the `mneme` CLI binary.
pub(crate) fn cli_binary() -> Result<std::path::PathBuf, String> {
    (*MNEME_BINARY).clone()
}

/// Find the CLI binary beside a `target/<profile>/deps/<test-bin>` executable.
fn sibling_binary(exe: &std::path::Path) -> Option<std::path::PathBuf> {
    let deps_dir = exe.parent()?;
    let direct = deps_dir.join("mneme");
    if direct.is_file() {
        return Some(direct);
    }
    let profile_dir = deps_dir.parent()?;
    let sibling = profile_dir.join("mneme");
    sibling.is_file().then_some(sibling)
}

fn resolve_cli_binary(
    override_path: Option<std::path::PathBuf>,
    cargo_program: impl FnOnce() -> Option<String>,
) -> Result<std::path::PathBuf, String> {
    if let Some(explicit) = override_path.filter(|path| path.is_file()) {
        return Ok(explicit);
    }
    if let Some(found) = executable_or_sibling_binary() {
        return Ok(found);
    }
    build_cli_binary(cargo_program)
}

fn executable_or_sibling_binary() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if exe.file_name().and_then(|n| n.to_str()) == Some("mneme") {
        return Some(exe);
    }
    // When invoked as `target/<profile>/deps/<test-bin>`, check `target/<profile>/mneme`.
    sibling_binary(&exe)
}

/// Fallback for `cargo test -p mneme-eval` when `mneme` has not been compiled
/// yet: build `mneme-cli` once in the current workspace.
fn build_cli_binary(
    cargo_program: impl FnOnce() -> Option<String>,
) -> Result<std::path::PathBuf, String> {
    let workspace_root = workspace_root()?;
    let cargo_program = cargo_program();
    run_cargo_build(cargo_program.as_deref().unwrap_or("cargo"), workspace_root)?;
    built_binary_path(workspace_root)
}

fn workspace_root() -> Result<&'static std::path::Path, String> {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent)
        .ok_or_else(|| "cannot locate workspace root for mneme-cli build".to_owned())
}

fn run_cargo_build(cargo: &str, workspace_root: &std::path::Path) -> Result<(), String> {
    let output = std::process::Command::new(cargo)
        .current_dir(workspace_root)
        .args(["build", "--locked", "-p", "mneme-cli", "--bin", "mneme"])
        .output()
        .map_err(|error| format!("failed to invoke cargo to build mneme binary: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "failed to build mneme binary: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

fn built_binary_path(workspace_root: &std::path::Path) -> Result<std::path::PathBuf, String> {
    if let Ok(exe) = std::env::current_exe()
        && let Some(profile_dir) = exe.parent().and_then(std::path::Path::parent)
    {
        let sibling = profile_dir.join("mneme");
        if sibling.is_file() {
            return Ok(sibling);
        }
    }
    let fallback = workspace_root.join("target/debug/mneme");
    if fallback.is_file() {
        return Ok(fallback);
    }
    Err("could not locate built mneme binary".to_owned())
}

fn run_cli(args: &[&str]) -> Result<serde_json::Value, String> {
    let bin = cli_binary()?;
    let output = std::process::Command::new(bin)
        .args(args)
        .output()
        .map_err(|error| format!("failed to run mneme: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "mneme {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    if output.stdout.is_empty() {
        return Ok(serde_json::Value::Null);
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("invalid JSON from mneme {}: {error}", args.join(" ")))
}

fn run_git(repo: &std::path::Path, args: &[&str]) -> Result<String, String> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|error| format!("failed to run git: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn init_git_repo(repo: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(repo).map_err(|error| error.to_string())?;
    run_git(repo, &["init", "-q"])?;
    run_git(repo, &["config", "user.name", "Metamorphic Test"])?;
    run_git(repo, &["config", "user.email", "meta@mneme.local"])?;
    Ok(())
}

fn write_repo_file(path: &std::path::Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::write(path, content).map_err(|error| error.to_string())
}

fn commit_repo(repo: &std::path::Path, message: &str) -> Result<String, String> {
    run_git(repo, &["add", "-A"])?;
    run_git(repo, &["commit", "-q", "--allow-empty", "-m", message])?;
    run_git(repo, &["rev-parse", "HEAD"])
}

fn init_vault(vault: &std::path::Path) -> Result<(), String> {
    let vault_str = vault
        .to_str()
        .ok_or_else(|| "non-utf8 vault path".to_owned())?;
    let _ = run_cli(&["workspace", "init", vault_str])?;
    Ok(())
}

fn index_repo(
    vault: &std::path::Path,
    repo: &std::path::Path,
    mode: IndexMode,
) -> Result<serde_json::Value, String> {
    let vault_str = vault
        .to_str()
        .ok_or_else(|| "non-utf8 vault path".to_owned())?;
    let repo_str = repo
        .to_str()
        .ok_or_else(|| "non-utf8 repo path".to_owned())?;
    let mut args = vec![
        "code", "index", vault_str, repo_str, "--scope", CODE_SCOPE, "--repo", REPO_NAME,
    ];
    if mode == IndexMode::Full {
        args.push("--full");
    }
    run_cli(&args)
}

type SymbolEntry = (String, String, u64, u64, String);
type SymbolName = (String, String);
type ProjectedSymbol = (SymbolEntry, SymbolName);
type RelationEntry = (String, String, String);

/// Load every retained source blob keyed by its pinned `(record, revision)`.
fn load_retained_sources(
    vault: &std::path::Path,
    records: &[mneme_core::RecordEnvelope],
) -> Result<
    std::collections::BTreeMap<(mneme_core::RecordId, mneme_core::RevisionId), Vec<u8>>,
    String,
> {
    records
        .iter()
        .filter_map(|rec| {
            if rec.kind != mneme_core::RecordKind::SourceRevision {
                return None;
            }
            let content_val = rec.payload.get("content")?;
            match mneme_core::SourceContent::from_value(content_val, &mneme_core::Path::root()) {
                Ok(mneme_core::SourceContent::Retained(ret)) => Some((rec, ret)),
                Ok(mneme_core::SourceContent::Unavailable { .. }) | Err(_) => None,
            }
        })
        .map(|(rec, ret)| {
            let bytes = mneme_store::payload::read(vault, ret.digest())
                .map_err(|error| error.to_string())?;
            Ok(((rec.record_id, rec.revision_id), bytes))
        })
        .collect::<Result<_, String>>()
}

/// Index every entity record id to its `type:label` name.
fn build_label_index(
    records: &[mneme_core::RecordEnvelope],
) -> std::collections::BTreeMap<mneme_core::RecordId, String> {
    records
        .iter()
        .filter(|rec| rec.kind == mneme_core::RecordKind::Entity)
        .filter_map(|rec| {
            let etype = rec
                .payload
                .get("entity-type")
                .and_then(mneme_core::Value::as_symbol)
                .map(mneme_core::Symbol::as_str)?;
            let label = rec
                .payload
                .get("label")
                .and_then(mneme_core::Value::as_string)?;
            Some((rec.record_id, format!("{etype}:{label}")))
        })
        .collect()
}

/// Resolve a symbol's pinned source span to its exact UTF-8 slice.
fn slice_source_text(
    bytes: &[u8],
    span: &mneme_core::SourceSpan,
    label: &str,
) -> Result<String, String> {
    let start = usize::try_from(span.start()).map_err(|_| "span start".to_owned())?;
    let end = usize::try_from(span.end()).map_err(|_| "span end".to_owned())?;
    bytes
        .get(start..=end)
        .and_then(|s| std::str::from_utf8(s).ok())
        .ok_or_else(|| format!("invalid span slice for {label}"))
        .map(str::to_owned)
}

/// Entity type and label identifying one code symbol.
struct SymbolIdentity<'a> {
    entity_type: &'a str,
    label: &'a str,
}

fn symbol_keys(
    identity: SymbolIdentity<'_>,
    span: &mneme_core::SourceSpan,
    slice: String,
) -> ProjectedSymbol {
    (
        (
            identity.entity_type.to_owned(),
            identity.label.to_owned(),
            span.start(),
            span.end(),
            slice,
        ),
        (identity.entity_type.to_owned(), identity.label.to_owned()),
    )
}

type ProjectedSymbols = (
    std::collections::BTreeSet<SymbolEntry>,
    std::collections::BTreeSet<SymbolName>,
);

fn project_symbols(
    records: &[mneme_core::RecordEnvelope],
    sources: &std::collections::BTreeMap<(mneme_core::RecordId, mneme_core::RevisionId), Vec<u8>>,
) -> Result<ProjectedSymbols, String> {
    let mut symbols = std::collections::BTreeSet::new();
    let mut symbol_names = std::collections::BTreeSet::new();
    for rec in records {
        let Some((symbol, name)) = project_symbol_record(rec, sources)? else {
            continue;
        };
        symbols.insert(symbol);
        symbol_names.insert(name);
    }
    Ok((symbols, symbol_names))
}

fn project_symbol_record(
    rec: &mneme_core::RecordEnvelope,
    sources: &std::collections::BTreeMap<(mneme_core::RecordId, mneme_core::RevisionId), Vec<u8>>,
) -> Result<Option<ProjectedSymbol>, String> {
    if rec.kind != mneme_core::RecordKind::Entity {
        return Ok(None);
    }
    let Some(etype) = rec
        .payload
        .get("entity-type")
        .and_then(mneme_core::Value::as_symbol)
        .map(mneme_core::Symbol::as_str)
    else {
        return Ok(None);
    };
    let Some(label) = rec
        .payload
        .get("label")
        .and_then(mneme_core::Value::as_string)
    else {
        return Ok(None);
    };
    if !matches!(
        etype,
        "module" | "fn" | "struct" | "trait" | "enum" | "type" | "test"
    ) {
        return Ok(None);
    }
    let props = rec
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
        .ok_or_else(|| format!("symbol {label} missing properties"))?;
    let span_val = props
        .get(&mneme_core::Value::symbol("span"))
        .ok_or_else(|| format!("symbol {label} missing span"))?;
    let span = mneme_core::SourceSpan::from_value(span_val, &mneme_core::Path::root())
        .map_err(|error| error.to_string())?;
    let src_ref_val = props
        .get(&mneme_core::Value::symbol("source"))
        .ok_or_else(|| format!("symbol {label} missing source pin"))?;
    let src_ref = mneme_core::Reference::from_value(src_ref_val, &mneme_core::Path::root())
        .map_err(|error| error.to_string())?;
    let mneme_core::Reference::Pinned {
        target: sid,
        revision: srev,
        ..
    } = src_ref
    else {
        return Err(format!("symbol {label} has non-pinned source ref"));
    };
    let bytes = sources
        .get(&(sid, srev))
        .ok_or_else(|| format!("missing source bytes for symbol {label}"))?;
    let slice = slice_source_text(bytes, &span, label)?;
    let (symbol, name) = symbol_keys(
        SymbolIdentity {
            entity_type: etype,
            label,
        },
        &span,
        slice,
    );
    debug_assert_eq!(symbol.1, label);
    debug_assert_eq!(name.1, label);
    Ok(Some((symbol, name)))
}

/// Source and target labels of one projected relation.
struct RelationEndpoints<'a> {
    from: &'a str,
    to: &'a str,
}

fn relation_key(rtype: &str, endpoints: RelationEndpoints<'_>) -> RelationEntry {
    (
        rtype.to_owned(),
        endpoints.from.to_owned(),
        endpoints.to.to_owned(),
    )
}

fn project_relations(
    records: &[mneme_core::RecordEnvelope],
    id_to_label: &std::collections::BTreeMap<mneme_core::RecordId, String>,
) -> std::collections::BTreeSet<RelationEntry> {
    let mut relations = std::collections::BTreeSet::new();
    let mut relation_records = 0_usize;
    for rec in records {
        if rec.kind != mneme_core::RecordKind::Relation {
            continue;
        }
        relation_records = relation_records.saturating_add(1);
        let Some(rtype) = rec
            .payload
            .get("relation-type")
            .and_then(mneme_core::Value::as_symbol)
            .map(mneme_core::Symbol::as_str)
        else {
            continue;
        };
        let Some(from_val) = rec.payload.get("from") else {
            continue;
        };
        let Some(to_val) = rec.payload.get("to") else {
            continue;
        };
        let Ok(from_ref) = mneme_core::Reference::from_value(from_val, &mneme_core::Path::root())
        else {
            continue;
        };
        let Ok(to_ref) = mneme_core::Reference::from_value(to_val, &mneme_core::Path::root())
        else {
            continue;
        };
        let (Some(from_id), Some(to_id)) = (from_ref.target(), to_ref.target()) else {
            continue;
        };
        if let (Some(from_label), Some(to_label)) =
            (id_to_label.get(&from_id), id_to_label.get(&to_id))
        {
            relations.insert(relation_key(
                rtype,
                RelationEndpoints {
                    from: from_label,
                    to: to_label,
                },
            ));
        }
    }
    debug_assert!(relations.len() <= relation_records);
    debug_assert!(relations.iter().all(|(_, from, to)| {
        id_to_label.values().any(|label| label == from)
            && id_to_label.values().any(|label| label == to)
    }));
    relations
}

fn open_read_workspace(vault: &std::path::Path) -> Result<mneme_store::Workspace, String> {
    mneme_store::Workspace::open(
        vault,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(super::FIXED_TIME_NANOS),
            )),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(|error| error.to_string())
}

fn read_code_graph(vault: &std::path::Path) -> Result<CodeGraphSnapshot, String> {
    let workspace = open_read_workspace(vault)?;
    let snapshot = workspace.snapshot().map_err(|error| error.to_string())?;

    let sources = load_retained_sources(vault, &snapshot.records)?;
    let id_to_label = build_label_index(&snapshot.records);
    let (symbols, symbol_names) = project_symbols(&snapshot.records, &sources)?;
    let relations = project_relations(&snapshot.records, &id_to_label);

    Ok(CodeGraphSnapshot {
        symbols,
        symbol_names,
        relations,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TriviaStyle {
    Compact,
    VerboseTrivia,
}

fn render_rust_module(fn_names: &[String], callee: Option<&str>, trivia: TriviaStyle) -> String {
    let mut out = String::new();
    if trivia == TriviaStyle::VerboseTrivia {
        out.push_str("// Leading header comment for trivia invariance.\n\n   \n");
    }
    if let Some(target_mod) = callee {
        out.push_str(&format!("use crate::{target_mod};\n\n"));
    }
    for (idx, name) in fn_names.iter().enumerate() {
        if trivia == TriviaStyle::VerboseTrivia {
            out.push_str(&format!(
                "/* Block comment {idx} outside doc-refs */\n// Inline trivia note {idx}\n\n"
            ));
        }
        if let Some(target_mod) = callee {
            if trivia == TriviaStyle::VerboseTrivia {
                out.push_str(&format!(
                    "pub fn {name}() {{\n    // spacing inside body\n    {target_mod}::helper_0();\n}}\n\n"
                ));
            } else {
                out.push_str(&format!(
                    "pub fn {name}() {{ {target_mod}::helper_0(); }}\n"
                ));
            }
        } else if trivia == TriviaStyle::VerboseTrivia {
            out.push_str(&format!(
                "pub fn {name}() {{\n    // trailing comment\n}}\n\n"
            ));
        } else {
            out.push_str(&format!("pub fn {name}() {{}}\n"));
        }
    }
    debug_assert_eq!(out.matches("pub fn ").count(), fn_names.len());
    debug_assert!(fn_names.iter().all(|name| out.contains(name.as_str())));
    out
}

/// MR7: k-commit incremental `git diff` indexing produces identical active
/// symbol entities, structural relations, and `SourceSpan`s as a fresh `--full`
/// index on HEAD.
fn seed_commit_one(
    repo: &std::path::Path,
    inc_vault: &std::path::Path,
    seed: u64,
) -> Result<(), String> {
    // Commit 1: lib.rs + mod_a.rs + mod_b.rs + ephemeral.rs (will be deleted later).
    let a_funcs = vec![
        format!("alpha_{seed}_0"),
        format!("alpha_{seed}_1"),
        format!("alpha_{seed}_old"),
    ];
    let b_funcs = vec!["helper_0".to_owned(), format!("beta_{seed}_1")];
    debug_assert_eq!(a_funcs.len(), 3);
    debug_assert!(a_funcs.iter().any(|name| name.ends_with("_old")));
    write_repo_file(
        &repo.join("src/lib.rs"),
        "mod mod_a;\nmod mod_b;\nmod ephemeral;\n\npub fn entry() {\n    mod_a::alpha_0();\n}\n",
    )?;
    write_repo_file(
        &repo.join("src/mod_a.rs"),
        &render_rust_module(&a_funcs, Some("mod_b"), TriviaStyle::Compact),
    )?;
    write_repo_file(
        &repo.join("src/mod_b.rs"),
        &render_rust_module(&b_funcs, None, TriviaStyle::Compact),
    )?;
    write_repo_file(
        &repo.join("src/ephemeral.rs"),
        &format!("pub fn doomed_{seed}() {{}}\n"),
    )?;
    let _ = commit_repo(repo, "commit-1")?;
    let _ = index_repo(inc_vault, repo, IndexMode::Incremental)?;
    Ok(())
}

fn seed_commit_two(
    repo: &std::path::Path,
    inc_vault: &std::path::Path,
    seed: u64,
    fault: super::FaultInjection,
    rng: &mut super::SeededRng,
) -> Result<(), String> {
    // Commit 2: modify mod_a (drop one symbol, add new symbol) + delete ephemeral.rs.
    let new_count = rng.range_usize(1..3);
    let mut a_funcs_v2 = vec![format!("alpha_{seed}_0"), format!("alpha_{seed}_1")];
    for extra in 0..new_count {
        a_funcs_v2.push(format!("alpha_{seed}_added_{extra}"));
    }
    debug_assert!(new_count >= 1);
    debug_assert_eq!(a_funcs_v2.len(), 2_usize.saturating_add(new_count));
    write_repo_file(
        &repo.join("src/mod_a.rs"),
        &render_rust_module(&a_funcs_v2, Some("mod_b"), TriviaStyle::VerboseTrivia),
    )?;
    std::fs::remove_file(repo.join("src/ephemeral.rs")).map_err(|error| error.to_string())?;
    write_repo_file(
        &repo.join("src/lib.rs"),
        &format!("mod mod_a;\nmod mod_b;\n\npub fn entry() {{\n    mod_a::alpha_{seed}_0();\n}}\n"),
    )?;
    let _ = commit_repo(repo, "commit-2")?;
    if fault != super::FaultInjection::TombstoneBypass {
        let _ = index_repo(inc_vault, repo, IndexMode::Incremental)?;
    }
    Ok(())
}

fn seed_commit_three(
    repo: &std::path::Path,
    inc_vault: &std::path::Path,
    seed: u64,
    fault: super::FaultInjection,
) -> Result<(), String> {
    // Commit 3: add mod_c.rs importing mod_a and calling alpha_0.
    write_repo_file(
        &repo.join("src/mod_c.rs"),
        &format!(
            "use crate::mod_a;\n\npub fn caller_{seed}() {{\n    mod_a::alpha_{seed}_0();\n}}\n"
        ),
    )?;
    write_repo_file(
        &repo.join("src/lib.rs"),
        &format!(
            "mod mod_a;\nmod mod_b;\nmod mod_c;\n\npub fn entry() {{\n    mod_c::caller_{seed}();\n}}\n"
        ),
    )?;
    let _ = commit_repo(repo, "commit-3")?;
    if fault != super::FaultInjection::TombstoneBypass {
        let _ = index_repo(inc_vault, repo, IndexMode::Incremental)?;
    }
    Ok(())
}

fn run_incremental_confluence_seed(seed: u64, fault: super::FaultInjection) -> Result<(), String> {
    let mut rng = super::SeededRng::new(seed.wrapping_mul(173).wrapping_add(7));
    let tmp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let repo = tmp.path().join("repo");
    let inc_vault = tmp.path().join("vault-inc");
    let full_vault = tmp.path().join("vault-full");

    init_git_repo(&repo)?;
    init_vault(&inc_vault)?;
    init_vault(&full_vault)?;

    seed_commit_one(&repo, &inc_vault, seed)?;
    seed_commit_two(&repo, &inc_vault, seed, fault, &mut rng)?;
    seed_commit_three(&repo, &inc_vault, seed, fault)?;

    // Fresh `--full` index on HEAD into a clean vault.
    let _ = index_repo(&full_vault, &repo, IndexMode::Full)?;

    let inc_graph = read_code_graph(&inc_vault)?;
    let full_graph = read_code_graph(&full_vault)?;
    debug_assert!(!inc_graph.symbols.is_empty());
    debug_assert_eq!(inc_graph.symbol_names.len(), inc_graph.symbols.len());

    if inc_graph.symbols != full_graph.symbols {
        return Err(format!(
            "MR7 incremental/full symbol+span confluence violated on seed {seed}: inc={} vs full={}",
            inc_graph.symbols.len(),
            full_graph.symbols.len()
        ));
    }
    if inc_graph.relations != full_graph.relations {
        return Err(format!(
            "MR7 incremental/full relation confluence violated on seed {seed}: inc={} vs full={}",
            inc_graph.relations.len(),
            full_graph.relations.len()
        ));
    }

    Ok(())
}

pub fn verify_incremental_full_confluence(
    seeds: u64,
    fault: super::FaultInjection,
) -> Result<super::RelationReport, String> {
    for seed in 0..seeds {
        run_incremental_confluence_seed(seed, fault)?;
    }

    Ok(super::RelationReport {
        relation: "code-index/incremental-full-confluence",
        seeds_run: seeds,
    })
}

/// MR8: Whitespace and comment trivia edits outside doc-refs must preserve the
/// extracted symbol set and call/import structural graph.
fn run_trivia_invariance_seed(seed: u64, fault: super::FaultInjection) -> Result<(), String> {
    let mut rng = super::SeededRng::new(seed.wrapping_mul(199).wrapping_add(8));
    let tmp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let repo_clean = tmp.path().join("repo-clean");
    let repo_trivia = tmp.path().join("repo-trivia");
    let vault_clean = tmp.path().join("vault-clean");
    let vault_trivia = tmp.path().join("vault-trivia");

    init_git_repo(&repo_clean)?;
    init_git_repo(&repo_trivia)?;
    init_vault(&vault_clean)?;
    init_vault(&vault_trivia)?;

    let fn_count = rng.range_usize(2..5);
    let mut a_funcs = Vec::with_capacity(fn_count);
    for idx in 0..fn_count {
        a_funcs.push(format!("work_{seed}_{idx}"));
    }
    let b_funcs = vec!["helper_0".to_owned(), format!("aux_{seed}")];

    let lib_clean =
        format!("mod mod_a;\nmod mod_b;\npub fn top_{seed}() {{ mod_a::work_{seed}_0(); }}\n");
    let lib_trivia = if fault == super::FaultInjection::BatchDrop {
        format!("mod mod_a;\nmod mod_b;\npub fn top_{seed}() {{}}\n")
    } else {
        format!(
            "// Header trivia comment\n\nmod mod_a;\n/* block trivia */\nmod mod_b;\n\npub fn top_{seed}() {{\n    // call comment\n    mod_a::work_{seed}_0();\n}}\n"
        )
    };

    write_repo_file(&repo_clean.join("src/lib.rs"), &lib_clean)?;
    write_repo_file(
        &repo_clean.join("src/mod_a.rs"),
        &render_rust_module(&a_funcs, Some("mod_b"), TriviaStyle::Compact),
    )?;
    write_repo_file(
        &repo_clean.join("src/mod_b.rs"),
        &render_rust_module(&b_funcs, None, TriviaStyle::Compact),
    )?;
    let _ = commit_repo(&repo_clean, "clean")?;

    write_repo_file(&repo_trivia.join("src/lib.rs"), &lib_trivia)?;
    write_repo_file(
        &repo_trivia.join("src/mod_a.rs"),
        &render_rust_module(&a_funcs, Some("mod_b"), TriviaStyle::VerboseTrivia),
    )?;
    write_repo_file(
        &repo_trivia.join("src/mod_b.rs"),
        &render_rust_module(&b_funcs, None, TriviaStyle::VerboseTrivia),
    )?;
    let _ = commit_repo(&repo_trivia, "trivia")?;

    let _ = index_repo(&vault_clean, &repo_clean, IndexMode::Full)?;
    let _ = index_repo(&vault_trivia, &repo_trivia, IndexMode::Full)?;

    let clean_graph = read_code_graph(&vault_clean)?;
    let trivia_graph = read_code_graph(&vault_trivia)?;
    debug_assert!(!clean_graph.symbol_names.is_empty());
    debug_assert!(!trivia_graph.symbol_names.is_empty());
    debug_assert_eq!(clean_graph.symbol_names.len(), clean_graph.symbols.len());

    if clean_graph.symbol_names != trivia_graph.symbol_names {
        return Err(format!(
            "MR8 trivia symbol invariance violated on seed {seed}: clean={} vs trivia={}",
            clean_graph.symbol_names.len(),
            trivia_graph.symbol_names.len()
        ));
    }
    if clean_graph.relations != trivia_graph.relations {
        return Err(format!(
            "MR8 trivia relation invariance violated on seed {seed}: clean={} vs trivia={}",
            clean_graph.relations.len(),
            trivia_graph.relations.len()
        ));
    }

    Ok(())
}

pub fn verify_trivia_invariance(
    seeds: u64,
    fault: super::FaultInjection,
) -> Result<super::RelationReport, String> {
    for seed in 0..seeds {
        run_trivia_invariance_seed(seed, fault)?;
    }

    Ok(super::RelationReport {
        relation: "code-index/trivia-invariance",
        seeds_run: seeds,
    })
}
