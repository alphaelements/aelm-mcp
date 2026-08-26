---
name: drc-fix
description: "Diagnose and fix aelm DRC (Design Rule Check) errors and warnings using the aelm MCP tools. Triggers on 'fix DRC', 'DRC error', 'unconnected pin', 'validate circuit', 'DRC-E00x', 'DRC-W00x', 'DRCエラー', 'DRC修正', '未接続ピン', '回路を検証', or when `validate` reports violations that need resolving."
user-invocable: true
---

# DRC Fix Guide

Diagnose and resolve aelm Design Rule Check (DRC) violations reported by the
`validate` MCP tool (or `aelm check` CLI / inline VSCode diagnostics). This
skill is for **fixing** DRC findings on an existing `.aelm` source — it does
not cover circuit design from scratch or placement/wiring strategy unrelated
to a DRC violation (see the `/circuit-layout` skill for the latter).

## When to Use

- `validate` (or `aelm check`) reports one or more DRC error/warning codes
- User mentions a specific DRC code (`DRC-E001`, `DRC-W004`, `E_BD_005`, etc.)
- User asks to fix "unconnected pin", "floating input", "output conflict",
  "supply pin not connected", or similar DRC-shaped language
- The `debug_drc` MCP prompt is invoked

## Prerequisites

Load DRC ground truth before diagnosing — this skill does not restate rule
definitions or DSL syntax, it maps codes to fix procedures:

```
get_dsl_reference(topic: "drc")
get_dsl_reference(topic: "mistakes")
```

The `aelm` MCP server must be connected (verify with any tool call, e.g.
`list_parts`). You need the full current `.aelm` source text to call
`validate` — read the file first if you don't already have it in context.

---

## Decision Rules

Run `validate(source: "<full .aelm source>")` first. It returns a list of
findings, each with a DRC code, severity, and location. Work through them
one code at a time — fixing one violation can sometimes resolve or reveal
others, so re-run `validate` after each batch of fixes rather than fixing
everything blind from a single stale report.

### DRC code → cause → fix mapping

| Code | Severity | Cause | Fix procedure |
|---|---|---|---|
| DRC-E001 | Warning* | Pin not connected, not suppressed with `nc:` | Wire the pin to a net, or add `nc: [pin_name]` / `nc: all` on the instance if intentionally unused |
| DRC-E002 | Error | Supply pin (`power`/`ground` typed) not connected to any supply net | Add a `nets {}` power/ground declaration and connect the pin — either polarity of supply net satisfies this check (see Supply Pin Model below) |
| DRC-E004 | Error | Two output pins connected to the same net | Split onto separate nets, or route through a multiplexer/buffer with tristate/open-collector output |
| DRC-E005 | Error | Input pin has no driving output | Connect the input to a driving output pin or a module `ports {}` input |
| DRC-E006 | Error | Open-collector output has no pull-up resistor | Add a resistor from the output to a supply net |
| DRC-E007 | Error | Duplicate instance name in the same module | Rename one of the two colliding instances |
| DRC-W001 | Warning | Bidirectional pin connected but not driven | Confirm intent; drive it or leave as advisory |
| DRC-W002 | Warning | Supply net declared but has no supply-type pin connected to it | Connect at least one `power`/`ground` pin to the net, or remove the unused net |
| DRC-W003 | Warning | Open-collector pin without explicit pull-up configuration | Same as E006 fix, or acknowledge if pull-up is external to this sheet |
| DRC-W004 | Warning | Pin marked `no_connect` but has wires attached | Remove the wire, or remove the `nc:` entry if the pin is actually meant to be connected |
| DRC-W005 | Warning | Two labels differ only in case (e.g. `vcc` vs `VCC`) | Rename one to match the other's casing exactly — AELM is case-sensitive |
| DRC-W006 | Warning | Required parameter has no value and no default | Supply an explicit value for the parameter |
| E_BD_005 | Error | Block-diagram `display {}` nested child used as a `connections {}`/`bundles {}` endpoint | Drill down via a real module type-reference instead of the display-only nesting child |
| E_BD_006 | Error | `rot:`/`mirror:` applied to a `block(...)`/`flow_node(...)` primitive | Remove the hint; use `place:` for layout, block/flow-node orientation is fixed |
| W_BD_104 | Warning | A block `ports {}` entry is never referenced in `connections {}`/`bundles {}` | Wire the port, or leave as advisory if the block is a work-in-progress stub |
| E_CN_002 | Error | Duplicate connector tag across the hierarchy | Rename one of the colliding connector tags |
| E_CN_003 | Error | Connector already mated (one connector = one mate) | Remove the extra `<=>` mate, or split into a second connector |
| E_CN_004 | Error | `<=>` target tag undefined or not exposed | Add an `expose {}` clause on the target, or fix the tag name |
| W_CN_101 | Warning | Signal name mismatch between mated connectors | Align the signal names on both sides of the mate |
| W_CN_102 | Warning | Signal direction conflict between mated connectors | Reconcile input/output direction on both sides |
| W_CN_104 | Warning | Connector has neither `expose {}` nor a `<=>` mate | Add one, or remove the connector if purely internal |

