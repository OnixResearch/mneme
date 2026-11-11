//! Mneme command-line interface.
//!
//! The CLI is an imperative shell around the deterministic core: it reads and
//! writes files and stdin/stdout, but every record it validates, digests, or
//! transports goes through the same versioned contracts that later storage,
//! MCP, and UI adapters use. Diagnostics go to stderr; machine data goes to
//! stdout.
#![allow(unknown_lints)] // Octet structural exception: domain-qualified names and macro-only imports are intentional

use std::io::Read;

use clap::{Parser, Subcommand};

mod agentcmd;
mod documentcmd;
mod memorycmd;
mod workspacecmd;

#[derive(Parser)]
#[command(
    name = "mneme",
    version,
    about = "Local knowledge workspace and durable external memory"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Evidence and belief inspection.
    Memory {
        #[command(subcommand)]
        command: MemoryCmd,
    },
    /// Durable workspace coordination.
    Workspace {
        #[command(subcommand)]
        command: WorkspaceCmd,
    },
    /// Lossless Preserves transport operations.
    Transport {
        #[command(subcommand)]
        command: TransportCommand,
    },
    /// Typed record schema operations.
    Record {
        #[command(subcommand)]
        command: RecordCommand,
    },
    /// Memory evaluation harness.
    Eval {
        #[command(subcommand)]
        command: EvalCommand,
    },
    /// Source-first AsciiDoc documents.
    Document {
        #[command(subcommand)]
        command: DocumentCmd,
    },
    /// Shared local agent memory API and stdio MCP.
    Agent {
        #[command(subcommand)]
        command: AgentCmd,
    },
}

#[derive(Subcommand)]
pub(crate) enum AgentCmd {
    /// Execute one tagged JSON command document.
    Execute {
        #[arg(long)]
        session: std::path::PathBuf,
        /// Tagged command document file; `-` or omitted reads stdin.
        input: Option<String>,
    },
    /// Print supported API versions, operations, and modes.
    Capabilities {
        #[arg(long)]
        session: std::path::PathBuf,
    },
    /// Serve newline-delimited JSON-RPC MCP over stdin/stdout.
    Mcp {
        #[arg(long)]
        session: std::path::PathBuf,
    },
}

#[derive(Subcommand)]
pub(crate) enum MemoryCmd {
    /// Explain one current assertion with bounded evidence.
    Explain {
        root: std::path::PathBuf,
        assertion: String,
        #[arg(long, default_value_t = 64)]
        max_nodes: usize,
        #[arg(long, default_value_t = 4096)]
        max_excerpt_bytes: usize,
    },
    /// Current accepted beliefs under an explicit scope and time.
    Beliefs {
        root: std::path::PathBuf,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        at: String,
        #[arg(long)]
        include_hypothetical: bool,
        #[arg(long)]
        include_disputed: bool,
    },
    /// Detected conflicts in a belief view.
    Conflicts {
        root: std::path::PathBuf,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        at: String,
    },
    /// Root-source corroboration for an assertion.
    Corroboration {
        root: std::path::PathBuf,
        assertion: String,
    },
    /// Retained revisions of one record.
    Revisions {
        root: std::path::PathBuf,
        record: String,
    },
    /// Review or execute a scoped retention operation.
    Retain {
        root: std::path::PathBuf,
        /// expire, retract, prune, or forget.
        operation: String,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        actor: String,
        #[arg(long)]
        idempotency_key: String,
        #[arg(long)]
        source: Option<String>,
        #[arg(long)]
        assertion: Option<String>,
        /// Raw source-content digest in hexadecimal.
        #[arg(long)]
        digest: Option<String>,
        /// Effective instant for valid-time expiry.
        #[arg(long)]
        effective: Option<String>,
        /// Review the impact plan without committing a barrier.
        #[arg(long)]
        dry_run: bool,
    },
    /// Print safe progress for one retention operation.
    RetentionStatus {
        root: std::path::PathBuf,
        operation: String,
    },
    /// Resume cleanup for one retention operation.
    RetentionResume {
        root: std::path::PathBuf,
        operation: String,
    },
    /// Cancel outstanding cleanup while retaining the barrier.
    RetentionCancel {
        root: std::path::PathBuf,
        operation: String,
    },
    /// Print minimal retention audit metadata.
    RetentionAudit {
        root: std::path::PathBuf,
        operation: String,
    },
}

