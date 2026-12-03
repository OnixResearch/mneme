//! Read-only Cairn projection. Only `adr status` is invoked, never a mutation.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Adr {
    pub document_id: String,
    pub state_identity: String,
    pub content_identity: String,
    pub lifecycle: String,
    /// The owner's complete lifecycle, conflict and publication observations.
    /// Keeping these objects avoids dropping acceptance attribution or lineage.
    pub owner_state: serde_json::Value,
    pub conflicted: bool,
    pub receipt: super::passage::Citation,
}

impl Adr {
    pub fn validate(&self) -> Result<(), String> {
        for value in [
            &self.document_id,
            &self.state_identity,
            &self.content_identity,
            &self.lifecycle,
        ] {
            super::types::check_required_text(value)?;
        }
        self.receipt.validate()
    }
}

/// Interpret only the actual owner receipt schema. Unrecognized receipts fail.
pub fn receipt(text: &str, citation: super::passage::Citation) -> Result<Adr, String> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if value["schema"] != "cairn.adr-status-receipt.v1"
        || value["command"] != "adr status"
        || value["kind"] != "adr"
    {
        return Err("not a Cairn ADR status receipt".to_owned());
    }
    let string = |key: &str| {
        value[key]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("ADR receipt lacks {key}"))
    };
    let adr = Adr {
        document_id: string("document_id")?,
        state_identity: string("state_identity")?,
        content_identity: string("content_identity")?,
        lifecycle: value["lifecycle"]["status"]
            .as_str()
            .ok_or("ADR receipt lacks lifecycle status")?
            .to_owned(),
        owner_state: serde_json::json!({ "lifecycle": value["lifecycle"], "conflicts": value["conflicts"], "publication": value["publication"] }),
        conflicted: value["conflicted"]
            .as_bool()
            .ok_or_else(|| "ADR receipt lacks conflict state".to_owned())?,
        receipt: citation,
    };
    adr.validate()?;
    Ok(adr)
}

/// Explicit operator invocation; fixed arguments prevent mutation commands.
pub fn status(
    executable: &std::path::Path,
    store: &std::path::Path,
    document: &str,
) -> Result<String, String> {
    if !executable.is_absolute()
        || !store.is_absolute()
        || document.is_empty()
        || document.len() > 128
        || !document
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_:".contains(&b))
    {
        return Err(
            "ADR projection needs absolute operator paths and a bounded document identity"
                .to_owned(),
        );
    }
    let request = serde_json::json!({
        "schema": "cairn.adr-status-request.v1",
        "document_id": document,
    });
    let input = serde_json::to_vec(&request).map_err(|e| e.to_string())?;
    let invocation = status_invocation(executable, store, document, file_digest(executable)?);
    let result = mneme_recall::inference::invoke_json(
        &invocation,
        input,
        mneme_recall::inference::InvocationLimits {
            max_input_bytes: 256,
            max_output_bytes: 16 * 1024,
            max_wall_time: std::time::Duration::from_secs(10),
        },
        &mneme_recall::inference::InvocationControl::new(),
    );
    if result.status != mneme_recall::inference::InvocationStatus::Complete {
        return Err(format!(
            "native ADR status unavailable: {:?}",
            result.status
        ));
    }
    String::from_utf8(
        result
            .output
            .ok_or_else(|| "native ADR status returned no receipt".to_owned())?,
    )
    .map_err(|e| e.to_string())
}

