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

use super::{error_result, json_result, svg_result, text_result};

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

/// Shared temp-file layout for `pcb_check` / `pcb_export_svg` / `pcb_route`
/// (t363.8.1, M1): every source lands under a **fixed** filename so an
/// `aproj_source`'s `pcb_bindings{}`/`sheets{}` entries have a stable target
/// to name — `board.apcb` for the board, `schematic.aelm` for the schematic,
/// `style.astyle` for the stylesheet, `footprint_{i}.afp` for footprints
/// (mirrors [`write_afp_sources`]).
struct PcbInputFiles {
    dir: TempDir,
    apcb_path: String,
    aelm_path: Option<String>,
    afp_paths: Vec<String>,
    astyle_path: Option<String>,
}

/// Write `apcb_source`/`aproj_source`/`aelm_source`/`afp`/`astyle_source`
/// into a private [`TempDir`], returning the paths the CLI needs.
///
/// Exactly one of `apcb_source`/`aproj_source` is required — a `.apcb` board
/// is what `check`/`export-svg`/`route` operate on, so `apcb_source` alone is
/// sufficient; `aproj_source` is a *scope-resolution aid*, supplied
/// **alongside** `apcb_source` when the caller wants the `.aproj
/// pcb_bindings{}` reverse lookup instead of an explicit `scope`/`aelm`
/// override. When `aproj_source` is given, `aelm_source` is still written to
/// disk (as `schematic.aelm`, the name an authored `sheets{}` entry must
/// reference) but is **not** forwarded as an explicit `--aelm` — that would
/// bypass the reverse lookup entirely, defeating the purpose of supplying
/// `aproj_source` (see `test_pcb_check_aproj_source_multiple_bindings_without_scope_errors`,
/// which relies on the CLI's own ambiguity guard, `E_PROJ_004`, firing).
fn write_pcb_inputs(
    apcb_source: Option<&str>,
    aproj_source: Option<&str>,
    afp: &[String],
    aelm_source: Option<&str>,
    astyle_source: Option<&str>,
) -> Result<PcbInputFiles, CliError> {
    let Some(apcb_source) = apcb_source else {
        return Err(CliError::InvalidArgument(
            "either `apcb_source` must be supplied (the `.apcb` board to operate on); \
             `aproj_source` alone only supplies scope-resolution context"
                .to_string(),
        ));
    };

    let dir = TempDir::new().map_err(CliError::Io)?;
    let apcb_path = write_in(&dir, "board.apcb", apcb_source)?;

    if let Some(aproj_source) = aproj_source {
        write_in(&dir, "project.aproj", aproj_source)?;
    }

    let aelm_path = match aelm_source {
        Some(src) => Some(write_in(&dir, "schematic.aelm", src)?),
        None => None,
    };

    let mut afp_paths = Vec::with_capacity(afp.len());
    for (i, src) in afp.iter().enumerate() {
        afp_paths.push(write_in(&dir, &format!("footprint_{i}.afp"), src)?);
    }

    let astyle_path = match astyle_source {
        Some(src) => Some(write_in(&dir, "style.astyle", src)?),
        None => None,
    };

    Ok(PcbInputFiles {
        apcb_path: apcb_path.to_string_lossy().into_owned(),
        aelm_path: aelm_path.map(|p| p.to_string_lossy().into_owned()),
        afp_paths: afp_paths
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
        astyle_path: astyle_path.map(|p| p.to_string_lossy().into_owned()),
        dir,
    })
}

impl PcbInputFiles {
    /// Append `pcb <subcommand> <board.apcb>` plus every optional flag this
    /// input set carries. `--aelm` is only appended when the caller supplied
    /// `aelm_source` **and** no `aproj_source` — see [`write_pcb_inputs`]'s
    /// doc comment for why the two are mutually exclusive on the CLI side.
    fn push_args<'a>(
        &'a self,
        args: &mut Vec<&'a str>,
        aproj_source: Option<&str>,
        scope: Option<&'a str>,
    ) {
        args.push(&self.apcb_path);
        for afp in &self.afp_paths {
            args.push("--afp");
            args.push(afp);
        }
        if aproj_source.is_none() {
            if let Some(aelm) = &self.aelm_path {
                args.push("--aelm");
                args.push(aelm);
            }
        }
        if let Some(astyle) = &self.astyle_path {
            args.push("--astyle");
            args.push(astyle);
        }
        if let Some(scope) = scope {
            args.push("--scope");
            args.push(scope);
        }
    }
}

