---
name: part-library
description: "Create and manage custom part libraries for aelm. Triggers on 'create part', 'new component', 'custom library', '部品作成', 'ライブラリ作成', 'add part to library', or when a needed part is not in stdlib."
user-invocable: true
---

# Part Library Management

Create, validate, and manage custom `.alib` part libraries for aelm.

## When to Use

- A needed part is not in stdlib (`search_parts` returns no match)
- User wants to create a project-specific parts library
- User has a datasheet and wants to define an aelm part from it

---

## Step 1: Search Before Creating

Always check stdlib first:

```
search_parts(query: "flash memory SPI")
search_parts(query: "USB connector")
list_parts()  // browse all available parts
```

If a similar part exists, consider using it with pin aliasing rather than
creating a new one.

## Step 2: Create the .alib File

### File Template

```aelm
# aelm-version: 0.6.0
library {
    name: "project-parts"
    version: "0.1.0"
    license: "MIT"
    authors: ["Author Name"]
    aelm_version: ">=0.6.0"
}

part PartName {
    pins {
        pin_name: electrical_type @pin_number
        // ...
    }
    symbol: symbol_template
    footprints {
        default: "PackageName"
        alternatives: ["Alt1", "Alt2"]
    }
    metadata {
        description: "One-line description"
        categories: ["category1", "category2"]
    }
}
```

### Pin Naming Guidelines

Follow the stdlib convention for consistency:

| Component Type | Convention | Example |
|---|---|---|
| 2-terminal passive | `p1`, `p2` | `p1: passive @1` |
| Diode-like | `a`, `k` | `a: passive @1` (anode) |
| BJT | `b`, `c`, `e` | `b: input @1` |
| MOSFET | `g`, `d`, `s` | `g: input @1` |
| Connector | `pin_1`, `pin_2`, ... | `pin_1: passive @1` |
| IC (functional) | Descriptive names | `cs: input @1`, `sclk: input @2` |

For ICs, use the datasheet pin names (lowercase, snake_case).

### Electrical Types

| Type | Use For |
|---|---|
| `input` | Control inputs (CS, CLK, EN, RESET) |
| `output` | Driven outputs |
| `passive` | Data I/O, analog pins, general-purpose |
| `power` | VCC, VDD, AVDD |
| `ground` | GND, VSS |
| `no_connect` | Pins that must not be connected |

### Symbol Selection

| Part Shape | Symbol Template |
|---|---|
| 2-pin | `resistor`, `capacitor`, `diode`, `led`, etc. |
| 3-pin | `transistor_npn`, `transistor_nmos`, etc. |
| Generic N-pin (single row) | `connector(count: N)` |
| IC (2-side) | `ic(left: N, right: M)` |
| IC (4-side) | `ic(left: N, right: M, top: T, bottom: B)` |
| Dual-row connector | `connector(left: N, right: M)` |

## Step 3: Validate

```
validate_library(path: "parts/project-parts.alib")
```

Fix any issues before using the library.

## Step 4: Register the Library

### Option A: Project-level (.aproj)

```
project {
    name: "my-project"
    libraries {
        custom: { path: "./parts" }
    }
}
```

### Option B: Global (environment variable)

```bash
export AELM_LIBRARY_PATH="/path/to/my/libs:/another/path"
```

### Option C: CLI flag

```bash
aelm render -L ./parts circuit.aelm
```

## Step 5: Use in Circuit

```aelm
use "project-parts.alib"

module MyCircuit {
    instances {
        U2: W25Q128 place: (20, 0)
    }
}
```

## Pin Aliasing at Instance Level

Even after defining a part with generic pin names, you can rename pins
per instance for clarity:

```aelm
instances {
    J1: Connector5 pins: { pin_1: VBUS, pin_2: DM, pin_3: DP, pin_4: ID, pin_5: GND }
}
connections {
    J1.VBUS -> V_USB.pin   // alias works in connections
    J1.pin_1 -> V_USB.pin  // canonical name also works
}
```

Both the alias and the canonical name resolve to the same physical pin.

## Custom SVG Symbols

If the built-in symbol templates don't fit, create a custom SVG symbol:

```
compile_svg_to_symbol(svg: "<svg>...</svg>")
```

This converts an SVG path into an aelm `symbol {}` block that can be
used in a part definition.
