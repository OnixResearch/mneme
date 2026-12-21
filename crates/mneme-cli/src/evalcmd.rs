//! Evaluation harness CLI dispatch and `--changed` path-to-suite selection.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

/// Fast core smoke suites run when `--changed` sees only unmapped or clean paths.
const CORE_SMOKE_SUITES: &[&str] = &[
    "typed-records/transport",
    "evaluation/harness",
    "api/cli",
    "ui/launcher",
];

/// Path-prefix to suite-id mapping rules, ordered most-specific first.
const PATH_SUITE_RULES: &[(&str, &[&str])] = &[
    (
        "crates/mneme-app/src/model/media/ink",
        &[
            "ui/native-ink",
            "ui/handwriting-pages",
            "ui/recognized-text",
            "ui/media-exchange",
        ],
    ),
    (
        "crates/mneme-app/src/model/media",
        &[
            "ui/native-ink",
            "ui/handwriting-pages",
            "ui/recognized-text",
            "ui/media-exchange",
            "images/attachments",
            "ui/attach",
        ],
    ),
    (
        "crates/mneme-app/src/model/dictation",
        &["ui/live-dictation"],
    ),
    ("crates/mneme-app/src/model/audio", &["ui/voice-notes"]),
    ("crates/mneme-app/src/model/canvas", &["ui/canvas"]),
    ("crates/mneme-app/src/model/comments", &["ui/comments"]),
    (
        "crates/mneme-app/src/model/direction",
        &["direction/context"],
    ),
    ("crates/mneme-app/src/model/research", &["ui/research"]),
    ("crates/mneme-app/src/model/cluster", &["ui/cluster-graph"]),
    ("crates/mneme-app/src/model/leiden", &["ui/cluster-graph"]),
    (
        "crates/mneme-app/src/model/views",
        &["ui/views", "ui/structured"],
    ),
    ("crates/mneme-app/src/model/drafts", &["ui/draft-custody"]),
    (
        "crates/mneme-app/src/preview",
        &["ui/rendered", "ui/rich", "ui/markdown"],
    ),
    (
        "crates/mneme-app/src/notes",
        &[
            "ui/notes",
            "ui/note-management",
            "ui/vault-index",
            "ui/folder-vault",
            "ui/search",
            "ui/sync",
            "ui/export",
            "ui/import",
            "ui/exchange",
        ],
    ),
    (
        "crates/mneme-app/",
        &[
            "ui/snapshot",
            "ui/edit",
            "ui/evidence",
            "ui/notes",
            "ui/search",
            "ui/launcher",
        ],
    ),
    (
        "crates/mneme-notes/",
        &[
            "ui/notes",
            "ui/note-management",
            "ui/markdown",
            "ui/vault-index",
            "ui/search",
            "ui/editor",
            "ui/rendered",
            "ui/rich",
            "ui/blocks",
            "ui/tasks",
            "ui/templates",
            "ui/daily",
            "ui/folder-vault",
        ],
    ),
    (
        "crates/mneme-desktop/",
        &[
            "ui/render",
            "ui/visual",
            "ui/reach",
            "ui/remember",
            "ui/themes",
            "ui/keys",
            "ui/companion",
            "ui/reading",
            "ui/snapshot",
            "ui/launcher",
        ],
    ),
    (
        "crates/mneme-tablet/",
        &["ui/handwriting-pages", "ui/native-ink", "ui/launcher"],
    ),
    (
        "crates/mneme-cli/",
        &[
            "api/cli",
            "api/mcp",
            "api/typed-tools",
            "api/errors",
            "evaluation/harness",
        ],
    ),
];

