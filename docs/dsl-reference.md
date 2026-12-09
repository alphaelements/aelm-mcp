# AI .aelm DSL Reference

**Last updated**: 2026-03-24
**Japanese version**: [AI-DSL-Reference](AI-DSL-Reference)

---

## §1 Overview

This document is a reference guide for AI (LLM) to write circuit schematics using the `.aelm` DSL.
It covers DSL syntax, stdlib components, placement hints, drafting rules, and typical circuit patterns.

The Aelm DSL is a **declarative** circuit description language — you describe "what to connect" and the layout engine automatically handles placement and routing.

---

## §2 File Structure

Basic structure of a `.aelm` file:

```aelm
// 1. Imports (optional)
use "stdlib/parts/passive.alib"
use "stdlib/parts/semiconductor.alib"

// 2. Part definitions (local or imported)
part PartName {
    pins { ... }
    symbol: symbol_name
}

// 3. Module definitions (circuits)
module ModuleName {
    ports { ... }
    instances { ... }
    connections { ... }
}
```

### File Types

| Extension | Purpose | Description |
|-----------|---------|-------------|
| `.aelm` | Circuit definition | Contains part + module definitions |
| `.alib` | Parts library | Collection of part definitions (stdlib, etc.) |
| `.astyle` | Stylesheet | Layout customization |
| `.aproj` | Project config | Grid settings, routing config, etc. |

### `.aproj` routing {} — Per-Net Scope/Mode Overrides (t113, v0.7.0+)

The project-level `routing {}` block (in a `.aproj` file) accepts repeatable
`net "<name>" { ... }` sub-blocks that override how one specific net is
resolved, alongside its existing flat fields (`mode`, `max_crossings`,
`power_nets`, `gnd_nets`, ...):

```aproj
project {
    name: "my-project"
    routing {
        power_nets: label
        gnd_nets: label

        net "D0" {              // bare net name: applies wherever "D0" appears
            scope: hierarchical  // local | hierarchical | global (default: local)
            mode: label           // wire | label | bus | auto (default: auto)
        }

        net "AMP/CLK" {         // HIERARCHY_SEP-scoped path
            scope: hierarchical  // disambiguates WHICH declaration of "CLK" this targets
        }
    }
}
```

Both `scope:` and `mode:` are optional per `net "<name>" {}` block — omitting
one leaves that axis untouched (its existing DSL-authored value, or the
default). These are two **separate axes** and must not be confused:

- **`scope:`** (`local` | `hierarchical` | `global`) governs **net identity /
  electrical merging** across module and block boundaries — whether two nets
  with the same name in different containers merge into one electrical net.
  `local` (default) keeps every declaration fully isolated; `hierarchical`
  propagates exactly one level up to the immediate parent; `global` merges
  design-wide by bare name regardless of depth.
- **`mode:`** (`wire` | `label` | `bus` | `auto`) governs only **how an
  already-resolved net is drawn** — the same knob `power_nets:`/`gnd_nets:`
  already control for the power/ground net classes, now available per
  individual net.

**The `<name>` addressing convention** — reuses the existing `/`
(`HIERARCHY_SEP`) hierarchy-path convention used throughout the IR, rather
than inventing a second addressing scheme:

- A **bare name** (`"D0"`) applies wherever that exact net name appears.
  Sufficient for `global`-scope declarations and for any uniquely-named
  `local` net.
- A **scoped path** (`"AMP/D0"`) identifies one specific declaration
  point — required for `hierarchical` declarations, since the same leaf name
  may be declared at multiple hierarchy points with different scopes.

User-authored net and instance identifiers may never themselves contain
`/` — the grammar rejects it structurally (`identifier`/`net_name` only
admit `ASCII_ALPHA`/`ASCII_ALPHANUMERIC`/`_`, plus a leading `+`/`-` sigil
for net names) — so a `/`-scoped path in `routing {}` can never collide
with a real user-authored name.

**Block-local `nets {}`**: a `block(...) { ... }` body may declare its own
`nets { ... }` block, exactly like a module's top-level `nets {}`:

```aelm
module Amp {
    stereotype: block_diagram
    instances {
        STAGE: block(shape: none) {
            nets {
                FB: passive          // local to this block by default
            }
            instances {
                R1: Resistor place: (0, 0)
            }
            connections {
                R1.p1 -> FB
            }
        } place: (10, 10)
    }
}
```

A scoped `routing {}` path like `"STAGE/FB"` targets exactly the `FB` net
declared inside block `STAGE` for **both the `scope:` and `mode:` axes**,
leaving a same-named net in a sibling block (or at module level) untouched
(verifiable via `aelm parse --json` for `scope:`, and `aelm layout --json`'s
`routing.wires`/`routing.labels` for `mode:`).

A block-local net has its own electrical namespace: a reference to `FB` from
the same block's `connections { ... }` resolves to `PinRef::Net("FB")` and
goes through the same `NetScope` resolution as a module-top-level net
(`instance_convert.rs::convert_block_instance` threads the block's own
`nets {}` names into connection expansion, and `aelm-drc::net_map` /
`aelm-render::routing::block_local` share one `BareNetResolver` — see its
own doc comment — to qualify a bare `PinRef::Net` reference by its owning
block path before grouping/union-find). Two sibling blocks each declaring a
`local` net named `FB` stay isolated as two separate electrical nets
(verifiable via `aelm analyze connectivity`: each reports its own fan-out,
they do not merge).

The owner-qualified canonical name is user-visible. A local `FB` declared in
block `STAGE` is reported as `STAGE/FB` in `aelm layout --json` under both
`routing.wires[].net_name` and `routing.labels[].net_name`; label-mode canvas
text uses the same string. MCP or WebView operations that take a rendered net
name, including `get_connections_for_net` and delete-connection-by-net, must
therefore receive `STAGE/FB`, not the bare leaf `FB`. Qualification changes
identity, not electrical classification: `STAGE/GND: ground` and
`STAGE/VCC: power` retain ground/power rendering behavior.

`.aproj routing {}` overrides resolve both axes through
that same `BareNetResolver` (`aelm-ir::net_override::apply_net_overrides`),
so a scoped **`mode:`** override (`net "STAGE/FB" { mode: label }`) applies
correctly to exactly the block-local `FB` net, REGARDLESS of whether a
same-named `FB` exists elsewhere in the module — the two resolve to distinct
canonical keys (`"STAGE/FB"` vs the sibling's/module's own key) and never
collide.

**Mode-axis ambiguity guard.** A `mode:` override is only withheld — with a
`W_ROUTING_NET_OVERRIDE_002` warning diagnostic instead (`scope:` on the
same declaration still applies normally) — when the declaration's resolved
canonical key genuinely COLLIDES with another net's own canonical key. This
happens by design for `scope: global` nets, since `Global` scope always
resolves to the bare name regardless of declaration depth: if both `"FB"`
and `"STAGE/FB"` are declared `scope: global`, they both resolve to the
identical key `"FB"` and the guard fires. Two `Local`/`Hierarchical`-scope
nets sharing only a bare leaf name (e.g. a module-level `FB` and a
`STAGE/FB`, both otherwise default-scoped) do NOT collide and never trigger
this guard — see the block-local paragraph above.

**No-match diagnostic.** A `routing {}` declaration whose `path` matches no
`NetDef` anywhere in the module (a typo, or a net that was renamed/removed)
produces a `W_ROUTING_NET_OVERRIDE_001` warning diagnostic — the override is
never silently dropped.

### `.aproj` routing {} — `label_group_auto_detect` (t115, v0.7.0+)

```aproj
project {
    name: "my-project"
    routing {
        label_group_auto_detect: true   // default: false (opt-in)
        bus_min_width: 3                // minimum members per label group
    }
}
```

When enabled, sequentially-named, **same-scope** nets that resolved to net
labels (e.g. `D0`..`D7`, or block-local `AMP/D0`..`AMP/D7`) are consolidated
into a single trunk line with one tap per signal, instead of N separate
floating labels. Each member keeps its own visible net label.

- **Opt-in by design.** Defaults to `false`. It is a **separate** flag from
  `bus_auto_detect` (which governs the unrelated `detect_buses` heuristic);
  setting one does not affect the other.
- **Different scopes never merge.** `AMP/D0..D7` and `FILT/D0..D7` form two
  independent groups, matching the `NetScope` electrical-identity boundary.
- **Power and ground nets are never consolidated**, whether classified by a
  declared `electrical_type` in `nets {}` or by name pattern. Distinct rails
  such as `VCC_1`/`VCC_2`/`VCC_3` therefore keep their individual identity
  labels even with this flag on.
- **Wire-mode nets are unaffected** — only nets that already resolved to
  label rendering are eligible.
- **The `aelm` CLI (`render`/`layout`/`check`/`analyze geometry`) applies
  this field from a discovered `.aproj`**, same as every other
  `routing {}` setting — no separate CLI flag needed.
- **Requires row-aligned (or column-aligned) placement — the default
  force-directed layout usually does NOT qualify.** A candidate group is
  only consolidated if its members' pins are all of (a) within a bounded
  bounding-box spread, (b) fall into a small, fixed number of distinct
  rows along the axis perpendicular to the trunk (e.g. a 2-row bus, not a
  ring/star radiating outward from a component), and (c) spread far enough
  along the trunk axis to be worth a shared trunk at all — a group whose
  columns sit no further apart than its own rows already are gains nothing
  from consolidation (the trunk plus its taps would add more ink than the
  individual labels they replace), so it is rejected with its own distinct
  diagnostic. The default layout
  engine has no notion of "these nets belong to one bus group", so it
  commonly scatters same-pattern nets around a component in a
  radially-symmetric shape that fails this check — give the group's
  instances explicit `place:` coordinates laid out as parallel rows/columns
  if you want it to actually consolidate. A group that fails this check is
  never silently dropped: it produces a `Warning`-severity routing
  diagnostic naming the group and the measured value vs. the limit it
  exceeded, and its members keep rendering as ordinary individual labels.
- **Known limitation (t115): the synthesized trunk/tap geometry is
  obstacle-blind.** The trunk and tap lines are straight lines derived
  purely from member pin coordinates — they do not route around component
  bodies or other wires the way every other wire in the pipeline does. On
  a dense layout this can visually overlap a part or another wire.
  Post-routing validation catches this as a *warning* diagnostic, not a
  hard error, so review the diagnostics after every render with this flag
  enabled — a clean-looking render is not automatically guaranteed.
- **The trunk renders dashed, distinguishing it from a genuine
  `mode: bus` net.** A label group's trunk bundles several electrically
  DISTINCT member nets (e.g. `D0`..`D7`) into one visual line purely for
  compact drawing — it is never one real connected net. To avoid reading
  as a short circuit, the trunk (and its tap segments) render with a
  dashed stroke, and tap/trunk intersections never receive a junction dot
  (a filled dot would falsely assert the members are electrically joined).
  A real `mode: bus` net is unaffected and still renders as a solid line.

### `.aproj` routing {} — `router_profile` (t130.4/t148/t325.2, v0.7.0+)

```aproj
project {
    name: "my-project"
    routing {
        router_profile: sequential_astar   // default
        // router_profile: directional_sequential_astar   // alternative implemented backend
        // router_profile: partitioned_parallel            // alternative implemented backend
        // router_profile: negotiated_astar                // alternative implemented backend
        // router_profile: wavefront_negotiated             // alternative implemented backend
    }
}
```

Selects which router backend algorithm routes this project's nets.

- **Default: `sequential_astar`** — the current production router
  (sequential per-net A* with deferred retry and bounded rip-up). Every
  `.aproj` without an explicit `router_profile:` key routes exactly as
  before this field existed.
- **Six registered tokens, five implemented.** `sequential_astar`,
  `directional_sequential_astar` (t148 — directional A* with staged margin
  expansion, pin-granular foreign-tip exemption, and
  `SearchKey{point, incoming_direction}` keying), `partitioned_parallel`
  (t325.2 — bulk-synchronous-parallel routing: non-overlapping net groups,
  by margin-expanded pin-bounding-box overlap, are routed concurrently via
  `rayon`, each against its own private obstacle-map clone; overlapping
  groups — the common case on a densely congested layout — fall back to the
  same sequential passes structure against one shared map),
  `negotiated_astar` (t325.3 — `PathFinder`/`McMurchie` & Ebeling 1995 style
  negotiated-congestion A*: soft-cost present/history penalties on congested
  grid resources, iterative rip-up/reroute until every net converges to a
  congestion-free route or the iteration cap is reached), and
  `wavefront_negotiated` (t325.4 — synchronous multi-source wavefront
  growth: every net's own pins expand a BFS frontier together in bounded
  supersteps, with deterministic union-find same-net merging and stable-NetId
  cross-net arbitration; any net that does not converge within the superstep
  budget falls back to the same sequential A* pipeline `sequential_astar`
  itself uses, so its worst case is never worse than `sequential_astar`) all
  have real backends. `dijkstra_oracle` is the one remaining reserved name
  for a future/in-progress backend — it parses successfully (this is a
  stable DSL surface) but routing a project that selects it fails with a
  configuration error (no silent fallback to `sequential_astar`).
- **Unrecognized value is diagnosed, not silently ignored.** A typo'd
  `router_profile` value (anything other than the six tokens above) emits a
  `Warning` diagnostic and keeps the default (`sequential_astar`) —
  it does not fail the parse.
- **Router-selection telemetry** (which profile actually ran, its tuning
  revision, and how it terminated) is reported in `aelm layout --json`'s
  `routing.router_telemetry` field, so a caller can confirm which backend
  produced a given result.

