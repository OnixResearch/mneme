//! Acceptance cases for opt-in, bounded note assistance.

const WORKER_SCRIPT: &str = "#!/bin/sh\nwhile IFS= read -r line; do :; done\n: > \"$2\"\ncase \"$1\" in\n  cited) printf '%s\\n' '{\"model\":\"fixture-model\",\"choices\":[{\"message\":{\"content\":\"The saffron jars are kept cool. [[S1]]\"}}]}' ;;\n  uncited) printf '%s\\n' '{\"model\":\"fixture-model\",\"choices\":[{\"message\":{\"content\":\"The jars are kept cool.\"}}]}' ;;\n  draft) printf '%s\\n' '{\"model\":\"fixture-model\",\"choices\":[{\"message\":{\"content\":\"A careful draft paragraph.\"}}]}' ;;\n  summary) printf '%s\\n' '{\"model\":\"fixture-model\",\"choices\":[{\"message\":{\"content\":\"Saffron jars belong in a cool place.\"}}]}' ;;\n  timeout) while :; do :; done ;;\n  malformed) printf '%s\\n' '{malformed' ;;\n  *) exit 3 ;;\nesac\n";

struct ConfiguredWorker {
    _directory: tempfile::TempDir,
    settings: mneme_desktop::notes::workers::assistant::Settings,
    marker: std::path::PathBuf,
}

struct ProposalCase {
    document: mneme_core::RecordId,
    mode: &'static str,
    request: mneme_desktop::notes::workers::assistant::Request,
    kind: mneme_desktop::notes::workers::assistant::ProposalKind,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    let (_temp, root, vault) = fresh_vault()?;
    let document = save_note(
        &vault,
        "Saffron storage",
        "Saffron jars are stored in a cool pantry.",
    )?;
    match case.id.as_str() {
        "answer-lists-and-cites-retrieved-note" => answer_cites(&vault, &root, document),
        "answer-without-citation-says-so" => answer_uncited(&vault, &root),
        "empty-retrieval-says-so-without-worker" => empty_retrieval(&vault, &root),
        "unconfigured-assistant-does-not-dispatch" => unconfigured(&vault, &root),
        "worker-timeout-is-reported" => worker_error(&vault, &root, "timeout", "timed out"),
        "malformed-worker-output-is-reported" => {
            worker_error(&vault, &root, "malformed", "malformed")
        }
        "draft-is-a-proposal-without-commit" => proposal_without_commit(
            &vault,
            &root,
            ProposalCase {
                document,
                mode: "draft",
                request: mneme_desktop::notes::workers::assistant::Request::Draft {
                    document,
                    title: "Saffron storage".to_owned(),
                    selection: "The jars are stored in a cool pantry.".to_owned(),
                },
                kind: mneme_desktop::notes::workers::assistant::ProposalKind::Draft,
            },
        ),
        "summary-is-a-proposal-without-commit" => proposal_without_commit(
            &vault,
            &root,
            ProposalCase {
                document,
                mode: "summary",
                request: mneme_desktop::notes::workers::assistant::Request::Summarize(
                    mneme_desktop::notes::workers::assistant::SelectedSource {
                        document,
                        title: "Saffron storage".to_owned(),
                        text: "Saffron jars are stored in a cool pantry.".to_owned(),
                    },
                ),
                kind: mneme_desktop::notes::workers::assistant::ProposalKind::Summary,
            },
        ),
        other => Err(format!("unknown assistant acceptance case {other}")),
    }
}

fn fresh_vault() -> Result<
    (
        tempfile::TempDir,
        std::path::PathBuf,
        mneme_desktop::notes::Vault,
    ),
    String,
> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let root = temp.path().to_path_buf();
    mneme_store::Workspace::create(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(|error| error.to_string())?;
    let vault = mneme_desktop::notes::Vault::open(&root, "assistant-eval", super::ui::scope()?);
    Ok((temp, root, vault))
}