#[derive(Subcommand)]
pub(crate) enum WorkspaceCmd {
    /// Create a fresh workspace with a genesis revision.
    Init { root: std::path::PathBuf },
    /// Print current revision, sequence, generation, and counts.
    Status { root: std::path::PathBuf },
    /// Print the current committed records.
    Snapshot { root: std::path::PathBuf },
    /// Commit a versioned workspace command document.
    Commit {
        root: std::path::PathBuf,
        /// Workspace command JSON document.
        command: String,
    },
    /// Run startup recovery and report its observations.
    Recover { root: std::path::PathBuf },
    /// Publish pending working-file intents.
    Publish { root: std::path::PathBuf },
    /// Advance the eligibility/erasure generation.
    Barrier { root: std::path::PathBuf },
}

#[derive(Subcommand)]
enum TransportCommand {
    /// Decode a tagged JSON document and print canonical binary hex.
    Encode {
        /// Tagged JSON document file; `-` or omitted reads stdin.
        input: Option<String>,
    },
    /// Decode canonical binary hex and print its tagged JSON document.
    Decode {
        /// Hexadecimal canonical bytes.
        #[arg(long)]
        hex: Option<String>,
        /// File containing hexadecimal canonical bytes.
        input: Option<String>,
    },
    /// Check that a tagged JSON document's canonical encoding roundtrips.
    Check { input: Option<String> },
}

#[derive(Subcommand)]
enum RecordCommand {
    /// Validate a tagged document containing a sequence of record envelopes.
    Validate {
        /// One or more tagged documents; `-` reads stdin.
        #[arg(required = true)]
        files: Vec<String>,
    },
    /// Print identity and content digests for records in a tagged document.
    Digest {
        /// Tagged document containing one envelope or a sequence of envelopes.
        file: String,
    },
}

#[derive(Subcommand)]
enum EvalCommand {
    /// Run every configured suite and write a report.
    Run {
        /// Fixture root containing manifest.json.
        #[arg(long, default_value = "fixtures/evaluation")]
        fixtures: std::path::PathBuf,
        /// Required-capability manifest.
        #[arg(long, default_value = "acceptance/required-capabilities.json")]
        required: std::path::PathBuf,
        /// Destination for the machine-readable report.
        #[arg(long, default_value = "target/acceptance/report.json")]
        report: std::path::PathBuf,
        /// Report gaps but exit successfully (development runs only).
        #[arg(long)]
        allow_incomplete: bool,
        /// Pin the report timestamp (for reproducible fixtures).
        #[arg(long)]
        generated_at: Option<String>,
    },
    /// List registered evaluation suites.
    List,
}

#[derive(Subcommand)]
pub(crate) enum DocumentCmd {
    /// Validate or import the exact current working file.
    Import {
        root: std::path::PathBuf,
        path: String,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        actor: String,
        #[arg(long)]
        idempotency_key: String,
        #[arg(long)]
        document: Option<String>,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Move a document to another logical path.
    Move {
        root: std::path::PathBuf,
        document: String,
        path: String,
        /// Optional new title committed with the move.
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        actor: String,
        #[arg(long)]
        idempotency_key: String,
    },
    /// Patch the literal entity-id header and import the result.
    Bind {
        root: std::path::PathBuf,
        document: String,
        #[arg(long)]
        entity: Option<String>,
        #[arg(long)]
        clear: bool,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        actor: String,
        #[arg(long)]
        idempotency_key: String,
        #[arg(long)]
        publish: bool,
    },
    /// Change one structured entity property.
    Property {
        root: std::path::PathBuf,
        entity: String,
        property: String,
        value: String,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        actor: String,
        #[arg(long)]
        idempotency_key: String,
    },
    /// Render a current or historical document preview.
    Preview {
        root: std::path::PathBuf,
        document: String,
        #[arg(long)]
        revision: Option<String>,
        #[arg(long)]
        config: Option<String>,
    },
    /// List explicit document anchors.
    Anchors {
        root: std::path::PathBuf,
        document: String,
    },
    /// List revision-bound extraction candidates.
    Extract {
        root: std::path::PathBuf,
        document: String,
    },
}

fn main() -> std::process::ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error}");
            std::process::ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Result<std::process::ExitCode, CliError> {
    match cli.command {
        Command::Memory { command } => memorycmd::run(command),
        Command::Workspace { command } => workspacecmd::run(command),
        Command::Transport { command } => transport(command),
        Command::Record { command } => record(command),
        Command::Eval { command } => eval(command),
        Command::Document { command } => documentcmd::run(command),
        Command::Agent { command } => agentcmd::run(command),
    }
}

