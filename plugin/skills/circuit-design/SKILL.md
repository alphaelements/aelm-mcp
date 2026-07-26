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

If no stdlib part fits, create a `.alib` file:

```aelm
# aelm-version: 0.6.0
library {
    name: "project-parts"
    version: "0.1.0"
    license: "MIT"
    authors: ["Author"]
    aelm_version: ">=0.6.0"
}

part W25Q128 {
    pins {
        cs: input @1
        do_io1: passive @2
        gnd: ground @3
        di_io0: passive @4
        clk: input @5
        vcc: power @6
    }
    symbol: ic(left: 3, right: 3)
    footprints { default: "SOIC-8" }
    metadata {
        description: "SPI/QSPI NOR flash"
        categories: ["ic", "memory", "flash"]
    }
}
```

Register in `.aproj`:

```
project {
    name: "my-project"
    libraries {
        custom: { path: "./parts" }
    }
}
```

Or set `AELM_LIBRARY_PATH` for global access.

Validate: `validate_library(path: "parts/project-parts.alib")`

### Step 4: Scaffold the Circuit

Use `scaffold_circuit` or write the `.aelm` manually:

```aelm
# aelm-version: 0.6.0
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

Place the anchor component at an absolute position, then place others
relative to pins:

```aelm
instances {
    U1: RP2350A place: (40, 40)
    C1: Capacitor(value: 100n) place: (16, 28)    // absolute, near IOVDD
    R1: Resistor(value: 330) place: U1.gp25(8, 0) // pin-relative
}
```

#### Spacing Guidelines

| Component | Typical Spacing |
|---|---|
| 2-terminal passive (R, C, L) | 4–6 grid units between instances |
| Small IC (4–8 pins) | 8–12 grid units from neighbors |
| Medium IC (14–28 pins) | 12–18 grid units from neighbors |
| Large IC (40–60+ pins) | 20–30 grid units from neighbors |
| Net tap (power/GND flags) | 3–4 grid units from the cap/pin they connect to |
| Decoupling caps | Place near the power pin they serve, 4–6 units away |

**Routing failure** usually means components are too close. If `render_svg`
or `render_png` returns a routing error, increase spacing by 4–6 grid units
and retry.

Use `suggest_placement` to find instances that lack `place:` hints.

### Step 7: Wiring

Group connections by function:

```aelm
connections {
    // ── Power ────────────────────────
    V_3V3.pin -> C1.p1
    C1.p2 -> G1.pin
    C1.p1 -> U1.iovdd_1

    // ── Signal ───────────────────────
    U1.gp25 -> R_LED.p1
    R_LED.p2 -> LED1.a
    LED1.k -> G_LED.pin
}
```

For net taps (power/ground), create `nets {}` and use `net <NetName>` instances:

```aelm
nets {
    VCC_3V3: power  { symbol: power_flag }
    GND: ground     { symbol: gnd_flag }
}
instances {
    V1: net VCC_3V3  place: (10, 4)
    G1: net GND      place: (10, 12)
}
connections {
    V1.pin -> C1.p1
    C1.p2 -> G1.pin
}
```

### Step 8: Validation (DRC)

```
validate(source: "<full .aelm source>")
```

Fix issues iteratively:
- **DRC-E001** (unconnected pin): Wire it or mark `nc:` on the instance
- **DRC-E002** (supply pin not on supply net): Connect to a `nets {}` net
- **DRC-E003** (output-to-output): Check for short circuits
- **DRC-W004** (floating input): Add pull-up/pull-down or mark `nc:`

Mark intentionally unconnected pins:

```aelm
U1: RP2350A place: (40, 40) nc: [gp0, gp1, gp2, qspi_sd0, qspi_sd1]
U1: RP2350A place: (40, 40) nc: all   // suppress ALL unconnected warnings
```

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
| Part selection | `search_parts`, `get_part_info`, `list_parts` |
| Scaffold | `scaffold_circuit` |
| Placement | `suggest_placement` |
| Wiring | `apply_add_connection`, `apply_delete_connection` |
| Validation | `validate` |
| Geometry | `analyze_geometry` |
| Render | `render_svg`, `render_png` |
| Custom parts | `validate_library`, `compile_svg_to_symbol` |
| Review | `analyze_connectivity`, `extract_bom`, `diff_circuits` |
| Patterns | `suggest_circuit_pattern`, `find_similar_circuits` |
| Docs | `get_dsl_reference`, `get_example`, `list_examples` |
