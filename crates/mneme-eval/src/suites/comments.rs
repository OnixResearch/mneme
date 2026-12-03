//! Acceptance suite for comment records: a comment never edits its note,
//! replies and resolutions are later records, bad text is refused, a comment
//! about an earlier text is marked, comments from another device or an agent
//! wait in the Inbox until the reader accepts them, an imported resolution
//! resolves only when accepted, and a bundle in a scope the device does not
//! accept is refused.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Note {
    title: String,
    path: String,
    source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CommentExpectation {
    note: Note,
    comment: String,
    reply: Option<String>,
    edit: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RefusalExpectation {
    note: Note,
    blank: String,
    oversized_bytes: usize,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "a-comment-never-edits-the-note" => untouched_case(case),
        "a-reply-and-a-resolution-are-later-records" => resolution_case(case),
        "blank-or-oversized-text-is-refused" => refusal_case(case),
        "a-comment-about-an-earlier-text-is-marked" => older_text_case(case),
        "an-imported-comment-waits-for-the-reader" => imported_case(case),
        "an-agent-comment-waits-for-the-reader" => agent_case(case),
        "a-bundle-from-an-unaccepted-scope-is-refused" => unaccepted_scope_case(case),
        "an-imported-resolution-resolves-only-when-accepted" => imported_resolution_case(case),
        other => Err(format!("unknown comment acceptance case {other}")),
    }
}

/// Comments written, replied to, resolved, refused and exchanged over real
/// workspaces.
pub fn run(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/comments", "comment-records", run_case)
}

/// A fresh vault holding `note`, and the note's document.
fn vault_with(
    note: &Note,
) -> Result<
    (
        tempfile::TempDir,
        mneme_desktop::notes::Vault,
        mneme_core::RecordId,
    ),
    String,
> {
    let (temp, _root, vault, document) = vault_at_root(note)?;
    Ok((temp, vault, document))
}

/// A fresh vault holding `note`, with its workspace root and the note's
/// document.
fn vault_at_root(
    note: &Note,
) -> Result<
    (
        tempfile::TempDir,
        std::path::PathBuf,
        mneme_desktop::notes::Vault,
        mneme_core::RecordId,
    ),
    String,
> {
    let (temp, root, vault) = super::ui::fresh_vault()?;
    let document = vault
        .create_note_at_path(
            &note.path,
            mneme_desktop::notes::creation::AuthoredNote {
                title: &note.title,
                format: mneme_notes::Format::of_path(&note.path),
                source: &note.source,
            },
        )
        .map_err(|error| error.to_string())?;
    Ok((temp, root, vault, document))
}

fn committed_source(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
) -> Result<String, String> {
    vault
        .open_note(document)
        .map(|controller| controller.state().source.clone())
        .map_err(|error| error.to_string())
}

fn threads(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
) -> Result<Vec<mneme_notes::linking::comments::Thread>, String> {
    vault
        .comments(document)
        .map(|comments| comments.threads)
        .map_err(|error| error.to_string())
}

fn untouched_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: CommentExpectation = super::ui::decode(case)?;
    let (_temp, vault, document) = vault_with(&expected.note)?;
    let before = committed_source(&vault, document)?;
    vault
        .add_comment(document, &expected.comment, None)
        .map_err(|error| error.to_string())?;
    let shown = threads(&vault, document)?;
    let heads: Vec<(&str, &str)> = shown
        .iter()
        .map(|thread| (thread.head.actor.as_str(), thread.head.text.as_str()))
        .collect();
    if heads != [(vault.actor(), expected.comment.as_str())] {
        return Err(format!("the note shows {heads:?}"));
    }
    if committed_source(&vault, document)? != before {
        return Err("commenting changed the note".to_owned());
    }
    Ok(())
}

fn resolution_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: CommentExpectation = super::ui::decode(case)?;
    let reply = expected.reply.as_deref().ok_or("the case names no reply")?;
    let (_temp, vault, document) = vault_with(&expected.note)?;
    vault
        .add_comment(document, &expected.comment, None)
        .map_err(|error| error.to_string())?;
    let head = threads(&vault, document)?
        .first()
        .map(|thread| thread.head.id)
        .ok_or("the comment was not listed")?;
    vault
        .add_comment(document, reply, Some(head))
        .map_err(|error| error.to_string())?;
    vault
        .resolve_comment(head)
        .map_err(|error| error.to_string())?;
    let shown = threads(&vault, document)?;
    let [thread] = shown.as_slice() else {
        return Err(format!("the note shows {} threads", shown.len()));
    };
    let replies: Vec<&str> = thread
        .replies
        .iter()
        .map(|entry| entry.text.as_str())
        .collect();
    if thread.head.id != head || replies != [reply] || !thread.is_resolved {
        return Err(format!(
            "the thread holds {replies:?} and is resolved: {}",
            thread.is_resolved
        ));
    }
    if vault.resolve_comment(head).is_ok() {
        return Err("a resolved comment was resolved again".to_owned());
    }
    Ok(())
}