fn transport(command: TransportCommand) -> Result<std::process::ExitCode, CliError> {
    match command {
        TransportCommand::Encode { input } => {
            let text = read_input(input.as_deref())?;
            let value = mneme_core::decode_document(&text).map_err(diagnostic_error)?;
            let bytes = mneme_core::encode(&value);
            println!("{}", hex_encode(&bytes));
            Ok(std::process::ExitCode::SUCCESS)
        }
        TransportCommand::Decode { hex, input } => {
            let encoded = match (hex, input) {
                (Some(hex), _) => hex,
                (None, Some(path)) => read_input(Some(&path))?,
                (None, None) => read_input(None)?,
            };
            let bytes = hex_decode(encoded.trim())?;
            let value = mneme_core::decode_canonical(&bytes)
                .map_err(|diagnostic| CliError::Diagnostics(vec![diagnostic]))?;
            let document = mneme_core::encode_document(&value);
            let rendered = serde_json::to_string_pretty(&document)
                .map_err(|error| CliError::Message(error.to_string()))?;
            println!("{rendered}");
            Ok(std::process::ExitCode::SUCCESS)
        }
        TransportCommand::Check { input } => {
            let text = read_input(input.as_deref())?;
            let value = mneme_core::decode_document(&text).map_err(diagnostic_error)?;
            let bytes = mneme_core::encode(&value);
            let decoded = mneme_core::decode_canonical(&bytes)
                .map_err(|diagnostic| CliError::Diagnostics(vec![diagnostic]))?;
            if decoded != value {
                return Err(CliError::Message(
                    "canonical encoding is not value-preserving".to_owned(),
                ));
            }
            println!("canonical ({} bytes) ok", bytes.len());
            Ok(std::process::ExitCode::SUCCESS)
        }
    }
}

fn record(command: RecordCommand) -> Result<std::process::ExitCode, CliError> {
    match command {
        RecordCommand::Validate { files } => {
            let mut is_failed = false;
            for file in &files {
                let text = read_input(Some(file))?;
                let document = mneme_core::decode_document(&text).map_err(diagnostic_error)?;
                let value = singles_or_batch(document)
                    .map_err(|message| CliError::Message(format!("{file}: {message}")))?;
                let values = match value {
                    Batch::Single(single) => vec![single],
                    Batch::Many(many) => many,
                };
                match mneme_core::validate_batch(
                    &values,
                    &mneme_core::SchemaRegistry::production(),
                    None,
                ) {
                    Ok(validated) => {
                        for envelope in &validated.records {
                            println!("{}", describe(envelope));
                        }
                    }
                    Err(diagnostics) => {
                        is_failed = true;
                        eprintln!("{file}: validation failed");
                        eprintln!("{}", mneme_core::render_diagnostics(&diagnostics));
                    }
                }
            }
            if is_failed {
                Ok(std::process::ExitCode::from(2))
            } else {
                Ok(std::process::ExitCode::SUCCESS)
            }
        }
        RecordCommand::Digest { file } => {
            let text = read_input(Some(&file))?;
            let document = mneme_core::decode_document(&text).map_err(diagnostic_error)?;
            let values = match singles_or_batch(document).map_err(CliError::Message)? {
                Batch::Single(single) => vec![single],
                Batch::Many(many) => many,
            };
            let mut records = Vec::with_capacity(values.len());
            for value in values {
                let envelope = mneme_core::validate_record_value(
                    &value,
                    &mneme_core::SchemaRegistry::production(),
                    None,
                )
                .map_err(CliError::Diagnostics)?;
                records.push(digest_json(&envelope));
            }
            let document = serde_json::json!({ "records": records });
            let rendered = serde_json::to_string_pretty(&document)
                .map_err(|error| CliError::Message(error.to_string()))?;
            println!("{rendered}");
            Ok(std::process::ExitCode::SUCCESS)
        }
    }
}

fn eval(command: EvalCommand) -> Result<std::process::ExitCode, CliError> {
    match command {
        EvalCommand::List => {
            for (suite, _) in mneme_eval::suites::REGISTERED {
                println!("{suite}");
            }
            Ok(std::process::ExitCode::SUCCESS)
        }
        EvalCommand::Run {
            fixtures,
            required,
            report,
            allow_incomplete,
            generated_at,
        } => {
            let required: mneme_eval::RequiredCapabilities =
                mneme_eval::load_required(&required)
                    .map_err(|error| CliError::Message(error.to_string()))?;
            let generated_at = match generated_at {
                Some(value) => Some(value),
                None => now_rfc3339(),
            };
            let outcome = mneme_eval::run(&fixtures, &required, generated_at)
                .map_err(|error| CliError::Message(error.to_string()))?;
            write_report(&report, &outcome)?;
            print!("{}", outcome.render_human());
            println!("report: {}", report.display());
            if outcome.is_satisfied() || allow_incomplete {
                Ok(std::process::ExitCode::SUCCESS)
            } else {
                Ok(std::process::ExitCode::FAILURE)
            }
        }
    }
}

/// A decoded record document is either one envelope or a sequence of them.
enum Batch {
    Single(mneme_core::Value),
    Many(Vec<mneme_core::Value>),
}

