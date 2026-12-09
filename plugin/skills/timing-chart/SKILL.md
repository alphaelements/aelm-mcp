---
name: timing-chart
description: "Author datasheet-style digital timing diagrams in aelm's DSL (timing_chart, signals, edges, cursors, markers, ranges, comments, protocol blocks). Triggers on 'timing chart', 'timing diagram', 'waveform diagram', 'clock timing', 'setup/hold', 'SPI timing', 'I2C timing', 'UART timing', 'protocol waveform', 'タイミングチャート', 'タイミング図', '波形図', 'クロックタイミング', 'プロトコル波形', or when a schematic needs a timing constraint visualization, bus protocol waveform, or power-up sequence diagram."
user-invocable: true
---

# Timing Chart Design

Datasheet-style **digital timing diagrams** authored in aelm's `timing {}`
block. Charts are pure decoration — DRC and routing skip them entirely. They
render as part of the schematic canvas and as figures in `aelm doc` documents.
Available from `0.7.0`. This skill is for *timing waveforms, protocol
expansions, and timing-constraint annotations*; it is not for data plots
(`annotation` → plots), block diagrams (`block-diagram`), or electrical
wiring (`circuit-design` / `circuit-layout`).

## When to Use

- User wants a **timing diagram** showing signal waveforms with setup/hold,
  propagation delay, or rise/fall annotations
- User wants **protocol waveforms** (SPI, I2C, UART) auto-generated from
  frame data — no hand-writing of wave strings
- User wants a **power-up sequence** diagram: multi-stage voltage ramps with
  timing annotations and cursor lines
- User wants **analog waveforms** (data_points + spline/linear interpolation)
  mixed with digital signals in a single chart
- User wants **dimension annotations**, **cursor lines**, **range brackets**,
  or **text comments** on a timing diagram
- User says "draw the SPI timing" or "show the I2C transaction" — a protocol
  block, not hand-drawn waves

Do NOT use this skill for: data/function plots on X/Y axes (`annotation` →
plots), oscilloscope-style captured waveforms with axes/ticks/units
(`annotation` → plots), electrical wiring (`circuit-layout`), or block
diagrams (`block-diagram`).

## Prerequisites

Before writing any timing DSL syntax, load the DSL ground truth — this skill
does not restate full DSL syntax:

```
get_dsl_reference(topic: "dsl/timing")
```

The `aelm` MCP server must be connected (verify with any tool call, e.g.
`list_parts`). Timing tools operate on the full `.aelm` source text — read
the current source first if you don't already have it.

---

## Decision Rules

### 1. Protocol block vs. hand-written waves — always prefer protocol when applicable

| Situation | Use |
|---|---|
| A standard bus protocol (SPI, I2C, UART) with known frames | `protocol spi/i2c/uart {}` — auto-generates correct waveforms |
| A custom or non-standard protocol, or partial waveform | `signals {}` with hand-written `wave` strings |
| A protocol chart that also shows non-protocol signals (e.g. an interrupt pin alongside SPI) | `protocol spi {}` + additional `signals {}` — they coexist |

Protocol blocks generate signal ids (`CS`, `SCK`, `MOSI`, `MISO` for SPI;
`SCL`, `SDA` for I2C; `TX` for UART) — do not redeclare these in `signals {}`
(`E_TIMING_ID`).

### 2. Waveform input — three mutually exclusive forms per signal

| Form | When | Keyword |
|---|---|---|
| Wave string | Standard digital waveform, one char per slot | `wave "01pPnN..."` |
| Bit expansion | Hex/binary byte data, expanded to 0/1 | `bits [0xA5, ...]` with optional `order:` and `width:` |
| Analog samples | Continuous waveform, amplitude per slot | `data_points: [0.0, 0.3, ...]` with optional `interpolation:` |

These are mutually exclusive on each signal (`E_TIMING_DATA_POINTS`,
`E_TIMING_BITS`). Never combine `wave` + `bits` or `wave` + `data_points`
on the same signal.

**Signal modifier attributes** (apply to any form):

| Attribute | Effect | Diagnostic |
|---|---|---|
| `label: "..."` | Display name (defaults to signal id) | — |
| `phase: f` | Sub-slot offset `0.0`–`1.0` (setup/hold skew) | `E_TIMING_PHASE` |
| `active: low` | Overbar on signal name | `E_TIMING_ACTIVE` |
| `rise: f` / `fall: f` | Transition width as fraction of slot (`0.01`–`0.49`) | `E_TIMING_RISE` |

### 2b. Signal groups — organize large diagrams

Signals can be grouped under a title header:

```aelm
signals {
    ["Input"] {
        CLK:  wave "pPpPpP" label: "CLK"
        DIN:  wave "0.1..0" label: "DIN"
    }
    ["Output"] {
        DOUT: wave "z.=..z" data: ["Q"] label: "DOUT"
    }
}
```

### 3. Wave characters — the 20-char vocabulary

