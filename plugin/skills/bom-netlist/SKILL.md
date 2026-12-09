---
name: bom-netlist
description: "Extract a bill of materials (BOM) or net connectivity graph from an aelm circuit for procurement, PCB handoff, or diffing. Triggers on 'BOM', 'bill of materials', 'netlist', 'net list', 'parts list', 'export BOM', 'procurement list', '部品表', 'BOM出力', 'ネットリスト', '配線リスト', '発注リスト', or when the user wants to compare two circuit revisions' parts/connectivity."
user-invocable: true
---

# BOM & Netlist Extraction

Extract structured bill-of-materials and net-connectivity data from an
`.aelm`/`.aproj` circuit for downstream use (procurement, PCB tools, revision
diffing). This skill is for **extracting and using existing analysis
output** — it does not cover DSL syntax (`fields {}`, `metadata {}`,
`notes {}`) or DRC fixes; see `/style-control` and `/drc-fix` for those.

## When to Use

- User asks for a "BOM", "parts list", "bill of materials", or wants to
  order components for a circuit
- User asks for a "netlist" or wants to see how nets/pins are connected
- User wants to hand off a circuit to a PCB tool (KiCad, JLCPCB, etc.) that
  expects a netlist or BOM as input
- User wants to compare two circuit revisions (which parts were added,
  removed, or changed)

## Prerequisites

```
get_dsl_reference(topic: "dsl/module")
```

This skill does not restate `fields {}`/`metadata {}`/`notes {}` syntax —
if the BOM is missing MPN/manufacturer/custom columns you expect, check the
DSL reference for how `metadata {}` on the `part {}` definition populates
those columns (see "Common mistakes" below for the most frequent gap).

---

## Decision Rules

### BOM vs Netlist — which to use

| Need | Tool | Why |
|---|---|---|
| "What parts do I need to buy?" | `extract_bom` | Grouped by (part, value); has quantity, footprint, MPN |
| "How many of X part?" | `extract_bom` | `quantity` field per group |
| "What's connected to what?" | `extract_netlist` | Per-net pin membership + electrical type |
| "Is this pin floating?" | `extract_netlist` | A net with <2 members never appears — use `analyze connectivity` for isolated-instance detection instead |
| PCB tool import (KiCad, etc.) | `extract_netlist` | Netlist is the standard PCB-tool interchange shape |
| Procurement / purchasing | `extract_bom` | `--format csv` mirrors a purchasing spreadsheet |
| Compare two design revisions | `diff_circuits` | Not `extract_bom` twice — diff does the comparison itself |

Do not use `extract_netlist` for a floating-pin/isolated-instance check —
nets need >= 2 members to appear at all, so a single unconnected pin is
invisible in netlist output. Use `analyze_connectivity` (MCP) /
`aelm analyze connectivity` (CLI) for that instead.

### Module scope

Both tools default to a specific/whole-project scope differently:

- `extract_netlist` — analyzes **one module** (the file's default module, or
  `module: "<Name>"` if the source declares more than one)
- `extract_bom` — analyzes **the whole project** (every module) unless
  `module: "<Name>"` is given to restrict it to one

If a circuit has multiple modules and the BOM looks larger than expected,
check whether that is intentional (project-wide BOM) or whether a `module`
filter is needed.

---

## MCP Tool Mapping

| MCP tool | CLI equivalent | Purpose |
|---|---|---|
| `extract_bom(source, module?)` | `aelm analyze bom --stdin --json [--module <m>]` | Grouped parts list |
| `extract_netlist(source, module?)` | `aelm analyze netlist --stdin --json [--module <m>]` | Net connectivity graph |
| `analyze_connectivity(source, module?)` | `aelm analyze connectivity --stdin --json [--module <m>]` | Isolated instances, fan-out — floating-pin checks |
| `diff_circuits(before, after)` | (no direct CLI subcommand; MCP-only) | Structural diff: added/removed/changed instances |

### `extract_bom` output shape

```json
{
  "success": true,
  "data": {
    "bom": [
      {
        "references": ["R1", "R2"],
        "part": "Resistor10k",
        "value": "10k",
        "footprint": "R_0603",
        "mpn": "RC0603FR-0710KL",
        "manufacturer": "Yageo",
        "datasheet": "https://...",
        "custom": { "akizuki_code": "I-08494" },
        "quantity": 2
      }
    ],
    "total_unique_parts": 1,
    "total_components": 2
  }
}
```

