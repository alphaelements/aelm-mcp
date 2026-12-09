---
name: block-diagram
description: "Author system-level block diagrams and flow charts in aelm's DSL (block(), flow_node(), port bundles, drill-down hierarchy) as opposed to electrical schematics. Triggers on 'block diagram', 'system diagram', 'flow chart', 'flowchart', 'architecture diagram', 'drill down', 'port bundle', 'system-level view', 'ブロック図', 'フロー図', 'フローチャート', 'システム構成図', 'アーキテクチャ図', 'ドリルダウン', 'ポートバンドル', or when a design needs to be sketched at a subsystem/interface level before (or instead of) real electrical parts."
user-invocable: true
---

# Block Diagram Design

System-level **block diagrams** and **flow charts** authored in the same
`.aelm` DSL as electrical schematics, sharing the same layout / render / LSP
pipeline. This skill is for subsystem-level sketches, interface stubs, and
process flows — not for wiring real parts (see `circuit-design` /
`circuit-layout` for that) and not for decoration (see `style-control` /
`annotation`).

## When to Use

- User wants a **system architecture** or **block diagram** view: subsystems
  (MCU, power, sensor, cloud service) connected by interfaces, before or
  instead of a full electrical schematic
- User wants a **flow chart** / **state diagram**: a process, decision tree,
  or state machine (power-on sequence, retry logic, error handling)
- User wants to **mix** abstract blocks with real circuit parts in one module
  (e.g. "MCU" as a labelled box next to a real `Resistor` instance)
- User wants to sketch an **interface before implementing it** — a block
  that only publishes ports, with no module defined yet
- User wants **hierarchical drill-down**: a top-level block diagram whose
  boxes expand into their own lower-layer `.aelm` modules
- User wants to group several related signals (I2C, UART, power rail) into
  **one visual line** instead of N parallel wires

Do NOT use this skill for: moving/rotating/wiring real parts (`circuit-layout`),
choosing/creating parts (`part-library`), colors/field labels (`style-control`),
or notes/calc/math/plot/figure decoration (`annotation`).

## Prerequisites

Before writing any block-diagram DSL syntax, load the DSL ground truth — this
skill does not restate DSL syntax:

```
get_dsl_reference(topic: "dsl/block-diagram")
```

The `aelm` MCP server must be connected (verify with any tool call, e.g.
`list_parts`). Block-diagram tools operate on the full `.aelm` source text —
read the current source first if you don't already have it.

---

## Decision Rules

### 1. Schematic vs. block diagram vs. flow chart — pick the `stereotype:`

`stereotype:` is a module-level **render-default hint**. It never changes
parse/IR/layout semantics by itself — it only biases which visual lane and
default shapes the renderer reaches for. Decide which one the user actually
wants before writing anything:

| User's intent | `stereotype:` | Primitive to use |
|---|---|---|
| Real electrical circuit (parts, pins, nets) | `circuit` (default, can be omitted) | `part` instances, `connections {}` |
| Subsystem-level architecture, no wiring detail yet | `block_diagram` | `block()` instances |
| Process / decision / state sequence | `flow_chart` | `flow_node()` instances, `flow {}` |

A single module CAN mix `part`, `block()`, and `flow_node()` instances — the
layout engine places each in its own lane (electrical / block / flow) while
sharing one coordinate system. `stereotype:` only sets the *default* bias; it
does not forbid `connections {}` in a `block_diagram` module or `instances`
of real parts in a `flow_chart` module.

**When in doubt**: if the user cannot yet say which physical part fills a
box, or does not care about pin-level wiring, that box is a `block()`, not a
`part` instance with a placeholder part definition. Do not invent a fake
`part` just to have something to place — use `block(shape:, label:)` and,
if an interface is known, an unimplemented `ports {}` stub instead.

### 2. Blocks: `block()` vs. a real module type-reference

