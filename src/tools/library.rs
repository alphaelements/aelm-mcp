//! Library tools: validate/compile authoring assets and discover public catalogs.

use std::io::{Read, Write};

use rmcp::model::{CallToolResult, Content};
use serde_json::json;
use tempfile::Builder;

use crate::cli_runner::AelmCli;
use crate::error::CliError;

use super::{error_result, json_result};

/// `validate_library` — validate a `.alib` file or directory.
/// CLI: `aelm lib validate <path> --json`
pub async fn validate_library(cli: &AelmCli, path: &str) -> CallToolResult {
    match cli
        .run_json(&["lib", "validate", path, "--json"], None)
        .await
    {
        Ok(v) => json_result(&v),
        Err(e) => error_result(&e),
    }
}

/// `compile_svg_to_symbol` — convert SVG artwork into an Aelm `symbol {}` block.
///
/// The SVG is written to a temp file and compiled with `--to-aelm`; the result
/// is read back from a temp output file. Both temp files drop afterwards.
pub async fn compile_svg_to_symbol(cli: &AelmCli, svg: &str) -> CallToolResult {
    let src = match Builder::new().suffix(".svg").tempfile() {
        Ok(mut f) => {
            if let Err(e) = f.write_all(svg.as_bytes()).and_then(|()| f.flush()) {
                return error_result(&CliError::Io(e));
            }
            f
        }
        Err(e) => return error_result(&CliError::Io(e)),
    };
    let out = match Builder::new().suffix(".alib").tempfile() {
        Ok(f) => f,
        Err(e) => return error_result(&CliError::Io(e)),
    };

    let src_path = src.path().to_string_lossy().into_owned();
    let out_path = out.path().to_string_lossy().into_owned();

    match cli
        .run_binary(
            &["lib", "compile", &src_path, "-o", &out_path, "--to-aelm"],
            None,
        )
        .await
    {
        Ok(_) => {
            let mut contents = String::new();
            match std::fs::File::open(&out_path).and_then(|mut f| f.read_to_string(&mut contents)) {
                Ok(_) => CallToolResult::success(vec![Content::text(contents)]),
                Err(e) => error_result(&CliError::Io(e)),
            }
        }
        Err(e) => error_result(&e),
    }
}

/// `suggest_symbol_pins` — suggest pin placement candidates for SVG artwork
/// without `<aelm:pin>` elements.
///
/// The SVG is written to a temp file and analysed with `aelm lib suggest-pins`;
/// the JSON report listing vertices and edge midpoints is returned.
pub async fn suggest_symbol_pins(cli: &AelmCli, svg: &str) -> CallToolResult {
    let src = match Builder::new().suffix(".svg").tempfile() {
        Ok(mut f) => {
            if let Err(e) = f.write_all(svg.as_bytes()).and_then(|()| f.flush()) {
                return error_result(&CliError::Io(e));
            }
            f
        }
        Err(e) => return error_result(&CliError::Io(e)),
    };

    let src_path = src.path().to_string_lossy().into_owned();

    match cli
        .run_json(&["lib", "suggest-pins", &src_path, "--json"], None)
        .await
    {
        Ok(value) => json_result(&value),
        Err(e) => error_result(&e),
    }
}

/// Read-only catalog search for published part IDs.
///
/// The catalog is supplied explicitly as a local file, so this command never
/// contacts a registry or writes a project/cache.
pub async fn search_libraries(
    cli: &AelmCli,
    query: &str,
    catalog: &str,
    project: Option<&str>,
) -> CallToolResult {
    catalog_command(cli, "search", Some(query), catalog, "part", project).await
}

/// Read-only metadata lookup for a published part ID.
pub async fn get_library_info(
    cli: &AelmCli,
    id: &str,
    catalog: &str,
    project: Option<&str>,
) -> CallToolResult {
    catalog_command(cli, "info", Some(id), catalog, "part", project).await
}

/// Read-only catalog search for published routed module IDs.
pub async fn search_modules(
    cli: &AelmCli,
    query: &str,
    catalog: &str,
    project: Option<&str>,
) -> CallToolResult {
    catalog_command(cli, "search", Some(query), catalog, "module", project).await
}

/// Read-only metadata lookup for a published routed module ID.
pub async fn get_module(
    cli: &AelmCli,
    id: &str,
    catalog: &str,
    project: Option<&str>,
) -> CallToolResult {
    catalog_command(cli, "info", Some(id), catalog, "module", project).await
}

