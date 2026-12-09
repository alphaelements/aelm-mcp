---
name: circuit-layout
description: "Place, rotate, mirror, and rewire existing circuit instances with aelm MCP apply_* tools. Triggers on 'move component', 'reposition', 'fix layout', 'routing congestion', 'rewire connection', 'レイアウト調整', '部品を移動', '配線をやり直す', or when a rendered circuit needs placement/wiring edits rather than a from-scratch design."
user-invocable: true
---

# Circuit Layout

Adjust placement, rotation, mirroring, and wiring of instances in an
**existing** `.aelm` circuit using the aelm MCP `apply_*` tools. This skill
is for targeted layout edits (fix congestion, reposition one block, rewire a
pin) — not for designing a circuit from requirements from scratch.

## When to Use

- User asks to move, rotate, mirror, or reposition an instance
- `render_svg` / `render_png` / `analyze_geometry` reports routing congestion
  or overlapping labels and the fix is a placement change
- User asks to rewire a connection, add/delete a wire, or adjust waypoints
- A signal net's label position collides with a wire or another instance

## Prerequisites

Before making placement decisions, load the DSL ground truth — this skill
does not restate DSL syntax:

```
get_dsl_reference(topic: "dsl/placement")
get_dsl_reference(topic: "patterns")
```

The `aelm` MCP server must be connected (verify with any tool call, e.g.
`list_parts`). Layout tools operate on the full `.aelm` source text or a file
path — read the current source first if you don't already have it.

---

## Decision Rules

### 1. Pin-relative placement is the default

Anchor exactly **one** key component (the largest IC, the main transistor,
the system-under-design block) with an absolute `place: (x, y)`. Place every
other instance **pin-relative** to that anchor or to an already-placed peer:
`place: INST.pin(dx, dy)`. Do not scatter multiple absolute coordinates —
moving the anchor should carry its whole neighborhood along with it.

Only fall back to a second absolute `place:` for components that are
genuinely independent of the anchor (e.g. a separate power-input block on
the opposite side of the sheet). Even then, treat that component as a new
local anchor and place everything near it pin-relative from there on.

### 2. Offset selection when pin pitch is tight

IC and connector symbols pack pins at 1 grid unit apart. A naive small
offset (e.g. `(2, 0)`) on every pin produces overlapping labels and wires
that immediately collide with the next pin's stub. Real-world tuning (from
`circuits/hw-jig-03/eload.aelm`, a dense multi-IC buffer board) converged on:

- **Input-side labels** (net taps facing away from the IC body, e.g. left
  side of a left-to-right signal flow): `place: IC.pin(-10, 0)` — 10 grid
  units clears the label text plus routing lane.
- **Output-side labels** (right side, label text needs to face back toward
  the IC): `place: IC.pin(14, 0) rot: 180` — note the `rot: 180` so the
  label text reads correctly pointing back at the pin, not away from it.
- These constants (`-10`, `14`) are for a specific IC body width and pin
  count — they are not universal. Start from the IC's rendered body width
  (`get_symbol_info` / `analyze_geometry`) and choose an offset that clears
  the body **plus** one routing lane (typically 2–4 extra grid units beyond
  the body edge). Re-render and check for overlap before committing to a
  value; iterate the offset rather than guessing once and moving on.
- When multiple pins on the same IC side need labels, stack them at
  **2 grid units apart** vertically (matches standard pin pitch spacing used
  in the eload.aelm case) to keep each label readable without touching its
  neighbor.

### 3. `label_only: true` — when to use it

Use `label_only: true` on a `nets { NAME: signal { label_only: true } }`
declaration when a signal should be shown as a **name label on each tap**
instead of being physically wire-routed end-to-end. This is the correct
choice for:

- Bus-style or many-fanout signals (MCU GPIO to buffer IC inputs, I2C
  SDA/SCL, ALERT lines, ADC monitor lines) where physical routing between
  every pair of taps would create dense, hard-to-follow wire congestion
  across the sheet.
- Any net where the two ends are far apart on the canvas and a literal wire
  would cross unrelated components.
- Net taps used purely for documentation/labeling purposes (e.g. marking a
  test point or contact name) with no intent to route a wire there at all.

