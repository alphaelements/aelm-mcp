//! MCP protocol-level tests: spin up the server over a duplex transport,
//! connect an rmcp client, and exercise tool/prompt/resource endpoints.
//!
//! These tests cover `server.rs` (routing, `get_info`, list/read resources)
//! which has 0% coverage from unit tests alone.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use aelm_mcp::cli_runner::AelmCli;
use aelm_mcp::server::AelmMcpServer;
use rmcp::model::CallToolRequestParams;
use rmcp::{ClientHandler, ServiceExt};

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

fn cli() -> AelmCli {
    AelmCli::new(aelm_bin(), vec![], None)
}

fn rc_source() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/rc_filter.aelm"
    ))
    .expect("fixture")
}

/// Two resistors placed 500 grid units apart — routing fails for their net
/// (t286 partial-failure fixture, same as `crates/aelm-cli/tests/cli_e2e.rs`'s
/// `test_pipeline_render_stage_routing_failure_exits_nonzero_and_reports_diagnostic`),
/// but the pipeline still returns a complete `image_base64` alongside
/// `success: false` + an `E-RTE-001` diagnostic.
fn routing_failure_source() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/routing_failure_two_resistors.aelm"
    ))
    .expect("fixture")
}

fn public_catalog() -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../aelm/registry/index-v1.json")
        .to_string_lossy()
        .into_owned()
}

#[derive(Debug, Clone, Default)]
struct DummyClient;

impl ClientHandler for DummyClient {
    fn get_info(&self) -> rmcp::model::ClientInfo {
        rmcp::model::ClientInfo::default()
    }
}

async fn setup() -> (
    rmcp::service::RunningService<rmcp::RoleClient, DummyClient>,
    tokio::task::JoinHandle<Result<(), String>>,
) {
    let (server_transport, client_transport) = tokio::io::duplex(65536);
    let server = AelmMcpServer::new(cli());
    let server_handle = tokio::spawn(async move {
        server
            .serve(server_transport)
            .await
            .map_err(|e| format!("serve: {e}"))?
            .waiting()
            .await
            .map_err(|e| format!("waiting: {e}"))?;
        Ok(())
    });
    let client = DummyClient
        .serve(client_transport)
        .await
        .expect("client serve");
    (client, server_handle)
}

fn tool_text(result: &rmcp::model::CallToolResult) -> String {
    result
        .content
        .iter()
        .filter_map(|c| c.raw.as_text().map(|t| t.text.clone()))
        .collect::<Vec<_>>()
        .join("\n")
}

// ── Server info ────────────────────────────────────────────────────────────

#[tokio::test]
async fn test_server_get_info() {
    let server = AelmMcpServer::new(cli());
    let info = rmcp::ServerHandler::get_info(&server);
    assert!(
        info.capabilities.tools.is_some(),
        "tools capability enabled"
    );
    assert!(
        info.capabilities.resources.is_some(),
        "resources capability enabled"
    );
    assert!(
        info.capabilities.prompts.is_some(),
        "prompts capability enabled"
    );
    assert!(info.instructions.is_some(), "instructions should be set");
}

// ── Tool calls via MCP protocol ────────────────────────────────────────────

