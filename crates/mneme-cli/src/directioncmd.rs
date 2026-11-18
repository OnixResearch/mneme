//! Local operator commands and a session-authorized read-only MCP wrapper over
//! the same application service. No native engine schema/API is duplicated.

#[derive(clap::Args)]
pub(crate) struct Access {
    workspace: std::path::PathBuf,
    #[arg(long, default_value = "user:default")]
    scope: String,
    #[arg(long, default_value = "local-operator")]
    actor: String,
}

#[derive(clap::Subcommand)]
pub(crate) enum Command {
    /// Print the exact workspace base and current eligibility generation.
    Metadata {
        #[command(flatten)]
        access: Access,
    },
    List {
        #[command(flatten)]
        access: Access,
        #[arg(long, default_value_t = 32)]
        limit: u32,
    },
    History {
        #[command(flatten)]
        access: Access,
        id: String,
        #[arg(long, default_value_t = 32)]
        limit: u32,
    },
    /// Commit a complete revision, preserving the supplied stale proposal on conflict.
    Save {
        #[command(flatten)]
        access: Access,
        input: std::path::PathBuf,
    },
    /// Record one immutable exact native attempt binding; never starts the work.
    Bind {
        #[command(flatten)]
        access: Access,
        input: std::path::PathBuf,
    },
    /// Record an explicit attributed human answer; not exposed as an agent write tool.
    Answer {
        #[command(flatten)]
        access: Access,
        input: std::path::PathBuf,
    },
    /// Inspect current selected context without executing work or accepting beliefs.
    Context {
        #[command(flatten)]
        access: Access,
        query: std::path::PathBuf,
    },
    /// Reapply all current access/correction rules to an old manifest's query recipe.
    Cached {
        #[command(flatten)]
        access: Access,
        manifest: std::path::PathBuf,
    },
    /// Write a new bounded local file; existing files are never overwritten.
    Export {
        #[command(flatten)]
        access: Access,
        query: std::path::PathBuf,
        output: std::path::PathBuf,
    },
    /// Read only declared local project/lifecycle context; no URL/traversal/discovery.
    Cairn {
        #[arg(long)]
        project: std::path::PathBuf,
        #[arg(long)]
        lifecycle: Option<std::path::PathBuf>,
        request: std::path::PathBuf,
        #[arg(long)]
        portable: bool,
    },
}

impl Access {
    fn service(&self) -> Result<mneme_desktop::model::direction::Service, crate::CliError> {
        Ok(mneme_desktop::model::direction::Service::new(
            &self.workspace,
            &self.actor,
            crate::parse_scope_id(&self.scope)?,
            mneme_store::SharedRecordCache::new(),
        ))
    }
}

/// What a direction command produced for the shell to print.
enum Outcome {
    Value(serde_json::Value),
    Inspection {
        value: serde_json::Value,
        is_valid: bool,
    },
}

pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match inspect(command)? {
        Outcome::Value(value) => {
            crate::print_json(&value)?;
            Ok(std::process::ExitCode::SUCCESS)
        }
        Outcome::Inspection { value, is_valid } => {
            crate::print_json(&value)?;
            Ok(if is_valid {
                std::process::ExitCode::SUCCESS
            } else {
                std::process::ExitCode::from(2)
            })
        }
    }
}

