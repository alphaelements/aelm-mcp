---
name: style-control
description: "Control visual appearance of aelm schematics via .astyle stylesheets, inline style{} blocks, and fields{} display overrides. Triggers on 'change color', 'hide pin numbers', 'show pin numbers', 'style the schematic', 'stylesheet', 'field display', 'label position', 'MPN label', '色を変える', 'ピン番号を表示', 'スタイル調整', 'ラベル位置', 'フィールド表示', or when a rendered circuit needs decoration/label changes rather than placement/wiring edits."
user-invocable: true
---

# Style Control

Control the **visual appearance** of an aelm schematic: stroke/fill colors,
line widths, pin name/number visibility, and which per-instance data fields
(designator, value, MPN, custom metadata) are drawn and where. This skill is
for decoration and field-display edits — not for moving/rotating/rewiring
instances (see `circuit-layout` for that) and not for defining new parts
(see `part-library`).

## When to Use

- User asks to change color, line width, opacity, or visibility of
  components, wires, grid, background, or text
- User asks to show/hide pin numbers or pin names on one or more instances
- User asks to show/hide/reposition a field label (designator, value,
  type_name, MPN, manufacturer, or a custom metadata field) on an instance
- `analyze_geometry` or a visual render shows overlapping field labels and
  the fix is a `fields {}` offset/anchor change, not a placement change
- User wants a project-wide theme (`.astyle` file) vs. a one-off instance
  highlight (inline `style {}`)

## Prerequisites

Before writing any style or fields syntax, load the DSL ground truth — this
skill does not restate DSL syntax:

```
get_dsl_reference(topic: "style")
```

The `aelm` MCP server must be connected (verify with any tool call, e.g.
`list_parts`). Style/fields tools operate on the full `.aelm` source text —
read the current source first if you don't already have it.

---

## Decision Rules

### 1. `pin_numbers` lives in `.astyle` / `style{}` — never in `fields {}`

**This is the single most important rule in this skill.** Pin pad-number
display (`@1`, `@2`, ...) is controlled exclusively through the stylesheet
layer — a `.astyle` selector or an instance-level inline `style { ... }`
block — using the `pin_numbers` property:

```astyle
/* my-board.astyle */
#IC1 { pin_numbers: true; }
#IC2 { pin_numbers: true; }
```

or inline:

```aelm
instances {
    IC1: SomeIC place: (0, 0) style { pin_numbers: true; }
}
```

**`fields {}` has no `pin_numbers` key.** There is no `pin_numbers:` property
inside a part-level or instance-level `fields { ... }` block — attempting to
write one is not a recognized field ID (`designator`, `value`, `type_name`,
`footprint`, `mpn`, `manufacturer`, `datasheet`, `description`, or a custom
`metadata{}` key) and will not do what the user wants. If a user asks to
"show pin numbers" and you reach for `fields {}`, stop — the answer is a
`.astyle`/`style{}` rule instead.

### 2. `pin_numbers` (pad number) vs `show_pin_labels` (pin name) are different features

These two are easy to conflate because both affect text drawn next to a pin,
but they control different things and live in different places:

| Feature | Controls | Where declared | Values |
|---|---|---|---|
| `pin_numbers` | Pad/pin **number** (`@1`, `@2`, ...) | `.astyle` selector or instance `style {}` | `true` / `false` |
| `pin_labels` | Same as `show_pin_labels` below, but settable from `.astyle`/`style{}` as a cascade override | `.astyle` selector or instance `style {}` | `true` / `false` |
| `show_pin_labels:` | Pin **name** (e.g. `sclk`, `vcc`) | Instance-level hint in `instances {}`, alongside `place:`/`rot:` | `true` / `false` |

`show_pin_labels: false` on an instance in `instances {}` is the DSL hint
form (same syntactic position as `place:`/`rot:`/`mirror:`); `pin_labels` in
a `.astyle`/`style{}` block is the stylesheet-cascade form of the same
underlying toggle. Both end up hiding/showing pin **names**, not pad
numbers. Do not reach for `show_pin_labels` when the user says "pin number"
— confirm which one they mean if the wording is ambiguous ("number" vs
"name"/"label").

### 3. `fields {}` vs `.astyle` — what each layer controls

