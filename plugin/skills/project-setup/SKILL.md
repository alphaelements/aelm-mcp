---
name: project-setup
description: "Configure an aelm project's .aproj file: libraries{} path resolution, sheets{} composition, and routing{} net-scope overrides. Triggers on 'create project', 'set up .aproj', 'add library path', 'configure sheets', 'routing mode', 'power net routing', 'プロジェクト設定', 'ライブラリパス', 'シート構成', 'ルーティング設定', or when a circuit needs a .aproj because it uses `use` statements or multiple sheets."
user-invocable: true
---

# Project Setup

Configure an aelm project's `.aproj` file: register external `.alib` part
library paths (`libraries {}`), compose a multi-sheet project (`sheets {}`),
and override routing behavior per net-class (`routing { power_nets:
gnd_nets: }`). This skill is for project-level configuration — not for
defining individual parts (see `part-library`) and not for placement/wiring
edits inside a single sheet (see `circuit-layout`).

## When to Use

- A circuit source file contains one or more `use "..."` statements and has
  no `.aproj` yet — an `.aproj` is **required** in the same directory as any
  file with a `use` statement (no ancestor walk-up; `E_PROJ_001` otherwise)
- User wants to register a project-local or shared `.alib` directory so
  `use "some-part.alib"` resolves without an absolute path
- User wants to split a design across multiple `.aelm` sheet files under one
  project
- User wants power/ground nets to render as wires, labels, or a bus instead
  of the router's default `Auto` decision
- `analyze_project` or `aelm check` reports a missing/misresolved library
  reference

## Prerequisites

Before writing any `.aproj` syntax, load the DSL ground truth — this skill
does not restate DSL syntax:

```
get_dsl_reference(topic: "dsl/file-structure")
```

The `aelm` MCP server must be connected (verify with any tool call, e.g.
`list_parts`). `.aproj` is a project-root file, one per project, sitting next
to the `.aelm` sheet file(s) it governs.

---

## Decision Rules

### 1. `libraries {}` path resolution — when you need it

Register a `libraries {}` entry when a circuit's `use "..."` statement
should resolve against a directory that is neither the source file's own
directory nor the standard library. Each entry is a local identifier plus a
`path`:

```aproj
project {
    name: "hw-jig-03"
    libraries {
        hw_jig_03: { path: "./parts" }
    }
    sheets {
        "eload.aelm"
    }
}
```

