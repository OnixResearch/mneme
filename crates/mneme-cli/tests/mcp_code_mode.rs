//! End-to-end stdio MCP tests for default-ON Code Mode progressive discovery (`#87`).
#![allow(unknown_lints, no_unwrap)]
#![allow(clippy::expect_used)]

use std::io::{BufRead, Write};

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
}

struct McpSession {
    child: std::process::Child,
    lines: std::io::Lines<std::io::BufReader<std::process::ChildStdout>>,
}

impl McpSession {
    fn spawn(
        session_path: &std::path::Path,
        extra_args: &[&str],
        env: Option<(&str, &str)>,
    ) -> Self {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"));
        command
            .args(["agent", "mcp", "--session"])
            .arg(session_path)
            .args(extra_args)
            .env_remove("MNEME_MCP_CODE_MODE")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        if let Some((key, value)) = env {
            command.env(key, value);
        }
        let mut child = command.spawn().expect("spawn mneme agent mcp");
        let stdout = child.stdout.take().expect("stdout");
        Self {
            child,
            lines: std::io::BufReader::new(stdout).lines(),
        }
    }

    fn send_json(&mut self, request: &serde_json::Value) -> serde_json::Value {
        let serialized = serde_json::to_string(request).expect("serialize request");
        self.send_raw(&serialized)
    }

    fn send_raw(&mut self, line: &str) -> serde_json::Value {
        {
            let stdin = self.child.stdin.as_mut().expect("stdin");
            writeln!(stdin, "{line}").expect("write request");
            stdin.flush().expect("flush request");
        }
        let reply = self
            .lines
            .next()
            .expect("response line")
            .expect("read response");
        serde_json::from_str(&reply).expect("parse response JSON")
    }

    fn list_tools(&mut self, id: u64) -> serde_json::Value {
        self.send_json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/list",
            "params": {}
        }))
    }

    fn call_tool(
        &mut self,
        id: u64,
        name: &str,
        arguments: serde_json::Value,
    ) -> serde_json::Value {
        self.send_json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": {
                "name": name,
                "arguments": arguments
            }
        }))
    }

    fn finish(mut self) -> bool {
        drop(self.child.stdin.take());
        self.child.wait().expect("wait").success()
    }
}

fn tool_text(response: &serde_json::Value) -> &str {
    response["result"]["content"][0]["text"]
        .as_str()
        .expect("MCP tool text content")
}

fn setup_workspace() -> (
    tempfile::TempDir,
    std::path::PathBuf,
    mneme_core::WorkspaceRevisionId,
) {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("workspace");
    let workspace = mneme_store::Workspace::create(&root, mneme_store::WorkspaceConfig::default())
        .expect("create workspace");
    let head = workspace.current_revision().expect("head");
    drop(workspace);
    let session_path = dir.path().join("session.json");
    write_session(&session_path, &root, &["project:cedar"]);
    (dir, session_path, head)
}

fn write_session(path: &std::path::Path, root: &std::path::Path, scopes: &[&str]) {
    let body = serde_json::json!({
        "principal": "codemode-test-agent",
        "workspace_root": root,
        "scopes": scopes
    });
    std::fs::write(
        path,
        serde_json::to_string_pretty(&body).expect("serialize session"),
    )
    .expect("write session");
}

fn pinned_fixture_records() -> Vec<serde_json::Value> {
    let source = mneme_core::fixtures::source_revision();
    let pinned_source = mneme_core::Reference::Pinned {
        target: source.record_id,
        revision: source.revision_id,
        kind: mneme_core::RecordKind::SourceRevision,
    }
    .to_value();
    mneme_core::fixtures::fixture_batch()
        .into_iter()
        .map(|mut record| {
            if record.kind == mneme_core::RecordKind::Evidence {
                let _ = record
                    .payload
                    .insert(mneme_core::Symbol::from("source"), pinned_source.clone());
            }
            mneme_core::encode_document(&record.to_value())["value"].clone()
        })
        .collect()
}

