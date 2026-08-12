---
name: gap-reporter
description: "Report friction points and missing features discovered during circuit design. Triggers on 'report gap', 'file issue', 'friction point', 'ギャップ報告', '問題報告', or when the AI encounters a tool limitation during design."
user-invocable: true
---

# Gap Reporter

When you encounter a friction point, missing feature, or confusing behavior
while designing a circuit with aelm, use this skill to document it so it
can be tracked and fixed.

## When to Use

- A needed part is missing from stdlib and cannot be reasonably created
- A tool returns an unhelpful error message
- The DSL lacks syntax for something you need
- Pin names are confusing or inconsistent
- Routing fails without actionable feedback
- Documentation is missing or wrong
- Any situation where a tool limitation forces a workaround

## What to Report

Document each gap with this structure:

### Gap Report Template

```
## Gap: <short title>

**Severity**: BLOCKER | FRICTION | IMPROVEMENT
**Category**: missing-part | dsl-limitation | tool-error | documentation | ux

**What I was trying to do**:
<describe the circuit design task>

**What went wrong**:
<describe the problem — include the tool call and its output>

**Workaround used**:
<how you worked around it, or "none — blocked">

**Suggested fix**:
<what the tool/DSL should do instead>

**Tool call that surfaced this**:
<the MCP tool name and arguments>
```

## How to Report

### Option A: Handoff Task (preferred)

If `handoff-mcp` is available, create a task:

```
handoff_update_task(task: {
    title: "GAP: <short title>",
    status: "todo",
    labels: ["aelm-gap", "<category>"],
    notes: "<full gap report from template above>"
})
```

### Option B: Structured Text

If handoff-mcp is not available, present the gap report to the user
in the template format above. They can file it as a GitLab issue.

## Severity Guide

| Severity | Meaning | Example |
|---|---|---|
| BLOCKER | Cannot complete the design task | Missing USB-C connector part, no way to represent the circuit |
| FRICTION | Can work around it, but it's slow/confusing | Pin name guessing, manual .alib creation for common parts |
| IMPROVEMENT | Nice to have, not blocking | Better routing error messages, auto-suggest placement |

## Known Gaps (seed list)

These are friction points discovered during the PochiDio design session
(2026-07-27). They may already be tracked — check before re-filing.

1. ~~**stdlib Photodiode duplicate**~~ — RESOLVED (t43): Photodiode /
   Phototransistor / Optocoupler are now defined exclusively in
   `optical.alib` (pins `a`/`k`/`c`/`e`); the `semiconductor.alib` copy was
   removed. Category: `missing-part`. Severity: FRICTION.

2. **Project-level render** — `aelm render` only accepts `.aelm`, not
   `.aproj`. No batch render for multi-sheet projects.
   Category: `tool-error`. Severity: FRICTION.

3. **Routing failure messages** — coordinate-only, no actionable hints
   like "increase spacing between U1 and C3". Congestion scoring exists
   internally but isn't surfaced.
   Category: `ux`. Severity: FRICTION.

4. **Pin aliasing undiscoverable** — `pins: { canonical: alias }` works
   but is not in the DSL reference or wiki. Users discover it by accident.
   Category: `documentation`. Severity: FRICTION.

5. **Pin naming inconsistency** — `p1`/`p2` (passive), `pin_1`/`pin_2`
   (connector), `a`/`k` (diode) with no documented convention.
   Category: `documentation`. Severity: FRICTION.