fn refusal_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: RefusalExpectation = super::ui::decode(case)?;
    let (_temp, vault, document) = vault_with(&expected.note)?;
    let oversized = "x".repeat(expected.oversized_bytes);
    for (label, text) in [
        ("blank", expected.blank.as_str()),
        ("oversized", oversized.as_str()),
    ] {
        if vault.add_comment(document, text, None).is_ok() {
            return Err(format!("a {label} comment was accepted"));
        }
    }
    if threads(&vault, document)?.is_empty() {
        Ok(())
    } else {
        Err("a refused comment was listed".to_owned())
    }
}

fn older_text_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: CommentExpectation = super::ui::decode(case)?;
    let edit = expected.edit.as_deref().ok_or("the case names no edit")?;
    let (_temp, vault, document) = vault_with(&expected.note)?;
    vault
        .add_comment(document, &expected.comment, None)
        .map_err(|error| error.to_string())?;
    if threads(&vault, document)?
        .iter()
        .any(|thread| thread.is_about_older_text)
    {
        return Err("a comment about the current text was marked as older".to_owned());
    }
    let mut controller = vault
        .open_note(document)
        .map_err(|error| error.to_string())?;
    controller
        .set_draft(edit.to_owned())
        .map_err(|error| error.to_string())?;
    controller.save_draft().map_err(|error| error.to_string())?;
    let shown = threads(&vault, document)?;
    if shown.len() == 1 && shown.iter().all(|thread| thread.is_about_older_text) {
        Ok(())
    } else {
        Err("the comment was not marked as about an earlier text".to_owned())
    }
}

const ISSUER: &str = "device-a";
const SECRET: [u8; 32] = [0x5c; 32];
const AGENT: &str = "agent-a";

/// Export `from`'s vault scope as device A and authenticate the bundle as a
/// device that accepts `accepted` from device A, as the record exchange does
/// between two devices.
fn authenticated(
    from: &mneme_desktop::notes::Vault,
    accepted: mneme_core::ScopeId,
    shared: &std::path::Path,
) -> Result<
    Result<mneme_memory::exchange::AuthenticatedBundle, mneme_memory::exchange::Error>,
    String,
> {
    let source = from
        .open_workspace_handle()
        .map_err(|error| error.to_string())?;
    let document = mneme_memory::exchange::export_workspace(
        &source,
        ISSUER,
        &SECRET,
        &std::collections::BTreeSet::from([from.scope().clone()]),
    )
    .map_err(|error| error.to_string())?
    .bundle;
    std::fs::create_dir_all(shared).map_err(|error| error.to_string())?;
    let path = shared.join("bundle.json");
    std::fs::write(&path, document).map_err(|error| error.to_string())?;
    let policy = mneme_memory::exchange::Policy::new([mneme_memory::exchange::Peer {
        issuer: ISSUER.to_owned(),
        public_key: mneme_memory::exchange::public_key(&SECRET),
        scopes: std::collections::BTreeSet::from([accepted]),
    }])
    .map_err(|error| error.to_string())?;
    let bytes = std::fs::read(&path).map_err(|error| error.to_string())?;
    Ok(mneme_memory::exchange::authenticate_json(&bytes, &policy))
}

