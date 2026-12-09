# DRC Rules

> :book: [日本語版はこちら](ja-DRC-Rules)

The Design Rule Check (DRC) system automatically validates circuit correctness in AELM. DRC runs on parse and on every save, providing immediate feedback through inline diagnostics in the VSCode editor. Rules are divided into **errors** (must fix) and **warnings** (advisory).

## Overview

DRC analyzes the netlist produced by the parser and checks for electrical violations, naming conflicts, and missing configurations. Each rule has a unique code (e.g., `DRC-E001`) that appears in the diagnostics panel, making it easy to look up the cause and resolution.

- **Error rules (E-codes)** block the circuit from being considered valid. They must be resolved before rendering or export.
- **Warning rules (W-codes)** flag potential issues that may be intentional. They do not block rendering but should be reviewed.

The tables below are the manually-synced Markdown view of the single
source of truth, `crates/aelm-drc/src/codes/mod.rs`'s `ALL_CODES` table
(t112). If a code's severity/description ever looks wrong here,
`ALL_CODES` is correct and this file has drifted — fix the file, not the
code. Rows are
grouped by the rule *category* they belong to (matching the `E-codes`/
`W-codes` naming convention used historically), not by the literal
`Severity` value stamped on the diagnostic — `DRC-E001` is the one
deliberate exception (see its own row and the note below).

## Error Rules (E-codes)

Error rules indicate definite problems that must be fixed.

| Code | Severity | Description | Trigger |
|------|----------|-------------|---------|
| DRC-E001 | **Warning** (see note) | Unconnected pin | Pin not connected and not suppressed with `nc:` |
| DRC-E002 | Error | Supply pin not connected to any supply net | Supply pin (power or ground type) not connected to any power or ground net |
| DRC-E004 | Error | Output-to-output conflict | Two output pins connected to the same net |
| DRC-E005 | Error | Undriven input | Input pin not driven by any output |
| DRC-E006 | Error | Open collector without pull-up | Open collector pin has no pull-up resistor |
| DRC-E007 | Error | Duplicate instance name | Same instance name used twice in a module |
| DRC-E008 | Error | Dangling pin reference | A `connections{}` endpoint names a pin that does not exist on the resolved part |
| DRC-E009 | Error | Unresolved instance type | Instance `type_name` does not resolve to any known part or module — message: `Unresolved part reference: instance 'U1' has unknown type_name 'OpAmpXYZ'` |
| DRC-E010 | Error | Scope-aware net-name collision | Two `NetDef` declarations in the *same* container resolve to the same scope-canonical net key (`NetScope`-aware, t113) — NOT a flat project-wide name check, so same-name nets in unrelated `Local`/`Hierarchical` scopes and intentional cross-container `Global` re-declaration are never flagged |
| DRC-E011 | Error | Symbol template missing required parameters | A part's `symbol:` reference names a known parametric builtin template (`ic`, `connector`) but supplies none of the parameter combinations it requires — message: `part 'MILConnector14': symbol template 'connector' requires parameter 'count' or 'left' (use \`symbol: connector(count: 14)\` or \`symbol: connector(left: 7, right: 7)\`)` (t283) |

> **Note (DRC-E001)**: despite the `E` prefix (and living in this "Error Rules" table for historical/naming-convention reasons), `DRC-E001` has been emitted at `Severity::Warning` since issue #186 — unconnected pins are common in work-in-progress schematics and should not block rendering/export. This is the only code in this document where the table section and the actual severity value diverge; every other row's `Severity` column is exactly what the diagnostic carries.

## Warning Rules (W-codes)

Warning rules flag conditions that may be intentional but deserve review.

| Code | Severity | Description | Trigger |
|------|----------|-------------|---------|
| DRC-W001 | Warning | Floating bidirectional pin | Bidirectional pin connected but not driven |
| DRC-W002 | Warning | Supply net has no supply source | Supply net (power or ground typed) declared but no supply-type pin connected |
| DRC-W003 | *(reserved, not emitted)* | Open collector advisory | Documented as a planned warning-severity variant of DRC-E006, but no code path constructs it — only the Error-severity DRC-E006 fires today |
| DRC-W004 | Warning | NoConnect pin has connections | Pin marked `no_connect` but has wires |
| DRC-W005 | Warning | Case-similar labels | Labels differ only in case (e.g., `vcc` vs `VCC`) |
| DRC-W006 | Warning | Missing parameter value | Required parameter has no value and no default |
| DRC-W007 | Warning | Wire crosses a foreign pin stub | A wire crosses a pin stub it does not itself originate from — only detected with `aelm check --include-geometry` (see below) |

