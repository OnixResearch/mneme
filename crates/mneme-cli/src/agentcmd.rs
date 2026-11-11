//! CLI adapter for the shared agent API and local stdio MCP.

use std::io::{BufRead, Write};

/// Execute an agent CLI command.
pub(crate) fn run(command: crate::AgentCmd) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        crate::AgentCmd::Execute { session, input } => {
            let session = mneme_api::LocalSession::load(&session).map_err(api_error)?;
            let service = mneme_api::ApiService::new(session);
            let text = crate::read_input(input.as_deref())?;
            let command = match mneme_api::decode(&text) {
                Ok(command) => command,
                Err(error) => {
                    print_value(&mneme_api::error_document(error.code, &error.message))?;
                    return Ok(std::process::ExitCode::from(2));
                }
            };
            let response = service.execute(&command);
            print_value(&response.value)?;
            Ok(if response.ok {
                std::process::ExitCode::SUCCESS
            } else {
                std::process::ExitCode::from(2)
            })
        }
        crate::AgentCmd::Capabilities { session } => {
            let session = mneme_api::LocalSession::load(&session).map_err(api_error)?;
            let service = mneme_api::ApiService::new(session);
            let response = service.execute(&mneme_api::ApiCommand::Capabilities {
                request_id: "capabilities".to_owned(),
            });
            print_value(&response.value)?;
            Ok(std::process::ExitCode::SUCCESS)
        }
        crate::AgentCmd::Mcp { session } => {
            let session = mneme_api::LocalSession::load(&session).map_err(api_error)?;
            mcp_loop(mneme_api::ApiService::new(session))
        }
    }
}

fn print_value(value: &mneme_core::Value) -> Result<(), crate::CliError> {
    let document = mneme_core::encode_document(value);
    let rendered = serde_json::to_string_pretty(&document)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    println!("{rendered}");
    Ok(())
}

fn api_error(error: mneme_api::ApiError) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

fn mcp_loop(service: mneme_api::ApiService) -> Result<std::process::ExitCode, crate::CliError> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    for line in stdin.lock().lines() {
        let line = line.map_err(|error| crate::CliError::Message(format!("MCP stdin: {error}")))?;
        if line.trim().is_empty() {
            continue;
        }
        let message: serde_json::Value = match serde_json::from_str(&line) {
            Ok(message) => message,
            Err(error) => {
                eprintln!("MCP: invalid JSON: {error}");
                continue;
            }
        };
        let Some(response) = handle_message(&service, &message) else {
            continue;
        };
        serde_json::to_writer(&mut output, &response)
            .map_err(|error| crate::CliError::Message(format!("MCP stdout: {error}")))?;
        output
            .write_all(b"\n")
            .map_err(|error| crate::CliError::Message(format!("MCP stdout: {error}")))?;
        output
            .flush()
            .map_err(|error| crate::CliError::Message(format!("MCP stdout: {error}")))?;
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn handle_message(
    service: &mneme_api::ApiService,
    message: &serde_json::Value,
) -> Option<serde_json::Value> {
    let id = message.get("id").cloned();
    let method = message.get("method").and_then(serde_json::Value::as_str);
    if method == Some("notifications/initialized") || id.is_none() {
        return None;
    }
    let id = id.unwrap_or(serde_json::Value::Null);
    let result = match method {
        Some("initialize") => Ok(serde_json::json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "mneme", "version": env!("CARGO_PKG_VERSION") }
        })),
        Some("ping") => Ok(serde_json::json!({})),
        Some("tools/list") => Ok(serde_json::json!({ "tools": tools() })),
        Some("tools/call") => call_tool(service, message.get("params")),
        Some("shutdown") => Ok(serde_json::Value::Null),
        Some(_) => Err((-32601, "method not found")),
        None => Err((-32600, "invalid JSON-RPC request")),
    };
    Some(match result {
        Ok(result) => serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, message)) => serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message }
        }),
    })
}

fn call_tool(
    service: &mneme_api::ApiService,
    params: Option<&serde_json::Value>,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let Some(params) = params else {
        return Err((-32602, "missing params"));
    };
    let Some(name) = params.get("name").and_then(serde_json::Value::as_str) else {
        return Err((-32602, "missing tool name"));
    };
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let response = match name {
        "mneme_capabilities" => service.execute(&mneme_api::ApiCommand::Capabilities {
            request_id: "mcp-capabilities".to_owned(),
        }),
        "mneme_command" => {
            let Some(document) = arguments.get("document") else {
                return Ok(tool_error("missing document argument"));
            };
            let text = match document {
                serde_json::Value::String(text) => text.clone(),
                _ => serde_json::to_string(document).map_err(|_| (-32602, "invalid document"))?,
            };
            match mneme_api::decode(&text) {
                Ok(command) => service.execute(&command),
                Err(error) => {
                    let document = mneme_core::encode_document(&mneme_api::error_document(
                        error.code,
                        &error.message,
                    ));
                    let text = serde_json::to_string(&document)
                        .map_err(|_| (-32602, "cannot encode result"))?;
                    return Ok(tool_result(&text, true));
                }
            }
        }
        _ => return Ok(tool_error("unknown tool")),
    };
    let document = mneme_core::encode_document(&response.value);
    let text = serde_json::to_string(&document).map_err(|_| (-32602, "cannot encode result"))?;
    Ok(tool_result(&text, !response.ok))
}

fn tool_result(text: &str, is_error: bool) -> serde_json::Value {
    serde_json::json!({
        "content": [{ "type": "text", "text": text }],
        "isError": is_error
    })
}

fn tool_error(message: &str) -> serde_json::Value {
    serde_json::json!({
        "content": [{ "type": "text", "text": message }],
        "isError": true
    })
}

fn tools() -> Vec<serde_json::Value> {
    vec![
        serde_json::json!({
            "name": "mneme_command",
            "description": "Execute one versioned tagged-JSON Mneme agent command.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "document": {
                        "type": "object",
                        "description": "A mneme.agent-command tagged JSON document."
                    }
                },
                "required": ["document"]
            }
        }),
        serde_json::json!({
            "name": "mneme_capabilities",
            "description": "List the local Mneme API versions, operations, and modes.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
    ]
}