/// Suite source-file stems whose registered suite IDs use a different token.
const SUITE_STEM_ALIASES: &[(&str, &[&str])] = &[
    ("assistant", &["ui/assist"]),
    ("attaching", &["ui/attach"]),
    ("authimport", &["authenticated-import/transactions"]),
    ("auxiliary", &["recall/auxiliary"]),
    ("desktop_render", &["ui/render", "ui/visual"]),
    ("dictation", &["ui/live-dictation"]),
    ("exporting", &["ui/export"]),
    ("folders", &["ui/folder-vault"]),
    ("glancing", &["ui/glance"]),
    ("handwriting", &["ui/handwriting-pages"]),
    ("ink", &["ui/native-ink"]),
    ("lensing", &["ui/lens"]),
    ("mediaexchange", &["ui/media-exchange"]),
    ("modelconsolidation", &["consolidation/model-extraction"]),
    ("ranking", &["recall/ranking"]),
    (
        "reasoning",
        &[
            "datalog/free-join",
            "datalog/provenance",
            "datalog/ivm",
            "datalog/federation",
        ],
    ),
    ("recognition", &["ui/recognized-text"]),
    ("remembering", &["ui/remember"]),
    ("rendering", &["ui/rendered"]),
    ("richviews", &["ui/views"]),
    ("semanticrecall", &["recall/semantic"]),
    ("syncing", &["ui/sync"]),
    ("theming", &["ui/themes"]),
    ("typedrecords", &["typed-records/"]),
    ("voicenotes", &["ui/voice-notes"]),
];

/// Parsed arguments for `mneme eval run`.
#[derive(clap::Args)]
pub(crate) struct RunArgs {
    /// Fixture root containing manifest.json.
    #[arg(long, default_value = "fixtures/evaluation")]
    pub fixtures: std::path::PathBuf,
    /// Required-capability manifest.
    #[arg(long, default_value = "acceptance/required-capabilities.json")]
    pub required: std::path::PathBuf,
    /// Destination for the machine-readable report.
    #[arg(long, default_value = "target/acceptance/report.json")]
    pub report: std::path::PathBuf,
    /// Report gaps but exit successfully (development runs only).
    #[arg(long)]
    pub allow_incomplete: bool,
    /// Pin the report timestamp (for reproducible fixtures).
    #[arg(long)]
    pub generated_at: Option<String>,
    /// Run only suites matching this prefix or substring (repeatable).
    #[arg(long = "suite")]
    pub suites: Vec<String>,
    /// Maximum number of concurrent suite worker threads (defaults to min(cores, 8)).
    #[arg(long)]
    pub jobs: Option<u32>,
    /// Select suites mapped from git-changed and untracked files relative to --diff-base.
    #[arg(long)]
    pub changed: bool,
    /// Base git revision for --changed (default: HEAD).
    #[arg(long, default_value = "HEAD")]
    pub diff_base: String,
}

/// Whether unimplemented or skipped suites may exit zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IncompletePolicy {
    Fail,
    Allow,
}

/// Whether to derive suite filters from git working-tree changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelectionMode {
    Explicit,
    Changed,
}

/// Execute `mneme eval run`.
pub(crate) fn run(args: RunArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let required: mneme_eval::cases::RequiredCapabilities =
        mneme_eval::entry::load_required(&args.required)
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let generated_at = resolve_generated_at(args.generated_at)?;
    let selection = if args.changed {
        SelectionMode::Changed
    } else {
        SelectionMode::Explicit
    };
    let incomplete = if args.allow_incomplete {
        IncompletePolicy::Allow
    } else {
        IncompletePolicy::Fail
    };
    let suite_filters = resolve_suite_filters(selection, &args.diff_base, args.suites)?;
    let jobs = args.jobs.unwrap_or_else(mneme_eval::default_jobs);
    let options = mneme_eval::RunOptions {
        suite_filters,
        jobs,
    };
    // A run that aborts must never leave the previous satisfying report in
    // place, so the destination is removed before the harness runs.
    mneme_eval::summary::invalidate_report(&args.report).map_err(|error| {
        crate::CliError::Message(format!("cannot remove {}: {error}", args.report.display()))
    })?;
    let outcome = mneme_eval::run_with_options(&args.fixtures, &required, generated_at, &options)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    outcome.write_atomic(&args.report).map_err(|error| {
        crate::CliError::Message(format!("cannot write {}: {error}", args.report.display()))
    })?;
    crate::write_stdout(&outcome.render_human())?;
    crate::write_stdout(&format!("report: {}\n", args.report.display()))?;
    eval_exit(&outcome, incomplete)
}

fn resolve_generated_at(value: Option<String>) -> Result<Option<String>, crate::CliError> {
    match value {
        Some(timestamp) if mneme_eval::summary::is_rfc3339(&timestamp) => Ok(Some(timestamp)),
        Some(timestamp) => Err(crate::CliError::Message(format!(
            "--generated-at {timestamp:?} is not an RFC 3339 timestamp"
        ))),
        None => Ok(crate::now_rfc3339()),
    }
}