> **Note (DRC-E003, retired)**: an earlier ground-pin-specific variant of the supply check was folded into DRC-E002 when power/ground were unified under the single "supply pin" model (see "Supply Pin Model" below). No rule emits `DRC-E003`; the code is tracked as retired in `crates/aelm-drc/src/codes/mod.rs` rather than silently reused for something else.

> **Note (E_CN_004, retired)**: predates the current dot-path connector mate model; superseded by `E_CN_006` (see `wiki/Specification/BD-Connector.md:376`). No rule emits `E_CN_004`; tracked as retired in `crates/aelm-drc/src/codes/mod.rs` for the same reason as `DRC-E003` above.

> **Note (W_CN_103, unimplemented)**: spec-defined (`wiki/Specification/BD-Connector.md:362,385`, "connector overlap auto-adjusted") but no rule in `crates/` implements it yet. Tracked as a reserved, non-live entry in `crates/aelm-drc/src/codes/mod.rs` so a future implementer finds the reserved code instead of picking a new one.

## Block-Diagram, Connector, and Net-Tap Codes

These codes use a `<prefix>_<category>_<number>` naming scheme instead of the historical `DRC-<E|W><NNN>` scheme, but are part of the same DRC diagnostic stream (`DiagnosticSource::Drc`) and the same central catalogue. Block-diagram codes are gated by `check_block_diagram`, connector codes by `check_connectors`; net-tap codes always run.

