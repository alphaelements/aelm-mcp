# AI aelm CLI Reference

**Last updated**: 2026-04-08
**Japanese version**: [AI-CLI-Reference](AI-CLI-Reference)

---

## §1 Overview

The `aelm` CLI is Aelm's **native command-line tool**. It enables circuit validation, formatting, and export without the VSCode extension.

**Primary use cases**:
- Syntax checking and DRC validation of circuit files
- Schematic export to SVG/PNG formats
- Automated export in CI/CD pipelines
- JSON dump of layout results (for debugging)

---

## §2 Build

```bash
# Development build (fast iteration; unoptimized, slower at runtime)
cargo build -p aelm-cli

# Release build (always use this for real use / MCP integration / perf checks)
cargo build -p aelm-cli --release

# Install (release-equivalent)
cargo install --path crates/aelm-cli
```

The resulting binary name is `aelm`.

> **Performance note**: the development build runs substantially slower than
> the release build at runtime (~10x slower `aelm layout` on a complex
> circuit, measured in aelm's t186 investigation). `aelm-mcp` must be pointed
> at a release build (`cargo build -p aelm-cli --release` or `cargo install
> --path crates/aelm-cli` in the `aelm` repo) via `--aelm-path` or `PATH`,
> never a plain dev-profile build.

---

## §3 Subcommands

### §3.1 export-svg — SVG Export

```
aelm export-svg <INPUT> [-o <OUTPUT>] [--grid] [--module <NAME>] [--style <ASTYLE>]
```

| Argument | Type | Default | Description |
|----------|------|---------|-------------|
| `INPUT` | path | (required) | Input `.aelm` file |
| `-o, --output` | path | `<INPUT>.svg` | Output file path |
| `--grid` | flag | false | Include grid overlay |
| `--module` | string | first module | Target module name |
| `-s, --style` | path | auto-detect | `.astyle` stylesheet (see §7.2) |

**Examples**:
```bash
aelm export-svg circuit.aelm                        # → circuit.svg
aelm export-svg circuit.aelm -o out.svg --grid       # With grid
aelm export-svg circuit.aelm --module MyModule       # Specific module
aelm export-svg circuit.aelm --style dark.astyle     # Custom style
```

### §3.2 export-png — PNG Export

```
aelm export-png <INPUT> [-o <OUTPUT>] [--dpi <DPI>] [--grid] [--module <NAME>] [--style <ASTYLE>]
```

| Argument | Type | Default | Description |
|----------|------|---------|-------------|
| `INPUT` | path | (required) | Input `.aelm` file |
| `-o, --output` | path | `<INPUT>.png` | Output file path |
| `--dpi` | integer | 300 | Resolution (DPI) |
| `--grid` | flag | false | Include grid overlay |
| `--module` | string | first module | Target module name |
| `-s, --style` | path | auto-detect | `.astyle` stylesheet (see §7.2) |

**Note**: Requires `png-export` feature (enabled by default). Returns exit code 2 if unavailable.

**Examples**:
```bash
aelm export-png circuit.aelm --dpi 600               # High-resolution PNG
aelm export-png circuit.aelm -o preview.png --grid    # Preview with grid
aelm export-png circuit.aelm --style dark.astyle      # Custom style
```

### §3.3 check — Syntax Check + DRC

```
aelm check <INPUT>
```

| Argument | Type | Default | Description |
|----------|------|---------|-------------|
| `INPUT` | path | (required) | Input `.aelm` file |

**Output**: rustc-style diagnostics on stderr + summary line.

**Examples**:
```bash
aelm check circuit.aelm
# Output example:
# 0 error(s), 0 warning(s)

aelm check bad_circuit.aelm
# Output example:
# error[E001]: unknown part type 'Resistr'
#  --> bad_circuit.aelm:3:13
# 1 error(s), 0 warning(s)
```

### §3.4 fmt — Source Formatting

```
aelm fmt <INPUT> [--check]
```

| Argument | Type | Default | Description |
|----------|------|---------|-------------|
| `INPUT` | path | (required) | Input `.aelm` file |
| `--check` | flag | false | Check only (no file modification) |

**Examples**:
```bash
aelm fmt circuit.aelm            # Format and overwrite
aelm fmt circuit.aelm --check    # Check only (for CI)
```

### §3.5 parse — Parse Result Dump

```
aelm parse <INPUT>
```

JSON output to stdout:
```json
{
  "parts": [...],
  "modules": [...],
  "diagnostics": [...]
}
```

**Examples**:
```bash
aelm parse circuit.aelm | jq '.modules[0].instances'
```

### §3.6 layout — Layout Result Dump

```
aelm layout <INPUT> [--module <NAME>]
```

JSON output to stdout:
```json
{
  "layout": { "components": [...], "bounds": {...} },
  "routing": { "wires": [...], "labels": [...], "junctions": [...] },
  "diagnostics": [...]
}
```

**Examples**:
```bash
aelm layout circuit.aelm | jq '.layout.components[] | {name: .instance_name, pos: .position}'
aelm layout circuit.aelm --module MyModule | jq '.routing.wires | length'
```

### §3.7 analyze geometry — Geometry Debug Dump

```
aelm analyze geometry [OPTIONS] [INPUT]
```

| Argument/Flag | Type | Default | Description |
|----------|------|---------|-------------|
| `INPUT` | path | (required unless `--stdin`) | Input `.aelm` file |
| `--stdin` | flag | false | Read source from stdin instead of a file |
| `-m`, `--module <MODULE>` | string | first module | Restrict analysis to a single module by name |
| `--raw` | flag | false | Include the raw geometry dump (shapes/texts/pins). Omitted by default; ~3.3x payload |
| `--findings-only` | flag | false | Drop `interactive_items` for a lean, findings-first payload. Independent of `--raw`/`--severity` |
| `--severity <SEVERITY>` | enum | `warning` | Minimum severity threshold for findings. Possible values: `hint`, `info`, `warning`, `error` |
| `--check <CHECK>` | string | (all checkers) | Restrict findings to specific checker(s) by `check_id`, comma-separated |

**Valid `check_id` values** (7 total): `grid-alignment`, `text-interference`, `line-interference`, `bbox-consistency`, `place-centre-consistency`, `hit-test-padding`, `drc-geometry-crossref`

**Output**: post-render geometry debug dump — raw shapes, `InteractiveItem` projection, and automated Findings.

**Examples**:
```bash
aelm analyze geometry circuit.aelm --json
aelm analyze geometry circuit.aelm --json --module MyModule
aelm analyze geometry circuit.aelm --json --findings-only --severity error
aelm analyze geometry circuit.aelm --json --raw --check grid-alignment,text-interference
cat circuit.aelm | aelm analyze geometry --stdin --json
```

### §3.8 export-drilldown — Hierarchical Block Diagram to Linked SVGs

```
aelm export-drilldown <INPUT> --out-dir <DIR> [-m <ROOT_MODULE>] [-s <STYLE.astyle>] [--json]
```

| Argument/Flag | Type | Default | Description |
|----------|------|---------|-------------|
| `INPUT` | path | (required) | Top-level `.aelm` file |
| `--out-dir <DIR>` | path | (required) | Output directory, created if missing |
| `-m`, `--module <NAME>` | string | file's top module | Root module |
| `-s`, `--style <FILE>` | path | auto-detected | `.astyle` applied to every level |

Writes `<DIR>/<Module>.svg` for the root and every module reachable through module references
(fixed depth limit 16 — there is no depth option; `--max-depth` is rejected). Blocks of resolved
references link to the child file by relative `href`. Unresolved references, cycles and over-deep
chains are reported as diagnostics `E_DDN_001` / `E_DDN_002` / `E_DDN_003` (warnings: exit code `0`)
and left unlinked. With `--json`, stdout carries `{ success, data: { input, out_dir, root, files,
levels[] }, diagnostics }`. Full reference: `dsl-reference.md`, "Drill-down SVG export".

**Examples**:
```bash
aelm export-drilldown system.aelm --out-dir out/
aelm export-drilldown system.aelm --out-dir out/ --module Board --json
```

---

## §4 Global Options

### Verbosity (-v)

| Flag | Level | Output |
|------|-------|--------|
| (none) | warn | Warnings and errors only |
| `-v` | info | Add informational messages |
| `-vv` | debug | Add debug information |
| `-vvv` | trace | Full trace logging |

### Environment Variables

| Variable | Description |
|----------|-------------|
| `AELM_LOG` | Log level setting (env_logger format) |
| `AELM_STDLIB_PATH` | Explicit stdlib path specification |

---

## §5 Exit Codes

| Code | Meaning | Trigger |
|------|---------|---------|
| 0 | Success | Command completed normally |
| 1 | Input error | Parse error, DRC error, module not found |
| 2 | Argument error | Invalid CLI arguments, feature not enabled |
| 3 | I/O error | File not found, write failure |

---

## §6 Typical Workflows

### Circuit Development

```bash
# 1. Write circuit
vim circuit.aelm

# 2. Syntax check
aelm check circuit.aelm

# 3. Format
aelm fmt circuit.aelm

# 4. SVG preview
aelm export-svg circuit.aelm --grid -o preview.svg
```

### Layout Debugging

```bash
# Check component placement
aelm layout circuit.aelm | jq '.layout.components[] | {name: .instance_name, pos: .position, rot: .rotation}'

# Check routing
aelm layout circuit.aelm | jq '.routing.wires[] | {net: .net_name, segments: (.segments | length)}'

# Check diagnostics
aelm layout circuit.aelm | jq '.diagnostics'
```

### CI/CD Integration

```bash
# CI pipeline example
aelm check circuit.aelm || exit 1
aelm fmt circuit.aelm --check || exit 1
aelm export-svg circuit.aelm -o output.svg
```

### Reverse Sync Debugging (Phase 2)

```bash
# Move component R1 (grid 2, grid 4) — ~(5.08mm, 10.16mm)
aelm apply-move circuit.aelm R1 5.08 10.16
# → Updates circuit.aelm inline hint: R1: Resistor place: (2, 4)

# Change lock level of U1
aelm apply-lock circuit.aelm U1 layout_locked
# → Updates circuit.aelm inline hint: U1: OpAmp lock: layout_locked

# Rotate Q1 by 90 degrees
aelm apply-rotate circuit.aelm Q1 90
# → Updates circuit.aelm inline hint: Q1: NPN rot: 90 (...)

# Mirror U2 horizontally
aelm apply-mirror circuit.aelm U2 horizontal
# → Updates circuit.aelm inline hint: U2: OpAmp mirror: horizontal (...)

# Add a new connection
aelm apply-add-connection circuit.aelm R1.a U1.in
# → Appends to connections block: R1.a -> U1.in

# Reconnect an existing wire endpoint
aelm apply-wire-reconnect circuit.aelm R1.p1 C1.p1
# → Changes R1.p1 to C1.p1 in the connections block

# Delete a connection
aelm apply-delete-connection circuit.aelm R1.p1 R2.p2
# → Removes "R1.p1 -> R2.p2" from the connections block

# Verify changes
aelm check circuit.aelm
aelm layout circuit.aelm | jq '.layout.components[] | select(.instance_name == "R1") | .position'
```

---

## §6.5 Reverse Sync Debug Commands (Phase 2)

### apply-move — Component Move

```
aelm apply-move <INPUT> <INSTANCE> <X> <Y>
```

| Argument | Type | Description |
|----------|------|-------------|
| `INPUT` | path | Input `.aelm` file |
| `INSTANCE` | string | Instance name (e.g., `R1`) |
| `X` | float | X coordinate in mm (grid-snapped to 2.54mm) |
| `Y` | float | Y coordinate in mm (grid-snapped to 2.54mm) |

Updates the instance's `place:` inline hint in `<INPUT>` (#133). When the
instance has no existing `place:` hint, a new one is inserted; otherwise
the existing hint is updated. The co-located `.astyle` file is not
modified.

### apply-lock — Lock Level Change

```
aelm apply-lock <INPUT> <INSTANCE> <LEVEL>
```

| Argument | Type | Description |
|----------|------|-------------|
| `LEVEL` | string | `unlocked`, `group_locked`, `layout_locked`, `route_locked`, `full_locked` |

Updates the instance's `lock:` inline hint in `<INPUT>` (#133). `unlocked`
removes the hint. The co-located `.astyle` file is not modified.

### apply-rotate — Component Rotation

```
aelm apply-rotate <INPUT> <INSTANCE> <DEGREES>
```

| Argument | Type | Description |
|----------|------|-------------|
| `DEGREES` | integer | `0`, `90`, `180`, `270` |

Updates the `.aelm` file's `rot:` inline hint via CST edit.

### apply-mirror — Component Mirror

```
aelm apply-mirror <INPUT> <INSTANCE> <AXIS>
```

| Argument | Type | Description |
|----------|------|-------------|
| `AXIS` | string | `horizontal` or `vertical` |

Updates the `.aelm` file's `mirror:` inline hint via CST edit.

### apply-wire-reconnect — Reconnect Wire Endpoint

```
aelm apply-wire-reconnect <INPUT> <OLD_PIN> <NEW_PIN>
```

| Argument | Type | Description |
|----------|------|-------------|
| `INPUT` | path | Input `.aelm` file |
| `OLD_PIN` | string | Existing pin reference in `instance.pin` format (e.g., `R1.a`) |
| `NEW_PIN` | string | Replacement pin reference in `instance.pin` format (e.g., `C1.p`) |

Replaces `OLD_PIN` with `NEW_PIN` in the connections block. Returns an error if `OLD_PIN` is not found.

**Examples**:
```bash
aelm apply-wire-reconnect circuit.aelm R1.p1 C1.p1
# → Changes: "R1.p1 -> R2.p2" to "C1.p1 -> R2.p2"
```

### apply-add-connection — Add New Wire Connection

```
aelm apply-add-connection <INPUT> <FROM_PIN> <TO_PIN>
```

| Argument | Type | Description |
|----------|------|-------------|
| `INPUT` | path | Input `.aelm` file |
| `FROM_PIN` | string | Source pin reference in `instance.pin` format (e.g., `R1.a`) |
| `TO_PIN` | string | Target pin reference in `instance.pin` format (e.g., `C1.p`) |

Appends a new `FROM_PIN -> TO_PIN` connection line to the connections block without modifying existing connections.

**Examples**:
```bash
aelm apply-add-connection circuit.aelm R1.a U1.in
# → Appends: "R1.a -> U1.in" to the connections block
```

### apply-delete-connection — Delete Wire Connection

```
aelm apply-delete-connection <INPUT> <FROM_PIN> <TO_PIN>
```

| Argument | Type | Description |
|----------|------|-------------|
| `INPUT` | path | Input `.aelm` file |
| `FROM_PIN` | string | Source pin reference in `instance.pin` format (e.g., `R1.p1`) |
| `TO_PIN` | string | Target pin reference in `instance.pin` format (e.g., `C1.p2`) |

Removes the line `FROM_PIN -> TO_PIN` from the connections block in the `.aelm` file. Returns an error if the connection is not found.

**Examples**:
```bash
aelm apply-delete-connection circuit.aelm R1.p1 R2.p2
# → Removes: "R1.p1 -> R2.p2" from the connections block
```

### apply-create-group — Build a New `.astyle` Group

```
aelm apply-create-group <INPUT> <NAME> <MEMBER_IDS...>
```

| Argument | Type | Description |
|----------|------|-------------|
| `INPUT` | path | Input `.aelm` file (its co-located `.astyle` file is the one rewritten) |
| `NAME` | string | New group name; must not collide with an existing group in `.astyle` |
| `MEMBER_IDS` | string(s), 1+ | Instance / block / net-tap names to include (any mix of the three kinds) |

Resolves each `MEMBER_IDS` entry against the module's instances, block
instances, and net taps, and appends a new `GroupDef` to the co-located
`.astyle` file's `groups {}` block (see [style-reference.md §2a](style-reference.md#2a-groups--named-item-groups)).
Metadata-only edit — `<INPUT>` (`.aelm`) is **never** modified and no
pipeline re-layout is triggered. Rejects (nonzero exit) when: a member id
does not resolve to any instance/block/net-tap; a member already belongs
to another group (nested/overlapping membership is unsupported); or `NAME`
collides with an existing group name.

**Examples**:
```bash
aelm apply-create-group circuit.aelm POWER_RAIL C1 block:INPUT_FILTER net_tap:VDD_TAP
# → circuit.astyle gains:
#     groups {
#         POWER_RAIL: [ C1, block:INPUT_FILTER, net_tap:VDD_TAP ]
#     }
```

### apply-ungroup — Remove a Named Group

```
aelm apply-ungroup <INPUT> <GROUP_NAME>
```

| Argument | Type | Description |
|----------|------|-------------|
| `INPUT` | path | Input `.aelm` file (its co-located `.astyle` file is the one rewritten) |
| `GROUP_NAME` | string | Group name to remove |

Removes the named `GroupDef` from the co-located `.astyle` file's `groups
{}` block. Metadata-only edit — `<INPUT>` (`.aelm`) is never modified.
Any `group_id` an `InteractiveItem` held for this group simply stops
resolving on the next rebuild (no cascading update). Rejects (nonzero
exit) when `GROUP_NAME` does not exist.

**Examples**:
```bash
aelm apply-ungroup circuit.aelm POWER_RAIL
# → Removes the POWER_RAIL entry from circuit.astyle's groups {} block
```

---

## §7 Project Configuration

### .aproj Auto-Detection

Walks parent directories of the input file upward to find the first `.aproj` file and loads it as project configuration.

```
project/
├── project.aproj      ← Auto-detected
├── stdlib/
│   └── parts/
└── circuits/
    └── amplifier.aelm  ← Input file
```

### §7.2 .astyle Stylesheet Loading Order

When `--style` is not specified for `export-svg` / `export-png`, stylesheets are auto-detected:

1. Co-located `.astyle` file with the same name (e.g., `circuit.aelm` → `circuit.astyle`)
2. `stdlib/themes/default.astyle` (resolved via stdlib path)
3. If neither found, no stylesheet (hardcoded defaults)

```bash
# Explicit (highest priority)
aelm export-png circuit.aelm --style mytheme.astyle

# Auto-detect (uses circuit.astyle if in same directory)
aelm export-png circuit.aelm

# See AI-Style-Reference for stylesheet syntax details
```

> For stylesheet syntax, selectors, and properties, see [AI-Style-Reference.en](AI-Style-Reference.en).

### stdlib Path Resolution Order

1. If `.aproj` found: `<aproj_dir>/stdlib/parts/`
2. `AELM_STDLIB_PATH` environment variable
3. Binary-relative: `<binary_dir>/../stdlib/parts/`
4. Fallback: `./stdlib/parts/`
