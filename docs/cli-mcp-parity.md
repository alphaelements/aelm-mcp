# CLI / MCP Capability Parity Table

**Purpose**: The `interactive_capability_matrix.rs` pattern
(`crates/aelm-render-interactive/tests/interactive_capability_matrix.rs`)
keeps VSCode manual verification from silently diverging from the
automated pipeline. This document + `scripts/check-cli-mcp-parity.sh`
extend the same idea to the **CLI ⇔ MCP** boundary: "can everything the
`aelm` CLI does also be done through an `aelm-mcp` tool, and vice versa?"

This is not optional documentation — CLAUDE.md's "MCP Tool Sync
(MANDATORY)" rule requires every DSL/IR/CLI/render change to include MCP
tool updates in the same branch. This table is the audit surface that
rule is checked against: when a new CLI subcommand is added, the reviewer
(and `scripts/check-cli-mcp-parity.sh`) can point at a concrete row that
must gain an MCP mapping (or an explicit, justified "intentional gap"
entry) before the branch ships.

Maintenance: `scripts/check-cli-mcp-parity.sh` extracts the CLI subcommand
list from the real built `aelm` binary's own `--help` output (recursing
one level into `lib`/`parts`/`symbols`/`examples`/`analyze`) and the MCP
tool list from `aelm-mcp/src/server.rs`'s `#[tool(...)]`-annotated
methods, and fails if either list contains an entry this table does not
mention anywhere. **Update this table in the same commit** that
adds/removes a CLI subcommand or MCP tool. Run it with:

```bash
cargo build -p aelm-cli --bin aelm   # from the aelm/ repo root
scripts/check-cli-mcp-parity.sh
```

`scripts/test-check-cli-mcp-parity.sh` is this script's own regression
harness (fake binary/doc fixtures, no dependency on a real build).

**A note on "success" at two levels**: for envelope-producing tools
(`validate`, `parse`, `analyze_*`, etc.), `CallToolResult::is_error` is
**transport-level** ("did the tool call itself execute", always `false`
here by design — DRC/parse failures are surfaced as in-band diagnostics,
never a protocol error, see `error_result`'s doc comment in
`aelm-mcp/src/tools/mod.rs`). The circuit-level pass/fail verdict is the
JSON envelope's own `success` field (`{ "success": bool, "data", "diagnostics" }`),
which is what must be compared against the CLI's exit-code-derived
`success` for parity purposes. `cli_mcp_parity_matrix.rs`'s
`envelope_success()` helper checks the right level; comparing
`is_error` directly is a common mistake when writing new parity tests.

## §1 Full parity (CLI ⇔ MCP, same capability)