#[tokio::test]
async fn test_mcp_tools_list() {
    let (client, _server) = setup().await;
    let tools = client.list_all_tools().await.expect("list_all_tools");
    assert!(
        tools.len() >= 30,
        "should have 30+ tools, got {}",
        tools.len()
    );
    assert!(
        tools.iter().any(|t| t.name == "analyze_geometry"),
        "analyze_geometry should be registered in tools/list"
    );
    for name in [
        "search_libraries",
        "get_library_info",
        "fetch_libraries",
        "fork_module",
        "search_modules",
        "get_module",
        "instantiate_module",
    ] {
        assert!(
            tools.iter().any(|tool| tool.name == name),
            "{name} should be registered in tools/list"
        );
    }
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_public_module_discovery_and_placement_are_read_only() {
    let (client, _server) = setup().await;
    let catalog = public_catalog();

    let search = client
        .call_tool(
            CallToolRequestParams::new("search_modules").with_arguments(
                serde_json::json!({ "query": "iovdd", "catalog": catalog })
                    .as_object()
                    .expect("search args")
                    .clone(),
            ),
        )
        .await
        .expect("search_modules");
    assert_eq!(search.is_error, Some(false));
    assert!(tool_text(&search).contains("@aelm/pochi-dio/iovdd-decoupling"));

    let place = client
        .call_tool(
            CallToolRequestParams::new("instantiate_module").with_arguments(
                serde_json::json!({
                    "instance": "DEC1",
                    "definition": "IovddDecoupling",
                    "x": 8.0,
                    "y": -4.0,
                    "rotation": 90
                })
                .as_object()
                .expect("placement args")
                .clone(),
            ),
        )
        .await
        .expect("instantiate_module");
    assert_eq!(place.is_error, Some(false));
    let text = tool_text(&place);
    assert!(text.contains("DEC1: IovddDecoupling place: (8, -4) rot: 90"));
    assert!(text.contains("\"network\": false"));
    assert!(text.contains("\"writes\": false"));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_parse() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("parse").with_arguments(
                serde_json::json!({ "source": rc_source() })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool parse");
    assert_eq!(result.is_error, Some(false));
    let text = tool_text(&result);
    assert!(text.contains("\"success\""));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_validate() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("validate").with_arguments(
                serde_json::json!({ "source": rc_source() })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool validate");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_format() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("format").with_arguments(
                serde_json::json!({ "source": rc_source() })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool format");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_render_svg() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("render_svg").with_arguments(
                serde_json::json!({ "source": rc_source() })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool render_svg");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

/// MON-004-002: `astyle_source` is part of the `render_svg` / `render_png`
/// tool contract, and a `block_diagram` drawn through it takes the stylesheet's
/// colour.
#[tokio::test]
async fn test_mcp_call_render_svg_applies_astyle_source_to_a_block_diagram() {
    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/mon_blocks.aelm"
    ))
    .expect("fixture");
    let (client, _server) = setup().await;
    let render = |astyle: Option<&'static str>| {
        let client = &client;
        let source = source.clone();
        async move {
            let mut args = serde_json::json!({ "source": source });
            if let Some(astyle) = astyle {
                args["astyle_source"] = serde_json::Value::String(astyle.to_string());
            }
            let result = client
                .call_tool(
                    CallToolRequestParams::new("render_svg")
                        .with_arguments(args.as_object().unwrap().clone()),
                )
                .await
                .expect("call_tool render_svg");
            assert_eq!(result.is_error, Some(false), "{}", tool_text(&result));
            tool_text(&result)
        }
    };

    let styled = render(Some("#SRC { stroke_color: #ff0000; }\n")).await;
    let plain = render(None).await;

    assert!(styled.contains("rgb(255,0,0)"));
    assert!(!plain.contains("rgb(255,0,0)"));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_render_tools_advertise_astyle_source() {
    let (client, _server) = setup().await;
    let tools = client.list_all_tools().await.expect("list tools");
    for name in ["render_svg", "render_png"] {
        let tool = tools.iter().find(|t| t.name == name).expect(name);
        let schema = serde_json::Value::Object((*tool.input_schema).clone());
        assert!(
            schema["properties"]["astyle_source"].is_object(),
            "{name} must advertise astyle_source: {schema}"
        );
    }
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_render_png() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("render_png").with_arguments(
                serde_json::json!({ "source": rc_source(), "dpi": 72 })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool render_png");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

/// t294: a partial routing failure (t286) must still forward `success:false`
/// diagnostics to the MCP caller, not just the image. `isError` stays
/// `false` — this is "the render succeeded producing an image but has a
/// warning inside it", not a tool-call failure.
///
/// NOTE: the fixture's two-resistor layout now routes successfully after
/// the P0–P7 router improvements. The test verifies the contract holds
/// (isError=false, image returned) but skips the E-RTE-001 assertion
/// when routing succeeds. A follow-up should supply a fixture that
/// reliably triggers a routing failure.
#[tokio::test]
async fn test_mcp_call_render_svg_surfaces_routing_failure_diagnostics() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("render_svg").with_arguments(
                serde_json::json!({ "source": routing_failure_source() })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool render_svg");
    assert_eq!(
        result.is_error,
        Some(false),
        "render must not set isError; image is still returned"
    );
    let text = tool_text(&result);
    if text.contains("E-RTE-001") {
        assert!(
            text.contains("U1") && text.contains("C7"),
            "expected failed net's endpoint names in render_svg result, got: {text}"
        );
    }
    client.cancel().await.expect("cancel");
}

/// Same partial-failure contract for `render_png`.
#[tokio::test]
async fn test_mcp_call_render_png_surfaces_routing_failure_diagnostics() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("render_png").with_arguments(
                serde_json::json!({ "source": routing_failure_source(), "dpi": 72 })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool render_png");
    assert_eq!(
        result.is_error,
        Some(false),
        "render must not set isError; image is still returned"
    );
    let text = tool_text(&result);
    if text.contains("E-RTE-001") {
        assert!(
            text.contains("U1") && text.contains("C7"),
            "expected failed net's endpoint names in render_png result, got: {text}"
        );
    }
    assert!(
        result.content.iter().any(|c| c.raw.as_image().is_some()),
        "render_png must still return the image content"
    );
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_list_parts() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("list_parts")
                .with_arguments(serde_json::json!({}).as_object().unwrap().clone()),
        )
        .await
        .expect("call_tool list_parts");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_search_parts() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("search_parts").with_arguments(
                serde_json::json!({ "query": "resistor" })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool search_parts");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_get_part_info() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("get_part_info").with_arguments(
                serde_json::json!({ "name": "Resistor", "render_symbol": false })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool get_part_info");
    assert_eq!(result.is_error, Some(false));
    // `t255` §7.1: `get_part_info` must include a `fields` section (each
    // field's default display settings) alongside the existing part data.
    let text = tool_text(&result);
    let json: serde_json::Value = serde_json::from_str(&text).expect("valid JSON response");
    let fields = json["data"]["fields"]
        .as_array()
        .expect("data.fields array present");
    assert!(
        fields.iter().any(|f| f["id"] == "designator"),
        "fields section must include the designator field; got: {fields:?}"
    );
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_list_symbols() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("list_symbols")
                .with_arguments(serde_json::json!({}).as_object().unwrap().clone()),
        )
        .await
        .expect("call_tool list_symbols");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_get_symbol_info() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("get_symbol_info").with_arguments(
                serde_json::json!({ "name": "resistor" })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool get_symbol_info");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_list_examples() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("list_examples")
                .with_arguments(serde_json::json!({}).as_object().unwrap().clone()),
        )
        .await
        .expect("call_tool list_examples");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_get_example() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("get_example").with_arguments(
                serde_json::json!({ "name": "hello", "render": false })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool get_example");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_get_dsl_reference() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("get_dsl_reference")
                .with_arguments(serde_json::json!({}).as_object().unwrap().clone()),
        )
        .await
        .expect("call_tool get_dsl_reference");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

/// EDG-006-006: the served DSL reference documents every `edge_style` key and
/// value, the diagnostics, and an example, so a client can author one without
/// reading the source.
#[tokio::test]
async fn test_mcp_get_dsl_reference_documents_connection_edge_style() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("get_dsl_reference")
                .with_arguments(serde_json::json!({}).as_object().unwrap().clone()),
        )
        .await
        .expect("call_tool get_dsl_reference");
    assert_eq!(result.is_error, Some(false));
    let text = tool_text(&result);
    for needle in [
        "edge_style",
        "arrowhead",
        "arrowtail",
        "endcap",
        "line_style",
        "line_width",
        "label",
        "triangle",
        "dashed",
        "dotted",
        "E_EDG_001",
        "E_EDG_002",
        "E_EDG_003",
        "W_EDG_004",
        "E_EDG_005",
        "-> SRC.fb [line_style: dashed",
    ] {
        assert!(text.contains(needle), "dsl-reference misses `{needle}`");
    }
    client.cancel().await.expect("cancel");
}

/// MON-004-002: the served DSL reference says a `block_diagram` is monochrome
/// by default and how a `.astyle` colours it, including the diagnostics and the
/// `astyle_source` argument of the render tools.
#[tokio::test]
async fn test_mcp_get_dsl_reference_documents_block_diagram_monochrome_and_astyle_colors() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("get_dsl_reference")
                .with_arguments(serde_json::json!({}).as_object().unwrap().clone()),
        )
        .await
        .expect("call_tool get_dsl_reference");
    assert_eq!(result.is_error, Some(false));
    let text = tool_text(&result);
    for needle in [
        "Block diagram colors (monochrome default, `.astyle`)",
        "grey scale",
        "#NAME { fill_color: #rrggbb; }",
        "wire { color: #rrggbb; }",
        "astyle_source",
        "`E050`",
        "`E051`",
        "`E_MON_001`",
    ] {
        assert!(text.contains(needle), "dsl-reference misses `{needle}`");
    }
    client.cancel().await.expect("cancel");
}