- Grouped by `(part, value)` — a 10k and a 100k resistor of the same `part`
  type are separate BOM lines, never merged
- `mpn`/`manufacturer`/`datasheet`/`custom` are only present when the
  part's `metadata {}` block defines them — absent, not `null`, when unset
- `custom` only ever contains real `metadata {}` entries; a virtual field
  (one that only exists via a `format` string, no metadata/param source of
  its own) never appears here
- CLI has a `--format csv|json` flag (`aelm analyze bom --format csv`) that
  produces `Reference,Part,Value,MPN,Manufacturer,Datasheet,Quantity` —
  useful for a purchasing spreadsheet; the MCP tool always returns JSON

### `extract_netlist` output shape

```json
{
  "success": true,
  "data": {
    "module": "MyCircuit",
    "nets": [
      { "name": "VCC", "electrical_type": "Power", "pins": ["U1.vdd", "C1.p1"] }
    ]
  }
}
```

- `name` prefers an explicit named net, then a port name, then a
  synthesized `N$<label>` from the alphabetically-first pin
- `electrical_type` is omitted (not `null`) when it cannot be resolved from
  any member pin
- `pins` lists only `instance.pin` members, sorted; named-net/port pseudo-members
  are excluded from the list itself (they only feed `name` resolution)
- Only nets with >= 2 members are emitted — see "floating pin" note above

### `diff_circuits` output shape

```json
{
  "added_instances": ["C5"],
  "removed_instances": ["R9"],
  "changed_instances": [{ "instance": "U1", "from": "LM358", "to": "TL072" }],
  "connection_count_before": 42,
  "connection_count_after": 44
}
```

- Instance-level diff only (added/removed/type-changed by instance name) —
  it does not diff individual net membership or placement
- `changed_instances` fires only when the part `type_name` itself changed
  for the same instance name (e.g. a part swap), not for value/param edits

---

## Common Mistakes

- **Expecting `mpn`/`manufacturer` without a `metadata {}` block** — BOM
  procurement fields come exclusively from the `part {}` definition's
  `metadata { mpn: ... manufacturer: ... datasheet: ... }`. If the part
  definition has no `metadata {}`, those keys are simply absent from the
  BOM entry (not an error) — add `metadata {}` to the part, not the
  instance, to fix.
- **Using `fields {}` display values instead of `metadata {}` for BOM data**
  — `fields {}` controls what's drawn on the schematic; `extract_bom` reads
  from `metadata {}`, not from resolved/virtual field values. A field that
  only exists via a `format` string is display-only and never reaches the
  BOM.
- **Calling `extract_netlist` to find a floating pin** — a net needs >= 2
  members to appear at all; a single unconnected pin produces no net entry
  and is silently invisible. Use `analyze_connectivity` instead.
- **Calling `extract_bom` twice and diffing by hand** — use `diff_circuits`
  directly; it already computes added/removed/changed instances and
  connection counts in one call.
- **Assuming `extract_bom` is module-scoped by default** — it defaults to
  the whole project (all modules); pass `module: "<Name>"` explicitly to
  restrict to one module, mirroring `extract_netlist`'s single-module
  default only when you actually want a per-module BOM.

---

## Output Usage Patterns

- **Procurement** — call `extract_bom`, then either hand the `bom[]` array
  to the user directly or request `aelm analyze bom --format csv` for a
  spreadsheet-ready file (references joined, one row per part/value group)
- **PCB design handoff** — call `extract_netlist` for the connectivity graph
  a PCB tool needs; combine with `extract_bom` for the parts list, since PCB
  import typically wants both (netlist for ratsnest, BOM for placement/DFM)
- **Revision comparison** — call `diff_circuits(before, after)` with the two
  full `.aelm` source texts; report `added_instances`/`removed_instances`
  first (structural changes), then `changed_instances` (part swaps), then
  the connection-count delta as a sanity check that wiring wasn't silently
  dropped
- **Floating-pin / connectivity audit** — call `analyze_connectivity`
  alongside `extract_netlist`; netlist shows what *is* connected,
  connectivity analysis shows what *isn't*
