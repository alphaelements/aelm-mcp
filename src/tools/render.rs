//! Render tools: full circuit to SVG/PNG, and a single symbol to SVG.
//!
//! Circuit rendering goes through `aelm pipeline --stages render`, which returns
//! the image in the JSON envelope's `data.render.image_base64` field — for SVG
//! that field carries the raw XML, for PNG it is standard base64. This avoids
//! the stdin → `-o -` path, which does not stream binary cleanly.

use rmcp::model::{CallToolResult, Content};
use serde_json::Value;

use crate::cli_runner::AelmCli;

use super::{error_result, svg_result};

/// Map a caller-supplied theme to the CLI's `--theme` value, defaulting to light.
fn theme_arg(theme: Option<&str>) -> &str {
    match theme {
        Some("dark") => "dark",
        _ => "light",
    }
}

/// Extract `data.render.image_base64` from a pipeline JSON envelope.
fn render_field<'a>(env: &'a Value, key: &str) -> Option<&'a str> {
    env.get("data")?.get("render")?.get(key)?.as_str()
}

/// When a pipeline envelope reports `success: false` (e.g. a per-net routing
/// failure, t286), format its `diagnostics` array as human-readable text so
/// an MCP caller sees the same `E-RTE-001` messages the CLI reports — the
/// image itself is still returned alongside this (routing partial-failure
/// does not suppress the render), so this never replaces the image content,
/// only supplements it.
fn diagnostics_text(env: &Value) -> Option<String> {
    let success = env.get("success").and_then(Value::as_bool).unwrap_or(true);
    if success {
        return None;
    }
    let diagnostics = env.get("diagnostics").and_then(Value::as_array)?;
    if diagnostics.is_empty() {
        return None;
    }
    let mut lines = vec!["render reported diagnostics (success: false):".to_string()];
    for d in diagnostics {
        let code = d.get("code").and_then(Value::as_str).unwrap_or("?");
        let severity = d.get("severity").and_then(Value::as_str).unwrap_or("?");
        let message = d.get("message").and_then(Value::as_str).unwrap_or("");
        lines.push(format!("- [{severity}] {code}: {message}"));
    }
    Some(lines.join("\n"))
}

/// Append a diagnostics text block to an existing successful result, if the
/// envelope reports `success: false` with a non-empty `diagnostics` array.
/// The result's `is_error` stays `false` — a partial routing failure is a
/// warning inside a successful tool call, not a tool-call failure, since the
/// image is still returned (t286/t294).
fn append_diagnostics(mut result: CallToolResult, env: &Value) -> CallToolResult {
    if let Some(text) = diagnostics_text(env) {
        result.content.push(Content::text(text));
    }
    result
}

/// `render_svg` — render a circuit to SVG.
/// CLI: `aelm pipeline --stdin --stages render --render-format svg --json`
pub async fn render_svg(cli: &AelmCli, source: &str, theme: Option<&str>) -> CallToolResult {
    let args = [
        "pipeline",
        "--stdin",
        "--stages",
        "render",
        "--render-format",
        "svg",
        "--theme",
        theme_arg(theme),
        "--json",
    ];
    match cli.run_json(&args, Some(source)).await {
        Ok(env) => match render_field(&env, "image_base64") {
            Some(svg) => append_diagnostics(svg_result(svg), &env),
            None => CallToolResult::error(vec![Content::text(
                "render produced no image; see diagnostics".to_string(),
            )]),
        },
        Err(e) => error_result(&e),
    }
}

/// `render_png` — render a circuit to PNG (base64 image content).
/// CLI: `aelm pipeline --stdin --stages render --render-format png --dpi <dpi> --json`
pub async fn render_png(
    cli: &AelmCli,
    source: &str,
    dpi: Option<u32>,
    theme: Option<&str>,
) -> CallToolResult {
    let dpi_str = dpi.unwrap_or(150).to_string();
    let args = [
        "pipeline",
        "--stdin",
        "--stages",
        "render",
        "--render-format",
        "png",
        "--dpi",
        &dpi_str,
        "--theme",
        theme_arg(theme),
        "--json",
    ];
    match cli.run_json(&args, Some(source)).await {
        Ok(env) => match render_field(&env, "image_base64") {
            // pipeline already base64-encodes PNG bytes — pass through.
            Some(b64) => {
                let result =
                    CallToolResult::success(vec![Content::image(b64.to_string(), "image/png")]);
                append_diagnostics(result, &env)
            }
            None => CallToolResult::error(vec![Content::text(
                "render produced no image; see diagnostics".to_string(),
            )]),
        },
        Err(e) => error_result(&e),
    }
}

