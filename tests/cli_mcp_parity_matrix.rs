//! Exercises `aelm-mcp/docs/cli-mcp-parity.md`'s §1 "full parity" rows
//! against real `aelm` CLI runs and real MCP tool calls, asserting the
//! two produce equivalent results — the CLI/MCP analogue of
//! `crates/aelm-render-interactive/tests/interactive_capability_matrix.rs`
//! ("`VSCode` manual verification cannot silently diverge from the
//! automated pipeline"). Here the two paths being kept honest are "the
//! CLI subcommand a human/CI script would run" and "the MCP tool an
//! agent would call instead" (handoff task t77.7, L7).
//!
//! `scripts/check-cli-mcp-parity.sh` is the *doc-drift* gate (does the
//! doc mention every real command/tool at all); this file is the
//! *behavioral* gate (does the mapping the doc claims actually hold for
//! representative inputs). Both are required — a doc can mention a pair
//! that no longer agrees in practice, which only a real round-trip test
//! catches.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test code asserts via expect/unwrap"
)]

use std::path::PathBuf;

use aelm_mcp::cli_runner::AelmCli;
use aelm_mcp::tools;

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

/// Extracts the `{ success, data, diagnostics }` envelope's own `success`
/// field from an MCP tool result's text content (the DRC/parse-level
/// verdict), which is distinct from `CallToolResult::is_error`
/// (transport-level "did the tool call itself work", always `false` here
/// per `json_result`'s deliberate "surface diagnostics in-band" design —
/// see `aelm-mcp/src/tools/mod.rs`'s `error_result` doc comment). Parity
/// with the CLI's own `success` field must be checked at this envelope
/// level, not the transport level.
fn envelope_success(result: &rmcp::model::CallToolResult) -> bool {
    let text = result_text(result);
    let value: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("response is not JSON: {e}: {text}"));
    value["success"]
        .as_bool()
        .unwrap_or_else(|| panic!("response has no top-level `success` field: {text}"))
}

/// §1 row: `check` (CLI) <-> `validate` (MCP tool). Both must agree on
/// pass/fail for the same source.
#[tokio::test]
async fn test_parity_check_vs_validate_valid_source() {
    let source = rc_source();

    let cli_result = cli()
        .run_json(&["check", "--stdin", "--json"], Some(&source))
        .await
        .expect("aelm check --stdin --json");
    let cli_ok = cli_result["success"].as_bool().expect("success field");

    let mcp_result = tools::parse::validate(&cli(), &source).await;
    assert!(
        is_success(&mcp_result),
        "validate MCP tool call itself must not error at the transport level"
    );
    let mcp_ok = envelope_success(&mcp_result);

    assert_eq!(
        cli_ok, mcp_ok,
        "check (CLI) and validate (MCP) must agree on a valid source: cli={cli_ok} mcp={mcp_ok}"
    );
    assert!(cli_ok, "the rc_filter fixture is expected to be DRC-clean");
}

#[tokio::test]
async fn test_parity_check_vs_validate_invalid_source() {
    // `aelm-version: 0.7.0` header keeps this focused on the DRC failure
    // (undeclared part type) rather than tripping the unrelated
    // E_VERSION_001 "missing version header" diagnostic first.
    let source = "# aelm-version: 0.7.0\npart R { pins { a: passive @1 } symbol: resistor }\nmodule M { instances { R1: NoSuchPart } }\n";

    let cli_result = cli()
        .run_json(&["check", "--stdin", "--json"], Some(source))
        .await
        .expect("aelm check --stdin --json");
    let cli_ok = cli_result["success"].as_bool().expect("success field");

    let mcp_result = tools::parse::validate(&cli(), source).await;
    assert!(
        is_success(&mcp_result),
        "validate MCP tool call itself must not error at the transport level, \
         even when the *circuit* fails DRC (diagnostics stay in-band)"
    );
    let mcp_ok = envelope_success(&mcp_result);

    assert_eq!(
        cli_ok, mcp_ok,
        "check (CLI) and validate (MCP) must agree on an invalid source: cli={cli_ok} mcp={mcp_ok}"
    );
    assert!(!cli_ok, "an undeclared part type must fail DRC/parse");
}

/// §1 row: `apply-move` (CLI, `--dry-run --json`) <-> `apply_move` (MCP
/// tool). Both must produce the same modified source for the same input.
#[tokio::test]
async fn test_parity_apply_move_cli_vs_mcp_agree_on_output() {
    let source = rc_source();

    let file = tempfile::Builder::new()
        .suffix(".aelm")
        .tempfile()
        .expect("tempfile");
    std::fs::write(file.path(), &source).expect("write temp source");
    let cli_result = cli()
        .run_json(
            &[
                "apply-move",
                &file.path().to_string_lossy(),
                "R1",
                "2",
                "3",
                "--dry-run",
                "--json",
            ],
            None,
        )
        .await
        .expect("aelm apply-move --dry-run --json");
    let cli_source = cli_result["data"]["source"]
        .as_str()
        .expect("data.source in apply-move envelope")
        .to_string();

    let mcp_result = tools::edit::apply_move(&cli(), &source, "R1", 2.0, 3.0).await;
    assert!(is_success(&mcp_result), "apply_move MCP tool must succeed");
    let mcp_text = result_text(&mcp_result);
    let mcp_value: serde_json::Value =
        serde_json::from_str(&mcp_text).expect("apply_move MCP response is JSON");
    let mcp_source = mcp_value["data"]["source"]
        .as_str()
        .expect("data.source in apply_move MCP response")
        .to_string();

    assert_eq!(
        cli_source, mcp_source,
        "apply-move (CLI) and apply_move (MCP) must produce identical modified source"
    );
}

/// §3 documented gap: `apply-lock` (CLI) has no MCP tool. This test pins
/// that the CLI command remains real and functional (so the gap entry in
/// the doc stays accurate — if `apply-lock` were removed from the CLI, the
/// doc's §3 row would be stale, and this test would fail loudly instead
/// of silently going out of date).
#[tokio::test]
async fn test_apply_lock_cli_only_gap_still_real_on_cli() {
    let source = rc_source();
    let file = tempfile::Builder::new()
        .suffix(".aelm")
        .tempfile()
        .expect("tempfile");
    std::fs::write(file.path(), &source).expect("write temp source");

    let cli_result = cli()
        .run_json(
            &[
                "apply-lock",
                &file.path().to_string_lossy(),
                "R1",
                "layout_locked",
                "--dry-run",
                "--json",
            ],
            None,
        )
        .await
        .expect("aelm apply-lock --dry-run --json");
    assert_eq!(
        cli_result["success"].as_bool(),
        Some(true),
        "apply-lock must still work on the CLI (documented as CLI-only in §3)"
    );
}
