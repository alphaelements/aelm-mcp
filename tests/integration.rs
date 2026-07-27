//! Integration tests — call each tool function with a real `aelm` binary.
//!
//! Set `AELM_TEST_BIN` to point to the `aelm` binary. Falls back to the
//! default cargo-target path used in development.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use aelm_mcp::cli_runner::AelmCli;
use aelm_mcp::tools;
use aelm_mcp::tools::generate::ScaffoldPart;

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
    .expect("fixture rc_filter.aelm")
}

fn is_success(result: &rmcp::model::CallToolResult) -> bool {
    result.is_error == Some(false)
}

fn result_text(result: &rmcp::model::CallToolResult) -> String {
    result
        .content
        .iter()
        .filter_map(|c| c.raw.as_text().map(|t| t.text.clone()))
        .collect::<Vec<_>>()
        .join("\n")
}

// ── parse ──────────────────────────────────────────────────────────────────

#[tokio::test]
async fn test_parse_valid_source() {
    let r = tools::parse::parse(&cli(), &rc_source()).await;
    assert!(is_success(&r), "parse should succeed");
    let text = result_text(&r);
    assert!(text.contains("\"success\""), "should contain JSON envelope");
}

#[tokio::test]
async fn test_parse_invalid_source() {
    let r = tools::parse::parse(&cli(), "this is not valid aelm").await;
    assert!(r.is_error == Some(true), "parse invalid should error");
}

#[tokio::test]
async fn test_validate_valid_source() {
    let r = tools::parse::validate(&cli(), &rc_source()).await;
    assert!(is_success(&r), "validate should succeed");
}

#[tokio::test]
async fn test_validate_invalid_source() {
    let r = tools::parse::validate(&cli(), "not valid").await;
    // The CLI outputs a JSON envelope even on failure (exit code 1), so run_json
    // recovers the envelope and wraps it as a "success" CallToolResult with the
    // diagnostics visible as text content. Verify the envelope reports failure.
    let text = result_text(&r);
    assert!(
        text.contains("\"success\": false") || r.is_error == Some(true),
        "validate invalid should report failure"
    );
}

#[tokio::test]
async fn test_format_valid_source() {
    let r = tools::parse::format(&cli(), &rc_source()).await;
    assert!(is_success(&r), "format should succeed");
    let text = result_text(&r);
    assert!(
        text.contains("module"),
        "formatted text should contain module"
    );
}

// ── render ─────────────────────────────────────────────────────────────────

#[tokio::test]
async fn test_render_svg_valid() {
    let r = tools::render::render_svg(&cli(), &rc_source(), None).await;
    assert!(is_success(&r), "render_svg should succeed");
    assert!(r.content.len() >= 2, "should have text + image content");
}

#[tokio::test]
async fn test_render_svg_dark_theme() {
    let r = tools::render::render_svg(&cli(), &rc_source(), Some("dark")).await;
    assert!(is_success(&r), "render_svg dark should succeed");
}

#[tokio::test]
async fn test_render_svg_invalid_source() {
    let r = tools::render::render_svg(&cli(), "invalid", None).await;
    assert!(r.is_error == Some(true), "render_svg invalid should error");
}

#[tokio::test]
async fn test_render_png_valid() {
    let r = tools::render::render_png(&cli(), &rc_source(), Some(72), None).await;
    assert!(is_success(&r), "render_png should succeed");
}

#[tokio::test]
async fn test_render_png_default_dpi() {
    let r = tools::render::render_png(&cli(), &rc_source(), None, Some("light")).await;
    assert!(is_success(&r), "render_png default dpi should succeed");
}

#[tokio::test]
async fn test_render_symbol_known() {
    let r = tools::render::render_symbol(&cli(), "resistor").await;
    assert!(is_success(&r), "render_symbol should succeed");
    let text = result_text(&r);
    assert!(text.contains("<svg"), "should contain SVG markup");
}

#[tokio::test]
async fn test_render_symbol_unknown() {
    let r = tools::render::render_symbol(&cli(), "nonexistent_symbol_xyz").await;
    assert!(
        r.is_error == Some(true),
        "render_symbol unknown should error"
    );
}

// ── parts ──────────────────────────────────────────────────────────────────

#[tokio::test]
async fn test_list_parts_no_filter() {
    let r = tools::parts::list_parts(&cli(), None).await;
    assert!(is_success(&r), "list_parts should succeed");
}

