---
name: aelm-geometry-debug
description: "Use the `analyze_geometry` MCP tool to machine-check Aelm rendering/hit-test invariants (grid alignment, label/text interference, wire interference, bbox consistency, place-centre consistency, hit-test padding, DRC-geometry cross-reference) instead of guessing from an SVG/PNG render. Reach for this when a circuit looks visually broken, labels or text seem to overlap, wires/pins look misaligned to the grid, an instance is hard to click/select, or you need structured Findings (not just a picture) before or after editing an Aelm circuit. Triggers: '干渉', '干渉調査', 'レンダリング検証', 'グリッドずれ', 'グリッド揃ってるか', 'hit-test', 'geometry', 'findings', 'analyze_geometry', 'ジオメトリ解析', '図が崩れている', 'ラベルが重なる', 'ラベルの重なり', '当たり判定', 'クリックできない'."
user-invocable: true
---

# aelm-geometry-debug — `analyze_geometry` MCP tool usage

## Who this is for

You are an AI talking to an MCP server (`aelm-mcp`) to design, review, or debug
Aelm circuits. You have **no shell and no local `aelm` binary** — every
interaction with Aelm goes through MCP tool calls. This skill teaches you how
to use the `analyze_geometry` tool call to machine-verify rendering and
hit-test invariants, instead of eyeballing an SVG/PNG that `render_svg` /
`render_png` gives you.

> This skill is **not** the same as the aelm-repo development skill of the
> same name (`aelm-geometry-debug` under `~/.claude/skills/` in the aelm
> repository). That one teaches repo developers to run the local `aelm`
> binary's `analyze geometry` CLI subcommand directly. This one teaches an MCP
> client to call the `analyze_geometry` **tool**, with JSON arguments, over
> the MCP protocol. Different audience, different repo, different content —
> do not conflate the two.

## When to reach for this tool

`validate` (the `aelm check --stdin --json` wrapper) tells you whether a
circuit is **electrically/structurally** sound — DRC rule violations,
unconnected pins, netlist problems. It says nothing about whether the circuit
**renders and hits-tests correctly** — whether labels overlap, whether pins
land off-grid, whether a tiny symbol is impossible to click.

Use `analyze_geometry` when:

- A rendered circuit (from `render_svg` / `render_png`) looks visually wrong
  and you want a structured, machine-checked reason instead of guessing from
  pixels.
- You suspect two labels, or a label and a wire, are overlapping
  ("図が崩れている", "ラベルが重なる").
- You want to confirm pins/wires land on the drafting grid after placing or
  moving instances.
- You want to confirm a small symbol will still be clickable (hit-test
  padding) before shipping a design.
- You want a zero-findings gate before declaring a circuit "done" — a
  pass/fail check that doesn't require a human to look at an image.
- `validate` already passed (no DRC errors) but you still want to check
  rendering/interactive quality, which `validate` does not cover at all.

Do **not** use it as a substitute for `validate` — it does not run DRC checks
itself (see `drc-geometry-crossref` below for how the two relate).

## The tool call

```json
{
  "tool": "analyze_geometry",
  "arguments": {
    "source": "# aelm-version: 0.6.0\npart Resistor {\n    pins {\n        a: passive @1\n        b: passive @2\n    }\n    symbol: resistor\n}\nmodule Demo {\n    instances {\n        R1: Resistor place: (0, 0)\n    }\n}\n"
  }
}
```

The `source` must be a complete, parseable Aelm document — the same text you
would pass to `parse` / `validate`. In particular it needs the
`# aelm-version:` header (missing it is `E_VERSION_001`, a hard parse error
since v0.3.0) and a definition for every `part` the module instantiates. A
source that fails to parse returns a tool error, not a report.

### Arguments

| Argument | Type | Default | Meaning |
|---|---|---|---|
| `source` | string | — (required) | Aelm circuit source text. |
| `raw` | bool | `false` | Include the raw geometry dump (`shapes`/`texts`/`pins`). |
| `findings_only` | bool | `false` | Return findings only; `interactive_items` becomes `[]`. |
| `severity` | string | `"warning"` | Minimum severity threshold: `hint` \| `info` \| `warning` \| `error`. |
| `check` | array of string | (all checkers) | Restrict analysis to specific checker ids. |
| `module` | string | (first module) | Restrict analysis to one module by name. |

The response is the standard `{ success, data, diagnostics }` envelope. `data`
is a `GeometryReport`:

| `data` field | Present | Meaning |
|---|---|---|
| `source` | always | Echo of the analyzed source label. |
| `raw` | only when `raw: true` | `{ shapes, texts, pins }` — the raw drawn/interactive geometry. |
| `interactive_items` | always | Array; `[]` (empty, not missing) when `findings_only: true`. |
| `findings` | always | Array of `Finding` — the main payload, see below. |

If the source fails to parse, the tool call itself returns an error result
(`isError: true`) — there is **no** `GeometryReport` envelope to fall back on
in that case. Treat a tool error the same way you would treat a `parse` /
`validate` failure: fix the source syntax first.

## Flag-selection guidance

Decide which flags to set based on what you're actually trying to learn:

- **Default (no optional flags)** — the normal choice. Returns both
  `findings` and `interactive_items`. Use this whenever you just want to know
  "does this circuit have geometry problems, and what are the elements
  involved."
- **`findings_only: true`** — a lean payload for a review gate / CI-style
  pass-fail check. Use this when you only care about the `findings` array
  (e.g. "is it empty") and don't need `interactive_items` at all — smaller
  response, fewer tokens.
- **`raw: true`** — reserve this for an interference deep-dive, when a
  `text-interference` or `line-interference` finding's message and bbox
  aren't enough and you need the full drawn geometry to reason about exact
  overlaps. **This roughly triples the payload size** (measured:
  27,972 B -> 91,111 B on a moderately sized example circuit) and burns
  proportionally more tokens — do not set it by default or "just in case."
- **`severity`** — defaults to `"warning"`, which hides `info`/`hint`-level
  findings. Lower it to `"info"` or `"hint"` when you want to see cosmetic or
  advisory issues too (e.g. a borderline grid deviation that isn't yet a real
  problem). Raise it to `"error"` for a strict "only show me things that are
  definitely broken" pass.
- **`check`** — narrow the run to one or a few checkers when you're chasing
  one specific class of defect (e.g. only `text-interference` while debugging
  overlapping labels). Passing an id outside the 7 valid ids below makes the
  **tool itself return an error** — it is not silently ignored or treated as
  "no findings."
- **`module`** — for multi-module sources, `analyze_geometry` only analyzes
  the **first module** unless you pass `module` explicitly. If your source
  defines more than one module and you don't specify which one, you are
  silently only checking the first — always pass `module` explicitly for
  multi-module sources when you care about a specific one. A `module` name
  that doesn't exist is always a tool error, never an empty-but-successful
  report — and for an ordinary name the error lists the modules that do exist,
  which is the fastest way to recover from a typo.

**Both `severity` and `check` ids are case-sensitive and lowercase.**
`"Warning"` or `"Grid-Alignment"` are rejected as invalid, even though the
`severity` field *inside* a returned `Finding` is capitalized (`"Warning"`).
Send lowercase; read capitalized.

## The 7 valid `check` ids

Exactly these seven ids are valid. Any other string in the `check` array
causes the tool to return an error (never a silent empty-findings result):

| `check_id` | What it flags |
|---|---|
| `grid-alignment` | A pin tip whose coordinate is not a multiple of the drafting grid pitch (default 2.54mm). |
| `text-interference` | Overlapping estimated text bboxes, or a text bbox overlapping another drawn shape — the main check for "labels overlap" / "ラベルが重なる" reports. |
| `line-interference` | A line-like segment (wire/lead) overlapping a shape or text bbox it does not own. |
| `bbox-consistency` | The drawn body geometry and the `InteractiveItem.bbox` for the same owner disagree in extent. |
| `place-centre-consistency` | The centre of the drawn body geometry and the centre of the `InteractiveItem.bbox` for the same owner do not coincide — catches `place:` being interpreted as a corner in one rendering pass and a centre in another. |
| `hit-test-padding` | An item's hit-test bbox is smaller than the minimum clickable half-extent — the check for "this symbol is too small to click." |
| `drc-geometry-crossref` | A DRC/parse diagnostic (e.g. unconnected pin) mapped onto the canvas-coordinate `InteractiveItem`(s) whose source span it overlaps — this is how a `validate` DRC finding gets a physical location on the drawing. |

## Reading a `Finding`

A real `bbox-consistency` finding, verbatim from the tool:

```json
{
  "check_id": "bbox-consistency",
  "severity": "Info",
  "confidence": "measured",
  "message": "InteractiveItem 'R1' bbox is oversized: drawn geometry occupies 0.0% of the bbox",
  "involved": [
    { "owner_id": "R1", "bbox": { "min": { "x": -1.9, "y": -1.9 }, "max": { "x": 1.9, "y": 1.9 } } }
  ]
}
```

- `check_id` — which of the 7 checkers produced this finding (table above).
- `severity` — one of `Hint` < `Info` < `Warning` < `Error` (strict ordering).
  Note the response spells it **capitalized** (`"Warning"`), while the
  `severity` *argument* you send must be lowercase (`"warning"`). The argument
  is a **minimum threshold**: findings below it are omitted from the response
  entirely, not just hidden.
- `confidence` — `"measured"` or `"estimated"`, **independent of severity**.
  `estimated` means a bbox came from a font-size heuristic rather than real
  font metrics. Every `text-interference` finding is `estimated` by
  construction (no font-metrics library is wired in). **Do not treat an
  `estimated` finding as ground truth** — confirm it with `render_svg` before
  acting. Findings from the other checkers are `measured`, derived from exact
  drawn geometry, and can be trusted directly.
- `involved[]` — the elements implicated, each with a `bbox` in canvas mm
  coordinates. Compare two entries' `bbox` values to see how far they overlap.

### `owner_id` is not always an instance name

This is the single most important thing to get right when acting on a finding.
`owner_id` means different things per checker, because `RenderCommand` carries
no owner correlation yet (a documented Phase 2 limitation):

