//! Drill-down export tool: one SVG per module level of a hierarchical block
//! diagram, linked parent to child.
//!
//! The tool runs `aelm export-drilldown --json` into a private temp
//! directory and returns the CLI's envelope with each level's SVG text
//! attached, so the model receives exactly the files the CLI writes.

use std::path::Path;

use rmcp::model::{CallToolResult, Content};
use serde_json::Value;
use tempfile::Builder;

use crate::cli_runner::AelmCli;
use crate::error::CliError;

use super::{error_result, json_result};

/// Attach each `data.levels[].file` SVG from `out_dir` as `svg`, and drop the
/// CLI's `data.out_dir`, which names a directory that no longer exists once
/// the call returns.
fn attach_svgs(mut env: Value, out_dir: &Path) -> Result<Value, CliError> {
    let data = env
        .get_mut("data")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| CliError::JsonParse("export-drilldown envelope has no data".to_string()))?;
    data.remove("out_dir");
    let levels = data
        .get_mut("levels")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| CliError::JsonParse("export-drilldown data has no levels".to_string()))?;
    for level in levels {
        let file = level
            .get("file")
            .and_then(Value::as_str)
            .ok_or_else(|| CliError::JsonParse("level has no file name".to_string()))?
            .to_string();
        let svg = std::fs::read_to_string(out_dir.join(&file))?;
        level
            .as_object_mut()
            .ok_or_else(|| CliError::JsonParse("level is not an object".to_string()))?
            .insert("svg".to_string(), Value::String(svg));
    }
    Ok(env)
}

fn has_levels(env: &Value) -> bool {
    env.pointer("/data/levels")
        .and_then(Value::as_array)
        .is_some_and(|levels| !levels.is_empty())
}

/// `export_drilldown` — export every module level reachable from a root
/// `.aelm` file as linked SVGs.
/// CLI: `aelm export-drilldown <path> --out-dir <dir> [--module <name>] --json`
pub async fn export_drilldown(cli: &AelmCli, path: &str, module: Option<&str>) -> CallToolResult {
    let out = match Builder::new().prefix("aelm-drilldown-").tempdir() {
        Ok(dir) => dir,
        Err(e) => return error_result(&CliError::Io(e)),
    };
    let out_dir = out.path().to_string_lossy().into_owned();
    let mut args = vec!["export-drilldown", path, "--out-dir", &out_dir, "--json"];
    if let Some(name) = module {
        args.extend(["--module", name]);
    }
    let env = match cli.run_json(&args, None).await {
        Ok(env) => env,
        Err(e) => return error_result(&e),
    };
    let failed_before_export = !has_levels(&env);
    match attach_svgs(env, out.path()) {
        Ok(env) if failed_before_export => {
            let text = serde_json::to_string_pretty(&env).unwrap_or_else(|_| env.to_string());
            CallToolResult::error(vec![Content::text(text)])
        }
        Ok(env) => json_result(&env),
        Err(e) => error_result(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn envelope() -> Value {
        json!({
            "success": true,
            "data": {
                "out_dir": "/tmp/gone",
                "levels": [
                    {"module": "Top", "file": "Top.svg"},
                    {"module": "Kid", "file": "Kid.svg"}
                ]
            },
            "diagnostics": []
        })
    }

    #[test]
    fn test_attach_svgs_reads_each_level_file_and_drops_out_dir() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Top.svg"), "<svg>top</svg>").unwrap();
        std::fs::write(dir.path().join("Kid.svg"), "<svg>kid</svg>").unwrap();
        let env = attach_svgs(envelope(), dir.path()).unwrap();
        assert_eq!(env["data"]["levels"][0]["svg"], "<svg>top</svg>");
        assert_eq!(env["data"]["levels"][1]["svg"], "<svg>kid</svg>");
        assert!(env["data"].get("out_dir").is_none());
    }

    #[test]
    fn test_attach_svgs_missing_file_is_an_error_not_an_empty_svg() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Top.svg"), "<svg/>").unwrap();
        let err = attach_svgs(envelope(), dir.path()).unwrap_err();
        assert!(matches!(err, CliError::Io(_)), "{err:?}");
    }

    #[test]
    fn test_attach_svgs_envelope_without_levels_is_a_parse_error() {
        let dir = tempfile::tempdir().unwrap();
        let err = attach_svgs(json!({"data": {}}), dir.path()).unwrap_err();
        assert!(matches!(err, CliError::JsonParse(_)), "{err:?}");
    }

    #[test]
    fn test_has_levels_false_for_empty_or_missing_levels() {
        assert!(!has_levels(&json!({"data": {"levels": []}})));
        assert!(!has_levels(&json!({"data": {}})));
        assert!(has_levels(&envelope()));
    }
}