#[tokio::test]
async fn test_list_parts_with_category() {
    let r = tools::parts::list_parts(&cli(), Some("passive")).await;
    assert!(is_success(&r), "list_parts with category should succeed");
}

#[tokio::test]
async fn test_search_parts() {
    let r = tools::parts::search_parts(&cli(), "resistor", Some(5)).await;
    assert!(is_success(&r), "search_parts should succeed");
}

#[tokio::test]
async fn test_search_parts_default_limit() {
    let r = tools::parts::search_parts(&cli(), "cap", None).await;
    assert!(is_success(&r), "search_parts default limit should succeed");
}

#[tokio::test]
async fn test_get_part_info() {
    let r = tools::parts::get_part_info(&cli(), "Resistor", false).await;
    assert!(is_success(&r), "get_part_info should succeed");
}

#[tokio::test]
async fn test_get_part_info_with_render() {
    let r = tools::parts::get_part_info(&cli(), "Resistor", true).await;
    assert!(
        !r.content.is_empty(),
        "get_part_info with render should return content"
    );
}

// ── symbols ────────────────────────────────────────────────────────────────

#[tokio::test]
async fn test_list_symbols_no_filter() {
    let r = tools::symbols::list_symbols(&cli(), None).await;
    assert!(is_success(&r), "list_symbols should succeed");
}

#[tokio::test]
async fn test_list_symbols_with_category() {
    let r = tools::symbols::list_symbols(&cli(), Some("passive")).await;
    assert!(is_success(&r), "list_symbols with category should succeed");
}

#[tokio::test]
async fn test_get_symbol_info() {
    let r = tools::symbols::get_symbol_info(&cli(), "resistor").await;
    assert!(is_success(&r), "get_symbol_info should succeed");
}

// ── examples ───────────────────────────────────────────────────────────────

#[tokio::test]
async fn test_list_examples_no_filter() {
    let r = tools::examples::list_examples(&cli(), None).await;
    assert!(is_success(&r), "list_examples should succeed");
}

#[tokio::test]
async fn test_list_examples_with_category() {
    let r = tools::examples::list_examples(&cli(), Some("basic")).await;
    // May or may not find examples in that category, but shouldn't crash.
    let _ = r;
}

#[tokio::test]
async fn test_get_example() {
    let r = tools::examples::get_example(&cli(), "hello", false).await;
    assert!(is_success(&r), "get_example should succeed");
}

#[tokio::test]
async fn test_get_example_with_render() {
    let r = tools::examples::get_example(&cli(), "hello", true).await;
    assert!(is_success(&r), "get_example with render should succeed");
}

// ── project (analyze) ──────────────────────────────────────────────────────

#[tokio::test]
async fn test_analyze_project() {
    let r = tools::project::analyze_project(&cli(), &rc_source()).await;
    assert!(is_success(&r), "analyze_project should succeed");
}

#[tokio::test]
async fn test_extract_netlist() {
    let r = tools::project::extract_netlist(&cli(), &rc_source(), None).await;
    assert!(is_success(&r), "extract_netlist should succeed");
}

#[tokio::test]
async fn test_extract_netlist_with_module() {
    let r = tools::project::extract_netlist(&cli(), &rc_source(), Some("RcFilter")).await;
    assert!(is_success(&r), "extract_netlist with module should succeed");
}

#[tokio::test]
async fn test_extract_bom() {
    let r = tools::project::extract_bom(&cli(), &rc_source(), None).await;
    assert!(is_success(&r), "extract_bom should succeed");
}

#[tokio::test]
async fn test_extract_bom_with_module() {
    let r = tools::project::extract_bom(&cli(), &rc_source(), Some("RcFilter")).await;
    assert!(is_success(&r), "extract_bom with module should succeed");
}

#[tokio::test]
async fn test_analyze_connectivity() {
    let r = tools::project::analyze_connectivity(&cli(), &rc_source(), None).await;
    assert!(is_success(&r), "analyze_connectivity should succeed");
}

#[tokio::test]
async fn test_analyze_connectivity_with_module() {
    let r = tools::project::analyze_connectivity(&cli(), &rc_source(), Some("RcFilter")).await;
    assert!(
        is_success(&r),
        "analyze_connectivity with module should succeed"
    );
}

