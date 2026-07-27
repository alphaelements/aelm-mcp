---
name: circuit-review
description: "Review an existing circuit for issues and improvements. Triggers on 'review circuit', 'check schematic', '回路レビュー', '回路チェック', 'circuit audit', or when asked to review/audit an aelm circuit."
user-invocable: true
---

# Circuit Review Workflow

Systematically review an existing circuit for electrical correctness,
best practices, and visual quality using the aelm MCP tools.

## When to Use

- User asks to review, check, audit, or validate a circuit
- Before shipping a schematic to PCB layout
- As the adversarial step in a design-review loop

---

## Review Procedure

### 1. Parse

```
parse(source: "<source>")
```

Verify the circuit is syntactically valid. If parse fails, stop and report
syntax errors — no point running further checks on broken input.

### 2. DRC (Design Rule Check)

```
validate(source: "<source>")
```

Classify each finding:
- **BLOCKER**: DRC errors (E-prefixed) — must fix before the circuit is usable
- **SHOULD-FIX**: DRC warnings that indicate real problems (floating inputs,
  unconnected power pins)
- **NIT**: DRC warnings that are intentional (nc: pins, test points)

### 3. Connectivity Analysis

```
analyze_connectivity(source: "<source>")
```

Check for:
- Isolated nets (connected to only one pin)
- Floating inputs on active components
- Missing power/ground connections
- Orphaned instances (no connections at all)

### 4. BOM Sanity Check

```
extract_bom(source: "<source>")
```

Verify:
- Reasonable part count for the circuit's complexity
- No duplicate reference designators
- All ICs have decoupling capacitors nearby
- Power filtering is adequate (bulk + bypass caps)

### 5. Geometry Check

```
analyze_geometry(source: "<source>", findings_only: true)
```

Look for:
- Label overlaps
- Hit-test bounding box issues
- Grid-snap violations
- Component placement too dense for routing

### 6. Visual Inspection

```
render_svg(source: "<source>")
```

Check:
- Components well-spaced and logically grouped
- Signal flow left-to-right or top-to-bottom
- Power rails clearly marked with net taps
- No unnecessary wire crossings
- Labels readable and non-overlapping

### 7. Pattern Check (optional)

```
suggest_circuit_pattern(source: "<source>")
```

Identify common subcircuits (voltage divider, decoupling, pull-up network)
and flag any that deviate from best practices.

### 8. Diff (if reviewing a change)

```
diff_circuits(source_a: "<before>", source_b: "<after>")
```

---

## Output Format

Report findings as a structured list, severity-ordered:

```
## Review Summary

### BLOCKER (must fix)
1. [DRC-E002] U1.vreg_vout not connected to supply net (mcu.aelm:18)
   → Create a DVDD_CORE net and connect vreg_vout to it

### SHOULD-FIX (strongly recommended)
1. Missing decoupling cap on U1.usb_vdd — add 100nF near pin 46
2. GP28 (sync bus) has no series resistor for ESD protection

### NIT (optional improvements)
1. C3 and C4 could be placed closer to their IOVDD pins
2. Consider adding test points on USB data lines

### Passed Checks
- DRC: 0 errors after fixes
- Connectivity: all power domains connected
- BOM: 15 parts, reasonable for MCU + power design
- Geometry: no overlaps or grid violations
```

## Checklist for Common MCU Circuits

- [ ] All VDD/IOVDD/DVDD pins have 100nF decoupling
- [ ] Bulk capacitor (10µF+) on main power input
- [ ] Crystal load capacitors match datasheet recommendation
- [ ] RESET/RUN pin has pull-up resistor
- [ ] BOOT/TESTEN pins tied to appropriate level
- [ ] USB data lines have ESD protection
- [ ] All unused GPIO marked `nc:` or documented
- [ ] SWD/JTAG debug header connected