| Char | Meaning | Drawn as |
|---|---|---|
| `1` / `0` | High / Low | Horizontal lines |
| `p` / `n` | Positive / Negative clock | L→H→L / H→L→H pulse |
| `P` / `N` | Clock with arrow | `p`/`n` plus an edge arrow |
| `z` | High impedance | Dashed mid-level line |
| `x` | Unknown / don't care | Hatched fill |
| `.` | Continue previous | Extends preceding slot |
| `\|` | Time gap | Broken-line mark |
| `=` | Bus (data) | Diamond transition + data label |
| `2`–`9` | Bus (colored) | Diamond transition, colored |
| `u` / `d` | Analog ramp up / down | Rising / falling slant |

### 4. Annotation sub-blocks — pick based on what the user wants to show

| Want to show... | Sub-block | Key syntax |
|---|---|---|
| Propagation/setup/hold constraint between two signals | `edges {}` | `SIG_A -> SIG_B at: N style: dimension` |
| Vertical reference line at a time slot | `cursors {}` | `c1: N label: "..."` |
| Text label pinned to a waveform | `markers {}` | `signal slot "text" anchor: above` |
| Time-range bracket/brace | `ranges {}` | `from: N to: N label: "..." style: bracket` |
| Free text with optional leader arrow | `comments {}` | `text: "..." at: (x,y) arrow: SIG N` |

### 5. Edge arrow styles — match the physical meaning

| Style | Use for | Arrow token default |
|---|---|---|
| `arrow` | Causality, propagation delay | `->` |
| `wave` | Duration, period | `~>` |
| `bidirect` | Symmetric time relation | `<->` |
| `dimension` | Setup / hold / propagation (horizontal bar + ticks) | — (must specify) |
| `rise_time` | t_r measurement (10%–90%) | — |
| `fall_time` | t_f measurement | — |

Edge modifiers: `offset: N` (stacks dimension lines on tiers),
`font_size: f` (label font size override in mm), `anchor: edge|slot`.

### 6. Cursor height variants

| Syntax | Effect |
|---|---|
| `height: full` (default) | Spans entire signal area |
| `height: signals from: SIG_A to: SIG_B` | Spans specific signal rows |
| `height: absolute y0: f y1: f` | Custom Y range in grid cells |

### 7. Protocol configuration reference

**SPI**: `mode:` (0–3), `bits:` (1–32, default 8), `cs_active:` (low/high),
`clk_idle:` (1–64 idle slots). Frames: `{ mosi: [...] miso: [...] label: "..." }`.

**I2C**: `speed:` (standard/fast/fast_plus), `address_bits:` (7/10).
Frames: `{ type: start/stop/address/data }`. Address frames need `addr:` +
`rw: write|read` + optional `ack: ack|nack`. Data frames need `bytes: [...]`
+ optional `ack: ack|nack`.

**UART**: `baud:` (positive int), `data_bits:` (5–9), `parity:`
(none/even/odd), `stop_bits:` (1/2). Frames: `{ tx: [...] }`.

---

## MCP Tool Mapping

| Task | MCP tool | Equivalent CLI |
|---|---|---|
| Load timing DSL syntax before authoring | `get_dsl_reference(topic: "dsl/timing")` | `aelm docs dsl` |
| Validate timing diagnostics (`E_TIMING_*`) | `validate(source)` | `aelm check` |
| Render the timing chart for visual inspection | `render_svg(source)` / `render_png(source)` | `aelm export-png` |
| Compare two versions of a timing chart | `diff_circuits(before, after)` | `aelm diff` |

---

## Common Mistakes

- **Hand-writing SPI/I2C/UART waves instead of using `protocol`** — protocol
  blocks auto-generate correct waveforms with proper timing, idle states, and
  frame labels. Hand-written protocol waves are fragile and miss edge cases.
- **Combining `wave` + `bits` or `wave` + `data_points` on one signal** —
  these are mutually exclusive (`E_TIMING_BITS`, `E_TIMING_DATA_POINTS`).
- **Mismatched `data:` count and `=` slots** — `data: ["A","B"]` requires
  exactly two `=` characters in the wave string (`E_TIMING_DATA`).
- **Edge `at:` beyond wave length** — slot indices are 0-based; a wave
  `"01010"` has slots 0–4, not 1–5 (`E_TIMING_SLOT`).
- **`anchor: edge` on a slot with no transition** — if the signal is flat at
  that slot, there is no edge to anchor to (`E_TIMING_ANCHOR`).
- **Reusing protocol-generated signal ids** — `protocol spi {}` creates `CS`,
  `SCK`, `MOSI`, `MISO`; declaring any of these in `signals {}` causes
  `E_TIMING_ID`.
- **Using `data_points` without `interpolation:`** — works (defaults to
  `linear`), but spline is usually what the user wants for smooth analog
  waveforms. Ask if unclear.
- **Placing a timing chart on an instance expanded into units** — pin-relative
  `place:` on a unit-expanded instance reports `E_TIMING_PLACE`.
