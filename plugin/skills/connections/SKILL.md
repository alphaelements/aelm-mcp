---
name: connections
description: "Wire instances together in aelm: connections{} block, named nets with net taps (power/ground supply, bind auto-wiring), qualified net scope/mode overrides, via: waypoints, edge_style decorations, and expression-based parameter values. Triggers on 'connect', 'wire', 'net', 'power net', 'ground', 'GND', 'VCC', 'supply', 'bind', 'auto-bind', 'net tap', 'qualified net', 'routing mode', 'via waypoint', 'edge style', 'arrowhead', '接続', '配線', 'ネット', '電源ネット', 'GND', 'バインド', 'ネットタップ', or when the user needs to wire pins, declare named nets, or configure net routing."
user-invocable: true
---

# Connections & Nets

Wiring instances together in aelm: the `connections {}` block for explicit
pin-to-pin wiring, `nets {}` for named nets with net-tap instances
(power/ground supply symbols), `bind` for automatic supply-pin wiring, and
per-net routing overrides in `.aproj`. This skill is for *how to connect
things*; it is not for placing/moving instances (`circuit-layout`), choosing
parts (`part-library`), or styling wires (`style-control`).

## When to Use

- User needs to **wire two pins** together (`connections {}`)
- User wants a **named power or ground net** with flag symbols (`nets {}`)
- User wants to **auto-bind supply pins** without explicit wires (`bind`)
- User needs **routing waypoints** to control wire paths (`via:`)
- User wants to **decorate a wire** (dashed, arrowhead, label) (`[edge_style]`)
- User needs **per-net scope or mode overrides** in `.aproj` (`routing {}`)
- User asks about "qualified nets" or "hierarchical net scope"

## Prerequisites

Before writing any connection DSL, load the DSL ground truth:

```
get_dsl_reference(topic: "dsl/module")
```

For routing overrides, also load:

```
get_dsl_reference(topic: "dsl/file-structure")
```

---

## Decision Rules

### 1. Explicit wire vs. named net vs. bind — pick one per connection

| Situation | Use |
|---|---|
| Signal connection between two specific pins | `connections { A.pin -> B.pin }` |
| Power/ground shared by many instances | `nets { VCC: power { symbol: power_flag } }` + tap instances + `bind` |
| A few supply pins on one IC | `nets {}` + explicit `connections { G1.pin -> U1.gnd }` |
| Many supply pins across many ICs | `nets {}` + `bind` auto-wiring |

### 2. `connections {}` — the basic wiring block

```aelm
connections {
    R1.a -> R2.b                          // pin-to-pin
    Q1.c -> Q2.b                          // between different instances
    VCC -> RC1.a                          // port-to-pin
    Q1.e -> GND                           // pin-to-port
    A.x -> B.y -> C.z                     // chain (A→B and B→C)
}
```

Chains (`A -> B -> C`) expand to individual connections (`A->B`, `B->C`).

### 3. `nets {}` — declare named nets with electrical types

```aelm
nets {
    GND: ground { symbol: gnd_flag }
    VCC: power  { symbol: power_flag }
    CLK: passive                          // no symbol, wire-only net
}
```

| Electrical type | Matches pins of type | Typical use |
|---|---|---|
| `power` | power, passive | VCC, VDD, 3V3, 5V |
| `ground` | ground, passive | GND, AGND, DGND |
| `passive` | passive | General signal nets |

### 4. Net tap instances — place supply symbols on the schematic

```aelm
instances {
    G1: net GND                           place: U1.gnd(2, 0)
    G2: net GND { symbol: gnd_triangle }  place: R1.p2(0, 3)
    V1: net VCC                           place: U1.vcc(0, -3)
}
connections {
    G1.pin -> U1.gnd
    V1.pin -> U1.vin
}
```

Net taps expose a single `pin` pin. Per-tap body supports `symbol:` override
and `label_offset: (dx, dy)`.

### 5. `bind` — automatic supply pin wiring

```aelm
instances {
    G1: net GND bind              place: U1.gnd(2, 0)   // default radius (20 grid)
    G2: net GND bind(radius: 8)   place: U1.gnd(2, 4)   // custom radius
}
```

| Form | Effect |
|---|---|
| `net NAME` | Explicit tap, wire it yourself |
| `net NAME bind` | Auto-bind same-type pins within 20 grid units |
| `net NAME bind(radius: N)` | Auto-bind within N grid units |

