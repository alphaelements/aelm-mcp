---
name: module-definition
description: "Define aelm modules: instances, ports, hierarchical instantiation, unit expansion, pin aliasing, meta/params/overrides, use statements, and file types (.aelm, .alib, .aproj, .astyle). Triggers on 'module', 'instance', 'port', 'hierarchy', 'sub-module', 'unit', 'pin alias', 'params', 'overrides', 'meta', 'use statement', 'import', 'library', 'file structure', 'モジュール', 'インスタンス', 'ポート', '階層', 'サブモジュール', 'ユニット', 'ピンエイリアス', 'パラメータ', 'メタ', 'use文', or when the user needs to define a circuit module, instantiate parts, or set up file imports."
user-invocable: true
---

# Module Definition & File Structure

Defining aelm modules (the structural unit of a circuit): `module {}` with
`ports {}`, `instances {}`, `connections {}`, hierarchical module instantiation,
unit expansion, pin aliasing, meta/params/overrides, and file-level `use`
imports. This skill is for *module structure and file organization*; it is not
for wiring details (`connections` skill), placement/rotation (`circuit-layout`),
or block diagrams (`block-diagram`).

## When to Use

- User wants to **define a new module** (circuit)
- User wants to **instantiate a part** with parameters
- User wants to **create a hierarchical design** (module-in-module)
- User asks about **ports**, **pin aliasing**, or **unit expansion**
- User wants to **publish a module** with `meta {}` and `params {}`
- User asks about **file types** (.aelm, .alib, .astyle, .aproj)
- User wants to **import parts** from a library (`use` statement)
- User asks about **overrides** (caller-side parameter override)

## Prerequisites

Load the relevant DSL reference sections:

```
get_dsl_reference(topic: "dsl/module+file-structure")
```

---

## Decision Rules

### 1. File types — which extension for what

| Extension | Purpose | Contains |
|---|---|---|
| `.aelm` | Circuit definition | `use`, `part`, `module` definitions |
| `.alib` | Parts library | Collection of `part` definitions (stdlib or custom) |
| `.astyle` | Stylesheet | CSS-like visual customization |
| `.aproj` | Project config | `libraries {}`, `sheets {}`, `routing {}` |

### 2. Module structure — the building blocks

```aelm
# aelm-version: 0.7.4
module ModuleName {
    stereotype: circuit           // circuit (default) | block_diagram | flow_chart
    ports { ... }                 // external interface
    params { ... }                // parameterized values
    meta { ... }                  // published metadata
    nets { ... }                  // named nets (power/ground)
    instances { ... }             // parts and sub-modules
    connections { ... }           // wiring
    timing { ... }                // timing charts
    notes { ... }                 // annotations
    calcs { ... }                 // design calculations
    plots { ... }                 // data plots
    figures { ... }               // decorative shapes
}
```

### 3. `ports {}` — external connection points

```aelm
ports {
    VCC: power inout
    GND: passive inout
    IN: input in
    OUT: output out
}
```

Direction: `in` | `out` | `inout`. Electrical types: `power`, `ground`,
`passive`, `input`, `output`, `open_collector`, `tristate`.

### 4. `instances {}` — creating part and module instances

```aelm
instances {
    R1: Resistor                               // default placement
    R2: Resistor(value: 4.7k)                 // with parameter
    Q1: NPN place: (5, 8)                     // absolute placement
    RE2: Resistor place: Q2.e(0, 4) rot: 90   // pin-relative + rotation
}
```

Instance hints: `place:`, `rot:` (0/90/180/270), `mirror: x|y`,
`lock:` (position lock level), `expand: units` (multi-unit expansion),
`unfold:` (drill-down), `nc: [pin, ...]` (not-connected pins).

### 5. Pin aliasing — meaningful names for generic pins

```aelm
instances {
    J_USB: Connector4 pins: { pin_1: VBUS, pin_2: DM, pin_3: DP, pin_4: GND }
}
connections {
    J_USB.VBUS -> V_5V.pin   // alias works
    J_USB.pin_1 -> V_5V.pin  // canonical also works
}
```

Use for: connectors (always), generic passives with contextual roles,
multi-unit ICs with non-descriptive unit names.

### 6. `meta {}` — module metadata and published parameters

```aelm
module PowerSupply {
    meta {
        description: "Adjustable power supply"
        author: "AlphaElements"
        license: "MIT"
        version: "1.0.0"
        params { cap_value, output_voltage }
    }
    params {
        cap_value: Farad = 100n
        output_voltage: Float = 3.3
    }
}
```

