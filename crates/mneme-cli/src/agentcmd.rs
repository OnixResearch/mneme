//! CLI adapter for the shared agent API and local stdio MCP.
#![allow(non_trait_imports)] // Octet structural exception: domain-qualified names and macro-only imports are intentional

use std::io::{BufRead, Write};

use std::process::ExitCode;

use mneme_api::{ApiCommand, ApiService, LocalSession, decode_command, error_document};
use mneme_core::encode_document;
use serde_json::json;

use crate::{AgentCmd, CliError, read_input};

/// Execute an agent CLI command.
pub(crate) fn run(command: AgentCmd) -> Result<ExitCode, CliError> {
    match command {
        AgentCmd::Execute { session, input } => {
            let session = LocalSession::load(&session).map_err(api_error)?;
            let service = ApiService::new(session);
            let text = read_input(input.as_deref())?;
            let command = match decode_command(&text) {
                Ok(command) => command,
                Err(error) => {
                    print_value(&error_document(error.code, &error.message))?;
                    return Ok(ExitCode::from(2));
                }
            };
            let response = service.execute(&command);
            print_value(&response.value)?;
            Ok(if response.ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(2)
            })
        }
        AgentCmd::Capabilities { session } => {
            let session = LocalSession::load(&session).map_err(api_error)?;
            let service = ApiService::new(session);
            let response = service.execute(&ApiCommand::Capabilities {
                request_id: "capabilities".to_owned(),
            });
            print_value(&response.value)?;
            Ok(ExitCode::SUCCESS)
        }
        AgentCmd::Mcp { session } => {
            let session = LocalSession::load(&session).map_err(api_error)?;
            mcp_loop(ApiService::new(session))
        }
    }
}

fn print_value(value: &mneme_core::Value) -> Result<(), CliError> {
    let document = encode_document(value);
    let rendered = serde_json::to_string_pretty(&document)
        .map_err(|error| CliError::Message(error.to_string()))?;
    println!("{rendered}");
    Ok(())
}

fn api_error(error: mneme_api::ApiError) -> CliError {
    CliError::Message(error.to_string())
}

fn mcp_loop(service: ApiService) -> Result<ExitCode, CliError> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    for line in stdin.lock().lines() {
        let line = line.map_err(|error| CliError::Message(format!("MCP stdin: {error}")))?;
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
            .map_err(|error| CliError::Message(format!("MCP stdout: {error}")))?;
        output
            .write_all(b"\n")
            .map_err(|error| CliError::Message(format!("MCP stdout: {error}")))?;
        output
            .flush()
            .map_err(|error| CliError::Message(format!("MCP stdout: {error}")))?;
    }
    Ok(ExitCode::SUCCESS)
}

fn handle_message(service: &ApiService, message: &serde_json::Value) -> Option<serde_json::Value> {
    let id = message.get("id").cloned();
    let method = message.get("method").and_then(serde_json::Value::as_str);
    if method == Some("notifications/initialized") || id.is_none() {
        return None;
    }
    let id = id.unwrap_or(serde_json::Value::Null);
    let result = match method {
        Some("initialize") => Ok(json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "mneme", "version": env!("CARGO_PKG_VERSION") }
        })),
        Some("ping") => Ok(json!({})),
        Some("tools/list") => Ok(json!({ "tools": tools() })),
        Some("tools/call") => call_tool(service, message.get("params")),
        Some("shutdown") => Ok(serde_json::Value::Null),
        Some(_) => Err((-32601, "method not found")),
        None => Err((-32600, "invalid JSON-RPC request")),
    };
    Some(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, message)) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message }
        }),
    })
}

fn call_tool(
    service: &ApiService,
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
        .unwrap_or_else(|| json!({}));
    let response = match name {
        "mneme_capabilities" => service.execute(&ApiCommand::Capabilities {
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
            match decode_command(&text) {
                Ok(command) => service.execute(&command),
                Err(error) => {
                    let document = encode_document(&error_document(error.code, &error.message));
                    let text = serde_json::to_string(&document)
                        .map_err(|_| (-32602, "cannot encode result"))?;
                    return Ok(tool_result(&text, true));
                }
            }
        }
        _ => return Ok(tool_error("unknown tool")),
    };
    let document = encode_document(&response.value);
    let text = serde_json::to_string(&document).map_err(|_| (-32602, "cannot encode result"))?;
    Ok(tool_result(&text, !response.ok))
}

fn tool_result(text: &str, is_error: bool) -> serde_json::Value {
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": is_error
    })
}

fn tool_error(message: &str) -> serde_json::Value {
    json!({
        "content": [{ "type": "text", "text": message }],
        "isError": true
    })
}

fn tools() -> Vec<serde_json::Value> {
    vec![
        json!({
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
        json!({
            "name": "mneme_capabilities",
            "description": "List the local Mneme API versions, operations, and modes.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
    ]
}
