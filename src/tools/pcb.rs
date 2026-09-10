//! PCB tools: read-only schematic ↔ board synchronization status.
//!
//! `aelm pcb status` takes file paths (`.apcb`/`.afp`/`.aelm`/`.astyle`), not
//! `--stdin` source text like the schematic-side tools — every source is
//! written to a private temp directory (dropped when the function returns),
//! then the CLI is invoked with those paths, mirroring
//! `library::compile_svg_to_symbol`'s temp-file pattern.
//!
//! A dedicated [`tempfile::TempDir`] per call (rather than loose
//! [`tempfile::NamedTempFile`]s sharing the OS temp root) matters here
//! specifically: `aelm pcb status`/`check`/`export-svg`/`route` all scan the
//! `.apcb`'s own sibling directory for an adjacent `.aproj` (`aproj_adjacent_
//! to_input`) — a stray `.aproj` left behind by an unrelated process/test run
//! anywhere in the shared OS temp root would otherwise silently leak into
//! this lookup and misresolve the schematic (`E_PROJ_002` unread project
//! files, or a wrong `pcb_bindings{}` reverse lookup), a real failure mode
//! observed while writing this module's own tests.

use std::io::Write;

use rmcp::model::CallToolResult;
use tempfile::TempDir;

use crate::cli_runner::AelmCli;
use crate::error::CliError;

use super::{error_result, json_result, svg_result};

fn write_in(dir: &TempDir, name: &str, contents: &str) -> Result<std::path::PathBuf, CliError> {
    let path = dir.path().join(name);
    let mut f = std::fs::File::create(&path).map_err(CliError::Io)?;
    f.write_all(contents.as_bytes())
        .and_then(|()| f.flush())
        .map_err(CliError::Io)?;
    Ok(path)
}

/// `pcb_sync_status` — read-only schematic ↔ board synchronization report
/// (t363.7.1, S1): added/removed/renamed schematic instances, board copper on
/// an unknown net, and a changed `footprints.default`. Never applies
/// anything — CLI-equivalent JSON report only.
///
/// CLI: `aelm pcb status <board.apcb> --aelm <schematic.aelm> [--afp ...] [--scope ...]`
pub async fn pcb_sync_status(
    cli: &AelmCli,
    apcb: &str,
    aelm: &str,
    afp: &[String],
    scope: Option<&str>,
) -> CallToolResult {
    let dir = match TempDir::new() {
        Ok(d) => d,
        Err(e) => return error_result(&CliError::Io(e)),
    };

    let apcb_path = match write_in(&dir, "board.apcb", apcb) {
        Ok(p) => p,
        Err(e) => return error_result(&e),
    };
    let aelm_path = match write_in(&dir, "schematic.aelm", aelm) {
        Ok(p) => p,
        Err(e) => return error_result(&e),
    };
    let mut afp_paths = Vec::with_capacity(afp.len());
    for (i, src) in afp.iter().enumerate() {
        match write_in(&dir, &format!("footprint_{i}.afp"), src) {
            Ok(p) => afp_paths.push(p),
            Err(e) => return error_result(&e),
        }
    }

    let apcb_str = apcb_path.to_string_lossy().into_owned();
    let aelm_str = aelm_path.to_string_lossy().into_owned();
    let afp_strs: Vec<String> = afp_paths
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();

    let mut args: Vec<&str> = vec!["pcb", "status", &apcb_str, "--aelm", &aelm_str];
    for path in &afp_strs {
        args.push("--afp");
        args.push(path);
    }
    if let Some(scope) = scope {
        args.push("--scope");
        args.push(scope);
    }

    // `aelm pcb status` exits 1 (not a protocol error) when the board is out
    // of sync, but still prints the full JSON report to stdout —
    // `AelmCli::run_json` already recovers that JSON from a non-zero exit
    // (same path `check`/`validate` rely on for DRC failures), so an
    // out-of-sync report still arrives here as `Ok`.
    match cli.run_json(&args, None).await {
        Ok(v) => json_result(&v),
        Err(e) => error_result(&e),
    }
}

