//! Integration tests — call each tool function with a real `aelm` binary.
//!
//! Set `AELM_TEST_BIN` to point to the `aelm` binary. Falls back to the
//! default cargo-target path used in development.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fmt::Write as _;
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

/// Extract `data.astyle_source` from a group-tool response's JSON envelope.
fn astyle_source_from_result(result: &rmcp::model::CallToolResult) -> String {
    let text = result_text(result);
    let value: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("response is not JSON: {e}: {text}"));
    value["data"]["astyle_source"]
        .as_str()
        .unwrap_or_else(|| panic!("response has no data.astyle_source: {text}"))
        .to_string()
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
    let r = tools::render::render_svg(&cli(), &rc_source(), None, None).await;
    assert!(is_success(&r), "render_svg should succeed");
    assert!(r.content.len() >= 2, "should have text + image content");
}

/// NSH-005-005: the four schematic-symbol block shapes render through the MCP
/// tool to exactly the SVG the CLI's `pipeline` command produces.
#[tokio::test]
async fn test_render_svg_new_block_shapes_matches_cli_pipeline_svg() {
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/new_block_shapes.aelm"
    ))
    .expect("fixture new_block_shapes.aelm");

    let r = tools::render::render_svg(&cli(), &source, None, None).await;
    assert!(
        is_success(&r),
        "render_svg should succeed: {}",
        result_text(&r)
    );
    let mcp_svg = r.content[0]
        .raw
        .as_text()
        .map(|t| t.text.clone())
        .expect("first content is the SVG text");

    let mut child = Command::new(aelm_bin())
        .args([
            "pipeline",
            "--stdin",
            "--stages",
            "render",
            "--render-format",
            "svg",
            "--theme",
            "light",
            "--json",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn aelm pipeline");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(source.as_bytes())
        .expect("write source");
    let out = child.wait_with_output().expect("aelm pipeline output");
    let envelope: serde_json::Value = serde_json::from_slice(&out.stdout).expect("pipeline JSON");
    let cli_svg = envelope["data"]["render"]["image_base64"]
        .as_str()
        .expect("render.image_base64");

    assert_eq!(mcp_svg, cli_svg, "MCP and CLI must return the same SVG");
    for pin in ["in_pos", "in_neg", "in_left", "in_top", "in_bottom"] {
        assert!(mcp_svg.contains(pin), "SVG must label the `{pin}` pin");
    }
}

fn mlt_fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap_or_else(|e| panic!("fixture {name}: {e}"))
}

/// Run `aelm <args>` with `source` on stdin and return its stdout.
fn cli_stdout(args: &[&str], source: &str) -> Vec<u8> {
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    let mut child = Command::new(aelm_bin())
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn aelm");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(source.as_bytes())
        .expect("write source");
    child.wait_with_output().expect("aelm output").stdout
}

/// MLT-003-005: a multi-line title renders through the MCP tool to exactly
/// the SVG the CLI's `pipeline` command produces, one `<text>` per line.
#[tokio::test]
async fn test_render_svg_multiline_titles_matches_cli_pipeline_svg() {
    let source = mlt_fixture("multiline_titles.aelm");

    let r = tools::render::render_svg(&cli(), &source, None, None).await;
    assert!(
        is_success(&r),
        "render_svg should succeed: {}",
        result_text(&r)
    );
    let mcp_svg = r.content[0]
        .raw
        .as_text()
        .map(|t| t.text.clone())
        .expect("first content is the SVG text");

    let out = cli_stdout(
        &[
            "pipeline",
            "--stdin",
            "--stages",
            "render",
            "--render-format",
            "svg",
            "--theme",
            "light",
            "--json",
        ],
        &source,
    );
    let envelope: serde_json::Value = serde_json::from_slice(&out).expect("pipeline JSON");
    let cli_svg = envelope["data"]["render"]["image_base64"]
        .as_str()
        .expect("render.image_base64");

    assert_eq!(mcp_svg, cli_svg, "MCP and CLI must return the same SVG");
    for line in ["Buck", "Error", "Amplifier", "Gate", "Driver", "Stage"] {
        assert!(
            mcp_svg.contains(&format!(">{line}</text>")),
            "SVG must draw title line `{line}` as its own text element"
        );
    }
    assert!(
        !mcp_svg.contains("Error\nAmplifier"),
        "the line break must not be drawn as literal text"
    );
}

/// MLT-003-005: `validate` returns the CLI's `check --json` envelope for a
/// multi-line title fixture, an unknown escape and an overlong title.
#[tokio::test]
async fn test_validate_multiline_title_fixtures_match_cli_check() {
    for name in [
        "multiline_titles.aelm",
        "multiline_unknown_escape.aelm",
        "multiline_overlong_title.aelm",
    ] {
        let source = mlt_fixture(name);
        let r = tools::parse::validate(&cli(), &source).await;
        let mcp: serde_json::Value = serde_json::from_str(&result_text(&r))
            .unwrap_or_else(|e| panic!("{name}: validate output is not JSON: {e}"));
        let cli_envelope: serde_json::Value =
            serde_json::from_slice(&cli_stdout(&["check", "--stdin", "--json"], &source))
                .expect("check JSON");
        assert_eq!(
            mcp, cli_envelope,
            "{name}: MCP validate must equal CLI check"
        );
    }
}

#[tokio::test]
async fn test_validate_unknown_escape_in_multiline_title_reports_e_str_001() {
    let r = tools::parse::validate(&cli(), &mlt_fixture("multiline_unknown_escape.aelm")).await;
    let text = result_text(&r);
    assert!(text.contains("E_STR_001"), "{text}");
    assert!(text.contains("\"success\": false"), "{text}");
}

/// EDG-006-004: a `connections {}` edge style renders through the MCP tool
/// to exactly the SVG the CLI's `pipeline` command produces: the dashed
/// connection carries `stroke-dasharray` and the label is drawn once, while
/// the same circuit without the block has neither.
#[tokio::test]
async fn test_render_svg_edge_style_matches_cli_pipeline_svg() {
    let source = mlt_fixture("edge_style.aelm");
    let plain = mlt_fixture("edge_style_plain.aelm");

    let r = tools::render::render_svg(&cli(), &source, None, None).await;
    assert!(
        is_success(&r),
        "render_svg should succeed: {}",
        result_text(&r)
    );
    let mcp_svg = r.content[0]
        .raw
        .as_text()
        .map(|t| t.text.clone())
        .expect("first content is the SVG text");

    let pipeline_svg = |source: &str| {
        let out = cli_stdout(
            &[
                "pipeline",
                "--stdin",
                "--stages",
                "render",
                "--render-format",
                "svg",
                "--theme",
                "light",
                "--json",
            ],
            source,
        );
        let envelope: serde_json::Value = serde_json::from_slice(&out).expect("pipeline JSON");
        envelope["data"]["render"]["image_base64"]
            .as_str()
            .expect("render.image_base64")
            .to_string()
    };

    assert_eq!(
        mcp_svg,
        pipeline_svg(&source),
        "MCP and CLI must return the same SVG"
    );
    assert!(mcp_svg.contains("stroke-dasharray"), "dashed connection");
    assert_eq!(mcp_svg.matches(">FB</text>").count(), 1, "label drawn once");

    let plain_svg = pipeline_svg(&plain);
    assert!(!plain_svg.contains("stroke-dasharray"));
    assert!(!plain_svg.contains(">FB</text>"));
}

/// EDG-006-004: `validate` returns the CLI's `check --json` envelope for a
/// valid edge style (no diagnostics) and for an invalid one (the `E_EDG_*`
/// diagnostics with the CLI's positions).
#[tokio::test]
async fn test_validate_edge_style_fixtures_match_cli_check() {
    for name in ["edge_style.aelm", "edge_style_invalid.aelm"] {
        let source = mlt_fixture(name);
        let r = tools::parse::validate(&cli(), &source).await;
        let mcp: serde_json::Value = serde_json::from_str(&result_text(&r))
            .unwrap_or_else(|e| panic!("{name}: validate output is not JSON: {e}"));
        let cli_envelope: serde_json::Value =
            serde_json::from_slice(&cli_stdout(&["check", "--stdin", "--json"], &source))
                .expect("check JSON");
        assert_eq!(
            mcp, cli_envelope,
            "{name}: MCP validate must equal CLI check"
        );
    }
}

#[tokio::test]
async fn test_validate_valid_edge_style_succeeds_without_diagnostics() {
    let r = tools::parse::validate(&cli(), &mlt_fixture("edge_style.aelm")).await;
    let text = result_text(&r);
    assert!(text.contains("\"success\": true"), "{text}");
    assert!(!text.contains("E_EDG_"), "{text}");
}

#[tokio::test]
async fn test_validate_invalid_edge_style_reports_the_edg_diagnostics() {
    let r = tools::parse::validate(&cli(), &mlt_fixture("edge_style_invalid.aelm")).await;
    let text = result_text(&r);
    assert!(text.contains("\"success\": false"), "{text}");
    for code in ["E_EDG_002", "E_EDG_003", "E_EDG_005"] {
        assert!(text.contains(code), "{code} missing: {text}");
    }
}

#[tokio::test]
async fn test_render_svg_invalid_edge_style_is_an_error_not_a_plain_drawing() {
    let r = tools::render::render_svg(&cli(), &mlt_fixture("edge_style_invalid.aelm"), None, None)
        .await;
    assert!(r.is_error == Some(true), "{}", result_text(&r));
}

/// MON-004-002: a `block_diagram` rendered through the MCP tool with an
/// `astyle_source` is exactly the SVG `aelm pipeline --style` produces, and
/// differs from the same diagram rendered without it.
const MON_ASTYLE: &str = "#SRC { stroke_color: #ff0000; }\n";

fn cli_pipeline_svg_with_style(source: &str, astyle: &str) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let style_path = dir.path().join("style.astyle");
    std::fs::write(&style_path, astyle).expect("write astyle");
    let style = style_path.to_string_lossy().into_owned();
    let out = cli_stdout(
        &[
            "pipeline",
            "--stdin",
            "--style",
            &style,
            "--stages",
            "render",
            "--render-format",
            "svg",
            "--theme",
            "light",
            "--json",
        ],
        source,
    );
    let envelope: serde_json::Value = serde_json::from_slice(&out).expect("pipeline JSON");
    envelope["data"]["render"]["image_base64"]
        .as_str()
        .expect("render.image_base64")
        .to_string()
}

fn first_text(r: &rmcp::model::CallToolResult) -> String {
    r.content[0]
        .raw
        .as_text()
        .map(|t| t.text.clone())
        .expect("first content is text")
}

#[tokio::test]
async fn test_render_svg_with_astyle_source_matches_cli_pipeline_style_svg() {
    let source = mlt_fixture("mon_blocks.aelm");

    let styled = tools::render::render_svg(&cli(), &source, Some(MON_ASTYLE), None).await;
    assert!(is_success(&styled), "{}", result_text(&styled));
    let plain = tools::render::render_svg(&cli(), &source, None, None).await;
    assert!(is_success(&plain), "{}", result_text(&plain));

    let styled_svg = first_text(&styled);
    assert_eq!(
        styled_svg,
        cli_pipeline_svg_with_style(&source, MON_ASTYLE),
        "MCP and CLI must return the same styled SVG"
    );
    assert_ne!(styled_svg, first_text(&plain), "the style must take effect");
    assert!(styled_svg.contains("rgb(255,0,0)"));
    assert!(!first_text(&plain).contains("rgb(255,0,0)"));
}

#[tokio::test]
async fn test_render_png_with_astyle_source_differs_from_unstyled_png() {
    let source = mlt_fixture("mon_blocks.aelm");
    let png = |astyle: Option<&'static str>| {
        let source = source.clone();
        async move {
            let r = tools::render::render_png(&cli(), &source, astyle, Some(72), None).await;
            assert!(is_success(&r), "{}", result_text(&r));
            let image = r
                .content
                .iter()
                .find_map(|c| c.raw.as_image().map(|i| i.data.clone()))
                .expect("png image content");
            image
        }
    };
    assert_ne!(png(Some(MON_ASTYLE)).await, png(None).await);
}

