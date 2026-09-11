//! Edit tools: dry-run `aelm apply-*` operations that return modified source.
//!
//! `aelm apply-*` reads a file path (it has no `--stdin`), so each tool writes
//! the incoming source to a private temp file and runs the command with
//! `--dry-run --json`. `--dry-run` guarantees the file is never mutated; the
//! modified source and a line diff come back in the JSON envelope's
//! `data.{source,changes}`. The temp file is removed when it drops.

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
    run_apply_with_sidecar(cli, &[subcommand], source, None, extra).await
}

/// Like [`run_apply`], but for a multi-token subcommand path (e.g. `aelm
/// fields set <file> ...`, where `"fields"` and `"set"` must be two
/// separate process arguments — `Command::args` does not split on
/// whitespace within one `&str`).
async fn run_apply_multi(
    cli: &AelmCli,
    subcommand: &[&str],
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
    subcommand: &[&str],
    source: &str,
    astyle_source: Option<&str>,
    extra: &[&str],
) -> CallToolResult {
    // The source gets its own temp *directory*, not a bare temp file in the
    // shared system temp dir: the CLI resolves a project by looking for a
    // sibling `.aproj`, so a stray project file another process happened to
    // leave in the system temp dir would otherwise be picked up as this
    // source's own project. A private directory makes sibling lookup
    // deterministic (only this call's `.aelm` and `.astyle` are in scope).
    let dir = match Builder::new().prefix("aelm-apply-").tempdir() {
        Ok(d) => d,
        Err(e) => return error_result(&CliError::Io(e)),
    };
    let aelm_path = dir.path().join("input.aelm");
    if let Err(e) = std::fs::write(&aelm_path, source) {
        return error_result(&CliError::Io(e));
    }
    if let Some(astyle) = astyle_source {
        if let Err(e) = std::fs::write(dir.path().join("input.astyle"), astyle) {
            return error_result(&CliError::Io(e));
        }
    }

    let path = aelm_path.to_string_lossy().into_owned();
    let mut args: Vec<&str> = Vec::with_capacity(subcommand.len() + extra.len() + 3);
    args.extend_from_slice(subcommand);
    args.push(&path);
    args.extend_from_slice(extra);
    args.push("--dry-run");
    args.push("--json");

    match cli.run_json(&args, None).await {
        Ok(v) => json_result(&v),
        Err(e) => error_result(&e),
    }
    // `dir` drops here, removing the temp directory and everything in it.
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

/// `set_field_display` — set field display properties (`visible`,
/// `offset`, `anchor`, ...) on one instance's `fields {}` entry (`t255`
/// §6.1/§7.2). CLI: `aelm fields set <file> <instance> <field> [flags]
/// --dry-run --json`. N-03: this is the sole visibility/display-property
/// entry point — there is no separate `set_field_visibility` tool; pass
/// only `visible` in `flags` for a visibility-only change.
///
/// `auto_avoid_collision` (BD-FieldDisplay §9.3) maps to the CLI's
/// `--auto-avoid-collision`: `offset` becomes the search's starting point
/// rather than the value written. Defaults to `false` at the tool boundary,
/// so an omitted argument emits no flag at all and the CLI invocation is
/// byte-identical to the pre-§9.3 one.
#[allow(
    clippy::too_many_arguments,
    reason = "1:1 with FieldDisplay's properties (t255 §3.1)"
)]
pub async fn set_field_display(
    cli: &AelmCli,
    source: &str,
    instance: &str,
    field: &str,
    visible: Option<bool>,
    offset: Option<(f64, f64)>,
    anchor: Option<&str>,
    v_anchor: Option<&str>,
    font_size: Option<f64>,
    font_weight: Option<&str>,
    rotation: Option<f64>,
    color: Option<&str>,
    format: Option<&str>,
    auto_avoid_collision: bool,
) -> CallToolResult {
    let mut extra: Vec<String> = Vec::new();
    match visible {
        Some(true) => extra.push("--visible".to_string()),
        Some(false) => extra.push("--hidden".to_string()),
        None => {}
    }
    if let Some((x, y)) = offset {
        extra.push("--offset".to_string());
        extra.push(format!("{x},{y}"));
    }
    if let Some(a) = anchor {
        extra.push("--anchor".to_string());
        extra.push(a.to_string());
    }
    if let Some(v) = v_anchor {
        extra.push("--v-anchor".to_string());
        extra.push(v.to_string());
    }
    if let Some(fs) = font_size {
        extra.push("--font-size".to_string());
        extra.push(fs.to_string());
    }
    if let Some(fw) = font_weight {
        extra.push("--font-weight".to_string());
        extra.push(fw.to_string());
    }
    if let Some(r) = rotation {
        extra.push("--rotation".to_string());
        extra.push(r.to_string());
    }
    if let Some(c) = color {
        extra.push("--color".to_string());
        extra.push(c.to_string());
    }
    if let Some(f) = format {
        extra.push("--format".to_string());
        extra.push(f.to_string());
    }
    if auto_avoid_collision {
        extra.push("--auto-avoid-collision".to_string());
    }
    let extra_refs: Vec<&str> = std::iter::once(instance)
        .chain(std::iter::once(field))
        .chain(extra.iter().map(String::as_str))
        .collect();
    run_apply_multi(cli, &["fields", "set"], source, &extra_refs).await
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
    run_apply_with_sidecar(cli, &["apply-create-group"], source, astyle_source, &extra).await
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
    run_apply_with_sidecar(
        cli,
        &["apply-ungroup"],
        source,
        astyle_source,
        &[group_name],
    )
    .await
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
        &["apply-promote-group"],
        source,
        astyle_source,
        &[group_name],
    )
    .await
}