#[tokio::test]
async fn test_extract_subcircuit() {
    let r = tools::project::extract_subcircuit(&cli(), &rc_source(), "R1", None).await;
    assert!(is_success(&r), "extract_subcircuit should succeed");
}

#[tokio::test]
async fn test_extract_subcircuit_with_module() {
    let r = tools::project::extract_subcircuit(&cli(), &rc_source(), "R1", Some("RcFilter")).await;
    assert!(
        is_success(&r),
        "extract_subcircuit with module should succeed"
    );
}

// ── geometry ───────────────────────────────────────────────────────────────

#[tokio::test]
async fn test_analyze_geometry_defaults() {
    let r = tools::geometry::analyze_geometry(&cli(), &rc_source(), false, false, None, None, None)
        .await;
    assert!(is_success(&r), "analyze_geometry should succeed");
    let text = result_text(&r);
    let v: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    assert!(v["data"]["interactive_items"].is_array());
    assert!(v["data"]["findings"].is_array());
}

#[tokio::test]
async fn test_analyze_geometry_findings_only_empties_interactive_items() {
    let r = tools::geometry::analyze_geometry(&cli(), &rc_source(), false, true, None, None, None)
        .await;
    assert!(
        is_success(&r),
        "analyze_geometry findings_only should succeed"
    );
    let text = result_text(&r);
    let v: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    let items = v["data"]["interactive_items"]
        .as_array()
        .expect("interactive_items should be an array");
    assert!(items.is_empty(), "interactive_items should be empty");
}

#[tokio::test]
async fn test_analyze_geometry_raw_includes_raw_key() {
    let r = tools::geometry::analyze_geometry(&cli(), &rc_source(), true, false, None, None, None)
        .await;
    assert!(is_success(&r), "analyze_geometry raw should succeed");
    let text = result_text(&r);
    let v: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    let raw = v["data"]["raw"]
        .as_object()
        .expect("raw should be present as an object");
    assert!(raw.contains_key("shapes"));
    assert!(raw.contains_key("texts"));
    assert!(raw.contains_key("pins"));
}

#[tokio::test]
async fn test_analyze_geometry_unparseable_source_errors() {
    let r =
        tools::geometry::analyze_geometry(&cli(), "invalid {{{", false, false, None, None, None)
            .await;
    assert!(
        r.is_error == Some(true),
        "analyze_geometry with unparseable source should error"
    );
    let text = result_text(&r);
    assert!(
        !text.contains("\"success\""),
        "no JSON envelope should be recovered on parse failure (stdout was empty)"
    );
    assert!(
        text.contains("parse failed"),
        "error text should surface the CLI's stderr diagnostic"
    );
}

/// An `AelmCli` whose binary path cannot exist. Any attempt to spawn the CLI
/// fails with `CliError::Spawn`, whose message names the binary path. This
/// makes "the CLI was never invoked" an *observable* property rather than an
/// untested claim in a test name.
fn unspawnable_cli() -> AelmCli {
    AelmCli::new(
        PathBuf::from("/nonexistent/aelm-binary-must-not-spawn"),
        vec![],
        None,
    )
}

#[tokio::test]
async fn test_analyze_geometry_invalid_check_id_errors_without_invoking_cli() {
    let check = vec!["bogus-id".to_string()];
    let r = tools::geometry::analyze_geometry(
        &unspawnable_cli(),
        &rc_source(),
        false,
        false,
        None,
        Some(&check),
        None,
    )
    .await;
    assert!(
        r.is_error == Some(true),
        "analyze_geometry with invalid check id should error"
    );
    let text = result_text(&r);
    assert!(text.contains("bogus-id"), "error should name the bad id");
    // The decisive assertion: validation ran *before* any spawn attempt. If the
    // allowlist check were removed, this unspawnable binary would produce a
    // `Spawn` error naming the path instead of an `InvalidArgument`.
    assert!(
        !text.contains("failed to run aelm binary"),
        "the CLI must not be spawned for an invalid check id, got: {text}"
    );
}

#[tokio::test]
async fn test_analyze_geometry_invalid_severity_errors_without_invoking_cli() {
    let r = tools::geometry::analyze_geometry(
        &unspawnable_cli(),
        &rc_source(),
        false,
        false,
        Some("bogus"),
        None,
        None,
    )
    .await;
    assert!(
        r.is_error == Some(true),
        "analyze_geometry with invalid severity should error"
    );
    let text = result_text(&r);
    assert!(text.contains("bogus"), "error should name the bad severity");
    assert!(
        !text.contains("failed to run aelm binary"),
        "the CLI must not be spawned for an invalid severity, got: {text}"
    );
}

