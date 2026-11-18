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
        for value in [&self.document_id, &self.state_identity, &self.content_identity, &self.lifecycle] {
            super::types::check_text(value, true)?;
        }
        self.receipt.validate()
    }
}

/// Interpret only the actual owner receipt schema. Unrecognized receipts fail.
pub fn receipt(text: &str, citation: super::passage::Citation) -> Result<Adr, String> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if value["schema"] != "cairn.adr-status-receipt.v1" || value["command"] != "adr status" || value["kind"] != "adr" {
        return Err("not a Cairn ADR status receipt".to_owned());
    }
    let string = |key: &str| value[key].as_str().map(str::to_owned).ok_or_else(|| format!("ADR receipt lacks {key}"));
    let adr = Adr {
        document_id: string("document_id")?, state_identity: string("state_identity")?,
        content_identity: string("content_identity")?,
        lifecycle: value["lifecycle"]["status"].as_str().ok_or("ADR receipt lacks lifecycle status")?.to_owned(),
        owner_state: serde_json::json!({ "lifecycle": value["lifecycle"], "conflicts": value["conflicts"], "publication": value["publication"] }),
        conflicted: value["conflicted"].as_bool().ok_or_else(|| "ADR receipt lacks conflict state".to_owned())?,
        receipt: citation,
    };
    adr.validate()?;
    Ok(adr)
}

/// Explicit operator invocation; fixed arguments prevent mutation commands.
pub fn status(executable: &std::path::Path, store: &std::path::Path, document: &str) -> Result<String, String> {
    if !executable.is_absolute() || !store.is_absolute() || document.is_empty() || document.len() > 128
        || !document.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_:".contains(&b)) {
        return Err("ADR projection needs absolute operator paths and a bounded document identity".to_owned());
    }
    let mut executable_file = std::fs::File::open(executable).map_err(|e| e.to_string())?;
    let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
    let mut buffer = [0_u8; 65536];
    loop {
        let count = std::io::Read::read(&mut executable_file, &mut buffer).map_err(|e| e.to_string())?;
        if count == 0 { break; }
        sha2::Digest::update(&mut hasher, &buffer[..count]);
    }
    let digest = format!("{:x}", sha2::Digest::finalize(hasher));
    let descriptor = mneme_recall::inference::input_digest(b"cairn.adr-status-receipt.v1");
    let invocation = mneme_recall::inference::InvocationConfig {
        descriptor: mneme_recall::inference::ModelDescriptor {
            adapter_id: "cairn-read-only-status".to_owned(), adapter_version: "1".to_owned(),
            model_id: "not-a-model".to_owned(), model_revision: digest.clone(), artifact_digest: digest,
            tokenizer_id: "none".to_owned(), tokenizer_digest: descriptor.clone(),
            prompt_template_digest: descriptor.clone(), output_schema_digest: descriptor.clone(), settings_digest: descriptor,
        },
        worker: mneme_recall::inference::WorkerCommand {
            executable: executable.to_path_buf(),
            args: vec!["adr".into(), "status".into(), "--store".into(), store.as_os_str().to_owned(), "--document-id".into(), document.into()],
        },
    };
    let result = mneme_recall::inference::invoke_json(
        &invocation, Vec::new(),
        mneme_recall::inference::InvocationLimits {
            max_input_bytes: 1, max_output_bytes: 16 * 1024,
            max_wall_time: std::time::Duration::from_secs(10),
        },
        &mneme_recall::inference::InvocationControl::new(),
    );
    if result.status != mneme_recall::inference::InvocationStatus::Complete {
        return Err(format!("native ADR status unavailable: {:?}", result.status));
    }
    String::from_utf8(result.output.ok_or_else(|| "native ADR status returned no receipt".to_owned())?)
        .map_err(|e| e.to_string())
}

impl crate::notes::Vault {
    /// Capture a native status receipt in a note; the note is not an ADR store.
    pub fn capture_adr(&self, executable: &std::path::Path, store: &std::path::Path, document: &str) -> Result<Adr, crate::model::UiError> {
        let text = status(executable, store, document).map_err(super::invalid)?;
        let value: serde_json::Value = serde_json::from_str(&text)?;
        if value["document_id"] != document || value["schema"] != "cairn.adr-status-receipt.v1"
            || value["command"] != "adr status" || value["kind"] != "adr" || !value["lifecycle"]["status"].is_string() {
            return Err(super::invalid("native status receipt does not describe the requested ADR"));
        }
        let identity = mneme_core::ContentDigest::of_source_bytes(text.as_bytes()).to_hex();
        let note = self.create_note_from_source(&format!("Cairn ADR {document} status {}", &identity[..16]), mneme_notes::Format::Markdown, &text)?;
        let workspace = self.open_workspace_handle()?;
        let selected = self.select_passage(&super::Select {
            document: note.to_hex(), view: "native-adr-capture".to_owned(), view_generation: 0,
            workspace_revision: workspace.current_revision()?.to_hex(), generation: workspace.eligibility_generation()?,
            start: 0, end: text.len() as u64,
        })?;
        receipt(&text, selected.citation).map_err(super::invalid)
    }

    /// The only application path that adds an ADR projection. No acceptance,
    /// update, supersession or mutation command is available here.
    pub fn project_research_adr(&self, investigation: &str, executable: &std::path::Path,
        store: &std::path::Path, document: &str,
    ) -> Result<super::Saved, crate::model::UiError> {
        // Capture commits first; create the intent afterwards at that new base.
        let adr = self.capture_adr(executable, store, document)?;
        let mut edit = self.prepare_research(Some(investigation), None)?;
        if !edit.proposal.adrs.contains(&adr) { edit.proposal.adrs.push(adr); }
        self.save_research_inner(&edit, true)
    }
}