fn singles_or_batch(value: mneme_core::Value) -> Result<Batch, String> {
    match value {
        mneme_core::Value::Sequence(items) => {
            if items.is_empty() {
                return Err("record document contains an empty sequence".to_owned());
            }
            Ok(Batch::Many(items))
        }
        other if other.as_record().is_some() => Ok(Batch::Single(other)),
        other => Err(format!(
            "record document must contain an envelope or a sequence of envelopes, found {}",
            other.kind_name()
        )),
    }
}

fn describe(envelope: &mneme_core::RecordEnvelope) -> String {
    let lifecycle = envelope
        .assertion_lifecycle()
        .map(|lifecycle| format!(" lifecycle={}", lifecycle.symbol()))
        .unwrap_or_default();
    format!(
        "valid {} {}@{} schema={} scope={}{}",
        envelope.kind.symbol(),
        envelope.record_id,
        envelope.revision_id,
        envelope.schema_version,
        envelope.scope,
        lifecycle
    )
}

fn digest_json(envelope: &mneme_core::RecordEnvelope) -> serde_json::Value {
    let full = envelope.full_digest();
    let payload = envelope.payload_digest();
    serde_json::json!({
        "recordId": envelope.record_id.to_hex(),
        "revisionId": envelope.revision_id.to_hex(),
        "kind": envelope.kind.symbol(),
        "schemaVersion": envelope.schema_version,
        "lifecycle": envelope.assertion_lifecycle().map(|lifecycle| lifecycle.symbol()),
        "fullDigest": {
            "algorithm": full.algorithm().symbol(),
            "profile": full.profile().symbol(),
            "boundary": full.boundary().symbol(),
            "hex": full.to_hex(),
        },
        "payloadDigest": {
            "algorithm": payload.algorithm().symbol(),
            "profile": payload.profile().symbol(),
            "boundary": payload.boundary().symbol(),
            "hex": payload.to_hex(),
        },
    })
}

fn write_report(path: &std::path::Path, report: &mneme_eval::Report) -> Result<(), CliError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            CliError::Message(format!("cannot create {}: {error}", parent.display()))
        })?;
    }
    let rendered = serde_json::to_string_pretty(report)
        .map_err(|error| CliError::Message(error.to_string()))?;
    std::fs::write(path, format!("{rendered}\n"))
        .map_err(|error| CliError::Message(format!("cannot write {}: {error}", path.display())))
}

pub(crate) fn read_input(path: Option<&str>) -> Result<String, CliError> {
    match path {
        None | Some("-") => {
            let mut text = String::new();
            std::io::stdin()
                .read_to_string(&mut text)
                .map_err(|error| CliError::Message(format!("cannot read stdin: {error}")))?;
            Ok(text)
        }
        Some(path) => std::fs::read_to_string(path)
            .map_err(|error| CliError::Message(format!("cannot read {path}: {error}"))),
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

fn hex_decode(text: &str) -> Result<Vec<u8>, CliError> {
    if !text.len().is_multiple_of(2) {
        return Err(CliError::Message(
            "hexadecimal input must contain an even number of digits".to_owned(),
        ));
    }
    let mut bytes = Vec::with_capacity(text.len() / 2);
    for chunk in text.as_bytes().as_chunks::<2>().0 {
        let high = hex_nibble(chunk[0])?;
        let low = hex_nibble(chunk[1])?;
        bytes.push((high << 4) | low);
    }
    Ok(bytes)
}

fn hex_nibble(byte: u8) -> Result<u8, CliError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(CliError::Message(
            "hexadecimal input contains a non-hexadecimal character".to_owned(),
        )),
    }
}

#[allow(unknown_lints, ambient_clock)] // CLI report timestamp boundary
fn now_rfc3339() -> Option<String> {
    let duration = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    let nanos = i64::try_from(duration.as_nanos()).ok()?;
    Some(mneme_core::Timestamp::from_nanos(nanos).to_rfc3339())
}

pub(crate) enum CliError {
    Message(String),
    Diagnostics(Vec<mneme_core::Diagnostic>),
}

impl std::fmt::Display for CliError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CliError::Message(message) => formatter.write_str(message),
            CliError::Diagnostics(diagnostics) => {
                formatter.write_str(&mneme_core::render_diagnostics(diagnostics))
            }
        }
    }
}

pub(crate) fn diagnostic_error(diagnostic: mneme_core::Diagnostic) -> CliError {
    CliError::Diagnostics(vec![diagnostic])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrips() {
        let bytes = [0_u8, 1, 15, 16, 255];
        assert_eq!(hex_decode(&hex_encode(&bytes)).ok(), Some(bytes.to_vec()));
        assert!(hex_decode("abc").is_err());
        assert!(hex_decode("zz").is_err());
    }
}