#[test]
fn default_on_enables_codemode_and_full_catalog_opts_out() {
    let (_dir, session_path, _head) = setup_workspace();

    // Default (no flags, no env) uses Code Mode (2-tool compact surface <= 4 KiB).
    let mut default_mcp = McpSession::spawn(&session_path, &[], None);
    let default_list = default_mcp.list_tools(1);
    let default_tools = default_list["result"]["tools"]
        .as_array()
        .expect("default tools array");
    let default_names: Vec<&str> = default_tools
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert_eq!(
        default_names,
        vec!["mneme_search_tools", "mneme_execute_tool"]
    );
    let default_bytes = serde_json::to_string(&default_list["result"])
        .expect("default bytes")
        .len();
    assert!(
        default_bytes <= 4_096,
        "default tools/list exceeded 4 KiB: {default_bytes} bytes"
    );
    let direct_rejected = default_mcp.call_tool(2, "mneme_capabilities", serde_json::json!({}));
    assert_eq!(direct_rejected["error"]["code"], -32602);
    let caps_via_exec = default_mcp.call_tool(
        3,
        "mneme_execute_tool",
        serde_json::json!({ "tool": "mneme_capabilities" }),
    );
    assert_eq!(caps_via_exec["result"]["isError"], false);
    assert!(default_mcp.finish());

    // Explicit `--full-catalog` restores the full 44-tool catalog and hides Code Mode tools.
    let mut full_mcp = McpSession::spawn(&session_path, &["--full-catalog"], None);
    let list_resp = full_mcp.list_tools(1);
    let tools = list_resp["result"]["tools"]
        .as_array()
        .expect("tools array");
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert_eq!(names.len(), 44);
    assert!(names.contains(&"mneme_capabilities"));
    assert!(names.contains(&"mneme_recall"));
    assert!(names.contains(&"mneme_record"));
    assert!(names.contains(&"mneme_lineage"));
    assert!(names.contains(&"mneme_audit_warrant"));
    assert!(!names.contains(&"mneme_search_tools"));
    assert!(!names.contains(&"mneme_execute_tool"));

    let search_rejected = full_mcp.call_tool(2, "mneme_search_tools", serde_json::json!({}));
    assert_eq!(search_rejected["error"]["code"], -32602);

    let execute_rejected = full_mcp.call_tool(
        3,
        "mneme_execute_tool",
        serde_json::json!({ "tool": "mneme_capabilities" }),
    );
    assert_eq!(execute_rejected["error"]["code"], -32602);

    let caps = full_mcp.call_tool(4, "mneme_capabilities", serde_json::json!({}));
    assert_eq!(caps["result"]["isError"], false);

    assert!(full_mcp.finish());
}

