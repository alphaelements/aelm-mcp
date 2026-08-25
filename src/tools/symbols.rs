//! Symbol template tools: list, info, suggest.

use rmcp::model::CallToolResult;

use crate::cli_runner::AelmCli;

use super::{error_result, json_result};

/// `list_symbols` — enumerate built-in + user-defined symbol templates.
/// CLI: `aelm symbols list --json [--category <c>]`
pub async fn list_symbols(cli: &AelmCli, category: Option<&str>) -> CallToolResult {
    let mut args = vec!["symbols", "list", "--json"];
    if let Some(c) = category {
        args.push("--category");
        args.push(c);
    }
    match cli.run_json(&args, None).await {
        Ok(v) => json_result(&v),
        Err(e) => error_result(&e),
    }
}

/// `get_symbol_info` — detailed symbol info (pins, bounds, draw commands, metadata).
/// CLI: `aelm symbols info <name> --json [--params K=V ...]`
pub async fn get_symbol_info(
    cli: &AelmCli,
    name: &str,
    params: &[(String, u32)],
) -> CallToolResult {
    let mut args = vec![
        "symbols".to_string(),
        "info".to_string(),
        name.to_string(),
        "--json".to_string(),
    ];
    if !params.is_empty() {
        args.push("--params".to_string());
        for (k, v) in params {
            args.push(format!("{k}={v}"));
        }
    }
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    match cli.run_json(&refs, None).await {
        Ok(v) => json_result(&v),
        Err(e) => error_result(&e),
    }
}

/// `suggest_symbol_template` — match pin configuration against builtin templates.
/// CLI: `aelm symbols suggest --json --pins <specs> [--kind-hint <hint>]`
pub async fn suggest_symbol_template(
    cli: &AelmCli,
    pins: &[String],
    kind_hint: Option<&str>,
) -> CallToolResult {
    let pin_csv = pins.join(",");
    let mut args = vec!["symbols", "suggest", "--json", "--pins", &pin_csv];
    if let Some(hint) = kind_hint {
        args.push("--kind-hint");
        args.push(hint);
    }
    match cli.run_json(&args, None).await {
        Ok(v) => json_result(&v),
        Err(e) => error_result(&e),
    }
}