*DRC-E001 carries `Error` code naming but is emitted at `Warning` severity —
see `get_dsl_reference(topic: "drc")` for the authoritative severity table.

### `nc: all` vs `nc: [pin_list]`

Both suppress DRC-E001 on an instance, choose based on how many pins are
intentionally unused:

- `nc: [pin_a, pin_b]` — suppress specific named pins. Use this whenever most
  of the instance's pins **are** wired and only a few are deliberately left
  floating (e.g. unused GPIOs on an MCU). Preferred default — it keeps the
  suppression narrow, so a future accidental unconnected pin still triggers
  DRC-E001 instead of being silently swallowed.
- `nc: all` — suppress every pin on the instance. Use this only when the
  instance genuinely has no electrical connections at all (e.g. a mechanical
  fiducial, an antenna placeholder, a documentation-only symbol). Do not use
  `nc: all` as a shortcut to silence a partially-wired IC — that hides real
  DRC-E001 violations on pins that should have been connected.

```aelm
U1: RP2350A place: (40, 40) nc: [gp0, gp1, gp2, qspi_sd0, qspi_sd1]
ANT1: Antenna place: (10, 10) nc: all   // purely mechanical, no pins wired
```

For a violation you want to acknowledge on a specific connection or
instance rather than suppress project-wide, use a `// drc-ignore: <CODE>,
<CODE>` comment immediately before the triggering statement instead of
`nc:` — see `get_dsl_reference(topic: "drc")` for the exact comment syntax
and per-instance scoping rules.

### Supply Pin Model (DRC-E002 / W002)

`power` and `ground` typed pins are both **supply pins** at the DRC level —
either type satisfies a connection to either type of supply net (a `power`
pin connected to a `ground`-typed net does not trigger DRC-E002). The
`power`/`ground` distinction only affects rendering (glyph + rail side), not
DRC pass/fail. Do not add artificial polarity-matching nets just to satisfy
DRC — connect to whichever supply net is electrically correct for the
circuit.

---

## MCP Tool Mapping

| Task | MCP tool | Equivalent CLI |
|---|---|---|
| Run full DRC | `validate(source)` | `aelm check` |
| Explain a specific violation in context | `debug_drc` prompt | — |
| Re-check after a fix | `validate(source_after_fix)` | `aelm check` |
| Confirm no visual/geometry side-effect from a fix | `analyze_geometry(source, findings_only: true)` | `aelm analyze geometry --check <id>` |
| Add/remove a wire while fixing E001/E004/E005 | `apply_add_connection` / `apply_delete_connection` | `aelm apply-add-connection` / `aelm apply-delete-connection` |
| Look up correct pin names before wiring | `get_part_info(name)` | — |
| DRC rule definitions (source of truth, not restated here) | `get_dsl_reference(topic: "drc")` | — |
| Worked examples of common violations | `get_dsl_reference(topic: "mistakes")` | — |

Always re-read the source `apply_*` returns before the next `apply_*` or
`validate` call — each tool call chains off the previously modified text, not
the original.

---

## Common Mistakes

- **Using `nc: all` to silence a partially-wired IC** — masks genuine
  DRC-E001 violations on pins that should be connected; use `nc: [pin_list]`
  instead unless every pin on the instance is truly unused.
- **Declaring a power/ground pin as `passive`** in a custom `.alib` part —
  DRC-E002/W002 will never fire because the pin isn't recognized as a supply
  pin at all, silently hiding a real missing-power-connection bug. Use the
  correct electrical type (`power`, `ground`, `input`, `output`, ...).
- **Fixing one violation, then batch-fixing the rest from the same stale
  `validate` output** — a fix can shift line/instance context for later
  findings. Re-run `validate` after each meaningful batch of changes.
- **Adding artificial nets to match `power` vs `ground` polarity** — the
  Supply Pin Model treats both as interchangeable; don't over-constrain the
  design to satisfy a check that doesn't require it.
- **Using `drc-ignore` project-wide intent with a single comment** —
  suppression is per-instance/per-statement, not global; each occurrence
  needs its own `// drc-ignore:` comment directly above it.

## Examples

### Fix DRC-E001 (unconnected pin) on a multi-pin IC

```
validate(source)                              // reports DRC-E001 on U1.gp3
get_part_info(name: "RP2350A")                // confirm gp3 is really unused
apply_move(source, "U1", 40, 40)              // (if also repositioning — optional)
```
Then edit the source directly to add `nc: [gp3]` on `U1`'s instance line, and
re-run `validate` to confirm the finding is gone.

### Fix DRC-E002 (supply pin not connected)

```aelm
nets {
    VCC_3V3: power { symbol: power_flag }
}
instances {
    U1: OpAmp
    V1: net VCC_3V3 place: U1.vcc(0, -4)
}
connections {
    V1.pin -> U1.vcc
}
```
```
validate(source_after_edit)   // confirm DRC-E002 cleared
```

### Fix DRC-E004 (output-to-output short) by routing through a mux

```
apply_delete_connection(source, "U1.out", "U2.out")
apply_add_connection(source_after_delete, "U1.out", "MUX1.a")
apply_add_connection(source_after_add1, "U2.out", "MUX1.b")
validate(source_after_add2)
```