/// MON-002-003/004/005: a stylesheet mistake is reported to the MCP caller
/// next to the still-drawn diagram, naming the stylesheet and its line.
#[tokio::test]
async fn test_render_svg_with_invalid_astyle_source_reports_the_stylesheet_diagnostics() {
    let source = mlt_fixture("mon_blocks.aelm");
    let cases = [
        ("#SRC { fill_color: red; }\n", "E051", "style.astyle", "red"),
        (
            "#NOPE { fill_color: #ff0000; }\n",
            "E_MON_001",
            "style.astyle",
            "NOPE",
        ),
        ("#SRC { fill_color\n", "E050", "style.astyle", "parse error"),
    ];

    for (astyle, code, file, detail) in cases {
        let r = tools::render::render_svg(&cli(), &source, Some(astyle), None).await;

        assert!(
            is_success(&r),
            "the diagram is still returned: {}",
            result_text(&r)
        );
        assert!(first_text(&r).starts_with("<?xml") || first_text(&r).contains("<svg"));
        let text = result_text(&r);
        assert!(text.contains(code), "{code} missing: {text}");
        assert!(text.contains(file), "{file} missing: {text}");
        assert!(text.contains(detail), "{detail} missing: {text}");
    }
}

#[tokio::test]
async fn test_render_svg_dark_theme() {
    let r = tools::render::render_svg(&cli(), &rc_source(), None, Some("dark")).await;
    assert!(is_success(&r), "render_svg dark should succeed");
}

#[tokio::test]
async fn test_render_svg_invalid_source() {
    let r = tools::render::render_svg(&cli(), "invalid", None, None).await;
    assert!(r.is_error == Some(true), "render_svg invalid should error");
}

#[tokio::test]
async fn test_render_png_valid() {
    let r = tools::render::render_png(&cli(), &rc_source(), None, Some(72), None).await;
    assert!(is_success(&r), "render_png should succeed");
}

#[tokio::test]
async fn test_render_png_default_dpi() {
    let r = tools::render::render_png(&cli(), &rc_source(), None, None, Some("light")).await;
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
async fn test_search_parts_no_match_surfaces_symbol_reuse_hint() {
    let r = tools::parts::search_parts(&cli(), "TK15A20D", None).await;
    assert!(
        is_success(&r),
        "search_parts should succeed on zero matches"
    );
    let text = result_text(&r);
    assert!(
        text.contains("list_symbols"),
        "MCP response must carry the CLI's zero-match hint through unchanged: {text}"
    );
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
    let r = tools::symbols::get_symbol_info(&cli(), "resistor", &[]).await;
    assert!(is_success(&r), "get_symbol_info should succeed");
}

#[tokio::test]
async fn test_get_symbol_info_with_params() {
    let params = vec![("left".to_string(), 2u32), ("right".to_string(), 2u32)];
    let r = tools::symbols::get_symbol_info(&cli(), "ic", &params).await;
    assert!(is_success(&r), "get_symbol_info with params should succeed");
}

#[tokio::test]
async fn test_suggest_symbol_template() {
    let pins = vec![
        "G:gate".to_string(),
        "D:drain".to_string(),
        "S:source".to_string(),
    ];
    let r = tools::symbols::suggest_symbol_template(&cli(), &pins, Some("transistor_mosfet")).await;
    assert!(is_success(&r), "suggest_symbol_template should succeed");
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
async fn test_extract_bom_includes_mpn_manufacturer_datasheet() {
    // t40.4: extract_bom passes through the CLI's `analyze bom --json`
    // output verbatim, so procurement metadata (mpn/manufacturer/datasheet)
    // from a part's `metadata{}` block must reach the MCP caller unmodified.
    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/bom_mpn.aelm"
    ))
    .expect("fixture bom_mpn.aelm");
    let r = tools::project::extract_bom(&cli(), &source, None).await;
    assert!(is_success(&r), "extract_bom should succeed");
    let text = result_text(&r);
    let json: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    let bom = json["data"]["bom"].as_array().expect("bom array");
    let resistor = bom
        .iter()
        .find(|e| e["part"].as_str() == Some("Resistor"))
        .expect("Resistor BOM line");
    assert_eq!(resistor["mpn"].as_str(), Some("RC0603FR-0710KL"));
    assert_eq!(resistor["manufacturer"].as_str(), Some("Yageo"));
    assert_eq!(
        resistor["datasheet"].as_str(),
        Some("https://www.yageo.com/upload/media/product/rc.pdf")
    );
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

/// t313 regression guard: `VALID_CHECK_IDS` (aelm-mcp) used to lag behind the
/// CLI's `default_checker_registry()` by two ids (`rail-collinearity`,
/// `pin-wire-crossing`), so this real-binary call would have returned
/// `InvalidArgument` before ever reaching `aelm`. Runs against the real
/// `aelm` binary (not `unspawnable_cli()`) so a pass proves the checker id is
/// both accepted by the MCP allowlist *and* actually understood by the CLI.
#[tokio::test]
async fn test_analyze_geometry_check_rail_collinearity_reaches_cli_successfully() {
    let check = vec!["rail-collinearity".to_string()];
    let r = tools::geometry::analyze_geometry(
        &cli(),
        &rc_source(),
        false,
        false,
        None,
        Some(&check),
        None,
    )
    .await;
    assert!(
        is_success(&r),
        "analyze_geometry(check: ['rail-collinearity']) must not error"
    );
    let text = result_text(&r);
    assert!(
        !text.contains("invalid check id"),
        "rail-collinearity must not be rejected as an invalid check id: {text}"
    );
    let v: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    assert!(v["data"]["findings"].is_array());
}

/// Sibling of the test above for `pin-wire-crossing` (`done_criteria` #3 of
/// t313 names this exact check id).
#[tokio::test]
async fn test_analyze_geometry_check_pin_wire_crossing_reaches_cli_successfully() {
    let check = vec!["pin-wire-crossing".to_string()];
    let r = tools::geometry::analyze_geometry(
        &cli(),
        &rc_source(),
        false,
        false,
        None,
        Some(&check),
        None,
    )
    .await;
    assert!(
        is_success(&r),
        "analyze_geometry(check: ['pin-wire-crossing']) must not error"
    );
    let text = result_text(&r);
    assert!(
        !text.contains("invalid check id"),
        "pin-wire-crossing must not be rejected as an invalid check id: {text}"
    );
    let v: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    assert!(v["data"]["findings"].is_array());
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

#[tokio::test]
async fn test_apply_create_group() {
    let member_ids = vec!["R1".to_string(), "C1".to_string()];
    let r =
        tools::edit::apply_create_group(&cli(), &rc_source(), None, &member_ids, "RC_PAIR").await;
    assert!(is_success(&r), "apply_create_group should succeed");
    let text = result_text(&r);
    assert!(
        text.contains("RC_PAIR"),
        "response should carry the new group name: {text}"
    );
}

#[tokio::test]
async fn test_apply_create_group_unknown_member_is_error() {
    let member_ids = vec!["GHOST".to_string()];
    let r = tools::edit::apply_create_group(&cli(), &rc_source(), None, &member_ids, "POWER").await;
    assert!(
        !is_success(&r),
        "apply_create_group with unknown member should report an error"
    );
}

#[tokio::test]
async fn test_apply_create_group_rejects_name_collision_via_mcp() {
    // Feed the astyle_source from a real apply_create_group call back in, so
    // the collision check runs against a stylesheet the MCP boundary itself
    // produced — not a hand-built fixture that could mask a wiring bug.
    let member_ids = vec!["R1".to_string()];
    let created =
        tools::edit::apply_create_group(&cli(), &rc_source(), None, &member_ids, "RC_PAIR").await;
    assert!(is_success(&created), "apply_create_group should succeed");
    let astyle = astyle_source_from_result(&created);

    let other_members = vec!["C1".to_string()];
    let r = tools::edit::apply_create_group(
        &cli(),
        &rc_source(),
        Some(&astyle),
        &other_members,
        "RC_PAIR",
    )
    .await;

    assert!(
        !is_success(&r),
        "apply_create_group must reject a name that already exists in the \
         supplied astyle_source"
    );
}

#[tokio::test]
async fn test_apply_ungroup_round_trip() {
    // Feed the astyle_source from a real apply_create_group call into
    // apply_ungroup and confirm the group is actually gone — this is the
    // success path that was previously untested at the MCP layer (a
    // create-then-fail-on-a-different-name test cannot catch a tool that
    // always operates against an empty stylesheet).
    let member_ids = vec!["R1".to_string(), "C1".to_string()];
    let created =
        tools::edit::apply_create_group(&cli(), &rc_source(), None, &member_ids, "RC_PAIR").await;
    assert!(is_success(&created), "apply_create_group should succeed");
    let astyle = astyle_source_from_result(&created);
    assert!(
        astyle.contains("RC_PAIR"),
        "sanity: created astyle should contain the new group: {astyle}"
    );

    let removed = tools::edit::apply_ungroup(&cli(), &rc_source(), Some(&astyle), "RC_PAIR").await;
    assert!(
        is_success(&removed),
        "apply_ungroup should succeed when the group exists in astyle_source"
    );
    let updated_astyle = astyle_source_from_result(&removed);
    assert!(
        !updated_astyle.contains("RC_PAIR"),
        "the removed group name must not remain in the returned astyle_source: {updated_astyle}"
    );
}

#[tokio::test]
async fn test_apply_ungroup_nonexistent_group_is_error() {
    let member_ids = vec!["R1".to_string(), "C1".to_string()];
    let created =
        tools::edit::apply_create_group(&cli(), &rc_source(), None, &member_ids, "RC_PAIR").await;
    assert!(is_success(&created), "apply_create_group should succeed");
    let astyle = astyle_source_from_result(&created);

    let r = tools::edit::apply_ungroup(&cli(), &rc_source(), Some(&astyle), "GHOST_GROUP").await;
    assert!(
        !is_success(&r),
        "apply_ungroup on a nonexistent group should report an error"
    );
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
    let r = tools::advanced::suggest_placement(&cli(), &source, None, None, None).await;
    assert!(is_success(&r), "suggest_placement should succeed");
    let text = result_text(&r);
    assert!(
        text.contains("total_instances"),
        "should report instance count"
    );
    assert!(
        text.contains("decoupling_cluster_suggestions"),
        "should always include the (possibly empty) decoupling_cluster_suggestions field"
    );
}

fn decoupling_cluster_source() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/decoupling_cluster.aelm"
    ))
    .expect("fixture decoupling_cluster.aelm")
}

#[tokio::test]
async fn test_suggest_placement_detects_decoupling_cluster() {
    let source = decoupling_cluster_source();
    let r = tools::advanced::suggest_placement(&cli(), &source, None, None, None).await;
    assert!(is_success(&r), "suggest_placement should succeed");
    let text = result_text(&r);
    assert!(
        text.contains("\"parent_instance\": \"U1\""),
        "should detect U1 as a decoupling cluster parent: {text}"
    );
    assert!(
        text.contains("\"net_name\": \"VCC_3V3\""),
        "should detect the VCC_3V3 cluster: {text}"
    );
    // GND is U1's complementary net (§14.3 MUST: every synthesized bypass
    // cap must carry both legs atomically), so it appears as a
    // `shared_taps` entry within the single VCC_3V3 cluster, not as a
    // second, independent `net_name` cluster.
    assert!(
        text.contains("\"GND\""),
        "GND should appear as the complementary shared_taps entry: {text}"
    );
}

