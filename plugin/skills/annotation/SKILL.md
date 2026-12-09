---
name: annotation
description: "Add non-electrical annotations to an aelm schematic: text notes, design calculations, LaTeX math, data plots, or embedded figures/shapes. Triggers on 'add a note', 'design calculation', 'show the formula', 'plot the waveform', 'add a diagram/image', 'annotate', 'design memo', 'メモを追加', '計算', '数式', 'プロット', 'グラフ', '図を追加', '注釈', or when a schematic needs explanatory/decorative content that carries no electrical meaning."
user-invocable: true
---

# Circuit Annotations

Non-electrical annotation content that rides alongside an aelm schematic:
**notes** (text), **calcs** (interactive design calculations), **math**
(inline LaTeX typesetting inside notes), **plots** (data/function curves),
and **figures** (shapes, lines, images). All five are pure decoration — DRC
and routing ignore them entirely. This skill is for *what to annotate with*;
it is not for moving/wiring real parts (`circuit-layout`) or for styling
colors/pin-number visibility (`style-control`).

## When to Use

- User wants to leave a **design memo**, **TODO**, or explanation on the
  schematic that has no electrical effect
- User wants a **design calculation** shown on the canvas that recomputes
  when a value is edited (voltage divider, filter cutoff, current limit)
- User wants a **formula or equation** typeset and displayed, standalone or
  embedded in a note
- User wants a **waveform**, **characteristic curve**, or **captured data**
  (CSV/oscilloscope export) plotted on the schematic
- User wants an **embedded image/SVG**, a decorative shape, a grouping box,
  a callout arrow, or an alignment guide
- User uses ambiguous words like "show the math" or "explain this" — clarify
  which of the five they mean before writing DSL (see Decision Rules below)

## Prerequisites

Before writing any annotation DSL syntax, load the DSL ground truth — this
skill does not restate DSL syntax:

```
get_dsl_reference(topic: "dsl/module")
```

The `aelm` MCP server must be connected (verify with any tool call, e.g.
`list_parts`). Annotation tools operate on the full `.aelm` source text —
read the current source first if you don't already have it.

---

## Decision Rules

### 1. Which of the five? — the master decision table

This is the single most important table in this skill. Match the user's
intent to exactly one primitive before writing anything:

| User wants... | Primitive | Block | Re-evaluates on edit? | Electrical semantics? |
|---|---|---|---|---|
| Free text: memo, TODO, caption, title | **notes** | `notes { }` | No | None |
| A formula that recomputes from an editable value | **calcs** | `calcs { }` | Yes (`var`/`formula` live re-evaluate) | None |
| A standalone equation display (no live variables) | **math** (inside a `note`) | `notes { N: note "$...$" }` | No | None |
| Measured/simulated data or a function curve on axes | **plots** | `plots { }` | No (static trace, unless calc-driven) | None |
| An image, decorative shape, grouping box, callout arrow | **figures** | `figures { }` | No | None |

Decision flow, in order:

1. **Does it need editable/live variables that recompute a result?**
   → `calcs {}` (a resistor-divider `Vout`, a filter `fc`, a current limit).
   Not `math` — `math` fences render a fixed expression, they do not carry
   an editable `var`.
2. **Is it a bare equation/formula with no interactivity, possibly mixed
   with prose?** → `math` — write it as a `$...$` fence inside a `notes {}`
   body. There is no separate top-level `math {}` block; math is always
   hosted inside a note.
3. **Is it data (measured, simulated, or a function of x) that belongs on
   X/Y axes?** → `plots {}`. If the values come from a `calcs {}` block,
   the plot's trace expressions can reference calc identifiers directly
   (calc-driven trace) — still `plots {}`, not `calcs {}`.
4. **Is it an image, a geometric shape, a line/arrow, or a grouping box with
   no text content of its own?** → `figures {}`. (`figure_text` inside
   `figures {}` is for short decorative labels tied to a shape — free-form
   commentary still belongs in `notes {}`.)
