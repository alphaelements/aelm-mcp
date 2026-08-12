//! Edit tools: dry-run `aelm apply-*` operations that return modified source.
//!
//! `aelm apply-*` reads a file path (it has no `--stdin`), so each tool writes
//! the incoming source to a private temp file and runs the command with
//! `--dry-run --json`. `--dry-run` guarantees the file is never mutated; the
//! modified source and a line diff come back in the JSON envelope's
//! `data.{source,changes}`. The temp file is removed when it drops.

use std::io::Write;

use rmcp::model::CallToolResult;
use tempfile::Builder;

use crate::cli_runner::AelmCli;
use crate::error::CliError;

use super::{error_result, json_result};

/// Write `source` to a temp `.aelm` file and run `aelm <subcommand> <file>
/// <extra...> --dry-run --json`, returning the parsed envelope.
async fn run_apply(
    cli: &AelmCli,
    subcommand: &str,
    source: &str,
    extra: &[&str],
) -> CallToolResult {
    run_apply_with_sidecar(cli, subcommand, source, None, extra).await
}

/// Like [`run_apply`], but additionally materializes `astyle_source` (when
/// present) as the sibling `.astyle` file the CLI derives via
/// `input.with_extension("astyle")` before invoking the subcommand.
///
/// Group-construction tools (`apply_create_group` / `apply_ungroup`) operate
/// on `.astyle`, not `.aelm` — without this, the CLI always sees an empty
/// sidecar because `run_apply`'s temp `.aelm` has no `.astyle` next to it,
/// making `apply_ungroup` permanently unable to find any group and
/// `apply_create_group` unable to compose across calls (round-trip via
/// `data.astyle_source` is the only way to carry state forward between MCP
/// calls, since each call is a fresh CLI process on a fresh temp file).
async fn run_apply_with_sidecar(
    cli: &AelmCli,
    subcommand: &str,
    source: &str,
    astyle_source: Option<&str>,
    extra: &[&str],
) -> CallToolResult {
    let file = match Builder::new().suffix(".aelm").tempfile() {
        Ok(mut f) => {
            if let Err(e) = f.write_all(source.as_bytes()).and_then(|()| f.flush()) {
                return error_result(&CliError::Io(e));
            }
            f
        }
        Err(e) => return error_result(&CliError::Io(e)),
    };

    let path = file.path().to_string_lossy().into_owned();
    let astyle_path = std::path::Path::new(file.path()).with_extension("astyle");
    if let Some(astyle) = astyle_source {
        if let Err(e) = std::fs::write(&astyle_path, astyle) {
            return error_result(&CliError::Io(e));
        }
    }

    let mut args: Vec<&str> = vec![subcommand, &path];
    args.extend_from_slice(extra);
    args.push("--dry-run");
    args.push("--json");

    let result = match cli.run_json(&args, None).await {
        Ok(v) => json_result(&v),
        Err(e) => error_result(&e),
    };

    if astyle_source.is_some() {
        // `--dry-run` never writes the sidecar back, but clean up in case a
        // future change to the CLI subcommand ever does.
        let _ = std::fs::remove_file(&astyle_path);
    }
    result
    // `file` drops here, removing the temp `.aelm` file.
}

/// `apply_move` — move an instance to `(x, y)` (grid-snapped by the CLI).
pub async fn apply_move(
    cli: &AelmCli,
    source: &str,
    instance: &str,
    x: f64,
    y: f64,
) -> CallToolResult {
    let (xs, ys) = (x.to_string(), y.to_string());
    run_apply(cli, "apply-move", source, &[instance, &xs, &ys]).await
}

/// `apply_rotate` — rotate an instance by `degrees`.
pub async fn apply_rotate(
    cli: &AelmCli,
    source: &str,
    instance: &str,
    degrees: i64,
) -> CallToolResult {
    let d = degrees.to_string();
    run_apply(cli, "apply-rotate", source, &[instance, &d]).await
}

/// `apply_mirror` — mirror an instance across an axis (`x` or `y`).
pub async fn apply_mirror(
    cli: &AelmCli,
    source: &str,
    instance: &str,
    axis: &str,
) -> CallToolResult {
    run_apply(cli, "apply-mirror", source, &[instance, axis]).await
}

/// `apply_add_connection` — add a connection between two pins.
pub async fn apply_add_connection(
    cli: &AelmCli,
    source: &str,
    from_pin: &str,
    to_pin: &str,
) -> CallToolResult {
    run_apply(cli, "apply-add-connection", source, &[from_pin, to_pin]).await
}

/// `apply_delete_connection` — remove a connection between two pins.
pub async fn apply_delete_connection(
    cli: &AelmCli,
    source: &str,
    from_pin: &str,
    to_pin: &str,
) -> CallToolResult {
    run_apply(cli, "apply-delete-connection", source, &[from_pin, to_pin]).await
}

/// `apply_create_group` — build a new `.astyle` group from `member_ids`
/// (any mix of instance / block / net-tap names). Metadata-only edit: never
/// touches `.aelm`, never triggers a pipeline re-layout. Response envelope
/// carries the updated `.astyle` text as `data.astyle_source`.
///
/// `astyle_source` is the caller's current stylesheet (e.g. carried forward
/// from a previous `apply_create_group`/`apply_ungroup` response's
/// `data.astyle_source`), or `None` to start from an empty sheet. Without
/// it, every call would silently operate against an empty stylesheet and
/// group creation could never compose across calls.
pub async fn apply_create_group(
    cli: &AelmCli,
    source: &str,
    astyle_source: Option<&str>,
    member_ids: &[String],
    name: &str,
) -> CallToolResult {
    let mut extra: Vec<&str> = vec![name];
    extra.extend(member_ids.iter().map(String::as_str));
    run_apply_with_sidecar(cli, "apply-create-group", source, astyle_source, &extra).await
}

/// `apply_ungroup` — remove a named group from `.astyle`. Response envelope
/// carries the updated `.astyle` text as `data.astyle_source`.
///
/// `astyle_source` is the caller's current stylesheet (typically the
/// `data.astyle_source` returned by the `apply_create_group` call that
/// built the group being removed); without it there is no group to find,
/// and `apply_ungroup` would fail on every input.
pub async fn apply_ungroup(
    cli: &AelmCli,
    source: &str,
    astyle_source: Option<&str>,
    group_name: &str,
) -> CallToolResult {
    run_apply_with_sidecar(cli, "apply-ungroup", source, astyle_source, &[group_name]).await
}

/// `apply_promote_group` — promote a named `.astyle` group to a
/// `block(shape: none)` instance (t74.11, "Promote to local-coordinate
/// block"). One-way, explicit-only. Response envelope carries both updated
/// sources (`data.aelm_source`, `data.astyle_source`) and the connections
/// flagged as crossing the new block boundary (`data.affected_connections`)
/// — this operation never rewires those connections itself.
///
/// `astyle_source` is the caller's current stylesheet (typically the
/// `data.astyle_source` returned by the `apply_create_group` call that
/// built the group being promoted); without it there is no group to find.
pub async fn apply_promote_group(
    cli: &AelmCli,
    source: &str,
    astyle_source: Option<&str>,
    group_name: &str,
) -> CallToolResult {
    run_apply_with_sidecar(
        cli,
        "apply-promote-group",
        source,
        astyle_source,
        &[group_name],
    )
    .await
}