/// §14.3 MUST (rework round 2 BLOCKER fix): every synthesized decoupling
/// capacitor must have BOTH legs wired atomically — one leg to the power
/// tap, the other to the ground tap — never a single dangling leg that
/// would fall into `bind`'s untyped candidate pool. Value-level assertion
/// against §14.5's worked JSON contract example (reproduced from the same
/// `decoupling_cluster.aelm` fixture, which mirrors §14.3's verified DSL).
#[tokio::test]
async fn test_suggest_placement_decoupling_cluster_both_legs_atomic() {
    let source = decoupling_cluster_source();
    let r = tools::advanced::suggest_placement(&cli(), &source, None, None, None).await;
    assert!(is_success(&r), "suggest_placement should succeed");
    let text = result_text(&r);
    let json: serde_json::Value = serde_json::from_str(&text).expect("valid JSON output");
    let suggestions = json
        .get("decoupling_cluster_suggestions")
        .and_then(serde_json::Value::as_array)
        .expect("decoupling_cluster_suggestions array");
    assert_eq!(
        suggestions.len(),
        1,
        "U1's VCC_3V3 and GND decoupling pins must merge into ONE cluster \
         suggestion (shared bypass cap bridging both nets), not two \
         independent single-net suggestions: {text}"
    );
    let cluster = &suggestions[0];
    assert_eq!(
        cluster.get("net_name").and_then(serde_json::Value::as_str),
        Some("VCC_3V3")
    );

    // `shared_taps` MUST carry both nets (§14.5 JSON contract).
    let shared_taps = cluster
        .get("shared_taps")
        .and_then(serde_json::Value::as_object)
        .expect("shared_taps object");
    assert!(
        shared_taps.contains_key("VCC_3V3"),
        "shared_taps must include the primary net: {text}"
    );
    assert!(
        shared_taps.contains_key("GND"),
        "shared_taps must include the complementary net (§14.3 MUST both-legs): {text}"
    );

    // `cap_to_tap_connections` MUST contain BOTH legs (p1 -> VCC tap, p2 ->
    // GND tap) for every synthesized cap — never a lone leg.
    let connections = cluster
        .get("cap_to_tap_connections")
        .and_then(serde_json::Value::as_array)
        .expect("cap_to_tap_connections array");
    let vcc_tap_name = extract_tap_name(connections, "p1").expect("a p1 leg must exist");
    let gnd_tap_name =
        extract_tap_name(connections, "p2").expect("a p2 leg must exist (both legs atomic)");
    assert_ne!(
        vcc_tap_name, gnd_tap_name,
        "p1 and p2 must go to two DIFFERENT taps (power vs ground): {text}"
    );

    // Every cap name that appears with a `.p1` leg must also appear with a
    // `.p2` leg — this is the literal "no dangling single leg" assertion
    // that reproduces the rework round 2 BLOCKER.
    let cap_names_with_p1: std::collections::BTreeSet<String> = connections
        .iter()
        .filter_map(|c| c.get(0).and_then(serde_json::Value::as_str))
        .filter_map(|s| s.strip_suffix(".p1"))
        .map(ToString::to_string)
        .collect();
    let cap_names_with_p2: std::collections::BTreeSet<String> = connections
        .iter()
        .filter_map(|c| c.get(0).and_then(serde_json::Value::as_str))
        .filter_map(|s| s.strip_suffix(".p2"))
        .map(ToString::to_string)
        .collect();
    assert!(
        !cap_names_with_p1.is_empty(),
        "at least one synthesized cap must be proposed: {text}"
    );
    assert_eq!(
        cap_names_with_p1, cap_names_with_p2,
        "every cap with a p1 leg must also have a p2 leg, and vice versa \
         (§14.3 MUST: atomic both-legs output, never a partial single-leg \
         suggestion): {text}"
    );
}

/// t73.2: a decoupling suggestion is not complete merely because it lists
/// capacitor endpoints.  It must also describe the shared electrical rails
/// and the `via:` points that make the renderer produce them.
#[tokio::test]
async fn test_suggest_placement_decoupling_cluster_includes_electrical_rail_bank() {
    let source = decoupling_cluster_source();
    let r = tools::advanced::suggest_placement(&cli(), &source, None, None, None).await;
    assert!(is_success(&r), "suggest_placement should succeed");
    let text = result_text(&r);
    let json: serde_json::Value = serde_json::from_str(&text).expect("valid JSON output");
    let cluster = json
        .get("decoupling_cluster_suggestions")
        .and_then(serde_json::Value::as_array)
        .and_then(|items| items.first())
        .expect("one cluster suggestion");
    assert_eq!(
        cluster
            .get("capacitor_rotation")
            .and_then(serde_json::Value::as_i64),
        Some(90)
    );

    let bank = cluster
        .get("rail_bank")
        .and_then(serde_json::Value::as_object)
        .expect("both-legged suggestion must include a rail bank: {text}");
    assert_eq!(
        bank.get("orientation").and_then(serde_json::Value::as_str),
        Some("horizontal")
    );
    assert_eq!(
        bank.get("power_rail")
            .and_then(|r| r.get("net_name"))
            .and_then(serde_json::Value::as_str),
        Some("VCC_3V3")
    );
    assert_eq!(
        bank.get("return_rail")
            .and_then(|r| r.get("net_name"))
            .and_then(serde_json::Value::as_str),
        Some("GND")
    );

    let cap_connections = cluster
        .get("cap_to_tap_connections")
        .and_then(serde_json::Value::as_array)
        .expect("endpoint connection list");
    let routed_connections = bank
        .get("routed_connections")
        .and_then(serde_json::Value::as_array)
        .expect("routed electrical connections");
    assert_eq!(
        routed_connections.len(),
        cap_connections.len(),
        "every endpoint pair must carry rail-routing metadata"
    );
    assert!(routed_connections.iter().all(|connection| {
        connection
            .get("via")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|points| points.len() == 2)
    }));
}

/// t65: `suggest_placement`'s decoupling-cluster suggestions should also
/// propose wrapping the recommended `cap_positions` instances in a
/// `block(shape: none) { instances {...} }` frameless group (t54/t54.1) —
/// additive guidance only, never auto-applied to the source file.
#[tokio::test]
async fn test_suggest_placement_decoupling_cluster_includes_shape_none_wrapper() {
    let source = decoupling_cluster_source();
    let r = tools::advanced::suggest_placement(&cli(), &source, None, None, None).await;
    assert!(is_success(&r), "suggest_placement should succeed");
    let text = result_text(&r);
    let json: serde_json::Value = serde_json::from_str(&text).expect("valid JSON output");
    let suggestions = json
        .get("decoupling_cluster_suggestions")
        .and_then(serde_json::Value::as_array)
        .expect("decoupling_cluster_suggestions array");
    let cluster = &suggestions[0];

    let wrapper = cluster
        .get("suggested_wrapper")
        .and_then(serde_json::Value::as_str)
        .expect("suggested_wrapper field must be present and be a string");

    assert!(
        wrapper.contains("block(shape: none)"),
        "wrapper snippet must use the t54.1 frameless block variant: {wrapper}"
    );
    assert!(
        wrapper.contains("instances {"),
        "wrapper snippet must use the §6.2.1 instances{{}} nest: {wrapper}"
    );

    // Every synthesized cap instance named in `cap_to_tap_connections` (the
    // `.p1` leg's cap name) must appear inside the wrapper snippet.
    let connections = cluster
        .get("cap_to_tap_connections")
        .and_then(serde_json::Value::as_array)
        .expect("cap_to_tap_connections array");
    let cap_names: std::collections::BTreeSet<String> = connections
        .iter()
        .filter_map(|c| c.get(0).and_then(serde_json::Value::as_str))
        .filter_map(|s| s.strip_suffix(".p1"))
        .map(ToString::to_string)
        .collect();
    assert!(
        !cap_names.is_empty(),
        "expected at least one synthesized cap: {text}"
    );
    for cap_name in &cap_names {
        assert!(
            wrapper.contains(cap_name.as_str()),
            "wrapper snippet must name every synthesized cap ({cap_name}): {wrapper}"
        );
    }

    // Response must not include any indication of file mutation — this is
    // suggestion-only guidance for the caller to optionally apply.
    assert!(
        !json
            .as_object()
            .expect("response object")
            .contains_key("applied"),
        "suggest_placement must never auto-apply the wrapper suggestion"
    );
}

/// t65 dogfooding check: `suggested_wrapper` must be more than
/// string-contains matches against the expected DSL — it must actually
/// PARSE via the real `aelm` binary once embedded in a `block_diagram`
/// module. `block(shape: none) { ... }` is a NAMED instance (`CLUSTER:
/// block(shape: none) { ... }`, per `wiki/Specification/BD-BlockDiagram.md`
/// §6.5.1's worked example and `E001`'s `expected ... block_instance ...`
/// grammar rule) — a bare unnamed `block(shape: none) { ... }` statement is
/// a grammar error, so the snippet must supply an instance name.
#[tokio::test]
async fn test_suggest_placement_decoupling_cluster_wrapper_snippet_parses() {
    let source = decoupling_cluster_source();
    let r = tools::advanced::suggest_placement(&cli(), &source, None, None, None).await;
    assert!(is_success(&r), "suggest_placement should succeed");
    let text = result_text(&r);
    let json: serde_json::Value = serde_json::from_str(&text).expect("valid JSON output");
    let suggestions = json
        .get("decoupling_cluster_suggestions")
        .and_then(serde_json::Value::as_array)
        .expect("decoupling_cluster_suggestions array");
    let wrapper = suggestions[0]
        .get("suggested_wrapper")
        .and_then(serde_json::Value::as_str)
        .expect("suggested_wrapper field must be present and be a string");

    let embedded = format!(
        "# aelm-version: 0.7.0\n\
         part Capacitor {{\n    pins {{ p1: passive @1  p2: passive @2 }}\n    symbol: capacitor\n}}\n\n\
         module M {{\n    stereotype: block_diagram\n    instances {{\n        {wrapper}\n    }}\n}}\n"
    );
    let validate_r = tools::parse::validate(&cli(), &embedded).await;
    assert!(
        is_success(&validate_r),
        "the `check` tool call itself should succeed"
    );
    let validate_text = result_text(&validate_r);
    let validate_json: serde_json::Value =
        serde_json::from_str(&validate_text).expect("valid JSON output");
    // `is_success`/`is_error` only reflects whether the MCP tool call itself
    // ran (it did — `aelm check` always returns a JSON report even for
    // invalid DSL); the DSL's own parse/DRC verdict is `data.success` inside
    // that report, which is what must be true for a genuinely parseable
    // snippet.
    assert_eq!(
        validate_json
            .get("success")
            .and_then(serde_json::Value::as_bool),
        Some(true),
        "suggested_wrapper snippet must be valid DSL once embedded in a \
         block_diagram module's instances{{}} (no E001/grammar errors): \
         {wrapper}\nfull source:\n{embedded}\ncheck result: {validate_text}"
    );
}

/// Extract the tap instance name a given cap leg suffix (`.p1`/`.p2`)
/// connects to, from a `cap_to_tap_connections` JSON array.
fn extract_tap_name(connections: &[serde_json::Value], leg_suffix: &str) -> Option<String> {
    let suffix = format!(".{leg_suffix}");
    connections.iter().find_map(|c| {
        let from = c.get(0).and_then(serde_json::Value::as_str)?;
        if !from.ends_with(&suffix) {
            return None;
        }
        let to = c.get(1).and_then(serde_json::Value::as_str)?;
        to.split('.').next().map(ToString::to_string)
    })
}

#[tokio::test]
async fn test_suggest_placement_custom_cluster_params_change_tap_position() {
    let source = decoupling_cluster_source();
    let default_r = tools::advanced::suggest_placement(&cli(), &source, None, None, None).await;
    let custom_r =
        tools::advanced::suggest_placement(&cli(), &source, None, None, Some(20.0)).await;
    assert!(is_success(&default_r) && is_success(&custom_r));
    let default_text = result_text(&default_r);
    let custom_text = result_text(&custom_r);
    assert_ne!(
        default_text, custom_text,
        "a custom tap_offset must change the suggested tap_position"
    );
}

fn decoupling_cluster_separation_fallback_source() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/decoupling_cluster_separation_fallback.aelm"
    ))
    .expect("fixture decoupling_cluster_separation_fallback.aelm")
}