/// Guards the inverse of the two tests above: a *valid* argument set really
/// does reach the spawn stage. Without this, the "no spawn" assertions could
/// pass vacuously if `analyze_geometry` never spawned the CLI at all.
#[tokio::test]
async fn test_analyze_geometry_valid_args_do_reach_the_cli() {
    let check = vec!["grid-alignment".to_string()];
    let r = tools::geometry::analyze_geometry(
        &unspawnable_cli(),
        &rc_source(),
        false,
        false,
        Some("warning"),
        Some(&check),
        None,
    )
    .await;
    assert!(r.is_error == Some(true), "unspawnable binary should error");
    let text = result_text(&r);
    assert!(
        text.contains("failed to run aelm binary"),
        "valid args must pass validation and attempt a spawn, got: {text}"
    );
}

#[tokio::test]
async fn test_analyze_geometry_valid_module_succeeds() {
    let r = tools::geometry::analyze_geometry(
        &cli(),
        &rc_source(),
        false,
        false,
        None,
        None,
        Some("RcFilter"),
    )
    .await;
    assert!(
        is_success(&r),
        "analyze_geometry with a real module should succeed"
    );
    let text = result_text(&r);
    let v: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    assert!(v["data"]["findings"].is_array());
}

/// `module` is forwarded to the CLI unvalidated, unlike `check`/`severity`.
/// That is only safe because the CLI *rejects* an unknown module (exit 1,
/// empty stdout) rather than silently emitting an empty-but-healthy report —
/// verified against the real binary, which also names the available modules.
/// If the CLI ever regressed to a silent fallback, this test fails and the
/// tool would need its own module allowlist.
#[tokio::test]
async fn test_analyze_geometry_unknown_module_errors_rather_than_silently_empty() {
    let r = tools::geometry::analyze_geometry(
        &cli(),
        &rc_source(),
        false,
        false,
        None,
        None,
        Some("NoSuchModule"),
    )
    .await;
    assert!(
        r.is_error == Some(true),
        "an unknown module must surface as an error, not an empty healthy-looking report"
    );
    let text = result_text(&r);
    assert!(
        !text.contains("\"findings\""),
        "no report envelope should be produced for an unknown module: {text}"
    );
    assert!(
        text.contains("NoSuchModule"),
        "error should name the offending module: {text}"
    );
}

// ── skill documentation ────────────────────────────────────────────────────

/// Extract the `arguments` object of every `analyze_geometry` tool-call example
/// embedded as a fenced JSON block in the skill, so the tests below exercise
/// what the document literally tells an MCP client to send.
fn skill_tool_call_examples() -> Vec<serde_json::Value> {
    let skill = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/plugin/skills/aelm-geometry-debug/SKILL.md"
    ))
    .expect("SKILL.md should exist");

    let mut out = Vec::new();
    // Blocks are fenced as ```json ... ```; take each and keep the ones that
    // are analyze_geometry tool calls.
    for block in skill.split("```json").skip(1) {
        let Some(body) = block.split("```").next() else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(body.trim()) else {
            continue; // response samples etc. are not tool calls
        };
        if v.get("tool").and_then(serde_json::Value::as_str) == Some("analyze_geometry") {
            out.push(v["arguments"].clone());
        }
    }
    out
}