fn resolve_suite_filters(
    selection: SelectionMode,
    diff_base: &str,
    explicit: Vec<String>,
) -> Result<Vec<String>, crate::CliError> {
    match selection {
        SelectionMode::Explicit => Ok(explicit),
        SelectionMode::Changed => {
            let paths = git_changed_paths(diff_base)?;
            let registered: Vec<&str> = mneme_eval::suites::REGISTERED
                .iter()
                .map(|(id, _)| *id)
                .collect();
            let mut selected = map_changed_paths_to_suites(&paths, &registered);
            for filter in explicit {
                if !selected.iter().any(|existing| existing == &filter) {
                    selected.push(filter);
                }
            }
            crate::write_stdout(&format!(
                "changed suites (diff-base {diff_base}, {} path(s)): {}\n",
                paths.len(),
                selected.join(", ")
            ))?;
            Ok(selected)
        }
    }
}

fn git_changed_paths(diff_base: &str) -> Result<Vec<String>, crate::CliError> {
    let diff = run_git(&["diff", "--name-only", diff_base])?;
    let untracked = run_git(&["ls-files", "--others", "--exclude-standard"])?;
    let mut paths = std::collections::BTreeSet::new();
    for line in diff.lines().chain(untracked.lines()) {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            paths.insert(trimmed.to_owned());
        }
    }
    Ok(paths.into_iter().collect())
}

fn run_git(args: &[&str]) -> Result<String, crate::CliError> {
    let output = std::process::Command::new("git")
        .args(args)
        .output()
        .map_err(|error| crate::CliError::Message(format!("failed to invoke git: {error}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(crate::CliError::Message(format!(
            "git {} failed: {}",
            args.join(" "),
            stderr.trim()
        )));
    }
    String::from_utf8(output.stdout).map_err(|error| {
        crate::CliError::Message(format!(
            "git {} emitted non-UTF-8 output: {error}",
            args.join(" ")
        ))
    })
}

/// Map repository-relative touched paths to a deterministic sorted list of
/// registered suite IDs.
pub(crate) fn map_changed_paths_to_suites(paths: &[String], registered: &[&str]) -> Vec<String> {
    let mut matched = std::collections::BTreeSet::new();
    for path in paths {
        map_single_path(path, registered, &mut matched);
    }
    if matched.is_empty() {
        for &smoke in CORE_SMOKE_SUITES {
            if registered.contains(&smoke) {
                matched.insert(smoke.to_owned());
            }
        }
    }
    matched.into_iter().collect()
}

fn map_single_path(
    path: &str,
    registered: &[&str],
    matched: &mut std::collections::BTreeSet<String>,
) {
    if map_fixture_path(path, registered, matched) {
        return;
    }
    if map_eval_suite_path(path, registered, matched) {
        return;
    }
    for &(prefix, candidates) in PATH_SUITE_RULES {
        if path.starts_with(prefix) {
            add_matching_candidates(candidates, registered, matched);
            return;
        }
    }
    if path.starts_with("crates/mneme-eval/") {
        add_matching_candidates(
            &["evaluation/harness", "typed-records/transport"],
            registered,
            matched,
        );
    }
}

fn map_fixture_path(
    path: &str,
    registered: &[&str],
    matched: &mut std::collections::BTreeSet<String>,
) -> bool {
    let Some(relative) = path.strip_prefix("fixtures/evaluation/") else {
        return false;
    };
    if let Some(stem) = relative.strip_suffix(".json")
        && registered.contains(&stem)
    {
        matched.insert(stem.to_owned());
        return true;
    }
    let Some(prefix) = relative.split('/').next() else {
        return false;
    };
    let before = matched.len();
    add_matching_candidates(&[prefix], registered, matched);
    matched.len() > before
}