### Routing Partial-Failure Behavior (t286)

Routing can fail for individual nets (e.g. two components placed too close
together for the router to find a clear path) without failing the whole
render. This applies to `render_svg`/`render_png` and to the equivalent CLI
paths (`aelm pipeline --stages render`, `aelm render`, `aelm export-svg`,
`aelm layout`).

- **Only the failing nets are affected — everything else still renders.**
  A module with 50 nets where 1 net cannot be routed still produces a
  complete drawing: the 49 successfully-routed nets render normally, and
  the 1 failing net is drawn as a **dashed red line** directly between its
  two endpoints (`stroke="rgb(255,68,68)"`,
  `stroke-dasharray="1,0.6"` in the emitted SVG) instead of being silently
  dropped or replaced with a routed wire. This is a straight-line
  best-effort visual placeholder, not a routed path — it exists so a
  failure is never invisible in the rendered image.
- **The JSON envelope reports `success: false` with an `E-RTE-001`
  diagnostic per failing net**, e.g.:
  ```json
  {
    "success": false,
    "data": { "render": { "format": "svg", "image_base64": "...", "width_px": ..., "height_px": ... } },
    "diagnostics": [
      {
        "code": "E-RTE-001",
        "severity": "error",
        "message": "routing failed: failed to route net 'net_U1_p2_C7_p1' between U1 and C7 (congestion: 0%); hint: ..."
      }
    ]
  }
  ```
  Despite `success: false`, `data.render.image_base64` is still populated
  with the full image (including the dashed-red-line highlight described
  above) — a partial routing failure never suppresses the render output.
  `aelm pipeline --stages render ... --json` (and the CLI subcommands that
  wrap it) exit with a non-zero status in this case, but still write the
  complete JSON envelope to stdout before exiting.
- **`render_svg`/`render_png` forward the `E-RTE-001` diagnostic text
  (t294).** The MCP layer's `AelmCli::run_json` helper recovers the JSON
  envelope from stdout even when the underlying CLI process exits non-zero
  (it treats a non-empty stdout on a non-zero exit as data to parse, not a
  hard error) — so a partial routing failure never surfaces to an AI agent
  as an opaque `isError` MCP result. `render_svg`/`render_png` extract
  `data.render.image_base64` from that recovered envelope and return it as
  image content as before; in addition, when the envelope reports
  `success: false` with a non-empty `diagnostics` array, they append one
  extra `Content::text` block after the image listing each diagnostic's
  code/severity/message (e.g. the `E-RTE-001` message naming the failed
  net's endpoints). `CallToolResult.isError` stays `false` in this case —
  the tool call itself succeeded and the image is still returned; the
  diagnostics text is a warning surfaced inside a successful result, not a
  tool-call failure. An AI agent using `render_svg` can also still detect a
  partial failure by reading the returned SVG's own markup (the
  `Content::text` copy of the SVG) for a `stroke-dasharray`/`rgb(255,68,68)`
  segment, but no longer needs to — the `E-RTE-001` message itself is now
  directly present in the tool result. `render_batch`/`preview_style` share
  the same underlying `pipeline --stages render` call and, as of t296,
  forward `success`/`diagnostics` the same way: their shared `render_one`
  helper in `src/tools/advanced.rs` now returns the envelope's diagnostics
  text alongside the SVG (instead of discarding it down to a bare
  `Result<String, String>`). `render_batch` appends one `circuit {i}: ...`
  diagnostics block per affected item in the batch; `preview_style` appends
  a `baseline (<theme>): ...` / `variant (<theme>): ...` block per affected
  variant. Both keep `isError: false` for a partial routing failure, same
  as `render_svg`/`render_png`.

### use Statements (Imports)

```aelm
use "stdlib/parts/passive.alib"          // Import from stdlib
use "my_parts/custom_transistor.alib"    // Project-relative path
```

You can also define `part` directly in the file without `use` statements.

### String Literals and Escape Sequences

Every double-quoted string literal in a `.aelm` / `.alib` file (labels, notes,
metadata, `display`, ...) decodes these escape sequences. Import paths in
`use "..."` and string values inside `style { ... }` blocks are not decoded.

| Written | Decoded to |
|---|---|
| `\n` | line feed (newline) |
| `\\` | one backslash |
| `\"` | one double quote (does not end the literal) |

```aelm
label: "Line1\nLine2"          // two lines
label: "say \"hi\""            // say "hi"
label: "C:\\dir"               // C:\dir
```

- Decoding is a single left-to-right pass: `"\\n"` is a backslash followed by
  `n`, not a newline.
- Any other escape (`\t`, `\u`, `\q`, ...) outside a math fence is an
  error diagnostic (`E_STR_001`) pointing at the backslash, listing the
  supported escapes. Write `\\` to get a literal backslash.
- Balanced `$...$` math fences are exempt: backslashes inside them are kept
  verbatim, so LaTeX is written with a single backslash
  (`note "$\frac{a}{b} \nu$"`; `\nu` stays a Greek letter, not a newline).
  Only text outside the fences is decoded (`"x\n$\omega$"`). A lone `$` with no
  closing partner does not open a fence.
- A literal that ends in a lone backslash before the closing quote
  (`"abc\"`) is reported as an unterminated string literal.
- Literals cannot span lines; use `\n` for a line break.

---

## §3 Part Definition

```aelm
part PartName {
    params {                          // Optional: parameter definitions
        value: Ohm = 10k
    }
    pins {                            // Required: pin definitions
        pin_name: electrical_type @number
    }
    symbol: built_in_symbol_name      // Required: symbol reference
    footprints { ... }                // Optional: for .alib
    metadata { ... }                  // Optional: for .alib
    units { ... }                     // Optional: multi-unit parts
}
```

### Symbols Are Shared Across Parts

The `symbol:` field is a reference into a shared symbol catalog (`SymbolRef { template_name, params }`), not a private drawing owned by one part. Many parts point at the same `(template, params)` pair — for example, `LM358` and `Timer555` in `stdlib/parts/ic.alib` both declare `symbol: ic(left: 4, right: 4)`, sharing one rectangular-body template distinguished only by pin lists and `metadata`. Before creating a new custom symbol, check whether an existing template + params combination already fits your pin count and package shape (use `list_symbols()`).

### `ic`/`connector` `spacing` Parameter (t306)

Both parametric templates accept an optional `spacing: N` parameter (integer, `N >= 1`, default `1`) that sets the number of grid units between consecutive pins on the same side:

```aelm
symbol: ic(left: 4, right: 4, spacing: 2)        // 4-pin IC, 2-grid-unit pin pitch
symbol: connector(count: 4, spacing: 2)          // 4-pin connector, 2-grid-unit pitch
symbol: ic(left: 4, right: 4, top: 2, bottom: 2, spacing: 2)  // 4-side IC, all sides
symbol: ic(pins: 14, spacing: 2)                 // auto-assign mode also accepts spacing
```

`spacing` is resolved once, at symbol-template-construction time — the body rectangle auto-expands to fit the wider pin spread, and every downstream consumer (layout, render, routing, DRC, hit-test, the WASM bridge) reads the already-spacing-adjusted pin coordinates with no further changes needed. Because the value is an integer, every pin stays on-grid; `spacing: 0` is rejected with `E_SYM_011`.

**Not yet supported**: `spacing` on a part that also declares `units { ... }` (multi-unit parts, e.g. LM358-style split packages) is ignored with a `W_PIN_002` warning — per-unit spacing is deferred to a future task. `connector_housing` has no `SymbolPin`s and does not accept `spacing`.

### units Block (Multi-Unit Parts)

Splits a single physical package into multiple symbols (units). Used for parts such as the LM358 dual op-amp.

```aelm
units {
    Suffix {                          // Identifier (A, B, ...)
        pins: {                       // Explicit symbol-pin -> part-pin map
            symbol_pin_1: part_pin_1
            symbol_pin_2: part_pin_2
        }
        symbol: built_in_symbol_name
    }
}
```

The binding order must mirror the symbol template's own pin order. An instance `U1: Part` is drawn as `U1A`, `U1B`, .... Every part pin must belong to exactly one unit; mapping the same part pin under multiple units is rejected with `E-UNITS-DUPLICATE-PIN-ASSIGNMENT`. Shared rails (VCC/GND) are expressed via a dedicated power-block unit (#138).

The legacy `pins: [p1, p2, ...]` array form is still accepted for backward compatibility but emits a `W-UNITS-LEGACY` warning. Prefer the mapping form above for new code.

### electrical_type

| Type | Meaning | Example Usage |
|------|---------|---------------|
| `input` | Input pin | Transistor B (base), op-amp IN |
| `output` | Output pin | Transistor C (collector), op-amp OUT |
| `passive` | Passive pin | Resistor/capacitor terminals, transistor E |
| `power` | Power pin | VCC, GND, op-amp power pins |

### Built-in Symbols