/// `pcb_check` — `.apcb`/`.afp`/`.astyle` parse plus PCB DRC (t363.8.1, M1).
///
/// CLI: `aelm --json pcb check <board.apcb> [--afp ...] [--aelm ...] \
/// [--astyle ...] [--scope ...]`
#[allow(clippy::too_many_arguments)]
pub async fn pcb_check(
    cli: &AelmCli,
    apcb_source: Option<&str>,
    aproj_source: Option<&str>,
    scope: Option<&str>,
    afp: &[String],
    aelm_source: Option<&str>,
    astyle_source: Option<&str>,
) -> CallToolResult {
    let files = match write_pcb_inputs(apcb_source, aproj_source, afp, aelm_source, astyle_source) {
        Ok(f) => f,
        Err(e) => return error_result(&e),
    };

    let mut args: Vec<&str> = vec!["--json", "pcb", "check"];
    files.push_args(&mut args, aproj_source, scope);

    match cli.run_json(&args, None).await {
        Ok(v) => json_result(&v),
        Err(e) => error_result(&e),
    }
}

/// `pcb_export_svg` — full Stage 1→2→3 PCB pipeline rendered to SVG
/// (t363.8.1, M1). Partial routing failure still returns the image, with
/// antenna-only DRC diagnostics folded into the CLI's stderr text (the SVG
/// output itself carries no diagnostics channel, matching `export_svg`'s CLI
/// contract).
///
/// No `theme` argument: unlike schematic `export_svg`, `aelm pcb export-svg`
/// has no `--theme` flag — it always renders on a dark background
/// (`pcb_export_config()`, `crates/aelm-cli/src/commands/pcb.rs`), so there
/// is nothing here for a theme argument to control.
///
/// CLI: `aelm pcb export-svg <board.apcb> -o <out.svg> [--afp ...] \
/// [--aelm ...] [--astyle ...] [--scope ...]`
pub async fn pcb_export_svg(
    cli: &AelmCli,
    apcb_source: Option<&str>,
    aproj_source: Option<&str>,
    scope: Option<&str>,
    afp: &[String],
    aelm_source: Option<&str>,
    astyle_source: Option<&str>,
) -> CallToolResult {
    let files = match write_pcb_inputs(apcb_source, aproj_source, afp, aelm_source, astyle_source) {
        Ok(f) => f,
        Err(e) => return error_result(&e),
    };
    let out_path = files.dir.path().join("out.svg");
    let out_str = out_path.to_string_lossy().into_owned();

    let mut args: Vec<&str> = vec!["pcb", "export-svg"];
    args.push(&files.apcb_path);
    args.push("-o");
    args.push(&out_str);
    for afp_path in &files.afp_paths {
        args.push("--afp");
        args.push(afp_path);
    }
    if aproj_source.is_none() {
        if let Some(aelm) = &files.aelm_path {
            args.push("--aelm");
            args.push(aelm);
        }
    }
    if let Some(astyle) = &files.astyle_path {
        args.push("--astyle");
        args.push(astyle);
    }
    if let Some(scope) = scope {
        args.push("--scope");
        args.push(scope);
    }

    if let Err(e) = cli.run_binary(&args, None).await {
        return error_result(&e);
    }
    match std::fs::read_to_string(&out_path) {
        Ok(svg) => svg_result(&svg),
        Err(e) => error_result(&CliError::Io(e)),
    }
}

/// `pcb_route` — autoroute a `.apcb` board and report each trace's resolved
/// polyline plus unrouted nets (t363.8.1, M1).
///
/// CLI: `aelm --json pcb route <board.apcb> [--afp ...] [--aelm ...] \
/// [--astyle ...] [--scope ...]`
pub async fn pcb_route(
    cli: &AelmCli,
    apcb_source: Option<&str>,
    aproj_source: Option<&str>,
    scope: Option<&str>,
    afp: &[String],
    aelm_source: Option<&str>,
    astyle_source: Option<&str>,
) -> CallToolResult {
    let files = match write_pcb_inputs(apcb_source, aproj_source, afp, aelm_source, astyle_source) {
        Ok(f) => f,
        Err(e) => return error_result(&e),
    };

    let mut args: Vec<&str> = vec!["--json", "pcb", "route"];
    files.push_args(&mut args, aproj_source, scope);

    match cli.run_json(&args, None).await {
        Ok(v) => json_result(&v),
        Err(e) => error_result(&e),
    }
}