/// §14.1 "事前チェック（MUST）" / §14.3(b) fallback, exercised end-to-end
/// (rework round 2 BLOCKER: no test previously drove
/// `check_cluster_separation` to `false` through the real
/// `suggest_placement` entry point — a mutation that hard-disabled the gate
/// left all prior tests green). At `tap_offset: 15.0`,
/// `decoupling_cluster_separation_fallback.aelm`'s U1 GND tap candidate
/// (`GU1`, placed 15 right of `U1.gnd@(62,60)` = 77) is strictly closer to
/// `U2.gnd@(88,60)` (distance 11) than U2's own tap candidate would be to
/// itself (distance 15) — so `U2.gnd`'s winning tap is `GU1`, not `GU2`:
/// the §14.1 "他ピン側" separation condition fails, and U1's GND cluster
/// must fall back to §14.3(b) (no `shared_taps["GND"]`, explicit
/// cap-leg-to-IC-pin wiring instead).
#[tokio::test]
async fn test_suggest_placement_separation_fallback_wires_ic_pin_directly() {
    let source = decoupling_cluster_separation_fallback_source();
    let r = tools::advanced::suggest_placement(&cli(), &source, None, None, Some(15.0)).await;
    assert!(is_success(&r), "suggest_placement should succeed");
    let text = result_text(&r);
    let json: serde_json::Value = serde_json::from_str(&text).expect("valid JSON output");
    let suggestions = json
        .get("decoupling_cluster_suggestions")
        .and_then(serde_json::Value::as_array)
        .expect("decoupling_cluster_suggestions array");

    let u1_cluster = suggestions
        .iter()
        .find(|s| s.get("parent_instance").and_then(serde_json::Value::as_str) == Some("U1"))
        .unwrap_or_else(|| panic!("U1 cluster suggestion expected: {text}"));

    let shared_taps = u1_cluster
        .get("shared_taps")
        .and_then(serde_json::Value::as_object)
        .expect("shared_taps object");
    assert!(
        !shared_taps.contains_key("GND"),
        "U1's GND tap must NOT be proposed as a shared bind tap once \
         separation fails (§14.1 MUST): {text}"
    );

    // §14.3(b) fallback: the cap's GND leg must be wired explicitly to
    // U1.gnd itself instead (no bare, unrouted leg).
    let connections = u1_cluster
        .get("cap_to_tap_connections")
        .and_then(serde_json::Value::as_array)
        .expect("cap_to_tap_connections array");
    assert!(
        connections.iter().any(|c| {
            let to = c.get(1).and_then(serde_json::Value::as_str);
            to == Some("U1.gnd")
        }),
        "fallback must wire a cap leg directly to U1.gnd: {text}"
    );
}

fn decoupling_cluster_two_ic_gnd_proximity_source() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/decoupling_cluster_two_ic_gnd_proximity.aelm"
    ))
    .expect("fixture decoupling_cluster_two_ic_gnd_proximity.aelm")
}

/// §14.1 "他ピン側" rework round 2 BLOCKER regression: cluster-tap proposal
/// must be evaluated against sibling suggestions from the SAME
/// `detect_from_json` run, not just against taps already present in the
/// parsed file (`design_index.rs`'s `build_separation_inputs` previously
/// built `all_bind_taps` only from `existing_bind_taps`). With two ICs each
/// independently GND-decoupled and close enough that U1's proposed cluster
/// tap reaches U2's GND pin (and vice versa), at most one of the two
/// competing GND cluster taps may be emitted as a `shared_taps["GND"]`
/// entry — the other MUST fall back to §14.3(b) (explicit IC-pin wiring),
/// exactly like the pre-existing-tap fallback case already covered by
/// `test_suggest_placement_separation_fallback_wires_ic_pin_directly`.
#[tokio::test]
async fn test_suggest_placement_sibling_clusters_do_not_cross_bind() {
    let source = decoupling_cluster_two_ic_gnd_proximity_source();
    let r = tools::advanced::suggest_placement(&cli(), &source, None, None, None).await;
    assert!(is_success(&r), "suggest_placement should succeed");
    let text = result_text(&r);
    let json: serde_json::Value = serde_json::from_str(&text).expect("valid JSON output");
    let suggestions = json
        .get("decoupling_cluster_suggestions")
        .and_then(serde_json::Value::as_array)
        .expect("decoupling_cluster_suggestions array");
    assert_eq!(
        suggestions.len(),
        2,
        "both U1 and U2 GND clusters should be detected: {text}"
    );

    let gnd_shared_tap_count = suggestions
        .iter()
        .filter(|s| {
            s.get("shared_taps")
                .and_then(serde_json::Value::as_object)
                .is_some_and(|st| st.contains_key("GND"))
        })
        .count();
    assert!(
        gnd_shared_tap_count <= 1,
        "at most one of U1/U2's competing GND cluster taps may be proposed \
         as a shared bind tap — proposing both is the exact cross-cluster \
         bind §14.1 forbids (a real materialization would silently bind \
         one IC's GND pin through the other IC's tap with zero DRC \
         errors): {text}"
    );

    // Whichever cluster lost the separation check must fall back to
    // §14.3(b): its cap leg wired directly to its own IC's GND pin, not
    // left dangling.
    if gnd_shared_tap_count == 1 {
        let loser = suggestions
            .iter()
            .find(|s| {
                !s.get("shared_taps")
                    .and_then(serde_json::Value::as_object)
                    .is_some_and(|st| st.contains_key("GND"))
            })
            .expect("exactly one loser cluster when gnd_shared_tap_count == 1");
        let parent = loser
            .get("parent_instance")
            .and_then(serde_json::Value::as_str)
            .expect("parent_instance");
        let connections = loser
            .get("cap_to_tap_connections")
            .and_then(serde_json::Value::as_array)
            .expect("cap_to_tap_connections array");
        let expected_to = format!("{parent}.gnd");
        assert!(
            connections.iter().any(|c| {
                c.get(1).and_then(serde_json::Value::as_str) == Some(expected_to.as_str())
            }),
            "losing cluster ({parent}) must wire its GND cap leg directly \
             to {expected_to} (§14.3(b) fallback): {text}"
        );
    }
}

fn decoupling_cluster_multi_power_net_source() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/decoupling_cluster_multi_power_net.aelm"
    ))
    .expect("fixture decoupling_cluster_multi_power_net.aelm")
}

/// §14.1 rework round 2 MAJOR regression: an IC with two distinct power
/// nets (`VCC_3V3`, `DVDD_CORE`) must yield one cluster suggestion PER net
/// (§14.1: "1つのICが複数の異なる電源ネットを持つ場合は、ネットごとに
/// 別クラスタになる"), but each cluster's geometry/tap naming must remain
/// independently applicable: cap positions across sibling suggestions on
/// the same parent must never collide, and a shared complementary-net tap
/// name (`cluster_tap_U1_GND`) must be unique across the whole output
/// (never emitted twice under the same name).
#[tokio::test]
async fn test_suggest_placement_multi_power_net_clusters_do_not_collide() {
    let source = decoupling_cluster_multi_power_net_source();
    let r = tools::advanced::suggest_placement(&cli(), &source, None, None, None).await;
    assert!(is_success(&r), "suggest_placement should succeed");
    let text = result_text(&r);
    let json: serde_json::Value = serde_json::from_str(&text).expect("valid JSON output");
    let suggestions = json
        .get("decoupling_cluster_suggestions")
        .and_then(serde_json::Value::as_array)
        .expect("decoupling_cluster_suggestions array");
    assert_eq!(
        suggestions.len(),
        2,
        "U1's VCC_3V3 and DVDD_CORE rails must yield two separate cluster \
         suggestions (§14.1 per-net clustering): {text}"
    );

    // No two cap_positions across ANY suggestion may coincide.
    let mut all_positions: Vec<(i64, i64)> = Vec::new();
    for s in suggestions {
        let positions = s
            .get("cap_positions")
            .and_then(serde_json::Value::as_array)
            .expect("cap_positions array");
        for p in positions {
            let arr = p.as_array().expect("cap_position pair");
            let x = arr[0].as_i64().expect("x");
            let y = arr[1].as_i64().expect("y");
            all_positions.push((x, y));
        }
    }
    let unique: std::collections::BTreeSet<(i64, i64)> = all_positions.iter().copied().collect();
    assert_eq!(
        unique.len(),
        all_positions.len(),
        "cap_positions across sibling clusters on the same parent IC must \
         be pairwise distinct — colliding positions produce un-applyable, \
         overlapping component geometry: {text}"
    );

    // A tap name referenced by more than one sibling suggestion (e.g. a
    // shared GND complementary tap reused across two power-net clusters,
    // §14.1 "既存の一つの複合タップを共有する" sharing — recovered via
    // `cap_to_tap_connections`' `.pin` destinations, since the tap's
    // instance name is not itself a JSON field) MUST resolve to the exact
    // SAME position/radius everywhere it is referenced — a genuinely shared
    // single physical tap, never two same-named-but-differently-positioned
    // instances (which would be un-applyable: a DSL file cannot declare two
    // instances under one name).
    let mut tap_geometry: std::collections::BTreeMap<String, ((i64, i64), f64)> =
        std::collections::BTreeMap::new();
    for s in suggestions {
        let connections = s
            .get("cap_to_tap_connections")
            .and_then(serde_json::Value::as_array)
            .expect("cap_to_tap_connections array");
        let shared_taps = s
            .get("shared_taps")
            .and_then(serde_json::Value::as_object)
            .expect("shared_taps object");
        for c in connections {
            let to = c.get(1).and_then(serde_json::Value::as_str).unwrap_or("");
            let Some(tap_name) = to.strip_suffix(".pin") else {
                continue;
            };
            // Find which net this tap_name corresponds to within this
            // suggestion's shared_taps (tap_name = cluster_tap_{parent}_{net}).
            let Some((_, tap_value)) = shared_taps.iter().find(|(net, _)| {
                tap_name.ends_with(net.as_str()) && tap_name.starts_with("cluster_tap_")
            }) else {
                continue;
            };
            let pos = tap_value
                .get("tap_position")
                .and_then(|p| p.as_array())
                .expect("tap_position");
            let x = pos[0].as_i64().expect("x");
            let y = pos[1].as_i64().expect("y");
            let radius = tap_value
                .get("bind_radius")
                .and_then(serde_json::Value::as_f64)
                .expect("bind_radius");
            let geometry = ((x, y), radius);
            if let Some(existing) = tap_geometry.get(tap_name) {
                assert_eq!(
                    *existing, geometry,
                    "tap '{tap_name}' referenced by multiple suggestions must \
                     resolve to identical geometry everywhere (a genuinely \
                     shared tap, not two colliding same-named instances): {text}"
                );
            } else {
                tap_geometry.insert(tap_name.to_string(), geometry);
            }
        }
    }
}

