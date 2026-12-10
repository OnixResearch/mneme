//! Real child-process CLI/MCP parity over the shared application boundary.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::io::Write;

#[test]
fn direction_context_cli_mcp_and_application_are_semantically_equivalent_and_read_only() {
    let temp = tempfile::tempdir().expect("temporary context workspace");
    let root = temp.path().join("vault");
    let workspace = mneme_store::Workspace::create(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_000),
            )),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("create workspace");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");
    let service = mneme_desktop::model::direction::Service::new(
        &root,
        "local-operator",
        scope,
        mneme_store::SharedRecordCache::new(),
    );
    let (base, generation) = service.metadata().expect("metadata");
    let id = mneme_core::RecordId::from_bytes([0xe0; 16]).to_hex();
    let receipt = service
        .save(&mneme_desktop::model::direction::Edit {
            id: id.clone(),
            expected: None,
            base,
            generation,
            operation_key: "context-parity".to_owned(),
            profile: mneme_notes::direction::Profile {
                version: 1,
                objective: "Resume the bounded cedar investigation".to_owned(),
                interpretation: "No external action has run".to_owned(),
                change_reason: "Initial direction".to_owned(),
                references: Vec::new(),
                questions: Vec::new(),
                delegation: None,
            },
        })
        .expect("direction");
    let query = mneme_desktop::model::direction::Query::new(
        id,
        "cedar investigation".to_owned(),
        "2026-11-17T00:00:00Z".to_owned(),
        "campaign:cedar/task:one".to_owned(),
    );
    let query_path = temp.path().join("query.json");
    std::fs::write(
        &query_path,
        serde_json::to_vec(&query).expect("query bytes"),
    )
    .expect("query file");
    let direct = service.context(&query).expect("application query");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(["direction", "context"])
        .arg(&root)
        .args(["--scope", "project:cedar"])
        .arg(&query_path)
        .output()
        .expect("CLI");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let cli: mneme_desktop::model::direction::Manifest =
        serde_json::from_slice(&output.stdout).expect("CLI manifest");
    assert_eq!(direct.semantic_identity, cli.semantic_identity);
    assert_eq!(direct.selected.items, cli.selected.items);
    assert_eq!(direct.selected.coverage, cli.selected.coverage);
    let session = temp.path().join("session.json");
    std::fs::write(&session, serde_json::to_vec(&serde_json::json!({"principal":"context-agent","workspace_root":root,"scopes":["project:cedar"]})).expect("session JSON")).expect("session");
    let mut invalid_query = serde_json::to_value(&query).expect("query");
    invalid_query
        .as_object_mut()
        .expect("query object")
        .insert("waive_approval".to_owned(), serde_json::json!(true));
    let frames = rpc(
        &session,
        &[
            serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"direction-fixture","version":"1"}}}),
            serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}),
            serde_json::json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"mneme_direction_context","arguments":{"contract_version":1,"scope":"project:cedar","query":query}}}),
            serde_json::json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"mneme_direction_context","arguments":{"contract_version":1,"scope":"project:birch","query":query}}}),
            serde_json::json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"mneme_direction_context","arguments":{"contract_version":1,"scope":"project:cedar","query":invalid_query}}}),
        ],
    )
    .expect("MCP exchange");
    let tools = frames
        .iter()
        .find(|frame| frame["id"] == 2)
        .expect("tools list");
    assert!(
        tools["result"]["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .any(|tool| tool["name"] == "mneme_direction_context")
    );
    let frame = frames
        .iter()
        .find(|frame| frame["id"] == 3)
        .expect("context frame");
    assert_eq!(frame["result"]["isError"], false);
    let mcp: mneme_desktop::model::direction::Manifest = serde_json::from_str(
        frame["result"]["content"][0]["text"]
            .as_str()
            .expect("MCP context text"),
    )
    .expect("MCP manifest");
    assert_eq!(direct.semantic_identity, mcp.semantic_identity);
    assert_eq!(direct.selected.items, mcp.selected.items);
    assert_eq!(direct.selected.coverage, mcp.selected.coverage);
    for id in [4, 5] {
        let frame = frames
            .iter()
            .find(|frame| frame["id"] == id)
            .expect("refusal frame");
        assert_eq!(frame["error"]["code"], -32602);
        assert!(
            !frame
                .to_string()
                .contains("Resume the bounded cedar investigation")
        );
    }
    assert_eq!(
        workspace
            .current_revision()
            .expect("current revision")
            .to_hex(),
        receipt.workspace
    );
    let destination = temp.path().join("context.json");
    let exported = service
        .export(&query, &destination)
        .expect("current export");
    assert_eq!(exported.semantic_identity, direct.semantic_identity);
    assert!(
        service.export(&query, &destination).is_err(),
        "export overwrote an existing local file"
    );
    let unchanged = std::fs::read(&destination).expect("retained export");
    assert_eq!(
        serde_json::from_slice::<mneme_desktop::model::direction::Manifest>(&unchanged)
            .expect("manifest")
            .semantic_identity,
        direct.semantic_identity
    );
}

/// Run one MCP session over stdio and return every JSON-RPC frame it wrote.
fn rpc(
    session: &std::path::Path,
    requests: &[serde_json::Value],
) -> Result<Vec<serde_json::Value>, String> {
    let failed = |error: std::io::Error| error.to_string();
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(["agent", "mcp", "--full-catalog", "--session"])
        .arg(session)
        .env_remove("MNEME_MCP_CODE_MODE")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(failed)?;
    let mut stdin = child.stdin.take().ok_or("MCP stdin")?;
    for request in requests {
        writeln!(stdin, "{request}").map_err(failed)?;
    }
    drop(stdin);
    let output = child.wait_with_output().map_err(failed)?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    String::from_utf8(output.stdout)
        .map_err(|error| error.to_string())?
        .lines()
        .map(|line| serde_json::from_str(line).map_err(|error| error.to_string()))
        .collect()
}
