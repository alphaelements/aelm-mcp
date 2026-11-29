//! DDN-004-002 / DDN-004-003: the `export_drilldown` MCP tool returns the
//! per-level SVGs, the level hierarchy and the diagnostics, and agrees with
//! `aelm export-drilldown` on the same input.

#![allow(clippy::unwrap_used, clippy::expect_used, reason = "test code")]

use std::path::{Path, PathBuf};
use std::process::Command;

use aelm_mcp::cli_runner::AelmCli;
use aelm_mcp::server::AelmMcpServer;
use rmcp::model::CallToolRequestParams;
use rmcp::{ClientHandler, ServiceExt};
use serde_json::Value;

fn aelm_bin() -> PathBuf {
    if let Ok(p) = std::env::var("AELM_TEST_BIN") {
        return PathBuf::from(p);
    }
    if let Ok(dir) = std::env::var("CARGO_TARGET_DIR") {
        let candidate = PathBuf::from(dir).join("debug/aelm");
        if candidate.exists() {
            return candidate;
        }
    }
    let parent_config = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.cargo/config.toml");
    if let Ok(content) = std::fs::read_to_string(&parent_config) {
        for line in content.lines() {
            if let Some(val) = line.strip_prefix("target-dir") {
                let val = val.trim().trim_start_matches('=').trim().trim_matches('"');
                let candidate = PathBuf::from(val).join("debug/aelm");
                if candidate.exists() {
                    return candidate;
                }
            }
        }
    }
    PathBuf::from("aelm")
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ddn")
        .join(name)
}

#[derive(Debug, Clone, Default)]
struct DummyClient;

impl ClientHandler for DummyClient {
    fn get_info(&self) -> rmcp::model::ClientInfo {
        rmcp::model::ClientInfo::default()
    }
}

async fn setup() -> rmcp::service::RunningService<rmcp::RoleClient, DummyClient> {
    let (server_transport, client_transport) = tokio::io::duplex(1 << 20);
    let server = AelmMcpServer::new(AelmCli::new(aelm_bin(), vec![], None));
    tokio::spawn(async move {
        server
            .serve(server_transport)
            .await
            .expect("serve")
            .waiting()
            .await
            .expect("waiting");
    });
    DummyClient.serve(client_transport).await.expect("client")
}

fn text(result: &rmcp::model::CallToolResult) -> String {
    result
        .content
        .iter()
        .filter_map(|c| c.raw.as_text().map(|t| t.text.clone()))
        .collect::<Vec<_>>()
        .join("\n")
}

async fn call(
    client: &rmcp::service::RunningService<rmcp::RoleClient, DummyClient>,
    args: Value,
) -> Result<rmcp::model::CallToolResult, rmcp::ServiceError> {
    client
        .call_tool(
            CallToolRequestParams::new("export_drilldown")
                .with_arguments(args.as_object().unwrap().clone()),
        )
        .await
}

fn cli_json(input: &Path, out_dir: &Path) -> Value {
    let out = Command::new(aelm_bin())
        .arg("export-drilldown")
        .arg(input)
        .arg("--out-dir")
        .arg(out_dir)
        .arg("--json")
        .output()
        .expect("run aelm");
    serde_json::from_slice(&out.stdout).expect("cli json")
}