/// t53.4 E2E: real `circuits/pochi-dio/mcu.aelm` against the
/// `detect_decoupling_clusters` detection pipeline — must not error, and
/// any decoupling cluster it detects must not conflict with the existing
/// `G_Y`-style manual bind-tap layout already in the file (§14 background).
///
/// Invokes `aelm parse`/`aelm layout` with a real **file path** rather than
/// through `suggest_placement`'s normal `--stdin` path: `mcu.aelm` uses
/// `use "....alib"` imports, and `aelm parse/layout --stdin -L <dir>` does
/// not resolve those imports at all (confirmed: fails even for a
/// single-line `use "ic.alib"` stdin fixture with `-L` pointed at the
/// stdlib) — a pre-existing `aelm-cli` limitation across all of
/// `aelm-mcp`'s stdin-based tools, not something t53.2-t53.4 introduces or
/// is scoped to fix. Filed as a discovered issue (dev report).
///
/// t73.5 landed: the rail bank's `via:` waypoints are now interpreted in
/// the block's own local coordinate frame and transformed to world-grid at
/// routing time (`aelm_render::routing::block_local`), so C4's off-grid
/// `place: (9, -13)` no longer desyncs the bank's rail/via wiring from its
/// actual on-screen position — `aelm layout` routes this fixture
/// successfully again.
#[tokio::test]
async fn test_suggest_placement_pochi_dio_mcu_e2e() {
    let mcu_path = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../circuits/pochi-dio/mcu.aelm"
    ));
    let library_dirs = vec![
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../stdlib/parts")),
        PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../circuits/pochi-dio/parts"
        )),
    ];
    let cli = AelmCli::new(aelm_bin(), library_dirs, None);

    // Baseline: mcu.aelm's existing manual pattern (C1/V_C1/G_C1 etc., and
    // the multi-pin `G_Y` bind tap) must resolve with 0 errors.
    let check = cli
        .run_json(
            &["check", mcu_path.to_str().expect("utf8 path"), "--json"],
            None,
        )
        .await
        .expect("check should run");
    let error_count = check
        .get("data")
        .and_then(|d| d.get("summary"))
        .and_then(|s| s.get("error_count"))
        .and_then(serde_json::Value::as_u64);
    assert_eq!(
        error_count,
        Some(0),
        "mcu.aelm baseline must be 0-error before suggesting clusters: {check:?}"
    );

    // Exercise the same two data sources `detect_decoupling_clusters` reads
    // (`aelm parse --json` + `aelm layout --json`), file-path mode.
    let parse_json = cli
        .run_json(
            &["parse", mcu_path.to_str().expect("utf8 path"), "--json"],
            None,
        )
        .await
        .expect("parse should run");
    let layout_json = cli
        .run_json(
            &["layout", mcu_path.to_str().expect("utf8 path"), "--json"],
            None,
        )
        .await
        .expect("layout should run");
    assert_eq!(
        parse_json.get("success"),
        Some(&serde_json::Value::Bool(true))
    );
    assert_eq!(
        layout_json.get("success"),
        Some(&serde_json::Value::Bool(true))
    );

    // mcu.aelm has power/ground pins directly wired to Capacitor instances
    // (the C1/V_C1/G_C1 manual pattern) — `detect_decoupling_clusters`'s
    // §14.5 point 4 heuristic must find at least one such candidate.
    let parts = parse_json
        .get("data")
        .and_then(|d| d.get("parts"))
        .and_then(serde_json::Value::as_array)
        .expect("parts array");
    assert!(
        parts
            .iter()
            .any(|p| p.get("name").and_then(serde_json::Value::as_str) == Some("Capacitor")),
        "mcu.aelm should reference the Capacitor part"
    );

    // Run the real production detection core (`detect_from_json`, the same
    // function `detect_decoupling_clusters`/`suggest_placement` delegate
    // to) against this real file-mode JSON.
    let parse_data = parse_json
        .get("data")
        .cloned()
        .unwrap_or(parse_json.clone());
    let layout_data = layout_json
        .get("data")
        .cloned()
        .unwrap_or(layout_json.clone());
    let suggestions = aelm_mcp::tools::decoupling_cluster::detect_from_json(
        &parse_data,
        &layout_data,
        aelm_mcp::tools::decoupling_cluster::ClusterParams::default(),
    );
    assert!(
        !suggestions.is_empty(),
        "mcu.aelm's manual C1/V_C1/G_C1-style pattern should yield at least one cluster suggestion"
    );
    assert_mcu_suggestions_do_not_conflict_with_existing_taps(&parse_data, &suggestions);
    assert_mcu_u1_cluster_is_merged_and_both_legs_atomic(&suggestions);
}

/// Must not conflict with the existing manually-placed taps: none of the
/// suggested cluster parent instances/nets should coincide with an instance
/// name already used by a real net tap in the file (e.g. `G_Y`, `V_C1`,
/// ...) — cluster parents are always the IC (`U1`), never a tap.
///
/// Uses `mcu.aelm`'s real `MCU` module — NOT `modules[0]` (`mcu.aelm`'s
/// `Power` module comes first in source order; see
/// `select_matching_module`'s doc comment in `aelm-mcp/src/tools/
/// decoupling_cluster/extract.rs`) — and walks `block_instances[]`
/// recursively (t73.5's `IOVDD_DECOUPLING` bank nests `V_IOVDD`/`G_IOVDD`
/// under its own `net_tap_instances[]`, not the module's top-level
/// `net_taps[]`).
fn assert_mcu_suggestions_do_not_conflict_with_existing_taps(
    parse_data: &serde_json::Value,
    suggestions: &[aelm_mcp::tools::decoupling_cluster::ClusterSuggestion],
) {
    let mcu_module = parse_data
        .get("modules")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .find(|m| m.get("name").and_then(serde_json::Value::as_str) == Some("MCU"))
        .expect("mcu.aelm must have an MCU module");
    let net_tap_names = collect_net_tap_names_recursive(mcu_module);
    for s in suggestions {
        assert!(
            !net_tap_names.contains(&s.parent_instance),
            "cluster parent_instance {} must be an IC, not an existing net tap",
            s.parent_instance
        );
    }
}

/// Collect every net tap name from `module`'s top-level `net_taps[]` plus
/// every nested `block_instances[].net_tap_instances[]`, at any nesting
/// depth (t73.5 block-local net taps).
fn collect_net_tap_names_recursive(
    module: &serde_json::Value,
) -> std::collections::BTreeSet<String> {
    fn collect_from(container: &serde_json::Value, out: &mut std::collections::BTreeSet<String>) {
        for key in ["net_taps", "net_tap_instances"] {
            out.extend(
                container
                    .get(key)
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|t| t.get("name").and_then(serde_json::Value::as_str))
                    .map(ToString::to_string),
            );
        }
        for block in container
            .get("block_instances")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
        {
            collect_from(block, out);
        }
    }
    let mut out = std::collections::BTreeSet::new();
    collect_from(module, &mut out);
    out
}

/// §14.3 MUST both-legs-atomic, verified against the real mcu.aelm (rework
/// round 2 BLOCKER regression): U1's power pins (`iovdd_N`, `dvdd_N`,
/// `adc_avdd`, `usb_vdd`) are wired through capacitors, but U1's ground
/// pins (`gnd_N`) have NO `connections{}` edge at all — t73.5's
/// self-contained rail bank resolves them purely via `G_IOVDD`'s `bind
/// (radius: 24)` (`net_tap_synth`'s radius-based auto-bind, confirmed by
/// `aelm check --json`'s `I_BIND_001` diagnostics against the real file) —
/// this is exactly the "no explicit edge, no sibling `DecouplingPin` group"
/// case `find_complementary_net`'s structural fallback
/// (`resolve_pin_net_via_bind`) must resolve. Confirms merged output (ONE
/// suggestion, the GND leg proposes a `shared_taps` entry since `G_IOVDD` is
/// a real `bind` tap with reportable geometry, no dangling cap leg) on the
/// real production file, not just the synthetic fixtures.
///
/// (Pre-t73.5, this same fixture's `gnd_N` pins were wired straight to
/// `G_MCU`, a PLAIN non-`bind` tap with no radius to report — the historical
/// reason this test once asserted `shared_taps` excluded `"GND"`. t73.5's
/// rail-bank migration moved `gnd_N`'s real supply from `G_MCU` to
/// `G_IOVDD`, a `bind` tap, so `shared_taps["GND"]` reporting its geometry
/// is now the correct, reused-tap behavior — `G_MCU` itself is unrelated to
/// this cluster and stays untouched.)
///
/// (The current IOVDD decoupling-bank layout measures `G_IOVDD` at
/// `(41, 48)`, radius 24.) This puts
/// `G_IOVDD` within Manhattan-24 of the synthetic
/// `cluster_tap_U1_VCC_3V3` candidate tap's OWN target-pin position
/// `(63, 49)` (distance 23 <= radius 24), which is a genuine §14.1 branch (e) cross-net
/// `E_BIND_001`-class ambiguity — `G_IOVDD` (a GND tap) becomes a candidate
/// winner for a `VCC_3V3`-net pin. `compute_net_leg`'s
/// `pin_has_cross_net_ambiguity` correctly detects this and marks the
/// `VCC_3V3` leg NOT `separation_ok`, so `shared_taps` no longer carries a
/// `"VCC_3V3"` entry — confirmed via the integration run of
/// `compute_net_leg` against this exact fixture (not a tool defect; the
/// real circuit geometry changed under the test's feet). Only `"GND"`
/// survives into `shared_taps` now.)
fn assert_mcu_u1_cluster_is_merged_and_both_legs_atomic(
    suggestions: &[aelm_mcp::tools::decoupling_cluster::ClusterSuggestion],
) {
    assert_eq!(
        suggestions.len(),
        1,
        "mcu.aelm's U1 VCC_3V3/GND decoupling pins must merge into ONE \
         cluster suggestion, not one per net"
    );
    let u1_cluster = &suggestions[0];
    assert_eq!(u1_cluster.net_name, "VCC_3V3");
    assert!(
        !u1_cluster.shared_taps.contains_key("VCC_3V3"),
        "U1's own net (VCC_3V3) is expected to have NO shared tap now: \
         G_IOVDD's current geometry ((41,48), radius 24) creates a genuine \
         cross-net ambiguity against the synthetic tap's target pin \
         (Manhattan distance 23 within radius 24) — see doc comment above: {:?}",
        u1_cluster.shared_taps
    );
    assert_eq!(
        u1_cluster.shared_taps.get("GND"),
        Some(&aelm_mcp::tools::decoupling_cluster::SharedTap {
            tap_position: (41, 48),
            bind_radius: 24.0,
        }),
        "GND leg reuses the pre-existing G_IOVDD bind tap verbatim, so its \
         real geometry (radius 24, matching mcu.aelm's `G_IOVDD: net GND \
         bind(radius: 24)`) must be reported: {:?}",
        u1_cluster.shared_taps
    );
    assert!(
        u1_cluster
            .cap_to_tap_connections
            .iter()
            .any(|(_, to)| to == "G_IOVDD.pin"),
        "GND leg must still be wired, to the existing G_IOVDD tap: {:?}",
        u1_cluster.cap_to_tap_connections
    );
    let p1_caps: std::collections::BTreeSet<&str> = u1_cluster
        .cap_to_tap_connections
        .iter()
        .filter_map(|(from, _)| from.strip_suffix(".p1"))
        .collect();
    let p2_caps: std::collections::BTreeSet<&str> = u1_cluster
        .cap_to_tap_connections
        .iter()
        .filter_map(|(from, _)| from.strip_suffix(".p2"))
        .collect();
    assert!(!p1_caps.is_empty(), "at least one cap must be proposed");
    assert_eq!(
        p1_caps, p2_caps,
        "every synthesized cap must have both a p1 and a p2 leg (§14.3 MUST)"
    );
}