/// Export `from`'s records and import them into `into`, which accepts the
/// vault scope from `from`.
fn exchange(
    from: &mneme_desktop::notes::Vault,
    into: &mneme_desktop::notes::Vault,
    shared: &std::path::Path,
) -> Result<(), String> {
    let bundle =
        authenticated(from, into.scope().clone(), shared)?.map_err(|error| error.to_string())?;
    let mut target = into
        .open_workspace_handle()
        .map_err(|error| error.to_string())?;
    for barrier in bundle.barriers() {
        mneme_retention::Engine::new(&mut target)
            .apply_exchange_barrier(ISSUER, barrier)
            .map_err(|error| error.to_string())?;
    }
    mneme_memory::exchange::import_records(&mut target, bundle, "comments-evaluation")
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn imported_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: CommentExpectation = super::ui::decode(case)?;
    let (_temp_a, device_a, document_a) = vault_with(&expected.note)?;
    let (_temp_b, device_b, document_b) = vault_with(&expected.note)?;
    device_a
        .add_comment(document_a, &expected.comment, None)
        .map_err(|error| error.to_string())?;
    let shared = tempfile::tempdir().map_err(|error| error.to_string())?;
    exchange(&device_a, &device_b, shared.path())?;
    let inbox = device_b.inbox().map_err(|error| error.to_string())?;
    let waiting: Vec<(mneme_core::RecordId, &str)> = inbox
        .comments
        .iter()
        .map(|item| (item.document, item.entry.text.as_str()))
        .collect();
    if waiting != [(document_b, expected.comment.as_str())] {
        return Err(format!("the receiving Inbox lists {waiting:?}"));
    }
    if !threads(&device_b, document_b)?.is_empty() {
        return Err("an imported comment showed before the reader accepted it".to_owned());
    }
    let comment = inbox
        .comments
        .first()
        .map(|item| item.entry.id)
        .ok_or("no comment waits")?;
    device_b
        .decide_comment(comment, mneme_notes::linking::comments::Decision::Accept)
        .map_err(|error| error.to_string())?;
    let shown = threads(&device_b, document_b)?;
    if shown.len() == 1
        && device_b
            .inbox()
            .map_err(|error| error.to_string())?
            .comments
            .is_empty()
    {
        Ok(())
    } else {
        Err("the accepted comment did not move from the Inbox to its note".to_owned())
    }
}

/// Each comment waiting in `vault`'s Inbox: its note, text and identity.
fn waiting(
    vault: &mneme_desktop::notes::Vault,
) -> Result<Vec<(mneme_core::RecordId, String, mneme_core::RecordId)>, String> {
    let inbox = vault.inbox().map_err(|error| error.to_string())?;
    Ok(inbox
        .comments
        .iter()
        .map(|item| (item.document, item.entry.text.clone(), item.entry.id))
        .collect())
}

/// The source record and revision `document` currently shows.
fn current_pin(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
) -> Result<(mneme_core::RecordId, mneme_core::RevisionId), String> {
    let workspace = vault
        .open_workspace_handle()
        .map_err(|error| error.to_string())?;
    let snapshot = workspace.snapshot().map_err(|error| error.to_string())?;
    let record = snapshot
        .records
        .iter()
        .find(|record| {
            record.record_id == document && record.kind == mneme_core::RecordKind::Document
        })
        .cloned()
        .ok_or("the note has no document record")?;
    let source = mneme_doc::DocumentView::parse(record)
        .map_err(|error| error.to_string())?
        .source
        .source;
    snapshot
        .records
        .iter()
        .find(|record| {
            record.record_id == source && record.kind == mneme_core::RecordKind::SourceRevision
        })
        .map(|record| (source, record.revision_id))
        .ok_or_else(|| "the note has no source revision".to_owned())
}

/// An agent's record command carrying one comment on `document`.
fn agent_comment(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    text: &str,
    status: &str,
    seed: u8,
) -> Result<mneme_api::ApiCommand, String> {
    let (source, pin) = current_pin(vault, document)?;
    let draft = mneme_memory::build_comment(
        mneme_core::RecordId::from_bytes([seed; 16]),
        mneme_core::RevisionId::from_bytes([seed.wrapping_add(1); 16]),
        vault.scope(),
        mneme_memory::CommentOptions {
            actor: AGENT,
            document,
            source_revision: source,
            source_pin: pin,
            span: None,
            block: None,
            text,
            reply_to: None,
            mentions: &[],
            status,
            resolves: None,
        },
    );
    let base = vault
        .open_workspace_handle()
        .map_err(|error| error.to_string())?
        .current_revision()
        .map_err(|error| error.to_string())?;
    Ok(mneme_api::ApiCommand::Record {
        request_id: format!("agent-comment-{status}"),
        scope: vault.scope().clone(),
        base,
        key: format!("agent-comment-{status}"),
        records: vec![draft.into_envelope(mneme_core::RecordedTime::new(
            mneme_core::Timestamp::from_nanos(1),
            1,
        ))],
        sources: Vec::new(),
    })
}