| Code | Severity | Description | Owner |
|------|----------|-------------|-------|
| W_NET_TAP_ORPHAN | Warning | `<id>: net N` tap with no incoming connection | `aelm-drc` |
| W_NET_UNUSED | Warning | `nets { N: ... }` declared but never referenced | `aelm-drc` |
| E_BD_005 | Error | Display-nesting child referenced in `connections{}`/`bundles{}` | `aelm-drc` |
| W_BD_104 | Warning | Block port not connected | `aelm-drc` |
| W_BD_105 | Warning | v3 nested child omits `place:` (defaults to (1,1) grid) | `aelm-render` (layout stage, not `aelm-drc`) |
| E_BD_300 | Error | Cross-scope connection without connector | `aelm-drc` |
| W_BD_301 | Warning | Block without `pcb_scope` in a `pcb_bindings` project | `aelm-drc` |
| W_BD_302 | Warning | Module-ref `pcb_scope` conflict | `aelm-drc` |
| E_CN_002 | Error | Duplicate connector tag within module scope | `aelm-ir::propagation` |
| E_CN_003 | Error | Connector already mated (1 connector = 1 mate) | `aelm-ir::propagation` |
| ~~E_CN_004~~ | — | ~~Retired~~ → superseded by `E_CN_006` when dot-path mate resolution was introduced (`wiki/Specification/BD-Connector.md:376`; not emitted by any rule) | — |
| E_CN_006 | Error | Dot-path resolution failed (instance/connector not found) | `aelm-ir::propagation` |
| E_CN_007 | Info | Dangling expose (never mated at this level; may be mated in parent) | `aelm-drc` |
| E_CN_008 | Error | Pin assignment mismatch on mated connectors | `aelm-drc` |
| E_CN_009 | Error | Duplicate pin number within a connector | `aelm-drc` |
| E_CN_010 | Error | Mate references a connector-bearing child the module does not instantiate | `aelm-drc` |
| W_CN_101 | Warning | Signal name mismatch on mates | `aelm-ir::propagation` |
| W_CN_102 | Warning | Signal direction conflict on mates | `aelm-ir::propagation` |
| W_CN_103 | Unimplemented | Connector position overlap on the same edge, auto-adjusted (spec'd in `wiki/Specification/BD-Connector.md:362,385` but not emitted by any rule in `crates/`; reserved code) | `layout` (not implemented) |
| W_CN_104 | Warning | Orphaned connector (no expose, no mate) | `aelm-drc` |
| W_CN_105 | Warning | Signal missing `pin:` assignment | `aelm-drc` |
| W_CN_200 | Warning | Same-scope mate (connector redundant) | `aelm-drc` |

### Codes owned by `aelm-parser` and `aelm-render` (not `aelm-drc`)

These codes are emitted before or alongside the DRC pass proper — during
AST-to-IR conversion (`aelm-parser`) or post-layout block sizing
(`aelm-render`) — but are catalogued in `codes/mod.rs` for completeness since
they share the same `<prefix>_<category>_<number>` diagnostic-code
namespace as the block-diagram/connector codes above.

| Code | Severity | Description | Owner |
|------|----------|-------------|-------|
| E_BD_001 | Error | `flow_node` instance referenced inside a `connections{}` block | `aelm-parser` |
| E_BD_002 | Error | Electrical `instance.pin` endpoint referenced inside a `flow{}` block | `aelm-parser` |
| E_BD_003 | Error | `block(...)` primitive naming an unknown shape (an omitted `shape:` is a rect) | `aelm-parser` |
| E_BD_004 | Error | `flow_node(...)` primitive missing `shape:` or naming an unknown shape | `aelm-parser` |
| E_BD_006 | Error | `rot:`/`mirror:` used on an orientation-fixed `block`/`flow_node` primitive | `aelm-parser` |
| E_BD_007 | Error | Flow endpoint `Block.Item` names a sub-item that the block does not declare in `items {}` / `display {}` | `aelm-parser` |
| E_BD_107 | Error | `unfold:` set on a part instance instead of a module-reference instance | `aelm-parser` |
| E_BD_108 | Error | Same-file circular `unfold:` expansion (module X unfolds into Y unfolds into X) | `aelm-parser` |
| E_BD_109 | *(retired)* | Previously: `unfold:` targets a module resolved only through a `use` import. Retired by t214 — cross-file `unfold:` now expands the same way a same-file target does, so this condition can no longer occur | `aelm-parser` |
| E_BD_100 | Error | Block nesting depth exceeds the maximum supported depth | `aelm-render` |
| E_BD_101 | Error | The symbol template of a block shape that carries implicit pins (`opamp`, `sum_junction`, `gnd`, `power`) is not registered, so its pins cannot be attached | `aelm-render` |
| E_BD_102 | Error | A declared `ports {}` entry has the same name as an implicit pin of the block's shape (e.g. `out` on an `opamp`) | `aelm-render` |
| W_BD_103 | Warning | Nested child's computed bounding box overflows past the parent origin; parent block expanded | `aelm-render` |
| W_BD_106 | Warning | Top-level `block()`/`unfold:`-expanded instance bbox overlaps a sibling (compares each block's full drawn/hit-tested `block_size` box as-is; no port-stub margin is added or subtracted) | `aelm-render` |
| W_BD_110 | Warning | `unfold:` expansion of a module that declares `flow_edges`/`bundle_links`/`groups`/`notes`/`figures`/`connectors` — `BlockInstance` has no equivalent slot for these, so they are omitted from the expanded view instead of being silently dropped | `aelm-parser` |
| W_BD_111 | Warning | A non-circular `unfold:` chain reached the maximum supported nesting depth (64 levels) before finishing; the instance is left un-expanded | `aelm-parser` |
| W_BD_112 | Warning | A block title line is wider than `TITLE_LINE_MAX_WIDTH_GRID` (14.4 grid = 40 half-width / 20 full-width glyphs); reported once per offending line with its 1-based line number, measured width, and the limit. The text is drawn in full, never truncated; break the line with `\n` | `aelm-parser` |
| W_BD_113 | Warning | A block with an explicit size cannot hold its title (the title band for its line count, or its widest line, plus padding exceeds the specified size). The specified size is kept and the title is drawn in full; the message gives the block name, the specified size, the needed size, and the fix (enlarge the block or use fewer title lines) | `aelm-render` |
| E_BD_114 | Error | A `block(...)` sets only one of `width:` / `height:`, or a value that is not a positive number of grid units | `aelm-parser` |
| E_CN_001 | Error | `connector(...)` instance missing `tag:` or with an empty `signals {}` block | `aelm-parser` |
| E_CN_005 | Error | `connector(...)` `expose { edge: }` value outside `left`/`right`/`top`/`bottom` | `aelm-parser` |

### DRC-W007: opt-in geometry check

Unlike every other rule in this document, `DRC-W007` cannot be evaluated at
the IR level — it needs the fully resolved layout and routing geometry (pin
tip coordinates, wire segment paths), which only exists after layout and
routing have run. Because building that artifact is strictly more expensive
than plain IR-level DRC, it does **not** run in the default `aelm check` (or
the `check_drc_project` / `validate` MCP tools, which wrap it):

```
aelm check --include-geometry circuit.aelm
```

Internally this merges `aelm analyze geometry`'s `pin-wire-crossing` L2
checker findings into the DRC diagnostic output as `DRC-W007`. It cannot be
toggled through the `drc {}` `.aproj` block — `--include-geometry` is the
only switch.

### DRC-E011: symbol template parameter validation

Like `DRC-W007`, `DRC-E011` is not implemented inside `aelm-drc` (`aelm-drc`
does not depend on `aelm-symbol`'s template-resolution layer). Unlike
`DRC-W007`, it runs unconditionally as part of the default `aelm check` —
no `--include-geometry`-style opt-in flag is needed, because it is a
lightweight parameter-presence check (`aelm_symbol::validate_symbol_ref`),
not full symbol resolution or a layout build. Before t283, a part whose
`symbol:` reference was missing required parameters (e.g. `symbol:
connector` with neither `count` nor `left`/`right`) fell through to the
unrelated `DRC-E009` ("unknown `type_name`") wording, which wrongly implied
the part name itself was unresolved — the part and template name both
resolve fine in this case; only the template's own parameters are
incomplete.

## DRC Suppression

Specific DRC rules can be suppressed on a per-instance basis using a `drc-ignore` comment. Place the comment immediately before the instance or connection that triggers the diagnostic:

```
// Suppress specific rules on this instance:
// drc-ignore: DRC-E001, DRC-W005
```

**Important**: Suppression is per-instance, not global. Each suppression comment applies only to the next statement. This ensures that violations are intentionally acknowledged rather than silently hidden across the entire design.

## DRC Configuration

DRC behavior is configured in the `.aproj` project file. Each rule category can be enabled or disabled independently:

```
drc {
    check_unconnected: true    // DRC-E001
    check_power: true          // DRC-E002, W002
    check_type_mismatch: true  // DRC-E004, E005, E006
    check_naming: true         // DRC-E007, DRC-W005
    check_params: true         // DRC-W006
}
```

All checks are enabled by default. Disabling a category suppresses all rules within that category.

## Examples

### DRC-E001: Unconnected Pin

**Violation** -- Pin `p2` of `R1` is not connected and not suppressed:

```
// BAD: pin p2 is unconnected
module Bad {
    instances {
        R1: Resistor(value: 10k)
    }
    connections {
        // Only p1 is connected, p2 floats
    }
}
```

**Fix (option 1)** -- Connect the pin:

```
// GOOD: all pins connected
module Good {
    instances {
        R1: Resistor(value: 10k)
        R2: Resistor(value: 4.7k)
    }
    connections {
        R1.p2 -> R2.p1
    }
}
```

**Fix (option 2)** -- Suppress with the `nc:` hint when a pin is intentionally left unconnected:

```
// GOOD: nc: suppresses DRC-E001 for specific pins
module Good {
    instances {
        U1: MCU nc: [gpio5, gpio6]   // these two pins intentionally unused
        ANT1: Antenna nc: all        // all pins suppressed (e.g. pure mechanical part)
    }
    connections {
        // U1.gpio5 and U1.gpio6 do not need to be wired
    }
}
```

`nc: all` suppresses the warning for every pin on the instance. `nc: [pin1, pin2]` targets individual pins by name. The LSP provides pin-name completions inside the brackets.

### DRC-E004: Output-to-Output Conflict

**Violation** -- Two output pins are shorted together on the same net:

```
// BAD: two outputs on same net
module Bad {
    instances {
        U1: Buffer
        U2: Buffer
    }
    connections {
        U1.out -> U2.out   // Two outputs shorted!
    }
}
```

**Fix** -- Route outputs to separate nets, or use a multiplexer:

```
// GOOD: outputs on separate nets
module Good {
    instances {
        U1: Buffer
        U2: Buffer
        MUX1: Mux2to1
    }
    connections {
        U1.out -> MUX1.a
        U2.out -> MUX1.b
    }
}
```

### DRC-E005: Undriven Input

**Violation** -- An input pin has no driving output:

```
// BAD: input not driven
module Bad {
    instances {
        U1: Buffer
    }
    connections {
        // U1.in has no driver
        U1.out -> net_out
    }
}
```

**Fix** -- Connect the input to a driving source:

```
// GOOD: input driven by module port
module Good {
    ports {
        sig_in: input
    }
    instances {
        U1: Buffer
    }
    connections {
        sig_in -> U1.in
        U1.out -> net_out
    }
}
```

### DRC-E006: Open Collector Without Pull-Up

**Violation** -- An open collector output has no pull-up resistor on the net:

```
// BAD: open collector without pull-up
module Bad {
    instances {
        U1: Comparator  // output is open collector
    }
    connections {
        U1.out -> net_signal
    }
}
```

**Fix** -- Add a pull-up resistor to the net:

```
// GOOD: pull-up resistor on open collector output
module Good {
    instances {
        U1: Comparator
        R_PU: Resistor(value: 10k)
    }
    connections {
        U1.out -> R_PU.p1
        R_PU.p2 -> VCC
    }
}
```

## Electrical Type Compatibility

The following table shows which pin types can legally connect to each other. A check mark indicates a valid connection; an X indicates a DRC violation.

| | Input | Output | Bidirectional | Passive | Power | Ground | Open Collector | Open Emitter |
|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| **Input** | -- | OK | OK | OK | -- | -- | OK | OK |
| **Output** | OK | X (E004) | OK | OK | -- | -- | X (E004) | X (E004) |
| **Bidirectional** | OK | OK | OK | OK | -- | -- | OK | OK |
| **Passive** | OK | OK | OK | OK | OK | OK | OK | OK |
| **Power** | -- | -- | -- | OK | OK | OK | -- | -- |
| **Ground** | -- | -- | -- | OK | OK | OK | -- | -- |
| **Open Collector** | OK | X (E004) | OK | OK | -- | -- | OK | -- |
| **Open Emitter** | OK | X (E004) | OK | OK | -- | -- | -- | OK |

- `OK` = valid connection
- `X (code)` = DRC error with the indicated code
- `--` = not applicable or requires explicit net type

> **Power and Ground are both supply types.** A `power`-typed pin may connect to a `ground`-typed net and vice versa without triggering DRC-E002. The `power` vs `ground` distinction is retained only for rendering (glyph selection and bus-rail placement). See [Supply Pin Model](#supply-pin-model) below.

## Supply Pin Model

Pins declared with `power` or `ground` type in a `.alib` part definition are collectively called **supply pins**. At the DRC level, both types are treated identically:

- A supply pin is valid if it connects to **any** supply net, regardless of polarity (`power`-typed or `ground`-typed net both count).
- Example: an op-amp `vcc: power @4` pin connected to a `GND` labeled net does not trigger DRC-E002. Both `VCC` and `GND` are supply nets.
- The `power` vs `ground` distinction is retained in the IR solely for **rendering**: `power` pins draw with the VCC-flag glyph and place on the top bus rail; `ground` pins draw with the GND-flag glyph and place on the bottom rail.
- DRC-E002 fires only when a supply pin has **no connection** to any supply net at all.

This design allows flexible supply schemes (e.g., split-rail op-amps where V− connects to GND) without forcing artificial polarity constraints in the DRC.

---

## See Also

- [DSL Connections](DSL-Connections) -- Connection syntax reference
- [DSL Module Definition](DSL-Module-Definition) -- Module structure including ports and instances
- [DSL Part Definition](DSL-Part-Definition) -- Part definitions including pin types