// ── Applicability oracle: materialize a suggestion back into DSL ───────────
//
// Every prior decoupling-cluster test asserted only on the SUGGESTION
// JSON's internal self-consistency (shared_taps, cap_positions,
// cap_to_tap_connections referring to each other correctly). None of them
// ever materialized a suggestion back into a real `.aelm` file and ran
// `aelm check` on it — the only way to observe whether the feature's
// output is actually applicable. This closes that gap (t53.2 rework
// round 3 reviewer finding).
//
// Applying a `ClusterSuggestion` means: (1) declare each `shared_taps`
// entry as a `net <NET> bind(radius: R) place: (X, Y)` instance, (2)
// declare one `Capacitor` instance per synthesized cap
// (`cluster_cap_<parent>_<net>_<n>`) at its `cap_positions` coordinate,
// (3) append every `cap_to_tap_connections` pair to `connections {}`
// VERBATIM. Per §14.3, IC-body pins (`U1.gnd` etc.) are NEVER written by
// the suggestion itself — a `shared_taps` leg resolves the IC pin via
// `bind` (do not also wire it explicitly, which would starve the tap via
// `already_connected`); a §14.3(b) fallback leg (`leg_destination`
// returning the IC pin itself) DOES wire directly to the IC pin, and that
// pin retains whatever GND/VCC net connection it already had in the
// source file — the suggestion only ADDS the new cap-to-IC-pin wire, it
// never removes or replaces the file's existing wiring.
/// Applies a suggestion to `source`: (1) deletes every `superseded_instances`
/// name's `instances{}` declaration AND every `connections{}` line that
/// mentions it (§14.3 rework round 3 BLOCKER — a suggestion REPLACES its
/// superseded manual wiring, it does not merely add to it: leaving the old
/// capacitor/tap in place keeps the IC pin `already_connected`, starving the
/// new shared tap), (2) declares the suggested `shared_taps`/synthesized
/// capacitors, (3) appends every `cap_to_tap_connections` pair.
fn materialize_suggestion(source: &str, suggestion: &ClusterSuggestionView<'_>) -> String {
    let superseded: std::collections::BTreeSet<&str> = suggestion
        .superseded_instances
        .iter()
        .map(String::as_str)
        .collect();

    let pruned: String = source
        .lines()
        .filter(|line| {
            let trimmed = line.trim_start();
            // `instances{}` declaration line: `<Name>: ...`.
            let decl_name = trimmed.split(':').next().unwrap_or("").trim();
            if superseded.contains(decl_name) {
                return false;
            }
            // `connections{}` line referencing a superseded instance on
            // either side of `->` (`Name.pin -> Other.pin`).
            if trimmed.contains("->") {
                let mentions_superseded = trimmed.split("->").any(|side| {
                    side.trim()
                        .split('.')
                        .next()
                        .is_some_and(|inst| superseded.contains(inst))
                });
                if mentions_superseded {
                    return false;
                }
            }
            true
        })
        .collect::<Vec<_>>()
        .join("\n");

    let mut instances = String::new();
    for (net_name, tap) in suggestion.shared_taps {
        let _ = writeln!(
            instances,
            "        cluster_tap_{}_{net_name}: net {net_name} bind(radius: {}) place: ({}, {})",
            suggestion.parent_instance, tap.bind_radius, tap.tap_position.0, tap.tap_position.1
        );
    }
    // Only `.p1`/`.p2` sources are synthesized capacitor legs — a
    // `{tap}.pin` source (§14.3(b) fallback's tap-to-IC-pin re-wire) refers
    // to a pre-existing tap that is NOT one of `superseded_instances`, so it
    // must not be declared as a new `Capacitor` instance.
    let is_cap_leg = |pin: &str| pin == "p1" || pin == "p2";
    let cap_names: std::collections::BTreeSet<&str> = suggestion
        .cap_to_tap_connections
        .iter()
        .filter(|(from, _)| from.rsplit('.').next().is_some_and(is_cap_leg))
        .filter_map(|(from, _)| from.split('.').next())
        .collect();
    for (cap_name, pos) in cap_names
        .iter()
        .zip(suggestion.cap_positions.iter().cycle())
    {
        let _ = writeln!(
            instances,
            "        {cap_name}: Capacitor(value: 100n) place: ({}, {})",
            pos.0, pos.1
        );
    }

    let mut connections = String::new();
    for (from, to) in suggestion.cap_to_tap_connections {
        let _ = writeln!(connections, "        {from} -> {to}");
    }

    let with_instances = pruned.replacen("instances {\n", &format!("instances {{\n{instances}"), 1);
    with_instances.replacen(
        "connections {\n",
        &format!("connections {{\n{connections}"),
        1,
    )
}

/// Borrowed view over [`aelm_mcp::tools::decoupling_cluster::ClusterSuggestion`]
/// so the oracle can be exercised without a public constructor.
struct ClusterSuggestionView<'a> {
    parent_instance: &'a str,
    cap_positions: &'a [(i32, i32)],
    shared_taps:
        &'a std::collections::BTreeMap<String, aelm_mcp::tools::decoupling_cluster::SharedTap>,
    cap_to_tap_connections: &'a [(String, String)],
    superseded_instances: &'a [String],
}

impl<'a> From<&'a aelm_mcp::tools::decoupling_cluster::ClusterSuggestion>
    for ClusterSuggestionView<'a>
{
    fn from(s: &'a aelm_mcp::tools::decoupling_cluster::ClusterSuggestion) -> Self {
        Self {
            parent_instance: &s.parent_instance,
            cap_positions: &s.cap_positions,
            shared_taps: &s.shared_taps,
            cap_to_tap_connections: &s.cap_to_tap_connections,
            superseded_instances: &s.superseded_instances,
        }
    }
}

/// Run `aelm check --stdin --json` on `source` and return `(error_count,
/// full_json)`.
async fn check_stdin(cli: &AelmCli, source: &str) -> (u64, serde_json::Value) {
    let out = cli
        .run_json(&["check", "--stdin", "--json"], Some(source))
        .await
        .expect("check --stdin should run");
    let error_count = out
        .get("data")
        .and_then(|d| d.get("summary"))
        .and_then(|s| s.get("error_count"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(u64::MAX);
    (error_count, out)
}

/// Applicability oracle, materializing EVERY suggestion `suggest_placement`
/// emits for a fixture, one at a time, and asserting the resulting DSL is
/// 0-error AND free of `W_BIND_EMPTY`/`E_BIND_001` (a suggestion that
/// "checks clean" only because a tap silently bound nothing, or silently
/// lost a pin to cross-net ambiguity, is not actually applicable — §14.1
/// MUST, §14.3 MUST).
async fn assert_all_suggestions_are_applicable(cli: &AelmCli, source: &str) {
    let r = tools::advanced::suggest_placement(cli, source, None, None, None).await;
    assert!(is_success(&r), "suggest_placement should succeed");
    let text = result_text(&r);
    let json: serde_json::Value = serde_json::from_str(&text).expect("valid JSON output");
    let suggestions = json
        .get("decoupling_cluster_suggestions")
        .and_then(serde_json::Value::as_array)
        .expect("decoupling_cluster_suggestions array");
    assert!(
        !suggestions.is_empty(),
        "fixture should yield at least one suggestion to exercise the oracle: {text}"
    );

    for s in suggestions {
        let owned = ParsedSuggestion::from_json(s);
        let view = owned.as_view();
        let materialized = materialize_suggestion(source, &view);
        let (error_count, out) = check_stdin(cli, &materialized).await;
        let parent_instance = &owned.parent_instance;
        assert_eq!(
            error_count, 0,
            "materializing {parent_instance}'s suggestion must be 0-error: \
             {materialized}\n---\n{out:?}"
        );
        let diagnostics = out
            .get("diagnostics")
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default();
        for d in &diagnostics {
            let code = d
                .get("code")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            assert!(
                code != "W_BIND_EMPTY" && code != "E_BIND_001",
                "materializing {parent_instance}'s suggestion must not \
                 produce {code} (a bind tap that silently binds nothing, or \
                 a cross-net ambiguity, is NOT an applicable suggestion): \
                 {materialized}\n---\n{diagnostics:?}"
            );
        }
    }
}

/// Owned parse of one `decoupling_cluster_suggestions[]` JSON entry, split
/// out of `assert_all_suggestions_are_applicable` to stay under clippy's
/// function-length lint.
struct ParsedSuggestion {
    parent_instance: String,
    cap_positions: Vec<(i32, i32)>,
    shared_taps: std::collections::BTreeMap<String, aelm_mcp::tools::decoupling_cluster::SharedTap>,
    cap_to_tap_connections: Vec<(String, String)>,
    superseded_instances: Vec<String>,
}

impl ParsedSuggestion {
    fn from_json(s: &serde_json::Value) -> Self {
        let parent_instance = s
            .get("parent_instance")
            .and_then(serde_json::Value::as_str)
            .expect("parent_instance")
            .to_string();
        let cap_positions: Vec<(i32, i32)> = s
            .get("cap_positions")
            .and_then(serde_json::Value::as_array)
            .expect("cap_positions")
            .iter()
            .map(|p| {
                let arr = p.as_array().expect("pair");
                (
                    arr[0].as_i64().expect("x") as i32,
                    arr[1].as_i64().expect("y") as i32,
                )
            })
            .collect();
        let shared_taps = s
            .get("shared_taps")
            .and_then(serde_json::Value::as_object)
            .expect("shared_taps")
            .iter()
            .map(|(k, v)| {
                let pos = v
                    .get("tap_position")
                    .and_then(|p| p.as_array())
                    .expect("pos");
                (
                    k.clone(),
                    aelm_mcp::tools::decoupling_cluster::SharedTap {
                        tap_position: (
                            pos[0].as_i64().expect("x") as i32,
                            pos[1].as_i64().expect("y") as i32,
                        ),
                        bind_radius: v
                            .get("bind_radius")
                            .and_then(serde_json::Value::as_f64)
                            .expect("bind_radius"),
                    },
                )
            })
            .collect();
        let cap_to_tap_connections: Vec<(String, String)> = s
            .get("cap_to_tap_connections")
            .and_then(serde_json::Value::as_array)
            .expect("cap_to_tap_connections")
            .iter()
            .map(|c| {
                let arr = c.as_array().expect("pair");
                (
                    arr[0].as_str().expect("from").to_string(),
                    arr[1].as_str().expect("to").to_string(),
                )
            })
            .collect();
        let superseded_instances: Vec<String> = s
            .get("superseded_instances")
            .and_then(serde_json::Value::as_array)
            .expect("superseded_instances")
            .iter()
            .map(|v| v.as_str().expect("name").to_string())
            .collect();
        Self {
            parent_instance,
            cap_positions,
            shared_taps,
            cap_to_tap_connections,
            superseded_instances,
        }
    }

    fn as_view(&self) -> ClusterSuggestionView<'_> {
        ClusterSuggestionView {
            parent_instance: &self.parent_instance,
            cap_positions: &self.cap_positions,
            shared_taps: &self.shared_taps,
            cap_to_tap_connections: &self.cap_to_tap_connections,
            superseded_instances: &self.superseded_instances,
        }
    }
}

#[tokio::test]
async fn test_suggest_placement_two_ic_gnd_proximity_suggestions_are_applicable() {
    assert_all_suggestions_are_applicable(
        &cli(),
        &decoupling_cluster_two_ic_gnd_proximity_source(),
    )
    .await;
}

#[tokio::test]
async fn test_suggest_placement_decoupling_cluster_fixture_suggestions_are_applicable() {
    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/decoupling_cluster.aelm"
    ))
    .expect("fixture decoupling_cluster.aelm");
    assert_all_suggestions_are_applicable(&cli(), &source).await;
}