fn save_note(
    vault: &mneme_desktop::notes::Vault,
    title: &str,
    text: &str,
) -> Result<mneme_core::RecordId, String> {
    let document = vault
        .create_note(title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    let mut controller = vault
        .open_note(document)
        .map_err(|error| error.to_string())?;
    controller
        .set_draft(text)
        .map_err(|error| error.to_string())?;
    controller.save_draft().map_err(|error| error.to_string())?;
    Ok(document)
}

fn answer_cites(
    vault: &mneme_desktop::notes::Vault,
    root: &std::path::Path,
    document: mneme_core::RecordId,
) -> Result<(), String> {
    let worker = configured(root, "cited", 1_000)?;
    let output = mneme_desktop::notes::workers::assistant::run(
        vault,
        Some(&worker.settings),
        mneme_desktop::notes::workers::assistant::Request::Ask("saffron jars".to_owned()),
        &mneme_recall::inference::InvocationControl::new(),
    )?;
    let mneme_desktop::notes::workers::assistant::Output::Answer {
        text,
        sources,
        notice,
        ..
    } = output
    else {
        return Err("Ask returned an editor proposal instead of an answer".to_owned());
    };
    if !text.contains("[[S1]]")
        || !notice.is_none()
        || sources.len() != 1
        || sources[0].document != document
        || sources[0].title != "Saffron storage"
        || !sources[0].is_cited
        || vault.open_note(sources[0].document).is_err()
    {
        return Err(format!(
            "answer did not cite and list its openable note source: {sources:?}"
        ));
    }
    Ok(())
}

fn answer_uncited(
    vault: &mneme_desktop::notes::Vault,
    root: &std::path::Path,
) -> Result<(), String> {
    let worker = configured(root, "uncited", 1_000)?;
    let output = ask(vault, &worker.settings, "saffron jars")?;
    let mneme_desktop::notes::workers::assistant::Output::Answer {
        sources, notice, ..
    } = output
    else {
        return Err("Ask returned an editor proposal instead of an answer".to_owned());
    };
    if sources.len() != 1
        || sources[0].is_cited
        || !notice.is_some_and(|notice| notice.contains("cites no retrieved source"))
    {
        return Err(
            "an uncited answer did not identify its retrieved source and disclose no citation"
                .to_owned(),
        );
    }
    Ok(())
}

fn empty_retrieval(
    vault: &mneme_desktop::notes::Vault,
    root: &std::path::Path,
) -> Result<(), String> {
    let worker = configured(root, "cited", 1_000)?;
    let output = ask(vault, &worker.settings, "unlikelyzeromatch")?;
    let mneme_desktop::notes::workers::assistant::Output::Answer {
        text,
        sources,
        notice,
        ..
    } = output
    else {
        return Err("empty retrieval returned an editor proposal".to_owned());
    };
    if !sources.is_empty()
        || !text.contains("No source passages were retrieved")
        || !notice.is_some_and(|notice| notice.contains("No source passages were retrieved"))
        || worker.marker.exists()
    {
        return Err(
            "empty retrieval did not disclose the lack of sources before worker dispatch"
                .to_owned(),
        );
    }
    Ok(())
}

fn unconfigured(vault: &mneme_desktop::notes::Vault, root: &std::path::Path) -> Result<(), String> {
    let worker = configured(root, "cited", 1_000)?;
    let result = mneme_desktop::notes::workers::assistant::run(
        vault,
        None,
        mneme_desktop::notes::workers::assistant::Request::Ask("saffron jars".to_owned()),
        &mneme_recall::inference::InvocationControl::new(),
    );
    if !result.is_err_and(|error| error.contains("not configured")) || worker.marker.exists() {
        return Err("an unconfigured assistant did not refuse without worker dispatch".to_owned());
    }
    Ok(())
}

fn worker_error(
    vault: &mneme_desktop::notes::Vault,
    root: &std::path::Path,
    mode: &str,
    expected: &str,
) -> Result<(), String> {
    let worker = configured(root, mode, 200)?;
    let result = ask(vault, &worker.settings, "saffron jars");
    if !result.as_ref().is_err_and(|error| error.contains(expected)) {
        return Err(format!(
            "worker {mode} did not report {expected:?}: {result:?}"
        ));
    }
    Ok(())
}

fn proposal_without_commit(
    vault: &mneme_desktop::notes::Vault,
    root: &std::path::Path,
    proposal: ProposalCase,
) -> Result<(), String> {
    let before = current_revision(root)?;
    let worker = configured(root, proposal.mode, 1_000)?;
    let output = mneme_desktop::notes::workers::assistant::run(
        vault,
        Some(&worker.settings),
        proposal.request,
        &mneme_recall::inference::InvocationControl::new(),
    )?;
    let mneme_desktop::notes::workers::assistant::Output::Proposal {
        kind,
        text,
        sources,
    } = output
    else {
        return Err("write operation returned an answer instead of a proposal".to_owned());
    };
    if kind != proposal.kind
        || text.is_empty()
        || sources.len() != 1
        || sources[0].document != proposal.document
        || current_revision(root)? != before
        || vault
            .inbox()
            .map_err(|error| error.to_string())?
            .proposals
            .total
            != 0
    {
        return Err(
            "assistant proposal was not retained for review without committing memory".to_owned(),
        );
    }
    Ok(())
}

fn configured(
    _root: &std::path::Path,
    mode: &str,
    max_wall_time_ms: u64,
) -> Result<ConfiguredWorker, String> {
    fake_worker(mode, max_wall_time_ms)
}

fn fake_worker(mode: &str, max_wall_time_ms: u64) -> Result<ConfiguredWorker, String> {
    use std::os::unix::fs::PermissionsExt as _;
    let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
    let executable = directory.path().join("fake-worker.sh");
    let marker = directory.path().join("worker-called");
    std::fs::write(&executable, WORKER_SCRIPT).map_err(|error| error.to_string())?;
    std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755))
        .map_err(|error| error.to_string())?;
    let executable = executable
        .to_str()
        .ok_or_else(|| "fake worker path is not UTF-8".to_owned())?;
    let marker_path = marker
        .to_str()
        .ok_or_else(|| "fake worker marker path is not UTF-8".to_owned())?;
    let config = serde_json::json!({
        "settings": "mneme-note-assistant-v1",
        "model": {
            "adapter_id": "assistant-fixture-worker",
            "adapter_version": "fixture-v1",
            "model_id": "fixture-model",
            "model_revision": "fixture-revision",
            "artifact_digest": format!("sha256:{}", "a".repeat(64)),
            "tokenizer_id": "fixture-tokenizer",
            "tokenizer_digest": format!("sha256:{}", "b".repeat(64)),
        },
        "worker": {
            "executable": executable,
            "args": [mode, marker_path],
        },
        "limits": {
            "max_input_bytes": 32_768,
            "max_output_bytes": 32_768,
            "max_wall_time_ms": max_wall_time_ms,
        },
    });
    std::fs::write(
        directory.path().join("note-assistant.json"),
        serde_json::to_vec_pretty(&config).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    let settings =
        mneme_desktop::notes::workers::assistant::Settings::load(Some(directory.path()))?
            .ok_or_else(|| "assistant config was not loaded".to_owned())?;
    Ok(ConfiguredWorker {
        _directory: directory,
        settings,
        marker,
    })
}

fn ask(
    vault: &mneme_desktop::notes::Vault,
    settings: &mneme_desktop::notes::workers::assistant::Settings,
    query: &str,
) -> Result<mneme_desktop::notes::workers::assistant::Output, String> {
    mneme_desktop::notes::workers::assistant::run(
        vault,
        Some(settings),
        mneme_desktop::notes::workers::assistant::Request::Ask(query.to_owned()),
        &mneme_recall::inference::InvocationControl::new(),
    )
}

fn current_revision(root: &std::path::Path) -> Result<mneme_core::WorkspaceRevisionId, String> {
    let workspace = mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(|error| error.to_string())?;
    workspace
        .current_revision()
        .map_err(|error| error.to_string())
}

/// Run assistant acceptance cases against real note vaults and a fake worker.
pub fn run(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/assist", "note-assistant", run_case)
}
