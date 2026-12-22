//! Read-only federated Vault Atlas exploration MCP tools.
//!
//! Exposes `mneme_explore_atlas`, `mneme_explore_resonance`,
//! `mneme_explore_sparks`, and `mneme_explore_counterfactual` through
//! `mneme agent mcp` (both Code Mode progressive discovery and Full Catalog),
//! strictly read-only and respecting the active `LocalSession` workspace root.

use std::path::PathBuf;

use super::super::codemode::{ToolCategory, ToolMeta, ToolMode};

pub(crate) const TOOL_ATLAS: &str = "mneme_explore_atlas";
pub(crate) const TOOL_RESONANCE: &str = "mneme_explore_resonance";
pub(crate) const TOOL_SPARKS: &str = "mneme_explore_sparks";
pub(crate) const TOOL_COUNTERFACTUAL: &str = "mneme_explore_counterfactual";

pub(crate) fn is_tool(name: &str) -> bool {
    matches!(
        name,
        TOOL_ATLAS | TOOL_RESONANCE | TOOL_SPARKS | TOOL_COUNTERFACTUAL
    )
}

pub(crate) fn tool_meta(name: &str) -> Option<ToolMeta> {
    match name {
        TOOL_ATLAS => Some(ToolMeta {
            category: ToolCategory::Workspace,
            mode: ToolMode::ReadOnly,
            summary: "Summarize all configured vaults in the Vault Atlas strictly read-only.",
        }),
        TOOL_RESONANCE => Some(ToolMeta {
            category: ToolCategory::Memory,
            mode: ToolMode::ReadOnly,
            summary: "Discover cross-vault resonances for a query across all Vault Atlas peers.",
        }),
        TOOL_SPARKS => Some(ToolMeta {
            category: ToolCategory::Epistemic,
            mode: ToolMode::ReadOnly,
            summary: "Discover diverse cross-vault, Swanson ABC, tension-bridge, and Platonic sparks.",
        }),
        TOOL_COUNTERFACTUAL => Some(ToolMeta {
            category: ToolCategory::Reasoning,
            mode: ToolMode::ReadOnly,
            summary: "Simulate retracting an assertion or evidence via non-mutating Hansson kernel contraction.",
        }),
        _ => None,
    }
}

pub(crate) fn tools() -> Vec<serde_json::Value> {
    vec![
        serde_json::json!({
            "name": TOOL_ATLAS,
            "description": "Summarize all configured vaults in the Mneme Vault Atlas strictly read-only.",
            "inputSchema": {
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "atlas": { "type": "string", "description": "Optional explicit Vault Atlas JSON path (defaults to ~/.config/mneme/vaults.json)." }
                }
            }
        }),
        serde_json::json!({
            "name": TOOL_RESONANCE,
            "description": "Discover cross-vault resonances for a free-text query across all Vault Atlas peer vaults strictly read-only.",
            "inputSchema": {
                "type": "object",
                "additionalProperties": false,
                "required": ["query"],
                "properties": {
                    "query": { "type": "string", "minLength": 2, "description": "Free-text query to resonate across configured vaults." },
                    "atlas": { "type": "string", "description": "Optional explicit Vault Atlas JSON path." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 32, "default": 8 }
                }
            }
        }),
        serde_json::json!({
            "name": TOOL_SPARKS,
            "description": "Scan the session vault and Vault Atlas peers for diverse net-new sparks (cross-vault identifiers, rare terms, Swanson ABC 2-hop bridges, tension bridges, and optional Platonic code sparks) strictly read-only.",
            "inputSchema": {
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "atlas": { "type": "string", "description": "Optional explicit Vault Atlas JSON path." },
                    "code_vault": { "type": "string", "description": "Optional code-graph vault path to merge Platonic bug-contagion and theory<->code sparks." },
                    "scope": { "type": "string", "description": "Optional scope filter (<class>:<local>)." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 32, "default": 8 },
                    "max_per_key": { "type": "integer", "minimum": 1, "maximum": 8, "default": 2 },
                    "max_per_kind": { "type": "integer", "minimum": 0, "maximum": 32, "default": 0 },
                    "include_seen": { "type": "boolean", "default": true }
                }
            }
        }),
        serde_json::json!({
            "name": TOOL_COUNTERFACTUAL,
            "description": "Simulate retracting an assertion via non-mutating Hansson kernel contraction strictly read-only.",
            "inputSchema": {
                "type": "object",
                "additionalProperties": false,
                "required": ["scope", "record_id"],
                "properties": {
                    "scope": { "type": "string", "description": "Authorized scope (<class>:<local>) for counterfactual contraction." },
                    "record_id": { "type": "string", "description": "Canonical 32-hex RecordId of the assertion to hypothetically retract." },
                    "at": { "type": "string", "description": "Optional RFC 3339 evaluation timestamp." }
                }
            }
        }),
    ]
}

