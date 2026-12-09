---
name: part-library
description: "Create and manage custom part libraries for aelm. Triggers on 'create part', 'new component', 'custom library', '部品作成', 'ライブラリ作成', 'add part to library', or when a needed part is not in stdlib."
user-invocable: true
---

# Part Library Management

Create, validate, and manage custom `.alib` part libraries for aelm.

## When to Use

- A needed part is not in stdlib (`search_parts` returns no match)
- User wants to create a project-specific parts library
- User has a datasheet and wants to define an aelm part from it

---

## Step 1: Search Before Creating

Always check stdlib first:

```
get_dsl_reference(topic: "dsl/part")
fetch_libraries()                        // discover installed libraries
search_libraries(query: "passive")       // search libraries by keyword
get_library_info(library: "stdlib")      // browse library contents
search_parts(query: "flash memory SPI")
list_parts()                             // browse all available parts
```

If a similar part exists, consider using it with pin aliasing rather than
creating a new one. For module reuse: `search_modules(query)`,
`get_module(id)`, `instantiate_module(id)`, `fork_module(id)`.

### Symbols Are Shared, Not Per-Part

`part.symbol` is a reference (`SymbolRef { template_name, params }`) into a
shared symbol catalog — it is **not** a private drawing owned by one part.
Many unrelated parts routinely point at the exact same `(template, params)`
pair. For example, in stdlib's `ic.alib`, `LM358` (dual op-amp), `Timer555`
(555 timer), and every generic 8-pin IC all declare
`symbol: ic(left: 4, right: 4)` — one rectangular-body template rendered
identically for all of them, distinguished only by their pin lists and
`metadata`. This is the opposite of KiCad-style libraries, where each part
typically owns a dedicated symbol drawing that gets copy-pasted/forked for
every similar part.

**Before drawing a new symbol, search for an existing template + params
combination that already fits your pin count and package shape** (see
"Symbol Selection" below, and `list_symbols()` to browse what already
exists). Only fall back to `compile_svg_to_symbol` (custom SVG symbol) when
no built-in template shape matches — most new parts, especially ICs and
passives, should reuse a template that other parts in stdlib or your
project's `.alib` already share.

## Step 2: Create the .alib File

### File Template

```aelm
# aelm-version: 0.7.4
library {
    name: "project-parts"
    version: "0.1.0"
    license: "MIT"
    authors: ["Author Name"]
    aelm_version: ">=0.6.0"
}

part PartName {
    pins {
        pin_name: electrical_type @pin_number
        // ...
    }
    symbol: symbol_template
    footprints {
        default: "PackageName"
        alternatives: ["Alt1", "Alt2"]
    }
    metadata {
        description: "One-line description"
        categories: ["category1", "category2"]
    }
}
```

### Pin Naming Guidelines

Follow the stdlib convention for consistency:

| Component Type | Convention | Example |
|---|---|---|
| 2-terminal passive | `p1`, `p2` | `p1: passive @1` |
| Diode-like | `a`, `k` | `a: passive @1` (anode) |
| BJT | `b`, `c`, `e` | `b: input @1` |
| MOSFET | `g`, `d`, `s` | `g: input @1` |
| Connector | `pin_1`, `pin_2`, ... | `pin_1: passive @1` |
| IC (functional) | Descriptive names | `cs: input @1`, `sclk: input @2` |

For ICs, use the datasheet pin names (lowercase, snake_case).

### Electrical Types

| Type | Use For |
|---|---|
| `input` | Control inputs (CS, CLK, EN, RESET) |
| `output` | Driven outputs |
| `passive` | Data I/O, analog pins, general-purpose |
| `power` | VCC, VDD, AVDD |
| `ground` | GND, VSS |
| `no_connect` | Pins that must not be connected |

### Symbol Selection

| Part Shape | Symbol Template |
|---|---|
| 2-pin | `resistor`, `capacitor`, `diode`, `led`, etc. |
| 3-pin | `transistor_npn`, `transistor_nmos`, etc. |
| Generic N-pin (single row) | `connector(count: N)` |
| IC (2-side) | `ic(left: N, right: M)` |
| IC (4-side) | `ic(left: N, right: M, top: T, bottom: B)` |
| Dual-row connector | `connector(left: N, right: M)` |

Pick the template + params combination that matches your part's pin count
and package shape — do not create a new custom symbol just because the part
itself is new. If two parts have the same rectangular-body pin layout (e.g.
two different 8-pin dual op-amps), they should both reference the same
`ic(left: 4, right: 4)` symbol, exactly like `LM358`/`Timer555` do in
`stdlib/parts/ic.alib`.

#### Quick Reference — Template + Required Parameters

| Template | Required parameters | Notes |
|---|---|---|
| `resistor`, `capacitor`, `inductor`, `diode`, `led`, `zener`, `schottky`, `tvs`, `fuse`, `ferrite_bead`, `crystal` | none | Fixed 2-pin shape, no params needed |
| `transistor_npn`, `transistor_pnp` | none | Fixed 3-pin BJT shape |
| `transistor_nmos`, `transistor_pmos`, `transistor_nmos_enh`, `transistor_nmos_dep`, `transistor_pmos_enh`, `transistor_pmos_dep` | none | Fixed 3-pin MOSFET shape (enhancement/depletion variants) |
| `op_amp`, `op_amp_signal`, `op_amp_power` | none | Fixed op-amp shape |
| `ic(left: N, right: M)` | **both** `left` and `right`, each `>= 1` | Omitting either resolves to no symbol |
| `connector(count: N)` | `count >= 1` (or `left`/`right`, see below) | See "Connector required parameters" below |
| `connector(left: N, right: M)` | **both** `left` and `right`, each `>= 1` | Explicit 2-side connector; overrides `count` if both given |