| CLI command | MCP tool | Notes |
|---|---|---|
| `check` | `validate` | MCP omits `--strict-feature-version` (see §3) |
| `fmt` (no `--check`) | `format` | See §3 for the `--check`-only gap |
| `parse` | `parse` | |
| `render` / `export-svg` | `render_svg` | via `pipeline --stages render --render-format svg`; `--style <file>` is the `astyle_source` argument (`.astyle` text), whose diagnostics (`E050`/`E051`/`E_MON_001`) are appended as text next to the image; partial routing failure still returns the image (see note below table) |
| `export-drilldown` | `export_drilldown` | DDN-004: one SVG per module level of a hierarchical block diagram, parents linked to children by relative `href`. The MCP tool runs `aelm export-drilldown <path> --out-dir <temp> --json` and returns the CLI envelope with each `data.levels[].svg` read back from the files the CLI wrote (and `data.out_dir` dropped), so levels, SVG bytes and `diagnostics` are the CLI's own. Takes a file `path` (module references resolve against sibling files) and optional `module`; neither surface has a depth option — the limit is a fixed 16 and an unknown `--max-depth` / `max_depth` is rejected. Behavioural parity: `tests/export_drilldown.rs::test_export_drilldown_tool_matches_cli_svg_and_diagnostics` |
| `export-png` | `render_png` | via `pipeline --stages render --render-format png`; `--style <file>` is the `astyle_source` argument, same diagnostics as `render_svg`; partial routing failure still returns the image (see note below table) |
| `symbols render` (no `--params`) | `render_symbol` | See §3 for parametric-symbol gap |
| `parts list` | `list_parts` | |
| `parts search` | `search_parts` | |
| `parts info` (no `--from`) | `get_part_info` | See §3 for custom-`.alib`-path gap |
| `symbols list` (no `--scan-project`) | `list_symbols` | See §3 |
| `symbols info` (no `--from`) | `get_symbol_info` | `--params` now supported via `params` arg |
| `symbols suggest` | `suggest_symbol_template` | Pin-config → template matching |
| `examples list` | `list_examples` | |
| `examples get` | `get_example` | |
| `analyze summary` | `analyze_project` | |
| `analyze netlist` | `extract_netlist` | |
| `analyze bom` | `extract_bom` | |
| `analyze connectivity` | `analyze_connectivity` | |
| `analyze extract` | `extract_subcircuit` | |
| `analyze geometry` | `analyze_geometry` | |
| `apply-move` | `apply_move` | |
| `apply-rotate` | `apply_rotate` | |
| `apply-mirror` | `apply_mirror` | |
| `apply-add-connection` | `apply_add_connection` | |
| `apply-delete-connection` | `apply_delete_connection` | |
| `apply-create-group` | `apply_create_group` | |
| `apply-ungroup` | `apply_ungroup` | |
| `apply-promote-group` | `apply_promote_group` | |
| `lib validate` | `validate_library` | |
| `lib compile --to-aelm` (SVG → symbol only) | `compile_svg_to_symbol` | See §3 for the other `lib compile` conversion directions |
| `lib search` (with `--kind part`) | `search_libraries` | Local catalog only; read-only |
| `lib info` (with `--kind part`) | `get_library_info` | Local catalog only; includes immutable locators |
| `lib fetch` | `fetch_libraries` | Explicit side effect: may write lock/cache and use the network |
| `lib fork` | `fork_module` | Explicit side effect: creates a local library and atomically updates `.aproj`; no network access (requires a fetched immutable checkout) |
| `lib search` (with `--kind module`) | `search_modules` | Local catalog only; read-only |
| `lib info` (with `--kind module`) | `get_module` | Local catalog only; includes definition and dependency metadata |
| `lib suggest-pins` | `suggest_symbol_pins` | SVG pin candidate suggestion; returns vertices and edge midpoints with recommended directions |
| `fields set` | `set_field_display` | `t255` §6.1/§7.2 — sets `visible`/`offset`/`anchor`/... on one instance's `fields {}` entry (reverse-sync); N-03: sole entry point, no separate visibility-only tool. `t270.1` adds `auto_avoid_collision` (CLI `--auto-avoid-collision`, default `false`): when `true`, `props.offset` seeds the BD-FieldDisplay §9.2 candidate search and the best candidate is written instead |
| `fields suggest` | `suggest_field_placement` | BD-FieldDisplay §9.2 (`t270.1`) — ranked collision-avoiding `offset` candidates for one field label. Read-only; returns `{offset, anchor, conflict_count, conflicts}` per candidate plus an `outcome` string that always states what the search found (including "no collision-free placement exists"). `offset` is in grid units and feeds `set_field_display`'s `props.offset` directly |

### §1a PCB (`pcb_check`/`pcb_export_svg`/`pcb_route`/`pcb_extract_cpl`/`pcb_get_layout`/`pcb_apply_move`/`pcb_apply_waypoint` implemented `t363.8.1`/`t363.8.4`/`t363.8.2`/`t363.8.3` — `t339.7`)

I/F design confirmed by the PCB redesign v2 plan (SPEC-04 / ARCH-13, ref.
`tmp/260905-01-pcb-undo-mcp-if-design.md`, `tmp/260901-03-pcb-redesign-spec.md`
§4.4). `pcb_check`/`pcb_export_svg`/`pcb_route` (M1, `t363.8.1`),
`pcb_extract_cpl` (M4, `t363.8.4`), `pcb_get_layout` (`t363.8.2`, P1-08
§2.5), and `pcb_apply_move`/`pcb_apply_waypoint` (`t363.8.3`, P1-08 §2.6/§2.7)
are all `#[tool(...)]`-annotated in `server.rs`. Every row in this table is
now implemented on both the CLI and MCP side.