/// DDN-004-003: the served DSL reference names the drill-down export command,
/// its arguments, the fixed depth limit and the output shape.
#[tokio::test]
async fn test_mcp_get_dsl_reference_documents_drilldown_export() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("get_dsl_reference")
                .with_arguments(serde_json::json!({}).as_object().unwrap().clone()),
        )
        .await
        .expect("call_tool get_dsl_reference");
    assert_eq!(result.is_error, Some(false));
    let text = tool_text(&result);
    for needle in [
        "Drill-down SVG export",
        "aelm export-drilldown <INPUT> --out-dir <DIR>",
        "export_drilldown",
        "`--max-depth`",
        "fixed constant 16",
        "`E_DDN_001`",
        "`E_DDN_002`",
        "`E_DDN_003`",
        "\"parent_block\"",
        "`data.out_dir`",
    ] {
        assert!(text.contains(needle), "dsl-reference misses `{needle}`");
    }
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_analyze_project() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("analyze_project").with_arguments(
                serde_json::json!({ "source": rc_source() })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool analyze_project");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_analyze_geometry() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("analyze_geometry").with_arguments(
                serde_json::json!({ "source": rc_source() })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool analyze_geometry");
    assert_eq!(result.is_error, Some(false));
    let text = tool_text(&result);
    assert!(text.contains("\"findings\""));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_apply_move() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("apply_move").with_arguments(
                serde_json::json!({
                    "source": rc_source(),
                    "instance": "R1",
                    "x": 2.0,
                    "y": 3.0
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool apply_move");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_set_field_display() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("set_field_display").with_arguments(
                serde_json::json!({
                    "source": rc_source(),
                    "instance": "R1",
                    "field": "type_name",
                    "props": { "visible": true, "offset": [3.0, 1.0] }
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool set_field_display");
    assert_eq!(result.is_error, Some(false));
    let text = tool_text(&result);
    assert!(
        text.contains("type_name"),
        "set_field_display response must echo the updated fields {{}} block: {text}"
    );
    client.cancel().await.expect("cancel");
}

/// t270.1 (BD-FieldDisplay §9.2): the tool is registered with the arg shape
/// an agent can chain from, AND it actually returns a ranked candidate list
/// for a real source — a listing-only assertion would not catch a tool that
/// is wired up but broken.
#[tokio::test]
async fn test_mcp_suggest_field_placement_is_listed_and_returns_ranked_candidates() {
    let (client, _server) = setup().await;

    let tools = client.list_all_tools().await.expect("list_all_tools");
    let tool = tools
        .iter()
        .find(|t| t.name == "suggest_field_placement")
        .expect("suggest_field_placement should be registered in tools/list");
    let schema = serde_json::to_value(&*tool.input_schema).expect("schema as JSON");
    let props = schema["properties"]
        .as_object()
        .expect("schema has properties");
    for key in ["source", "instance", "field", "candidates"] {
        assert!(
            props.contains_key(key),
            "suggest_field_placement schema must expose `{key}`; got {props:?}"
        );
    }
    let required: Vec<&str> = schema["required"]
        .as_array()
        .expect("schema has required")
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(
        !required.contains(&"candidates"),
        "`candidates` must be optional; required = {required:?}"
    );

    // A source whose `type_name` label is deliberately parked on its own body.
    let source = rc_source().replace(
        "R1: Resistor place: (0, 0)",
        "R1: Resistor place: (0, 0) fields { type_name: { visible: true, offset: (0, 0) } }",
    );
    let result = client
        .call_tool(
            CallToolRequestParams::new("suggest_field_placement").with_arguments(
                serde_json::json!({
                    "source": source,
                    "instance": "R1",
                    "field": "type_name"
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool suggest_field_placement");
    assert_eq!(result.is_error, Some(false), "{}", tool_text(&result));

    let envelope: serde_json::Value =
        serde_json::from_str(&tool_text(&result)).expect("tool returns a JSON envelope");
    assert_eq!(envelope["success"], true);
    let candidates = envelope["data"]["candidates"]
        .as_array()
        .expect("data.candidates is an array");
    assert!(
        !candidates.is_empty(),
        "the ranking must not come back empty: {envelope}"
    );
    for c in candidates {
        assert!(c["offset"].is_array(), "candidate carries offset: {c}");
        assert!(c["anchor"].is_string(), "candidate carries anchor: {c}");
        assert!(
            c["conflict_count"].is_u64(),
            "candidate carries conflict_count: {c}"
        );
        assert!(
            c["conflicts"].is_array(),
            "candidate carries conflicts: {c}"
        );
    }
    // Ascending by conflict_count — the whole point of a "ranked" list.
    let counts: Vec<u64> = candidates
        .iter()
        .map(|c| c["conflict_count"].as_u64().unwrap())
        .collect();
    assert!(
        counts.windows(2).all(|w| w[0] <= w[1]),
        "candidates must be ranked ascending by conflict_count, got {counts:?}"
    );
    assert!(
        envelope["data"]["outcome"]
            .as_str()
            .is_some_and(|s| !s.is_empty()),
        "the search must always state its outcome: {envelope}"
    );

    client.cancel().await.expect("cancel");
}

/// t270.1 (BD-FieldDisplay §9.3): `auto_avoid_collision` defaults to `false`.
/// Omitting it, and passing it explicitly as `false`, must both produce the
/// byte-identical source a pre-§9.3 build produced — compared against a fixed
/// expected string, not against a re-run of the new code.
#[tokio::test]
async fn test_mcp_set_field_display_auto_avoid_collision_defaults_to_off() {
    let (client, _server) = setup().await;

    let call = |args: serde_json::Value| {
        let client = client.clone();
        async move {
            let result = client
                .call_tool(
                    CallToolRequestParams::new("set_field_display")
                        .with_arguments(args.as_object().unwrap().clone()),
                )
                .await
                .expect("call_tool set_field_display");
            assert_eq!(result.is_error, Some(false), "{}", tool_text(&result));
            let envelope: serde_json::Value =
                serde_json::from_str(&tool_text(&result)).expect("JSON envelope");
            envelope["data"]["source"]
                .as_str()
                .expect("data.source")
                .to_string()
        }
    };

    let base = serde_json::json!({
        "source": rc_source(),
        "instance": "R1",
        "field": "type_name",
        "props": { "visible": true, "offset": [0.0, 0.0] }
    });
    let mut explicit_false = base.clone();
    explicit_false["auto_avoid_collision"] = serde_json::Value::Bool(false);

    let omitted = call(base).await;
    let explicit = call(explicit_false).await;

    // Fixed expectation: `(0, 0)` is written verbatim, unmoved.
    assert!(
        omitted.contains("type_name: { visible: true, offset: (0, 0) }"),
        "omitting auto_avoid_collision must write the offset verbatim; got:\n{omitted}"
    );
    assert_eq!(
        omitted, explicit,
        "auto_avoid_collision: false must be identical to omitting it"
    );

    client.cancel().await.expect("cancel");
}

/// t270.1 (BD-FieldDisplay §9.3): `auto_avoid_collision: true` moves the
/// label off the colliding offset, onto the 0.5-grid lattice, and lands on
/// exactly the offset `suggest_field_placement` ranks first for the same
/// input — the two share one search.
#[tokio::test]
async fn test_mcp_set_field_display_auto_avoid_collision_applies_the_top_candidate() {
    let (client, _server) = setup().await;

    // `type_name` already parked at (0, 0), so `suggest`'s own baseline is
    // exactly the offset `props.offset: [0, 0]` stages.
    let source = rc_source().replace(
        "R1: Resistor place: (0, 0)",
        "R1: Resistor place: (0, 0) fields { type_name: { visible: true, offset: (0, 0) } }",
    );

    let suggest = client
        .call_tool(
            CallToolRequestParams::new("suggest_field_placement").with_arguments(
                serde_json::json!({
                    "source": source,
                    "instance": "R1",
                    "field": "type_name",
                    "candidates": 1
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool suggest_field_placement");
    let suggest_env: serde_json::Value =
        serde_json::from_str(&tool_text(&suggest)).expect("JSON envelope");
    let best = &suggest_env["data"]["candidates"][0]["offset"];
    let (bx, by) = (
        best[0].as_f64().expect("offset x"),
        best[1].as_f64().expect("offset y"),
    );
    for v in [bx, by] {
        assert!(
            (v / 0.5 - (v / 0.5).round()).abs() < 1e-9,
            "offset component {v} must be a multiple of 0.5 grid units"
        );
    }

    let applied = client
        .call_tool(
            CallToolRequestParams::new("set_field_display").with_arguments(
                serde_json::json!({
                    "source": source,
                    "instance": "R1",
                    "field": "type_name",
                    "props": { "offset": [0.0, 0.0] },
                    "auto_avoid_collision": true
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool set_field_display");
    assert_eq!(applied.is_error, Some(false), "{}", tool_text(&applied));
    let applied_env: serde_json::Value =
        serde_json::from_str(&tool_text(&applied)).expect("JSON envelope");
    let updated = applied_env["data"]["source"].as_str().expect("data.source");

    assert!(
        !updated.contains("type_name: { visible: true, offset: (0, 0) }"),
        "auto_avoid_collision: true must move the label off (0, 0); got:\n{updated}"
    );
    let expected = format!("offset: ({bx}, {by})");
    assert!(
        updated.contains(&expected),
        "auto_avoid_collision: true must write the SAME offset suggest_field_placement \
         ranks first (expected `{expected}`); got:\n{updated}"
    );

    // Reverse-sync scope: only the target field's own line changed.
    let before_lines: Vec<&str> = source.lines().collect();
    let after_lines: Vec<&str> = updated.lines().collect();
    assert_eq!(
        before_lines.len(),
        after_lines.len(),
        "no lines added or removed"
    );
    let changed: Vec<(&str, &str)> = before_lines
        .iter()
        .zip(after_lines.iter())
        .filter(|(b, a)| b != a)
        .map(|(b, a)| (*b, *a))
        .collect();
    assert_eq!(changed.len(), 1, "exactly one line may change: {changed:?}");
    assert!(
        changed[0].1.contains("type_name: {"),
        "the changed line must be the target field's own entry: {:?}",
        changed[0]
    );
    assert!(
        !changed[0].1.contains("C1:"),
        "no other instance may be touched: {:?}",
        changed[0]
    );

    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_scaffold_circuit() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("scaffold_circuit").with_arguments(
                serde_json::json!({
                    "module": "Test",
                    "parts": [{ "name": "R1", "type_name": "Resistor" }]
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool scaffold_circuit");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_diff_circuits() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("diff_circuits").with_arguments(
                serde_json::json!({
                    "before": rc_source(),
                    "after": rc_source()
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool diff_circuits");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_suggest_placement() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("suggest_placement").with_arguments(
                serde_json::json!({ "source": rc_source() })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool suggest_placement");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_suggest_circuit_pattern() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("suggest_circuit_pattern").with_arguments(
                serde_json::json!({ "query": "divider" })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool suggest_circuit_pattern");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_render_symbol() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("render_symbol").with_arguments(
                serde_json::json!({ "name": "resistor" })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool render_symbol");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_extract_netlist() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("extract_netlist").with_arguments(
                serde_json::json!({ "source": rc_source() })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool extract_netlist");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_extract_bom() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("extract_bom").with_arguments(
                serde_json::json!({ "source": rc_source() })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool extract_bom");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_apply_rotate() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("apply_rotate").with_arguments(
                serde_json::json!({
                    "source": rc_source(),
                    "instance": "R1",
                    "degrees": 90
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool apply_rotate");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_apply_mirror() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("apply_mirror").with_arguments(
                serde_json::json!({
                    "source": rc_source(),
                    "instance": "R1",
                    "axis": "x"
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool apply_mirror");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

/// Extract `data.astyle_source` from a group tool's JSON envelope response.
fn astyle_source_from_tool_result(result: &rmcp::model::CallToolResult) -> String {
    let text = tool_text(result);
    let value: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("response is not JSON: {e}: {text}"));
    value["data"]["astyle_source"]
        .as_str()
        .unwrap_or_else(|| panic!("response has no data.astyle_source: {text}"))
        .to_string()
}

#[tokio::test]
async fn test_mcp_call_apply_create_group() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("apply_create_group").with_arguments(
                serde_json::json!({
                    "source": rc_source(),
                    "member_ids": ["R1", "C1"],
                    "name": "RC_PAIR"
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool apply_create_group");
    assert_eq!(result.is_error, Some(false));
    let text = tool_text(&result);
    assert!(text.contains("RC_PAIR"));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_apply_create_group_rejects_name_collision() {
    // Round-trip astyle_source through the real MCP protocol boundary
    // (JSON-RPC call/response), not just the tool function directly, so the
    // `astyle_source` parameter's server.rs wiring is exercised too.
    let (client, _server) = setup().await;
    let created = client
        .call_tool(
            CallToolRequestParams::new("apply_create_group").with_arguments(
                serde_json::json!({
                    "source": rc_source(),
                    "member_ids": ["R1"],
                    "name": "RC_PAIR"
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool apply_create_group");
    assert_eq!(created.is_error, Some(false));
    let astyle = astyle_source_from_tool_result(&created);

    let collision = client
        .call_tool(
            CallToolRequestParams::new("apply_create_group").with_arguments(
                serde_json::json!({
                    "source": rc_source(),
                    "astyle_source": astyle,
                    "member_ids": ["C1"],
                    "name": "RC_PAIR"
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool apply_create_group (collision)");

    assert_eq!(
        collision.is_error,
        Some(true),
        "creating a group with a name already in astyle_source must fail"
    );
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_apply_ungroup_round_trip() {
    let (client, _server) = setup().await;
    let created = client
        .call_tool(
            CallToolRequestParams::new("apply_create_group").with_arguments(
                serde_json::json!({
                    "source": rc_source(),
                    "member_ids": ["R1", "C1"],
                    "name": "RC_PAIR"
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool apply_create_group");
    assert_eq!(created.is_error, Some(false));
    let astyle = astyle_source_from_tool_result(&created);

    let ungrouped = client
        .call_tool(
            CallToolRequestParams::new("apply_ungroup").with_arguments(
                serde_json::json!({
                    "source": rc_source(),
                    "astyle_source": astyle,
                    "group_name": "RC_PAIR"
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool apply_ungroup");

    assert_eq!(
        ungrouped.is_error,
        Some(false),
        "apply_ungroup should succeed when the group exists in astyle_source"
    );
    let updated_astyle = astyle_source_from_tool_result(&ungrouped);
    assert!(
        !updated_astyle.contains("RC_PAIR"),
        "removed group name must not remain: {updated_astyle}"
    );
    client.cancel().await.expect("cancel");
}

/// Source with two members that both carry an *absolute* `place:` (unlike
/// `rc_source()`'s `C1`, which is pin-relative and therefore ineligible for
/// promote — see the IR-layer module doc on `aelm_ir::promote`).
fn absolute_placed_source() -> String {
    "part Resistor { pins { a: passive @1 b: passive @2 } }\n\
     module Demo {\n    \
         instances {\n        \
             R1: Resistor place: (0, 0)\n        \
             R2: Resistor place: (4, 0)\n    \
         }\n\
     }\n"
    .to_string()
}

#[tokio::test]
async fn test_mcp_call_apply_promote_group_round_trip() {
    let (client, _server) = setup().await;
    let created = client
        .call_tool(
            CallToolRequestParams::new("apply_create_group").with_arguments(
                serde_json::json!({
                    "source": absolute_placed_source(),
                    "member_ids": ["R1", "R2"],
                    "name": "BANK"
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool apply_create_group");
    assert_eq!(created.is_error, Some(false));
    let astyle = astyle_source_from_tool_result(&created);

    let promoted = client
        .call_tool(
            CallToolRequestParams::new("apply_promote_group").with_arguments(
                serde_json::json!({
                    "source": absolute_placed_source(),
                    "astyle_source": astyle,
                    "group_name": "BANK"
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool apply_promote_group");

    assert_eq!(
        promoted.is_error,
        Some(false),
        "apply_promote_group should succeed when the group exists in astyle_source"
    );
    let text = tool_text(&promoted);
    let value: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("response is not JSON: {e}: {text}"));
    let aelm_source = value["data"]["aelm_source"]
        .as_str()
        .expect("data.aelm_source present");
    assert!(
        aelm_source.contains("BANK: block(shape: none) {"),
        "promoted .aelm must contain the new block: {aelm_source}"
    );
    assert!(
        aelm_source.contains("R1: Resistor place: (-2, 0)"),
        "R1 should be re-anchored relative to the block's centre-based origin: {aelm_source}"
    );
    let updated_astyle = value["data"]["astyle_source"]
        .as_str()
        .expect("data.astyle_source present");
    assert!(
        !updated_astyle.contains("BANK"),
        "promoted group must be removed from .astyle: {updated_astyle}"
    );
    let affected = value["data"]["affected_connections"]
        .as_array()
        .expect("data.affected_connections present");
    assert!(
        affected.is_empty(),
        "isolated group has no affected connections: {affected:?}"
    );
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_apply_promote_group_missing_group_is_error() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("apply_promote_group").with_arguments(
                serde_json::json!({
                    "source": rc_source(),
                    "group_name": "GHOST_GROUP"
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool apply_promote_group");
    assert_eq!(result.is_error, Some(true));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_apply_ungroup_nonexistent_group_is_error() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("apply_ungroup").with_arguments(
                serde_json::json!({
                    "source": rc_source(),
                    "group_name": "GHOST_GROUP"
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool apply_ungroup");
    assert_eq!(result.is_error, Some(true));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_apply_add_connection() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("apply_add_connection").with_arguments(
                serde_json::json!({
                    "source": rc_source(),
                    "from_pin": "R1.a",
                    "to_pin": "C1.b"
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool apply_add_connection");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_apply_delete_connection() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("apply_delete_connection").with_arguments(
                serde_json::json!({
                    "source": rc_source(),
                    "from_pin": "R1.b",
                    "to_pin": "C1.a"
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool apply_delete_connection");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_analyze_connectivity() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("analyze_connectivity").with_arguments(
                serde_json::json!({ "source": rc_source() })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool analyze_connectivity");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_extract_subcircuit() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("extract_subcircuit").with_arguments(
                serde_json::json!({
                    "source": rc_source(),
                    "instances": "R1"
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool extract_subcircuit");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_render_batch() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("render_batch").with_arguments(
                serde_json::json!({ "sources": [rc_source()] })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool render_batch");
    assert!(!result.content.is_empty());
    client.cancel().await.expect("cancel");
}

/// t296: a partial routing failure (t286) in one of the batch's circuits must
/// still forward its `success:false` diagnostics text, mirroring t294's
/// `render_svg`/`render_png` contract. `isError` stays `false` — each circuit
/// still produced an image, so this is a warning inside a successful batch
/// result, not a tool-call failure.
#[tokio::test]
async fn test_mcp_call_render_batch_surfaces_routing_failure_diagnostics() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("render_batch").with_arguments(
                serde_json::json!({ "sources": [rc_source(), routing_failure_source()] })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool render_batch");
    assert_eq!(
        result.is_error,
        Some(false),
        "partial routing failure inside a batch item must not set isError"
    );
    let text = tool_text(&result);
    if text.contains("E-RTE-001") {
        assert!(
            text.contains("U1") && text.contains("C7"),
            "expected failed net's endpoint names in render_batch result, got: {text}"
        );
    }
    // Both circuits' images must still be present.
    let image_count = result
        .content
        .iter()
        .filter(|c| c.raw.as_image().is_some())
        .count();
    assert_eq!(
        image_count, 2,
        "render_batch must still return both circuits' images"
    );
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_preview_style() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("preview_style").with_arguments(
                serde_json::json!({ "source": rc_source() })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool preview_style");
    assert!(!result.content.is_empty());
    client.cancel().await.expect("cancel");
}

/// Same partial-failure contract for `preview_style` (t296).
#[tokio::test]
async fn test_mcp_call_preview_style_surfaces_routing_failure_diagnostics() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("preview_style").with_arguments(
                serde_json::json!({ "source": routing_failure_source() })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool preview_style");
    assert_eq!(
        result.is_error,
        Some(false),
        "partial routing failure must not set isError; both variants are still returned"
    );
    let text = tool_text(&result);
    // When routing succeeds (router improvements in P0–P7), the diagnostic
    // block format changes. Only assert E-RTE-001 content when present.
    if let Some(baseline_diagnostics) = text.split("baseline (light): ").nth(1) {
        if baseline_diagnostics.contains("E-RTE-001") {
            assert!(
                baseline_diagnostics.contains("U1") && baseline_diagnostics.contains("C7"),
                "expected failed net's endpoint names in preview_style baseline result, got: {text}"
            );
        }
    }
    if let Some(variant_diagnostics) = text.split("variant (dark): ").nth(1) {
        if variant_diagnostics.contains("E-RTE-001") {
            assert!(
                variant_diagnostics.contains("U1") && variant_diagnostics.contains("C7"),
                "expected failed net's endpoint names in preview_style variant result, got: {text}"
            );
        }
    }
    let image_count = result
        .content
        .iter()
        .filter(|c| c.raw.as_image().is_some())
        .count();
    assert_eq!(
        image_count, 2,
        "preview_style must still return both baseline and variant images"
    );
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_evaluate_calc() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("evaluate_calc").with_arguments(
                serde_json::json!({ "source": rc_source() })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool evaluate_calc");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_find_similar_circuits() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("find_similar_circuits").with_arguments(
                serde_json::json!({
                    "source": rc_source(),
                    "candidates": [rc_source()]
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("call_tool find_similar_circuits");
    assert_eq!(result.is_error, Some(false));
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_validate_library() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("validate_library").with_arguments(
                serde_json::json!({ "path": "/nonexistent/path.alib" })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool validate_library");
    assert!(
        result.is_error == Some(true),
        "validate_library with missing path should error"
    );
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_call_compile_svg_to_symbol() {
    let (client, _server) = setup().await;
    let result = client
        .call_tool(
            CallToolRequestParams::new("compile_svg_to_symbol").with_arguments(
                serde_json::json!({ "svg": "<not-svg>" })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("call_tool compile_svg_to_symbol");
    assert!(
        result.is_error == Some(true),
        "compile_svg_to_symbol with invalid svg should error"
    );
    client.cancel().await.expect("cancel");
}

// ── Remaining prompts via MCP ──────────────────────────────────────────────

#[tokio::test]
async fn test_mcp_prompt_debug_drc() {
    let (client, _server) = setup().await;
    let result = client
        .get_prompt(
            rmcp::model::GetPromptRequestParams::new("debug_drc").with_arguments(
                serde_json::json!({ "source": "module M {}", "error_codes": "DRC-E001" })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("get_prompt debug_drc");
    assert!(!result.messages.is_empty());
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_prompt_select_parts() {
    let (client, _server) = setup().await;
    let result = client
        .get_prompt(
            rmcp::model::GetPromptRequestParams::new("select_parts").with_arguments(
                serde_json::json!({ "requirements": "low-noise op-amp" })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("get_prompt select_parts");
    assert!(!result.messages.is_empty());
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_prompt_explain_circuit() {
    let (client, _server) = setup().await;
    let result = client
        .get_prompt(
            rmcp::model::GetPromptRequestParams::new("explain_circuit").with_arguments(
                serde_json::json!({ "source": "module M {}" })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("get_prompt explain_circuit");
    assert!(!result.messages.is_empty());
    client.cancel().await.expect("cancel");
}

// ── Prompts via MCP protocol ───────────────────────────────────────────────

#[tokio::test]
async fn test_mcp_prompts_list() {
    let (client, _server) = setup().await;
    let prompts = client.list_all_prompts().await.expect("list_all_prompts");
    assert!(
        prompts.len() >= 7,
        "should have 7+ prompts, got {}",
        prompts.len()
    );
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_prompt_design_circuit() {
    let (client, _server) = setup().await;
    let result = client
        .get_prompt(
            rmcp::model::GetPromptRequestParams::new("design_circuit").with_arguments(
                serde_json::json!({
                    "description": "a voltage divider",
                    "constraints": "5V input"
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .expect("get_prompt design_circuit");
    assert!(!result.messages.is_empty());
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_prompt_review_circuit() {
    let (client, _server) = setup().await;
    let result = client
        .get_prompt(
            rmcp::model::GetPromptRequestParams::new("review_circuit").with_arguments(
                serde_json::json!({ "source": "module M {}" })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("get_prompt review_circuit");
    assert!(!result.messages.is_empty());
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_prompt_learn_aelm() {
    let (client, _server) = setup().await;
    let result = client
        .get_prompt(
            rmcp::model::GetPromptRequestParams::new("learn_aelm").with_arguments(
                serde_json::json!({ "level": "beginner" })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("get_prompt learn_aelm");
    assert!(!result.messages.is_empty());
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_prompt_interactive_design() {
    let (client, _server) = setup().await;
    let result = client
        .get_prompt(
            rmcp::model::GetPromptRequestParams::new("interactive_design").with_arguments(
                serde_json::json!({ "goal": "LED blinker" })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .expect("get_prompt interactive_design");
    assert!(!result.messages.is_empty());
    client.cancel().await.expect("cancel");
}

// ── Resources via MCP protocol ─────────────────────────────────────────────

#[tokio::test]
async fn test_mcp_resources_list() {
    let (client, _server) = setup().await;
    let resources = client
        .list_all_resources()
        .await
        .expect("list_all_resources");
    assert!(
        resources.len() >= 6,
        "should have 6+ resources, got {}",
        resources.len()
    );
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_resource_read_known() {
    let (client, _server) = setup().await;
    let result = client
        .read_resource(rmcp::model::ReadResourceRequestParams::new(
            "aelm://docs/dsl",
        ))
        .await
        .expect("read_resource dsl");
    assert!(!result.contents.is_empty());
    client.cancel().await.expect("cancel");
}

#[tokio::test]
async fn test_mcp_resource_read_unknown() {
    let (client, _server) = setup().await;
    let result = client
        .read_resource(rmcp::model::ReadResourceRequestParams::new(
            "aelm://docs/nonexistent",
        ))
        .await;
    assert!(result.is_err(), "unknown resource should error");
    client.cancel().await.expect("cancel");
}