/// The agent API over `vault`'s workspace, for the agent `AGENT`.
fn agent_service(
    vault: &mneme_desktop::notes::Vault,
    root: &std::path::Path,
    directory: &std::path::Path,
) -> Result<mneme_api::ApiService, String> {
    let session = directory.join("agent-session.json");
    let body = serde_json::json!({
        "principal": AGENT,
        "workspace_root": root,
        "scopes": [vault.scope().to_string()],
    });
    std::fs::write(
        &session,
        serde_json::to_vec(&body).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    mneme_api::LocalSession::load(&session)
        .map(mneme_api::ApiService::new)
        .map_err(|error| error.to_string())
}

fn agent_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: CommentExpectation = super::ui::decode(case)?;
    let (temp, root, vault, document) = vault_at_root(&expected.note)?;
    let service = agent_service(&vault, &root, temp.path())?;
    let open = service.execute(&agent_comment(
        &vault,
        document,
        &expected.comment,
        "open",
        0xa1,
    )?);
    if open.ok {
        return Err("an agent's comment skipped the reader's review".to_owned());
    }
    let proposed = service.execute(&agent_comment(
        &vault,
        document,
        &expected.comment,
        "proposed",
        0xa3,
    )?);
    if !proposed.ok {
        return Err("the agent's proposed comment was refused".to_owned());
    }
    let listed = waiting(&vault)?;
    let entries: Vec<(mneme_core::RecordId, &str)> = listed
        .iter()
        .map(|(note, text, _)| (*note, text.as_str()))
        .collect();
    if entries != [(document, expected.comment.as_str())] {
        return Err(format!("the Inbox lists {entries:?}"));
    }
    if threads(&vault, document)?.is_empty() {
        Ok(())
    } else {
        Err("the agent's comment showed before the reader accepted it".to_owned())
    }
}

fn unaccepted_scope_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: CommentExpectation = super::ui::decode(case)?;
    let (_temp_a, device_a, document_a) = vault_with(&expected.note)?;
    let (_temp_b, device_b, _document_b) = vault_with(&expected.note)?;
    device_a
        .add_comment(document_a, &expected.comment, None)
        .map_err(|error| error.to_string())?;
    let elsewhere = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "elsewhere")
        .map_err(str::to_owned)?;
    let shared = tempfile::tempdir().map_err(|error| error.to_string())?;
    let refusal = match authenticated(&device_a, elsewhere, shared.path())? {
        Ok(_) => {
            return Err("a bundle in a scope the device does not accept was admitted".to_owned());
        }
        Err(error) => error.to_string(),
    };
    if !refusal.contains(&device_a.scope().to_string()) {
        return Err(format!("the refusal does not name the scope: {refusal}"));
    }
    if waiting(&device_b)?.is_empty() {
        Ok(())
    } else {
        Err("a refused comment reached the Inbox".to_owned())
    }
}

fn imported_resolution_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: CommentExpectation = super::ui::decode(case)?;
    let (_temp_a, device_a, document_a) = vault_with(&expected.note)?;
    device_a
        .add_comment(document_a, &expected.comment, None)
        .map_err(|error| error.to_string())?;
    let head = threads(&device_a, document_a)?
        .first()
        .map(|thread| thread.head.id)
        .ok_or("the comment was not listed")?;
    device_a
        .resolve_comment(head)
        .map_err(|error| error.to_string())?;
    for is_resolution_accepted in [true, false] {
        let (_temp_b, device_b, document_b) = vault_with(&expected.note)?;
        let shared = tempfile::tempdir().map_err(|error| error.to_string())?;
        exchange(&device_a, &device_b, shared.path())?;
        for (_, _, id) in waiting(&device_b)? {
            let decision = if id == head || is_resolution_accepted {
                mneme_notes::linking::comments::Decision::Accept
            } else {
                mneme_notes::linking::comments::Decision::Dismiss
            };
            device_b
                .decide_comment(id, decision)
                .map_err(|error| error.to_string())?;
        }
        let resolved: Vec<bool> = threads(&device_b, document_b)?
            .iter()
            .map(|thread| thread.is_resolved)
            .collect();
        if resolved != [is_resolution_accepted] {
            return Err(format!(
                "with the resolution accepted: {is_resolution_accepted}, the threads' resolution is {resolved:?}"
            ));
        }
    }
    Ok(())
}