5. **Everything else (plain explanatory text)** → `notes {}`, the default
   annotation primitive.

### 2. `notes {}` — three forms, only the block form is fully featured

| Form | Position | Multi-line | `place:`/`style{}` |
|---|---|---|---|
| Block-form `notes { N1: note "..." place: (x,y) }` | Author-specified | Yes (bracket-block body) | Yes |
| Inline on instance `R1: Resistor ... note: "..."` | Auto (above designator) | No | No |
| Inline on connection `R1.p2 -> R2.p1 note: "..."` | Auto (wire midpoint) | No | No |

Reach for the block form whenever the user needs positioning control,
multi-line content, or a `$...$` math fence. Use an inline form only for a
short one-line callout that should auto-follow its instance/wire.

### 3. `calcs {}` — `var` vs. `formula`

- `var` is an **editable input** (`R: var 10k type: Ohm`) — a box the author
  can tweak directly on the canvas.
- `formula` is a **derived, read-only result** (`fc: formula "1 / (2*pi*R*C)"`)
  that re-evaluates whenever any referenced `var`/`formula`/instance
  parameter changes. `display:` supplies the LaTeX template for how the
  result is shown (defaults to `"ID = {ID}"` if omitted).
- A formula can reference other formulas, `var`s, and real instance
  parameters (`R1.resistance`) — this is the main way to tie a canvas-visible
  computed value to an actual placed part's value.

### 4. `plots {}` — three trace sources, pick based on data origin

| Trace source | When |
|---|---|
| `y = <expression>` (function trace) | The user describes a mathematical relationship (a transfer function, a sine wave) |
| `source: "file.csv"` + `x.col`/`y.col` | The user has captured/measured data in a CSV file |
| `samples: [(x,y), ...]` (inline) | A small hand-entered dataset that should ship inside the `.aelm` source, no external file |

`x.range` is mandatory for function/sample traces (`E_PLOT_RANGE` otherwise).
Use `log: true` on an axis for Bode/impedance/frequency-response plots that
span multiple decades.

### 5. `figures {}` — shape category first, then the specific primitive

| Category | Primitives |
|---|---|
| Closed shape | `figure_rect`, `circle`, `ellipse`, `triangle`, `polygon` |
| Open shape / line | `line`, `polyline`, `arc`, `arrow` |
| Text label tied to a shape | `figure_text` |
| Curve from an expression in `t` | `parametric` |
| Repeated copies (rotational or grid) | `pattern` |
| Reflected copy | `mirror` |

An embedded raster/vector **image** is not one of the 13 geometric
primitives above — if the user specifically means "paste in an existing
image/SVG asset" (not draw a new shape), check whether the project already
has an image-embed mechanism before improvising a `figure_rect` placeholder;
consult `get_dsl_reference(topic: "dsl/module")` for the current supported form
rather than assuming.

### 6. Confirm ambiguous requests before writing DSL

"Show the math" and "explain this" are commonly ambiguous between `notes`
(prose explanation), `math` (a fixed equation), and `calcs` (a live,
editable calculation). When the user's wording does not make the choice
obvious, ask which one they mean — do not guess and write the wrong
primitive, since notes/math/calcs/plots/figures are not interchangeable and
migrating between them later means re-authoring the block by hand.

---

## MCP Tool Mapping

| Task | MCP tool | Equivalent CLI |
|---|---|---|
| Load notes/calc/math/plot/figure DSL syntax before authoring | `get_dsl_reference(topic: "dsl/module")` | `aelm docs dsl` |
| Evaluate a `calcs {}` block's live formula results | `evaluate_calc(source)` | `aelm pipeline --stdin --stages parse,render --json` |
| Validate diagnostics (`E_PLOT_*`, `E_FIG_*`) | `validate(source)` | `aelm check` |
| Render the annotated schematic for visual inspection | `render_svg(source)` / `render_png(source)` | `aelm export-png` |