#[test]
fn codemode_flag_and_env_toggle_reduce_tools_list_footprint() {
    let (_dir, session_path, _head) = setup_workspace();

    let mut default_mcp = McpSession::spawn(&session_path, &[], None);
    let default_list = default_mcp.list_tools(1);
    assert!(default_mcp.finish());

    let mut flag_mcp = McpSession::spawn(&session_path, &["--code-mode"], None);
    let flag_list = flag_mcp.list_tools(1);
    assert!(flag_mcp.finish());

    let mut env_on_mcp = McpSession::spawn(&session_path, &[], Some(("MNEME_MCP_CODE_MODE", "1")));
    let env_on_list = env_on_mcp.list_tools(1);
    assert!(env_on_mcp.finish());

    let mut full_flag_mcp = McpSession::spawn(&session_path, &["--full-catalog"], None);
    let full_list = full_flag_mcp.list_tools(1);
    assert!(full_flag_mcp.finish());

    // All documented opt-out env values (`0`, `false`, `no`, `off`) restore full catalog.
    for opt_out in ["0", "false", "no", "off"] {
        let mut env_off_mcp =
            McpSession::spawn(&session_path, &[], Some(("MNEME_MCP_CODE_MODE", opt_out)));
        let env_off_list = env_off_mcp.list_tools(1);
        assert!(env_off_mcp.finish());
        assert_eq!(
            env_off_list["result"], full_list["result"],
            "MNEME_MCP_CODE_MODE={opt_out} should select full catalog"
        );
    }

    // Explicit CLI flags override env var.
    let mut cli_full_over_env = McpSession::spawn(
        &session_path,
        &["--full-catalog"],
        Some(("MNEME_MCP_CODE_MODE", "1")),
    );
    let cli_full_list = cli_full_over_env.list_tools(1);
    assert!(cli_full_over_env.finish());
    assert_eq!(cli_full_list["result"], full_list["result"]);

    let mut cli_code_over_env = McpSession::spawn(
        &session_path,
        &["--code-mode"],
        Some(("MNEME_MCP_CODE_MODE", "0")),
    );
    let cli_code_list = cli_code_over_env.list_tools(1);
    assert!(cli_code_over_env.finish());
    assert_eq!(cli_code_list["result"], default_list["result"]);

    let flag_tools = flag_list["result"]["tools"].as_array().expect("flag tools");
    let flag_names: Vec<&str> = flag_tools
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert_eq!(flag_names, vec!["mneme_search_tools", "mneme_execute_tool"]);
    assert_eq!(default_list["result"], flag_list["result"]);
    assert_eq!(flag_list["result"], env_on_list["result"]);

    let full_bytes = serde_json::to_string(&full_list["result"])
        .expect("full bytes")
        .len();
    let codemode_bytes = serde_json::to_string(&default_list["result"])
        .expect("codemode bytes")
        .len();
    assert!(codemode_bytes <= 4_096);
    assert!(codemode_bytes < full_bytes / 10);

    // Passing conflicting `--code-mode` and `--full-catalog` flags is refused.
    let conflict = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args([
            "agent",
            "mcp",
            "--session",
            session_path.to_str().expect("session utf8"),
            "--code-mode",
            "--full-catalog",
        ])
        .output()
        .expect("run conflicting flags");
    assert!(!conflict.status.success());

    // Invalid env value fails closed at startup.
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(["agent", "mcp", "--session"])
        .arg(&session_path)
        .env("MNEME_MCP_CODE_MODE", "maybe")
        .output()
        .expect("run invalid env");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("MNEME_MCP_CODE_MODE"));
}

#[test]
fn codemode_search_discovers_schemas_filters_and_enforces_bounds() {
    let (_dir, session_path, _head) = setup_workspace();
    let mut mcp = McpSession::spawn(&session_path, &[], None);

    // 1. Keyword discovery returns ranked schema + example.
    let recall_search = mcp.call_tool(
        10,
        "mneme_search_tools",
        serde_json::json!({ "query": "recall", "limit": 3 }),
    );
    assert_eq!(recall_search["result"]["isError"], false);
    let recall_doc: serde_json::Value =
        serde_json::from_str(tool_text(&recall_search)).expect("parse search doc");
    assert_eq!(recall_doc["format"], "mneme.mcp-tool-search");
    assert_eq!(recall_doc["tools"][0]["name"], "mneme_recall");
    assert_eq!(recall_doc["tools"][0]["category"], "memory");
    assert_eq!(recall_doc["tools"][0]["mode"], "read_only");
    assert!(recall_doc["tools"][0]["inputSchema"].is_object());
    assert!(recall_doc["tools"][0]["example_arguments"].is_object());

    // 2. Category + mode filter returns only matching read-only branch tools.
    let branch_search = mcp.call_tool(
        11,
        "mneme_search_tools",
        serde_json::json!({
            "category": "branches",
            "mode": "read_only",
            "include_schema": false,
            "include_example": false
        }),
    );
    assert_eq!(branch_search["result"]["isError"], false);
    let branch_doc: serde_json::Value =
        serde_json::from_str(tool_text(&branch_search)).expect("parse branch doc");
    let branch_names: Vec<&str> = branch_doc["tools"]
        .as_array()
        .expect("branch tools")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(branch_names, vec!["mneme_branch_list", "mneme_branch_diff"]);
    assert!(branch_doc["tools"][0].get("inputSchema").is_none());
    assert!(branch_doc["tools"][0].get("example_arguments").is_none());

    // 3. Exact tool_names lookup.
    let exact = mcp.call_tool(
        12,
        "mneme_search_tools",
        serde_json::json!({ "tool_names": ["mneme_record", "mneme_proposal_inspect"] }),
    );
    assert_eq!(exact["result"]["isError"], false);
    let exact_doc: serde_json::Value =
        serde_json::from_str(tool_text(&exact)).expect("parse exact doc");
    assert_eq!(exact_doc["returned"], 2);

    // 4. Omitted arguments returns bounded default slice (8) and sets truncated=true.
    let browse = mcp.send_json(&serde_json::json!({
        "jsonrpc": "2.0",
        "id": 13,
        "method": "tools/call",
        "params": { "name": "mneme_search_tools" }
    }));
    assert_eq!(browse["result"]["isError"], false);
    let browse_doc: serde_json::Value =
        serde_json::from_str(tool_text(&browse)).expect("parse browse doc");
    assert_eq!(browse_doc["returned"], 8);
    assert_eq!(browse_doc["truncated"], true);

    // 5. Invalid search arguments return structured tool errors.
    let bad_limit = mcp.call_tool(14, "mneme_search_tools", serde_json::json!({ "limit": 99 }));
    assert_eq!(bad_limit["result"]["isError"], true);

    let bad_field = mcp.call_tool(
        15,
        "mneme_search_tools",
        serde_json::json!({ "exec": "uname -a" }),
    );
    assert_eq!(bad_field["result"]["isError"], true);

    assert!(mcp.finish());
}