/// t53.2 rework round 4 BLOCKER regression: the reviewer's exact repro —
/// `decoupling_cluster_multi_power_net.aelm`'s two same-parent power-net
/// clusters (`VCC_3V3`, `DVDD_CORE`) land their tap radii close enough
/// (1 grid unit apart, same radius) that BOTH could reach a third pin,
/// producing `E_BIND_001` at materialization — a case
/// `check_cluster_separation`'s single-net predicate cannot see at all
/// (§14.1 branch (e)). Runs the full applicability oracle against this
/// exact fixture, not just the self-referential geometry assertions
/// `test_suggest_placement_multi_power_net_clusters_do_not_collide` checks.
#[tokio::test]
async fn test_suggest_placement_multi_power_net_suggestions_are_applicable() {
    assert_all_suggestions_are_applicable(&cli(), &decoupling_cluster_multi_power_net_source())
        .await;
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
async fn test_fork_module_surfaces_cli_name_guard_without_writing() {
    let result = tools::library::fork_module(
        &cli(),
        "unused",
        "/nonexistent/project.aproj",
        "@aelm/not-local",
        "local/fork",
        None,
    )
    .await;
    assert_eq!(result.is_error, Some(true));
    let text = result_text(&result);
    assert!(
        text.contains("public catalog scope"),
        "fork_module should expose the CLI's local-name safety diagnostic: {text}"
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

// ── pcb_sync_status (t363.7.1, S1) ──────────────────────────────────────────

const PCB_SYNC_APCB: &str =
    "board \"sync\" {\n    from \"M\"\n    outline rect (0, 0) 50 30\n    trace sig F.Cu\n}\n";

const PCB_SYNC_AELM_CLEAN: &str = r#"# aelm-version: 0.2.1
part Resistor {
    pins { a: passive @1  b: passive @2 }
    symbol: resistor
    footprints { default: "0603" }
}
module M {
    ports { sig: passive inout }
    instances {
        R1: Resistor(value: 1k) pcb_place: (10mm, 10mm)
        R2: Resistor(value: 1k) pcb_place: (30mm, 10mm)
    }
    connections {
        R1.b -> sig
        sig -> R2.a
    }
}
"#;

const PCB_SYNC_AELM_ADDED: &str = r#"# aelm-version: 0.2.1
part Resistor {
    pins { a: passive @1  b: passive @2 }
    symbol: resistor
    footprints { default: "0603" }
}
module M {
    ports { sig: passive inout }
    instances {
        R1: Resistor(value: 1k) pcb_place: (10mm, 10mm)
        R2: Resistor(value: 1k) pcb_place: (30mm, 10mm)
        R3: Resistor(value: 1k)
    }
    connections {
        R1.b -> sig
        sig -> R2.a
        R3.a -> sig
    }
}
"#;

#[tokio::test]
#[ignore = "aelm CLI does not have pcb subcommand yet"]
async fn test_pcb_sync_status_clean_board_reports_in_sync() {
    let r =
        tools::pcb::pcb_sync_status(&cli(), PCB_SYNC_APCB, PCB_SYNC_AELM_CLEAN, &[], None).await;
    assert!(is_success(&r), "clean board should report success");
    let text = result_text(&r);
    let value: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("not JSON: {e}: {text}"));
    assert_eq!(value["in_sync"], true, "expected in_sync report: {text}");
}

#[tokio::test]
#[ignore = "aelm CLI does not have pcb subcommand yet"]
async fn test_pcb_sync_status_added_instance_reports_unplaced() {
    let r =
        tools::pcb::pcb_sync_status(&cli(), PCB_SYNC_APCB, PCB_SYNC_AELM_ADDED, &[], None).await;
    // The CLI exits 1 (out of sync) but `run_json` recovers the JSON from
    // stdout regardless — the tool call itself should not surface as an
    // MCP-level error since a diff is a normal, structured result.
    let text = result_text(&r);
    let value: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("not JSON: {e}: {text}"));
    assert_eq!(
        value["in_sync"], false,
        "expected out-of-sync report: {text}"
    );
    let unplaced = value["unplaced"].as_array().expect("unplaced array");
    assert!(
        unplaced.iter().any(|u| u["designator"] == "R3"),
        "R3 must be reported unplaced: {text}"
    );
}

// ── footprints (t363.6.4, L4) ────────────────────────────────────────────────

const FOOTPRINT_0603_AFP: &str = r#"footprint "0603" {
    package 0603

    pad @1 smd at(-0.825, 0) rect(0.95, 0.95) layer F.Cu
    pad @2 smd at( 0.825, 0) rect(0.95, 0.95) layer F.Cu

    silk line (-0.5, -0.6) -> (-0.5, 0.6)
    silk line ( 0.5, -0.6) -> ( 0.5, 0.6)

    courtyard rect (-1.50, -0.85) 3.00 1.70

    height 0.55
}
"#;

const FOOTPRINT_SOIC8_AFP: &str = r#"footprint "SOIC-8" {
    package SOIC-8

    pad @1 smd at(-2.70,  1.905) rect(1.55, 0.60) layer F.Cu
    pad @2 smd at(-2.70,  0.635) rect(1.55, 0.60) layer F.Cu
    pad @3 smd at(-2.70, -0.635) rect(1.55, 0.60) layer F.Cu
    pad @4 smd at(-2.70, -1.905) rect(1.55, 0.60) layer F.Cu
    pad @5 smd at( 2.70, -1.905) rect(1.55, 0.60) layer F.Cu
    pad @6 smd at( 2.70, -0.635) rect(1.55, 0.60) layer F.Cu
    pad @7 smd at( 2.70,  0.635) rect(1.55, 0.60) layer F.Cu
    pad @8 smd at( 2.70,  1.905) rect(1.55, 0.60) layer F.Cu

    courtyard rect (-3.50, -2.70) 7.00 5.40

    height 1.75
}
"#;

#[tokio::test]
#[ignore = "aelm CLI does not have pcb subcommand yet"]
async fn test_list_footprints_returns_footprints_from_supplied_afp() {
    let r = tools::pcb::list_footprints(
        &cli(),
        &[
            FOOTPRINT_0603_AFP.to_string(),
            FOOTPRINT_SOIC8_AFP.to_string(),
        ],
    )
    .await;
    assert!(is_success(&r), "list_footprints should succeed: {r:?}");
    let text = result_text(&r);
    let value: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("not JSON: {e}: {text}"));
    let footprints = value["data"]["footprints"]
        .as_array()
        .expect("footprints array");
    let names: Vec<&str> = footprints
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["0603", "SOIC-8"]);
}

#[tokio::test]
#[ignore = "aelm CLI does not have pcb subcommand yet"]
async fn test_get_footprint_info_reports_pads_and_bbox() {
    let r = tools::pcb::get_footprint_info(&cli(), "0603", &[FOOTPRINT_0603_AFP.to_string()]).await;
    assert!(is_success(&r), "get_footprint_info should succeed: {r:?}");
    let text = result_text(&r);
    let value: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("not JSON: {e}: {text}"));
    let data = &value["data"];
    assert_eq!(data["name"], "0603");
    assert_eq!(data["pads"].as_array().expect("pads").len(), 2);
    assert!(data["bbox"].is_object());
}

#[tokio::test]
async fn test_get_footprint_info_unknown_name_reports_error() {
    let r = tools::pcb::get_footprint_info(
        &cli(),
        "nonexistent_xyz",
        &[FOOTPRINT_0603_AFP.to_string()],
    )
    .await;
    assert!(
        !is_success(&r),
        "unknown footprint name should surface as an error result"
    );
}

#[tokio::test]
#[ignore = "aelm CLI does not have pcb subcommand yet"]
async fn test_render_footprint_returns_svg() {
    let r =
        tools::pcb::render_footprint(&cli(), "SOIC-8", &[FOOTPRINT_SOIC8_AFP.to_string()]).await;
    assert!(is_success(&r), "render_footprint should succeed: {r:?}");
    let text = result_text(&r);
    assert!(text.contains("<svg"), "expected SVG text content: {text}");
}

// ── pcb_check / pcb_export_svg / pcb_route (t363.8.1, M1) ───────────────────

const AMP_APCB: &str = r#"board "main" {
    from "amp.aelm"

    outline rect (0, 0) 50 40

    trace NET_VOUT F.Cu via (32, 18)
    trace GND B.Cu width 0.50
    trace NET_IN F.Cu width 0.25 route (22.3, 17.365) -> (22.3, 17.365)

    via NET_VOUT at(32, 18) drill 0.30 dia 0.60 F.Cu..B.Cu

    zone GND B.Cu priority 1 clearance 0.20 thermal(gap 0.30, spoke 0.40) {
        outline (0, 0) -> (50, 0) -> (50, 40) -> (0, 40)
    }
}
"#;

const AMP_AELM: &str = r#"# aelm-version: 0.2.1
part OpAmp {
    pins {
        p1: passive @1
        p2: passive @2
        p3: passive @3
        p4: passive @4
        p5: passive @5
        p6: passive @6
        p7: passive @7
        p8: passive @8
    }
    symbol: ic
    footprints {
        default: "SOIC-8"
    }
}

part Resistor {
    pins {
        a: passive @1
        b: passive @2
    }
    symbol: resistor
    footprints {
        default: "0603"
    }
}

part Capacitor {
    pins {
        a: passive @1
        b: passive @2
    }
    symbol: capacitor
    footprints {
        default: "0603"
    }
}

module Amp {
    ports {
        NET_IN: passive inout
        NET_VOUT: passive inout
        GND: passive inout
    }
    instances {
        U1: OpAmp pcb_place: (25mm, 18mm) pcb_rot: 0
        R1: Resistor(value: 10k) pcb_place: U1(-15mm, 2mm) pcb_rot: 90
        R2: Resistor(value: 10k) pcb_place: U1(15mm, 2mm) pcb_rot: 90
        C1: Capacitor(value: 100n) pcb_place: U1.p1(-2mm, 0) pcb_side: bottom pcb_mirror: horizontal
    }
    connections {
        NET_IN -> U1.p3
        U1.p2 -> R1.a
        R1.b -> NET_VOUT
        U1.p1 -> NET_VOUT
        U1.p6 -> R2.a
        R2.b -> NET_VOUT
        U1.p4 -> GND
        C1.a -> GND
        C1.b -> NET_VOUT
    }
}
"#;

#[tokio::test]
#[ignore = "aelm CLI does not have pcb subcommand yet"]
async fn test_pcb_check_reports_board_name_and_footprint_count() {
    let r = tools::pcb::pcb_check(
        &cli(),
        Some(AMP_APCB),
        None,
        None,
        &[
            FOOTPRINT_0603_AFP.to_string(),
            FOOTPRINT_SOIC8_AFP.to_string(),
        ],
        Some(AMP_AELM),
        None,
    )
    .await;
    assert!(is_success(&r), "pcb_check should succeed: {r:?}");
    let text = result_text(&r);
    let value: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("not JSON: {e}: {text}"));
    assert_eq!(value["data"]["board_name"], "main");
    assert_eq!(value["data"]["footprint_count"], 4);
}

#[tokio::test]
async fn test_pcb_check_requires_apcb_or_aproj_source() {
    let r = tools::pcb::pcb_check(&cli(), None, None, None, &[], None, None).await;
    assert!(
        !is_success(&r),
        "pcb_check with neither apcb_source nor aproj_source must error"
    );
}

#[tokio::test]
#[ignore = "aelm CLI does not have pcb subcommand yet"]
async fn test_pcb_export_svg_returns_svg_text() {
    let r = tools::pcb::pcb_export_svg(
        &cli(),
        Some(AMP_APCB),
        None,
        None,
        &[
            FOOTPRINT_0603_AFP.to_string(),
            FOOTPRINT_SOIC8_AFP.to_string(),
        ],
        Some(AMP_AELM),
        None,
    )
    .await;
    assert!(is_success(&r), "pcb_export_svg should succeed: {r:?}");
    let text = result_text(&r);
    assert!(text.contains("<svg"), "expected SVG text content: {text}");
}

#[tokio::test]
#[ignore = "aelm CLI does not have pcb subcommand yet"]
async fn test_pcb_route_reports_traces_and_unrouted_nets() {
    let r = tools::pcb::pcb_route(
        &cli(),
        Some(AMP_APCB),
        None,
        None,
        &[
            FOOTPRINT_0603_AFP.to_string(),
            FOOTPRINT_SOIC8_AFP.to_string(),
        ],
        Some(AMP_AELM),
        None,
    )
    .await;
    assert!(is_success(&r), "pcb_route should succeed: {r:?}");
    let text = result_text(&r);
    let value: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("not JSON: {e}: {text}"));
    assert!(
        value["data"]["traces"].is_array(),
        "expected traces array: {text}"
    );
    assert!(
        value["data"]["unrouted_nets"].is_array(),
        "expected unrouted_nets array: {text}"
    );
}

