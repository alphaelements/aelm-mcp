# aelm-mcp Changelog

Format: [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/).
Versioning: [SemVer 2.0.0](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.7.4] - 2026-12-09

### Added

- **`get_dsl_reference` section routing (t430.1).** `topic: "dsl/timing"`
  returns only the timing section (~190 lines) instead of the full 2375-line
  DSL reference. 15 section keys, multi-section `dsl/a+b`, listing
  `dsl/sections`. Backward compatible: `dsl` still returns the full doc.
- **3 new skills (t430.2):** `timing-chart` (timing diagrams, protocol
  waveforms SPI/I2C/UART, power-up sequences), `connections` (nets, net taps,
  bind auto-wiring, via, edge_style, qualified nets), `module-definition`
  (module structure, ports, instances, pin aliasing, hierarchy, params).
- **2 rebuilt agents (t430.6):** `circuit-designer` and `circuit-reviewer`
  rebuilt from latest aelm — timing charts, block diagrams, annotations,
  style control, project config, qualified nets, and all new MCP tools.
  Distributed via new `plugin/agents/` directory.
- `plugin/agents/` added to `package.json` `files[]` for distribution.
- **`export_drilldown` tool.** Exports a hierarchical block diagram as one
  linked SVG per module level by running `aelm export-drilldown --json`.
- **P0-P7 block diagram doc updates.** dsl-reference, drc-rules, cli
  reference updated for escape decode, border style cascade, shape dispatch,
  new shapes, multiline title, edge_style, monochrome theme, drilldown SVG.

### Changed

- **All 9 existing skills updated (t430.3, t430.4):** `get_dsl_reference`
  calls switched from full `dsl` topic to targeted section routing
  (`dsl/placement`, `dsl/block-diagram`, `dsl/timing`, `dsl/module`,
  `dsl/file-structure`). New MCP tools added: `apply_create_group`,
  `apply_ungroup`, `apply_promote_group`, `suggest_field_placement`,
  `preview_style`, `render_batch`, `set_field_display`, `evaluate_calc`,
  `fetch_libraries`, `search_libraries`, `get_library_info`,
  `search_modules`, `get_module`, `instantiate_module`, `fork_module`,
  `extract_subcircuit`, `compile_svg_to_symbol`.
- Stale `# aelm-version: 0.6.0` updated to `0.7.4` in skill examples.

## [0.7.2] - 2026-08-26

### Added

- **Claude Code plugin skills (t284).** 7 new skills bundled in `plugin/skills/`:
  `circuit-layout`, `style-control`, `drc-fix`, `project-setup`,
  `block-diagram`, `annotation`, `bom-netlist`. 3 existing skills updated:
  `circuit-design` (sub-skill delegation), `part-library` (symbol-template QR
  + connector required params), `aelm-geometry-debug` (editorial refresh).
- `cli-mcp-parity.md`: document `aelm fields preview-drag` as intentional
  CLI-only gap.

## [0.7.1] - 2026-08-25

### Added

- **Instance field display system (`set_field_display` tool, t255.4).** New MCP
  tool to control per-instance field visibility and positioning. `get_part_info`
  now includes available fields metadata. DSL reference updated with `fields {}`
  block documentation.
- **`suggest_symbol_pins` tool.** Suggest pin placement for SVG-imported symbols.
  Symbol sharing best-practices documented.
- **`suggest_symbol_template` tool (t240).** `get_symbol_info` extended with
  template parameters. Metadata DSL (`meta {}` / `overrides {}`) documented.
- **`fork_module` tool (t193).** Expose local module fork workflow via MCP.
- **Public library module tools (t153).** `search_modules`, `get_module`,
  `instantiate_module`, `fetch_libraries` exposed through MCP.
- **Group editing tools.** `apply_create_group`, `apply_ungroup` (t74.8),
  `apply_promote_group` (t74.11).
- **CLI/MCP capability-parity matrix (t77.7).** `scripts/check-cli-mcp-parity.sh`
  doc-drift gate added.

### Changed

- DSL reference: `router_profile` section, `routing {}` net sub-blocks and
  `DRC-E010`, `label_group` locality gates, qualified block-local nets,
  `pcb:` attribute and PCB-scope DRC codes, `unfold:` keyword, module-level
  `pcb: default`, `meta {}` / `overrides {}` blocks.
- `sequential_astar` renamed from `legacy_sequential_astar` in DSL reference.
- `wavefront_negotiated` router profile removed from DSL reference (t185).

### Fixed

- `extract_bom` now surfaces `mpn`, `manufacturer`, `datasheet` fields (t40.4).
- Block-instance net taps: recurse into `block_instances` and resolve
  auto-bind-only pins (t73.5).
- `suggest_placement` decoupling cluster: add `shape: none` wrapper suggestion
  (t65), electrical rail-bank suggestion.

### Documentation

- DRC rules synced: DRC-E007–E010, DRC-W003/W007/W103/W106/W110/W111.
- Block diagram: `block(shape: ...)` vocabulary, `shape: none` frameless variant,
  Connector27Dio enumeration.
- Block-local net tap / via coordinate frame documented (t73.5).
- `.astyle groups {}` and `E_GROUP_001`/`I_GROUP_001` documented.
- Package workflow parity gaps documented.
- `font_size` default corrected to 1.27mm (t265).