| Situation | DSL shape |
|---|---|
| Concept-only box, no interior, no drill-down | `block(shape:, label:)` (no type reference) |
| Interface known but implementation not yet written | `block(shape:, label:) { ports { ... } }` (interface stub) |
| Implementation exists as another module, want drill-down | `INSTANCE: ModuleName` (type reference — resolves to a real module) |
| Pure visual grouping of already-placed blocks, no real link | `block() { display { ... } }` (convenience-display nesting) |

A `block()` type reference to an existing module is a **real** hierarchical
instance — it gets the "≡" drill-down icon and real electrical connections
live in the child module. `display {}` nesting is purely visual (no
connections drawn between parent and children, no DRC participation) — never
use it to express an actual electrical or interface relationship; that
belongs in a type-referenced child module instead.

### 3. Connecting blocks: individual ports vs. port bundle

| Situation | Use |
|---|---|
| One or two discrete signals between blocks (a reset line, a status flag) | Individual `ports { sig: TYPE in/out }` + plain `connections { A.sig -> B.sig }` |
| A group of related signals that always travel together (I2C `sda`+`scl`, UART `tx`+`rx`+`gnd`, a power rail) | A named `bundle {}` type, `==` connection |
| Block-diagram-level view of a bundle (want ONE thick line, not N wires) | Same bundle, but write the `==` connection inside a `bundles {}` block (not `connections {}`) |
| Electrical-level view of the same bundle (want every signal individually routed/DRC-checked) | Write the `==` connection inside `connections {}` — it expands to one wire per signal |

Rule of thumb: **`connections { A.bus == B.bus }` is the electrical lens,
`bundles { A.bus == B.bus }` is the block-diagram lens.** Both may coexist in
different modules of the same hierarchy — a top block diagram shows one
bundle line, its drill-down child expands the same bundle with `connections`.

### 4. Flow charts: node shapes and edges

- Every `flow_node()` needs a `shape:` from the flow vocabulary (`start`,
  `end`, `process`, `decision`, `io`, `subprocess`, `connector`, `document`,
  `delay`, `manual`) — using a block shape (`rect`, `hexagon`, ...) on a
  `flow_node()` is an error, and vice versa.
- Flow edges live in a dedicated `flow {}` block. `->` inside `flow {}` is
  always a flow edge; `->` inside `connections {}` is always electrical.
  They are never interchangeable.
- Label a specific edge with `->{label}` (e.g. `OK ->{yes} LOAD`) —
  do not try to attach a label to the node itself for a decision branch.
- A flow edge can target a `Block.Item` sub-row (declared via that block's
  `items {}` list) for detailed data-flow diagrams between block internals —
  but only when the left side is a `block()` instance with that item declared.

### 5. Placement is still author-driven — no different from circuits

Block and flow diagrams follow the exact same placement discipline as
electrical schematics (see `circuit-layout` for the full rationale): anchor
one key instance at an absolute `place:`, then position the rest
pin-/instance-relative. Auto-layout is a fallback only. This matters
especially for flow charts with a retry / back-branch edge — place the
target node on a **lower row** (positive `dy`) so the edge does not slice
through intermediate nodes; the router does not compensate for missing
placement hints.

### 6. Drill-down hierarchy — propagation and depth

- Drill-down depth is unlimited (only circular references are rejected).
- An **exposed connector** (`connectors { J1: connector(...) { expose {...} } }`)
  propagates upward through every layer above it **until it is mated**
  (`J1 <=> J2`) — mating terminates propagation at that layer, mirroring the
  physical fact that a plugged-in connector is no longer externally exposed.
  Only type-reference drill-down propagates; `display {}` nesting never does.
- Visual state at a glance: solid border + "≡" = resolved implementation
  reference (drillable); solid border, label only = concept leaf block, no
  drill-down; dashed border + "!" = unresolved reference (type name has no
  matching module yet).

---

## MCP Tool Mapping