| Symbol Name | Component Type | Pins | Description |
|------------|---------------|------|-------------|
| `resistor` | Resistor etc. | 2 | Generic 2-terminal symbol (zigzag) |
| `capacitor` | Capacitor | 2 | Parallel lines symbol |
| `inductor` | Inductor | 2 | Coil symbol |
| `diode` | Diode | 2 | Triangle + line symbol |
| `led` | LED | 2 | Diode + arrows |
| `zener` | Zener | 2 | Diode + Z-line |
| `transistor_npn` | NPN | 3 | BJT NPN symbol |
| `transistor_pnp` | PNP | 3 | BJT PNP symbol |
| `transistor_nmos` | NMOS | 3 | N-ch MOSFET symbol |
| `transistor_pmos` | PMOS | 3 | P-ch MOSFET symbol |
| `op_amp` | Op-amp | 5 | Triangle (INP/INM/OUT/VCC/VEE) |
| `op_amp_signal` | Op-amp (signal-only) | 3 | Triangle without supply stubs. For `units{}` split (#138) |
| `op_amp_power` | Op-amp power block | 2 | Rectangle, VCC top / VEE bottom. For `units{}` split (#138) |
| `crystal` | Crystal | 2 | Crystal symbol |

### fields Block (Field Display Control)

Controls which pieces of information about an instance are drawn on the
schematic — designator, value, part type name, MPN, custom metadata keys —
and where/how each is drawn. Declared once at the part level as the library
default, and optionally overridden per-instance (§4 `instances {}`).

```aelm
part TK15A20D {
    pins { drain: passive @1  gate: passive @2  source: passive @3 }
    symbol: transistor_nmos_enh
    metadata {
        mpn: "TK15A20D"
        manufacturer: "Toshiba"
        rating: "200V/15A"            // custom field (free-form key)
    }
    fields {
        designator: { visible: true, offset: (3, -1), anchor: left_bottom }
        value:      { visible: false }
        type_name:  { visible: true, offset: (3, 1), anchor: left_top, font_size: 1.5 }
        mpn:        { visible: true, offset: (3, 2), anchor: left_top }
        rating:     { visible: true, offset: (3, 3), anchor: left_top, font_size: 1.2 }
    }
}
```

#### Standard fields

Every instance implicitly has these fields; no declaration is needed to
reference them in a `fields {}` block:

| Field ID | Source | Default visibility | Description |
|----------|--------|---------------------|--------------|
| `designator` | instance name (net-tap: bound net name) | visible | R1, U1, GND, ... |
| `value` | `value` param, or first param | visible, **except when the part's `symbol:` template is `ic`** (hidden by default) | 10k, 100n, ... |
| `type_name` | part/instance type name | hidden | Resistor, TK15A20D, ... |
| `footprint` | `footprints { default: ... }` | hidden | 0603, SOT-23, ... |
| `mpn` | `metadata { mpn: ... }` | hidden | Manufacturer part number |
| `manufacturer` | `metadata { manufacturer: ... }` | hidden | Manufacturer name |
| `datasheet` | `metadata { datasheet: ... }` | hidden | Datasheet URL |
| `description` | `metadata { description: ... }` | hidden | Part description |

Any other key in `metadata { ... }` (e.g. `rating` above) is automatically
available as a **custom field**, hidden by default until declared visible in
a `fields {}` block. `params {}` values other than `value` are likewise
referenceable by name.

#### Field properties

| Property | Type | Default | Description |
|----------|------|---------|--------------|
| `visible` | bool | field-dependent (table above) | Show/hide this field |
| `offset` | `(dx, dy)` | auto-placed | Grid-unit offset from the symbol origin (symbol-local, follows mirror/rotate) |
| `anchor` | enum | `middle` | Text anchor — 9-way shorthand (below) or a horizontal-only value (`left`/`middle`/`right`) |
| `v_anchor` | enum | `middle` | Vertical text anchor override: `top` / `middle` / `baseline` / `bottom` (use together with a horizontal-only `anchor`) |
| `font_size` | number (mm) | stylesheet default (1.27mm) | Font size |
| `font_weight` | `normal` \| `bold` | `normal` | Font weight |
| `rotation` | number (deg) | 0 | Text rotation |
| `color` | hex color | stylesheet `font_color` | Text color |
| `format` | string | none | `${field_id}` template (below) |

`anchor` accepts the 9-way shorthand `left_top` / `middle_top` / `right_top`
/ `left` / `middle` / `right` / `left_bottom` / `middle_bottom` /
`right_bottom`, which sets both the horizontal and vertical anchor in one
token. For a `baseline` vertical anchor (not expressible via the shorthand),
combine a horizontal-only `anchor` with an explicit `v_anchor: baseline`.

#### Format strings

`format` composes multiple fields' raw values into one displayed field.
Expansion is exactly one level deep (a referenced field's own `format`, if
any, is never consulted, so no cycle is possible); an empty referenced value
omits its placeholder, and an unresolvable field ID emits a `W_FIELD_001`
warning and expands to an empty string.

```aelm
fields {
    detail: { visible: true, format: "${manufacturer} ${mpn} (${rating})",
              offset: (3, 3), anchor: left_top }
}
```

A field ID that only exists via `format` (no standard/param/metadata value
source of its own) is a **virtual field** — display-only, excluded from
`extract_bom` output.

#### Instance-level overrides

`instances { ... }` accepts the same `fields {}` block as an inline hint,
overriding the part's own defaults per-property (unspecified properties
still inherit from the part-level declaration, which in turn inherits from
the builtin defaults above):

```aelm
instances {
    QA: TK15A20D place: (40, 40) fields {
        type_name: { visible: true }
        rating: { visible: true, offset: (5, 2) }
    }
}
```

Cascade order (highest priority first): instance `fields {}` → part
`fields {}` → builtin default.

#### Placing a field label out of the way (`suggest_field_placement`)

A field label that lands on a wire, a pin stub, a symbol body, or another
label does not move itself — auto-placement (`offset` omitted) stacks fields
below the designator without looking at what is already drawn there. Rather
than guessing offsets and re-rendering, ask for candidates:

`suggest_field_placement(source, instance, field, candidates?)` returns a
ranked list, best first (fewest conflicts, then nearest to the label's
current position):

```json
{
  "current_offset": [5.0, -0.5],
  "current_conflicts": [
    { "check_id": "text-interference", "owner_id": "text:GATE_BP2" },
    { "check_id": "line-interference", "owner_id": "line" }
  ],
  "candidates": [
    { "offset": [5.0, 0.5], "anchor": "left", "conflict_count": 0,
      "conflicts": [], "distance_from_baseline": 1.0 }
  ],
  "outcome": "25 offsets evaluated; best candidate is collision-free (baseline had 5 conflict(s))"
}
```

- `offset` is in **grid units**, symbol-local — the same unit `fields {}`'s
  own `offset` uses, so it can be passed straight to `set_field_display`'s
  `props.offset` (or `aelm fields set --offset X,Y`) with no conversion.
- `candidates` (default 3) controls **how many results come back**, not how
  hard the search works: the search range is fixed, so raising it costs
  nothing.
- `anchor` is reported, not searched. Changing a field's anchor is a
  separate decision — set it explicitly via `props.anchor`.
- The tool never writes the source. Nothing is applied until you call
  `set_field_display` with a chosen offset.
- When no placement is collision-free (a label boxed in by dense
  surroundings), `candidates` still comes back non-empty with each entry's
  residual `conflicts` listed, and `outcome` says so — it is never an
  unexplained empty array.

For the "just put it somewhere that works" shortcut, pass
`auto_avoid_collision: true` to `set_field_display`. It defaults to
`false`; when `true`, `props.offset` becomes the search's starting point and
the best candidate is written back instead of the given value. CLI
equivalents: `aelm fields suggest <file> <instance> <field> [--candidates N]`
and `aelm fields set ... --auto-avoid-collision`.

#### `fields {}` vs `notes {}`

Use `fields {}` for structured part metadata that should cascade from the
part definition and appear in `extract_bom` (MPN, rating, custom
manufacturer data). Use `notes {}` for free-text annotations that are not
part data (design rationale, TODOs) — `notes {}` is never included in BOM
output and has no part-level cascade.

---

## §4 Module Definition

```aelm
module ModuleName {
    ports {
        port_name: electrical_type direction
    }
    instances {
        InstanceName: PartType(param: value) place: (...) rot: N
    }
    connections {
        Instance1.pin -> Instance2.pin
    }
}
```

### ports Block

Define external connection points of the module.

```aelm
ports {
    VCC: power inout      // Power port
    GND: passive inout    // Ground port
    IN: input in          // Input port
    OUT: output out       // Output port
}
```

direction: `in` | `out` | `inout`

### instances Block

Create instances of parts.

```aelm
instances {
    R1: Resistor                           // Default placement
    R2: Resistor(value: 4.7k)             // With parameter
    Q1: NPN place: (5, 8)                 // Absolute placement
    RE2: Resistor place: Q2.e(0, 4) rot: 90  // Pin-relative + rotation
}
```

### Pin Aliasing (per-instance pin rename)

Give generic pin names meaningful aliases at the instance level.
Both the alias and the canonical name work in `connections {}`, DRC, and rendered labels.

```aelm
instances {
    // Syntax: pins: { canonical_name: alias, ... }
    J_USB: Connector4 pins: { pin_1: VBUS, pin_2: DM, pin_3: DP, pin_4: GND }
}
connections {
    J_USB.VBUS -> V_5V.pin     // alias works
    J_USB.pin_1 -> V_5V.pin   // canonical also works (same pin)
}
```

Use pin aliasing for:
- **Connectors** (always — `pin_1` is meaningless without context)
- **Generic passives** when the circuit context gives them a role
- **Multi-unit ICs** where unit names aren't descriptive enough

### meta Block (Module Metadata + Published Parameters)

Declares publish-facing metadata and which of the module's own `params {}`
entries a caller may override via `overrides { ... }` on an instance.

```aelm
module PowerSupply {
    meta {
        description: "Adjustable power supply"
        author: "AlphaElements"
        license: "MIT"
        version: "1.0.0"
        params { cap_value, output_voltage }   // names only — no values here
    }
    params {
        cap_value: Farad = 100n        // default value lives here
        output_voltage: Float = 3.3
        internal_gain: Float = 2.0     // not published — cannot be overridden
    }
    instances {
        C1: Capacitor(capacitance: cap_value)   // plain identifier reference, no $ prefix
    }
}
```

- `description` / `author` / `license` / `version` are plain strings.
- `params { name, name, ... }` inside `meta {}` is a **declaration only** —
  it lists which names are override-able. The actual default value always
  lives in the module's own top-level `params {}` block (unchanged syntax).
- A name listed in `meta { params { ... } }` that has no matching
  `params { name: ... }` entry is `E_META_001` at build time.
- `meta {}` is optional. `aelm lib validate --strict` requires it on every
  module in a published `.alib` (finding code `L009`).

When `aelm lib fork` / MCP `fork_module` copies a published module into an
editable local library, it adds immutable origin metadata:

```aelm
meta {
    forked_from {
        id: "@aelm/modules/rp2350-reference"
        version: "1.0.0"
        commit: "fe55f7833a4914462cb3defbd7bcb645c2e82e48"
        forked_at: "2026-08-14"
    }
}
```

All four fields are required (`E_META_002` if one is missing). Treat
`forked_from` as provenance: edit the fork's circuit contents and normal
metadata, but keep the origin values intact so `aelm lib fork-diff` can locate
the upstream module.

### Instance `overrides { ... }` (Caller-Side Parameter Override)

Overrides one or more of a module's *published* parameters from the calling
instance, without touching the module's own source.

```aelm
instances {
    PS1: PowerSupply place: (0, 0) overrides {
        cap_value: 220n
    }
}
```

- `overrides { ... }` is a peer of the usual instance hints (`place:`,
  `rot:`, `lock:`) — same authoring position, right before an optional
  per-unit override block.
- Only keys published via the target module's `meta { params { ... } }` are
  accepted; any other key is `E_PARAM_001`.
- Override values reuse the same expression grammar as `instances { ... (key:
  value) }` — parameter references are resolved against the *calling*
  module's own `params {}`, same as any other instance parameter value.
- If an override value is a part/module type name and it resolves to a
  different pin-name set than the parameter's default, a `W_PARAM_001`
  warning is raised (not an error — intentional pin-incompatible swaps are
  still allowed).
- Parameter references (bare identifiers) only resolve inside
  `instances {}` parameter values, `overrides {}` values, `calcs {}`
  formulas, and `params {}` default expressions. Everywhere else — net
  names, pin names, port names, `meta {}` field values — an identifier is
  always a literal, never a parameter reference.

**Current limitation**: `overrides {}` is parsed, validated, and stored on
the instance, but does not yet reach rendering/layout/DRC output — a module
type instantiated with different `overrides {}` values currently produces
identical schematic output. Per-instance override reevaluation (drill-down
rendering that actually reflects the overridden value) is tracked as a
follow-up task. Only the parse/validate contract above (grammar,
`E_PARAM_001`, `E_META_001`, `W_PARAM_001`) is currently guaranteed.

### connections Block

Define connections between pins.

```aelm
connections {
    R1.a -> R2.b              // Basic connection
    Q1.c -> Q2.b              // Between different instances
    VCC -> RC1.a              // Connection to port
    Q1.e -> GND               // Connection to ground
}
```

#### `via:` — explicit routing waypoints

Append `via: (x, y), (x, y), ...` to a connection to force the router
through specific grid points instead of the shortest auto-route:

```aelm
connections {
    R1.a -> R2.b via: (5, 4), (5, 10)
}
```

**Coordinate frame depends on which `connections {}` block the line is
in** (t73.5, BD-Layout §14.0.2):

| `connections {}` location | `via:` frame |
|---|---|
| Module-level (top-level `module M { connections { ... } }`) | MODULE (world) grid coordinates — the same frame as top-level `place:` |
| Inside a `block(shape: none) { connections { ... } }` body (§5.6/§5.7) | BLOCK-LOCAL grid coordinates, relative to the owning block's origin — the same frame as that block's own child `place:` values |

Moving a block that owns local wiring moves its `connections {}`
`via:` waypoints along with it automatically, because they are
interpreted relative to the block's origin, not fixed in world space.
A `via:` waypoint copied between the two frames without translating it
first (subtract/add the block's origin) will route to the wrong
on-canvas position — see `aelm-mcp`'s `decoupling_cluster`
`DecouplingRail`/`RoutedConnection` doc comments for a concrete example
of the two frames that must not be mixed.

#### `[...]` — per-connection `edge_style` (presentation only)

Append a trailing `[key: value, ...]` block to a connection to change how
that one connection is **drawn**. The block follows `via:` and precedes
`note:`. It never changes connectivity: the netlist, DRC results and
routing topology are identical with or without it, and editing only the
block does not trigger a re-route.

```aelm
connections {
    SRC.out -> AMP.in
    AMP.out -> SRC.fb [line_style: dashed, arrowhead: triangle, label: "FB"]
    AMP.out -> LOAD.in via: (20, 4) [endcap: dot, line_width: 2] note: "main path"
}
```

| Key | Values | Effect |
|---|---|---|
| `arrowhead` | `triangle`, `open`, `diamond`, `circle`, `none` | Marker at the end (`to`) of the connection |
| `arrowtail` | `triangle`, `open`, `diamond`, `circle`, `none` | Marker at the start (`from`) of the connection |
| `endcap` | `none`, `dot`, `tick`, `arrow` | Cap drawn at the end of the wire (`dot` draws a filled circle) |
| `line_style` | `solid`, `dashed`, `dotted` | Stroke pattern; every segment of a bent route is patterned |
| `line_width` | number `> 0` (e.g. `0.5`, `2`) | Stroke width of that connection |
| `label` | string (`"\n"` for multiple lines) | Text placed near the route; `""` draws nothing |

Rules:

- The same six keys are accepted by the `[...]` block at the end of a
  `flow {}` edge. A connection without a block renders byte-for-byte as before.
- A chain (`A.x -> B.y -> C.z [line_style: dashed]`) applies the block to
  every connection the chain expands to.
- Every mistake is a diagnostic with `line:column` and a fix hint; the block
  is then ignored and the connection is drawn as a plain wire:

| Code | Severity | Cause |
|---|---|---|
| `E_EDG_001` | error | Empty block `[]` |
| `E_EDG_002` | error | Unknown key (e.g. `colour`); the hint lists the valid keys |
| `E_EDG_003` | error | Unknown value for a known key (e.g. `line_style: wavy`); the hint lists the valid values |
| `W_EDG_004` | warning | Key given twice; the message states that the last one wins |
| `E_EDG_005` | error | `line_width` is zero or negative |
| `W_EDG_006` | warning | Style block on a `==` bundle connection; bundle wires use a fixed style, so the block has no effect |

The CLI (`aelm check`, `aelm render`), the WASM/VS Code extension, the LSP and
the MCP tools (`validate`, `render_svg`, `render_png`) all go through the same
parser and renderer, so they report the same diagnostics and draw the same
connection.

### nets Block (Named Nets & Net Taps)

Declare a named net once and reuse it across many instances instead of
wiring every pin pairwise in `connections {}`. Every net has an
`electrical_type` (`power`, `ground`, `passive`, ...) and, optionally, a
fixed rendering symbol.

```aelm
module M {
    nets {
        GND: ground { symbol: gnd_flag }
        VCC: power { symbol: power_flag }
    }
    instances {
        U1: Regulator3Pin place: (0, 0)
        G1: net GND place: U1.gnd(2, 0)     // explicit tap instance
    }
    connections {
        G1.pin -> U1.gnd
        U1.vin -> VCC
    }
}
```

A net-tap instance (`<id>: net <NetName> ... place: ...`) draws a flag glyph
(ground symbol, power symbol, etc.) at a specific grid position and exposes
a single `pin` pin that participates in `connections {}` like any other
instance pin. Multiple taps on the same net share one label.

#### Per-tap body: `{ symbol: ..., label_offset: ... }`

A net tap accepts an optional `{ ... }` body between the net name and
`place:`/`bind` for per-instance overrides:

```aelm
module M {
    nets {
        GND: ground { symbol: gnd_flag }   // net-level default symbol
    }
    instances {
        R1: Resistor place: (0, 0)
        R2: Resistor place: (10, 0)
        G1: net GND                          place: R1.p2(0, 3)   // inherits gnd_flag
        G2: net GND { symbol: gnd_triangle }  place: R2.p2(0, 3)   // per-tap override
        G3: net GND { label_offset: (1, -2) } place: R2.p2(4, 3)   // move the net label
    }
}
```

| Body entry | Meaning |
|------------|---------|
| `symbol: <template>` | Overrides the net's default glyph for this tap only (e.g. mix `gnd_flag` and `gnd_triangle` on the same `GND` net) |
| `label_offset: (dx, dy)` | Moves this tap's net-name label by `(dx, dy)` grid units from its default position |

#### `bind` — implicit supply auto-bind (v0.6.0+)

Add the `bind` keyword to a net tap to skip writing an explicit
`connections {}` entry for every nearby supply pin. At `check`/`fmt`/render
time, the toolchain searches for same-net-type pins within the tap's search
radius and synthesizes the wire automatically:

```aelm
module M {
    nets {
        GND: ground { symbol: gnd_flag }
    }
    instances {
        U1: Regulator3Pin place: (0, 0)
        G1: net GND bind              place: U1.gnd(2, 0)   // default radius (20 grid units)
        G2: net GND bind(radius: 8)   place: U1.gnd(2, 4)    // explicit radius
    }
}
```

Syntax forms:

| Form | Meaning |
|------|---------|
| `net NAME` | Explicit tap — no auto-bind, wire it yourself in `connections {}` |
| `net NAME bind` | Auto-bind every same-net-type pin within the default search radius (20 grid units) |
| `net NAME bind(radius: N)` | Auto-bind within a custom radius `N` (grid units) |

Semantics:

- **Compatibility**: a pin only binds to a net if its `electrical_type`
  matches — `power`-typed nets accept `power` and `passive` pins,
  `ground`-typed nets accept `ground` and `passive` pins. Untyped nets never
  auto-bind (the net must declare `electrical_type` in `nets {}`).
- **Resolve-at-save, not live**: bind is resolved when the file is checked,
  formatted, or rendered — never silently re-resolved on every viewport
  tick. `aelm fmt` persists the synthesized wires into `connections {}` with
  a `// auto-bound` trailing comment so the result is stable and inspectable
  in source control.
- **Never overrides an explicit wire**: a pin that already has an explicit
  `connections {}` entry is skipped, even if it also falls within a bind
  tap's radius.
- **Diagnostics**: each synthesized connection reports `I_BIND_001`
  (informational — states which tap bound which pin, and the distance in
  grid units). A pin within radius of **two or more taps on different
  nets** is ambiguous and reports `E_BIND_001` instead of guessing; move the
  taps further apart or narrow the radius to disambiguate. A `bind` tap that
  ends up with **zero** synthesized connections (no compatible pin found
  within its radius — almost always a placement mistake) reports
  `W_BIND_EMPTY`.
- **Provenance**: bind-synthesized connections carry
  `ConnectionOrigin::AutoBind { tap_id, distance }` in the IR/JSON output
  (`aelm parse --json`), distinguishing them from author-written
  `connections {}` entries (`ConnectionOrigin::Explicit`).

Use `bind` for supply nets (power/ground) on ICs with many pins where
writing every explicit wire is repetitive; keep signal nets (`input`,
`output`, `passive` logic pins) on explicit `connections {}` entries so
data-flow wiring stays intentional and reviewable.

### Module Instantiation (Hierarchical Design)

Modules can be instantiated just like parts. Their `ports` act as pins.

```aelm
// Sub-module definition
module Amplifier {
    ports {
        inp: passive in
        out: passive out
        vcc: power in
        gnd: power in
    }
    instances {
        Q1: NPN
        R_LOAD: Resistor(value: 10k)
    }
    connections {
        inp -> Q1.b
        vcc -> R_LOAD.a
        R_LOAD.b -> Q1.c
        Q1.c -> out
        Q1.e -> gnd
    }
}

// Instantiate in parent module
module MainBoard {
    instances {
        AMP1: Amplifier place: (5, 8)     // Use module like a part
        AMP2: Amplifier place: (15, 8)
        R_COUPLING: Resistor place: (10, 8)
    }
    connections {
        AMP1.out -> R_COUPLING.a          // Connect via ports
        R_COUPLING.b -> AMP2.inp
    }
}
```

**Rendering**: Module instances appear as rectangular blocks with port pins. Pin placement follows port direction (in → left, out → right, power → top/bottom).

**Constraints**:
- Maximum nesting depth: 3 levels
- Circular and self-references are forbidden
- Same-file module references are the primary use case (cross-file via `use` is a future extension)

---

## §5 Placement Hints

### place: (x, y) — Absolute Grid Coordinates

```aelm
Q1: NPN place: (5, 8)    // Place at grid coordinate (5, 8)
```

### place: Instance.pin(dx, dy) — Pin-Relative Placement

```aelm
RE2: Resistor place: Q2.e(0, 4)    // Place at Q2's e pin + offset (0, +4)
RC1: Resistor place: Q1.c(0, -4)   // Place at Q1's c pin + offset (0, -4)
```

### mirror: — Mirror (Flip)

```aelm
Q2: PNP place: (12, 5) mirror: horizontal   // Flip left-right
Q3: NPN place: (19, 5) mirror: vertical      // Flip up-down
```

| Value | Description |
|-------|-------------|
| `horizontal` | Horizontal flip (negate X coordinates) |
| `vertical` | Vertical flip (negate Y coordinates) |

**Transform order**: Mirror THEN Rotate (same as KiCad). `mirror: horizontal rot: 90` mirrors first, then rotates 90 degrees.

### rot: — Rotation

```aelm
RE2: Resistor place: Q2.e(0, 4) rot: 90   // 90-degree rotation (vertical)
```

| Value | Description |
|-------|-------------|
| `0` | No rotation (default, horizontal) |
| `90` | 90 degrees clockwise (vertical) |
| `180` | 180 degrees (horizontal, reversed) |
| `270` | 270 degrees clockwise |

### anchor: — Anchor Pin

```aelm
RE2: Resistor place: Q2.e(0, 4) anchor: a   // Place using pin a as anchor
```

### lock: — Layout Lock Level

Controls how aggressively the layout engine is allowed to move this instance.
Lock state lives in the `.aelm` source because it is structural, not visual.

```aelm
R1: Resistor place: (5, 3) lock: layout_locked
```

| Value | Behaviour |
|-------|-----------|
| `unlocked` (default) | Force-directed layout and grid snap apply normally |
| `group_locked` | Relative positions within a group are preserved |
| `layout_locked` | Absolute position is preserved; routing may still move |
| `route_locked` | Routing segments are locked in addition to layout |
| `full_locked` | Completely immutable |

Omit the hint entirely for `unlocked`. `apply-lock <file> <instance> unlocked`
removes the hint instead of writing a redundant annotation.

### expand: — Multi-unit expansion toggle (#139)

Controls whether a multi-unit part (one with a `units {}` block) expands into per-unit symbols or renders as a single package-level symbol.

```aelm
U1: LM358                   // Default: render as a single package symbol
U2: LM358 expand: true      // Split into U2A + U2B + U2_PWR
U3: LM358 expand: false     // Explicit package form (same as default)
```

| Value | Behaviour |
|-------|-----------|
| omitted (None) | Render one package-level symbol (default) |
| `true` | Split into per-unit symbols |
| `false` | Render one package-level symbol (same as None) |

### unfold: — Inline module expansion (t205)

Renders a module-reference instance's internal circuit inline, in place, instead of a collapsed drill-down block. A bare marker (no value, no `true`/`false`) — presence means "unfold", absence means "collapsed".

```aelm
module Sub {
    instances {
        R1: Resistor
    }
}

module Top {
    instances {
        U1: Sub place: (10, 5)          // Collapsed: a single drill-down box labeled "Sub"
        U2: Sub place: (30, 5) unfold:  // Inline-expanded: R1 renders directly inside U2's box
    }
}
```

Cross-file targets work the same way, resolved through a top-level `use "sibling.aelm"` import (`use`-imported modules only — never a part, and only from a `.aelm` file, never `.alib`):

```aelm
use "board.aelm"   // declares `module PowerRail { ... }`

module Top {
    instances {
        U1: PowerRail place: (10, 5) unfold:  // Expands PowerRail's internal circuit inline
    }
}
```

| Aspect | Behaviour |
|--------|-----------|
| Syntax | Bare `unfold:` token — no value, no `unfold: true` form |
| Applicability | **Any module, same-file or cross-file.** `type_name` must resolve to a `module { ... }` — either declared in the same `.aelm` file, or reachable through a `use` import (only `.aelm` files carry `module {}` definitions; `.alib` files carry parts/symbols only). Part instances (same-file or cross-file) cannot carry `unfold:` |
| On a part instance | `E_BD_107` (error) — a part has no internal circuit to expand. Fires for both same-file and `use`-imported parts |
| Circular reference (A unfolds B, B unfolds A) | `E_BD_108` (error); detected both within one file and across files. The offending instance falls back to a collapsed drill-down block instead of recursing forever |
| On a `type_name` that resolves nowhere at all (typo, never imported) | Not `unfold:`-specific — reported by the ordinary unresolved-type-reference diagnostic, the same as any other unknown `type_name` |
| Canvas gestures | Right-click "Unfold" (adds `unfold:`) on an eligible collapsed module instance; right-click "Fold" or double-click (removes `unfold:`) on an already-expanded one |
| Cache invalidation (VS Code) | Editing a cross-file `unfold:` target's own `.aelm` file (in another tab, another window, or externally) invalidates the consumer's canvas and re-renders it |

**How this differs from `expand:`**: `expand:` toggles a *multi-unit part's* rendering between one package symbol and per-unit symbols — the part itself never has an internal circuit to draw. `unfold:` inline-expands a *module's* internal instances/connections in place, replacing the module's collapsed drill-down box with its actual contents rendered at the parent's coordinate scope. The two apply to disjoint instance kinds (part vs. module) and cannot both appear on the same instance.

### nc: — No-Connect annotation (#186)

Marks pins as intentionally unconnected; suppresses DRC-E001 (unconnected pin) and DRC-W001 (floating bidirectional) for the marked pins.

```aelm
ANT1: AntennaMonopole place: (0, 0) nc: all          // All pins intentionally unconnected
U1: LM358 nc: [A_IN+, A_IN-]                         // Only these two pins are NC
```

| Syntax | Meaning |
|--------|---------|
| `nc: all` | All pins on this instance are intentionally unconnected |
| `nc: [pin1, pin2, ...]` | Only the listed pins are intentionally unconnected |
| omitted | No suppression; unconnected pins produce DRC-E001 |

**Use cases**: Gallery / showcase files where parts are displayed without wiring; IC inputs intentionally left floating.

### Per-unit placement block (#137)

Append `{ Suffix: hints ... }` to a multi-unit instance to override `place:` / `rot:` / `mirror:` / `lock:` per unit. Units not listed inherit the parent instance's hints.

```aelm
U1: LM358 {
    A:    place: (0, 0)
    B:    place: (0, 10) rot: 180
    _PWR: place: (10, 5)
}
```

### Coordinate System

- **Origin**: Top-left
- **X-axis**: Positive to the right
- **Y-axis**: Positive downward
- **1 grid unit**: 2.54mm (0.1 inch)
- **Coordinate values**: Integers (grid units)

### Decoupling Capacitor Clusters (`suggest_placement` tool)

The `suggest_placement` MCP tool detects power/ground IC pins already wired
to a bypass capacitor and returns a `decoupling_cluster_suggestions` array
proposing a compact cluster layout (one row of capacitors + one shared
`bind` tap per net, instead of one tap per capacitor). This uses only
existing DSL constructs — `place:` and `net NAME bind(radius: N)` — no new
keyword or syntax is introduced:

```aelm
CU1_1: Capacitor(value: 100n) place: (52, 57)
CU1_2: Capacitor(value: 100n) place: (52, 60)
CU1_3: Capacitor(value: 100n) place: (52, 63)

VU1: net VCC_3V3 bind(radius: 13) place: (48, 60)   // shared tap for all 3 caps
GU1: net GND     bind(radius: 13) place: (72, 60)

connections {
    CU1_1.p1 -> VU1.pin   CU1_1.p2 -> GU1.pin
    CU1_2.p1 -> VU1.pin   CU1_2.p2 -> GU1.pin
    CU1_3.p1 -> VU1.pin   CU1_3.p2 -> GU1.pin
    // U1.vcc / U1.gnd are NOT written here — `bind` resolves them
}
```

`suggest_placement` accepts optional `cluster_offset` / `cluster_pitch` /
`tap_offset` arguments (grid units) to tune the layout; omitted values fall
back to 6.0 / 3.0 / 10.0 respectively.

Every `decoupling_cluster_suggestions` entry pairs BOTH nets of the bypass
capacitor (power and ground): `shared_taps` carries an entry for each net
whose separation check held, and `cap_to_tap_connections` always includes
both `.p1` and `.p2` legs for every synthesized cap — a capacitor pin is
`passive`-typed and therefore type-compatible with either supply net, so a
single unwired leg would fall into `bind`'s untyped candidate pool and could
be silently captured by whichever tap is nearest (a power-to-GND short with
zero errors/warnings). Apply the suggested wiring for both legs; never drop
one.

**`superseded_instances`: apply this as a REPLACEMENT, not an addition.**
Each entry's `superseded_instances` array names existing `instances{}`
entries (the manually-wired capacitor the pin already had, and/or its
dedicated net tap) that the suggestion's `shared_taps`/
`cap_to_tap_connections` replace. Applying the suggestion means: **delete**
every name in `superseded_instances` — its `instances{}` declaration AND
every `connections{}` line mentioning it — **before** adding the suggested
instances/connections. Applying the addition alone (without deleting the
superseded wiring) leaves the IC pin `already_connected` to the old
capacitor, which starves the new shared tap of any candidate pin
(`W_BIND_EMPTY`) — the suggestion becomes a proposal that can never actually
bind. `superseded_instances` is empty for a leg whose separation check
failed and fell back to §14.3(b) explicit wiring (nothing to replace) or
whose complementary net could not be resolved at all (no capacitor
proposed).

**A pin already wired straight to an existing tap keeps that tap.** When a
leg's target pin already has a direct `net <NAME> place: ...` (or `bind`)
tap and no capacitor in between, the suggestion reuses that EXACT tap by
name in `cap_to_tap_connections` rather than proposing a second,
differently-named one — a plain (non-`bind`) tap has no radius/geometry to
report, so it does **not** get a `shared_taps` entry even though the leg is
still wired. Do not expect every net referenced in `cap_to_tap_connections`
to also appear in `shared_taps`.

**Across-suggestion invariants**: when `decoupling_cluster_suggestions`
returns more than one entry (multiple ICs, or one IC with multiple power
rails), the whole array — not just each entry in isolation — is safe to
apply as-is:

- **Cross-cluster separation**: each candidate tap's `bind_radius` is
  checked against every *other* proposed tap in the same response, not just
  taps already present in the circuit. A tap that would win a different
  cluster's target pin is never proposed as a `shared_taps` entry — instead
  that leg falls back to an explicit `cap.pN -> IC.pin` (or `cap.pN ->
  existing_tap.pin`) wire (no `shared_taps` entry for that net on that
  cluster).
- **Cross-net ambiguity**: a candidate tap is also checked against every
  OTHER net's proposed/existing taps, not just its own net's. A pin whose
  candidate tap set would span more than one net (`E_BIND_001` if
  materialized) never gets a `shared_taps` entry either — same §14.3(b)
  fallback applies.
- **Shared complementary tap**: if one IC has multiple power nets (e.g.
  `VCC_3V3` and `DVDD_CORE`), each net gets its own cluster suggestion (its
  own cap row, never overlapping), but they may reuse the SAME ground tap
  name/position across suggestions — apply it once, not once per
  suggestion that references it.

**`suggested_wrapper`: optional `shape: none` visual grouping (guidance
only, never auto-applied).** When a capacitor was synthesized for the
cluster (`cap_positions` non-empty), each entry also carries a
`suggested_wrapper` string — a DSL snippet that wraps the row's
`cluster_cap_*` instances in a `block(shape: none) { instances {...} } `
frameless group (§6.5 of `BD-BlockDiagram.md`, the visual-grouping-only
block variant with no border or drilldown; the label is rendered as a
click/drag handle):

```aelm
cluster_U1_VCC_3V3: block(shape: none) {
    instances {
        cluster_cap_U1_VCC_3V3_0: Capacitor(value: 100n) place: (52, 60)
    }
}
```

This is purely additive guidance for the caller to optionally paste into
the source file — `suggest_placement` never mutates the circuit itself, and
`suggested_wrapper` is `null` for a cluster whose complementary net could
not be resolved (no capacitor proposed, nothing to group). The wrapped
instance names match `cap_to_tap_connections`'s `.p1`/`.p2` cap names
exactly, so applying both together is a single copy/paste of the cap
row plus the reported `shared_taps`/`cap_to_tap_connections` wiring.

Full design rationale: `wiki/Specification/BD-Layout.md` §14.

---

## §5.5 Custom Symbols (`symbol {}` block)

If a part needs a body shape not covered by the 35 built-ins, declare it inline with a `symbol {}` block alongside `part` and `module`. The block lives at the top level of a `.alib` or `.aelm` file. Seven draw primitives map 1-to-1 with the internal `DrawCommand` enum: `line`, `rect`, `circle`, `arc`, `polyline`, `filled_polygon`, `text`.

```aelm
symbol MyZigResistor {
    pins {
        p1: (-0.5, 0) direction: left  pin_length: 0.5
        p2: ( 0.5, 0) direction: right pin_length: 0.5
    }
    draw {
        line (-0.5, 0) -> (0.5, 0)
        polyline (-0.5, 0) (-0.3, 0.2) (-0.1, -0.2) (0.1, 0.2) (0.3, -0.2) (0.5, 0)
    }
    label_anchor: (0, -0.8) anchor: center
}

part CustomResistor {
    pins { p1: passive @1  p2: passive @2 }
    symbol: MyZigResistor
}
```

**Pin convention (same as built-ins)**: `direction` is outward (away from the body), `position` is where the pin meets the body, and `pin_length` extends the stub. The wire endpoint `position + direction × pin_length` must land on an integer grid (`E_SYM_003`).

**Validation codes**: `E_SYM_002` duplicate position, `E_SYM_003` off-grid stub tip, `E_SYM_004` duplicate pin name, `E_SYM_005` empty draw block, `E_SYM_006` empty pins block, `E_SYM_007` built-in name collision, `E_SYM_008` duplicate symbol name, `E_SYM_009` unknown `kind` in `metadata {}` block, `E_SYM_010` unknown pin `role`; `W_SYM_001` pin outside bbox, `W_SYM_002` only one draw command.

#### Custom Symbol Metadata (`metadata {}`, pin `{ role: }`)

Custom symbols can carry optional structured metadata for template matching
(`suggest_symbol_template`) and programmatic discovery:

```
symbol MyMosfet {
    metadata {
        kind: transistor_mosfet_n_unspecified
        description: "Custom 4-pin N-ch MOSFET with Kelvin source"
    }
    pins {
        G: left  { role: gate }
        D: up    { role: drain }
        S: down  { role: source }
        KS: down { role: source }
    }
    draw { ... }
}
```

- `metadata {}` is optional; omit it entirely for symbols without metadata.
- `kind:` accepts any value from `SymbolKind` in snake_case (e.g. `resistor`,
  `transistor_mosfet_n_enhancement`, `diode`). Unknown values raise `E_SYM_009`.
- `description:` is a free-text string in double quotes.
- `{ role: <role> }` after a pin direction is optional. Accepted roles match
  `PinRole` in snake_case (e.g. `gate`, `drain`, `anode`, `passive_terminal`).
  Unknown values raise `E_SYM_010`.

### Symbol Template Metadata and Matching

Every builtin symbol template carries structured metadata accessible via
`get_symbol_info` (includes `metadata` object with `symbol_kind`, `pin_roles`,
`pin_count`, `params_schema`, `description`).

**`get_symbol_info`** now accepts an optional `params` argument for parametric
templates (e.g. `ic`, `connector`):

```json
{ "name": "ic", "params": [{"name": "left", "value": 4}, {"name": "right", "value": 4}] }
```

**`suggest_symbol_template`** matches a pin configuration against all builtin
templates and returns ranked candidates:

```json
{
  "pins": ["G:gate", "D:drain", "S:source"],
  "kind_hint": "transistor_mosfet"
}
```

Returns candidates sorted by score (symbol_kind match +0.4, pin count +0.3,
pin role match +0.2, kind_hint +0.1, parametric penalty −0.2).

See the public wiki page [Custom Symbol Authoring](https://github.com/alphaelements/aelm/wiki/en-Symbol-Authoring) for the full reference.

### SVG-to-Symbol Workflow Tools

Two MCP tools assist with converting external SVG artwork into custom `symbol {}` blocks:

| Tool | Purpose | CLI equivalent |
|---|---|---|
| `suggest_symbol_pins` | Analyse an SVG without `<aelm:pin>` tags and return a JSON report of candidate pin positions (vertices, edge midpoints) with recommended directions. Use this first to decide where pins should go. | `aelm lib suggest-pins <src.svg> --json` |
| `compile_svg_to_symbol` | Convert an SVG (with `<aelm:pin>` tags already placed) into an Aelm `symbol {}` block ready for inclusion in an `.alib` file. | `aelm lib compile --to-aelm <src.svg>` |

**Typical workflow**: (1) call `suggest_symbol_pins` to see candidate points, (2) add `<aelm:pin>` elements to the SVG at the chosen positions, (3) call `compile_svg_to_symbol` to produce the final `symbol {}` block.

---

## §5.6 Block-Diagram Primitives (`block(shape: ...)`)

`block(...)` instances (used inside `stereotype: block_diagram` / `flow_diagram` modules) take a `shape:` argument chosen from a fixed vocabulary — `E_BD_003` rejects any other value. Omitting `shape:` gives a `rect` with no diagnostic.

```aelm
MCU: block(shape: rect, label: "MCU") {
    instances {
        CORE: block(shape: rect, label: "CORE") place: (0, 0)
    }
}
```

**Body outline**: the body is drawn with the outline of its `shape:` — `rect` a rectangle, `rounded_rect` a rectangle with rounded corners, `circle` a circle centred in the allocated area, `hexagon` a hexagon with pointed left/right tips, `cloud` a cloud outline, `parallelogram` a slanted rectangle, each stereotype shape its own glyph, and each schematic-symbol shape its symbol (triangle, circle with a Σ, ground, supply). Drawing, hit-testing, and auto-sizing all resolve the shape from the same registry, so the clickable area and the minimum body size follow the visible outline. A `shape:` outside the lists below is `E_BD_003` (identical code and message in `aelm check`, the WASM `parse`, and the LSP) and the block is never drawn as a rectangle instead.

**Basic shapes** (6): `rect`, `rounded_rect`, `circle`, `hexagon`, `cloud`, `parallelogram`

**Stereotype shapes** (13): `actor`, `database`, `cylinder`, `queue`, `antenna`, `display_monitor`, `sensor`, `server`, `storage_disk`, `oscillator_block`, `signal_generator`, `clock_source`, `noise_source`

**Schematic-symbol shapes** (4): `opamp`, `sum_junction`, `gnd`, `power` — fixed-size glyphs that carry their own implicit pins, so no `ports {}` is needed

| Shape | Glyph | Implicit pins |
|---|---|---|
| `opamp` | right-pointing triangle | `in_pos` (left edge, upper), `in_neg` (left edge, lower), `out` (apex) |
| `sum_junction` | circle with a Σ | `in_left`, `in_top`, `in_bottom`, `out` (right) — all on the circumference |
| `gnd` | ground symbol: a vertical stem over three horizontal bars that shorten downward | `top` (upper end of the stem) |
| `power` | supply symbol: a vertical stem under a horizontal bar | `bottom` (lower end of the stem) |

Wire an implicit pin in `connections {}` as `<block>.<pin>`, for example `SUM.out -> AMP.in_pos` or `G1.top -> SUM.in_bottom`. A pin name the shape does not have is a single `DRC-E008` error naming the block and the pin (for example `G1.out` on a `gnd` block); that connection is not drawn and the other connections are.

**Frameless variant** (1, v5+): `none` — draws zero border for the block itself; the label is rendered and doubles as a click/drag handle for selecting the parent group. Electrical integration, local coordinates, and auto-sizing are otherwise identical to a normal `instances {}` nest (see `BD-BlockDiagram` §6.5); only the border is skipped. Use it to visually group instances (e.g. a decoupling-capacitor cluster) without implying a functional block boundary:

```aelm
CLUSTER: block(shape: none, label: "Decoupling") {
    instances {
        C1: Capacitor(cap: "100nF") place: (0, 0)
        C2: Capacitor(cap: "100nF") place: (0, 3)
    }
}
```

Full spec: `wiki/Specification/BD-BlockDiagram.md` §6.5.

#### Block title line width limit (`W_BD_112`)

Each line of a block's `label:` (lines are separated by `\n`) may be at most
`TITLE_LINE_MAX_WIDTH_GRID` = **14.4 grid** wide, the width of 40 half-width or 20
full-width characters (a full-width character counts as two half-width ones). A line
exactly at the limit is accepted. Every longer line gets its own `W_BD_112` warning
naming the block, the 1-based line number, the measured width, the limit, and the fix
(break the line with `\n`); two overlong lines give two warnings. The label is never
truncated or replaced with `...`: the full text is always drawn. The check reads
only the label text, so `aelm check` (with or without `--include-geometry`), the WASM
parse stage and the VS Code Problems panel (LSP) report the same code and count.

```aelm
BUCK: block(shape: rect, label: "Synchronous Buck Converter\nwith Peak Current Mode Control")
```

#### Multi-line block titles and explicit block size

A `\n` in a block's `label:` splits the title into lines (an empty line counts as a
line, so `"A\n\nB"` is three lines). Each line is centred on the block axis and the
lines are `TITLE_LINE_PITCH_GRID` = **1.0 grid** apart. The title band is
`TITLE_BAND_GRID` = **1.2 grid** for one line (unchanged from single-line labels) and
grows by one pitch per extra line: `1.2 + (N - 1) * 1.0`. An auto-sized block is as wide
as its widest line (not the concatenation) and tall enough to keep every line, the items
separator, nested children and ports clear of the title band.

`width:` and `height:` (grid units, both required together) fix the block size:

```aelm
GATE: block(shape: rect, label: "Gate\nDriver\nStage", width: 12, height: 6) place: (0, 0)
```

An explicit size is never replaced by the auto-scaled one. When the title does not fit,
`W_BD_113` is reported once (block name, specified size, needed size, fix hint) and the
title is still drawn in full. Setting only one of `width:` / `height:`, or a value that
is not a positive number, is `E_BD_114` (error).

#### Block frame style cascade (`border-style`, `stroke_width`)

A block's frame line width and line style are set in the module's `style {}` block
and resolve **per key** through four layers, highest priority first:

1. **individual** — a `#NAME { ... }` rule for the block itself
2. **group** — the `#NAME { ... }` rule of a block that *contains* the block (via
   `instances {}` or `display {}`); with nested containers the innermost group wins
3. **global** — the universal `* { ... }` rule
4. **default** — the historical frame (`0.25` mm, solid)

| Key | Values |
|-----|--------|
| `stroke_width` | a finite number strictly greater than `0` (mm), e.g. `0.5mm`; there is no upper bound, so any positive value (`0.000001mm`, `1000mm`) is accepted without a diagnostic |
| `border-style` | `solid` or `dashed` |

```aelm
style {
    * { stroke_width: 0.4mm; }
    #POWER_DOMAIN { border-style: dashed; }   // group: dashed frame, inherited by its blocks
    #LDO { stroke_width: 1mm; }               // individual: keeps the group's dashed line
}
```

Only the innermost 8 enclosing groups are consulted. An invalid value (`border-style: wavy`,
`stroke_width: 0`/`-1`/`abc`) is reported as `E_BST_002` at the offending declaration (the
`#NAME { ... }` line, not the block's) and the next layer applies; an unknown hyphenated key
(e.g. `border-colour`) is `E_BST_001`; a block nested in more than 8 groups is reported once
per chain as `W_BST_003`. The CLI, the WASM `parse()` export and the LSP publish the same
diagnostic codes and counts, and the declarations survive CST round-trip and reverse-sync
write-back unchanged. Styles never change connectivity or DRC results.

#### Block diagram colors (monochrome default, `.astyle`)

A module declared `stereotype: block_diagram` (the alias `electrical_block` is the same
stereotype) is drawn in **grey scale** by default: block frames, connections, arrows,
text and block bodies are black on white, with R = G = B for every colour. A dark canvas
(`--theme dark`) uses light-grey ink on a dark-grey canvas. The colour theme
`stdlib/themes/default.astyle` (green wires and so on) is **not** applied to a
`block_diagram`. Every other module — `circuit`, `flow_chart`, and a module that merely
contains blocks without declaring `stereotype: block_diagram` — is drawn exactly as before.
The only chromatic default is the red error highlight, drawn where a diagnostic marks an
element.

| Element | Light | Dark |
|---------|-------|------|
| Frames, connections, arrows, pin stubs | `#000000` | `#d8d8d8` |
| Text | `#000000` | `#e6e6e6` |
| Block body | `#ffffff` | `#ffffff` |
| Canvas / grid / sub-grid | `#ffffff` / `#dcdcdc` / `#f0f0f0` | `#1e1e1e` / `#444444` / `#333333` |

Add colour by writing a `.astyle` stylesheet next to the `.aelm` (same file stem, or the
CLI's `--style <file>`; MCP `render_svg` / `render_png` take it as `astyle_source`). Only
what the stylesheet names leaves the grey scale:

```astyle
#POWER { fill_color: #ffe0b2; stroke_color: #e65100; }   // one block, instance or group
wire   { color: #cc0000; }                                // every connection and its arrow
```

| Rule | Colours |
|------|---------|
| `#NAME { fill_color: #rrggbb; }` | the body of the block `NAME` (not the blocks nested inside it) |
| `#NAME { stroke_color: #rrggbb; }` | the frame of the block `NAME` (not the blocks nested inside it) |
| `wire { color: #rrggbb; }` | every connection line and arrowhead |
| `background { color: #rrggbb; }` | the canvas |

`NAME` is a block, instance or group of the diagram at any nesting depth. A colour is
`#RRGGBB` or `#RRGGBBAA`; `transparent` is also accepted for a colour property. The
stylesheet is layered on top of the grey theme, so a later rule for the same element wins
and a stylesheet that colours nothing changes nothing. The same stylesheet applied to a
module that is not a `block_diagram` behaves as it did before this feature.

Stylesheet problems are reported, never ignored. Every report carries the stylesheet's
file name and line:

| Code | Severity | Meaning | The diagram is still drawn |
|------|----------|---------|----------------------------|
| `E050` | Error | the stylesheet has a syntax error | yes, in grey scale: a syntax error discards the whole stylesheet |
| `E051` | Error | a colour value is not `#RRGGBB` / `#RRGGBBAA` (`red`, `#12345`) | yes; the bad declaration is skipped, the valid ones apply |
| `E_MON_001` | Error | a `#NAME` selector names no block, instance or group of the `block_diagram` | yes; the unknown selector is skipped, the valid ones apply |

The CLI (`aelm render`) prints the reports on stderr and exits 0; `aelm pipeline` returns
them in the JSON envelope's `diagnostics`, sets `success: false` and exits 1, and the MCP
`render_svg` / `render_png` append them as text next to the returned image (the call is
not an `isError`). The WASM export `get_group_diagnostics_with_style` and the LSP (for the
open `.astyle`, checked against the sibling `.aelm`) report the same codes at the same
lines. `E_MON_001` is only checked for a `block_diagram`.

#### Drill-down SVG export (`aelm export-drilldown` / MCP `export_drilldown`)

A hierarchical block diagram — a `block_diagram` module whose blocks are module
references (`ALPHA_INST: Alpha`, or the cross-file form `UART: board.UartLogic`) — is
exported as **one SVG per module level**. The root module is level 1; every module reached
by following references is another level. Each reference block in a parent SVG is wrapped
in a link to the child level's file, so the SVGs can be opened and navigated from a browser.

```
aelm export-drilldown <INPUT> --out-dir <DIR> [-m <ROOT_MODULE>] [-s <STYLE.astyle>] [--json]
```

| Argument | Meaning |
|----------|---------|
| `INPUT` | Top-level `.aelm` file. Cross-file references resolve against the same `use` / `.aproj` rules as `aelm render` |
| `--out-dir <DIR>` | Output directory, created if missing. Required |
| `-m`, `--module <NAME>` | Root module (default: the file's top module, as for `aelm render`) |
| `-s`, `--style <FILE>` | `.astyle` applied to every level |
| `--json` | Print the result envelope on stdout instead of text on stderr |

There is **no depth option**: the depth limit is the fixed constant 16 (the root is depth 1).
`--max-depth` (or an MCP `max_depth` argument) is rejected as an unknown argument.

**Files and links**

- One file per module: `<Module>.svg` in `--out-dir`. Characters other than `A-Z a-z 0-9 _ -`
  in a module name become `_`; names that collide case-insensitively get `-2`, `-3`, ...
  (`Foo.svg`, `foo-2.svg`). A module referenced from several blocks is one level and one file;
  its parent is the first reference in breadth-first, source order.
- Levels are written in breadth-first order, so the root is first.
- A block of a resolved reference is wrapped in `<a id="blk-<BLOCK>" href="<Child>.svg">`. The
  `href` is the bare file name (never an absolute path or a directory), so the output
  directory can be moved or served as is. Blocks that are not module references, and
  references that are not followed (see the table below), get **no** link.
- The output is deterministic: the same input yields the same file names and the same bytes.

**Diagnostics.** A reference that cannot be followed is reported once, the rest of the
hierarchy is still exported, and the block gets no link. Each diagnostic has the source
`line:column` of the offending reference and a `hint:`.

| Code | Severity | Raised when |
|------|----------|-------------|
| `E_DDN_001` | Warning | a reference names a module that is neither defined nor imported |
| `E_DDN_002` | Warning | a reference closes a cycle (`A -> B -> A`; a module that references itself is `A -> A`); the message carries the path |
| `E_DDN_003` | Warning | a reference would be deeper than 16; the message names the limit and the module |
| `E_DDN_004` | Error | the output directory or a file cannot be written (the message names the path) |

Exit codes: `0` when every level was written, including when only warnings were reported;
`1` when the root cannot be parsed or selected (no SVG is written) or a level has routing /
`bind` errors (the SVGs are still written); `3` for an unreadable input (the message names
the path) or an unwritable output directory; `2` for an unknown option.

**`--json` result** (`{ success, data, diagnostics }` envelope; `diagnostics` are the same
`code` / `severity` / `message` / `span` entries as every other command):

```json
{
  "success": true,
  "data": {
    "input": "top.aelm",
    "out_dir": "out",
    "root": "Top",
    "files": ["Top.svg", "Alpha.svg"],
    "levels": [
      { "module": "Top",   "file": "Top.svg",   "depth": 1, "parent": null,  "parent_block": null },
      { "module": "Alpha", "file": "Alpha.svg", "depth": 2, "parent": "Top", "parent_block": "ALPHA_INST" }
    ]
  },
  "diagnostics": []
}
```

`levels` is in output order; `parent` / `parent_block` name the referencing module and block
(`null` for the root). The SVG text is not inlined — each level is the file `file` in `out_dir`.
When the root cannot be parsed the envelope has `success: false`, empty `levels` and `files`,
and the process exits `1`.

**MCP `export_drilldown`** takes `path` (the top-level `.aelm` file — a path, not source text,
because references resolve against sibling files) and optional `module`. It runs the command
above into a private temporary directory and returns the same envelope with two changes: each
`levels[]` entry gains `svg` (the exact text of the file the CLI would write) and `data.out_dir`
is removed. A missing or unreadable `path` is a tool error that names the path; an unparseable
root is a tool error carrying the envelope's diagnostics.

#### Block-local net taps (t73.5)

A `net <NetName>` tap (§4's "nets Block") can be declared inside a
block's own `instances {}`, exactly like any other nested instance. The
tap and its `place:` are local to the owning block — moving the block
carries the tap (and any local `connections {}` wiring it) along with
it:

```aelm
IOVDD_DECOUPLING: block(shape: none) {
    instances {
        C1: Capacitor(cap: "100nF") place: (0, 0)
        C2: Capacitor(cap: "100nF") place: (3, 0)
        V_IOVDD: net IOVDD place: (0, -3)   // block-local power tap
        G_IOVDD: net GND   place: (0, 3)    // block-local ground tap
    }
    connections {
        V_IOVDD.pin -> C1.p1 via: (0, -1)   // via: also block-local, see §4
        G_IOVDD.pin -> C1.p2 via: (0, 1)
    }
} place: (20, 10)
```

Before t73.5, a block-local `net ...` tap was silently dropped between
the AST and IR layers (it never reached layout/render). Block-local
taps are now retained end-to-end and behave like any other block-local
child for promote/un-nest purposes (see §5.7 below).

Full spec: `wiki/Specification/BD-Layout.md` §14.0.2.

#### `pcb:` attribute — PCB scope (t13, unified hierarchy model)

`pcb: "<name>"` marks which physical board an instance or block belongs to, in
designs that span multiple boards on the same diagram. It is a plain string
attribute, available on both `instances {}` entries and `block(...)` entries:

```aelm
module MainBoard {
    instances {
        MCU: SomeMcu pcb: "main_board" place: (4, 4)
        PWR: block(shape: rect, label: "Power") pcb: "power_board" place: (30, 4)
    }
}
```

**Resolution priority** (highest to lowest) — `ModuleDef::effective_pcb_scope_for_block()`:

1. Instance-site `pcb:` specified directly on the instance/block
2. The block's own `pcb_scope` (for nested blocks referencing themselves)
3. The nearest ancestor block's `pcb_scope`, walking up the nesting path toward the root
4. `ModuleDef.pcb_scope` — a module-wide default, settable directly on a
   `module { }` declaration with a single `pcb: "<name>"` line placed at the
   module's top level (same position as `stereotype:`), applied to every
   instance/block in the module that does not resolve its own `pcb_scope`
   through steps 1-3:

   ```aelm
   module MainBoard {
       pcb: "main_board"
       instances {
           MCU: SomeMcu place: (4, 4)
           PWR: block(shape: rect, label: "Power") pcb: "power_board" place: (30, 4)
       }
   }
   ```

   Here `MCU` inherits the module default `"main_board"`, while `PWR` keeps
   its own `pcb: "power_board"` (step 2 beats step 4).

A block with `module_ref` (a type reference into another module) does **not**
inherit `pcb_scope` from the referencing site — the referenced module's own
default applies instead (see `W_BD_302` below).

`pcb:` is entirely optional; omitting it everywhere behaves exactly as before
(no PCB-scope checks run at all — see `E_BD_300`/`W_BD_301` below).

**`.aproj` `pcb_bindings {}`** maps each `pcb:` scope name to an actual board
definition file (`.apcb`), for PCB-editor integration:

```
project {
    pcb_bindings {
        main_board:  "boards/main.apcb"
        power_board: "boards/power.apcb"
    }
}
```

**Related DRC codes** (enforced by `aelm-drc::rules::block_diagram`):

| Code | Severity | Description |
|------|----------|--------------|
| `E_BD_300` | Error | A `connections {}` / `bundle_links {}` endpoint directly connects instances/blocks that resolve to *different* `pcb_scope` values, with no connector in between. Only fires when at least one instance/block in the module has a `pcb_scope` set. Endpoints that are module `Port`s (external interface points, not board-level connections) are exempt. |
| `W_BD_301` | Warning | The `.aproj` has `pcb_bindings` configured, but a `block_instances` entry's effective `pcb_scope` (after applying the resolution priority above) resolves to `None`. |
| `W_BD_302` | Warning | A `module_ref` block explicitly overrides `pcb_scope`, but the value differs from the referenced module's own default `pcb_scope`. Not an error — the override may be intentional — but flagged for review. |

Boards that must stay physically separate should be linked with a
`connector()` (`<=>`, see `BD-Connector`) rather than a direct wire, to avoid
`E_BD_300`.

Full spec: `wiki/Specification/BD-BlockDiagram.md` §14.4–§14.6.

---

## §5.7 Groups (`.astyle` `groups {}`) and Promote

Groups are a lightweight, non-electrical way to move a set of module-scope items together, persisted in the sidecar `.astyle` file (never in `.aelm`):

```astyle
groups {
    IOVDD_DECOUPLING: [ C1, C2, C3 ]
    ANALOG_FRONTEND: [ U2, R7, block:INPUT_FILTER ]
}
```

- Members are instance / block / net-tap names. A bare name means an instance; `block:NAME` and `net_tap:NAME` disambiguate the other two kinds.
- A group owns **no coordinate frame and no wiring** — member `place:` values stay in module-world coordinates, unchanged by grouping/ungrouping. This is deliberate (see `BD-BlockDiagram.md` §6.5.6): rewriting `place:` on every group action would let the `bind`/`bind(radius: N)` auto-connect search (§5.2.9) silently pick a different pin without any electrical edit.
- Nested groups (a group containing another group) are not supported.

Build/tear down groups with `apply_create_group` / `apply_ungroup` (see the tool list — both take `source` + optional `astyle_source` and return the updated `.astyle` text as `data.astyle_source`, threaded forward across calls since the MCP server has no persistent session state).

### Promote to local-coordinate block (`apply_promote_group`)

`apply_promote_group` is a **one-way, explicit-only** bridge from a `GroupDef` to a real `block(shape: none)` instance (§5.6's frameless variant) that *does* own a local coordinate frame. Use it when a group actually needs to become a self-contained sub-circuit (e.g. before nesting local wiring inside it), not as a default outcome of grouping.

- Rewrites every member's `place:` from module-world grid coordinates to coordinates local to the new block's origin (the minimum x/y across all members).
- Appends the new `<GROUP_NAME>: block(shape: none) { instances { ... } }` declaration to `.aelm` and removes the group's entry from `.astyle`.
- **Never rewires any `ConnectionDef`.** A connection whose endpoints now straddle the new block boundary is left exactly as authored; `data.affected_connections` lists every such connection (`{connection_index, summary}`) so a caller can warn the user before deciding to promote.
- Requires every member to have an **absolute** `place:` (not pin-relative, not unplaced) — promote fails with a clear error otherwise, rather than guessing a position.

```json
// apply_promote_group response shape
{
  "success": true,
  "data": {
    "aelm_source": "... module Demo { instances { BANK: block(shape: none) { instances { C1: ... place: (0, 0) ... } } place: (10, 20) } } ...",
    "astyle_source": "... (BANK entry removed) ...",
    "affected_connections": [
      { "connection_index": 0, "summary": "C1.a -- R1.b" }
    ]
  }
}
```

---

## §5.8 Timing Charts (`timing {}` block)

Digital timing diagrams live in a module-level `timing {}` block. Each chart is
`<id>: timing_chart { ... }` (chart ids are unique per module, `E_TIMING_ID`) with the
properties `place:`, `size:` (default `(80, 30)`), `period:` (display label only, never
scales the drawing), `lock:`, and the sub-blocks `signals {}`, `edges {}`,
`cursors {}`, `markers {}`, `ranges {}`, `comments {}`, `protocol <name> {}`,
`config {}`.
Charts are pure decoration (no DRC / routing).

```aelm
module BusCycle {
    timing {
        T1: timing_chart {
            place: (0, 0)
            size: (96, 48)
            period: "10 ns"
            signals {
                ["Clock"] {
                    CLK: wave "pPnN" label: "CLK"
                }
                ["Bus"] {
                    ADDR: wave "x=.=.x" data: ["0x00", "0x01"] label: "ADDR[7:0]"
                    CS_N: wave "1.0..1" active: low phase: 0.5 rise: 0.1 fall: 0.2
                }
            }
            edges {
                CS_N -> ADDR    at: 2   label: "t_setup"
                ADDR ~> ADDR    from: 1  to: 3  label: "t_hold"
                CLK <-> CS_N    at: 1   style: dimension  offset: 1
            }
            config { hscale: 2  head_text: "Bus Cycle"  frame: true  separator: true }
        }
    }
}
```

**Wave characters** (one per time slot, `E_TIMING_WAVE` otherwise): `0 1 p n P N z x . | = 2-9 u d`
(`p`/`n` clock pulses, `P`/`N` clock pulses with edge arrow, `z` high-Z, `x` don't-care,
`.` repeats the previous slot, `|` time gap, `=` and `2-9` bus slots consuming one `data:`
entry each, `u`/`d` analog ramps).

**Signals**: `ID: wave "..." [attrs]`, `ID: bits [..] [attrs]`, or
`ID: data_points: [..] [attrs]` (analog); `["Group title"] { ... }` wraps signals in a
titled group. Signal ids are unique per chart (`E_TIMING_ID`).

**Signal attributes**:

| Attribute | Meaning | Validation |
|---|---|---|
| `label: "..."` | Display name (default: the id) | none |
| `data: ["..", ..]` | Bus-slot labels, one per `=` slot | `E_TIMING_DATA` on count mismatch |
| `phase: f` | Sub-slot offset of the waveform, as a fraction of one slot | `E_TIMING_PHASE` outside 0.0..=1.0 |
| `active: low` | Draws an overbar on the signal name | `E_TIMING_ACTIVE` for any other keyword (only `low` is allowed) |
| `rise: f` / `fall: f` | Per-signal transition width, fraction of a slot (default 0.15) | `E_TIMING_RISE` outside 0.01..=0.49 |
| `bits [0xA5, ...]` | Expanded into a `0`/`1` wave at IR build time (instead of `wave`); multiple values are concatenated | `E_TIMING_BITS` on empty list, both `wave` and `bits`, or value wider than `width:` |
| `order: msb_first \| lsb_first` | Bit order of `bits` (default `msb_first`) | `E_TIMING_ORDER` for any other keyword |
| `width: N` | Explicit bit width of `bits` (1..=64). Default: smallest container 8/16/32/64 holding the largest value | `E_TIMING_BITS` on `wave` signals or out-of-range |
| `data_points: [f, ...]` | Analog waveform: list of amplitude samples mapped to the signal row height (0.0 = bottom, 1.0 = top; values outside this range are clamped by the renderer). Mutually exclusive with `wave` and `bits` | `E_TIMING_DATA_POINTS` on empty list, non-finite value, or combined with `wave`/`bits` |
| `interpolation: linear \| spline` | Curve fitting for `data_points` waveforms (default `linear`) | `E_TIMING_INTERPOLATION` for any other keyword or on a non-`data_points` signal |

Example expansions: `bits [0xA5]` -> `10100101`; `bits [0xA5] width: 16` ->
`0000000010100101`. If expanded signals have different lengths, `W_TIMING_LENGTH`
is reported (warning).

Analog waveform example: `INPUT: data_points: [0.0, 0.3, 0.7, 1.0, 0.8, 0.5, 0.2, 0.0] label: "Analog" interpolation: spline`
draws a smooth curve through the sample points. Each sample maps to one time slot.

**Edges** (`from -> to`, `~>` wavy arrow, `<->` double-headed arrow; the arrow token is
the default `style:`). Slot indices are 0-based:

| Key | Meaning |
|---|---|
| `at: N` | Slot for both signals (`E_TIMING_SLOT` when at/beyond the shorter wave) |
| `from: N` / `to: N` | Separate slots for the source / target signal |
| `label: "..."` | Annotation text |
| `style:` | `arrow`, `wave`, `bidirect`, `dimension`, `rise_time`, `fall_time` (overrides the arrow token) |
| `anchor:` | `edge` (default, snap to the 50% point of the transition) or `slot` (slot boundary) |
| `offset: N` | Stacks dimension lines on extra tiers |
| `font_size: f` | Label font size in mm (overrides the style-dependent default) |

Edge diagnostics: `E_TIMING_EDGE` for an endpoint missing from `signals`, an unknown
`style:` / `anchor:` keyword, or a `rise_time` / `fall_time` marker whose `from` signal has no
transition (or one running the other way) at the edge's slot; `E_TIMING_ANCHOR` for an
explicit `anchor: edge` at a slot without a transition.

**Ranges** (`ranges { ... }`): bracket, brace, or line annotations spanning a time range.
Each entry is a set of key-value hints on a single line. Slot indices are 0-based.
When `signal:` targets a specific row, spacing between signals is automatically expanded.

| Key | Meaning |
|---|---|
| `from: N` | Start slot (required) |
| `to: N` | End slot (required, `E_TIMING_RANGE` when `from > to`) |
| `label: "..."` | Annotation text |
| `position:` | `above`, `below` (default), `left`, `right`. Left/right draw vertical brackets; `from`/`to` are signal indices (0-based row order) |
| `style:` | `bracket` (default), `brace` (smooth Bézier `{}`), `line` (no ticks) |
| `offset: N` | Stacks multiple ranges at increasing distance (0-based tier) |
| `signal: "ID"` | Attach to a specific signal row instead of the chart edges |

**Cursors** (`cursors { ... }`): vertical cursor lines drawn at specific time slots.
Each entry is `ID: SLOT [attrs]` where `SLOT` is a number (fractional allowed for
mid-slot placement).

| Key | Meaning |
|---|---|
| `label: "..."` | Text drawn at the top of the cursor line |
| `height: full` | Spans the entire signal area (default) |
| `height: signals from: ID to: ID` | Spans from one signal row to another (inclusive) |
| `height: absolute y0: f y1: f` | Absolute Y coordinates in grid cells relative to the chart origin |

Cursor diagnostics: `E_TIMING_CURSOR` for a duplicate cursor id, an unknown signal in
`height: signals`, or an invalid `height:` keyword.

**Markers** (`markers { ... }`): text annotations placed on a waveform at a specific slot.
Each entry is `SIGNAL SLOT "text" [attrs]` where `SLOT` is a number (fractional allowed).

| Key | Meaning |
|---|---|
| `anchor:` | `above` (default), `below`, `left`, `right` — where the label sits relative to the wave |
| `offset: f` | Offset in mm away from the default anchor position |

Marker diagnostics: `E_TIMING_MARKER` for an unknown signal, an unknown `anchor:` keyword,
or a slot beyond the signal's wave length.

**Comments** (`comments { ... }`): text annotations with optional leader-line arrows placed
at chart coordinates. Each entry starts with `text: "..."`.

| Key | Meaning |
|---|---|
| `at: (x, y)` | Position in grid cells relative to the chart origin |
| `at: SIGNAL SLOT` | Position at a signal row and slot |
| `arrow: SIGNAL SLOT` | Draw a leader line from the comment to the signal at the given slot |
| `style: elbow` | Right-angle routing for the leader line (default: `straight`) |

Comment diagnostics: `E_TIMING_COMMENT` for an unknown signal in `at:` or `arrow:`,
or a slot beyond the signal's wave length.

**Config keys** (`config { key: value ... }`; unknown key, wrong type or non-positive
`hscale` report `E_TIMING_CONFIG`): `hscale` (number > 0, default 1), `head_text`,
`foot_text` (strings), `grid`, `frame`, `separator`, `slot_labels` (bool, default false),
`skin` (string, reserved, no visual effect yet).

**Protocol blocks** expand into ordinary signals and edges (`protocol spi|i2c|uart`); the
generated signals precede hand-written `signals {}` and may not collide with their ids
(`E_TIMING_ID`). A block with any error contributes nothing.

```aelm
protocol spi  { mode: 0  bits: 8  cs_active: low  clk_idle: 2
                frames { { mosi: [0xA0]  miso: [0xFF]  label: "CMD" } } }
protocol i2c  { speed: standard  address_bits: 7
                frames { { type: start } { type: address  addr: 0x50  rw: write }
                         { type: data  bytes: [0x41] } { type: stop } } }
protocol uart { baud: 9600  data_bits: 8  parity: even  stop_bits: 1
                frames { { tx: [0x48, 0x65] } } }
```

| Protocol | Generated signals | Attributes (default) |
|---|---|---|
| `spi` | `CS`, `SCK`, `MOSI`, `MISO` | `mode` 0-3 (0), `bits` 1-32 (8), `cs_active` low\|high (low), `clk_idle` 1-64 (1); frame keys `mosi`, `miso`, `label` |
| `i2c` | `SCL`, `SDA` | `speed` standard\|fast\|fast_plus (standard), `address_bits` 7\|10 (7); frame `type`: `start`, `stop`, `address` (`addr`, `rw: write\|read`, `ack: ack\|nack`), `data` (`bytes`, `ack`) |
| `uart` | `TX` | `baud` (9600), `data_bits` 5-9 (8), `parity` none\|even\|odd (none), `stop_bits` 1\|2 (1); frame key `tx` |

Protocol diagnostics: `E_TIMING_PROTO` (unknown protocol), `E_TIMING_PROTO_MODE`
(invalid SPI mode), `E_TIMING_PROTO_ADDR` (I2C address does not fit the address width),
`E_TIMING_PROTO_FRAME` (missing/empty `frames {}`, unknown or missing frame key, wrong type,
out-of-range value, unencodable frame list), `E_TIMING_PROTO_CONFIG` (unknown, repeated or
out-of-range attribute, invalid keyword value, or more than one `frames {}`).

**Other diagnostics**: `E_TIMING_PLACE` (unknown instance/pin in a pin-relative `place:`,
or a pin-relative anchor on a unit-expanded instance), `E_TIMING_SIZE` (non-positive
`size:`), `E_TIMING_RANGE` (`from > to` in a range entry), `E_TIMING_CURSOR` (duplicate
cursor id, unknown signal in `height: signals`, or invalid height keyword),
`E_TIMING_MARKER` (unknown signal, unknown anchor keyword, or slot beyond wave length),
`E_TIMING_COMMENT` (unknown signal in `at:` or `arrow:`, or slot beyond wave length),
`E_TIMING_DATA_POINTS` (empty list, non-finite value, or combined with `wave`/`bits`),
`E_TIMING_INTERPOLATION` (unknown keyword or on a non-`data_points` signal),
`E_TIMING_SYNTAX` (malformed content such as an unparsable number),
`W_TIMING_EMPTY` (chart with neither signals nor a `protocol` block; protocol-only charts
are not reported).

Render with `aelm render` / `aelm export-svg` (the timing chart is drawn alongside the
schematic and in `aelm doc` documents). Full user reference: wiki page `DSL-Timing`.
The visual quality reference is a real datasheet timing diagram (TI ADS5242, page 8),
not a generated image.

---

## §6 Standard Library Catalog

### Pin Naming Conventions

Stdlib parts follow domain-standard pin naming. Use `get_part_info` to check exact names.

| Category | Pin Names | Parts |
|---|---|---|
| 2-terminal passive | `p1`, `p2` | Resistor, Capacitor, Inductor, Fuse, FerriteBead |
| Polarised passive | `p1`(+), `p2`(-) | CapacitorP; Battery uses `plus`/`minus` |
| Diode-family | `a`(anode), `k`(cathode) | Diode, LED, Zener, Schottky, TVS |
| BJT | `b`, `c`, `e` | NPN, PNP |
| MOSFET | `g`, `d`, `s` | NMOS, PMOS |
| Connector | `pin_1`, `pin_2`, ... `pin_N` | Connector1–Connector12, Connector2x4–2x10, Connector27Dio (2x14/13 asymmetric) |
| Op-amp | `inp`, `inm`, `out`, `vcc`, `vee` | OpAmp, OpAmpSignal, OpAmpPower |
| Regulator | `vin`, `gnd`, `vout` | Regulator3Pin |
| Power/GND flag | `pin` | PWR, PWRArrow, GND, GNDTriangle, etc. |
| MCU / IC | Descriptive (datasheet) | RP2350A (`gp0`..`gp29`, `usb_dp`, etc.) |
| Potentiometer | `p1`, `p2`, `wiper` | Potentiometer |
| Transformer | `pri1`, `pri2`, `sec1`, `sec2` | Transformer |
| Crystal | `p1`, `p2` | Crystal |

**Tip**: For connectors, use per-instance pin aliasing to give meaningful names:
`J1: Connector4 pins: { pin_1: VBUS, pin_2: DM, pin_3: DP, pin_4: GND }`

### passive.alib

| Part | Pins | Parameters | Symbol |
|------|------|-----------|--------|
| Resistor | p1(passive), p2(passive) | value: Ohm = 10k | resistor |
| Capacitor | p1(passive), p2(passive) | value: Farad = 100n | capacitor |
| Inductor | p1(passive), p2(passive) | value: Henry = 10u | inductor |

### semiconductor.alib

| Part | Pins | Symbol |
|------|------|--------|
| NPN | b(input), c(output), e(passive) | transistor_npn |
| PNP | b(input), c(output), e(passive) | transistor_pnp |
| NMOS | g(input), d(output), s(passive) | transistor_nmos |
| PMOS | g(input), d(output), s(passive) | transistor_pmos |
| Diode | a(passive), k(passive) | diode |
| LED | a(passive), k(passive) | led |
| Zener | a(passive), k(passive) | zener |

**Note**: stdlib Resistor/Capacitor/Inductor pin names are `p1`/`p2`. If you define them locally with `a`/`b`, be careful about pin name mismatches.

### optical.alib

| Part | Pins | Symbol |
|------|------|--------|
| Photodiode | a(passive), k(passive) | photodiode |
| Phototransistor | c(output), e(passive) | phototransistor |
| Optocoupler | a(passive), k(passive), c(passive), e(passive) | optocoupler |

**Note**: Photodiode/Phototransistor/Optocoupler are defined exclusively here, not in `semiconductor.alib`.

### power.alib

| Part | Pin | Symbol | Description |
|------|-----|--------|-------------|
| PWR | pin(power) | power_flag | Power net flag (instance name becomes net label, e.g. `VCC: PWR`) |
| PWRArrow | pin(power) | power_arrow | Power net flag, arrow style |
| GND | pin(power) | gnd_flag | Ground net flag (standard 3-line symbol) |
| GNDTriangle | pin(power) | gnd_triangle | Ground net flag (triangle / signal-ground symbol) |
| GNDEarth | pin(power) | gnd_earth | Earth ground net flag (chassis / PE symbol) |
| GNDProtective | pin(power) | gnd_protective | Protective earth net flag (circle-cross symbol) |

**Power symbol labels**: The instance name is displayed as the net name label. Example: `VCC1: PWR` → displays "VCC1". Prefer the `nets { ... }` + `net <Name> [bind]` net-tap form (§4, "nets Block") over instantiating these parts directly — it lets many taps share one label and, with `bind`, auto-wires nearby supply pins.

---

## §7 Transistor Pin Layout

### NPN/PNP (R0 — Default)

```
       C (output, upper-right)
       |
  B ───┤  (input, left)
       |
       E (passive, lower-right)
```

- B (Base): Left side, input
- C (Collector): Upper-right, output
- E (Emitter): Lower-right, passive

### NMOS/PMOS (R0 — Default)

```
       D (output, upper-right)
       |
  G ───┤  (input, left)
       |
       S (passive, lower-right)
```

- G (Gate): Left side, input
- D (Drain): Upper-right, output
- S (Source): Lower-right, passive

**Important**: Transistors/MOSFETs are R0-fixed (DR-013, DR-014). Do not specify `rot:` for these components.

---

## §8 Drafting Rules Checklist

Check these drafting rules when writing circuits (see [BD-Layout §12](../Specification/BD-Layout#12-製図規則-bd-lay-013-iec-61082-準拠) for details):

- [ ] Signal flow is left-to-right (DR-001)
- [ ] Power at top, GND at bottom (DR-002)
- [ ] Transistors/MOSFETs/op-amps/ICs are R0-fixed (DR-013~016)
- [ ] Resistors/capacitors use R0 (horizontal) or R90 (vertical) only (DR-010, 011)
- [ ] VCC/GND ports are defined
- [ ] All pins are connected (no floating pins)

---

## §8.5 DRC Rule Reference

All DRC rules detected by `aelm check`. Errors cause build failure (exit 1), Warnings are informational (exit 0).

### Errors (Circuit Errors)

| Code | Category | Description |
|------|----------|-------------|
| DRC-E001 | Unconnected | Pin is not connected to any net |
| DRC-E002 | Power/GND | Supply pin (power or ground) not connected to a supply net |
| DRC-E004 | Type mismatch | Output-to-output short circuit (same net) |
| DRC-E005 | Unconnected | Input pin has no driver (undriven input) |
| DRC-E006 | Unconnected | OpenCollector pin without pull-up resistor |
| DRC-E008 | Dangling reference | `connections{}` references a pin that does not exist on the part |
| DRC-E009 | Unresolved reference | Instance `type_name` does not resolve to any known part or module |

### Warnings (Quality Warnings)

| Code | Category | Description |
|------|----------|-------------|
| DRC-W001 | Unconnected | Floating bidirectional pin |
| DRC-W002 | Power/GND | Power net has no power source (Power pin) |
| DRC-W003 | Type mismatch | OpenCollector + Output combination (pull-up recommended) |
| DRC-W004 | Unconnected | NoConnect pin has connections |
| DRC-W005 | Naming | Similar labels differing only in case (port/net names) |
| DRC-W006 | Parameters | Missing required parameter value |
| DRC-E007 | Naming | Duplicate instance name within a module |

### DrcConfig Control

Individual rule groups can be disabled in `.aproj`:

```json
{
  "drc": {
    "check_unconnected": true,
    "check_power": true,
    "check_type_mismatch": true,
    "check_naming": true,
    "check_params": true
  }
}
```

### DRC Suppression Comments (`// drc-ignore:`)

Suppress specific DRC warnings/errors for individual instances.

#### Scope

- **Per-instance**: Suppression applies only to the instance declaration **immediately following** the comment
- No module-wide or file-wide suppression
- Each instance requires its own `// drc-ignore:` comment

#### Syntax

Two placement options:

```aelm
// Option 1: On the preceding line
// drc-ignore: DRC-E001
R1: Resistor

// Option 2: Inline comment on the same line
R1: Resistor  // drc-ignore: DRC-E001
```

- Space required between `//` and `drc-ignore:`
- Code names are case-insensitive (`drc-e001` is valid)
- Multiple codes separated by commas

#### Examples

```aelm
// Intentionally unconnected test point
// drc-ignore: DRC-E001
TP1: TestPoint

// Intentionally connected NoConnect pin (debug use)
// drc-ignore: DRC-W004
U1: IC

// Suppress multiple DRC codes at once
// drc-ignore: DRC-E001, DRC-E005
R_UNUSED: Resistor
```

#### Available Codes

All codes listed in §8.5 DRC Rule Reference (DRC-E001, E002, E004~E009, DRC-W001~W006) can be specified.

#### Notes

- The suppression comment must be on the line **immediately before** the instance declaration (blank lines in between make it ineffective)
- Suppression for connections in the `connections` block is not supported (instance-level only)
- Suppressed errors are not shown in CLI output

See [BD-DRC Specification](../Specification/BD-DRC) for full details.

---

## §9 Typical Circuit Patterns

### 9.1 Constant-Current Source

**Overview**: Constant-current source using 2 NPN transistors + 4 resistors. Ic = VBE(Q1) / RE2 ≈ 0.6V / RE2

```aelm
// Constant-current source circuit
// Ic = VBE(Q1) / RE2 ≈ 0.6V / RE2

part NPN {
    pins {
        b: input @1
        c: output @2
        e: passive @3
    }
    symbol: transistor_npn
}

part Resistor {
    pins {
        a: passive @1
        b: passive @2
    }
    symbol: resistor
}

module ConstantCurrentSource {
    ports {
        VCC: power inout
        GND: passive inout
    }
    instances {
        Q1: NPN place: (5, 8)
        Q2: NPN place: (14, 8)
        RC1: Resistor place: Q1.c(0, -4) rot: 90
        RC2: Resistor place: Q2.c(0, -4) rot: 90
        Rb: Resistor place: Q1.b(-4, 0) rot: 90
        RE2: Resistor place: Q2.e(0, 4) rot: 90
    }
    connections {
        VCC -> RC1.a
        RC1.b -> Q1.c
        VCC -> RC2.a
        RC2.b -> Q2.c
        Q1.c -> Q2.b
        Q1.b -> Rb.a
        Rb.b -> Q2.e
        Q1.e -> GND
        Q2.e -> RE2.a
        RE2.b -> GND
    }
}
```

**How it works**:
1. RC1, RC2 are collector pull-up resistors (connection to VCC)
2. Q1's collector output drives Q2's base
3. Rb is Q1's base bias resistor (Q1.b → 0.6V node)
4. RE2 is the emitter resistor (0.6V node → GND)
5. VBE(Q1) = 0.6V determines the 0.6V node potential
6. Constant current Ic = 0.6V / RE2

### 9.2 (To Be Added)

- LED driver circuit
- Differential pair
- Feedback amplifier
- CMOS inverter

---

## §10 Common Mistakes

### 10.1 Missing VCC/GND Ports

```aelm
// BAD: No ports defined
module Bad {
    instances { R1: Resistor }
    connections { ... }
}

// GOOD: Ports defined
module Good {
    ports {
        VCC: power inout
        GND: passive inout
    }
    instances { R1: Resistor }
    connections { R1.a -> VCC; R1.b -> GND }
}
```

### 10.2 Pin Name Mismatch

stdlib Resistor uses `p1`/`p2`, while local definitions may use `a`/`b`. Be careful not to mix them.

```aelm
// When using stdlib Resistor via use: p1, p2
use "stdlib/parts/passive.alib"
// → R1.p1, R1.p2

// When defining Resistor locally: a, b
part Resistor { pins { a: passive @1; b: passive @2 } ... }
// → R1.a, R1.b
```

### 10.3 Specifying rot: on Transistors

```aelm
// BAD: NPN is R0-fixed
Q1: NPN place: (5, 5) rot: 90

// GOOD: No rotation
Q1: NPN place: (5, 5)
```

### 10.4 Missing Components

It's easy to omit resistors in circuit descriptions. Carefully check the reference image and include all components.
Example: Missing collector pull-up resistors, base bias resistors.

### 10.5 Missing Connections

Ensure all pins are connected to something. `aelm check` will warn about unconnected pins.