- `meta { params { ... } }` lists which params are override-able (names only)
- Actual defaults live in the top-level `params {}` block
- `E_META_001`: name in `meta.params` with no matching `params` entry

### 7. `overrides {}` — caller-side parameter override

```aelm
instances {
    PS1: PowerSupply place: (0, 0) overrides {
        cap_value: 220n
    }
}
```

- Only published params (via `meta { params {} }`) are accepted
- `E_PARAM_001`: override key not published
- Currently parsed and validated but does not yet affect rendering

### 8. Hierarchical design — modules as instances

```aelm
module Amplifier {
    ports { inp: passive in, out: passive out, vcc: power in }
    instances { Q1: NPN, R_LOAD: Resistor(value: 10k) }
    connections { inp -> Q1.b, R_LOAD.b -> Q1.c, Q1.c -> out }
}

module MainBoard {
    instances {
        AMP1: Amplifier place: (5, 8)
        AMP2: Amplifier place: (15, 8)
    }
    connections {
        AMP1.out -> AMP2.inp
    }
}
```

Constraints: max 3 nesting levels, no circular/self-references.

### 9. `use` statements — importing libraries

```aelm
use "stdlib/parts/passive.alib"
use "stdlib/parts/semiconductor.alib"
use "my-local-lib.alib"
```

Stdlib paths are resolved from the aelm installation. Custom library paths
are configured in `.aproj` via `libraries {}`.

### 10. `expand: units` — multi-unit IC expansion

```aelm
instances {
    U1: OpAmpDual expand: units   // creates U1.A, U1.B
}
connections {
    U1.A.inp -> SIG_A
    U1.B.inp -> SIG_B
}
```

Each unit has its own pin namespace. Use `expand: units` for multi-unit ICs
(dual op-amps, quad gates, etc.).

---

## MCP Tool Mapping

| Task | MCP tool |
|---|---|
| Load module/file-structure DSL syntax | `get_dsl_reference(topic: "dsl/module+file-structure")` |
| Validate module structure | `validate(source)` |
| Analyze module complexity | `analyze_project(source)` |
| Scaffold a new circuit from requirements | `scaffold_circuit(description)` |
| Search for reusable modules | `search_modules(query)` |
| Get module details | `get_module(id)` |
| Instantiate a published module | `instantiate_module(id)` |
| Fork a module for customization | `fork_module(id)` |
| Render the module | `render_svg(source)` / `render_png(source)` |

---

## Common Mistakes

- **Forgetting `# aelm-version:` header** — every `.aelm` file needs
  `# aelm-version: 0.7.4` as the first line (`E_VERSION_001`).
- **Circular module references** — module A instantiating module B which
  instantiates A is rejected. Max nesting depth is 3 levels.
- **Overriding non-published params** — only params listed in
  `meta { params { ... } }` are override-able. Others → `E_PARAM_001`.
- **Missing port direction** — every port needs `in`, `out`, or `inout`.
- **Using `expand: units` on a single-unit part** — only multi-unit parts
  (with `units {}` in their definition) support expansion.
- **Pin aliasing on a part that already has named pins** — aliasing is for
  giving meaningful names to generic pins (`pin_1`, `pin_2`). Using it on
  a part with descriptive pin names adds confusion without value.
- **Confusing module ports with instance pins** — ports are the module's
  external interface; pins are what instances expose. Ports connect to
  pins inside the module via `connections {}`.

## Examples

### Basic module with parameterized parts

```aelm
# aelm-version: 0.7.4
use "stdlib/parts/passive.alib"
use "stdlib/parts/semiconductor.alib"

module VoltageDivider {
    ports {
        VIN: passive in
        VOUT: passive out
        GND: passive inout
    }
    instances {
        R1: Resistor(value: 10k) place: (0, 0)
        R2: Resistor(value: 4.7k) place: (0, 6)
    }
    connections {
        VIN -> R1.a
        R1.b -> R2.a
        R2.a -> VOUT
        R2.b -> GND
    }
}
```

### Hierarchical design with module instantiation

```aelm
# aelm-version: 0.7.4
module MainBoard {
    instances {
        DIV1: VoltageDivider place: (0, 0)
        DIV2: VoltageDivider place: (20, 0)
        R_LINK: Resistor place: (10, 3)
    }
    connections {
        DIV1.VOUT -> R_LINK.a
        R_LINK.b -> DIV2.VIN
    }
}
```