| You want to change | Use |
|---|---|
| Whether a field is shown/hidden at all | `fields { <id>: { visible: true/false } }` |
| Where a field label sits (`offset`, `anchor`) | `fields { <id>: { offset: (dx,dy), anchor: ... } }` |
| A composed multi-field label (`format:`) | `fields { <id>: { format: "..." } }` |
| Font size/weight/color of a field label | Either: `fields {}` decoration keys, **or** `.astyle` `fields.<id>.color` / `fields.<id>.font_size` / `fields.<id>.font_weight` selector rule (decoration only — see rule 4) |
| Component stroke/fill color, line width, opacity | `.astyle` selector (`*`, `TypeName`, `#Id`) or instance `style {}` |
| Pin name visibility | `show_pin_labels:` instance hint, or `.astyle`/`style{}` `pin_labels` |
| Pin **number** visibility | `.astyle`/`style{}` `pin_numbers` — **not** `fields {}** |
| Wire/grid/background/net-label appearance | `.astyle` pseudo-element selector (`wire`, `grid`, `background`, `net_label`, ...) |

`fields {}` is exclusively about **structural placement and content** of
per-instance data labels (designator, value, MPN, custom metadata).
`.astyle`/inline `style {}` is about **decoration** of both components and
fields, plus everything `fields {}` cannot touch (pin numbers, wire color,
grid, background).

### 4. Stylesheets only control decoration, never structure

A `.astyle` rule that tries to set a structural `fields.*` property
(`visible`, `offset`, `anchor`, `format`) is rejected with a `W_STYLE_001`
warning and ignored — only `fields.<id>.color`, `fields.<id>.font_size`, and
`fields.<id>.font_weight` are valid from a stylesheet. If a user wants a
field shown/hidden or repositioned, that must go in the part's or instance's
own `fields {}` block in the `.aelm` source, not in `.astyle`.

### 5. Instance-level `fields {}` override — when to use it

Use an instance-level `fields {}` block (inside `instances { INST: Part
... fields { ... } }`) instead of editing the part-level default when:

- Only one or a few instances of a part need a different field shown (e.g.
  one specific transistor needs its `rating` metadata visible, but other
  instances of the same part should not)
- A label collides with a neighboring instance or wire and needs a one-off
  `offset`/`anchor` nudge — do not change the part-level default just to fix
  one instance's collision
- Prototyping a field layout before deciding whether to promote it to the
  part-level default (part-level = shared by every instance of that part)

Unspecified properties on an instance override still inherit from the
part-level `fields {}` declaration, which in turn inherits from the builtin
defaults — you only need to write the properties you are actually changing.

### 6. Inline `style {}` vs external `.astyle` — when to use each

| Use case | Use |
|---|---|
| Project-wide consistent theme | External `.astyle` file (`* {}`, `TypeName {}`, `#Id {}` selectors) |
| One specific instance standing out (e.g. debug highlight) | Inline `style {}` on that instance, or a `.astyle` `#Id` rule |
| Markdown-embedded ` ```aelm ` snippet | Inline `style {}` only — external `.astyle` files cannot be referenced from a markdown embed |
| Quick prototyping before committing to a stylesheet | Inline `style {}` |

Cascade priority (highest first): instance inline `style {}` > module-level
`style {}` > external `.astyle` file > pseudo-element/engine defaults. Within
one level, `#Id` > `TypeName` > `*`.

---

## MCP Tool Mapping

| Task | MCP tool | Equivalent CLI |
|---|---|---|
| Render current styling for inspection | `render_svg(source)` / `render_png(source)` | `aelm export-png` |
| Compare light vs dark theme rendering | `preview_style(source, theme)` | `aelm pipeline --stdin --stages render --theme <light\|dark>` |
| Re-check after a style/fields edit | `validate(source)`, `analyze_geometry(source, findings_only: true)` | `aelm check`, `aelm analyze geometry` |
| Confirm BOM still reflects field changes | `extract_bom(source)` | `aelm analyze bom` |
| Set field display (MPN, value, etc.) | `set_field_display(source, instance, field, display)` | — |
| Auto-suggest field label positions | `suggest_field_placement(source, instance)` | — |

`preview_style` renders the given theme as the baseline and the *opposite*
theme as the comparison variant (light baseline -> dark variant, and vice
versa) — it is a light/dark comparison tool, not a way to preview an
`.astyle` file against a no-style baseline. To confirm a `.astyle` change
took effect, re-render the same theme before and after the edit with
`render_svg`/`render_png` instead.

There is no dedicated MCP tool for authoring/validating `.astyle` syntax
directly — style and fields changes are edits to the `.aelm`/`.astyle` text
itself; verify them by rendering (`render_svg`/`render_png`) and checking for
`W_STYLE_001`/`W_FIELD_001` diagnostics via `validate`.

---

## Common Mistakes

- **Writing `pin_numbers:` inside `fields {}`** — it does not exist there;
  pin numbers are a `.astyle`/`style{}` property (rule 1). This is the exact
  mistake made against `eload.aelm` before this skill existed.
- **Confusing `show_pin_labels` (pin *name*) with `pin_numbers` (pin *pad
  number*)** — verify which one the user means before writing the fix
  (rule 2).
- **Reaching for a `.astyle` rule to move or hide a field label** — structural
  field properties (`visible`, `offset`, `anchor`, `format`) are rejected
  from `.astyle` with `W_STYLE_001`; only `fields {}` in the `.aelm` source
  can set them (rule 4).
- **Editing a part-level `fields {}` default to fix one instance's label
  collision** — this changes every instance of that part; use an
  instance-level override instead (rule 5).
- **Using inline `style {}` for a project-wide theme** — it only applies to
  one instance; use an external `.astyle` file so the rule applies
  consistently and survives future instance additions.
- **Assuming `preview_style` diffs styled vs. unstyled** — it diffs light vs.
  dark theme of the *same* source; use before/after `render_svg` calls to
  confirm a `.astyle` edit's actual effect.

## Examples

### Show pin pad numbers on specific ICs (the eload.aelm case)

```astyle
/* eload.astyle */
#IC1 { pin_numbers: true; }
#IC2 { pin_numbers: true; }
#MCU { pin_numbers: true; }
```

### Hide pin names on a dense connector, but keep numbers visible on one pin

```aelm
instances {
    J2: Connector8 place: (10, 0) show_pin_labels: false
        style { pin_numbers: true; }
}
```

### Show a custom metadata field only on one instance, offset to avoid overlap

```aelm
instances {
    QA: TK15A20D place: (40, 40) fields {
        rating: { visible: true, offset: (5, 2), anchor: left_top }
    }
}
```

### Project-wide decoration theme plus a single highlighted instance

```astyle
/* board.astyle */
* {
    stroke_color: #333333;
    stroke_width: 0.3mm;
}
Resistor {
    stroke_color: #0000ff;
    fill_color: #cce0ff;
}
#R1 {
    stroke_color: #ff0000;
    opacity: 0.6;
}
```

### Verify a style edit actually took effect

```
render_svg(source_before)   // baseline
render_svg(source_after)    // after adding #IC1 { pin_numbers: true; }
validate(source_after)      // confirm no W_STYLE_001/W_FIELD_001 diagnostics
```