/// Write every `.afp` source in `afp` into `dir` as `footprint_{i}.afp`,
/// returning their paths. Shared by the `footprints` tools below —
/// `aelm pcb footprints *` (unlike `pcb status`/`check`) takes `--afp` file
/// paths, not stdin, so every source text an MCP caller supplies must land
/// on disk first (t363.6.4, L4).
fn write_afp_sources(dir: &TempDir, afp: &[String]) -> Result<Vec<String>, CliError> {
    let mut paths = Vec::with_capacity(afp.len());
    for (i, src) in afp.iter().enumerate() {
        let path = write_in(dir, &format!("footprint_{i}.afp"), src)?;
        paths.push(path.to_string_lossy().into_owned());
    }
    Ok(paths)
}

/// `list_footprints` — enumerate every footprint resolved via the L1a search
/// order (t363.6.4, L4).
///
/// CLI: `aelm pcb footprints list --json [--afp ...]`
pub async fn list_footprints(cli: &AelmCli, afp: &[String]) -> CallToolResult {
    let dir = match TempDir::new() {
        Ok(d) => d,
        Err(e) => return error_result(&CliError::Io(e)),
    };
    let afp_paths = match write_afp_sources(&dir, afp) {
        Ok(p) => p,
        Err(e) => return error_result(&e),
    };

    let mut args: Vec<&str> = vec!["pcb", "footprints", "list", "--json"];
    for path in &afp_paths {
        args.push("--afp");
        args.push(path);
    }

    match cli.run_json(&args, None).await {
        Ok(v) => json_result(&v),
        Err(e) => error_result(&e),
    }
}

/// `get_footprint_info` — pads / courtyard bbox / metadata for one footprint
/// by name (t363.6.4, L4).
///
/// CLI: `aelm pcb footprints info <name> --json [--afp ...]`
pub async fn get_footprint_info(cli: &AelmCli, name: &str, afp: &[String]) -> CallToolResult {
    let dir = match TempDir::new() {
        Ok(d) => d,
        Err(e) => return error_result(&CliError::Io(e)),
    };
    let afp_paths = match write_afp_sources(&dir, afp) {
        Ok(p) => p,
        Err(e) => return error_result(&e),
    };

    let mut args: Vec<&str> = vec!["pcb", "footprints", "info", name, "--json"];
    for path in &afp_paths {
        args.push("--afp");
        args.push(path);
    }

    match cli.run_json(&args, None).await {
        Ok(v) => json_result(&v),
        Err(e) => error_result(&e),
    }
}

/// `render_footprint` — render one footprint (pads + silk + courtyard) to a
/// standalone SVG (t363.6.4, L4).
///
/// CLI: `aelm pcb footprints render <name> -o <file.svg> [--afp ...]`
pub async fn render_footprint(cli: &AelmCli, name: &str, afp: &[String]) -> CallToolResult {
    let dir = match TempDir::new() {
        Ok(d) => d,
        Err(e) => return error_result(&CliError::Io(e)),
    };
    let afp_paths = match write_afp_sources(&dir, afp) {
        Ok(p) => p,
        Err(e) => return error_result(&e),
    };
    let out_path = dir.path().join("out.svg");
    let out_str = out_path.to_string_lossy().into_owned();

    let mut args: Vec<&str> = vec!["pcb", "footprints", "render", name, "-o", &out_str];
    for path in &afp_paths {
        args.push("--afp");
        args.push(path);
    }

    if let Err(e) = cli.run_binary(&args, None).await {
        return error_result(&e);
    }
    match std::fs::read_to_string(&out_path) {
        Ok(svg) => svg_result(&svg),
        Err(e) => error_result(&CliError::Io(e)),
    }
}