/// `pcb_get_layout` — full board layout artifact as JSON: every placed
/// footprint (with its world-space pads), every resolved trace polyline,
/// every via, and the board's bounding box (t363.8.2, P1-08 §2.5).
///
/// CLI: `aelm --json pcb layout <board.apcb> [--afp ...] [--aelm ...] \
/// [--astyle ...] [--scope ...]`
pub async fn pcb_get_layout(
    cli: &AelmCli,
    apcb_source: Option<&str>,
    aproj_source: Option<&str>,
    scope: Option<&str>,
    afp: &[String],
    aelm_source: Option<&str>,
    astyle_source: Option<&str>,
) -> CallToolResult {
    let files = match write_pcb_inputs(apcb_source, aproj_source, afp, aelm_source, astyle_source) {
        Ok(f) => f,
        Err(e) => return error_result(&e),
    };

    let mut args: Vec<&str> = vec!["--json", "pcb", "layout"];
    files.push_args(&mut args, aproj_source, scope);

    match cli.run_json(&args, None).await {
        Ok(v) => json_result(&v),
        Err(e) => error_result(&e),
    }
}

/// `pcb_extract_cpl` — CPL (component placement list) CSV for pick-and-place
/// (t363.8.4, M4). A placement that fails to resolve is reported via the CLI's
/// non-zero exit and stderr diagnostics text, not silently dropped from the
/// CSV.
///
/// CLI: `aelm pcb export-cpl <board.apcb> -o <out.csv> [--afp ...] \
/// [--aelm ...] [--astyle ...] [--scope ...]`
pub async fn pcb_extract_cpl(
    cli: &AelmCli,
    apcb_source: Option<&str>,
    aproj_source: Option<&str>,
    scope: Option<&str>,
    afp: &[String],
    aelm_source: Option<&str>,
    astyle_source: Option<&str>,
) -> CallToolResult {
    let files = match write_pcb_inputs(apcb_source, aproj_source, afp, aelm_source, astyle_source) {
        Ok(f) => f,
        Err(e) => return error_result(&e),
    };
    let out_path = files.dir.path().join("out.csv");
    let out_str = out_path.to_string_lossy().into_owned();

    let mut args: Vec<&str> = vec!["pcb", "export-cpl"];
    args.push(&files.apcb_path);
    args.push("-o");
    args.push(&out_str);
    for afp_path in &files.afp_paths {
        args.push("--afp");
        args.push(afp_path);
    }
    if aproj_source.is_none() {
        if let Some(aelm) = &files.aelm_path {
            args.push("--aelm");
            args.push(aelm);
        }
    }
    if let Some(astyle) = &files.astyle_path {
        args.push("--astyle");
        args.push(astyle);
    }
    if let Some(scope) = scope {
        args.push("--scope");
        args.push(scope);
    }

    // `export_cpl` writes the CSV to disk *before* returning an error for
    // unresolved placements, so a `NonZeroExit` here does not mean the CSV
    // is missing — it means some placements were dropped and reported as
    // diagnostics on stderr. Read the file regardless and fold that stderr
    // text in, rather than discarding a valid partial CSV (t363.8.4, M4:
    // "Unresolved placements reported as diagnostics, not silently
    // missing rows" — losing the CSV entirely on this path would defeat
    // that contract just as much as silently dropping rows would).
    let stderr_diagnostics = match cli.run_binary(&args, None).await {
        Ok(_) => None,
        Err(CliError::NonZeroExit { stderr, .. }) if !stderr.trim().is_empty() => Some(stderr),
        Err(e) => return error_result(&e),
    };

    match std::fs::read_to_string(&out_path) {
        Ok(csv) => match stderr_diagnostics {
            Some(diag) => text_result(&format!("{csv}\n--- diagnostics ---\n{diag}")),
            None => text_result(&csv),
        },
        Err(e) => error_result(&CliError::Io(e)),
    }
}