#[test]
fn codemode_execute_dispatches_readonly_proposal_stateful_and_enforces_scope() {
    let (dir, session_path, head) = setup_workspace();
    let root = dir.path().join("workspace");
    let mut mcp = McpSession::spawn(&session_path, &[], None);

    // 1. Read-only capabilities (with omitted arguments).
    let caps = mcp.call_tool(
        20,
        "mneme_execute_tool",
        serde_json::json!({ "tool": "mneme_capabilities" }),
    );
    assert_eq!(caps["result"]["isError"], false, "{caps}");
    let caps_doc = mneme_core::decode_document(tool_text(&caps)).expect("decode capabilities");
    assert!(caps_doc.as_dictionary().is_some());

    // 2. Explicit proposal recording via mneme_record (never auto-accepts).
    let record_resp = mcp.call_tool(
        21,
        "mneme_execute_tool",
        serde_json::json!({
            "tool": "mneme_record",
            "arguments": {
                "contract_version": 1,
                "request_id": "cm-record-1",
                "scope": scope().to_string(),
                "base_revision": head.to_hex(),
                "idempotency_key": "cm-record-key-1",
                "records": pinned_fixture_records(),
                "sources": [{
                    "bytes": mneme_core::encode_document(&mneme_core::Value::bytes(
                        mneme_core::fixtures::SOURCE_TEXT.as_bytes().to_vec(),
                    ))["value"],
                    "media_type": "text/asciidoc"
                }]
            }
        }),
    );
    assert_eq!(record_resp["result"]["isError"], false, "{record_resp}");

    // 3. Verify recorded assertion remains a proposal (not implicitly accepted).
    let assertion_id = mneme_core::fixtures::proposed_assertion()
        .record_id
        .to_hex();
    let inspect_resp = mcp.call_tool(
        22,
        "mneme_execute_tool",
        serde_json::json!({
            "tool": "mneme_proposal_inspect",
            "arguments": {
                "contract_version": 1,
                "request_id": "cm-inspect-1",
                "scope": scope().to_string(),
                "assertion": assertion_id
            }
        }),
    );
    assert_eq!(inspect_resp["result"]["isError"], false, "{inspect_resp}");
    assert!(tool_text(&inspect_resp).contains("proposed"));

    // 4. Read-only recall over recorded scope.
    let recall_resp = mcp.call_tool(
        23,
        "mneme_execute_tool",
        serde_json::json!({
            "tool": "mneme_recall",
            "arguments": {
                "contract_version": 1,
                "request_id": "cm-recall-1",
                "scope": scope().to_string(),
                "query": "cedar",
                "at": "2026-06-01T00:00:00Z"
            }
        }),
    );
    assert_eq!(recall_resp["result"]["isError"], false, "{recall_resp}");

    // 5. Generic tagged-JSON ApiCommand via mneme_command.
    let cmd_doc = mneme_core::encode_document(&mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("format"),
            mneme_core::Value::string("mneme.agent-command"),
        ),
        (
            mneme_core::Symbol::from("version"),
            mneme_core::Value::integer(1),
        ),
        (
            mneme_core::Symbol::from("request-id"),
            mneme_core::Value::string("cm-cmd-1"),
        ),
        (
            mneme_core::Symbol::from("operation"),
            mneme_core::Value::symbol("capabilities"),
        ),
        (
            mneme_core::Symbol::from("payload"),
            mneme_core::Value::symbol_dictionary([]),
        ),
    ]));
    let cmd_resp = mcp.call_tool(
        24,
        "mneme_execute_tool",
        serde_json::json!({
            "tool": "mneme_command",
            "arguments": { "document": cmd_doc }
        }),
    );
    assert_eq!(cmd_resp["result"]["isError"], false, "{cmd_resp}");

    // 6. Stateful Datalog REPL persists across execute calls.
    let repl_open = mcp.call_tool(
        25,
        "mneme_execute_tool",
        serde_json::json!({
            "tool": "mneme_datalog_repl",
            "arguments": {
                "contract_version": 1,
                "request_id": "cm-repl-open",
                "scope": scope().to_string(),
                "action": "open"
            }
        }),
    );
    assert_eq!(repl_open["result"]["isError"], false, "{repl_open}");
    let open_json: serde_json::Value =
        serde_json::from_str(tool_text(&repl_open)).expect("repl open json");
    let repl_session_id = open_json["sessionId"]
        .as_str()
        .expect("sessionId")
        .to_owned();
    let repl_close = mcp.call_tool(
        26,
        "mneme_execute_tool",
        serde_json::json!({
            "tool": "mneme_datalog_repl",
            "arguments": {
                "contract_version": 1,
                "request_id": "cm-repl-close",
                "scope": scope().to_string(),
                "action": "close",
                "session_id": repl_session_id
            }
        }),
    );
    assert_eq!(repl_close["result"]["isError"], false, "{repl_close}");

    // 7. Unauthorized scope is refused immediately.
    let denied = mcp.call_tool(
        27,
        "mneme_execute_tool",
        serde_json::json!({
            "tool": "mneme_recall",
            "arguments": {
                "contract_version": 1,
                "request_id": "cm-denied-1",
                "scope": "project:secret",
                "query": "cedar",
                "at": "2026-06-01T00:00:00Z"
            }
        }),
    );
    assert_eq!(denied["result"]["isError"], true, "{denied}");

    // 8. Live session revocation takes effect on the very next call without restart.
    write_session(&session_path, &root, &[]);
    let revoked = mcp.call_tool(
        28,
        "mneme_execute_tool",
        serde_json::json!({
            "tool": "mneme_recall",
            "arguments": {
                "contract_version": 1,
                "request_id": "cm-revoked-1",
                "scope": scope().to_string(),
                "query": "cedar",
                "at": "2026-06-01T00:00:00Z"
            }
        }),
    );
    assert_eq!(revoked["result"]["isError"], true, "{revoked}");

    assert!(mcp.finish());
}