/// Explicitly resolve a project and hydrate the CLI-owned immutable cache.
///
/// This is the sole catalog tool that can write `aelm.lock` or a cache and it
/// may contact Git remotes unless the caller chooses `offline`.
pub async fn fetch_libraries(
    cli: &AelmCli,
    project: &str,
    catalog: &str,
    cache_dir: Option<&str>,
    offline: bool,
    locked: bool,
) -> CallToolResult {
    let mut args = vec![
        "lib".to_string(),
        "fetch".to_string(),
        project.to_string(),
        "--catalog".to_string(),
        catalog.to_string(),
    ];
    if let Some(cache_dir) = cache_dir {
        args.extend(["--cache-dir".to_string(), cache_dir.to_string()]);
    }
    if offline {
        args.push("--offline".to_string());
    }
    if locked {
        args.push("--locked".to_string());
    }
    args.push("--json".to_string());
    run_json_args(cli, args).await
}

/// Fork an immutable external module into an editable local path library.
///
/// This is an explicit filesystem mutation: the CLI performs checksum and
/// collision validation, stages the dependency closure, then atomically
/// updates the project file.
pub async fn fork_module(
    cli: &AelmCli,
    module: &str,
    project: &str,
    name: &str,
    output_dir: &str,
    cache_dir: Option<&str>,
) -> CallToolResult {
    let mut args = vec![
        "lib".to_string(),
        "fork".to_string(),
        module.to_string(),
        "--project".to_string(),
        project.to_string(),
        "--name".to_string(),
        name.to_string(),
        "--output-dir".to_string(),
        output_dir.to_string(),
    ];
    if let Some(cache_dir) = cache_dir {
        args.extend(["--cache-dir".to_string(), cache_dir.to_string()]);
    }
    args.push("--json".to_string());
    run_json_args(cli, args).await
}

/// Produce a placement-ready instance line without fetching or modifying a file.
pub fn instantiate_module(
    instance: &str,
    definition: &str,
    x: f64,
    y: f64,
    rotation: Option<i64>,
) -> CallToolResult {
    if !is_identifier(instance) || !is_identifier(definition) {
        return error_result(&CliError::InvalidArgument(
            "instance and definition must be Aelm identifiers".to_string(),
        ));
    }
    if !x.is_finite() || !y.is_finite() {
        return error_result(&CliError::InvalidArgument(
            "placement coordinates must be finite numbers".to_string(),
        ));
    }
    let rotation = rotation.unwrap_or(0);
    let source = if rotation == 0 {
        format!("{instance}: {definition} place: ({x}, {y})")
    } else {
        format!("{instance}: {definition} place: ({x}, {y}) rot: {rotation}")
    };
    json_result(&json!({
        "success": true,
        "data": {
            "instance": instance,
            "definition": definition,
            "source": source,
            "writes": false,
            "network": false,
            "note": "Add this line inside instances {} after importing the fetched module definition."
        },
        "diagnostics": []
    }))
}

async fn catalog_command(
    cli: &AelmCli,
    command: &str,
    value: Option<&str>,
    catalog: &str,
    kind: &str,
    project: Option<&str>,
) -> CallToolResult {
    let mut args = vec!["lib".to_string(), command.to_string()];
    if let Some(value) = value {
        args.push(value.to_string());
    }
    args.extend([
        "--catalog".to_string(),
        catalog.to_string(),
        "--kind".to_string(),
        kind.to_string(),
    ]);
    if let Some(project) = project {
        args.extend(["--project".to_string(), project.to_string()]);
    }
    args.push("--json".to_string());
    run_json_args(cli, args).await
}

async fn run_json_args(cli: &AelmCli, args: Vec<String>) -> CallToolResult {
    let refs: Vec<_> = args.iter().map(String::as_str).collect();
    match cli.run_json(&refs, None).await {
        Ok(value) => json_result(&value),
        Err(error) => error_result(&error),
    }
}

fn is_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(chars.next(), Some(first) if first.is_ascii_alphabetic() || first == '_')
        && chars.all(|character| character.is_ascii_alphanumeric() || character == '_')
}

#[cfg(test)]
mod catalog_tests {
    use super::*;

    #[test]
    fn instantiate_module_returns_placement_ready_source() {
        let result = instantiate_module("DEC1", "IovddDecoupling", 8.0, -4.0, Some(90));
        assert_eq!(result.is_error, Some(false));
        let text = result.content[0]
            .raw
            .as_text()
            .expect("text result")
            .text
            .clone();
        assert!(text.contains("DEC1: IovddDecoupling place: (8, -4) rot: 90"));
        assert!(text.contains("\"network\": false"));
    }

    #[test]
    fn instantiate_module_rejects_non_identifiers() {
        let result = instantiate_module("DEC-1", "IovddDecoupling", 0.0, 0.0, None);
        assert_eq!(result.is_error, Some(true));
    }

    #[test]
    fn test_is_identifier_rejects_invalid_names() {
        assert!(!is_identifier(""));
        assert!(!is_identifier("1abc"));
        assert!(!is_identifier("has-dash"));
    }
}