fn inspect(command: Command) -> Result<Outcome, crate::CliError> {
    Ok(match command {
        Command::Metadata { access } => {
            let (base, generation) = access.service()?.metadata().map_err(ui_error)?;
            Outcome::Value(
                serde_json::json!({ "base": base, "generation": generation, "scope": access.scope }),
            )
        }
        Command::List { access, limit } => {
            Outcome::Value(encode(access.service()?.list(limit).map_err(ui_error)?)?)
        }
        Command::History { access, id, limit } => Outcome::Value(encode(
            access.service()?.history(&id, limit).map_err(ui_error)?,
        )?),
        Command::Save { access, input } => Outcome::Value(encode(
            access.service()?.save(&read(&input)?).map_err(ui_error)?,
        )?),
        Command::Bind { access, input } => Outcome::Value(encode(
            access.service()?.bind(&read(&input)?).map_err(ui_error)?,
        )?),
        Command::Answer { access, input } => Outcome::Value(encode(
            access.service()?.answer(&read(&input)?).map_err(ui_error)?,
        )?),
        Command::Context { access, query } => Outcome::Value(encode(
            access
                .service()?
                .context(&read(&query)?)
                .map_err(ui_error)?,
        )?),
        Command::Cached { access, manifest } => Outcome::Value(encode(
            access
                .service()?
                .deliver_cached(&read(&manifest)?)
                .map_err(ui_error)?,
        )?),
        Command::Export {
            access,
            query,
            output,
        } => Outcome::Value(encode(
            access
                .service()?
                .export(&read(&query)?, &output)
                .map_err(ui_error)?,
        )?),
        Command::Cairn {
            project,
            lifecycle,
            request,
            portable,
        } => {
            let result = mneme_desktop::model::direction::cairn::inspect(
                &project,
                lifecycle.as_deref(),
                &read(&request)?,
            )
            .map_err(crate::CliError::Message)?;
            let is_valid = result.valid;
            let value = if portable {
                serde_json::json!({
                    "format": result.format, "version": result.version, "valid": result.valid,
                    "policy_identity": result.policy_identity, "project_identity": result.project_identity,
                    "entries": result.portable, "portable_identity": result.portable_identity,
                    "non_claims": result.non_claims,
                })
            } else {
                encode(result)?
            };
            Outcome::Inspection { value, is_valid }
        }
    })
}

fn ui_error(error: mneme_desktop::model::UiError) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

fn encode(value: impl serde::Serialize) -> Result<serde_json::Value, crate::CliError> {
    serde_json::to_value(value).map_err(|error| crate::CliError::Message(error.to_string()))
}