| Task | MCP tool | Equivalent CLI |
|---|---|---|
| Load block/flow/bundle DSL syntax before authoring | `get_dsl_reference(topic: "dsl/block-diagram")` | `aelm docs dsl` |
| Validate diagnostics (`E_BD_*`, `E_CN_*`, `E_BUNDLE_*`) | `validate(source)` | `aelm check` |
| Render the diagram for visual inspection | `render_svg(source)` / `render_png(source)` | `aelm export-png` |
| Inspect placed geometry / pin world positions for blocks | `get_layout(source)` (or `aelm layout --json`) | `aelm layout --json` |
| Confirm a bundle expansion produced the expected per-signal nets | `validate(source)` + `render_svg(source)` | `aelm check` + `aelm export-png` |

There is no dedicated MCP tool for "author a block diagram" — block/flow/bundle
authoring is ordinary `.aelm` text editing; verify it the same way as any
other DSL change, by rendering and checking diagnostics.

---

## Common Mistakes

- **Inventing a fake `part` to fill an unknown box** — if the physical
  implementation is not yet decided, use `block(shape:, label:)` instead of
  a placeholder `part` with made-up pins (rule 1).
- **Writing per-signal wires when the user wants one bundle line** — a `==`
  connection inside `connections {}` always expands to N wires; move it into
  a `bundles {}` block to keep it as a single thick line at the
  block-diagram level (rule 3).
- **Using `display {}` to express a real electrical link** — display nesting
  never draws connections and never participates in DRC; a real relationship
  needs a type-referenced child module instead (rule 2).
- **Putting a flow edge in `connections {}` or an electrical wire in
  `flow {}`** — the two `->` operators are scoped by block, not by symbol;
  mixing them is a parse-time semantic error (rule 4).
- **Using a block shape on `flow_node()` or a flow shape on `block()`** —
  raises `E_BD_004`; the two shape vocabularies are validated separately
  (rule 4).
- **Letting auto-layout place a flow chart's back-branch node** — without an
  explicit lower-row `place:`, the retry edge can slice through intermediate
  nodes (rule 5).
- **Forgetting that a mated connector stops propagating upward** — if an
  exposed connector unexpectedly disappears from a parent's boundary after
  adding a `<=>` mate, that is by design, not a bug (rule 6).

## Examples

### Choosing between a block and a real part

User asks: "sketch the system with an MCU, a power supply, and a sensor,
we haven't picked the exact parts yet."

```aelm
module SystemOverview {
    stereotype: block_diagram

    instances {
        MCU:    block(shape: rect,         label: "MCU")
        PWR:    block(shape: rounded_rect, label: "Power Supply")
        SENSOR: block(shape: sensor,       label: "Temp Sensor")
    }
}
```

### Interface stub before implementation exists

```aelm
MCU: block(shape: rect, label: "MCU") {
    ports {
        i2c_bus: I2C out
        vcc:     power in
        gnd:     ground in
    }
}
```

### Bundle as one line at block-diagram level

```aelm
module Top {
    stereotype: block_diagram
    instances {
        MCU:    block(shape: rect,   label: "MCU")    { ports { bus: I2C out } }
        SENSOR: block(shape: sensor, label: "Sensor") { ports { bus: I2C in } }
    }
    bundles {
        MCU.bus == SENSOR.bus   // one thick line, not per-signal wires
    }
}
```

### Flow chart with a correctly placed retry branch

```aelm
module PowerOnFlow {
    stereotype: flow_chart
    instances {
        START:    flow_node(shape: start,   label: "Power On") place: (0, 0)
        SELFTEST: flow_node(shape: process, label: "Self-Test") place: (0, 4)
        OK:       flow_node(shape: decision, label: "Pass?")    place: (0, 8)
        LOGERR:   flow_node(shape: document, label: "Log Error") place: (10, 12)
    }
    flow {
        START -> SELFTEST -> OK
        OK ->{no} LOGERR -> SELFTEST   // back-branch target on a lower row
    }
}
```

### Verify a block-diagram edit actually rendered correctly

```
validate(source)      // confirm no E_BD_*/E_CN_*/E_BUNDLE_* diagnostics
render_svg(source)     // visually confirm blocks/flow/bundle lines as intended
```