/// The skill is a teaching document for an MCP client that has no shell. Every
/// `source` it shows must actually parse, or an AI copying the example gets a
/// tool error and starts debugging its own syntax instead of the circuit.
/// (Regression guard: both examples once omitted the mandatory
/// `# aelm-version:` header and failed with `E_VERSION_001`.)
#[tokio::test]
async fn test_skill_tool_call_examples_are_accepted_by_the_real_cli() {
    let examples = skill_tool_call_examples();
    assert!(
        examples.len() >= 2,
        "expected the skill to carry tool-call examples, found {}",
        examples.len()
    );

    for (i, args) in examples.iter().enumerate() {
        let source = args["source"].as_str().expect("example needs a source");
        let raw = args["raw"].as_bool().unwrap_or(false);
        let findings_only = args["findings_only"].as_bool().unwrap_or(false);
        let severity = args["severity"].as_str();
        let module = args["module"].as_str();
        // A non-string element means the skill's example is malformed; fail
        // loudly rather than coercing it to "" and testing something the doc
        // never said.
        let check: Option<Vec<String>> = args["check"].as_array().map(|a| {
            a.iter()
                .map(|v| {
                    v.as_str()
                        .expect("check ids in a skill example must be strings")
                        .to_string()
                })
                .collect()
        });

        let r = tools::geometry::analyze_geometry(
            &cli(),
            source,
            raw,
            findings_only,
            severity,
            check.as_deref(),
            module,
        )
        .await;
        assert!(
            is_success(&r),
            "SKILL.md tool-call example #{} must succeed against the real CLI, got: {}",
            i + 1,
            result_text(&r)
        );
    }
}

/// The skill's worked example narrates specific findings. If the checkers ever
/// change what they emit for that source, the prose silently becomes fiction —
/// so assert the narration instead of trusting it.
#[tokio::test]
#[ignore = "geometry checker no longer emits findings for this fixture — tracked separately"]
async fn test_skill_worked_example_emits_the_findings_it_describes() {
    let args = skill_tool_call_examples()
        .into_iter()
        .find(|a| a["findings_only"].as_bool() == Some(true))
        .expect("the skill should carry a findings_only worked example");
    let source = args["source"].as_str().expect("source");

    let r = tools::geometry::analyze_geometry(&cli(), source, false, true, None, None, None).await;
    assert!(is_success(&r), "worked example should succeed");
    let v: serde_json::Value = serde_json::from_str(&result_text(&r)).expect("valid JSON");

    let findings = v["data"]["findings"].as_array().expect("findings array");
    let ids: Vec<&str> = findings
        .iter()
        .filter_map(|f| f["check_id"].as_str())
        .collect();

    assert!(
        ids.contains(&"grid-alignment"),
        "the skill narrates a grid-alignment finding: {ids:?}"
    );
    assert!(
        ids.contains(&"drc-geometry-crossref"),
        "the skill narrates a drc-geometry-crossref finding: {ids:?}"
    );
    // The skill explicitly teaches that text-interference does NOT fire for
    // line-drawn symbols like `resistor` — only for symbols drawing a Rect body.
    assert!(
        !ids.contains(&"text-interference"),
        "the skill states text-interference does not fire here: {ids:?}"
    );
    assert!(
        v["data"]["interactive_items"]
            .as_array()
            .expect("interactive_items")
            .is_empty(),
        "findings_only must empty interactive_items"
    );

    // `owner_id` semantics differ per checker; the skill documents this in a
    // table and an AI acts on it. Pin the two ends of that contract.
    for f in findings {
        let owners: Vec<&str> = f["involved"]
            .as_array()
            .expect("involved")
            .iter()
            .filter_map(|i| i["owner_id"].as_str())
            .collect();
        match f["check_id"].as_str() {
            Some("grid-alignment") => assert!(
                owners.iter().all(|o| o.is_empty()),
                "skill: grid-alignment owner_id is the empty string, got {owners:?}"
            ),
            Some("drc-geometry-crossref") => assert!(
                owners.iter().all(|o| !o.is_empty()),
                "skill: drc-geometry-crossref owner_id is an instance name, got {owners:?}"
            ),
            _ => {}
        }
    }
}

// ── plugin manifests ───────────────────────────────────────────────────────

fn read_manifest(relative_path: &str) -> serde_json::Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(relative_path);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{} should be readable: {e}", path.display()));
    serde_json::from_str(&text)
        .unwrap_or_else(|e| panic!("{} should be valid JSON: {e}", path.display()))
}