#### Connector required parameters — `count` or `left`/`right` is mandatory

The `connector` template resolves its pin layout in this priority order:

1. If **both** `left` and `right` params are present → explicit 2-side layout.
2. Else if `count` (or the first positional param) is present → 1-side
   layout, or 2-side auto-split when `sides: 2` is also given.
3. Else → **no symbol is produced** (the template resolver returns nothing).

A bare `symbol: connector` with no `count`, no `left`/`right` falls straight
into case 3. This is **not caught by `aelm check`** — DRC and the parser
accept the part definition as syntactically valid. The failure only surfaces
later, when something actually needs the resolved symbol geometry
(`aelm layout`, `aelm export-png`, `render_svg`/`render_png`), and it
presents as the confusing, generic error:

```
Unresolved part reference: instance 'J1' has unknown type_name 'Connector4'
```

This message looks like a missing/misspelled part reference, not a missing
symbol parameter — always check the `part {}` definition's `symbol:` line
first when you see this error and the part clearly exists. Fix by adding the
missing parameter:

```aelm
part Connector4 {
    pins { pin_1: passive @1  pin_2: passive @2
           pin_3: passive @3  pin_4: passive @4 }
    symbol: connector(count: 4)   // was: symbol: connector  (missing count)
    footprints { default: "Header_1x04" }
}
```

Always call `validate_library` **and** a `layout`/`render_svg` check (not
`validate_library` alone) after adding a new part with a parametric template
(`ic`, `connector`) — parameter-completeness bugs like this one do not show
up until the symbol is actually resolved for geometry.

### メタデータを使ったテンプレート絞り込み (t240)

上の表で当たりを付けたら、実際に使う前に構造化メタデータで裏取りする。
すべてのシンボルテンプレート（組み込み・カスタム問わず）は `symbol_kind` /
`pin_roles` / `pin_count` / `params_schema` / `description` を持つ:

1. **候補を広く見る** — `aelm symbols list --json`（MCP: `list_symbols`）で
   一覧を取得し、`symbol_kind`（例: `transistor_mosfet_n_enhancement`）と
   `pin_count`（`{"fixed": N}` / `{"parametric": {"min","max"}}`）、
   `description` で目的の部品形状に近いものを絞り込む。
2. **ピン構成から逆引きする** — 部品のピン一覧（名前 + グラフィカルロール）
   が分かっているなら、新規カスタムシンボルを書く**前に**
   `aelm symbols suggest --pins NAME:ROLE,... [--kind-hint <hint>] --json`
   （MCP: `suggest_symbol_template`）を実行する。`role` は `PinRole` の
   snake_case 表記（`gate`, `drain`, `source`, `anode`, `cathode`,
   `passive_terminal`, `positional`, ...）。`candidates: [{template, score,
   reason}]` がスコア降順で返るので、スコアが高い候補があれば新規シンボルを
   作らずそれを再利用する。
3. **パラメトリックテンプレートの実ピンを確認する** — `ic`/`connector` の
   ようなパラメトリックテンプレートは、実際のパラメータを渡さないとピン
   リストが確定しない。`aelm symbols info <name> --params K=V ... --json`
   （MCP: `get_symbol_info` の `params` 引数）で、そのパラメータの組み合わせ
   が生成する実際のピン一覧・座標を事前に確認してから `part {}` に
   `symbol: ic(left: 4, right: 4)` のように書く。

候補が見つからない場合のみ、次の「Custom SVG Symbols」またはカスタム
`symbol {}` ブロック（`metadata { kind: ... description: "..." }` +
ピンの `{ role: ... }` 注釈で同様のメタデータを付与できる）に進む。

## Step 3: Validate

```
validate_library(path: "parts/project-parts.alib")
```

Fix any issues before using the library.

## Step 4: Register the Library

### Option A: Project-level (.aproj)

```
project {
    name: "my-project"
    libraries {
        custom: { path: "./parts" }
    }
}
```

### Option B: Global (environment variable)

```bash
export AELM_LIBRARY_PATH="/path/to/my/libs:/another/path"
```

### Option C: CLI flag

```bash
aelm render -L ./parts circuit.aelm
```

## Step 5: Use in Circuit

```aelm
use "project-parts.alib"

module MyCircuit {
    instances {
        U2: W25Q128 place: (20, 0)
    }
}
```

## Pin Aliasing at Instance Level

Even after defining a part with generic pin names, you can rename pins
per instance for clarity:

```aelm
instances {
    J1: Connector5 pins: { pin_1: VBUS, pin_2: DM, pin_3: DP, pin_4: ID, pin_5: GND }
}
connections {
    J1.VBUS -> V_USB.pin   // alias works in connections
    J1.pin_1 -> V_USB.pin  // canonical name also works
}
```

Both the alias and the canonical name resolve to the same physical pin.

## Custom SVG Symbols

If the built-in symbol templates don't fit, create a custom SVG symbol.

### Step A: Discover Pin Candidates

If the SVG has no `<aelm:pin>` elements yet, use `suggest_symbol_pins` to
find candidate positions:

```
suggest_symbol_pins(svg: "<svg>...</svg>")
```

This returns a JSON report listing all vertices and edge midpoints with
recommended pin directions (`left`/`right`/`up`/`down`). Review the
candidates, then add `<aelm:pin>` elements to the SVG at the chosen
positions.

### Step B: Compile to Symbol

Once pins are placed in the SVG:

```
compile_svg_to_symbol(svg: "<svg>...</svg>")
```

This converts the SVG into an aelm `symbol {}` block that can be
used in a part definition.
