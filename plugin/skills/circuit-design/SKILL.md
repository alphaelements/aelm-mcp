---
name: circuit-design
description: "Full circuit design workflow using aelm MCP tools. Triggers on 'design circuit', 'create schematic', 'draw circuit', '回路設計', '回路を描いて', 'schematic design', or when designing an electronic circuit from requirements."
user-invocable: true
---

# Circuit Design Workflow

Design an electronic circuit from requirements using the aelm MCP tools.
This skill orchestrates the 35+ tools into a coherent design loop.

## When to Use

- User asks to design, create, draw, or build a circuit
- User provides a schematic requirement (e.g., "MCU with USB and power supply")
- The `design_circuit` MCP prompt is invoked

## Prerequisites

The `aelm` MCP server must be connected. Verify with any tool call
(e.g., `list_parts`). If it fails, the server is not registered.

---

## Workflow

### Step 1: Requirements Gathering

Before writing any DSL, clarify:
- What does the circuit do? (power supply, MCU board, sensor interface, etc.)
- Key components (MCU model, voltage levels, connectors)
- Constraints (single-sheet vs multi-sheet, size, power budget)

### Step 2: Part Selection

Search the stdlib catalog first:

```
search_parts(query: "voltage regulator")
get_part_info(name: "Regulator3Pin")
```

**Always check pin names** before writing connections:

```
get_part_info(name: "Connector4")
```

This returns the exact pin names (`pin_1`, `pin_2`, etc.) and their types.

#### Stdlib Pin Naming Convention

| Category | Pin Names | Examples |
|---|---|---|
| 2-terminal passive | `p1`, `p2` | Resistor, Capacitor, Inductor, Fuse |
| Polarised passive | `p1` (+), `p2` (-) | CapacitorP, Battery (`plus`/`minus`) |
| Diode-family | `a` (anode), `k` (cathode) | Diode, LED, Zener, Schottky |
| BJT transistor | `b`, `c`, `e` | NPN, PNP |
| MOSFET | `g`, `d`, `s` | NMOS, PMOS |
| Connector | `pin_1`, `pin_2`, ... `pin_N` | Connector2, Connector12 |
| Op-amp | `inp`, `inm`, `out`, `vcc`, `vee` | OpAmp |
| Regulator | `vin`, `gnd`, `vout` | Regulator3Pin |
| MCU / IC | Descriptive (datasheet) | `gp0`, `usb_dp`, `swclk` |
| Power flag | `pin` | PWR, GND |

**Rule**: When unsure, call `get_part_info` — never guess pin names.

### Step 3: Custom Parts (if needed)

If no stdlib part fits, see the `/part-library` skill for creating custom
`.alib` files.

### Step 4: Scaffold the Circuit

Use `scaffold_circuit` or write the `.aelm` manually:

```aelm
# aelm-version: 0.7.4
use "ic.alib"
use "passive.alib"
use "power.alib"

module PowerSupply {
    nets {
        VCC_3V3: power  { symbol: power_flag }
        GND: ground     { symbol: gnd_flag }
    }
    instances {
        // ... parts go here
    }
    connections {
        // ... wiring goes here
    }
}
```

### Step 5: Pin Aliasing

**This is critical for readable circuits.** When using generic parts
(especially connectors), give pins meaningful names at the instance level:

```aelm
instances {
    J_USB: Connector4 pins: { pin_1: VBUS, pin_2: DM, pin_3: DP, pin_4: GND }
}
connections {
    J_USB.VBUS -> V_5V.pin     // Use the alias — much clearer
    J_USB.DP -> U1.usb_dp      // Both J_USB.DP and J_USB.pin_3 work
}
```

**Syntax**: `pins: { canonical_name: alias }` — canonical on the left,
your chosen alias on the right. After aliasing, both names resolve to the
same physical pin in connections, DRC, and rendered labels.

Use pin aliasing for:
- Connectors (always — `pin_1` is meaningless without context)
- Generic passives when the circuit context gives them a role
- Multi-unit ICs where unit names aren't descriptive enough

### Step 6: Placement

For placement strategy, spacing guidelines, and pin-relative placement, see
the `/circuit-layout` skill.

Use `suggest_placement` to find instances that lack `place:` hints.

### Step 7: Wiring

For connection grouping, `nets {}` declarations, and net-tap wiring patterns
(power/ground taps, label-only signal nets), see the `/circuit-layout` skill.

### Step 8: Validation (DRC)

```
validate(source: "<full .aelm source>")
```

For DRC error resolution (code → cause → fix procedures, `nc:` usage, supply
pin model), see the `/drc-fix` skill.

### Step 9: Geometry Check

After DRC is clean, run geometry analysis:

```
analyze_geometry(source: "<source>", findings_only: true)
```

This catches visual issues DRC misses: label overlaps, hit-test bounds errors,
grid-snap violations.

### Step 10: Render and Inspect

```
render_svg(source: "<source>")
render_png(source: "<source>")
```

Visual checks:
- Are components well-spaced?
- Do wires overlap unnecessarily?
- Are power/ground symbols clearly visible?
- Are labels readable (not overlapping components)?

If issues are found, iterate from Step 6 (placement) or Step 7 (wiring).

### Step 11: Multi-Sheet Projects

For larger designs, split into sheets with a `.aproj` file:

```
project {
    name: "my-board"
    version: "0.1.0"
    libraries {
        custom: { path: "./parts" }
    }
    sheets {
        "mcu.aelm" {
            "power.aelm"
        }
    }
}
```

Share net names across sheets to connect them. Each sheet is rendered
individually with `render_svg`.

---

## Friction Point Handling

When you encounter a problem during design:

1. **Missing part**: Create it in a local `.alib` (Step 3)
2. **Unknown pin name**: Call `get_part_info` (never guess)
3. **Routing failure**: Increase component spacing (Step 6)
4. **Confusing DRC message**: Use `debug_drc` prompt for explanation
5. **Tool limitation**: Document it for the `gap-reporter` skill

If the friction point reveals a genuine tool limitation (not user error),
note it for later reporting — these drive aelm feature improvements.

---

## Tool Quick Reference

| Workflow Step | MCP Tools |
|---|---|
| Library discovery | `fetch_libraries`, `search_libraries`, `get_library_info` |
| Part selection | `search_parts`, `get_part_info`, `list_parts` |
| Module reuse | `search_modules`, `get_module`, `instantiate_module`, `fork_module` |
| Scaffold | `scaffold_circuit` |
| Placement | `suggest_placement`, `suggest_field_placement` |
| Wiring | `apply_add_connection`, `apply_delete_connection` |
| Groups | `apply_create_group`, `apply_ungroup`, `apply_promote_group` |
| Validation | `validate` |
| Geometry | `analyze_geometry` |
| Render | `render_svg`, `render_png`, `render_batch`, `preview_style` |
| Custom parts | `validate_library`, `compile_svg_to_symbol` |
| Calcs | `evaluate_calc` |
| Review | `analyze_connectivity`, `extract_bom`, `extract_subcircuit`, `diff_circuits` |
| Fields | `set_field_display`, `suggest_field_placement` |
| Patterns | `suggest_circuit_pattern`, `find_similar_circuits` |
| Docs | `get_dsl_reference(topic: "dsl/module+placement")`, `get_example`, `list_examples` |