fn map_eval_suite_path(
    path: &str,
    registered: &[&str],
    matched: &mut std::collections::BTreeSet<String>,
) -> bool {
    let Some(relative) = path.strip_prefix("crates/mneme-eval/src/suites/") else {
        return false;
    };
    let first = relative.split('/').next().unwrap_or(relative);
    let stem = first.strip_suffix(".rs").unwrap_or(first);
    if stem == "mod" || stem == "work" {
        return false;
    }
    if let Some(&(_, aliases)) = SUITE_STEM_ALIASES
        .iter()
        .find(|&&(alias_stem, _)| alias_stem == stem)
    {
        add_matching_candidates(aliases, registered, matched);
        return true;
    }
    let before = matched.len();
    add_matching_candidates(&[stem], registered, matched);
    matched.len() > before
}

fn add_matching_candidates(
    candidates: &[&str],
    registered: &[&str],
    matched: &mut std::collections::BTreeSet<String>,
) {
    for &candidate in candidates {
        for &suite in registered {
            if suite == candidate || suite.contains(candidate) {
                matched.insert(suite.to_owned());
            }
        }
    }
}

/// The exit status of one run.
///
/// `--allow-incomplete` tolerates work that is unimplemented or skipped; it
/// never tolerates a failed case, because that is a regression rather than a
/// gap, and a report that says otherwise would be untruthful.
fn eval_exit(
    outcome: &mneme_eval::summary::Report,
    incomplete: IncompletePolicy,
) -> Result<std::process::ExitCode, crate::CliError> {
    if outcome.totals.failed > 0 {
        crate::write_stdout(&format!(
            "result: failed — {} case(s) failed; --allow-incomplete tolerates only unimplemented or skipped work\n",
            outcome.totals.failed
        ))?;
        return Ok(std::process::ExitCode::FAILURE);
    }
    if outcome.is_satisfied() {
        return Ok(std::process::ExitCode::SUCCESS);
    }
    match incomplete {
        IncompletePolicy::Allow => {
            crate::write_stdout(
                "result: incomplete (allowed by --allow-incomplete: unimplemented or skipped work remains)\n",
            )?;
            Ok(std::process::ExitCode::SUCCESS)
        }
        IncompletePolicy::Fail => Ok(std::process::ExitCode::FAILURE),
    }
}

#[cfg(test)]
mod tests {
    use super::map_changed_paths_to_suites;

    fn sample_registered() -> Vec<&'static str> {
        mneme_eval::suites::REGISTERED
            .iter()
            .map(|(id, _)| *id)
            .collect()
    }

    #[test]
    fn maps_notes_and_media_paths_to_targeted_suites() {
        let registered = sample_registered();
        let notes = map_changed_paths_to_suites(
            &["crates/mneme-notes/src/markdown.rs".to_owned()],
            &registered,
        );
        assert!(notes.contains(&"ui/markdown".to_owned()));
        assert!(notes.contains(&"ui/notes".to_owned()));
        assert!(!notes.contains(&"ui/voice-notes".to_owned()));

        let ink = map_changed_paths_to_suites(
            &["crates/mneme-app/src/model/media/ink/stroke.rs".to_owned()],
            &registered,
        );
        assert!(ink.contains(&"ui/native-ink".to_owned()));
        assert!(ink.contains(&"ui/handwriting-pages".to_owned()));

        let dictation = map_changed_paths_to_suites(
            &["crates/mneme-app/src/model/dictation.rs".to_owned()],
            &registered,
        );
        assert_eq!(dictation, vec!["ui/live-dictation".to_owned()]);

        let audio = map_changed_paths_to_suites(
            &["crates/mneme-app/src/model/audio.rs".to_owned()],
            &registered,
        );
        assert_eq!(audio, vec!["ui/voice-notes".to_owned()]);
    }

    #[test]
    fn maps_suite_source_files_and_falls_back_to_smoke_suites() {
        let registered = sample_registered();
        let suite_src = map_changed_paths_to_suites(
            &["crates/mneme-eval/src/suites/typedrecords.rs".to_owned()],
            &registered,
        );
        assert!(suite_src.contains(&"typed-records/transport".to_owned()));
        assert!(suite_src.contains(&"typed-records/schema".to_owned()));

        let fallback = map_changed_paths_to_suites(&["README.md".to_owned()], &registered);
        assert!(fallback.contains(&"typed-records/transport".to_owned()));
        assert!(fallback.contains(&"evaluation/harness".to_owned()));
    }
}