| Checker | `owner_id` you actually get | Can you map it to a source instance? |
|---|---|---|
| `bbox-consistency` | instance name — `"R1"` | Yes, directly. |
| `place-centre-consistency` | instance name — `"R1"` | Yes, directly. |
| `hit-test-padding` | instance name — `"R1"` | Yes, directly. |
| `drc-geometry-crossref` | instance name — `"R1"` | Yes, directly. |
| `grid-alignment` | **empty string** `""` | No. Use the coordinates in `message` / `bbox`. |
| `text-interference` | primitive descriptor — `"text:Main Board"`, `"shape:rect"` | No. The text content is embedded in the descriptor. |
| `line-interference` | primitive descriptor — `"shape:line"`, `"text:..."` | No. Use `bbox` to locate it on the canvas. |

So: for the four instance-name checkers, read `owner_id` and edit that
instance. For `grid-alignment`, the finding names no instance at all — its
`message` gives the offending pin-tip coordinate (e.g. `pin tip at (-1.2700,
0.0000) is 1.2700mm off the x-grid (pitch 2.54mm)`), and you locate the
culprit by matching that coordinate against your `place:` positions. For the
two interference checkers, `owner_id` describes the *primitive* (a text run, a
rect, a line), not its owner — use `bbox` to work out where on the canvas the
collision is.

> A corollary worth internalizing: `text-interference` and `line-interference`
> currently cannot distinguish "a label drawn inside its own symbol body by
> design" from "a label colliding with a foreign body." On symbols that draw a
> filled body (blocks, connectors), they fire on the symbol's own title and
> pin labels. Expect false positives there and verify with `render_svg`.

## Worked example: a review gate on a two-resistor circuit

Ask for a lean, findings-first payload:

```json
{
  "tool": "analyze_geometry",
  "arguments": {
    "source": "# aelm-version: 0.6.0\npart Resistor {\n    pins {\n        a: passive @1\n        b: passive @2\n    }\n    symbol: resistor\n}\nmodule Demo {\n    instances {\n        R1: Resistor place: (0, 0)\n        R2: Resistor place: (1, 0)\n    }\n    connections {\n        R1.b -> R2.a\n    }\n}\n",
    "findings_only": true
  }
}
```

The response (abridged — six findings, two shown):

```json
{
  "success": true,
  "data": {
    "source": "<stdin>",
    "interactive_items": [],
    "findings": [
      {
        "check_id": "grid-alignment",
        "severity": "Warning",
        "confidence": "measured",
        "message": "pin tip at (-1.2700, 0.0000) is 1.2700mm off the x-grid (pitch 2.54mm)",
        "involved": [
          { "owner_id": "", "bbox": { "min": { "x": -1.27, "y": 0.0 }, "max": { "x": -1.27, "y": 0.0 } } }
        ]
      },
      {
        "check_id": "drc-geometry-crossref",
        "severity": "Warning",
        "confidence": "measured",
        "message": "DRC-E001 diagnostic at line 11 col 9 (\"Unconnected pin: R1.a (Passive)\") maps to ...",
        "involved": [
          { "owner_id": "R1", "bbox": { "min": { "x": -1.9, "y": -1.9 }, "max": { "x": 1.9, "y": 1.9 } } }
        ]
      }
    ]
  },
  "diagnostics": []
}
```

How to act on each:

- The `drc-geometry-crossref` finding hands you `owner_id: "R1"` directly. It
  is telling you `R1.a` is unconnected — an *electrical* defect that `validate`
  would also report, now pinned to a location on the canvas. Fix the source by
  connecting the pin.
- The `grid-alignment` findings have `owner_id: ""`. Read the coordinate out of
  `message` instead. Here it is unfixable-by-moving: the `resistor` symbol puts
  its pin tips 1.27mm from the body centre, `place:` accepts only integer
  coordinates, and the grid pitch is 2.54mm — so a resistor's pin tips can
  never land on the grid, at any placement. Recognize this class of finding as
  a property of the symbol, not a mistake in your circuit, and don't burn turns
  trying to place your way out of it.

That second point generalizes: **a finding is not automatically an instruction
to change your source.** Read `message`, decide whether the geometry is
something your circuit controls, and only then edit.

## Zero findings is not a clean bill of health — and non-zero is not failure

Two symmetric traps:

- `findings: []` at the default `severity: "warning"` means "nothing at
  `warning` or above." It does **not** mean the circuit is geometrically
  clean. Lower `severity` to `"info"` or `"hint"` and re-run before treating a
  circuit as polished. A default-severity pass is a threshold statement, not an
  absence-of-problems guarantee.
- Conversely, a realistic circuit is **rarely at zero findings**, even when
  correct. The two-resistor example above emits six at the default threshold,
  and none of them means the circuit is wrong. Do not adopt "zero findings" as
  a completion gate unless you have first confirmed, on a known-good circuit,
  that zero is actually reachable. Prefer gating on a specific
  `check_id` + `severity` you care about (e.g. "no `Error`-severity
  `bbox-consistency` findings") over a blanket empty-array check.