fn opt_str(obj: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<String> {
    obj.get(key)
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
}

fn opt_u32(obj: &serde_json::Map<String, serde_json::Value>, key: &str, default: u32) -> u32 {
    obj.get(key)
        .and_then(serde_json::Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(default)
}

fn opt_bool(obj: &serde_json::Map<String, serde_json::Value>, key: &str, default: bool) -> bool {
    obj.get(key)
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(default)
}

fn execute(
    session_path: &std::path::Path,
    name: &str,
    obj: &serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let local_session = mneme_api::LocalSession::load(session_path)?;
    let root = local_session.workspace_root.clone();
    let atlas = opt_str(obj, "atlas").map(PathBuf::from);
    let result = match name {
        TOOL_ATLAS => {
            mneme_cli::explorecmd::atlas::run_atlas(mneme_cli::explorecmd::atlas::AtlasArgs {
                atlas,
                vaults: Vec::new(),
            })
        }
        TOOL_RESONANCE => {
            let query = opt_str(obj, "query")
                .ok_or_else(|| mneme_api::ApiError::invalid("query must be a non-empty string"))?;
            mneme_cli::explorecmd::resonance::run_resonance(
                mneme_cli::explorecmd::resonance::ResonanceArgs {
                    root: Some(root),
                    document: None,
                    query: Some(query),
                    scope: None,
                    atlas,
                    vaults: Vec::new(),
                    limit: opt_u32(obj, "limit", 8).clamp(1, 32),
                },
            )
        }
        TOOL_SPARKS => mneme_cli::explorecmd::sparks::run_sparks(
            mneme_cli::explorecmd::sparks::SparksCommand::Scan(
                mneme_cli::explorecmd::sparks::SparksScanArgs {
                    root,
                    scope: opt_str(obj, "scope"),
                    atlas,
                    vaults: Vec::new(),
                    limit: opt_u32(obj, "limit", 8).clamp(1, 32),
                    max_per_key: opt_u32(obj, "max_per_key", 2).clamp(1, 8),
                    max_per_kind: opt_u32(obj, "max_per_kind", 0),
                    code_vault: opt_str(obj, "code_vault").map(PathBuf::from),
                    state_file: None,
                    inbox_adoc: None,
                    include_seen: opt_bool(obj, "include_seen", true),
                    record_seen: false,
                    at: None,
                },
            ),
        ),
        TOOL_COUNTERFACTUAL => {
            let scope = opt_str(obj, "scope")
                .ok_or_else(|| mneme_api::ApiError::invalid("scope must be a non-empty string"))?;
            let parsed_scope = crate::parse_scope_id(&scope)
                .map_err(|err| mneme_api::ApiError::invalid(err.to_string()))?;
            local_session.authorize(&parsed_scope)?;
            let record_id = opt_str(obj, "record_id").ok_or_else(|| {
                mneme_api::ApiError::invalid("record_id must be a non-empty 32-hex string")
            })?;
            mneme_cli::explorecmd::counterfactual::compute_counterfactual(
                &mneme_cli::explorecmd::counterfactual::CounterfactualArgs {
                    root,
                    scope,
                    assume_false: record_id,
                    at: opt_str(obj, "at"),
                    max_ancestry_nodes: None,
                },
            )
            .map_err(mneme_cli::explorecmd::ExploreError::Message)
        }
        _ => {
            return Err(mneme_api::ApiError::invalid("unknown explore MCP tool"));
        }
    };
    result.map_err(|err| mneme_api::ApiError::invalid(err.to_string()))
}

pub(crate) fn call(
    server: &super::super::Server<'_>,
    request: super::super::ToolCall<'_>,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let Some(text) = super::raw_arguments(request.raw) else {
        return super::super::structured_tool_error(
            mneme_api::ApiError::invalid("explore arguments must be one unambiguous JSON object"),
            server.diagnostics,
        );
    };
    let parsed: serde_json::Value = match serde_json::from_str::<super::UniqueJson>(text) {
        Ok(super::UniqueJson(val)) => val,
        Err(_) => {
            return super::super::structured_tool_error(
                mneme_api::ApiError::invalid("explore arguments must be valid JSON"),
                server.diagnostics,
            );
        }
    };
    let Some(obj) = parsed.as_object() else {
        return super::super::structured_tool_error(
            mneme_api::ApiError::invalid("explore arguments must be a JSON object"),
            server.diagnostics,
        );
    };
    match execute(server.session, request.name, obj) {
        Ok(payload) => serde_json::to_string(&payload)
            .map(|out| super::super::tool_result(&out, false))
            .map_err(|_| (super::super::INTERNAL_ERROR, "cannot encode explore result")),
        Err(error) => super::super::structured_tool_error(error, server.diagnostics),
    }
}