This is the real pattern from `circuits/hw-jig-03/hw-jig-03.aproj`: the
project registers `./parts` (relative to the `.aproj` file's own directory)
so `eload.aelm`'s `use "hw-jig-03-parts.alib"` resolves to
`circuits/hw-jig-03/parts/hw-jig-03-parts.alib` without an absolute path or
an `AELM_LIBRARY_PATH` environment variable.

Resolution precedence (first match wins): (1) the `use`-statement file's own
directory, (2) CLI `--library-dir`/`-L` flags, (3) `.aproj` `libraries {}`
entries in declaration order, (4) `AELM_LIBRARY_PATH` environment variable,
(5) the standard library. **User-registered libraries always outrank the
embedded stdlib** — if your `libraries {}` entry ships a file with the same
name as a stdlib file, yours wins for every `use` of that filename in the
project.

Choose `libraries {}` (over `-L`/`AELM_LIBRARY_PATH`) when the path should
travel with the project and be reproducible for every contributor who checks
it out — it is committed alongside the `.aproj`, unlike a CLI flag or shell
environment variable that only exists on one machine's invocation.

### 2. `sheets {}` — when a project needs it

Declare `sheets {}` to tell the project which `.aelm` files make up the
design, when you want project-level tooling (`analyze_project`, DRC-across-
sheets, multi-file `aelm check`) to know the full file set rather than
operating on one file in isolation:

```aproj
sheets {
    "eload.aelm"
}
```

A single-sheet project still benefits from an explicit `sheets {}` entry —
it documents the entry point and keeps the project file self-describing as
soon as a second sheet is added later. Do not conflate `sheets {}` (which
`.aelm` files exist) with `use "..."` (which library files a given sheet
imports) — a sheet is a design file the project owns and composes; a `use`
target is usually a reusable `.alib` part library, not another sheet.

### 3. `routing {}` net-scope overrides — when to reach for them

The router's default (`mode: Auto`) picks wire vs. label per-connection
based on distance/crossings/quality score. Override `power_nets`/`gnd_nets`
independently of the general `mode` when power and ground rails specifically
should render differently from signal nets — this is the common case for
dense boards where wiring every VCC/GND connection as a literal wire would
create clutter, but signal nets still benefit from `Auto`:

```aproj
routing {
    mode: Auto
    power_nets: Label
    gnd_nets: Label
}
```

| Value | Effect | When to choose it |
|---|---|---|
| `Auto` | Router decides per-connection | Default; fine for most signal nets |
| `Wire` | Always draw a physical wire | Small board, few power/ground taps, traceability matters more than clutter |
| `Label` | Always use a net-name label at each tap | Dense board, many power/ground taps (the common case for `power_nets`/`gnd_nets`) |
| `Bus` | Group into a bus representation | Sequential same-scope power rails that should visually consolidate |

Do not edit the general `mode` field just to change power/ground behavior —
that also changes every signal-net decision. Scope the override to
`power_nets`/`gnd_nets` specifically, and leave `mode` at its existing value
for everything else.

### 4. `defaults {}` and `drc {}` — project-wide baselines, not per-instance

`defaults { footprint: ... tolerance: ... }` and `drc { check_*: ... }` set
project-wide baselines (default footprint for parts that don't specify one,
DRC category toggles). Reach for these when the user wants a project-wide
policy change (e.g. "disable naming checks for this legacy import") — not
for a one-off per-instance exception, which belongs in the instance's own
declaration in the `.aelm` source instead.

### 5. `use_embedded_stdlib` — only when isolating from the bundled stdlib

Leave `use_embedded_stdlib` at its default (`true`) unless the project must
prove it is self-contained (e.g. distributing a project that ships its own
`stdlib/` directory and should fail loudly if a `use` statement would
otherwise silently fall back to the binary-bundled copy). Setting it `false`
forces every `use "stdlib/parts/..."` to resolve via `libraries {}` or a
filesystem `stdlib/` next to the `.aproj` — a missing library at that point
is a `.aproj` configuration gap, not a bug in the stdlib itself.

---

## MCP Tool Mapping

| Task | MCP tool | Equivalent CLI |
|---|---|---|
| Holistic project summary (module stats, parts, DRC, complexity) | `analyze_project(source)` | `aelm analyze summary --stdin --json` |
| Validate a library file registered via `libraries {}` | `validate_library(path)` | `aelm lib validate` |
| Re-check after a `.aproj` edit | `validate(source)` | `aelm check` |
| Confirm sheet renders correctly with the new library path | `render_svg(source)` / `render_png(source)` | `aelm export-png` |

**Important**: `analyze_project` takes a **single circuit source string**
(the sheet's `.aelm` content), not a `.aproj` file path — it reports on one
sheet's contents (module/instance/connection/net counts, parts used, DRC
summary, complexity estimate), not the project's `libraries{}`/`sheets{}`
configuration itself. To confirm a `libraries {}` path resolves correctly,
render or validate the sheet that has the `use` statement pointing at it —
a resolution failure surfaces as a diagnostic on that sheet, not as a
separate `.aproj`-level report.

There is no dedicated MCP tool for authoring/validating `.aproj` syntax
directly — `.aproj` changes are edits to the project file's text itself;
verify them by rendering/validating the sheet(s) that depend on the changed
`libraries {}`/`routing {}` settings.

---

## Common Mistakes

- **Placing `.aproj` in a parent directory instead of next to the sheet with
  the `use` statement** — there is no ancestor walk-up; the `.aproj` must
  live in the exact same directory as the file containing `use`, or
  `E_PROJ_001` fires even though a `.aproj` exists somewhere higher up.
- **Using an absolute path or `AELM_LIBRARY_PATH` for a library that should
  travel with the project** — commit the path via `libraries {}` instead so
  every contributor's checkout resolves the same way without per-machine
  environment setup.
- **Editing `routing { mode: ... }` to fix power/ground clutter** — this also
  changes signal-net routing decisions; scope the fix to
  `power_nets`/`gnd_nets` instead (rule 3).
- **Expecting `analyze_project` to report on `libraries{}`/`sheets{}`
  configuration** — it summarizes one sheet's circuit contents, not the
  `.aproj` file itself; verify library resolution by rendering/validating
  the dependent sheet.
- **Forgetting `sheets {}` when a project grows past one file** — project
  tooling that expects the full file set (multi-sheet DRC, `analyze_project`
  workflows spanning sheets) needs every sheet declared, not just the one
  currently being edited.
- **Setting `use_embedded_stdlib: false` without also providing a
  filesystem `stdlib/` or `libraries {}` entry for every stdlib file the
  project actually uses** — this turns previously-silent stdlib fallback
  resolution into a hard resolution failure for anything not explicitly
  registered.

## Examples

### Register a project-local parts library (hw-jig-03 pattern)

```aproj
project {
    name: "hw-jig-03"
    version: "0.1.0"

    libraries {
        hw_jig_03: { path: "./parts" }
    }

    sheets {
        "eload.aelm"
    }
}
```

```aelm
// eload.aelm, same directory as hw-jig-03.aproj
use "hw-jig-03-parts.alib"

module Eload {
    instances {
        IC1: JigBufferIC place: (0, 0)
    }
}
```

### Route power/ground as labels while leaving signal nets on Auto

```aproj
routing {
    mode: Auto
    power_nets: Label
    gnd_nets: Label
}
```

### Multi-sheet project declaration

```aproj
project {
    name: "multi-board-jig"
    version: "0.1.0"
    sheets {
        "controller.aelm"
        "power-stage.aelm"
    }
}
```

### Verify a new library path resolves

```
validate(eload_source)              // confirm no unresolved 'use' diagnostic
render_svg(eload_source)            // confirm IC1's symbol actually resolved
analyze_project(eload_source)       // sanity-check instance/part counts
```