## [0.7.0] - 2026-07-27

### Added

- **Decoupling capacitor cluster placement suggestions (t53.2/t53.3/t53.4,
  `wiki/Specification/BD-Layout.md` §14).** `suggest_placement` now returns a
  `decoupling_cluster_suggestions` array proposing a compact `bind`-tap
  cluster layout (one shared tap per net instead of one per capacitor) for
  every power/ground IC pin already wired to a bypass capacitor. Clustering
  is per `(parent_instance, net_name)` — the same net on two different ICs
  never merges into one cluster, and one IC with multiple power rails (e.g.
  `VCC_3V3` + `DVDD_CORE`) gets one cluster per rail. Separation between
  clusters (own vs. sibling proposals, and vs. pre-existing file taps) is
  enforced at proposal-generation time via `check_cluster_separation`
  (§14.1), never deferred to DRC — a candidate tap that would win a
  different cluster's target pin falls back to an explicit per-leg wire
  instead of a shared `bind` tap. `cluster_offset` / `cluster_pitch` /
  `tap_offset` (grid units, default 6.0 / 3.0 / 10.0) are optional
  `suggest_placement` arguments for tuning the layout.
- **`scaffold_circuit` implicit-supply auto-bind (t52.9).** Scaffolded parts
  with `power` / `ground` pins now get a `net <NAME> bind` net tap (plus the
  matching `nets {}` declaration) instead of being left unwired. The
  generated skeleton also emits `use "stdlib/..."` imports for every stdlib
  part it references, so `check`'s validation pass actually resolves those
  parts instead of silently skipping DRC for them.
- **`bind` net-tap syntax documented** in `docs/dsl-reference.md` (§4 `nets`
  Block): `net NAME bind` / `net NAME bind(radius: N)` forms, electrical-type
  compatibility rules, resolve-at-save semantics, and the `I_BIND_001` /
  `E_BIND_001` diagnostics.
- `parse`, `validate` (`aelm check`), and `format` (`aelm fmt`) already
  passed the `bind` field / auto-bind resolution / write-back through
  unchanged (they shell out directly to the CLI) — verified against the
  `net_tap_bind_*` fixtures.

### Known limitations

- `analyze_connectivity` / `extract_netlist` do not run bind resolution
  before building their net/fan-out graph, so a `bind` tap's synthesized
  connections are invisible to those two tools (an instance whose only wire
  comes from a `bind` tap still reports as isolated). This is a gap in the
  underlying `aelm analyze *` CLI commands, not in the MCP pass-through
  layer — tracked for a follow-up task.

## [0.5.0] - 2026-05-20

### Added

- **Advanced tools (Phase 3).**
  - `analyze_connectivity` (isolated instances, net fan-out) and
    `extract_subcircuit` (pull instances + mutual connections into a standalone
    module), backed by new `aelm analyze connectivity` / `extract` CLI commands.
  - `diff_circuits`: structural diff (added / removed / changed instances) via
    two parses compared MCP-side.
  - `render_batch`: render several circuits concurrently.
  - `preview_style`: render light vs dark for visual comparison.
  - `suggest_placement`: flag instances missing an explicit `place:` hint.
  - `evaluate_calc`: render and surface evaluated calc/plot data.
  - `suggest_circuit_pattern`: search the embedded pattern library by query.
  - `find_similar_circuits`: rank candidates by part-multiset (Jaccard) similarity.
  - `validate_library` and `compile_svg_to_symbol` (SVG → symbol block).
  - `interactive_design` prompt: a render → validate → refine loop.
- **Prompts, analysis, edit & scaffold tools (Phase 2).**
  - Six workflow prompts: `design_circuit`, `review_circuit`, `debug_drc`,
    `select_parts`, `learn_aelm`, `explain_circuit` — each seeded with the
    relevant embedded reference docs.
  - Analysis tools: `analyze_project`, `extract_netlist`, `extract_bom`
    (backed by `aelm analyze *`).
  - Edit tools (dry-run, source-in → modified-source-out): `apply_move`,
    `apply_rotate`, `apply_mirror`, `apply_add_connection`,
    `apply_delete_connection`.
  - `scaffold_circuit`: generate a valid `.aelm` skeleton from a part list and
    validate it in one call.
- **MCP server skeleton (Phase 1).** stdio transport over `rmcp`, invoking the
  `aelm` CLI via subprocess (`tokio::process`). 14 tools:
  - Parse & validate: `parse`, `validate`, `format`.
  - Render: `render_svg`, `render_png`, `render_symbol` (returns SVG text plus
    an inline image, or a base64 PNG image).
  - Catalog: `list_parts`, `search_parts`, `get_part_info`, `list_symbols`,
    `get_symbol_info`, `list_examples`, `get_example`.
  - Docs: `get_dsl_reference` (embedded reference by topic).
- **Resources.** `aelm://docs/{topic}` for the six embedded reference documents
  (dsl, cli, style, patterns, drc, mistakes).
- **Configuration.** `--aelm-path`, `--library-dir` (repeatable), `--working-dir`,
  `--log-level`.
- Tool failures are reported in-band via the MCP `isError` flag, never as
  protocol errors, so the model can read and react to CLI diagnostics.
- Initial repository scaffold (README, LICENSE, CHANGELOG) and project-wide
  quality gates mirrored via lefthook.