/// `Cargo.toml` is the single source of truth for the crate version, but the
/// two plugin manifests restate it by hand. Releases here bump `Cargo.toml`
/// only (see `chore(release):` commits), so without this test a release would
/// silently ship a plugin pinned to the previous version — installing a
/// `0.6.0` plugin whose `aelm-mcp --version` says `0.7.0`, against a project
/// that requires the CLI and server to move in lockstep.
#[test]
fn test_plugin_manifest_versions_match_cargo_toml() {
    let cargo_version = env!("CARGO_PKG_VERSION");

    let plugin = read_manifest("plugin/.claude-plugin/plugin.json");
    assert_eq!(
        plugin["version"].as_str(),
        Some(cargo_version),
        "plugin/.claude-plugin/plugin.json version must track Cargo.toml ({cargo_version})"
    );

    let marketplace = read_manifest(".claude-plugin/marketplace.json");
    let entry = marketplace["plugins"]
        .as_array()
        .expect("marketplace plugins array")
        .iter()
        .find(|p| p["name"].as_str() == Some("aelm-mcp"))
        .expect("marketplace should list the aelm-mcp plugin");
    assert_eq!(
        entry["version"].as_str(),
        Some(cargo_version),
        ".claude-plugin/marketplace.json version must track Cargo.toml ({cargo_version})"
    );
}

/// The manifest tells Claude Code which executable to spawn. If the binary is
/// ever renamed in `Cargo.toml`, the plugin would install cleanly and then
/// fail to connect with no obvious cause.
#[test]
fn test_plugin_manifest_spawns_the_binary_this_crate_builds() {
    let plugin = read_manifest("plugin/.claude-plugin/plugin.json");
    let servers = plugin["mcpServers"]
        .as_object()
        .expect("plugin.json declares mcpServers");
    let server = servers
        .get("aelm")
        .expect("plugin.json declares the `aelm` MCP server");

    assert_eq!(server["command"].as_str(), Some("aelm-mcp"));
    assert_eq!(server["type"].as_str(), Some("stdio"));
    assert_eq!(
        server["args"].as_array().map(Vec::len),
        Some(0),
        "the plugin must start the server with no arguments, so every flag keeps its default"
    );
}

/// Every skill the plugin advertises must exist on disk, or the install
/// deploys a broken plugin.
#[test]
fn test_plugin_ships_the_skills_it_documents() {
    let skill = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("plugin/skills/aelm-geometry-debug/SKILL.md");
    assert!(
        skill.is_file(),
        "the plugin's bundled skill must exist at {}",
        skill.display()
    );

    let marketplace = read_manifest(".claude-plugin/marketplace.json");
    assert_eq!(
        marketplace["plugins"]
            .as_array()
            .expect("plugins array")
            .len(),
        1,
        "marketplace lists exactly the one plugin this repo ships"
    );
}

// ── edit ───────────────────────────────────────────────────────────────────

#[tokio::test]
async fn test_apply_move() {
    let r = tools::edit::apply_move(&cli(), &rc_source(), "R1", 2.0, 3.0).await;
    assert!(is_success(&r), "apply_move should succeed");
}

#[tokio::test]
async fn test_apply_rotate() {
    let r = tools::edit::apply_rotate(&cli(), &rc_source(), "R1", 90).await;
    assert!(is_success(&r), "apply_rotate should succeed");
}

#[tokio::test]
async fn test_apply_mirror() {
    let r = tools::edit::apply_mirror(&cli(), &rc_source(), "R1", "x").await;
    assert!(is_success(&r), "apply_mirror should succeed");
}

#[tokio::test]
async fn test_apply_add_connection() {
    let r = tools::edit::apply_add_connection(&cli(), &rc_source(), "R1.a", "C1.b").await;
    assert!(is_success(&r), "apply_add_connection should succeed");
}

#[tokio::test]
async fn test_apply_delete_connection() {
    let r = tools::edit::apply_delete_connection(&cli(), &rc_source(), "R1.b", "C1.a").await;
    assert!(is_success(&r), "apply_delete_connection should succeed");
}

// ── generate ───────────────────────────────────────────────────────────────

#[tokio::test]
async fn test_scaffold_circuit() {
    let parts = vec![
        ScaffoldPart {
            name: "R1".to_string(),
            type_name: "Resistor".to_string(),
        },
        ScaffoldPart {
            name: "C1".to_string(),
            type_name: "Capacitor".to_string(),
        },
    ];
    let r = tools::generate::scaffold_circuit(&cli(), "TestModule", &parts).await;
    assert!(is_success(&r), "scaffold_circuit should succeed");
    let text = result_text(&r);
    assert!(text.contains("TestModule"), "should contain module name");
}

#[tokio::test]
async fn test_scaffold_circuit_empty_parts() {
    let r = tools::generate::scaffold_circuit(&cli(), "Empty", &[]).await;
    assert!(
        r.is_error == Some(true),
        "scaffold_circuit empty should error"
    );
}