| CLI command | MCP tool | Notes |
|---|---|---|
| `pcb check` (implemented, `t363.8.1` M1) | `pcb_check` (implemented) | `.apcb`/`.afp`/`.astyle` parse + PCB DRC. Returns `JsonEnvelope<PcbCheckData>` (`board_name`/`footprint_count`/`trace_count`/`diagnostics`). `scope` (CLI `--scope`, `t339.1`) overrides the `.aproj pcb_bindings{}` reverse-lookup explicitly. MCP adds `apcb_source` (required) + optional `aproj_source`: when `aproj_source` is supplied, its `pcb_bindings{}`/`sheets{}` entries must reference the tool's fixed temp-file names (`"board.apcb"`/`"schematic.aelm"`) — see `pcb.rs::write_pcb_inputs` doc comment. `aelm_source` is written to disk either way but is only passed as an explicit `--aelm` when `aproj_source` is absent, so the `.aproj` reverse lookup (including its `E_PROJ_004` ambiguous-binding error) is not silently bypassed |
| `pcb export-svg` (implemented, `t363.8.1` M1) | `pcb_export_svg` (implemented) | Full Stage1-3 pipeline → SVG. Same `apcb_source`/`aproj_source`/`scope` handling as `pcb_check`. No `theme` arg — `aelm pcb export-svg` has no `--theme` flag and always renders on a dark background |
| `pcb route` (implemented, `t363.8.1` M1) | `pcb_route` (implemented) | Autoroute; returns `JsonEnvelope<PcbRouteData>` (`traces[]` with `net`/`layer`/`width`/`points`, `unrouted_nets[]`, `diagnostics`). Same `apcb_source`/`aproj_source`/`scope` handling as `pcb_check` |
| `pcb export-cpl` (implemented, `t363.8.4` M4) | `pcb_extract_cpl` (implemented) | CPL (component placement list) CSV for pick-and-place: `designator,footprint,x,y,side,rotation`, sorted by designator (`aelm_pcb::extract_cpl`). A placement that fails to resolve (unknown footprint/base) is never a CSV row — it is reported via `artifact.placement_errors` (CLI: non-zero exit + stderr text; MCP: the same stderr text appended after a `--- diagnostics ---` marker, since the CLI still writes the partial CSV to disk before returning that error) |
| `pcb layout --json` (implemented, `t363.8.2` P1-08 §2.5) | `pcb_get_layout` (implemented) | Full board layout artifact: `footprints[]` (`designator`/`x`/`y`/`side`/`rotation`/`pads[]`, each pad's `number`/`x`/`y`/`net`/`layer`), `traces[]` (`net`/`layer`/`polyline`), `vias[]` (`name`/`net`/`x`/`y`/`drill`/`dia`/`layer_range`), `board_bounds` (`min_x`/`min_y`/`max_x`/`max_y`). JSON is the only output mode (no human-readable rendering, unlike `check`/`route`/`status`). Same `apcb_source`/`aproj_source`/`scope` handling as `pcb_check` |
| `pcb apply-move` (implemented, `t363.8.3`) | `pcb_apply_move` (implemented) | Placement rewrite — writes back to the **`.aelm` `pcb_place:`** hint (`.apcb` has no placement syntax, SPEC-02/`#239`), same "return modified source, never mutate input" contract as `apply_move`. `aelm pcb apply-move <designator> [<schematic.aelm>] [--stdin] --old-x <mm> --old-y <mm> --x <mm> --y <mm> [-o <file>]`; MCP takes `aelm_source` (required, source text) + `designator`/`old_x`/`old_y`/`x`/`y` |
| `pcb apply-waypoint` (implemented, `t363.8.3`) | `pcb_apply_waypoint` (implemented) | Move/insert/delete a trace's `via (x, y)` waypoint in `.apcb` (`aelm_pcb::apply_pcb_trace_waypoint_{move,insert,delete}_ordinal`, `crates/aelm-pcb/src/reverse_sync.rs`). `trace_ordinal` (0-based, source order, default `0`) disambiguates which `trace <net> <layer>` occurrence to edit when two or more traces share the same net + layer. `aelm pcb apply-waypoint <net> <layer> <move\|insert\|delete> [<board.apcb>] [--stdin] --index <n> [--x <mm> --y <mm>] [--trace-ordinal <n>] [-o <file>]`; MCP takes `apcb_source` (required, source text) + `net`/`layer`/`op`/`index`/`x`/`y`/`trace_ordinal`. Errors carry a stable diagnostic code (`E_PCB_TRACE_NOT_FOUND` / `E_PCB_WAYPOINT_NOT_FOUND`, `ApcbSyncError::code()`) surfaced via CLI stderr and MCP's error text |
| `pcb status` (implemented, `t363.7.1` S1) | `pcb_sync_status` (implemented) | Read-only schematic ↔ board synchronization report (`unplaced`/`board_only`/`unknown_nets`/`footprint_changed`/`ratsnest_delta`/`rename_suggestions`), never applies anything. MCP args take `.apcb`/`.aelm`/`.afp` **source text** (unlike the CLI, which takes file paths) — the tool writes them to a private per-call `tempfile::TempDir` before shelling out, same "return structured JSON, never mutate input" contract as the other `*_status`-shaped tools. Exit code 1 (out of sync) is recovered as a normal `Ok` JSON result via `AelmCli::run_json`'s existing non-zero-exit recovery path, matching `check`/`validate` |
| `pcb footprints` (implemented, `t363.6.4` L4) | see below | Command group (`aelm pcb footprints --help`); the three leaf subcommands below are the actual invocable commands |
| `pcb footprints list` (implemented, `t363.6.4` L4) | `list_footprints` (implemented) | Enumerate every footprint resolved via the L1a search order (`--afp` > `.aproj footprint_libraries {}` > sibling `.afp` > stdlib). MCP `afp` arg takes `.afp` **source text** (repeat for multiple), written to a private `tempfile::TempDir` before shelling out to `aelm pcb footprints list --json`, mirroring `pcb_sync_status`'s contract |
| `pcb footprints info <name>` (implemented, `t363.6.4` L4) | `get_footprint_info` (implemented) | Pads / courtyard bounding box / overall bbox for one footprint by name. Same `afp` source-text handling as `list_footprints` |
| `pcb footprints render <name>` (implemented, `t363.6.4` L4) | `render_footprint` (implemented) | Standalone SVG (pads + silk + courtyard), no board/placement context required (`aelm_render::render_footprint_standalone`). Returns SVG text + inline image content, mirroring `render_symbol` |

`pcb annotate` intentionally has no planned MCP tool (see §3) — the
auto-placement write behavior does not fit the existing `apply_*`
(explicit single operation) vs `suggest_*` (proposal-only) split, and it was
judged out of Phase 1 scope during `TASK-P1-08`. Its CLI-only `--scope
<name>` (`t339.9`) follows the same handling as `pcb check`/`export-svg`/
`route` above: it restricts auto-placement to that scope's unplaced
instances, and an unmatched scope reports `E_PCB_SCOPE_EMPTY` instead of
writing anything back to the `.aelm` file.

**Note on `render_svg`/`render_png` and partial routing failure (t286, t294)**:
both wrap `aelm pipeline --stages render`, which can return a non-zero exit
status while still writing a complete JSON envelope to stdout — this
happens when routing fails for one or more individual nets but not the
whole render (see `docs/dsl-reference.md`'s "Routing Partial-Failure
Behavior (t286)" section for the full envelope shape and the dashed-red-line
rendering convention). `AelmCli::run_json` recovers this envelope from
stdout even on a non-zero exit, so the MCP call itself never surfaces as a
transport-level `isError` in this case. As of t294, `render_svg`/`render_png`
inspect the recovered envelope's `success`/`diagnostics` fields: when
`success: false` and `diagnostics` is non-empty, they append one extra
`Content::text` block (after the existing image content) listing each
diagnostic's code/severity/message — e.g. the `E-RTE-001` routing failure
message naming the unrouted net's endpoints. `CallToolResult.isError` stays
`false` in this case (the tool call itself succeeded and the image is still
returned; a partial routing failure is a warning inside a successful
result, not a tool-call failure). A caller can also still infer partial
failure by inspecting the returned SVG's own markup (`render_svg`'s
`Content::text` copy) for the `stroke="rgb(255,68,68)"` / `stroke-dasharray`
highlight, but the diagnostics text block is now the direct, MCP-level
parity path with the CLI's `success`/`diagnostics` fields for this failure
mode. `render_symbol` is unaffected (single-symbol render via
`aelm symbols render`, no routing stage). `render_batch`/`preview_style`
go through the same JSON-envelope pipeline call and, as of t296, forward
`success`/`diagnostics` the same way: their shared `render_one` helper
(`src/tools/advanced.rs`) now returns the envelope's diagnostics text
alongside the SVG instead of discarding it. `render_batch` appends a
`circuit {i}: <diagnostics text>` block per affected item (each item is
rendered/reported independently — one circuit's routing failure does not
affect the others' output), and `preview_style` appends a
`baseline (<theme>): <diagnostics text>` / `variant (<theme>): <diagnostics
text>` block per affected variant. `CallToolResult.isError` stays `false`
in both cases — same rationale as `render_svg`/`render_png`, a partial
routing failure is a warning inside a still-successful render, not a
tool-call failure.

## §2 MCP-only capabilities (no CLI equivalent — intentional, not a gap)

These are MCP value-adds that compose multiple CLI stages or embed
knowledge (pattern library, similarity ranking) that has no single-shot
CLI subcommand. Not a parity gap: the CLI's job is direct, scriptable
circuit operations; the MCP server's job additionally includes agent-
facing conveniences.

| MCP tool | What it does |
|---|---|
| `scaffold_circuit` | Generate a skeleton module from a part list and validate it in one call |
| `diff_circuits` | Structural diff between two circuit sources |
| `render_batch` | Render multiple circuits to SVG concurrently |
| `preview_style` | Render the same circuit light + dark for comparison |
| `suggest_placement` | Decoupling-cluster placement suggestions |
| `evaluate_calc` | Evaluate a `calcs {}` block's formulas standalone |
| `suggest_circuit_pattern` | Query the embedded circuit-pattern library |
| `find_similar_circuits` | Rank candidate circuits by topological similarity |
| `instantiate_module` | Produce an `instances {}` source line from an already-imported module definition; never fetches or writes files |
| `get_dsl_reference` | Serve this repo's `docs/*.md` reference set |
| `design_circuit`, `review_circuit`, `debug_drc`, `select_parts`, `learn_aelm`, `explain_circuit`, `interactive_design` (prompts) | Guided agent workflows, not circuit operations |

## §3 CLI-only capabilities (no MCP equivalent — parity gaps)

Each row here is a candidate handoff task (CLAUDE.md "MCP Tool Sync" debt).
This developer report lists them for the session manager to triage; adding
the row does not itself close the gap.

| CLI command | Why it has no MCP tool today | Impact |
|---|---|---|
| `migrate` | No MCP tool wraps `aelm migrate` (add `# aelm-version:` header) | An MCP-driven agent cannot version-stamp a file without shelling out |
| `layout` | No MCP tool dumps the layout-stage JSON (component `world_position`, pin coordinates) | Geometry-dependent MCP workflows must go through `analyze_geometry` instead, which has a different (findings-first) shape — no direct equivalent of raw pin coords |
| `apply-lock` | No MCP tool | Lock-level changes (`unlocked`/`group_locked`/.../`full_locked`) are not reachable from MCP |
| `apply-wire-reconnect` | No MCP tool | Reconnecting an existing wire endpoint is not reachable from MCP (only add/delete connection are) |
| `apply-update-waypoints` | No MCP tool | Setting/clearing `via:` routing waypoints is not reachable from MCP |
| `apply-toggle-note-visibility` | No MCP tool | |
| `apply-note-move` | No MCP tool | |
| `apply-note-rotate` | No MCP tool | |
| `apply-note-lock` | No MCP tool | |
| `apply-note-delete` | No MCP tool | The 5 `apply-note-*` commands (#189 follow-up) have zero MCP coverage — an MCP-only agent cannot manipulate notes at all beyond what `apply_create_group`/etc. touch incidentally |
| `lib compile` (`--to-json`, `.alib`⇄JSON conversion) | `compile_svg_to_symbol` only covers SVG → `.alib symbol {}`; the reverse and `.alib`⇄JSON directions are not exposed | Library-authoring round-trips need the CLI directly |
| `lib update` | No MCP update tool; agents can use explicit `fetch_libraries` for initial/locked resolution only | Version-changing selection remains a deliberate CLI operation |
| `lib vendor` | No MCP tool writes a project-bundled `.aelm-vendor/` snapshot | Shipping an offline-reproducible project remains an explicit CLI/release workflow |
| `lib vendor-status` | No MCP tool audits `.aelm-vendor/` freshness or tampering against `aelm.lock` | An MCP-only agent cannot run the vendor pre-ship integrity check directly |
| `lib vendor-update` | No MCP tool combines dependency update with rebuilding `.aelm-vendor/` | Version selection plus replacement of the project-bundled snapshot remains a deliberate CLI operation |
| `lib fork-diff` | `fork_module` creates a local fork, but no MCP tool compares that fork with its immutable recorded origin | Reviewing fork drift requires the read-only CLI command |
| `lib list` | No MCP lock-list tool; search/info expose catalog discovery and a project lock marker | Low impact: agents can inspect a known ID without mutating state |
| `fmt --check` | `format` MCP tool always returns the reformatted text; there is no MCP way to ask "is this already formatted?" without diffing the result client-side | Minor — the information is derivable, but not as a single call |
| `symbols render --params` | `render_symbol` MCP tool takes only `name`; `get_symbol_info` now accepts `params` (t240.3) | Parametric symbols cannot be *rendered* with non-default params via MCP; inspection is now supported |
| `parts info --from`, `symbols list --scan-project`, `symbols info --from` | MCP args structs (`PartInfoArgs`, `CategoryArgs`, `NameArgs`) have no `from`/`scan_project` field | Library-authoring workflows that need to inspect an unpublished `.alib` file must use the CLI |
| `check --strict-feature-version` | `validate` MCP tool always runs `aelm check --stdin --json` with no way to pass this flag | The lefthook pre-push strict-mode check is CLI-only, which is fine for a CI gate but means MCP `validate` cannot reproduce the exact gate an agent's push will hit |
| `check --include-geometry` | `validate` MCP tool always runs `aelm check --stdin --json` with no way to pass this flag (t103.2) | An MCP-driven agent cannot get `DRC-W007` (pin-wire-crossing) folded into `validate`'s diagnostics — it must call `analyze_geometry` separately and interpret `pin-wire-crossing` findings itself. Intentional for now: this is an opt-in, layout/routing-cost L2 check, not part of the default DRC contract `validate` promises |
| `export-drilldown` | No MCP tool writes the hierarchical block diagram as one linked SVG per module level (`<out-dir>/<Module>.svg`) | An MCP-driven agent can render a single level with `render_svg` but cannot produce the linked drill-down set without shelling out |
| `doc build` | No MCP tool compiles Markdown with embedded `.aelm` / `.aproj` circuits (including timing charts) to PDF; it needs a Typst toolchain and writes files into the project | Document generation is a deliberate CLI/CI operation; agents can render the embedded circuits individually with `render_svg` |
| `doc export` | No MCP tool exports the Typst source and SVG intermediates of a document | Same as `doc build`: a file-writing document pipeline with no MCP counterpart today |
| `pipeline` | Not a real gap — every stage (`parse`/`check`/`render`) already has an MCP tool; `pipeline` exists purely as a same-process perf optimization (Issue #210) with no capability of its own | Documented here so `check-cli-mcp-parity.sh` does not flag it as a false-positive gap |
| `generate-bench-fixture` | Not a real gap — a dev/CI-only tool (t97) that synthesizes a synthetic benchmark circuit fixture for the L6 perf-bench harness (`scripts/bench-smoke.sh`, `aelm_render::bench_fixture_gen`); it has no circuit-design use case and is intentionally not exposed as an MCP tool | Documented here so `check-cli-mcp-parity.sh` does not flag it as a false-positive gap |
| `fields list` | No MCP tool dumps the fully-resolved (structural-cascade) field set for an instance | Not a hard gap: `get_module`/`parse` already surface `PartDef.fields`/`InstanceDef.fields` (the raw DSL declarations) via existing MCP tools; only the final resolved cascade (builtin -> part -> instance merge) has no MCP tool of its own |
| `fields preview-drag` | Not a real gap — a dev/CI-only diagnostic tool (`t271` Phase A) that compares a field label's naive canvas-plane drag-preview position against `apply_field_label_move`'s actual committed position, to verify the `VSCode` drag-preview coordinate math in CI without a `VSCode`/WASM runtime; it has no circuit-design use case and is intentionally not exposed as an MCP tool | Documented here so `check-cli-mcp-parity.sh` does not flag it as a false-positive gap |
| `lib update-symbol` | No MCP tool updates a `symbol {}` block's pins/label-anchor inside an existing `.alib` file; this is a local-file JSON-input operation that today only serves as the `VSCode` symbol editor's CLI backend | An MCP-only agent cannot update a library symbol's pin layout without shelling out |
| `pcb annotate` | No MCP tool auto-places unplaced footprints (`pcb_place:` hints) | Deliberately not planned — `TASK-P1-08` judged this out of Phase 1 scope: auto-placement write behavior does not fit the existing `apply_*` (explicit single operation) vs `suggest_*` (proposal-only) split. See §1a |
| `pcb generate-bench-fixture` | Not a real gap — a dev/CI-only tool (`t337.1`, PCB redesign v2 §7.2 BENCH-01) that synthesizes a synthetic PCB benchmark fixture (`.aelm`/`.apcb`/`.afp` trio) for the PCB L6 perf-bench harness, mirroring the schematic-side `generate-bench-fixture`; it has no circuit-design use case and is intentionally not exposed as an MCP tool | Documented here so `check-cli-mcp-parity.sh` does not flag it as a false-positive gap |

## §4 GUI-only capabilities (no CLI/MCP equivalent)

Interactive-only operations covered by
`interactive_capability_matrix.rs`'s capability set (`Movable`,
`Rotatable`, `Mirrorable`, `Lockable`, `Drillable`, `Expandable`,
`Highlightable`, `ToggleVisibility`, `Editable`) map to CLI `apply-*`
commands one-for-one **except**:

| GUI gesture | CLI/MCP equivalent |
|---|---|
| Drag-select (marquee) → multi-select | No direct CLI/MCP call — `apply-create-group` takes an explicit `member_ids` list instead of a spatial selection |
| Click-to-drill-down (`Drillable`) | No CLI/MCP call renders a drilled-down view directly; `render`/`render_svg` always render the full module. Drilling down is a WebView-only navigation concept, not a data mutation, so this is not classed as a mutation-parity gap |
| Inline double-click edit (`Editable`, calc vars) | No CLI/MCP call edits a `calcs { VAR: var ... }` value in place — must hand-edit the `.aelm` source |
| `aelm.openBoardForSchematic` / `aelm.openSchematicForBoard` (t363.7.3, S6) | N/A — GUI-only navigation. Both commands only open a second editor tab (`vscode.open`) for the sibling `.apcb`/`.aelm` the `.aproj pcb_bindings{}` reverse lookup resolves; they mutate no source (the `.apcb` scaffold write on `no_binding` reuses the same `write` gesture `aelm.exportSvg`/`aelm.exportPng` already have no MCP equivalent for — "save this generated content to a file the user picks"). An MCP-only agent already has the equivalent data lookup via `aelm_pcb::schematic_resolve` (surfaced through `pcb check`'s existing resolution diagnostics) and can pass any file path directly, so there is no headless "open an editor tab" concept worth exposing |

These four are UI-navigation or spatial-selection conveniences without a
`.aelm`/`.astyle` source mutation behind them (except inline edit, which
is a real gap — editing a calc var's value has no `apply-*` command at
all, CLI or MCP).