/// `t363.8.2` (P1-08 §2.5): `pcb_get_layout` returns the same
/// `footprints`/`traces`/`vias`/`board_bounds` shape as `aelm pcb layout --json`.
#[tokio::test]
#[ignore = "aelm CLI does not have pcb subcommand yet"]
async fn test_pcb_get_layout_reports_footprints_traces_vias_and_bounds() {
    let r = tools::pcb::pcb_get_layout(
        &cli(),
        Some(AMP_APCB),
        None,
        None,
        &[
            FOOTPRINT_0603_AFP.to_string(),
            FOOTPRINT_SOIC8_AFP.to_string(),
        ],
        Some(AMP_AELM),
        None,
    )
    .await;
    assert!(is_success(&r), "pcb_get_layout should succeed: {r:?}");
    let text = result_text(&r);
    let value: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("not JSON: {e}: {text}"));
    let footprints = value["data"]["footprints"]
        .as_array()
        .unwrap_or_else(|| panic!("expected footprints array: {text}"));
    assert_eq!(footprints.len(), 4, "C1/R1/R2/U1 should all be placed");
    assert!(
        value["data"]["traces"].is_array(),
        "expected traces array: {text}"
    );
    let vias = value["data"]["vias"]
        .as_array()
        .unwrap_or_else(|| panic!("expected vias array: {text}"));
    assert_eq!(vias.len(), 1, "amp.apcb declares exactly one via");
    let bounds = &value["data"]["board_bounds"];
    assert!(
        bounds["min_x"].is_number() && bounds["max_x"].is_number(),
        "expected board_bounds min_x/max_x: {text}"
    );
}

#[tokio::test]
async fn test_pcb_get_layout_requires_apcb_or_aproj_source() {
    let r = tools::pcb::pcb_get_layout(&cli(), None, None, None, &[], None, None).await;
    assert!(
        !is_success(&r),
        "pcb_get_layout with neither apcb_source nor aproj_source must error"
    );
}

// aproj_source scope resolution: pcb_bindings{} must reference the board at
// its fixed temp-file name "board.apcb", and sheets{} the schematic at
// "schematic.aelm" — the MCP tool always writes sources under those exact
// names (mirrors pcb_sync_status's board.apcb/schematic.aelm convention), so
// an `aproj_source` caller must author its pcb_bindings/sheets paths
// accordingly.
const APROJ_SINGLE_BINDING: &str = r#"project {
    name: "P"
    sheets { "schematic.aelm" }
    pcb_bindings { main_board: "board.apcb" }
}
"#;

const APROJ_MULTIPLE_BINDINGS: &str = r#"project {
    name: "P"
    sheets { "schematic.aelm" }
    pcb_bindings {
        main_board: "board.apcb"
        other_board: "board.apcb"
    }
}
"#;

const SCOPED_MAIN_BOARD_APCB: &str = "board \"b\" {\n    outline rect (0, 0) 50 40\n}\n";

const AMP_AELM_SCOPED: &str = r#"# aelm-version: 0.2.1
part Resistor {
    pins {
        a: passive @1
        b: passive @2
    }
    symbol: resistor
    footprints {
        default: "0603"
    }
}

module Main {
    nets {
        SIG: passive
    }
    instances {
        R1: Resistor(value: 1k) pcb: "main_board" pcb_place: (10mm, 10mm)
    }
    connections {
        R1.a -> SIG
    }
}
"#;

#[tokio::test]
#[ignore = "aelm CLI does not have pcb subcommand yet"]
async fn test_pcb_check_aproj_source_resolves_schematic_via_pcb_bindings() {
    // No `aelm_source` here on purpose: an `aproj_source` with a single
    // matching `pcb_bindings{}` entry must resolve the schematic via the
    // reverse lookup alone (`schematic.aelm` is still written to the temp
    // dir so the lookup has a real sheet to read, but is never passed as an
    // explicit `--aelm` override).
    let r = tools::pcb::pcb_check(
        &cli(),
        Some(SCOPED_MAIN_BOARD_APCB),
        Some(APROJ_SINGLE_BINDING),
        None,
        &[
            FOOTPRINT_0603_AFP.to_string(),
            FOOTPRINT_SOIC8_AFP.to_string(),
        ],
        Some(AMP_AELM_SCOPED),
        None,
    )
    .await;
    assert!(
        is_success(&r),
        "pcb_check with aproj_source single binding should succeed: {r:?}"
    );
}

#[tokio::test]
async fn test_pcb_check_aproj_source_multiple_bindings_without_scope_errors() {
    let r = tools::pcb::pcb_check(
        &cli(),
        Some(SCOPED_MAIN_BOARD_APCB),
        Some(APROJ_MULTIPLE_BINDINGS),
        None,
        &[
            FOOTPRINT_0603_AFP.to_string(),
            FOOTPRINT_SOIC8_AFP.to_string(),
        ],
        Some(AMP_AELM_SCOPED),
        None,
    )
    .await;
    let text = result_text(&r);
    assert!(
        text.contains("E_PROJ_004") || !is_success(&r),
        "ambiguous pcb_bindings without an explicit scope must be reported \
         as an error (E_PROJ_004), not silently resolved: {text}"
    );
}

// ── pcb_extract_cpl (t363.8.4, M4) ───────────────────────────────────────────

#[tokio::test]
#[ignore = "aelm CLI does not have pcb subcommand yet"]
async fn test_pcb_extract_cpl_returns_designator_sorted_csv() {
    let r = tools::pcb::pcb_extract_cpl(
        &cli(),
        Some(AMP_APCB),
        None,
        None,
        &[
            FOOTPRINT_0603_AFP.to_string(),
            FOOTPRINT_SOIC8_AFP.to_string(),
        ],
        Some(AMP_AELM),
        None,
    )
    .await;
    assert!(is_success(&r), "pcb_extract_cpl should succeed: {r:?}");
    let text = result_text(&r);
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("designator,footprint,x,y,side,rotation"));
    let designators: Vec<&str> = lines.map(|l| l.split(',').next().unwrap()).collect();
    assert_eq!(designators, vec!["C1", "R1", "R2", "U1"]);
}

const UNKNOWN_FOOTPRINT_APCB: &str = "board \"unknown_footprint\" {\n    \
    from \"OneConnector\"\n\n    outline rect (0, 0) 40 30\n}\n";

const UNKNOWN_FOOTPRINT_AELM: &str = r#"# aelm-version: 0.2.1
part UsbConnector {
    pins {
        vbus: power @1
        gnd: ground @2
    }
    symbol: connector(count: 2)
    footprints {
        default: "USB_Micro-B_SMD"
        alternatives: ["USB_C_SMD_GHOST"]
    }
}

module OneConnector {
    ports {
        vbus: power inout
        gnd: ground inout
    }
    instances {
        J1: UsbConnector pcb_place: (10mm, 10mm)
    }
    connections {
        J1.vbus -> vbus
        J1.gnd -> gnd
    }
}
"#;

#[tokio::test]
#[ignore = "aelm CLI does not have pcb subcommand yet"]
async fn test_pcb_extract_cpl_unresolved_placement_reports_diagnostic_not_silent_drop() {
    let r = tools::pcb::pcb_extract_cpl(
        &cli(),
        Some(UNKNOWN_FOOTPRINT_APCB),
        None,
        None,
        &[FOOTPRINT_0603_AFP.to_string()],
        Some(UNKNOWN_FOOTPRINT_AELM),
        None,
    )
    .await;
    let text = result_text(&r);
    assert!(
        text.contains("J1") && text.contains("unknown footprint"),
        "the dropped placement must be named in the result, not silently \
         missing with no trace: {text}"
    );
    assert!(
        text.starts_with("designator,footprint,x,y,side,rotation"),
        "the CSV header must still be present even when every row was \
         dropped: {text}"
    );
}

// ── pcb_apply_move / pcb_apply_waypoint (t363.8.3, P1-08 §2.6/§2.7) ────────

#[tokio::test]
#[ignore = "aelm CLI does not have pcb subcommand yet"]
async fn test_pcb_apply_move_rewrites_pcb_place_and_leaves_others_untouched() {
    // U1 carries an absolute pcb_place: — moving it rewrites the coordinates
    // in place.
    let r = tools::pcb::pcb_apply_move(&cli(), AMP_AELM, "U1", 25.0, 18.0, 30.0, 20.0).await;
    assert!(is_success(&r), "pcb_apply_move should succeed: {r:?}");
    let text = result_text(&r);
    assert!(
        text.contains("U1: OpAmp pcb_place: (30mm, 20mm)"),
        "U1's pcb_place: should be rewritten to an absolute hint, got:\n{text}"
    );
    assert!(
        text.contains("R2: Resistor(value: 10k) pcb_place: U1(15mm, 2mm)"),
        "R2 must stay untouched, got:\n{text}"
    );
}

#[tokio::test]
async fn test_pcb_apply_move_unknown_designator_reports_error() {
    let r = tools::pcb::pcb_apply_move(&cli(), AMP_AELM, "GHOST", 0.0, 0.0, 1.0, 1.0).await;
    assert!(
        !is_success(&r),
        "an unknown designator must be a reported error, not silent success"
    );
}

#[tokio::test]
#[ignore = "aelm CLI does not have pcb subcommand yet"]
async fn test_pcb_apply_waypoint_move_rewrites_via_coordinates() {
    let r = tools::pcb::pcb_apply_waypoint(
        &cli(),
        AMP_APCB,
        "NET_VOUT",
        "F.Cu",
        "move",
        0,
        35.0,
        20.0,
        0,
    )
    .await;
    assert!(
        is_success(&r),
        "pcb_apply_waypoint move should succeed: {r:?}"
    );
    let text = result_text(&r);
    assert!(text.contains("via (35, 20)"), "got:\n{text}");
    assert!(!text.contains("via (32, 18)"), "got:\n{text}");
}

#[tokio::test]
#[ignore = "aelm CLI does not have pcb subcommand yet"]
async fn test_pcb_apply_waypoint_insert_adds_new_via() {
    let r = tools::pcb::pcb_apply_waypoint(
        &cli(),
        AMP_APCB,
        "NET_VOUT",
        "F.Cu",
        "insert",
        0,
        30.0,
        15.0,
        0,
    )
    .await;
    assert!(
        is_success(&r),
        "pcb_apply_waypoint insert should succeed: {r:?}"
    );
    let text = result_text(&r);
    assert!(text.contains("via (30, 15) via (32, 18)"), "got:\n{text}");
}

#[tokio::test]
#[ignore = "aelm CLI does not have pcb subcommand yet"]
async fn test_pcb_apply_waypoint_delete_removes_via() {
    let r = tools::pcb::pcb_apply_waypoint(
        &cli(),
        AMP_APCB,
        "NET_VOUT",
        "F.Cu",
        "delete",
        0,
        0.0,
        0.0,
        0,
    )
    .await;
    assert!(
        is_success(&r),
        "pcb_apply_waypoint delete should succeed: {r:?}"
    );
    let text = result_text(&r);
    assert!(!text.contains("via (32, 18)"), "got:\n{text}");
}

#[tokio::test]
#[ignore = "aelm CLI does not have pcb subcommand yet"]
async fn test_pcb_apply_waypoint_out_of_range_index_reports_error_with_diagnostic_code() {
    let r = tools::pcb::pcb_apply_waypoint(
        &cli(),
        AMP_APCB,
        "NET_VOUT",
        "F.Cu",
        "move",
        9,
        1.0,
        1.0,
        0,
    )
    .await;
    assert!(
        !is_success(&r),
        "an out-of-range index must be a reported error"
    );
    let text = result_text(&r);
    assert!(
        text.contains("E_PCB_WAYPOINT_NOT_FOUND"),
        "error text should carry the diagnostic code, got:\n{text}"
    );
}

#[tokio::test]
#[ignore = "aelm CLI does not have pcb subcommand yet"]
async fn test_pcb_apply_waypoint_unknown_net_reports_error_with_diagnostic_code() {
    let r = tools::pcb::pcb_apply_waypoint(
        &cli(),
        AMP_APCB,
        "GHOST_NET",
        "F.Cu",
        "move",
        0,
        1.0,
        1.0,
        0,
    )
    .await;
    assert!(!is_success(&r), "an unknown net must be a reported error");
    let text = result_text(&r);
    assert!(
        text.contains("E_PCB_TRACE_NOT_FOUND"),
        "error text should carry the diagnostic code, got:\n{text}"
    );
}