fn read<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Result<T, crate::CliError> {
    use std::io::Read;
    let file =
        std::fs::File::open(path).map_err(|error| crate::CliError::Message(error.to_string()))?;
    let mut text = String::new();
    file.take(2 * 1024 * 1024 + 1)
        .read_to_string(&mut text)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    if text.len() > 2 * 1024 * 1024 {
        return Err(crate::CliError::Message(
            "direction input exceeds 2 MiB".to_owned(),
        ));
    }
    serde_json::from_str(&text).map_err(|error| crate::CliError::Message(error.to_string()))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ContextArguments {
    contract_version: u32,
    scope: String,
    query: mneme_desktop::model::direction::Query,
}

/// Strict original argument text, including duplicate-field refusal. The
/// session is reloaded and authorizes the scope before the workspace is opened.
pub(crate) fn mcp(
    session_path: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
    raw: &str,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let parameters = crate::agentcmd::member_value_range(raw.as_bytes(), 0, "params")
        .ok_or((-32602, "missing or duplicate params"))?;
    let arguments =
        crate::agentcmd::member_value_range(raw.as_bytes(), parameters.start, "arguments")
            .ok_or((-32602, "missing or duplicate arguments"))?;
    let arguments: ContextArguments = serde_json::from_str(&raw[arguments])
        .map_err(|_| (-32602, "invalid direction context arguments"))?;
    if arguments.contract_version != 1 {
        return Err((-32602, "unsupported direction context contract"));
    }
    let session =
        mneme_api::LocalSession::load(session_path).map_err(|_| (-32603, "session unavailable"))?;
    let scope =
        crate::parse_scope_id(&arguments.scope).map_err(|_| (-32602, "invalid context scope"))?;
    session
        .authorize(&scope)
        .map_err(|_| (-32602, "scope denied"))?;
    let service = mneme_desktop::model::direction::Service::new(
        &session.workspace_root,
        &session.principal,
        scope.clone(),
        cache.clone(),
    );
    let result = service.context(&arguments.query);
    // Session access can change without an engine commit. Recheck the loaded
    // principal, workspace and scope immediately before framing the result.
    let current =
        mneme_api::LocalSession::load(session_path).map_err(|_| (-32603, "session unavailable"))?;
    current
        .authorize(&scope)
        .map_err(|_| (-32602, "scope denied"))?;
    if current.principal != session.principal || current.workspace_root != session.workspace_root {
        return Err((-32602, "session changed during context read"));
    }
    let (document, error) = match result {
        Ok(manifest) => (
            serde_json::to_value(manifest).map_err(|_| (-32603, "cannot encode context"))?,
            false,
        ),
        Err(_) => (
            serde_json::json!({ "format": "mneme.direction-context-error", "version": 1,
            "error": "context unavailable, invalid, or changed; retry with current authorized inputs" }),
            true,
        ),
    };
    let text = serde_json::to_string(&document).map_err(|_| (-32603, "cannot encode context"))?;
    Ok(serde_json::json!({ "content": [{"type":"text", "text":text}], "isError":error }))
}

pub(crate) fn tool() -> serde_json::Value {
    serde_json::json!({ "name":"mneme_direction_context",
        "description":"Version-1 bounded read-only project direction context. Same query/result as mneme direction context and the native application. Exposure never grants authority.",
        "inputSchema": {"type":"object", "additionalProperties":false,
            "properties": {"contract_version":{"const":1}, "scope":{"type":"string"},
                "query":{"$ref":"#/$defs/query"}},
            "required":["contract_version","scope","query"],
            "$defs": {
                "pin":{"type":"object","additionalProperties":false,"properties":{
                    "record":{"type":"string","pattern":"^[0-9a-f]{32}$"},
                    "revision":{"type":"string","pattern":"^[0-9a-f]{32}$"},
                    "digest":{"type":"string","pattern":"^[0-9a-f]{64}$"}},"required":["record","revision","digest"]},
                "native":{"type":"object","additionalProperties":false,"properties":{
                    "owner":{"type":"string","minLength":1,"maxLength":4096},
                    "id":{"type":"string","minLength":1,"maxLength":4096},
                    "revision":{"type":"string","minLength":1,"maxLength":4096},
                    "digest":{"type":"string","minLength":1,"maxLength":4096}},"required":["owner","id","revision","digest"]},
                "subject":{"type":"object","additionalProperties":false,"properties":{
                    "candidate":{"$ref":"#/$defs/native"},"policy":{"$ref":"#/$defs/native"},"verifier":{"$ref":"#/$defs/native"}},
                    "required":["candidate","policy","verifier"]},
                "limits":{"type":"object","additionalProperties":false,"properties":{
                    "items":{"type":"integer","minimum":1,"maximum":128},
                    "bytes":{"type":"integer","minimum":1,"maximum":262144},
                    "visits":{"type":"integer","minimum":1,"maximum":4096}},"required":["items","bytes","visits"]},
                "query":{"type":"object","additionalProperties":false,"properties":{
                    "version":{"const":1},"direction":{"type":"string","pattern":"^[0-9a-f]{32}$"},
                    "direction_revision":{"anyOf":[{"type":"null"},{"type":"string","pattern":"^[0-9a-f]{32}$"}]},
                    "problem":{"type":"string","minLength":1,"maxLength":4096},"at":{"type":"string","format":"date-time"},
                    "handoff_scope":{"type":"string","minLength":1,"maxLength":4096},"policy":{"const":"mneme.direction-context/1"},
                    "limits":{"$ref":"#/$defs/limits"},
                    "exposure":{"type":"array","maxItems":128,"items":{"type":"object","additionalProperties":false,"properties":{
                        "pin":{"$ref":"#/$defs/pin"},"selections":{"type":"integer","minimum":0,"maximum":18446744073709551615u64}},"required":["pin","selections"]}},
                    "current_work":{"anyOf":[{"type":"null"},{"$ref":"#/$defs/native"}]},
                    "requested_subject":{"anyOf":[{"type":"null"},{"$ref":"#/$defs/subject"}]}},
                    "required":["version","direction","problem","at","handoff_scope","policy","limits","exposure"]}
            }} })
}