/// `render_symbol` — render a single symbol template to SVG.
/// CLI: `aelm symbols render <name>` (SVG to stdout by default)
pub async fn render_symbol(cli: &AelmCli, name: &str) -> CallToolResult {
    match cli.run_binary(&["symbols", "render", name], None).await {
        Ok(bytes) => svg_result(&String::from_utf8_lossy(&bytes)),
        Err(e) => error_result(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_theme_arg_dark() {
        assert_eq!(theme_arg(Some("dark")), "dark");
    }

    #[test]
    fn test_theme_arg_defaults_light() {
        assert_eq!(theme_arg(None), "light");
        assert_eq!(theme_arg(Some("bogus")), "light");
        assert_eq!(theme_arg(Some("light")), "light");
    }

    #[test]
    fn test_render_field_extracts_image() {
        let env = serde_json::json!({
            "data": { "render": { "image_base64": "<svg/>", "format": "svg" } }
        });
        assert_eq!(render_field(&env, "image_base64"), Some("<svg/>"));
    }

    #[test]
    fn test_render_field_missing_returns_none() {
        let env = serde_json::json!({ "data": { "check": {} } });
        assert_eq!(render_field(&env, "image_base64"), None);
    }

    #[test]
    fn test_diagnostics_text_none_when_success_true() {
        let env = serde_json::json!({
            "success": true,
            "diagnostics": [],
            "data": { "render": { "image_base64": "<svg/>" } }
        });
        assert_eq!(diagnostics_text(&env), None);
    }

    #[test]
    fn test_diagnostics_text_none_when_success_missing() {
        // Older/other envelope shapes without a `success` field should not
        // be treated as failures.
        let env = serde_json::json!({ "data": { "render": { "image_base64": "<svg/>" } } });
        assert_eq!(diagnostics_text(&env), None);
    }

    #[test]
    fn test_diagnostics_text_formats_routing_failure() {
        let env = serde_json::json!({
            "success": false,
            "data": { "render": { "image_base64": "<svg/>" } },
            "diagnostics": [
                {
                    "code": "E-RTE-001",
                    "severity": "error",
                    "message": "routing failed: failed to route net 'net_U1_p2_C7_p1' between U1 and C7 (congestion: 0%)"
                }
            ]
        });
        let text = diagnostics_text(&env).expect("diagnostics text expected");
        assert!(text.contains("E-RTE-001"));
        assert!(text.contains("U1"));
        assert!(text.contains("C7"));
        assert!(text.contains("error"));
    }

    #[test]
    fn test_diagnostics_text_none_when_success_false_but_diagnostics_empty() {
        let env = serde_json::json!({
            "success": false,
            "data": { "render": { "image_base64": "<svg/>" } },
            "diagnostics": []
        });
        assert_eq!(diagnostics_text(&env), None);
    }

    #[test]
    fn test_append_diagnostics_adds_text_content_on_failure() {
        let env = serde_json::json!({
            "success": false,
            "diagnostics": [
                { "code": "E-RTE-001", "severity": "error", "message": "routing failed" }
            ]
        });
        let base = svg_result("<svg></svg>");
        let before_len = base.content.len();
        let appended = append_diagnostics(base, &env);
        assert_eq!(appended.content.len(), before_len + 1);
        assert_eq!(appended.is_error, Some(false));
        let last = appended.content.last().unwrap().raw.as_text().unwrap();
        assert!(last.text.contains("E-RTE-001"));
    }

    #[test]
    fn test_append_diagnostics_no_change_on_success() {
        let env = serde_json::json!({ "success": true, "diagnostics": [] });
        let base = svg_result("<svg></svg>");
        let before_len = base.content.len();
        let appended = append_diagnostics(base, &env);
        assert_eq!(appended.content.len(), before_len);
    }
}