#[test]
fn codemode_rejects_unknown_forbidden_meta_and_malformed_calls() {
    let (_dir, session_path, _head) = setup_workspace();
    let mut mcp = McpSession::spawn(&session_path, &[], None);

    // 1. Direct call to underlying tool outside advertised 2-tool surface is rejected.
    let direct_denied = mcp.call_tool(30, "mneme_capabilities", serde_json::json!({}));
    assert_eq!(direct_denied["error"]["code"], -32602);

    // 2. Shell / arbitrary code / unknown target tools are rejected.
    for (idx, forbidden) in ["bash", "sh", "eval", "exec", "mneme_shell", "mneme_unknown"]
        .iter()
        .enumerate()
    {
        let id = 31 + u64::try_from(idx).expect("idx");
        let resp = mcp.call_tool(
            id,
            "mneme_execute_tool",
            serde_json::json!({ "tool": forbidden, "arguments": { "cmd": "id" } }),
        );
        assert_eq!(
            resp["error"]["code"], -32602,
            "expected refusal for {forbidden}: {resp}"
        );
    }

    // 3. Recursive meta-tool invocation is rejected.
    let rec_search = mcp.call_tool(
        40,
        "mneme_execute_tool",
        serde_json::json!({ "tool": "mneme_search_tools", "arguments": {} }),
    );
    assert_eq!(rec_search["error"]["code"], -32602);

    let rec_exec = mcp.call_tool(
        41,
        "mneme_execute_tool",
        serde_json::json!({ "tool": "mneme_execute_tool", "arguments": { "tool": "mneme_capabilities" } }),
    );
    assert_eq!(rec_exec["error"]["code"], -32602);

    // 4. Extra wrapper keys (e.g. arbitrary code field) are rejected.
    let extra_wrapper = mcp.call_tool(
        42,
        "mneme_execute_tool",
        serde_json::json!({ "tool": "mneme_capabilities", "code": "process.exit(1)" }),
    );
    assert_eq!(extra_wrapper["error"]["code"], -32602);

    // 5. Non-object inner arguments are rejected.
    let non_obj_args = mcp.call_tool(
        43,
        "mneme_execute_tool",
        serde_json::json!({ "tool": "mneme_recall", "arguments": "ls -la" }),
    );
    assert_eq!(non_obj_args["error"]["code"], -32602);

    // 6. Duplicate outer wrapper keys are rejected.
    let dup_outer = mcp.send_raw(
        r#"{"jsonrpc":"2.0","id":44,"method":"tools/call","params":{"name":"mneme_execute_tool","arguments":{"tool":"mneme_capabilities","tool":"mneme_recall"}}}"#,
    );
    assert_eq!(dup_outer["error"]["code"], -32602);

    // 7. Duplicate inner argument keys are rejected fail-closed.
    let dup_inner = mcp.send_raw(
        r#"{"jsonrpc":"2.0","id":45,"method":"tools/call","params":{"name":"mneme_execute_tool","arguments":{"tool":"mneme_recall","arguments":{"contract_version":1,"contract_version":1,"request_id":"r1","scope":"project:cedar","query":"x","at":"2026-06-01T00:00:00Z"}}}}"#,
    );
    assert_eq!(dup_inner["result"]["isError"], true);

    // 8. Missing required arguments / wrong types / unknown target properties are rejected.
    let missing_req = mcp.call_tool(
        46,
        "mneme_execute_tool",
        serde_json::json!({
            "tool": "mneme_recall",
            "arguments": { "contract_version": 1, "request_id": "r2", "scope": "project:cedar" }
        }),
    );
    assert_eq!(missing_req["result"]["isError"], true);

    let wrong_type = mcp.call_tool(
        47,
        "mneme_execute_tool",
        serde_json::json!({
            "tool": "mneme_recall",
            "arguments": {
                "contract_version": 1,
                "request_id": "r3",
                "scope": "project:cedar",
                "query": 42,
                "at": "2026-06-01T00:00:00Z"
            }
        }),
    );
    assert_eq!(wrong_type["result"]["isError"], true);

    let stray_cap_arg = mcp.call_tool(
        48,
        "mneme_execute_tool",
        serde_json::json!({
            "tool": "mneme_capabilities",
            "arguments": { "unexpected": true }
        }),
    );
    assert_eq!(stray_cap_arg["result"]["isError"], true);

    assert!(mcp.finish());
}