/// `pcb_apply_move` — move a footprint by rewriting its `pcb_place:` hint in
/// the `.aelm` schematic source (`t363.8.3`, P1-08 §2.6). PCB placement is
/// owned by the schematic, never the `.apcb` board (`.apcb` has no placement
/// syntax, `#239`/SPEC-02) — this tool never touches (and does not accept) a
/// `.apcb` source. Returns the rewritten `.aelm`; `aelm_source` itself is
/// never mutated, mirroring the schematic-side `apply_move` tool's own
/// "return modified source, never mutate input" contract.
///
/// CLI: `aelm pcb apply-move <designator> [<schematic.aelm>] [--stdin] \
/// --old-x <mm> --old-y <mm> --x <mm> --y <mm>`
#[allow(
    clippy::similar_names,
    reason = "old_x/old_y/x/y coordinate argument names are inherently one character apart"
)]
pub async fn pcb_apply_move(
    cli: &AelmCli,
    aelm_source: &str,
    designator: &str,
    old_x: f64,
    old_y: f64,
    x: f64,
    y: f64,
) -> CallToolResult {
    let dir = match TempDir::new() {
        Ok(d) => d,
        Err(e) => return error_result(&CliError::Io(e)),
    };
    let aelm_path = match write_in(&dir, "schematic.aelm", aelm_source) {
        Ok(p) => p,
        Err(e) => return error_result(&e),
    };
    let aelm_str = aelm_path.to_string_lossy().into_owned();
    let (old_xs, old_ys) = (old_x.to_string(), old_y.to_string());
    let (xs, ys) = (x.to_string(), y.to_string());

    let args: Vec<&str> = vec![
        "pcb",
        "apply-move",
        designator,
        &aelm_str,
        "--old-x",
        &old_xs,
        "--old-y",
        &old_ys,
        "--x",
        &xs,
        "--y",
        &ys,
    ];

    match cli.run_binary(&args, None).await {
        Ok(stdout) => text_result(&String::from_utf8_lossy(&stdout)),
        Err(e) => error_result(&e),
    }
}

/// `pcb_apply_waypoint` — move, insert, or delete one `via (x, y)` waypoint of
/// a guided trace in the `.apcb` board source (`t363.8.3`, P1-08 §2.7). Traces
/// remain `.apcb`-owned (only placement moved to `.aelm`, `#239`), so this
/// rewrites the board file. `trace_ordinal` disambiguates which
/// `trace <net> <layer>` occurrence to edit (0-based, source order) when two
/// or more traces share the same net + layer.
///
/// CLI: `aelm pcb apply-waypoint <net> <layer> <op> [<board.apcb>] [--stdin] \
/// --index <n> [--x <mm> --y <mm>] [--trace-ordinal <n>]`
#[allow(
    clippy::too_many_arguments,
    clippy::similar_names,
    reason = "x/y coordinate-pair argument names are inherently one character apart"
)]
pub async fn pcb_apply_waypoint(
    cli: &AelmCli,
    apcb_source: &str,
    net: &str,
    layer: &str,
    op: &str,
    index: usize,
    x: f64,
    y: f64,
    trace_ordinal: usize,
) -> CallToolResult {
    let dir = match TempDir::new() {
        Ok(d) => d,
        Err(e) => return error_result(&CliError::Io(e)),
    };
    let apcb_path = match write_in(&dir, "board.apcb", apcb_source) {
        Ok(p) => p,
        Err(e) => return error_result(&e),
    };
    let apcb_str = apcb_path.to_string_lossy().into_owned();
    let index_arg = index.to_string();
    let (xs, ys) = (x.to_string(), y.to_string());
    let ordinal_arg = trace_ordinal.to_string();

    let args: Vec<&str> = vec![
        "pcb",
        "apply-waypoint",
        net,
        layer,
        op,
        &apcb_str,
        "--index",
        &index_arg,
        "--x",
        &xs,
        "--y",
        &ys,
        "--trace-ordinal",
        &ordinal_arg,
    ];

    match cli.run_binary(&args, None).await {
        Ok(stdout) => text_result(&String::from_utf8_lossy(&stdout)),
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