`evaluate_calc` runs the render stage and surfaces the evaluated calc/plot
data (not just a syntax check) — use it whenever you need to confirm a
`formula`'s numeric result, not just that the DSL parses.

---

## Common Mistakes

- **Reaching for `math` when the user wants a live calculation** — `math`
  fences render a fixed expression string; they never re-evaluate. If the
  user wants to tweak `R` and see `fc` update, that is `calcs {}` (rule 1/3).
- **Writing a top-level `math {}` block** — there is no such block; math
  fences (`$...$`) only exist inside a `note` body (rule 1, item 2).
- **Escaping backslashes in math fences** — string literals decode `\n`,
  `\\` and `\"` only outside `$...$` fences; inside a fence backslashes are
  verbatim, so write `"$\frac{1}{2}$"` with a single backslash, not
  `"$\\frac{1}{2}$"`.
- **Putting measured/CSV data in `figures {}` as a hand-drawn polyline**
  instead of `plots {}` — plots give you axes, ticks, decimation (LTTB for
  >2000 points), and log-scale support that figures do not (rule 4).
  Conversely, a decorative sine-wave sketch with no axes is a `figures {}`
  `parametric` curve, not a `plots {}` function trace.
  \- Both exist for a reason: use `plots` when axes/ticks/units matter, use
  `figures parametric` for a pure visual squiggle.
- **Forgetting `x.range` on a function/sample plot trace** — raises
  `E_PLOT_RANGE`; CSV-only plots may omit it (auto-fits to data extents).
- **Assuming an image can be pasted directly as a `figures {}` primitive**
  without checking current DSL support — verify via
  `get_dsl_reference(topic: "dsl/module")` rather than assuming (rule 5).
- **Guessing between notes/math/calcs on an ambiguous request** — confirm
  with the user first (rule 6); the five primitives are not freely
  interchangeable after the fact.

## Examples

### Design memo (plain text note)

```aelm
notes {
    N_TODO: note "TODO: verify decoupling cap placement before layout"
        place: (0, -10)
}
```

### Live design calculation (voltage divider)

```aelm
calcs {
    R1: var 10k type: Ohm place: (-2, -5) label_pos: below
    R2: var 4.7k type: Ohm place: (8, -5) label_pos: below

    Vout: formula "Vin * R2 / (R1 + R2)"
        display: "$V_{out} = {Vout}$ V"
        place: (18, -5)
}
```

### Standalone equation display (no live variables)

```aelm
notes {
    N_QUAD: note "Quadratic: $x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}$"
        place: (0, 0)
        style { font_size: 3.0; }
}
```

### Frequency-response plot driven by a calc

```aelm
calcs {
    R: var 10k type: Ohm
    C: var 100n type: Farad
    fc: formula "1 / (2 * pi * R * C)"
}

plots {
    BODE_MAG: plot {
        place: (0, 8)
        size: (30, 15)
        x: { range: 1 .. 100000, label: "f [Hz]", log: true, grid: true }
        y: { range: -40 .. 5,    label: "Gain [dB]", grid: true }
        traces {
            mag: y = 20*log(1 / sqrt(1 + (x/fc)^2)) label: "|H(f)|"
        }
    }
}
```

### Grouping box + callout arrow (figures)

```aelm
figures {
    GROUP: figure_rect place: (0, 0) size: (20, 12)
        style { stroke_color: "#0066cc"; fill_color: "#e8f0ff"; }
    CALLOUT: arrow from: (25, 6) to: (20, 6)
        style { stroke_color: "#cc0000"; }
}
```

### Verify an annotation edit actually took effect

```
validate(source)         // confirm no E_PLOT_*/E_FIG_* diagnostics
evaluate_calc(source)     // confirm calc/plot values evaluate as expected
render_svg(source)        // visually confirm the annotation as intended
```