Do **not** use `label_only: true` for short, local connections (e.g. a
decoupling cap to its IC's adjacent power pin) — those should stay as normal
physically-routed wires; converting them to label-only removes useful visual
continuity for no congestion benefit.

Once a net has taps at both ends, `apply_move` on either tap's instance
still repositions its label independently — `label_only` does not change how
`place:`/`rot:` apply to the tap, only how the router treats the underlying
connection.

### 4. Power / ground net declaration pattern

Declare shared power/ground rails once in `nets {}`, then place multiple
`net <NetName>` tap instances wherever a flag symbol is needed on the
canvas — do not invent `GND1`/`GND2`/`GND3` instance names for what is
electrically one net:

```
nets {
    VCC_3V3: power  { symbol: power_flag }
    GND: ground     { symbol: gnd_flag }
}
instances {
    V1: net VCC_3V3  place: (10, 4)
    G1: net GND      place: R1.p1(-2, 0)
    G2: net GND      place: R1.p2(2, 0)
}
connections {
    V1.pin -> R1.p1
    R1.p2 -> G2.pin
}
```

Each tap is a normal instance for placement purposes (`place:`/`rot:`/
`mirror:`/`lock:` all apply per-tap). Connect explicitly with `<id>.pin`
rather than the bare net name when you need a specific tap chosen — the bare
net-name shortcut (`R1.p1 -> GND`) resolves to the *nearest* tap by Manhattan
distance, which is fine for simple cases but can surprise you in a dense
layout with many taps on the same net.

---

## MCP Tool Mapping

| Task | MCP tool | Equivalent CLI |
|---|---|---|
| Move an instance to `(x, y)` | `apply_move(source, instance, x, y)` | `aelm apply-move` |
| Rotate an instance 0/90/180/270° | `apply_rotate(source, instance, degrees)` | `aelm apply-rotate` |
| Mirror an instance horizontal/vertical | `apply_mirror(source, instance, axis)` | `aelm apply-mirror` |
| Add a wire between two pins | `apply_add_connection(source, from_pin, to_pin)` | `aelm apply-add-connection` |
| Delete a wire | `apply_delete_connection(source, from_pin, to_pin)` | `aelm apply-delete-connection` |
| Find instances missing a `place:` hint | `suggest_placement(source)` | — |
| Group instances | `apply_create_group(source, name, members)` | `aelm apply-create-group` |
| Ungroup | `apply_ungroup(source, name)` | `aelm apply-ungroup` |
| Promote group to block | `apply_promote_group(source, name)` | `aelm apply-promote-group` |
| Auto-position field labels | `suggest_field_placement(source, instance)` | — |
| Preview with style applied | `preview_style(source, style)` | `aelm preview-style` |
| Re-check after edits | `validate(source)`, `analyze_geometry(source, findings_only: true)` | `aelm check`, `aelm analyze geometry` |
| Visual confirmation | `render_svg(source)` / `render_png(source)` | `aelm export-png` |
| Batch render (multi-sheet) | `render_batch(sources)` | — |

**No MCP tool exists for these — CLI only.** Use the `Bash`/CLI form
directly; do not attempt to call these as MCP tools, they are not
registered on the MCP server (confirmed against
`aelm-mcp/docs/cli-mcp-parity.md`):

| Task | CLI (only) |
|---|---|
| Change lock level | `aelm apply-lock` |
| Move a wire endpoint to a different pin | `aelm apply-wire-reconnect` |
| Set/clear routing waypoints on a wire | `aelm apply-update-waypoints` |
| Toggle a note's visibility | `aelm apply-toggle-note-visibility` |

All MCP `apply_*` tools return the modified source directly — always
re-read the returned source before issuing the next `apply_*` call so edits
chain correctly instead of operating on stale text. See
`get_dsl_reference(topic: "cli")` for exact CLI argument shapes.

### Spacing Guidelines

| Component | Typical spacing |
|---|---|
| 2-terminal passive (R, C, L) | 4–6 grid units between instances |
| Small IC (4–8 pins) | 8–12 grid units from neighbors |
| Medium IC (14–28 pins) | 12–18 grid units from neighbors |
| Large IC (40–60+ pins) | 20–30 grid units from neighbors |
| Net tap (power/GND flags) | 3–4 grid units from the pin they connect to |
| Signal-net label tap (input side) | ~10 grid units from the source pin (clears body + label text) |
| Signal-net label tap (output side, `rot: 180`) | ~14 grid units from the source pin (label reads back toward the pin) |
| Decoupling caps | 4–6 grid units from the power pin they serve |
| Stacked labels on the same IC side | 2 grid units apart (matches pin pitch) |

If `render_svg`/`render_png`/`aelm layout` reports a routing failure or
`analyze_geometry` flags label overlap, the fix is almost always **more
spacing near the reported instance**, not a routing-engine retune. Increase
by 4–6 grid units and re-render.

---

## Common Mistakes

- **Scattering absolute `place:` coordinates** across many instances instead
  of anchoring one component and placing the rest pin-relative — makes the
  whole layout brittle to future moves.
- **Reusing a tight offset from a small IC on a wide IC** — offsets like
  `(-10, 0)`/`(14, 0)` above are tuned to one specific package width; always
  check the target IC's actual body width before reusing a constant.
- **Forgetting `rot: 180` on output-side (right-facing) labels** — without
  it the label text points away from the pin instead of back toward it,
  reading backwards.
- **Physically wiring high-fanout/long-distance signal nets** instead of
  using `label_only: true` — produces unreadable wire congestion; see rule 3.
- **Inventing `GND1`/`GND2`/`GND3` instance names** for one electrical
  ground net — use `nets { GND: ground {} }` + multiple `net GND` taps
  instead (see rule 4).
- **Calling `apply_move`/`apply_rotate` repeatedly on stale source text** —
  each `apply_*` call returns the modified source; feed that forward into
  the next call instead of re-issuing edits against the original text.
- **Skipping `validate`/`analyze_geometry` after a batch of layout edits** —
  DRC and geometry issues introduced by a move (e.g. a new overlap) are
  cheaper to catch immediately than after several more edits stack on top.

## Examples

### Fix a routing congestion warning by increasing spacing

```
render_svg(source)                          // observe routing failure near U1/U2
apply_move(source, "U2", x_new, y_new)       // move U2 6 grid units further from U1
validate(source_after_move)
render_svg(source_after_move)                // confirm congestion cleared
```

### Convert a dense point-to-point signal bus to label-only routing

```
nets {
    SDA: signal { label_only: true }
    SCL: signal { label_only: true }
}
instances {
    S1: net SDA place: MCU1.sda(-10, 0)
    S2: net SDA place: SENSOR1.sda(-10, 0) rot: 180
}
```

### Reposition an output-side label to clear overlap

```
apply_move(source, "LBL_GA", ic_x + 14, pin_y)
apply_rotate(source_after_move, "LBL_GA", 180)
analyze_geometry(source_after_rotate, findings_only: true)
```