#[tokio::test]
async fn test_export_drilldown_tool_is_listed_without_a_depth_parameter() {
    let client = setup().await;
    let tools = client.list_all_tools().await.expect("list tools");
    let tool = tools
        .iter()
        .find(|t| t.name == "export_drilldown")
        .expect("export_drilldown is registered");
    let schema = Value::Object((*tool.input_schema).clone());
    assert!(schema["properties"]["path"].is_object(), "{schema}");
    for forbidden in ["max_depth", "depth", "max-depth"] {
        assert!(
            schema["properties"][forbidden].is_null(),
            "{forbidden} must not exist"
        );
    }
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_export_drilldown_tool_returns_svg_and_parent_child_per_level() {
    let client = setup().await;
    let result = call(
        &client,
        serde_json::json!({ "path": fixture("hierarchy.aelm") }),
    )
    .await
    .expect("call");
    assert_eq!(result.is_error, Some(false), "{}", text(&result));
    let v: Value = serde_json::from_str(&text(&result)).expect("json");
    assert_eq!(v["success"], true);
    let levels = v["data"]["levels"].as_array().unwrap();
    let modules: Vec<&str> = levels
        .iter()
        .map(|l| l["module"].as_str().unwrap())
        .collect();
    assert_eq!(modules, vec!["Top", "Alpha", "Beta", "Gamma"]);
    for level in levels {
        let svg = level["svg"].as_str().expect("svg text per level");
        assert!(svg.contains("<svg "), "{}", level["module"]);
    }
    let gamma = &levels[3];
    assert_eq!(gamma["parent"], "Alpha");
    assert_eq!(gamma["parent_block"], "GAMMA_INST");
    assert!(levels[0]["parent"].is_null());
    assert!(
        levels[0]["svg"]
            .as_str()
            .unwrap()
            .contains("href=\"Alpha.svg\""),
        "parent SVG links to the child file name"
    );
    assert!(v["data"].get("out_dir").is_none(), "temp dir must not leak");
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_export_drilldown_tool_reports_unresolved_reference_and_still_returns_levels() {
    let client = setup().await;
    let result = call(
        &client,
        serde_json::json!({ "path": fixture("unresolved.aelm") }),
    )
    .await
    .expect("call");
    assert_eq!(result.is_error, Some(false), "{}", text(&result));
    let v: Value = serde_json::from_str(&text(&result)).expect("json");
    let diags = v["diagnostics"].as_array().unwrap();
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0]["code"], "E_DDN_001");
    assert_eq!(v["data"]["levels"].as_array().unwrap().len(), 2);
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_export_drilldown_tool_missing_input_is_a_tool_error_naming_the_path() {
    let client = setup().await;
    let result = call(
        &client,
        serde_json::json!({ "path": "/nonexistent/dir/missing.aelm" }),
    )
    .await
    .expect("call");
    assert_eq!(result.is_error, Some(true));
    assert!(
        text(&result).contains("/nonexistent/dir/missing.aelm"),
        "{}",
        text(&result)
    );
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_export_drilldown_tool_rejects_a_depth_limit_parameter() {
    let client = setup().await;
    let outcome = call(
        &client,
        serde_json::json!({ "path": fixture("hierarchy.aelm"), "max_depth": 2 }),
    )
    .await;
    let err = outcome.expect_err("an unknown max_depth parameter must be rejected");
    assert!(err.to_string().contains("max_depth"), "{err}");
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_export_drilldown_tool_matches_cli_svg_and_diagnostics() {
    let client = setup().await;
    for name in ["hierarchy.aelm", "unresolved.aelm"] {
        let input = fixture(name);
        let out_dir = tempfile::tempdir().unwrap();
        let cli = cli_json(&input, out_dir.path());
        let mcp: Value = {
            let result = call(&client, serde_json::json!({ "path": input }))
                .await
                .expect("call");
            serde_json::from_str(&text(&result)).expect("json")
        };
        assert_eq!(
            cli["diagnostics"], mcp["diagnostics"],
            "{name}: diagnostics"
        );
        let cli_levels = cli["data"]["levels"].as_array().unwrap();
        let mcp_levels = mcp["data"]["levels"].as_array().unwrap();
        assert_eq!(cli_levels.len(), mcp_levels.len(), "{name}");
        for (c, m) in cli_levels.iter().zip(mcp_levels) {
            for key in ["module", "file", "depth", "parent", "parent_block"] {
                assert_eq!(c[key], m[key], "{name}: {key}");
            }
            let on_disk = std::fs::read_to_string(out_dir.path().join(c["file"].as_str().unwrap()))
                .expect("cli svg file");
            assert_eq!(on_disk, m["svg"].as_str().unwrap(), "{name}: {}", c["file"]);
        }
    }
    client.cancel().await.expect("cancel");
}