Rules:
- Only binds pins with matching `electrical_type` (power↔power/passive, ground↔ground/passive)
- Never overrides an explicit `connections {}` wire
- Two taps on different nets both reaching the same pin → `E_BIND_001` (ambiguous)
- Zero bindings → `W_BIND_EMPTY` (placement mistake)
- Use `bind` for supply nets; keep signal nets on explicit wires

### 6. `via:` — routing waypoints

```aelm
connections {
    R1.a -> R2.b via: (5, 4), (5, 10)
}
```

Coordinate frame depends on context:
- **Module-level** `connections {}`: world grid coordinates
- **Block-local** `connections {}` (inside `block() { ... }`): block-relative

### 7. `[edge_style]` — per-connection decoration

```aelm
connections {
    AMP.out -> SRC.fb [line_style: dashed, arrowhead: triangle, label: "FB"]
    AMP.out -> LOAD.in via: (20, 4) [endcap: dot, line_width: 2]
}
```

| Key | Values |
|---|---|
| `arrowhead` | `triangle`, `open`, `diamond`, `circle`, `none` |
| `arrowtail` | `triangle`, `open`, `diamond`, `circle`, `none` |
| `endcap` | `none`, `dot`, `tick`, `arrow` |
| `line_style` | `solid`, `dashed`, `dotted` |
| `line_width` | number > 0 |
| `label` | string |

Diagnostics: `E_EDG_001` (empty block), `E_EDG_002` (unknown key),
`E_EDG_003` (unknown value), `W_EDG_004` (duplicate key), `E_EDG_005`
(invalid line_width), `W_EDG_006` (style on bundle `==` connection).

### 8. Per-net routing overrides (`.aproj`)

```aproj
project {
    routing {
        power_nets: label
        gnd_nets: label

        net "D0" {
            scope: hierarchical
            mode: label
        }

        net "AMP/CLK" {
            scope: hierarchical
        }
    }
}
```

Two separate axes:
- **`scope:`** (`local` | `hierarchical` | `global`) — net identity / electrical merging
- **`mode:`** (`wire` | `label` | `bus` | `auto`) — rendering style only

Addressing: bare name `"D0"` for unique nets; `/`-scoped path `"AMP/D0"` for hierarchical disambiguation.

---

## MCP Tool Mapping

| Task | MCP tool |
|---|---|
| Load connections DSL syntax | `get_dsl_reference(topic: "dsl/module")` |
| Validate wiring (`DRC-E*`, `E_BIND_*`) | `validate(source)` |
| Analyze net connectivity | `analyze_connectivity(source)` |
| Extract netlist for export | `extract_netlist(source)` |
| Add/remove connections programmatically | `apply_add_connection` / `apply_delete_connection` |
| Render to verify wiring visually | `render_svg(source)` / `render_png(source)` |

---

## Common Mistakes

- **Using `bind` for signal nets** — bind is for supply (power/ground) only.
  Signal nets should use explicit `connections {}` for reviewable data flow.
- **Forgetting the `pin` pin on net taps** — a net tap instance exposes
  `pin`, not the net name. Write `G1.pin -> U1.gnd`, not `G1 -> U1.gnd`.
- **Mixing `via:` coordinate frames** — module-level `via:` uses world
  coordinates; block-local `via:` uses block-relative coordinates. Copying
  between the two without translating causes misrouted wires.
- **Ambiguous bind radius** — two taps on different nets both reaching the
  same pin reports `E_BIND_001`. Narrow the radius or move taps apart.
- **Missing net type for bind** — `bind` only works when the net declares
  an `electrical_type` in `nets {}`. An untyped net never auto-binds.
- **Empty `[edge_style]` block** — `[  ]` is `E_EDG_001`. Omit the block
  entirely for default wire styling.
- **Routing `scope:` vs. `mode:` confusion** — scope controls electrical
  merging; mode controls rendering. They are independent axes.

## Examples

### Power and ground with bind

```aelm
# aelm-version: 0.7.4
module PowerExample {
    nets {
        VCC: power  { symbol: power_flag }
        GND: ground { symbol: gnd_flag }
    }
    instances {
        U1: Regulator3Pin place: (0, 0)
        C1: Capacitor     place: U1.vout(4, 0)
        G1: net GND bind  place: U1.gnd(0, 4)
        V1: net VCC bind  place: U1.vin(0, -3)
    }
    connections {
        U1.vout -> C1.p1
    }
}
```

### Decorated feedback loop

```aelm
connections {
    AMP.out -> LOAD.in
    AMP.out -> FB.in [line_style: dashed, arrowhead: triangle, label: "feedback"]
}
```
