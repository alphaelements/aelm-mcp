# Aelm Circuit CAD (aelm-mcp)

MCP server for the Aelm text-based electronic circuit CAD.
The `aelm` MCP server is registered — call its tools directly.

## Core Workflows

### Design a circuit
1. Gather requirements (what the circuit does, key components)
2. Search for parts: `search_parts(query: "voltage regulator 3.3V")`
3. Check part details: `get_part_info(name: "Regulator3Pin")`
4. Scaffold the circuit: `scaffold_circuit(description: "...")`
5. Validate: `validate(source: "...")` for DRC checks
6. Render: `render_svg(source: "...")` to visually confirm
7. Iterate: fix DRC issues, adjust placement, re-render

### Review a circuit
1. Parse: `parse(source: "...")` to get the AST
2. Validate: `validate(source: "...")` for DRC
3. Analyze connectivity: `analyze_connectivity(source: "...")`
4. Check geometry: `analyze_geometry(source: "...", findings_only: true)`
5. Render: `render_svg(source: "...")` for visual inspection
6. Extract BOM: `extract_bom(source: "...")`

### Create custom parts
1. Search existing: `search_parts(query: "...")` to avoid duplicates
2. Validate library: `validate_library(path: "custom.alib")`
3. If custom symbol needed: `compile_svg_to_symbol(svg: "...")`

## Tool Categories

| Category | Tools |
|---|---|
| Parse & validate | `parse`, `validate`, `format` |
| Render | `render_svg`, `render_png`, `render_symbol` |
| Parts & symbols | `list_parts`, `search_parts`, `get_part_info`, `list_symbols`, `get_symbol_info` |
| Edit | `apply_move`, `apply_rotate`, `apply_mirror`, `apply_add_connection`, `apply_delete_connection` |
| Generate | `scaffold_circuit` |
| Project analysis | `analyze_project`, `extract_netlist`, `extract_bom`, `analyze_connectivity`, `extract_subcircuit` |
| Geometry | `analyze_geometry` |
| Library | `validate_library`, `compile_svg_to_symbol`, `fork_module` |
| Advanced | `diff_circuits`, `render_batch`, `suggest_placement`, `suggest_circuit_pattern`, `find_similar_circuits` |
| Docs & examples | `get_dsl_reference`, `list_examples`, `get_example` |

## Key DSL Tips

- **Pin aliasing**: Use `pins: { pin_1: VBUS, pin_2: GND }` on instances to give
  pins meaningful names. Both the alias and canonical name work in connections.
- **Stdlib pin names**: Passives use `p1`/`p2`, connectors use `pin_1`/`pin_2`,
  diodes use `a`/`k`, transistors use `b`/`c`/`e` or `g`/`d`/`s`.
  Use `get_part_info` to check pin names before wiring.
- **User libraries**: Set `AELM_LIBRARY_PATH` or use `.aproj` `libraries {}` to
  include custom `.alib` files.