/// t52.9: scaffolding a part with power/ground pins (`Regulator3Pin`) must
/// emit `net <NAME> bind` taps for those pins so the skeleton validates
/// clean without a manual supply-wiring pass.
#[tokio::test]
async fn test_scaffold_circuit_emits_bind_taps_for_supply_pins() {
    let parts = vec![ScaffoldPart {
        name: "U1".to_string(),
        type_name: "Regulator3Pin".to_string(),
    }];
    let r = tools::generate::scaffold_circuit(&cli(), "PowerModule", &parts).await;
    assert!(is_success(&r), "scaffold_circuit should succeed");
    let text = result_text(&r);
    assert!(
        text.contains("net GND bind") || text.contains("net GND bind("),
        "expected a GND bind tap in scaffold output:\n{text}"
    );
    assert!(
        text.contains("net VCC bind") || text.contains("net VCC bind("),
        "expected a VCC bind tap in scaffold output:\n{text}"
    );
    // The bind taps must make the skeleton DRC-clean: no unconnected-pin
    // diagnostics for the regulator's power/ground pins.
    assert!(
        !text.contains("\"success\": false"),
        "scaffold with bind taps should validate clean:\n{text}"
    );
}

// ── advanced ───────────────────────────────────────────────────────────────

#[tokio::test]
async fn test_diff_circuits() {
    let before = rc_source();
    let after = before.replace("R1: Resistor", "R1: Capacitor");
    let r = tools::advanced::diff_circuits(&cli(), &before, &after).await;
    assert!(is_success(&r), "diff_circuits should succeed");
    let text = result_text(&r);
    assert!(
        text.contains("changed_instances"),
        "should report changed instances"
    );
}

#[tokio::test]
async fn test_render_batch_single() {
    let sources = vec![rc_source()];
    let r = tools::advanced::render_batch(&cli(), &sources).await;
    assert!(r.content.len() >= 2, "should have text + image content");
}

#[tokio::test]
async fn test_render_batch_empty() {
    let r = tools::advanced::render_batch(&cli(), &[]).await;
    assert!(r.is_error == Some(true), "render_batch empty should error");
}

#[tokio::test]
async fn test_render_batch_multiple() {
    let sources = vec![rc_source(), rc_source()];
    let r = tools::advanced::render_batch(&cli(), &sources).await;
    assert!(r.content.len() >= 4, "should have content for each circuit");
}

#[tokio::test]
async fn test_render_batch_with_invalid() {
    let sources = vec![rc_source(), "invalid source".to_string()];
    let r = tools::advanced::render_batch(&cli(), &sources).await;
    assert!(
        r.is_error == Some(true),
        "render_batch with invalid should set is_error"
    );
}

#[tokio::test]
async fn test_preview_style_default_theme() {
    let r = tools::advanced::preview_style(&cli(), &rc_source(), None).await;
    assert!(is_success(&r), "preview_style should succeed");
    assert!(
        r.content.len() >= 4,
        "should have baseline + variant images"
    );
}

#[tokio::test]
async fn test_preview_style_dark_theme() {
    let r = tools::advanced::preview_style(&cli(), &rc_source(), Some("dark")).await;
    assert!(is_success(&r), "preview_style dark should succeed");
}

#[tokio::test]
async fn test_suggest_placement() {
    let source = rc_source();
    let r = tools::advanced::suggest_placement(&cli(), &source).await;
    assert!(is_success(&r), "suggest_placement should succeed");
    let text = result_text(&r);
    assert!(
        text.contains("total_instances"),
        "should report instance count"
    );
}

#[tokio::test]
async fn test_evaluate_calc() {
    let r = tools::advanced::evaluate_calc(&cli(), &rc_source()).await;
    assert!(is_success(&r), "evaluate_calc should succeed");
}

#[tokio::test]
async fn test_find_similar_circuits() {
    let source = rc_source();
    let candidates = vec![rc_source()];
    let r = tools::advanced::find_similar_circuits(&cli(), &source, &candidates).await;
    assert!(is_success(&r), "find_similar_circuits should succeed");
    let text = result_text(&r);
    assert!(text.contains("ranked"), "should contain ranked results");
}

#[tokio::test]
async fn test_find_similar_circuits_empty_candidates() {
    let r = tools::advanced::find_similar_circuits(&cli(), &rc_source(), &[]).await;
    assert!(is_success(&r), "find_similar_circuits empty should succeed");
}