/// The canonical `sha256:` digest of a file's bytes, read a block at a time.
fn file_digest(path: &std::path::Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
    let mut buffer = [0_u8; 65536];
    loop {
        let count = std::io::Read::read(&mut file, &mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        sha2::Digest::update(&mut hasher, &buffer[..count]);
    }
    Ok(format!("sha256:{:x}", sha2::Digest::finalize(hasher)))
}

/// The read-only `adr status` command, identified by its executable's
/// digest; it is not a model, so its other identities are fixed digests.
fn status_invocation(
    executable: &std::path::Path,
    store: &std::path::Path,
    document: &str,
    digest: String,
) -> mneme_recall::inference::InvocationConfig {
    let descriptor = mneme_recall::inference::input_digest(b"cairn.adr-status-receipt.v1");
    mneme_recall::inference::InvocationConfig {
        descriptor: mneme_recall::inference::ModelDescriptor {
            adapter_id: "cairn-read-only-status".to_owned(),
            adapter_version: "1".to_owned(),
            model_id: "not-a-model".to_owned(),
            model_revision: digest.clone(),
            artifact_digest: digest,
            tokenizer_id: "none".to_owned(),
            tokenizer_digest: descriptor.clone(),
            prompt_template_digest: descriptor.clone(),
            output_schema_digest: descriptor.clone(),
            settings_digest: descriptor,
        },
        worker: mneme_recall::inference::WorkerCommand {
            executable: executable.to_path_buf(),
            args: vec![
                "adr".into(),
                "status".into(),
                "--store".into(),
                store.as_os_str().to_owned(),
                "--document-id".into(),
                document.into(),
            ],
        },
    }
}

/// Read the native status receipt and refuse one for another document.
fn validate_status((text, document): (&str, &str)) -> Result<(), crate::model::UiError> {
    let value: serde_json::Value = serde_json::from_str(text)?;
    if value["document_id"] != document
        || value["schema"] != "cairn.adr-status-receipt.v1"
        || value["command"] != "adr status"
        || value["kind"] != "adr"
        || !value["lifecycle"]["status"].is_string()
    {
        return Err(super::invalid(
            "native status receipt does not describe the requested ADR",
        ));
    }
    Ok(())
}

impl crate::notes::Vault {
    /// Capture a native status receipt in a note; the note is not an ADR store.
    pub fn capture_adr(
        &self,
        executable: &std::path::Path,
        store: &std::path::Path,
        document: &str,
    ) -> Result<Adr, crate::model::UiError> {
        let text = status(executable, store, document).map_err(super::invalid)?;
        validate_status((&text, document))?;
        let identity = mneme_core::ContentDigest::of_source_bytes(text.as_bytes()).to_hex();
        let note = self.create_note_from_source(crate::notes::creation::AuthoredNote {
            title: &format!("Cairn ADR {document} status {}", &identity[..16]),
            format: mneme_notes::Format::Markdown,
            source: &text,
        })?;
        let citation = self.adr_citation(note, &text)?;
        receipt(&text, citation).map_err(super::invalid)
    }

    /// Select the whole receipt text as the citation it is retained under.
    fn adr_citation(
        &self,
        note: mneme_core::RecordId,
        text: &str,
    ) -> Result<super::passage::Citation, crate::model::UiError> {
        let workspace = self.open_workspace_handle()?;
        let selected = self.select_passage(&super::Select {
            document: note.to_hex(),
            view: "native-adr-capture".to_owned(),
            view_generation: 0,
            workspace_revision: workspace.current_revision()?.to_hex(),
            generation: workspace.eligibility_generation()?,
            start: 0,
            end: text.len() as u64,
        })?;
        Ok(selected.citation)
    }

    /// The only application path that adds an ADR projection. No acceptance,
    /// update, supersession or mutation command is available here.
    pub fn project_research_adr(
        &self,
        investigation: &str,
        executable: &std::path::Path,
        store: &std::path::Path,
        document: &str,
    ) -> Result<super::Saved, crate::model::UiError> {
        // Capture commits first; create the intent afterwards at that new base.
        let adr = self.capture_adr(executable, store, document)?;
        let mut edit = self.prepare_research(Some(investigation), None)?;
        if !edit.proposal.adrs.contains(&adr) {
            edit.proposal.adrs.push(adr);
        }
        self.save_research_inner(&edit, true)
    }
}

#[cfg(all(test, unix))]
mod tests {
    #[test]
    fn status_capture_returns_the_actual_worker_receipt() -> Result<(), String> {
        let temporary = tempfile::tempdir().map_err(|e| e.to_string())?;
        let script = temporary.path().join("status.sh");
        let request = temporary.path().join("request.json");
        let receipt = serde_json::json!({
            "schema": "cairn.adr-status-receipt.v1",
            "command": "adr status",
            "document_id": "synthetic-adr",
            "kind": "adr",
            "lifecycle": {"status": "accepted", "actor": "synthetic-approver"},
            "conflicted": false,
            "conflicts": [],
            "publication": null,
            "state_identity": "synthetic-state",
            "content_identity": "synthetic-content",
            "receipt_hash": "synthetic-receipt",
        });
        // Like the real worker, the stand-in reads its whole request before
        // answering: a worker that leaves its input unread is refused, and
        // whether it exits before the request is written is a race. The
        // worker runs with an empty environment, so only shell builtins.
        let body = format!(
            "#!/bin/sh\nrequest=\nwhile IFS= read -r line || [ -n \"$line\" ]; do request=$request$line; done\nprintf '%s' \"$request\" > '{}'\nprintf '%s' '{receipt}'\n",
            request.display()
        );
        std::fs::write(&script, body).map_err(|e| e.to_string())?;
        let mut permissions = std::fs::metadata(&script)
            .map_err(|e| e.to_string())?
            .permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o700);
        std::fs::set_permissions(&script, permissions).map_err(|e| e.to_string())?;
        let text = super::status(
            &script,
            std::path::Path::new("/synthetic/native-store"),
            "synthetic-adr",
        )?;
        let sent: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&request).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        if sent
            != serde_json::json!({
                "schema": "cairn.adr-status-request.v1",
                "document_id": "synthetic-adr",
            })
        {
            return Err(format!("the worker was sent another request: {sent}"));
        }
        let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        if value["schema"] != "cairn.adr-status-receipt.v1"
            || value["document_id"] != "synthetic-adr"
            || value["lifecycle"]["status"] != "accepted"
        {
            return Err(format!("worker receipt was not returned: {value}"));
        }
        Ok(())
    }
}