- **Forgetting `from:`/`to:` on edges spanning different slots** — `at:` sets
  both endpoints to the same slot; use `from:`/`to:` for different positions.
- **Using timing charts for X/Y data plots** — timing charts draw
  time-slot-based waveforms, not X/Y function plots. For data with axes,
  ticks, and units, use `plots {}` from the `annotation` skill.
- **Mismatched `bits` expansion lengths across signals** — when one signal
  uses `bits [0xA5]` (8 slots) alongside a `wave "01010"` (5 slots), the
  chart renders but raises `W_TIMING_LENGTH` warning. Keep lengths consistent.
- **Empty chart with no signals or protocol** — a `timing_chart` with
  neither `signals {}` nor `protocol` raises `W_TIMING_EMPTY`.
- **Malformed numeric literal in timing block** — typos in slot numbers or
  config values raise `E_TIMING_SYNTAX`.
- **Missing `# aelm-version:` header** — every `.aelm` file needs
  `# aelm-version: 0.7.4` as the first line (`E_VERSION_001`).
- **Line-breaking a `data_points:` signal** — all attributes for a
  `data_points:` signal (`label:`, `interpolation:`) must be on the same
  line. Multi-line continuation is not supported for signal declarations.

## Examples

### SPI protocol timing (auto-generated)

```aelm
# aelm-version: 0.7.4
module SPI_Flash {
    timing {
        T_SPI: timing_chart {
            place: (0, 0)
            size: (100, 40)

            protocol spi {
                mode: 0
                bits: 8
                cs_active: low
                clk_idle: 2
                frames {
                    { mosi: [0x03]  miso: [0xFF]  label: "CMD" }
                    { mosi: [0x00]  miso: [0x42]  label: "DATA" }
                }
            }

            edges {
                SCK -> MOSI  at: 1  label: "t_su(DI)" style: dimension
                SCK -> MISO  at: 2  label: "t_v(DO)"  style: dimension
            }

            config {
                hscale: 2
                head_text: "SPI Flash Read (Mode 0)"
                grid: true
                frame: true
            }
        }
    }
}
```

### Digital timing with setup/hold constraints

```aelm
# aelm-version: 0.7.4
module Setup_Hold_Example {
    timing {
        T_SETUP: timing_chart {
            place: (0, 0)

            signals {
                CLK:  wave "0pPpPpPp0" label: "CLK"
                DATA: wave "0.=.=.=.0" data: ["D0","D1","D2"] label: "DATA"
                LATCH: wave "0...1...0" label: "LATCH"
            }

            edges {
                CLK -> DATA   at: 2  label: "t_su = 5ns"  style: dimension
                CLK -> DATA   at: 3  label: "t_hold"       style: dimension  offset: 1
                CLK -> LATCH  at: 4  label: "t_co"         style: arrow
            }

            cursors {
                c1: 2 label: "Setup"
                c2: 4 label: "Clock-to-Output"
            }

            config { grid: true  frame: true }
        }
    }
}
```

### Mixed analog + digital (power-up sequence)

```aelm
# aelm-version: 0.7.4
module PowerUp_Example {
    timing {
        T_POWERUP: timing_chart {
            place: (0, 0)
            size: (120, 50)

            signals {
                VIN:  data_points: [0.0, 0.0, 0.3, 0.7, 1.0, 1.0, 1.0, 1.0] label: "VIN" interpolation: spline
                PG:   wave "00..0.11" label: "POWER GOOD"
                EN:   wave "00001111" label: "ENABLE"
                VOUT: data_points: [0.0, 0.0, 0.0, 0.0, 0.0, 0.3, 0.7, 1.0] label: "VOUT" interpolation: spline
            }

            edges {
                PG -> EN     at: 4  label: "t_delay"  style: dimension
                EN -> VOUT   from: 4  to: 7  label: "t_ss"  style: dimension
            }

            ranges {
                from: 0 to: 4 label: "Input Ramp" position: above signal: "VIN" style: brace
                from: 4 to: 7 label: "Soft-Start" position: below signal: "VOUT" style: bracket
            }

            comments {
                text: "VIN threshold reached" at: (15, -1) arrow: VIN 3
            }

            config { frame: true  head_text: "Power-Up Sequence" }
        }
    }
}
```

### I2C protocol with markers

```aelm
# aelm-version: 0.7.4
module I2C_Example {
    timing {
        T_I2C: timing_chart {
            place: (0, 0)
            size: (120, 30)

            protocol i2c {
                speed: standard
                address_bits: 7
                frames {
                    { type: start }
                    { type: address  addr: 0x50  rw: write }
                    { type: data     bytes: [0x00, 0x41] }
                    { type: stop }
                }
            }

            markers {
                SDA 0 "S" anchor: above
                SDA 9 "A" anchor: below
            }

            config { frame: true  head_text: "I2C EEPROM Write" }
        }
    }
}
```

### Verify a timing chart edit

```
validate(source)      // confirm no E_TIMING_* diagnostics
render_svg(source)     // visually confirm waveforms and annotations
```