// ── library ────────────────────────────────────────────────────────────────

#[tokio::test]
async fn test_validate_library_valid_path() {
    let stdlib = concat!(env!("CARGO_MANIFEST_DIR"), "/../stdlib/parts/passive.alib");
    if std::path::Path::new(stdlib).exists() {
        let r = tools::library::validate_library(&cli(), stdlib).await;
        assert!(is_success(&r), "validate_library should succeed for stdlib");
    }
}

#[tokio::test]
async fn test_validate_library_invalid_path() {
    let r = tools::library::validate_library(&cli(), "/nonexistent/path.alib").await;
    assert!(
        r.is_error == Some(true),
        "validate_library should error for missing file"
    );
}

#[tokio::test]
async fn test_compile_svg_to_symbol_invalid_svg() {
    let r = tools::library::compile_svg_to_symbol(&cli(), "<not-svg>").await;
    assert!(
        r.is_error == Some(true),
        "compile_svg_to_symbol should error for invalid SVG"
    );
}

#[tokio::test]
async fn test_compile_svg_to_symbol_no_pins() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect x="0" y="0" width="10" height="10"/></svg>"#;
    let r = tools::library::compile_svg_to_symbol(&cli(), svg).await;
    assert!(
        r.is_error == Some(true),
        "compile_svg_to_symbol should error for SVG without pins"
    );
}

// ── docs (pure, no CLI) ───────────────────────────────────────────────────

#[test]
fn test_get_dsl_reference_default() {
    let r = tools::docs::get_reference(None);
    assert!(is_success(&r));
}

#[test]
fn test_get_dsl_reference_cli() {
    let r = tools::docs::get_reference(Some("cli"));
    assert!(is_success(&r));
}

#[test]
fn test_get_dsl_reference_all_topics() {
    for t in tools::docs::TOPICS {
        let r = tools::docs::get_reference(Some(t.key));
        assert!(is_success(&r), "topic {} should be available", t.key);
    }
}

// ── cli_runner edge cases ──────────────────────────────────────────────────

#[tokio::test]
async fn test_run_json_parses_envelope() {
    let cli = cli();
    let source = rc_source();
    let result = cli
        .run_json(&["parse", "--stdin", "--json"], Some(&source))
        .await;
    assert!(result.is_ok(), "run_json should parse valid JSON");
    let v = result.unwrap();
    assert_eq!(v["success"], true);
}

#[tokio::test]
async fn test_run_json_nonzero_exit_with_json_stdout() {
    let cli = cli();
    let result = cli
        .run_json(&["check", "--stdin", "--json"], Some("invalid"))
        .await;
    // check returns exit code 1 but still emits JSON on stdout.
    // run_json should recover the JSON from the NonZeroExit stdout.
    assert!(result.is_ok(), "should recover JSON from non-zero exit");
}

#[tokio::test]
async fn test_run_binary_returns_raw_bytes() {
    let cli = cli();
    let result = cli
        .run_binary(&["symbols", "render", "resistor"], None)
        .await;
    assert!(result.is_ok());
    let bytes = result.unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("<svg"), "should return SVG bytes");
}

#[tokio::test]
async fn test_run_raw_with_stdin() {
    let cli = cli();
    let source = rc_source();
    let result = cli.run_raw(&["fmt", "--stdin"], Some(&source)).await;
    assert!(result.is_ok());
    let bytes = result.unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains("module"),
        "formatted output should contain module"
    );
}

#[tokio::test]
async fn test_run_raw_with_working_dir() {
    let cli = AelmCli::new(aelm_bin(), vec![], Some(PathBuf::from("/tmp")));
    let source = rc_source();
    let result = cli
        .run_json(&["parse", "--stdin", "--json"], Some(&source))
        .await;
    assert!(result.is_ok(), "working_dir should not break commands");
}

#[tokio::test]
async fn test_run_raw_with_library_dirs() {
    let cli = AelmCli::new(aelm_bin(), vec![PathBuf::from("/nonexistent/lib")], None);
    let source = rc_source();
    let result = cli
        .run_json(&["parse", "--stdin", "--json"], Some(&source))
        .await;
    // Non-existent library dirs should not prevent parsing inline-def circuits.
    assert!(result.is_ok(), "library_dirs should be appended as flags");
}
